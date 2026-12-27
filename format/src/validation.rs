use crate::anchors::locate;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn shape(obj: &Value, required: &[&str], extra: &[&str]) -> Result<()> {
    let map = obj.as_object().context("expected a JSON object")?;
    for key in required {
        ensure!(map.contains_key(*key), "missing {key}");
    }
    for (key, value) in map {
        ensure!(
            required.contains(&key.as_str()) || extra.contains(&key.as_str()),
            "unexpected key {key}"
        );
        let valid = match key.as_str() {
            "marks" | "credits" => value.is_array(),
            "target" | "source" => value.is_object(),
            "width" | "height" | "bytes" | "page" => value.as_u64().is_some_and(|n| n > 0),
            _ => {
                let s = value
                    .as_str()
                    .with_context(|| format!("expected string {key}"))?;
                match key.as_str() {
                    "id" | "parent" | "block" | "work" | "asset" | "cover" | "start"
                    | "edition" | "to" => {
                        s.len() <= 128
                            && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                            && s.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    }
                    "role" => {
                        s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                            && s.bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    }
                    "lang" => {
                        let mut parts = s.split('-');
                        let first = parts.next().unwrap();
                        (2..=8).contains(&first.len())
                            && first.bytes().all(|b| b.is_ascii_alphabetic())
                            && parts.all(|p| {
                                (1..=8).contains(&p.len())
                                    && p.bytes().all(|b| b.is_ascii_alphanumeric())
                            })
                    }
                    "name" | "alt" | "label" | "title" | "speaker" => !s.trim().is_empty(),
                    _ => !s.is_empty(),
                }
            }
        };
        ensure!(valid, "invalid {key}");
    }
    if let Some(credits) = obj["credits"].as_array() {
        for author in credits {
            shape(author, &["role", "name"], &[])?;
        }
    }
    Ok(())
}

pub fn header(row: &Value) -> Result<()> {
    ensure!(
        row["type"] == "edition" && row["nou"] == "0.1",
        "expected a Noumenon 0.1 edition header"
    );
    shape(
        row,
        &["type", "nou", "id", "work", "title", "lang", "credits"],
        &["start", "cover"],
    )
}

pub fn citation(row: &Value) -> Result<()> {
    shape(row, &["edition", "block", "quote"], &["prefix", "suffix"])
}

pub(crate) fn asset(row: &Value) -> Result<()> {
    shape(
        row,
        &["type", "id", "mime", "width", "height", "bytes"],
        &[],
    )?;
    ensure!(
        row["type"] == "asset" && matches!(row["mime"].as_str(), Some("image/jpeg" | "image/png")),
        "invalid image type"
    );
    let pixels = row["width"]
        .as_u64()
        .unwrap()
        .saturating_mul(row["height"].as_u64().unwrap());
    ensure!(pixels <= 90_000_000, "image exceeds 90 megapixels");
    ensure!(
        row["bytes"].as_u64().unwrap() <= 512 * 1024 * 1024,
        "image exceeds 512 MiB"
    );
    Ok(())
}

#[derive(Default)]
pub struct State {
    ids: HashSet<String>,
    section_ids: HashSet<String>,
    links: HashSet<String>,
    path: Vec<(String, usize)>,
    pages: HashMap<u64, Value>,
    edition: String,
    start: Option<String>,
    last: Option<(String, String)>,
    needed: HashSet<String>,
    pub media: bool,
    pub blocks: usize,
    pub sections: usize,
    pub notes: usize,
}

