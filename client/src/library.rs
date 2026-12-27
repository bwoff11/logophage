//! A shelf caches headers and, at most, the one currently open edition.
use crate::{catalog, notes};
use anyhow::{Context, Result, bail};
use nou::Book;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

struct Edition {
    path: PathBuf,
    header: Value,
}

type ScanIndex = OnceLock<Vec<(String, bool)>>;

#[derive(Default)]
pub struct Library {
    editions: Vec<Edition>,
    current: Option<(usize, Book)>,
    problems: Vec<String>,
    scans: Option<Arc<ScanIndex>>,
}

#[derive(serde::Serialize)]
struct Pages<'a> {
    records: &'a [Value],
    dimensions: BTreeMap<&'a str, (u64, u64)>,
    notebook: Option<Value>,
}

impl<'a> From<&'a Book> for Pages<'a> {
    fn from(book: &'a Book) -> Self {
        let dimensions = book
            .assets
            .iter()
            .map(|(id, asset)| {
                (
                    id.as_str(),
                    (
                        asset.meta["width"].as_u64().unwrap(),
                        asset.meta["height"].as_u64().unwrap(),
                    ),
                )
            })
            .collect();
        Self {
            records: &book.records,
            dimensions,
            // An invalid private notebook must never prevent opening the edition.
            notebook: notes::read(book).ok(),
        }
    }
}
impl Library {
    fn list(folder: &Path, problems: &mut Vec<String>) -> Vec<Edition> {
        let mut items = vec![];
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|ty| ty.is_file())
                || !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("nou"))
            {
                continue;
            }
            let mut header = match Book::header(&path) {
                Ok(header) => header,
                Err(e) => {
                    problems.push(format!("{} · {e}", entry.file_name().to_string_lossy()));
                    continue;
                }
            };
            if path
                .with_extension("nou.notes.jsonl")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                header["hasNotes"] = Value::Bool(true);
            }
            items.push(Edition { path, header });
        }
        items
    }
    pub fn from_dir(folder: &Path) -> Self {
        let mut problems = Vec::new();
        let mut items = Self::list(folder, &mut problems);
        // Keep prior editions available for citations outside the active shelf.
        // Only explicitly archived editions of the same work can supply progress.
        let previous = folder.join("previous");
        if previous.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            let mut history = Self::list(&previous, &mut Vec::new());
            history.sort_by_cached_key(|e| {
                std::cmp::Reverse(e.path.metadata().and_then(|m| m.modified()).ok())
            });
            let mut by_work: HashMap<&str, Vec<Value>> = HashMap::new();
            for old in &history {
                by_work
                    .entry(old.header["work"].as_str().unwrap())
                    .or_default()
                    .push(old.header["id"].clone());
            }
            // A file may still be open in another window. Suppress its archived
            // copy only when a replacement for that work is actually present.
            let archived = |item: &Edition| {
                by_work
                    .get(item.header["work"].as_str().unwrap())
                    .is_some_and(|ids| ids.contains(&item.header["id"]))
            };
            let updated: HashSet<_> = items
                .iter()
                .filter(|item| !archived(item))
                .map(|item| item.header["work"].as_str().unwrap().to_owned())
                .collect();
            items.retain(|item| {
                !archived(item) || !updated.contains(item.header["work"].as_str().unwrap())
            });
            for item in &mut items {
                if !archived(item) {
                    if let Some(ids) = by_work.get(item.header["work"].as_str().unwrap()) {
                        item.header["history"] = Value::Array(ids.clone());
                    }
                }
            }
        }
        items.sort_by_cached_key(|e| {
            (
                e.header["title"].as_str().unwrap().to_lowercase(),
                e.path.clone(),
            )
        });
        let mut ids = HashSet::new();
        items.retain(|item| {
            if ids.insert(item.header["id"].as_str().unwrap().to_owned()) {
                true
            } else {
                problems.push(format!(
                    "{} · duplicate edition ID",
                    item.path.file_name().unwrap().to_string_lossy()
                ));
                false
            }
        });
        Self {
            editions: items,
            current: None,
            problems,
            scans: None,
        }
    }
    // A new import can shift every shelf position. The UI uses edition IDs.
    // Keep numeric positions available to local tools inspecting one snapshot.
    fn index(&self, key: &str) -> Result<usize> {
        if let Some(id) = key.strip_prefix('@') {
            return self
                .editions
                .iter()
                .position(|ed| ed.header["id"] == id)
                .context("unknown edition");
        }
        Ok(key.parse()?)
    }
    fn open(&mut self, index: usize) -> Result<&Book> {
        if self.current.as_ref().is_none_or(|(i, _)| *i != index) {
            let edition = self.editions.get(index).context("unknown book")?;
            let book = Book::open(&edition.path)?;
            anyhow::ensure!(
                book.records[0]["id"] == edition.header["id"],
                "Edition changed. Refresh the library."
            );
            self.current = Some((index, book));
        }
        Ok(&self.current.as_ref().unwrap().1)
    }
    /// Validate the original JSON with the same shape and exact text rules
    /// used by the CLI, then translate the matched byte position for the DOM.
    pub fn locate(&mut self, body: &[u8]) -> Result<Value> {
        let selector = nou::json::read(body).context("Paste a single JSON citation.")?;
        nou::validation::citation(&selector)?;
        let edition = selector["edition"]
            .as_str()
            .context("Missing edition ID.")?;
        let index = self
            .index(&format!("@{edition}"))
            .context("This edition is not in your library.")?;
        let book = self.open(index)?;
        let block = book
            .records
            .iter()
            .find(|b| b["type"] == "block" && b["id"] == selector["block"])
            .context("No such block in this edition.")?;
        let text = block["text"].as_str().context("That block has no text.")?;
        let hit = nou::anchors::locate(text, &selector)?;
        Ok(serde_json::json!({"edition":edition,"block":block["id"],
            "start":text[..hit.start].encode_utf16().count(),"quote":selector["quote"]}))
    }

    pub fn save_notes(&mut self, key: &str, body: &[u8]) -> Result<Value> {
        let index = self.index(key)?;
        notes::write(self.open(index)?, body)
    }
    // Resolve only the filtered shelf, preserving its order. A search never
    // accepts paths or numeric positions that could shift during an import.
    pub fn search_paths(&self, ids: Vec<String>) -> Result<Vec<(String, PathBuf)>> {
        let mut shelf: HashMap<_, _> = self
            .editions
            .iter()
            .map(|e| (e.header["id"].as_str().unwrap(), &e.path))
            .collect();
        ids.into_iter()
            .map(|id| {
                let path = shelf
                    .remove(id.as_str())
                    .context("Unknown or duplicate edition. Refresh the library.")?;
                Ok((id, path.clone()))
            })
            .collect()
    }
    // A text-only book may need a full read. Return JSON null while a single
    // worker indexes this snapshot so opening books and saving notes can proceed.
    fn scans(&mut self) -> Result<Vec<u8>> {
        if self.editions.is_empty() {
            return Ok(b"[]".to_vec());
        }
        if let Some(index) = &self.scans {
            return Ok(serde_json::to_vec(&index.get())?);
        }
        let files: Vec<_> = self
            .editions
            .iter()
            .map(|e| (e.header["id"].as_str().unwrap().to_owned(), e.path.clone()))
            .collect();
        let index = Arc::new(ScanIndex::new());
        let pending = Arc::downgrade(&index);
        std::thread::Builder::new()
            .name("scan-index".into())
            .spawn(move || {
                let mut items = Vec::with_capacity(files.len());
                for (id, path) in files {
                    // Refresh discards the old shelf and its pending result.
                    if pending.strong_count() == 0 {
                        return;
                    }
                    items.push((id, catalog::has_scans(&path).unwrap_or(false)));
                }
                if let Some(index) = pending.upgrade() {
                    let _ = index.set(items);
                }
            })?;
        self.scans = Some(index);
        Ok(b"null".to_vec())
    }
    pub fn route(&mut self, path: &str) -> Result<(Vec<u8>, &'static str)> {
        let answer = match path {
            "/library/issues" => (serde_json::to_vec(&self.problems)?, "application/json"),
            "/scans" => (self.scans()?, "application/json"),
            p if p.starts_with("/notes/@") => {
                let index = self.index(&p["/notes/".len()..])?;
                let notebook = notes::read(self.open(index)?)?;
                (serde_json::to_vec(&notebook)?, "application/json")
            }
            p if p.starts_with("/inspect/") => {
                let index = self.index(&p["/inspect/".len()..])?;
                let edition = self.editions.get(index).context("unknown book")?;
                (
                    serde_json::to_vec(&catalog::inspect(&edition.path)?)?,
                    "application/json",
                )
            }
            "/library" => (
                serde_json::to_vec(&self.editions.iter().map(|i| &i.header).collect::<Vec<_>>())?,
                "application/json",
            ),
            _ => {
                let mut parts = path
                    .strip_prefix("/book/")
                    .context("unknown route")?
                    .split('/');
                let index = self.index(parts.next().context("missing index")?)?;
                let e = self.editions.get(index).context("unknown book")?;
                let key = parts.next();
                if parts.next().is_some() {
                    bail!("unknown resource");
                }
                if let Some(id) = key {
                    if e.header["cover"] == id
                        && self.current.as_ref().is_none_or(|(i, _)| *i != index)
                    {
                        return Book::preview(&e.path, id);
                    }
                }
                let book = self.open(index)?;
                match key {
                    None => (serde_json::to_vec(&Pages::from(book))?, "application/json"),
                    Some(id) => book.image(id)?,
                }
            }
        };
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shelf_notebooks_require_an_edition_and_revalidate_each_read() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("crossing.nou");
        fs::write(
            &path,
            include_str!("../../format/examples/last-crossing.nou"),
        )?;
        let mut shelf = Library::from_dir(dir.path());
        let endpoint = "/notes/@last-crossing.en.1";
        let first: Value = serde_json::from_slice(&shelf.route(endpoint)?.0)?;
        assert_eq!(first["notes"], json!([]));
        assert!(shelf.route("/notes/0").is_err());
        assert!(shelf.route("/notes/@missing").is_err());
        let note = json!({
            "id":"12345678123456781234567812345678", "color":"gold", "text":"A sound",
            "citations":[{"edition":"last-crossing.en.1","block":"b1","quote":"bell"}]
        });
        let request = json!({"version": first["version"], "notes": [note]});
        let saved = shelf.save_notes("@last-crossing.en.1", &serde_json::to_vec(&request)?)?;
        let read: Value = serde_json::from_slice(&shelf.route(endpoint)?.0)?;
        assert_eq!(read, saved);
        assert_ne!(read["version"], first["version"]);
        fs::write(path.with_extension("nou.notes.jsonl"), b"{}\n")?;
        assert!(shelf.route(endpoint).is_err());
        assert!(shelf.route("/book/@last-crossing.en.1").is_ok());
        Ok(())
    }

    #[test]
    fn scan_index_is_lazy_and_scoped_to_a_shelf_snapshot() -> Result<()> {
        use std::time::{Duration, Instant};

        fn results(shelf: &mut Library) -> Result<Value> {
            let start = Instant::now();
            loop {
                let result: Value = serde_json::from_slice(&shelf.route("/scans")?.0)?;
                if !result.is_null() {
                    return Ok(result);
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        let dir = tempfile::tempdir()?;
        let folder = dir.path();
        assert_eq!(Library::from_dir(folder).route("/scans")?.0, b"[]");
        let art = include_str!("../../format/examples/fall.nou");
        let scanned = art.replace(
            r#""role":"figure""#,
            r#""role":"figure","source":{"asset":"plate","page":1,"label":"i","status":"reviewed"}"#,
        );
        fs::write(folder.join("fall.nou"), scanned)?;
        fs::write(
            folder.join("contents.nou"),
            include_str!("../../format/examples/contents.nou"),
        )?;
        let mut shelf = Library::from_dir(folder);
        assert!(shelf.scans.is_none());
        assert_eq!(shelf.route("/scans")?.0, b"null");
        shelf.route("/book/@crossing.en.2")?;
        let expected = json!([["crossing.en.2", false], ["fall.en.1", true]]);
        assert_eq!(results(&mut shelf)?, expected);
        fs::write(folder.join("fall.nou"), art)?;
        assert_eq!(results(&mut shelf)?, expected);
        let mut fresh = Library::from_dir(folder);
        assert_eq!(
            results(&mut fresh)?,
            json!([["crossing.en.2", false], ["fall.en.1", false]])
        );
        Ok(())
    }

    #[test]
    fn citation_jump_requires_the_exact_edition_and_disambiguates_utf16() -> Result<()> {
        let root = tempfile::tempdir()?;
        fs::write(
            root.path().join("sample.nou"),
            concat!(
                "{\"type\":\"edition\",\"nou\":\"0.1\",\"id\":\"sample.1\",\"work\":\"sample\",\"lang\":\"en\",\"title\":\"Sample\",\"credits\":[{\"role\":\"author\",\"name\":\"A. Example\"}]}\n",
                "{\"type\":\"section\",\"id\":\"s1\",\"parent\":\"sample.1\",\"role\":\"chapter\",\"title\":\"One\"}\n",
                "{\"type\":\"block\",\"id\":\"b1\",\"parent\":\"s1\",\"role\":\"paragraph\",\"text\":\"Yes 🌒 Yes\"}\n"
            ),
        )?;
        let mut library = Library::from_dir(root.path());
        let query = |prefix: &str| serde_json::json!({"edition":"sample.1","block":"b1","quote":"Yes","prefix":prefix});
        let exact = query("🌒 ").to_string();
        assert_eq!(library.locate(exact.as_bytes())?["start"], 7);
        for bad in [
            query("wrong ").to_string(),
            exact.replace("sample.1", "sample.2"),
            exact.replace("b1", "b9"),
            r#"{"edition":"sample.1","block":"b1","quote":"Yes"}"#.into(),
            r#"{"edition":"sample.1","block":"b1","quote":"X","quote":"🌒"}"#.into(),
        ] {
            assert!(library.locate(bad.as_bytes()).is_err());
        }
        Ok(())
    }

    #[test]
    fn prior_edition_is_hidden_only_after_replacement_is_present() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("previous");
        fs::create_dir(&archive)?;
        let old = include_str!("../../format/examples/contents.nou");
        fs::write(dir.path().join("old.nou"), old)?;
        fs::write(archive.join("archived.nou"), old)?;
        assert_eq!(Library::from_dir(dir.path()).editions.len(), 1);
        fs::write(
            dir.path().join("new.nou"),
            old.replace("crossing.en.2", "crossing.en.3"),
        )?;
        let mut shelf = Library::from_dir(dir.path());
        assert_eq!(shelf.editions.len(), 1);
        let ed = &shelf.editions[0];
        assert_eq!(ed.header["id"], "crossing.en.3");
        assert_eq!(ed.header["history"], json!(["crossing.en.2"]));
        assert!(shelf.route("/inspect/0").is_ok());
        assert!(shelf.current.is_none());
        assert!(shelf.route("/book/0").is_ok());
        assert!(shelf.route("/book/0/unknown").is_err());
        Ok(())
    }

    #[test]
    fn refreshing_keeps_ids_stable_and_reports_bad_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = include_str!("../../format/examples/contents.nou");
        fs::write(dir.path().join("one.nou"), old)?;
        fs::write(dir.path().join("two.nou"), old)?;
        fs::write(dir.path().join("broken.nou"), "???")?;
        let mut shelf = Library::from_dir(dir.path());
        assert_eq!(shelf.problems.len(), 2);
        let original = shelf.route("/book/@crossing.en.2")?.0;
        fs::write(
            dir.path().join("first.nou"),
            include_str!("../../format/examples/fall.nou").replace("\"Fall\"", "\"A\""),
        )?;
        let mut shelf = Library::from_dir(dir.path());
        assert_eq!(original, shelf.route("/book/@crossing.en.2")?.0);
        assert_ne!(original, shelf.route("/book/0")?.0);
        Ok(())
    }
}
