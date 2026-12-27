//! Streaming access to Noumenon editions.
pub mod anchors;
pub mod json;
pub mod reading;
pub mod validation;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
pub const CHUNK: usize = 49152;
const HEADER_LIMIT: usize = 256 * 1024;
const DATA_LIMIT: usize = 66000;
pub struct Asset {
    pub meta: Value,
    offset: u64,
}
pub struct Book {
    pub path: PathBuf,
    pub records: Vec<Value>,
    pub assets: HashMap<String, Asset>,
    pub counts: Value,
}
impl Book {
    /// A shelf needs only the first line from each file.
    pub fn header(path: &Path) -> Result<Value> {
        let mut line = String::new();
        BufReader::new(File::open(path)?.take((HEADER_LIMIT + 1) as u64)).read_line(&mut line)?;
        ensure!(line.len() <= HEADER_LIMIT, "edition header exceeds 256 KiB");
        let row = json::parse(&line)?;
        validation::header(&row)?;
        Ok(row)
    }

    /// Find one image without populating a book's in-memory passage index.
    /// The converter writes the cover first in the appendix.
    pub fn preview(path: &Path, key: &str) -> Result<(Vec<u8>, &'static str)> {
        #[derive(serde::Deserialize)]
        struct Kind {
            r#type: String,
        }
        let mut f = BufReader::with_capacity(65536, File::open(path)?);
        let mut line = String::new();
        loop {
            line.clear();
            ensure!(f.read_line(&mut line)? > 0, "cover not found");
            if serde_json::from_str::<Kind>(&line)?.r#type != "asset" {
                continue;
            }
            let meta = json::parse(&line)?;
            validation::asset(&meta)?;
            if meta["id"] == key {
                return decode(&mut f, &meta);
            }
            for _ in 0..meta["bytes"].as_u64().unwrap().div_ceil(CHUNK as u64) {
                ensure!(
                    (1..=DATA_LIMIT).contains(&f.skip_until(b'\n')?),
                    "invalid image chunk"
                );
            }
        }
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::load(path, true)
    }
    pub fn text(path: &Path) -> Result<Self> {
        Self::load(path, false)
    }
    fn load(path: &Path, full: bool) -> Result<Self> {
        let mut f = BufReader::with_capacity(65536, File::open(path)?);
        let mut records = vec![];
        let mut assets = HashMap::new();
        let mut line = String::new();
        let mut number = 0;
        let mut state = validation::State::default();
        loop {
            line.clear();
            if f.read_line(&mut line)? == 0 {
                break;
            }
            number += 1;
            ensure!(
                number != 1 || line.len() <= HEADER_LIMIT,
                "edition header exceeds 256 KiB"
            );
            let row = json::parse(&line).with_context(|| format!("line {number}"))?;
            if !full && row["type"] == "asset" {
                break;
            }
            state
                .accept(&row)
                .with_context(|| format!("line {number}"))?;
            if state.media {
                let offset = f.stream_position()?;
                let size = row["bytes"].as_u64().unwrap();
                for _ in 0..size.div_ceil(CHUNK as u64) {
                    let bytes = f.skip_until(b'\n')?;
                    ensure!(
                        (1..=DATA_LIMIT).contains(&bytes),
                        "bad or missing image chunk at line {}",
                        number + 1
                    );
                    number += 1;
                }
                assets.insert(
                    row["id"].as_str().unwrap().to_owned(),
                    Asset { meta: row, offset },
                );
            } else {
                records.push(row);
            }
        }
        state.finish(full)?;
        let counts = json!({"edition":records[0]["id"],"sections":state.sections,"blocks":state.blocks,
            "notes":state.notes,"assets":assets.len(),"source_pages":state.page_count()});
        Ok(Book {
            path: path.to_owned(),
            records,
            assets,
            counts,
        })
    }
    pub fn image(&self, key: &str) -> Result<(Vec<u8>, &'static str)> {
        let asset = self.assets.get(key).context("unknown image")?;
        let mut f = BufReader::new(File::open(&self.path)?);
        f.seek(SeekFrom::Start(asset.offset))?;
        decode(&mut f, &asset.meta)
    }
}

fn decode(f: &mut impl BufRead, meta: &Value) -> Result<(Vec<u8>, &'static str)> {
    let bytes = usize::try_from(meta["bytes"].as_u64().unwrap())?;
    let mime = if meta["mime"] == "image/jpeg" {
        "image/jpeg"
    } else {
        "image/png"
    };
    let mut data = Vec::new();
    let mut line = String::new();
    while data.len() < bytes {
        line.clear();
        f.take((DATA_LIMIT + 1) as u64).read_line(&mut line)?;
        ensure!(line.len() <= DATA_LIMIT, "oversized image chunk");
        let row = json::parse(&line)?;
        ensure!(
            row["type"] == "data" && row.as_object().unwrap().len() == 2,
            "invalid image data"
        );
        let encoded = row["base64"].as_str().context("missing base64")?;
        let chunk = STANDARD.decode(encoded)?;
        ensure!(
            chunk.len() == CHUNK.min(bytes - data.len()),
            "invalid image size"
        );
        data.extend_from_slice(&chunk);
    }
    Ok((data, mime))
}
