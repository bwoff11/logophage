//! On-demand shelf metadata. No conversion paths or review text leave the client.
use anyhow::{Context, Result};
use nou::Book;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

/// Stop at the first source page or the start of the image appendix. Serde
/// skips the contents of text, marks and other fields without building a book.
pub fn has_scans(path: &Path) -> Result<bool> {
    #[derive(Deserialize)]
    struct Record {
        r#type: String,
        source: Option<Source>,
    }
    #[derive(Deserialize)]
    struct Source {
        page: u64,
    }

    const WINDOW: u64 = 65536;
    let mut input = BufReader::with_capacity(WINDOW as usize, File::open(path)?);
    let mut line = Vec::new();
    while (&mut input).take(WINDOW).read_until(b'\n', &mut line)? != 0 {
        // Use the fast slice parser for ordinary lines, streaming unusually
        // large blocks instead of buffering a whole chapter just to skip it.
        let record = if line.len() == WINDOW as usize && !line.ends_with(b"\n") {
            let mut rest = line.as_slice().chain(&mut input);
            let record =
                Record::deserialize(&mut serde_json::Deserializer::from_reader(&mut rest))?;
            rest.skip_until(b'\n')?;
            record
        } else {
            serde_json::from_slice(&line)?
        };
        match record.r#type.as_str() {
            "asset" => break,
            "block" if record.source.is_some_and(|s| s.page > 0) => return Ok(true),
            _ => {}
        }
        line.clear();
    }
    Ok(false)
}

const REPORT_LIMIT: u64 = 8 * 1024 * 1024;