impl State {
    pub fn accept(&mut self, row: &Value) -> Result<()> {
        let id = row["id"].as_str().context("missing id")?;
        ensure!(self.ids.insert(id.to_owned()), "duplicate id {id}");
        if self.edition.is_empty() {
            header(row)?;
            self.edition = id.into();
            self.start = row["start"].as_str().map(String::from);
            if let Some(cover) = row["cover"].as_str() {
                self.needed.insert(cover.into());
            }
            return Ok(());
        }
        if row["type"] == "asset" {
            asset(row)?;
            ensure!(self.needed.remove(id), "unreferenced asset {id}");
            self.media = true;
            return Ok(());
        }
        ensure!(!self.media, "text after image appendix");
        if row["type"] == "note" {
            shape(row, &["type", "id", "role", "target", "text"], &["lang"])?;
            let target = &row["target"];
            shape(target, &["block", "quote"], &["prefix", "suffix"])?;
            let (key, text) = self.last.as_ref().context("note must follow its block")?;
            ensure!(target["block"] == *key, "note must follow its block");
            locate(text, target)?;
            self.notes += 1;
            return Ok(());
        }
        let parent = row["parent"]
            .as_str()
            .context("expected section, block, note or asset")?;
        while let Some((key, at)) = self.path.last() {
            if key == parent {
                break;
            }
            ensure!(*at < self.blocks, "empty section {key}");
            self.path.pop();
        }
        if row["type"] == "section" {
            shape(
                row,
                &["type", "id", "parent", "role"],
                &["title", "lang", "credits"],
            )?;
            ensure!(
                !self.path.is_empty() || parent == self.edition,
                "unknown or closed parent {parent}"
            );
            self.path.push((id.into(), self.blocks));
            self.section_ids.insert(id.to_owned());
            self.sections += 1;
            self.last = None;
            return Ok(());
        }
        ensure!(
            row["type"] == "block" && !self.path.is_empty(),
            "expected a block in an open section"
        );
        let optional = &["lang", "speaker", "marks", "source"];
        if row["role"] == "figure" {
            shape(
                row,
                &["type", "id", "role", "parent", "asset", "size", "alt"],
                &["text", "lang", "speaker", "marks", "source"],
            )?;
            ensure!(
                matches!(row["size"].as_str(), Some("inset" | "full")),
                "invalid figure size"
            );
            self.needed.insert(row["asset"].as_str().unwrap().into());
        } else {
            shape(row, &["type", "id", "role", "parent", "text"], optional)?;
            ensure!(
                matches!(
                    row["role"].as_str(),
                    Some(
                        "paragraph"
                            | "line"
                            | "heading"
                            | "code"
                            | "direction"
                            | "item"
                            | "quotation"
                            | "caption"
                            | "footnote"
                    )
                ),
                "unknown block role"
            );
        }
        if let Some(source) = row.get("source") {
            shape(source, &["page", "label", "asset"], &["status"])?;
            if let Some(status) = source.get("status") {
                ensure!(
                    matches!(status.as_str(), Some("uncertain" | "reviewed")),
                    "unknown transcription status"
                );
            }
            self.needed.insert(source["asset"].as_str().unwrap().into());
            let page = source["page"].as_u64().unwrap();
            ensure!(
                self.pages.entry(page).or_insert_with(|| source.clone()) == source,
                "inconsistent page {page}"
            );
        }
        let text = row["text"].as_str().unwrap_or_default();
        ensure!(
            !text.is_empty() || row.get("speaker").is_none(),
            "speaker requires text"
        );
        if let Some(marks) = row["marks"].as_array() {
            ensure!(!marks.is_empty(), "empty marks");
            let mut speakers = vec![];
            let mut links = vec![];
            for mark in marks {
                if mark["role"] == "link" {
                    shape(mark, &["role", "to", "quote"], &["prefix", "suffix"])?;
                    self.links.insert(mark["to"].as_str().unwrap().into());
                    links.push(locate(text, mark)?);
                } else if mark["role"] == "speaker" {
                    shape(mark, &["role", "name", "quote"], &["prefix", "suffix"])?;
                    ensure!(
                        row.get("speaker").is_none(),
                        "conflicting speaker annotations"
                    );
                    speakers.push(locate(text, mark)?);
                } else {
                    shape(mark, &["role", "quote"], &["prefix", "suffix"])?;
                    ensure!(
                        matches!(
                            mark["role"].as_str(),
                            Some("emphasis" | "strong" | "code" | "superscript" | "subscript")
                        ),
                        "invalid mark"
                    );
                    locate(text, mark)?;
                }
            }
            speakers.sort_by_key(|span| span.start);
            ensure!(
                speakers.windows(2).all(|w| w[0].end <= w[1].start),
                "overlapping speaker spans"
            );
            links.sort_by_key(|span| span.start);
            ensure!(
                links.windows(2).all(|w| w[0].end <= w[1].start),
                "overlapping links"
            );
        }
        if self.start.as_deref() == Some(id) {
            self.start = None;
        }
        self.last = Some((id.to_owned(), text.to_owned()));
        self.blocks += 1;
        Ok(())
    }

    pub fn finish(&self, full: bool) -> Result<()> {
        ensure!(
            self.path.last().is_some_and(|(_, at)| *at < self.blocks),
            "empty edition or section"
        );
        ensure!(self.start.is_none(), "start must identify a block");
        if let Some(id) = self.links.difference(&self.section_ids).next() {
            bail!("link target {id} must identify a section in this edition");
        }
        if full {
            if let Some(id) = self.needed.iter().next() {
                bail!("missing asset {id}");
            }
        }
        Ok(())
    }
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}
