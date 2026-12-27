use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use nou::{Book, CHUNK};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufWriter, Cursor, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(clap::Args)]
pub struct Options {
    pub file: PathBuf,
    #[arg(short, long)]
    pub output: PathBuf,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long = "author")]
    pub authors: Vec<String>,
    #[arg(long)]
    pub lang: Option<String>,
    #[arg(long)]
    pub work: Option<String>,
    #[arg(long)]
    pub edition: Option<String>,
    /// Reviewed PDF settings, bound to the source digest.
    #[arg(long)]
    pub profile: Option<PathBuf>,
    /// Local OCR cache directory or Tesseract executable.
    #[arg(long)]
    pub ocr: Option<PathBuf>,
}

struct Picture {
    info: Value,
    data: Vec<u8>,
}

pub struct BookBuilder {
    pub title: Option<String>,
    pub lang: Option<String>,
    pub credits: Vec<Value>,
    pub header: Value,
    pub body: Vec<Value>,
    pub parent: Option<String>,
    pub blocks: usize,
    pub audit: Vec<Value>,
    pub issues: Vec<Value>,
    sections: usize,
    notes: usize,
    images: Vec<Picture>,
    keys: HashMap<[u8; 32], String>,
}
impl Default for BookBuilder {
    fn default() -> Self {
        Self {
            title: None,
            lang: None,
            credits: vec![],
            header: json!({}),
            body: vec![],
            parent: None,
            blocks: 0,
            audit: vec![],
            issues: vec![],
            sections: 0,
            notes: 0,
            images: vec![],
            keys: HashMap::new(),
        }
    }
}

pub fn identity(path: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

fn dimensions(data: &[u8]) -> Result<(&'static str, u32, u32)> {
    let decoder = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mime = match decoder.format() {
        Some(ImageFormat::Jpeg) => "image/jpeg",
        Some(ImageFormat::Png) => "image/png",
        _ => bail!("expected a PNG or JPEG"),
    };
    let (w, h) = decoder.into_dimensions()?;
    ensure!(
        w > 0 && h > 0 && w as u64 * h as u64 <= 90_000_000,
        "invalid or oversized image"
    );
    Ok((mime, w, h))
}
pub fn check(path: &Path) -> Result<Value> {
    let book = Book::open(path)?;
    for (id, asset) in &book.assets {
        let (data, declared) = book.image(id)?;
        let (mime, w, h) = dimensions(&data)?;
        ensure!(
            mime == declared && w == asset.meta["width"] && h == asset.meta["height"],
            "asset metadata mismatch for {id}"
        );
        image::load_from_memory(&data).with_context(|| format!("decoding {id}"))?;
    }
    Ok(book.counts)
}

impl BookBuilder {
    pub fn warn(&mut self, where_: &str, message: &str) {
        let issue = json!({"where":where_,"message":message});
        if !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }
    pub fn section(&mut self, title: Option<&str>, role: &str, parent: Option<&str>) -> String {
        self.sections += 1;
        let id = format!("s{}", self.sections);
        let mut row = json!({"type":"section","role":role,"id":id,"parent":parent});
        if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
            row["title"] = title.into();
        }
        self.body.push(row);
        self.parent = Some(id.clone());
        id
    }
    pub fn block(&mut self, text: Option<&str>, role: &str, extra: Value) -> String {
        if self.parent.is_none() {
            self.section(None, "section", None);
        }
        self.blocks += 1;
        let id = format!("b{}", self.blocks);
        let mut row = json!({"type":"block","id":id,"parent":self.parent,"role":role});
        if let Some(text) = text {
            row["text"] = text.into();
        }
        if let Value::Object(map) = extra {
            row.as_object_mut().unwrap().extend(map);
        }
        self.body.push(row);
        id
    }
    pub fn note(
        &mut self,
        block: &str,
        mut selector: Value,
        text: &str,
        role: &str,
        lang: Option<&str>,
    ) {
        self.notes += 1;
        selector["block"] = block.into();
        let mut row = json!({"type":"note","id":format!("n{}",self.notes),"role":role,"target":selector,"text":text});
        if let Some(lang) = lang {
            row["lang"] = lang.into();
        }
        self.body.push(row);
    }
    pub fn image(&mut self, data: &[u8]) -> Result<String> {
        let digest: [u8; 32] = Sha256::digest(data).into();
        if let Some(key) = self.keys.get(&digest) {
            return Ok(key.clone());
        }
        let (mime, w, h) = dimensions(data)?;
        let id = format!("a{}", self.images.len() + 1);
        let info =
            json!({"type":"asset","id":id,"mime":mime,"width":w,"height":h,"bytes":data.len()});
        self.keys.insert(digest, id.clone());
        self.images.push(Picture {
            info,
            data: data.to_vec(),
        });
        Ok(id)
    }
    fn write(&self, to: &mut impl Write, args: &Options) -> Result<()> {
        let mut header = json!({"type":"edition","nou":"0.1","title":self.title,"credits":self.credits,
                              "lang":self.lang.as_deref().unwrap_or("und")});
        header
            .as_object_mut()
            .unwrap()
            .extend(self.header.as_object().unwrap().clone());
        let key = serde_json::to_vec(&(&self.title, &self.credits))?;
        header["work"] = args
            .work
            .clone()
            .unwrap_or_else(|| format!("w-{}", &format!("{:x}", Sha256::digest(key))[..20]))
            .into();
        let mut digest = Sha256::new();
        serde_json::to_writer(&mut digest, &header)?;
        for row in &self.body {
            serde_json::to_writer(&mut digest, row)?;
        }
        for image in &self.images {
            digest.update(Sha256::digest(&image.data));
        }
        header["id"] = args
            .edition
            .clone()
            .unwrap_or_else(|| format!("e-{}", &format!("{:x}", digest.finalize())[..24]))
            .into();
        writeln!(to, "{header}")?;
        for record in &self.body {
            if record["type"] == "section" && record["parent"].is_null() {
                let mut root = record.clone();
                root["parent"] = header["id"].clone();
                writeln!(to, "{root}")?;
            } else {
                writeln!(to, "{record}")?;
            }
        }
        let mut images = self.images.iter().collect::<Vec<_>>();
        images.sort_by_key(|picture| picture.info["id"] != header["cover"]);
        for image in images {
            writeln!(to, "{}", image.info)?;
            for chunk in image.data.chunks(CHUNK) {
                writeln!(
                    to,
                    r#"{{"type":"data","base64":"{}"}}"#,
                    STANDARD.encode(chunk)
                )?;
            }
        }
        Ok(())
    }
}

