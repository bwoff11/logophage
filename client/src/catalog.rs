//! On-demand shelf metadata. Raw conversion diagnostics stay on disk.
use anyhow::{Context, Result};
use nou::Book;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};
use unicode_segmentation::UnicodeSegmentation;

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
const PAGE_LIST_LIMIT: usize = 1024;

#[derive(Default)]
struct Review {
    source: Option<String>,
    issues: Option<u64>,
    groups: Vec<Value>,
}

// Diagnostics can contain source paths, URLs, names and extracted text. Only
// fixed descriptions reach the UI. Never echo an unrecognized message.
const DESCRIPTIONS: &[(&str, &str)] = &[
    ("Check uncertain", "Compare uncertain text with the scans."),
    (
        "Compare reflow",
        "Check paragraph breaks and reading order.",
    ),
    ("Check mathematical", "Verify equations against the scans."),
    (
        "Automatic plate",
        "Check the layout of transcribed figures.",
    ),
    ("Image only", "Some page images have no readable text."),
    ("Could not extract", "Text extraction failed on some pages."),
    ("Stylesheet", "Check layout and emphasis after reflow."),
    ("Unsupported <", "Check elements converted to plain text."),
    (
        "Extra vertical spacing",
        "Check stanza and paragraph breaks.",
    ),
    (
        "Skipped non-reading",
        "Some supplementary content was omitted.",
    ),
    (
        "Missing, ambiguous or external image",
        "Some illustrations could not be included.",
    ),
    (
        "Missing, ambiguous or external hyperlink",
        "Some links remain as plain text.",
    ),
    (
        "Duplicate XML ID",
        "Some destinations have duplicate identifiers.",
    ),
    ("Invalid Base64", "Some embedded media could not be read."),
    (
        "Invalid FictionBook language",
        "Check the language of this book.",
    ),
    (
        "Invalid block language",
        "Check the language of individual passages.",
    ),
    (
        "Mixed inline languages",
        "Check passages containing multiple languages.",
    ),
    ("Skipped cover", "The cover could not be included."),
    ("Multiple cover images", "Check which cover was selected."),
    ("An inline image", "Check the placement of illustrations."),
    (
        "Inline annotation crossed",
        "Check emphasis across paragraph breaks.",
    ),
    (
        "Link to an empty section",
        "Some links have no readable destination.",
    ),
    ("Overlapping hyperlink", "Some links remain as plain text."),
    ("Only embedded raster", "Vector graphics may be incomplete."),
    ("Image lacks", "Some image descriptions are placeholders."),
    ("Skipped image", "Some illustrations could not be included."),
    ("Discarded active", "Interactive content was omitted."),
    ("External or invalid", "Some links remain as plain text."),
    ("No unique section", "Some links had no clear destination."),
    ("Unresolved navigation", "Check section destinations."),
    ("Unresolved note", "Some note markers have no linked note."),
    ("Note formatting", "Notes were rendered as plain text."),
    ("Duplicate note", "Check for conflicting note references."),
    ("Complex or frequently", "Long notes open as sections."),
    ("Horizontal rule", "Horizontal dividers were omitted."),
    ("Table cells", "Check the reading order of table cells."),
    ("Data table", "Check the alignment of table columns."),
    ("List markers", "Check list numbering and indentation."),
    ("Combined adjacent", "Check spacing in preformatted text."),
    ("Math", "Check mathematical notation against the source."),
    ("Check paragraph", "Check paragraph and verse breaks."),
    ("Using the filename", "The filename supplied the title."),
    ("Check missing credits", "Author credits are missing."),
    ("No language", "The language could not be identified."),
    ("Further warnings", "The report reached its warning limit."),
];

fn summaries(input: &[u8], issues: Option<u64>) -> Vec<Value> {
    #[derive(Deserialize)]
    struct Details<'a> {
        #[serde(borrow)]
        review: Vec<Warning<'a>>,
    }
    #[derive(Deserialize)]
    struct Warning<'a> {
        #[serde(borrow)]
        message: Cow<'a, str>,
    }
    // The converter records up to 4,096 diagnostics and one overflow notice.
    let Some(expected @ 1..=4097) = issues else {
        return vec![];
    };
    let Ok(Details { review }) = serde_json::from_slice(input) else {
        return vec![];
    };
    if review.len() as u64 != expected || review.iter().any(|w| w.message.trim().is_empty()) {
        return vec![];
    }
    let mut counts = BTreeMap::new();
    for warning in review {
        let message = DESCRIPTIONS
            .iter()
            .find(|(prefix, _)| warning.message.starts_with(prefix))
            .map_or("Other conversion details need review.", |(_, message)| {
                *message
            });
        *counts.entry(message).or_insert(0usize) += 1;
    }
    let mut groups: Vec<_> = counts.into_iter().collect();
    groups.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    groups
        .into_iter()
        .map(|(message, count)| json!({"message":message,"count":count}))
        .collect()
}

fn page_label(source: &Value, number: u64) -> String {
    let label = source["label"].as_str().unwrap_or_default();
    if !label.is_empty()
        && label.len() <= 64
        && label
            .chars()
            .all(|c| c.is_alphanumeric() || " .-–—_()[]#".contains(c))
    {
        label.to_owned()
    } else {
        number.to_string()
    }
}

