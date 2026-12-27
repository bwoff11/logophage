//! Compact JSON Lines for local readers. Only the text records of a book are used.
use crate::{Book, anchors, json, validation};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{BufRead, BufWriter, Read, Write},
    ops::RangeInclusive,
};
use unicode_segmentation::UnicodeSegmentation;

pub enum Request<'a> {
    Outline,
    /// Maximum UTF-8 bytes per JSON object, excluding the terminating LF.
    Read {
        budget: usize,
        section: Option<&'a str>,
    },
    Around {
        budget: usize,
        block: &'a str,
        radius: usize,
    },
    Get(&'a str),
    Words(&'a str),
    Find(&'a str),
    Resolve(&'a Value),
}

pub fn run(book: &Book, request: Request<'_>, out: impl Write) -> Result<()> {
    let mut out = BufWriter::new(out);
    let edition = book.records.first().context("missing edition")?;
    let blocks = || book.records.iter().filter(|r| r["type"] == "block");
    match request {
        Request::Outline => {
            for row in &book.records {
                if row["type"] == "edition" || row["type"] == "section" {
                    line(&mut out, row)?;
                }
            }
        }
        Request::Read { budget, section } => {
            windows(book, budget, section, 0..=usize::MAX, &mut out)?
        }
        Request::Around {
            budget,
            block,
            radius,
        } => {
            let at = blocks()
                .position(|b| b["id"] == block)
                .with_context(|| format!("unknown block {block:?}"))?;
            let range = at.saturating_sub(radius)..=at.saturating_add(radius);
            windows(book, budget, None, range, &mut out)?;
        }
        Request::Get(id) => Resolver::new(book).context(id, None, &mut out)?,
        Request::Resolve(citation) => Resolver::new(book).resolve(citation, &mut out)?,
        Request::Words(id) => {
            let block = blocks()
                .find(|b| b["id"] == id)
                .with_context(|| format!("unknown block {id:?}"))?;
            citations(edition, block, None, &mut out)?;
        }
        Request::Find(query) => {
            ensure!(!query.is_empty(), "supply a nonempty search phrase");
            for block in blocks() {
                citations(edition, block, Some(query), &mut out)?;
            }
        }
    }
    out.flush()?;
    Ok(())
}

fn line(out: &mut impl Write, row: &impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *out, row)?;
    out.write_all(b"\n")?;
    Ok(())
}

fn citations(
    edition: &Value,
    block: &Value,
    query: Option<&str>,
    out: &mut impl Write,
) -> Result<()> {
    let text = block["text"].as_str().unwrap_or_default();
    let mut emit = |start: usize, word: &str| -> Result<()> {
        let mut citation = anchors::selector(text, start..start + word.len())?;
        citation["edition"] = edition["id"].clone();
        citation["block"] = block["id"].clone();
        line(out, &citation)
    };
    if let Some(query) = query {
        // Advance by one scalar, not the length of the match, to include overlaps.
        let step = query.chars().next().context("empty query")?.len_utf8();
        let mut offset = 0;
        while let Some(found) = text[offset..].find(query) {
            offset += found;
            emit(offset, query)?;
            offset += step;
        }
    } else {
        for (start, word) in text.unicode_word_indices() {
            emit(start, word)?;
        }
    }
    Ok(())
}

/// Walk validated records in order, retaining the open ancestors across blocks.
struct Passages<'a> {
    rows: &'a [Value],
    path: Vec<&'a Value>,
}

impl<'a> Passages<'a> {
    fn new(book: &'a Book) -> Self {
        Self {
            rows: &book.records[1..],
            path: Vec::new(),
        }
    }

    fn next(&mut self) -> Option<(&'a Value, &'a [Value])> {
        while let Some((row, rest)) = self.rows.split_first() {
            self.rows = rest;
            while self.path.last().is_some_and(|s| s["id"] != row["parent"]) {
                self.path.pop();
            }
            if row["type"] == "section" {
                self.path.push(row);
            } else {
                let count = rest.iter().take_while(|n| n["type"] == "note").count();
                let (notes, remaining) = rest.split_at(count);
                self.rows = remaining;
                return Some((row, notes));
            }
        }
        None
    }
}

/// Index the validated edition once. A citation export may revisit arbitrary
/// blocks and sections in any order. Paths are reconstructed only on demand.
struct Resolver<'a> {
    edition: &'a Value,
    by_id: HashMap<&'a str, &'a [Value]>,
}

