//! One local search at a time. Stream validated records through a bounded
//! result queue, without retaining book text or reading the image appendix.
use crate::library::Library;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::{Arc, Weak, mpsc},
};

const BATCH: usize = 16;
const PREVIEWS: usize = 8;
const RECORD_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    term: String,
    ids: Vec<String>,
}

#[derive(Default)]
pub struct Searches {
    ticket: u64,
    active: Option<Job>,
}

struct Job {
    // Dropping a job releases a blocked send and cancels an in-flight read.
    _owner: Arc<()>,
    queue: mpsc::Receiver<Value>,
    remaining: usize,
}

impl Searches {
    pub fn post(&mut self, library: &Library, path: &str, body: &[u8]) -> Result<Value> {
        if path == "/passages" {
            let request: Request = serde_json::from_slice(body).context("Invalid search.")?;
            ensure!(
                !request.term.trim().is_empty() && request.term.encode_utf16().count() <= 1024,
                "Enter up to 1,024 characters."
            );
            let files = library.search_paths(request.ids)?;
            let remaining = files.len();
            let owner = Arc::new(());
            let active = Arc::downgrade(&owner);
            let (send, queue) = mpsc::sync_channel(BATCH);
            std::thread::Builder::new()
                .name("passages".into())
                .spawn(move || {
                    let phrase = Phrase::new(&request.term);
                    for (id, path) in files {
                        if active.strong_count() == 0 {
                            break;
                        }
                        let result = search(&id, &path, &phrase, &active).unwrap_or_else(|_| {
                            // Never return source paths, invalid records or partial results.
                            json!({"id":id,"total":0,"results":[],"error":true})
                        });
                        if send.send(result).is_err() {
                            break;
                        }
                    }
                })?;
            self.ticket += 1;
            self.active = Some(Job {
                _owner: owner,
                queue,
                remaining,
            });
            return Ok(json!({"id":self.ticket}));
        }

        let action = path.strip_prefix("/passages/").context("Invalid search.")?;
        let id = action.strip_suffix("/cancel").unwrap_or(action);
        ensure!(
            id.parse::<u64>().ok() == Some(self.ticket) && self.active.is_some(),
            "This search is no longer active."
        );
        ensure!(
            serde_json::from_slice::<Value>(body)? == json!({}),
            "Invalid search."
        );
        if id != action {
            self.active = None;
            return Ok(json!({}));
        }
        let job = self.active.as_mut().unwrap();
        let mut books = Vec::new();
        for _ in 0..job.remaining.min(BATCH) {
            match job.queue.try_recv() {
                Ok(book) => books.push(book),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => anyhow::bail!("Search interrupted."),
            }
        }
        job.remaining -= books.len();
        let done = job.remaining == 0;
        if done {
            self.active = None;
        }
        Ok(json!({"done":done,"books":books}))
    }
}

// Like JavaScript /iu, compare one Unicode scalar at a time. Multi-letter
// expansions (ß → ss) would change both ordinals and highlighted text.
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    match c {
        'İ' | 'ı' => c,
        '\u{1fd3}' => 'ΐ',
        '\u{1fe3}' => 'ΰ',
        '\u{fb05}' => '\u{fb06}',
        _ => {
            let mut upper = c.to_uppercase();
            let first = upper.next().unwrap();
            let single = if upper.next().is_none() { first } else { c };
            single.to_lowercase().next().unwrap()
        }
    }
}

// A prefix table keeps repeated literal phrases linear, even on a giant
// single-paragraph book. Keep only the first match and a count per record.
struct Phrase {
    letters: Vec<char>,
    fallback: Vec<usize>,
}

impl Phrase {
    fn new(term: &str) -> Self {
        let letters: Vec<_> = term.chars().map(fold).collect();
        let mut fallback = vec![0; letters.len()];
        for i in 1..letters.len() {
            let mut n = fallback[i - 1];
            while n > 0 && letters[i] != letters[n] {
                n = fallback[n - 1];
            }
            fallback[i] = n + usize::from(letters[i] == letters[n]);
        }
        Self { letters, fallback }
    }