fn review(path: &Path, edition: &Value) -> Option<Review> {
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
    let mut input = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .ok()?
        .take(REPORT_LIMIT + 1)
        .read_to_end(&mut input)
        .ok()?;
    if input.len() as u64 != meta.len() {
        return None;
    }
    // Check the edition before deserializing warnings. Both passes skip the
    // original page-by-page audit and operate on the same bounded snapshot.
    let report: Report = serde_json::from_slice(&input).ok()?;
    if report.counts.edition != edition.as_str()? {
        return None;
    }
    let source = report.source.as_deref().and_then(|name| {
        let ext = Path::new(name.rsplit(['/', '\\']).next()?)
            .extension()?
            .to_str()?;
        (!ext.is_empty() && ext.len() <= 12 && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then(|| ext.to_ascii_uppercase())
    });
    let issues = report.counts.issues;
    Some(Review {
        source,
        issues,
        groups: summaries(&input, issues),
    })
}

pub fn inspect(path: &Path) -> Result<Value> {
    let book = Book::open(path)?;
    let file = path
        .file_name()
        .context("missing filename")?
        .to_string_lossy();
    let report = review(path, &book.counts["edition"]).unwrap_or_default();
    let mut credits = Vec::new();
    let mut seen = HashSet::new();
    let mut pages = HashSet::new();
    let mut uncertain_pages = vec![];
    let mut words = 0usize;
    let (mut links, mut uncertain, mut reviewed) = (0usize, 0usize, 0usize);
    for row in &book.records {
        if let Some(people) = row["credits"].as_array() {
            credits.extend(people.iter().filter(|person| seen.insert(*person)));
        }
        if row["type"] != "block" {
            continue;
        }
        words += row["text"]
            .as_str()
            .unwrap_or_default()
            .unicode_words()
            .count();
        if let Some(marks) = row["marks"].as_array() {
            links += marks.iter().filter(|m| m["role"] == "link").count();
        }
        let page = &row["source"];
        if let Some(n) = page["page"].as_u64().filter(|n| pages.insert(*n)) {
            match page["status"].as_str() {
                Some("uncertain") => {
                    uncertain += 1;
                    if uncertain_pages.len() < PAGE_LIST_LIMIT {
                        uncertain_pages.push(json!({"page":n,"label":page_label(page, n)}));
                    }
                }
                Some("reviewed") => reviewed += 1,
                _ => {}
            }
        }
    }
    Ok(json!({
        "file":file,"bytes":path.metadata()?.len(),"counts":book.counts,
        "links":links,"uncertain":uncertain,"reviewed":reviewed,"credits":credits,
        "source":report.source,"issues":report.issues,"review":report.groups,
        "uncertain_pages":uncertain_pages,"words":words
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
                "links":2,"uncertain":1,"reviewed":1,"source":"PDF","issues":2,
                "uncertain_pages":[{"page":1,"label":"i"}],"words":5,"review":[]
            })
        );
        Ok(())
    }

    #[test]
    fn warning_groups_omit_source_locations_and_diagnostic_text() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("book.nou");
        fs::write(&path, include_bytes!("../../format/examples/fall.nou"))?;
        let report = json!({
            "source":"private/folder/input.epub","counts":{"edition":"fall.en.1","issues":4},
            "pages":[{"ocr":"private raw text"}],
            "review":[
                {"where":"private/1","message":"Skipped image private.jpg: failed"},
                {"where":"private/2","message":"Stylesheets not applied. Private content."},
                {"where":"private/3","message":"Skipped image C:\\private\\input.png"},
                {"where":"private/4","message":"Raw private text from an unknown warning"}
            ]
        });
        fs::write(path.with_extension("nou.review.json"), report.to_string())?;
        let info = inspect(&path)?;
        assert!(!info.to_string().to_lowercase().contains("private"));
        assert_eq!(info["source"], "EPUB");
        let groups = info["review"].as_array().unwrap();
        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups[0],
            json!({"message":"Some illustrations could not be included.","count":2})
        );
        assert_eq!(info["words"], 1);
        assert_eq!(info["uncertain_pages"], json!([]));
        let bytes = serde_json::to_vec(&report)?;
        for count in [None, Some(0), Some(3), Some(4098)] {
            assert!(summaries(&bytes, count).is_empty());
        }
        Ok(())
    }

    #[test]
    fn page_list_is_bounded_in_reading_order_and_counts_only_transcripts() -> Result<()> {
        let plate = include_str!("../../format/examples/fall.nou");
        let mut file = tempfile::NamedTempFile::new()?;
        for line in plate.lines().take(2) {
            writeln!(file, "{line}")?;
        }
        for index in 0..=PAGE_LIST_LIMIT {
            let page = PAGE_LIST_LIMIT + 1 - index;
            let label = match index {
                0 => "private/scan.jpg".to_owned(),
                1 => "iv".to_owned(),
                2 => "X".repeat(100),
                _ => page.to_string(),
            };
            let mut row = json!({"type":"block","id":format!("p{page}"),"parent":"poem",
                "role":"figure","size":"full","asset":"plate","alt":"Uncounted image description",
                "source":{"page":page,"label":label,"asset":"plate","status":"uncertain"}});
            if index == 0 {
                row["text"] = "Don’t erase e\u{301}lan.".into();
            }
            writeln!(file, "{row}")?;
        }
        for line in plate.lines().skip(3) {
            writeln!(file, "{line}")?;
        }
        let info = inspect(file.path())?;
        assert_eq!(info["words"], 3);
        assert_eq!(info["uncertain"], PAGE_LIST_LIMIT + 1);
        let pages = info["uncertain_pages"].as_array().unwrap();
        assert_eq!(pages.len(), PAGE_LIST_LIMIT);
        assert_eq!(pages[0]["label"], (PAGE_LIST_LIMIT + 1).to_string());
        assert_eq!(pages[1], json!({"page":PAGE_LIST_LIMIT,"label":"iv"}));
        assert_eq!(pages[2]["label"], (PAGE_LIST_LIMIT - 1).to_string());
        assert_eq!(pages.last().unwrap()["page"], 2);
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
            assert_eq!(info["review"], json!([]));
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