impl<'a> Resolver<'a> {
    fn new(book: &'a Book) -> Self {
        let mut by_id = HashMap::new();
        for (index, row) in book.records.iter().enumerate().skip(1) {
            if row["type"] != "note" {
                by_id.insert(row["id"].as_str().unwrap(), &book.records[index..]);
            }
        }
        Self {
            edition: &book.records[0],
            by_id,
        }
    }

    fn resolve(&self, citation: &Value, out: &mut impl Write) -> Result<()> {
        validation::citation(citation)?;
        ensure!(citation["edition"] == self.edition["id"], "wrong edition");
        self.context(citation["block"].as_str().unwrap(), Some(citation), out)
    }

    fn context(&self, id: &str, citation: Option<&Value>, out: &mut impl Write) -> Result<()> {
        #[derive(Serialize)]
        struct Passage<'a> {
            edition: &'a Value,
            path: Vec<&'a Value>,
            block: &'a Value,
            notes: &'a [Value],
            #[serde(skip_serializing_if = "Option::is_none")]
            citation: Option<&'a Value>,
        }

        let rows = self
            .by_id
            .get(id)
            .filter(|rows| rows[0]["type"] == "block")
            .with_context(|| format!("unknown block {id:?}"))?;
        let block = &rows[0];
        if let Some(citation) = citation {
            anchors::locate(block["text"].as_str().unwrap_or_default(), citation)?;
        }
        let mut path = Vec::new();
        let mut current = block;
        while let Some(parent) = self.by_id.get(current["parent"].as_str().unwrap()) {
            current = &parent[0];
            path.push(current);
        }
        path.reverse();
        let count = rows[1..]
            .iter()
            .take_while(|row| row["type"] == "note")
            .count();
        let notes = &rows[1..1 + count];
        line(
            out,
            &Passage {
                edition: self.edition,
                path,
                block,
                notes,
                citation,
            },
        )
    }
}

/// Read one citation at a time and flush each verified response so interactive
/// callers do not have to close standard input before they can read a result.
pub fn resolve_lines(book: &Book, mut input: impl BufRead, out: impl Write) -> Result<()> {
    ensure!(!book.records.is_empty(), "missing edition");
    let resolver = Resolver::new(book);
    let mut out = BufWriter::new(out);
    let mut text = String::new();
    for number in 1usize.. {
        text.clear();
        let bytes = (&mut input)
            .take(json::CITATION_LIMIT as u64 + 1)
            .read_line(&mut text)
            .with_context(|| format!("citation line {number}"))?;
        if bytes == 0 {
            break;
        }
        ensure!(
            bytes <= json::CITATION_LIMIT,
            "citation line {number} is too long"
        );
        let citation = json::parse(&text).with_context(|| format!("citation line {number}"))?;
        resolver
            .resolve(&citation, &mut out)
            .with_context(|| format!("citation line {number}"))?;
        out.flush()?;
    }
    Ok(())
}

fn slim(row: &Value) -> Value {
    let mut row = row.clone();
    let fields = row.as_object_mut().unwrap();
    fields.remove("type");
    fields.remove("parent");
    row
}

fn compact_block(block: &Value, notes: &[Value]) -> Value {
    let mut block = slim(block);
    let fields = block.as_object_mut().unwrap();
    if fields["role"] == "paragraph" {
        fields.remove("role");
    }
    if let Some(source) = fields.remove("source") {
        fields.insert("page".into(), source["label"].clone());
        if let Some(status) = source.get("status") {
            fields.insert("status".into(), status.clone());
        }
    }
    if !notes.is_empty() {
        fields.insert("notes".into(), notes.iter().map(slim).collect());
    }
    block
}