    fn matches(&self, text: &str, active: &Weak<()>) -> Result<(usize, usize)> {
        let (mut n, mut count, mut first_end) = (0, 0, 0);
        let mut check = 65536;
        for (i, c) in text.char_indices() {
            if i >= check {
                ensure!(active.strong_count() != 0, "Cancelled");
                check = i + 65536;
            }
            let letter = fold(c);
            while n > 0 && self.letters[n] != letter {
                n = self.fallback[n - 1];
            }
            n += usize::from(self.letters[n] == letter);
            if n == self.letters.len() {
                if count == 0 {
                    first_end = i + c.len_utf8();
                }
                count += 1;
                n = 0; // Non-overlapping, as in Find in Book.
            }
        }
        Ok((count, first_end))
    }
}

// Keep just the open section path. A note inherits the location of its
// preceding block, including when that block did not match the query.
#[derive(Default)]
struct PreviewLocation {
    sections: Vec<(String, String)>,
    page: Option<String>,
}

impl PreviewLocation {
    fn observe(&mut self, row: &Value) {
        let Some(parent) = row["parent"].as_str() else {
            return;
        };
        while self.sections.last().is_some_and(|(id, _)| id != parent) {
            self.sections.pop();
        }
        if row["type"] == "section" {
            let title = row["title"].as_str().unwrap_or_default();
            self.sections
                .push((row["id"].as_str().unwrap().to_owned(), Self::label(title)));
        } else {
            self.page = row["source"]["label"].as_str().map(Self::label);
        }
    }

    fn label(value: &str) -> String {
        let mut letters = value.chars();
        let mut label: String = letters.by_ref().take(100).collect();
        if letters.next().is_some() {
            label.push('…');
        }
        label
    }

    fn title(&self) -> Option<&str> {
        self.sections
            .iter()
            .rev()
            .map(|(_, title)| title.as_str())
            .find(|s| !s.is_empty())
    }
}