pub fn convert(args: &Options) -> Result<Value> {
    let source = &args.file;
    let output = &args.output;
    ensure!(
        output
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("nou")),
        "choose a .nou destination"
    );
    let report = output.with_extension("nou.review.json");
    ensure!(
        !output.exists() && !report.exists(),
        "output or report already exists, choose a new name"
    );
    let kind = source
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    ensure!(
        kind == "pdf" || (args.ocr.is_none() && args.profile.is_none()),
        "only PDFs take OCR or a profile"
    );
    let mut book = BookBuilder::default();
    match kind.as_str() {
        "epub" | "html" | "htm" | "xhtml" => crate::epub::import(&mut book, source)?,
        "pdf" => crate::pdf::import(
            &mut book,
            source,
            args.profile.as_deref(),
            args.ocr.as_deref(),
        )?,
        "txt" => {
            let text = fs::read_to_string(source)?
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            for para in text.trim_start_matches('\u{feff}').split("\n\n") {
                if !para.trim().is_empty() {
                    book.block(Some(para.trim_matches('\n')), "paragraph", Value::Null);
                }
            }
            book.warn(
                "edition",
                "Check paragraph and verse breaks inferred from plain text.",
            );
        }
        _ => bail!("unsupported input, use EPUB, HTML, XHTML, PDF or UTF-8 TXT"),
    }
    if let Some(title) = &args.title {
        book.title = Some(title.clone());
    }
    if book.title.is_none() {
        book.warn("edition", "Using the filename as the title.");
        book.title = source.file_stem().map(|f| f.to_string_lossy().into_owned());
    }
    if !args.authors.is_empty() {
        book.credits.retain(|c| c["role"] != "author");
        book.credits.extend(
            args.authors
                .iter()
                .map(|a| json!({"role":"author","name":a})),
        );
    }
    if book.credits.is_empty() {
        book.warn("edition", "Check missing credits.");
    }
    if let Some(lang) = &args.lang {
        book.lang = Some(lang.clone());
    }
    if book.lang.is_none() {
        book.warn("edition", "No language identified.");
    }
    let dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    {
        let mut buf = BufWriter::new(tmp.as_file_mut());
        book.write(&mut buf, args)?;
        buf.flush()?;
    }
    let mut summary = check(tmp.path())?;
    summary["issues"] = book.issues.len().into();
    let mut audit = NamedTempFile::new_in(dir)?;
    let review = json!({"source":source.file_name().unwrap().to_string_lossy(),
                      "counts":summary,"review":book.issues,"pages":book.audit});
    serde_json::to_writer_pretty(&mut audit, &review)?;
    audit.flush()?;
    audit.persist_noclobber(&report)?;
    tmp.persist_noclobber(output)?;
    summary["file"] = output.to_string_lossy().as_ref().into();
    summary["review"] = report.to_string_lossy().as_ref().into();
    Ok(summary)
}