#[derive(Serialize)]
struct Window<'a> {
    edition: &'a Value,
    title: &'a Value,
    lang: &'a Value,
    credits: &'a Value,
    path: Vec<Value>,
    blocks: Vec<Value>,
}

impl Window<'_> {
    fn flush(&mut self, out: &mut impl Write) -> Result<()> {
        if !self.blocks.is_empty() {
            line(out, self)?;
            self.blocks.clear();
        }
        Ok(())
    }

    fn parts(&mut self, mut block: Value, capacity: usize, out: &mut impl Write) -> Result<()> {
        // Mark and note selectors belong to the whole block. Get retrieves them.
        let fields = block.as_object_mut().unwrap();
        if fields.contains_key("marks") || fields.contains_key("notes") {
            fields.remove("marks");
            fields.remove("notes");
            fields.insert("details".into(), true.into());
        }
        // Keep each field distinct. A figure can have both a transcription and a
        // description, either of which may be too long even on its own.
        let bodies = [
            ("text", fields.remove("text")),
            ("alt", fields.remove("alt")),
        ];
        let mut encoded = Vec::new();
        let mut part = 0usize;
        self.blocks.push(block);
        for (field, body) in bodies {
            let Some(body) = body else { continue };
            let mut text = body.as_str().context("expected text or alt string")?;
            while !text.is_empty() {
                part += 1;
                let block = &mut self.blocks[0];
                block["part"] = part.into();
                block[field] = "".into();
                // Account for the part number gaining a digit and for any JSON
                // escapes. The empty field already includes two quote bytes.
                let mut size = serde_json::to_vec(block)?.len();
                let mut end = 0;
                for grapheme in text.graphemes(true) {
                    encoded.clear();
                    serde_json::to_writer(&mut encoded, grapheme)?;
                    size += encoded.len() - 2;
                    if size > capacity {
                        break;
                    }
                    end += grapheme.len();
                }
                ensure!(
                    end > 0,
                    "byte budget too small for a complete grapheme and context in block {}",
                    block["id"]
                );
                block[field] = text[..end].into();
                line(out, self)?;
                text = &text[end..];
            }
            self.blocks[0].as_object_mut().unwrap().remove(field);
        }
        self.blocks.clear();
        Ok(())
    }
}

fn windows(
    book: &Book,
    budget: usize,
    section: Option<&str>,
    range: RangeInclusive<usize>,
    out: &mut impl Write,
) -> Result<()> {
    let edition = &book.records[0];
    let mut frame = Window {
        edition: &edition["id"],
        title: &edition["title"],
        lang: &edition["lang"],
        credits: &edition["credits"],
        path: Vec::new(),
        blocks: Vec::new(),
    };
    let mut passages = Passages::new(book);
    let (mut capacity, mut free) = (0, 0);
    for index in 0..=*range.end() {
        let Some((block, notes)) = passages.next() else {
            break;
        };
        if index < *range.start()
            || section.is_some_and(|id| !passages.path.iter().any(|s| s["id"] == id))
        {
            continue;
        }
        if frame.path.last().is_none_or(|s| s["id"] != block["parent"]) {
            frame.flush(out)?;
            frame.path = passages.path.iter().map(|s| slim(s)).collect();
            capacity = budget.saturating_sub(serde_json::to_vec(&frame)?.len());
            free = capacity;
        }
        let block = compact_block(block, notes);
        let size = serde_json::to_vec(&block)?.len();
        if !frame.blocks.is_empty() && size + 1 > free {
            frame.flush(out)?;
            free = capacity;
        }
        if size > capacity {
            frame.parts(block, capacity, out)?;
        } else {
            free -= size + usize::from(!frame.blocks.is_empty());
            frame.blocks.push(block);
        }
    }
    if frame.path.is_empty() {
        bail!("unknown section {:?}", section.unwrap_or_default());
    }
    frame.flush(out)
}