fn search(id: &str, path: &Path, phrase: &Phrase, active: &Weak<()>) -> Result<Value> {
    ensure!(path.symlink_metadata()?.is_file(), "Edition changed");
    let mut input = BufReader::with_capacity(65536, File::open(path)?);
    let mut line = String::new();
    let mut state = nou::validation::State::default();
    let mut results = Vec::new();
    let mut location = PreviewLocation::default();
    let mut total = 0;
    let mut first = true;
    loop {
        ensure!(active.strong_count() != 0, "Cancelled");
        line.clear();
        let limit = if first { 256 * 1024 } else { RECORD_LIMIT };
        let bytes = (&mut input).take(limit + 1).read_line(&mut line)? as u64;
        if bytes == 0 {
            break;
        }
        ensure!(bytes <= limit, "Oversized record");
        let row = nou::json::parse(&line)?;
        if first {
            ensure!(row["id"] == id, "Edition changed");
            first = false;
        }
        if row["type"] == "asset" {
            break;
        }
        state.accept(&row)?;
        if results.len() < PREVIEWS {
            location.observe(&row);
        }
        let Some(text) = row["text"].as_str() else {
            continue;
        };
        let (count, end) = phrase.matches(text, active)?;
        if count > 0 && results.len() < PREVIEWS {
            let start = text[..end]
                .char_indices()
                .rev()
                .nth(phrase.letters.len() - 1)
                .unwrap()
                .0;
            let left = text[..start]
                .char_indices()
                .rev()
                .nth(54)
                .map_or(0, |(i, _)| i);
            let right = text[end..]
                .char_indices()
                .nth(95)
                .map_or(text.len(), |(i, _)| end + i);
            results.push(json!({
                "block":row["id"], "footnote":row["type"]=="note",
                "section":location.title(), "page":location.page,
                "first":total, "count":count, "start":text[..start].encode_utf16().count(),
                "before":&text[left..start],
                "match":&text[start..end],
                "after":&text[end..right],"continues":right<text.len()
            }));
        }
        total += count;
    }
    state.finish(false)?;
    Ok(json!({"id":id,"total":total,"results":results}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{JSON, Reader, Reply};
    use std::{
        fs,
        time::{Duration, Instant},
    };

    const BOOK: &str = include_str!("../../format/examples/last-crossing.nou");
    const ID: &str = "last-crossing.en.1";

    fn run(reader: &mut Reader, term: &str, ids: &[&str]) -> Result<Vec<Value>> {
        let body = serde_json::to_vec(&json!({"term":term,"ids":ids}))?;
        let Reply(200, first, _) = reader.post("/passages", JSON, &body) else {
            anyhow::bail!("Search did not start");
        };
        let path = format!(
            "/passages/{}",
            serde_json::from_slice::<Value>(&first)?["id"]
        );
        let mut books = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let Reply(status, data, _) = reader.post(&path, JSON, b"{}");
            assert_eq!(status, 200);
            let batch: Value = serde_json::from_slice(&data)?;
            let found = batch["books"].as_array().unwrap();
            assert!(found.len() <= BATCH);
            books.extend_from_slice(found);
            if batch["done"] == true {
                return Ok(books);
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn filters_in_shelf_order_and_counts_notes_in_reading_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("a.nou"), BOOK)?;
        fs::write(dir.path().join("b.nou"), BOOK.replace(ID, "hidden"))?;
        fs::write(
            dir.path().join("c.nou"),
            include_str!("../../format/examples/fall.nou"),
        )?;
        fs::write(dir.path().join("a.nou.notes.jsonl"), "bell")?;
        let mut reader = Reader::new(dir.path().to_owned());
        assert_eq!(reader.get("/library").0, 200);
        let books = run(&mut reader, "BeLL", &[ID, "fall.en.1"])?;
        assert_eq!(books.len(), 2);
        assert_eq!(books[0]["id"], ID);
        assert_eq!(books[0]["total"], 3);
        assert_eq!(
            books[0]["results"][1],
            json!({
                "section":"The Landing","page":null,
                "block":"n1","first":1,"count":1,"footnote":true,"start":9,
                "before":"Ring the ","match":"bell","after":" behind the audience.","continues":false
            })
        );
        assert_eq!(books[0]["results"][2]["first"], 2);
        assert_eq!(books[1], json!({"id":"fall.en.1","total":0,"results":[]}));
        assert!(run(&mut reader, "bell", &[])?.is_empty());
        Ok(())
    }

    #[test]
    fn labels_follow_sections_and_notes_without_leaking_previous_pages() {
        let mut place = PreviewLocation::default();
        place.observe(&json!({"type":"section","id":"s","parent":"book","title":"Book I"}));
        place.observe(&json!({"type":"section","id":"a","parent":"s","title":"A landing"}));
        place.observe(&json!({"type":"block","parent":"a","source":{"label":"vii"}}));
        place.observe(&json!({"type":"note","target":{"block":"b1"}}));
        assert_eq!(place.title(), Some("A landing"));
        assert_eq!(place.page.as_deref(), Some("vii"));
        place.observe(&json!({"type":"section","id":"b","parent":"s"}));
        place.observe(&json!({"type":"block","parent":"b"}));
        assert_eq!(place.title(), Some("Book I"));
        assert!(place.page.is_none());
        place.observe(&json!({"type":"section","id":"c","parent":"book","title":"海".repeat(300)}));
        assert_eq!(place.title().unwrap().chars().count(), 101);
        assert!(place.title().unwrap().ends_with('…'));
    }

    #[test]
    fn unicode_literal_snippets_and_nonoverlapping_matches() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let text = format!(
            "{}Σςſ [a.b]?{}ΣΣs [A.B]?",
            "🌙".repeat(78),
            "月".repeat(100)
        );
        fs::write(
            dir.path().join("a.nou"),
            BOOK.replace("Then why is the bell getting closer?", &text),
        )?;
        let mut reader = Reader::new(dir.path().to_owned());
        reader.get("/library");
        let books = run(&mut reader, "σσs [A.B]?", &[ID])?;
        let row = &books[0]["results"][0];
        assert_eq!(row["count"], 2);
        assert_eq!(row["block"], "b5");
        assert_eq!(row["start"], 156);
        assert_eq!(row["before"], "🌙".repeat(55));
        assert_eq!(row["match"], "Σςſ [a.b]?");
        assert_eq!(row["after"], "月".repeat(95));
        assert_eq!(row["continues"], true);
        let owner = Arc::new(());
        let active = Arc::downgrade(&owner);
        for (text, term, count) in [
            ("aaAaA", "aa", 2),
            ("aaaab", "aaab", 1),
            ("ß ẞ SS", "ß", 2),
            ("Kk", "K", 2),
            ("Iıİi", "i", 2),
            ("µΜμ", "μ", 3),
            ("A.B AXB", "a.b", 1),
        ] {
            assert_eq!(Phrase::new(term).matches(text, &active)?.0, count);
        }
        Ok(())
    }

    #[test]
    fn bounds_previews_and_omits_partial_hits_from_broken_editions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut large = BOOK.to_owned();
        for i in 0..25 {
            large.push_str(&format!(r#"{{"type":"block","id":"extra{i}","parent":"landing","role":"line","text":"bell bell"}}"#));
            large.push('\n');
        }
        fs::write(dir.path().join("large.nou"), large)?;
        fs::write(
            dir.path().join("bad.nou"),
            BOOK.replace(ID, "bad") + "not json\n",
        )?;
        fs::write(dir.path().join("changed.nou"), BOOK.replace(ID, "changed"))?;
        let mut reader = Reader::new(dir.path().to_owned());
        reader.get("/library");
        fs::write(dir.path().join("changed.nou"), BOOK)?;
        let books = run(&mut reader, "bell", &["bad", ID, "changed"])?;
        assert_eq!(
            books[0],
            json!({"id":"bad","total":0,"results":[],"error":true})
        );
        assert_eq!(books[1]["total"], 53);
        assert_eq!(books[1]["results"].as_array().unwrap().len(), PREVIEWS);
        assert_eq!(books[2]["error"], true);
        Ok(())
    }

    #[test]
    fn invalid_requests_and_stale_tickets_cannot_replace_or_cancel_a_search() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("a.nou"), BOOK)?;
        let library = Library::from_dir(dir.path());
        let mut searches = Searches::default();
        let request = serde_json::to_vec(&json!({"term":"bell","ids":[ID]}))?;
        searches.post(&library, "/passages", &request)?;
        let first = Arc::downgrade(&searches.active.as_ref().unwrap()._owner);
        for bad in [
            json!({"ids":[ID],"term":" "}),
            json!({"ids":[ID],"term":"🌙".repeat(513)}),
            json!({"ids":[ID,ID],"term":"bell"}),
            json!({"ids":["../a.nou"],"term":"bell"}),
            json!({"ids":[ID],"term":"bell","path":"a.nou"}),
        ] {
            assert!(
                searches
                    .post(&library, "/passages", &serde_json::to_vec(&bad)?)
                    .is_err()
            );
        }
        assert_eq!(first.strong_count(), 1);
        searches.post(&library, "/passages", &request)?;
        assert_eq!(first.strong_count(), 0);
        assert!(
            Phrase::new("e")
                .matches(&"e".repeat(100_000), &first)
                .is_err()
        );
        assert!(
            searches
                .post(&library, "/passages/1/cancel", b"{}")
                .is_err()
        );
        searches.post(&library, "/passages/2/cancel", b"{}")?;
        assert!(searches.post(&library, "/passages/2", b"{}").is_err());
        Ok(())
    }
}