fn review(path: &Path, edition: &Value) -> Option<(Option<String>, Option<u64>)> {
    #[derive(Deserialize)]
    struct Report {
        source: Option<String>,
        counts: Counts,
    }
    #[derive(Deserialize)]
    struct Counts {
        edition: String,
        issues: Option<u64>,
    }

    let path = path.with_extension("nou.review.json");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > REPORT_LIMIT {
        return None;
    }
    let mut input = File::open(path).ok()?.take(REPORT_LIMIT + 1);
    let report: Report = serde_json::from_reader(BufReader::new(&mut input)).ok()?;
    if input.limit() == 0 || report.counts.edition != edition.as_str()? {
        return None;
    }
    let source = report.source.as_deref().and_then(|name| {
        let ext = Path::new(name.rsplit(['/', '\\']).next()?)
            .extension()?
            .to_str()?;
        (!ext.is_empty() && ext.len() <= 12 && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then(|| ext.to_ascii_uppercase())
    });
    Some((source, report.counts.issues))
}

pub fn inspect(path: &Path) -> Result<Value> {
    let book = Book::open(path)?;
    let file = path
        .file_name()
        .context("missing filename")?
        .to_string_lossy();
    let (source, issues) = review(path, &book.counts["edition"]).unwrap_or_default();
    let mut credits = Vec::new();
    let mut seen = HashSet::new();
    let mut pages = HashSet::new();
    let (mut links, mut uncertain, mut reviewed) = (0usize, 0usize, 0usize);
    for row in &book.records {
        if let Some(people) = row["credits"].as_array() {
            credits.extend(people.iter().filter(|person| seen.insert(*person)));
        }
        if let Some(marks) = row["marks"].as_array() {
            links += marks.iter().filter(|m| m["role"] == "link").count();
        }
        let page = &row["source"];
        if page["page"].as_u64().is_some_and(|n| pages.insert(n)) {
            match page["status"].as_str() {
                Some("uncertain") => uncertain += 1,
                Some("reviewed") => reviewed += 1,
                _ => {}
            }
        }
    }
    Ok(json!({
        "file":file,"bytes":path.metadata()?.len(),"counts":book.counts,
        "links":links,"uncertain":uncertain,"reviewed":reviewed,"credits":credits,
        "source":source,"issues":issues
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn inspection_counts_pages_once_and_keeps_each_contributors_roles_in_order() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("book.nou");
        let editor = json!({"role":"editor","name":"A"});
        let author = json!({"role":"author","name":"A"});
        let mut file = File::create(&path)?;
        for row in [
            json!({"type":"edition","id":"e","nou":"0.1","title":"T","work":"w","lang":"en","credits":[editor]}),
            json!({"type":"section","id":"s","parent":"e","role":"chapter","credits":[author,editor]}),
            json!({"type":"block","id":"b","parent":"s","role":"paragraph","text":"Here and there",
              "marks":[{"role":"link","quote":"Here","to":"s"},{"role":"link","quote":"there","to":"s"},{"role":"strong","quote":"and"}],
              "source":{"page":1,"label":"i","asset":"plate","status":"uncertain"}}),
            json!({"type":"note","id":"n","target":{"block":"b","quote":"Here"},"text":"Note","role":"note"}),
            json!({"type":"block","id":"c","parent":"s","role":"line","text":"Again",
              "source":{"page":1,"label":"i","asset":"plate","status":"uncertain"}}),
            json!({"type":"block","id":"d","parent":"s","role":"line","text":"Next",
              "source":{"page":2,"label":"i","asset":"plate","status":"reviewed"}}),
        ] {
            writeln!(file, "{row}")?;
        }
        for line in include_str!("../../format/examples/fall.nou")
            .lines()
            .skip(3)
        {
            writeln!(file, "{line}")?;
        }
        let report = json!({"counts":{"edition":"e","issues":2},"source":"private/secret.PdF","review":["private"]});
        fs::write(path.with_extension("nou.review.json"), report.to_string())?;
        assert!(has_scans(&path)?);
        assert_eq!(
            inspect(&path)?,
            json!({
                "file":"book.nou","bytes":file.metadata()?.len(),"credits":[editor,author],
                "counts":{"edition":"e","sections":1,"blocks":3,"notes":1,"assets":1,"source_pages":2},
                "links":2,"uncertain":1,"reviewed":1,"source":"PDF","issues":2
            })
        );
        Ok(())
    }

    #[test]
    fn missing_stale_invalid_or_large_reports_are_ignored() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("sample.nou");
        fs::write(
            &path,
            include_bytes!("../../format/examples/tide-marks.nou"),
        )?;
        let report = path.with_extension("nou.review.json");
        let check = || -> Result<()> {
            let info = inspect(&path)?;
            assert!(info["issues"].is_null() && info["source"].is_null());
            Ok(())
        };
        check()?;
        fs::write(
            &report,
            r#"{"counts":{"edition":"wrong","issues":0},"source":"hidden.epub"}"#,
        )?;
        check()?;
        fs::write(&report, "{")?;
        check()?;
        let mut file = File::create(&report)?;
        file.write_all(
            br#"{"counts":{"edition":"tide-marks.1","issues":0},"source":"hidden.epub"}"#,
        )?;
        let valid = inspect(&path)?;
        assert_eq!(valid["issues"], 0);
        assert_eq!(valid["source"], "EPUB");
        std::io::copy(&mut std::io::repeat(b' ').take(REPORT_LIMIT), &mut file)?;
        check()
    }

    #[cfg(unix)]
    #[test]
    fn linked_reports_are_skipped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sample.nou");
        let link = path.with_extension("nou.review.json");
        let target = dir.path().join("report.json");
        fs::write(
            &target,
            r#"{"source":"input.pdf","counts":{"edition":"e","issues":1}}"#,
        )?;
        std::os::unix::fs::symlink(target, link)?;
        assert!(review(&path, &json!("e")).is_none());
        Ok(())
    }

    #[test]
    fn an_illustration_is_not_a_scan_and_filtering_skips_image_data() -> Result<()> {
        let mut file = tempfile::NamedTempFile::new()?;
        for line in include_str!("../../format/examples/fall.nou")
            .lines()
            .take(4)
        {
            writeln!(file, "{line}")?;
        }
        file.write_all(b"\xffinvalid image data")?;
        assert!(!has_scans(file.path())?);
        Ok(())
    }

    #[test]
    fn filtering_skips_long_prose_and_stops_at_the_first_source_page() -> Result<()> {
        let mut file = tempfile::NamedTempFile::new()?;
        writeln!(
            file,
            r#"{{"type":"block","text":"{}"}}"#,
            "月".repeat(80_000)
        )?;
        writeln!(file, r#"{{"type":"block","source":{{"page":9}}}}"#)?;
        file.write_all(b"\xffinvalid remainder")?;
        assert!(has_scans(file.path())?);
        Ok(())
    }
}
