//! Private annotations, one JSON object per line beside the immutable edition.
//! The version covers the exact bytes, including edits made outside Logophage.
use anyhow::{Context, Result, ensure};
use nou::{Book, anchors, validation};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{ErrorKind, Read, Write},
    path::Path,
};

const LIMIT: usize = 4 * 1024 * 1024;
const TOO_LARGE: &str = "The notebook exceeds 4 MiB.";
const CONFLICT: &str =
    "Another window saved this notebook. Copy your edits, then reload Logophage.";
const BUSY: &str = "Another window is saving this notebook. Try again in a moment.";

fn version(bytes: &[u8]) -> String {
    format!("v1-{:x}", Sha256::digest(bytes))
}

fn directory(book: &Book) -> Result<&Path> {
    let dir = book
        .path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let meta = book.path.symlink_metadata()?;
    ensure!(
        crate::direct_entry(&dir.symlink_metadata()?)
            && crate::direct_entry(&meta)
            && meta.is_file(),
        "Opening a notebook through a linked file or folder is disabled."
    );
    Ok(dir)
}

fn load(path: &Path) -> Result<Option<String>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        crate::direct_entry(&meta) && meta.is_file(),
        "Expected a local notebook file."
    );
    ensure!(meta.len() <= LIMIT as u64, TOO_LARGE);
    let mut text = String::new();
    File::open(path)?
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut text)?;
    ensure!(text.len() <= LIMIT, TOO_LARGE);
    Ok(Some(text))
}

fn validate(book: &Book, notes: &[Value]) -> Result<()> {
    if notes.is_empty() {
        return Ok(());
    }
    let blocks: HashMap<_, _> = book
        .records
        .iter()
        .filter(|row| row["type"] == "block")
        .filter_map(|row| Some((row["id"].as_str()?, row["text"].as_str()?)))
        .collect();
    let mut seen = HashSet::new();
    for note in notes {
        ensure!(
            note.as_object().is_some_and(|obj| obj.len() == 4),
            "Invalid annotation fields."
        );
        let id = note["id"].as_str().context("Missing annotation ID.")?;
        ensure!(
            (1..=128).contains(&id.len())
                && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
            "Invalid annotation ID."
        );
        ensure!(seen.insert(id), "Duplicate annotation ID.");
        ensure!(
            matches!(note["color"].as_str(), Some("gold" | "mint" | "iris")),
            "Unknown highlight color."
        );
        let text = note["text"].as_str().context("Missing note text.")?;
        ensure!(
            text.encode_utf16().count() <= 4000,
            "Keep notes within 4,000 characters."
        );
        let citations = note["citations"].as_array().context("Missing citations.")?;
        ensure!(
            (1..=256).contains(&citations.len()),
            "Select between 1 and 256 passages."
        );
        for citation in citations {
            validation::citation(citation)?;
            ensure!(
                citation["edition"] == book.records[0]["id"],
                "A highlight belongs to a different edition."
            );
            let passage = blocks
                .get(citation["block"].as_str().unwrap())
                .context("Unknown passage.")?;
            anchors::locate(passage, citation)
                .context("A highlight no longer matches its passage.")?;
        }
    }
    Ok(())
}

fn parse(book: &Book, text: &str) -> Result<Vec<Value>> {
    let notes = text
        .lines()
        .map(nou::json::parse)
        .collect::<Result<Vec<_>, _>>()?;
    validate(book, &notes)?;
    Ok(notes)
}

pub fn read(book: &Book) -> Result<Value> {
    directory(book)?;
    let text = load(&book.path.with_extension("nou.notes.jsonl"))?.unwrap_or_default();
    let mut result = json!({"version":version(text.as_bytes())});
    result["notes"] = Value::Array(parse(book, &text)?);
    Ok(result)
}

// The notebook itself cannot be the lock: its inode changes on each save.
// Both guards are released by the OS if the writer unexpectedly exits.
#[cfg(windows)]
fn guard(book: &Book) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(book.path.with_extension("nou.notes.lock"))
        .context(BUSY)
}

#[cfg(unix)]
fn guard(book: &Book) -> Result<File> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let file = File::open(&book.path)?;
    // SAFETY: This is a live file descriptor. The advisory lock belongs to
    // this read-only handle and never changes the edition or blocks readers.
    if unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) } != 0 {
        return Err(std::io::Error::last_os_error()).context(BUSY);
    }
    Ok(file)
}

pub fn write(book: &Book, body: &[u8]) -> Result<Value> {
    ensure!(body.len() <= LIMIT, TOO_LARGE);
    let mut request = nou::json::parse(std::str::from_utf8(body)?)?;
    ensure!(
        request.as_object().is_some_and(|obj| obj.len() == 2) && request["version"].is_string(),
        "Invalid notebook request."
    );
    let notes = request["notes"]
        .as_array()
        .context("Missing annotations.")?;
    validate(book, notes)?;
    let mut data = Vec::new();
    for note in notes {
        serde_json::to_writer(&mut data, note)?;
        data.push(b'\n');
        ensure!(data.len() <= LIMIT, TOO_LARGE);
    }

    let path = book.path.with_extension("nou.notes.jsonl");
    let dir = directory(book)?;
    let _guard = guard(book)?;
    ensure!(
        Book::header(&book.path)?["id"] == book.records[0]["id"],
        "The edition changed. Reopen the book."
    );
    let previous = load(&path)?;
    let text = previous.as_deref().unwrap_or_default();
    ensure!(request["version"] == version(text.as_bytes()), CONFLICT);
    parse(book, text)
        .context("The existing notebook is invalid. Its contents have been preserved.")?;
    if text.as_bytes() != data {
        let mut tmp = tempfile::Builder::new()
            .prefix(".logophage.nou.notes.")
            .tempfile_in(dir)?;
        tmp.write_all(&data)?;
        tmp.as_file().sync_all()?;
        if previous.is_some() {
            ensure!(load(&path)? == previous, CONFLICT);
            tmp.persist(&path)?;
        } else {
            tmp.persist_noclobber(&path)?;
        }
    }
    request["version"] = version(&data).into();
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> Result<(tempfile::TempDir, Book)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Crossing.nou");
        fs::write(
            &path,
            include_bytes!("../../format/examples/last-crossing.nou"),
        )?;
        Ok((dir, Book::open(&path)?))
    }

    fn note(id: &str) -> Value {
        json!({"id":id,"color":"gold","text":"A second bell.\n月",
        "citations":[
            {"edition":"last-crossing.en.1","block":"b1","quote":"bell"},
            {"edition":"last-crossing.en.1","block":"b2","quote":"Stay","prefix":"Stay. "}
        ]})
    }

    fn save(book: &Book, request: &Value) -> Result<Value> {
        write(book, &serde_json::to_vec(request)?)
    }

    #[test]
    fn notebook_round_trip_keeps_one_raw_record_per_line_and_never_edits_book() -> Result<()> {
        let (dir, book) = fixture()?;
        let file = dir.path().join("Crossing.nou.notes.jsonl");
        let mut request = read(&book)?;
        assert_eq!(request["notes"], json!([]));
        assert!(!file.exists());
        request["notes"] = json!([note("1-A"), note("2-B")]);
        request["notes"][1]["color"] = "mint".into();
        request["notes"][1]["text"] = "".into();
        let saved = save(&book, &request)?;
        assert_ne!(request["version"], saved["version"]);
        let rows = fs::read_to_string(&file)?
            .lines()
            .map(nou::json::parse)
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(Value::Array(rows), request["notes"]);
        let reopened = Book::open(&book.path)?;
        assert_eq!(read(&reopened)?, saved);
        let mut next = saved;
        next["notes"] = json!([]);
        let cleared = save(&book, &next)?;
        assert_eq!(read(&book)?, cleared);
        assert!(fs::read(&file)?.is_empty());
        assert_eq!(
            fs::read(&book.path)?,
            include_bytes!("../../format/examples/last-crossing.nou")
        );
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn another_writer_or_stale_version_cannot_replace_changes() -> Result<()> {
        let (_dir, book) = fixture()?;
        let second = Book::open(&book.path)?;
        let mut first = read(&book)?;
        let mut other = read(&second)?;
        first["notes"] = json!([note("A")]);
        other["notes"] = json!([note("B")]);
        {
            let _guard = guard(&book)?;
            assert_eq!(save(&second, &other).unwrap_err().to_string(), BUSY);
        }
        let saved = save(&book, &first)?;
        assert_eq!(save(&second, &other).unwrap_err().to_string(), CONFLICT);
        assert_eq!(read(&second)?, saved);
        let file = book.path.with_extension("nou.notes.jsonl");
        let edited = fs::read_to_string(&file)?.replace('\n', "\r\n");
        fs::write(&file, &edited)?;
        assert_eq!(save(&book, &saved).unwrap_err().to_string(), CONFLICT);
        assert_eq!(fs::read_to_string(file)?, edited);
        Ok(())
    }

    #[test]
    fn concurrent_windows_publish_only_one_revision() -> Result<()> {
        use std::{sync::Barrier, thread};
        let (_dir, book) = fixture()?;
        let base = read(&book)?;
        let ready = Barrier::new(2);
        let save_now = |id| {
            let mut request = base.clone();
            request["notes"] = json!([note(id)]);
            ready.wait();
            save(&book, &request)
        };
        let (a, b) = thread::scope(|scope| {
            let other = scope.spawn(|| save_now("a"));
            (save_now("b"), other.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(read(&book)?, a.or(b)?);
        Ok(())
    }

    #[test]
    fn bad_selectors_ids_limits_and_malformed_data_are_rejected_before_publication() -> Result<()> {
        let (_dir, book) = fixture()?;
        let path = book.path.with_extension("nou.notes.jsonl");
        let mut request = read(&book)?;
        let mut bad = note("A");
        for (pointer, value) in [
            ("/citations/0/edition", json!("another.edition")),
            ("/citations/0/block", json!("landing")),
            ("/citations/0/quote", json!("Stay")),
            (
                "/citations/1",
                json!({"edition":"last-crossing.en.1","block":"b2","quote":"Stay"}),
            ),
            ("/citations", json!([])),
            ("/color", json!("blue")),
            ("/id", json!("../A")),
            ("/text", json!("🌗".repeat(2001))),
        ] {
            *bad.pointer_mut(pointer).unwrap() = value;
            request["notes"] = json!([bad]);
            assert!(save(&book, &request).is_err(), "{pointer}");
            bad = note("A");
        }
        request["notes"] = json!([note("same"), note("same")]);
        assert!(save(&book, &request).is_err());
        assert!(write(&book, &vec![b' '; LIMIT + 1]).is_err());
        assert!(!path.exists());
        for data in ["bad JSON", "\n", "{\"id\":\"a\",\"id\":\"b\"}\n"] {
            fs::write(&path, data)?;
            assert!(read(&book).is_err());
            let request = json!({"version":version(data.as_bytes()),"notes":[]});
            assert!(save(&book, &request).is_err());
            assert_eq!(fs::read_to_string(&path)?, data);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn linked_notebooks_are_never_followed_or_replaced() -> Result<()> {
        let (dir, book) = fixture()?;
        let mut request = read(&book)?;
        request["notes"] = json!([note("A")]);
        let other = dir.path().join("other");
        fs::write(&other, "")?;
        let path = book.path.with_extension("nou.notes.jsonl");
        std::os::unix::fs::symlink(&other, &path)?;
        assert!(read(&book).is_err());
        assert!(save(&book, &request).is_err());
        assert!(path.is_symlink());
        assert!(fs::read(&other)?.is_empty());
        Ok(())
    }
}
