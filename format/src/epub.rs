//! Local HTML and EPUB ingestion. Never extract an archive, execute a document,
//! or use URLs as filesystem paths. Resolve notes before emitting reading order.

use crate::convert::{BookBuilder, TEXT_BUDGET, decode_text};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use nou::anchors::selector;
use percent_encoding::percent_decode_str;
use roxmltree::{Document, Node as Xml};
use scraper::{ElementRef, Html};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

const MIB: u64 = 1024 * 1024;
const PAGE_LIMIT: u64 = 32 * MIB;
const IMAGE_LIMIT: u64 = 64 * MIB;
const ASSET_BUDGET: u64 = 512 * MIB;
const MAX_DEPTH: usize = 96;

/// Return a decoded, slash-separated path relative to the package root.
/// Resolve dot segments *after* decoding each component. A URL fragment is
/// dealt with separately so an escaped '#' in a filename is never ambiguous.
fn resolve(base: &str, href: &str) -> Result<String> {
    let href = href.trim().split(['?', '#']).next().unwrap_or_default();
    ensure!(href.len() <= 4096, "resource name too long");
    ensure!(!href.starts_with('/'), "absolute reference");
    if href.is_empty() {
        ensure!(!base.is_empty(), "empty path");
        return Ok(base.to_owned());
    }
    let mut parts: Vec<_> = base.split('/').map(String::from).collect();
    parts.pop();
    for component in href.split('/') {
        let part = percent_decode_str(component).decode_utf8()?;
        ensure!(
            !part.contains(['/', '\\', ':']) && !part.chars().any(char::is_control),
            "non-local or unsafe reference"
        );
        match part.as_ref() {
            "" | "." => (),
            ".." => {
                parts.pop().context("path outside source root")?;
            }
            _ => parts.push(part.into_owned()),
        }
    }
    ensure!(!parts.is_empty(), "empty path");
    Ok(parts.join("/"))
}

enum Source {
    Package(ZipArchive<File>),
    Folder(PathBuf),
    Embedded(HashMap<String, Vec<u8>>),
}

struct Resources {
    source: Source,
    text_left: u64,
    assets_left: u64,
    tags_left: usize,
    images: HashMap<String, String>,
}

impl Resources {
    fn new(source: Source) -> Self {
        Self {
            source,
            text_left: TEXT_BUDGET,
            assets_left: ASSET_BUDGET,
            tags_left: 1_000_000,
            images: HashMap::new(),
        }
    }

    fn read(&mut self, path: &str, limit: u64) -> Result<Vec<u8>> {
        let mut reader: Box<dyn Read + '_> = match &mut self.source {
            Source::Embedded(images) => {
                let bytes = images.remove(path).context("missing embedded image")?;
                ensure!(bytes.len() as u64 <= limit, "image exceeds import budget");
                return Ok(bytes);
            }
            Source::Package(zip) => {
                let entry = zip
                    .by_name(path)
                    .with_context(|| format!("missing EPUB entry {path}"))?;
                ensure!(
                    entry.is_file() && entry.size() <= limit,
                    "invalid or oversized EPUB entry"
                );
                Box::new(entry)
            }
            Source::Folder(root) => {
                let mut local = root.clone();
                for part in path.split('/') {
                    ensure!(
                        !matches!(part, "" | "." | "..") && !part.contains([':', '\\']),
                        "unsafe file path"
                    );
                    local.push(part);
                    let meta = fs::symlink_metadata(&local)?;
                    ensure!(!meta.is_symlink(), "symlink in resource path");
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        ensure!(
                            meta.file_attributes() & 0x400 == 0,
                            "resource is a reparse point"
                        );
                    }
                }
                let local = local.canonicalize()?;
                ensure!(
                    local.starts_with(root) && local.is_file(),
                    "resource outside source folder"
                );
                let file = File::open(local)?;
                ensure!(file.metadata()?.len() <= limit, "oversized file");
                Box::new(file)
            }
        };
        let mut bytes = vec![];
        reader.by_ref().take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= limit,
            "resource exceeds import budget"
        );
        Ok(bytes)
    }

    fn text(&mut self, path: &str) -> Result<String> {
        let bytes = self.read(path, PAGE_LIMIT.min(self.text_left))?;
        self.text_left -= bytes.len() as u64;
        let text = decode_text(bytes)?;
        // A short string full of empty tags can allocate a much larger DOM.
        // Check an upper bound on tag count before handing it to either parser.
        self.tags_left = self
            .tags_left
            .checked_sub(text.matches('<').count())
            .context("too many markup elements in source")?;
        Ok(text)
    }

    fn image(&mut self, book: &mut BookBuilder, base: &str, src: &str) -> Result<String> {
        let limit = self.assets_left.min(IMAGE_LIMIT);
        if let Some(data) = src.strip_prefix("data:") {
            let (kind, encoded) = data.split_once(',').context("bad inline image")?;
            ensure!(
                matches!(
                    kind.to_ascii_lowercase().as_str(),
                    "image/png;base64" | "image/jpeg;base64"
                ),
                "unsupported data URL"
            );
            let image = STANDARD.decode(encoded.split_ascii_whitespace().collect::<String>())?;
            ensure!(image.len() as u64 <= limit, "image exceeds import budget");
            self.assets_left -= image.len() as u64;
            return book.image(&image);
        }
        ensure!(
            !src.trim().is_empty() && !src.starts_with('#'),
            "missing image source"
        );
        let path = resolve(base, src)?;
        self.image_path(book, &path)
    }

    fn image_path(&mut self, book: &mut BookBuilder, path: &str) -> Result<String> {
        if let Some(id) = self.images.get(path) {
            return Ok(id.clone());
        }
        let bytes = self.read(path, IMAGE_LIMIT.min(self.assets_left))?;
        self.assets_left -= bytes.len() as u64;
        let id = book.image(&bytes)?;
        self.images.insert(path.to_string(), id.clone());
        Ok(id)
    }
}

pub(crate) fn language(value: &str) -> Option<String> {
    let tag = value.trim().replace('_', "-");
    let mut parts = tag.split('-');
    let first = parts.next()?;
    ((2..=8).contains(&first.len())
        && first.bytes().all(|c| c.is_ascii_alphabetic())
        && parts
            .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphanumeric())))
    .then_some(tag)
}

pub(crate) fn credit(book: &mut BookBuilder, name: &str, raw_role: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let role = raw_role.trim().to_ascii_lowercase();
    let role = match role.rsplit(['/', ':']).next().unwrap_or_default() {
        "aut" | "author" | "creator" => "author",
        "trl" | "translator" => "translator",
        "edt" | "editor" => "editor",
        "ill" | "illustrator" => "illustrator",
        "adp" => "adapter",
        "art" => "artist",
        "pht" => "photographer",
        "nrt" => "narrator",
        "ctb" => "contributor",
        "aui" => "introduction",
        "aft" => "afterword",
        role if role.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && role
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-') =>
        {
            role
        }
        _ => {
            book.warn(
                "metadata",
                &format!("Unrecognized credit role {raw_role:?} for {name}"),
            );
            "contributor"
        }
    };
    let entry = json!({ "role":role, "name":name });
    if !book.credits.contains(&entry) {
        book.credits.push(entry);
    }
}

fn named(node: Xml<'_, '_>, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

fn metadata(book: &mut BookBuilder, meta: Xml<'_, '_>) {
    let mut roles: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut main_title = None;
    for node in meta.children().filter(|&n| named(n, "meta")) {
        let Some(id) = node.attribute("refines").and_then(|s| s.strip_prefix('#')) else {
            continue;
        };
        let value = node.text().unwrap_or_default().trim();
        match node.attribute("property") {
            Some("role") if !value.is_empty() => roles.entry(id).or_default().push(value),
            Some("title-type") if value == "main" => main_title = Some(id),
            _ => (),
        }
    }
    for node in meta.children().filter(Xml::is_element) {
        let text = node.text().unwrap_or_default().trim();
        if text.is_empty() {
            continue;
        }
        let id = node.attribute("id");
        match node.tag_name().name() {
            "title" if book.title.is_none() || (id.is_some() && id == main_title) => {
                book.title = Some(text.into())
            }
            "language" if book.lang.is_none() => {
                book.lang = language(text);
                if book.lang.is_none() {
                    book.warn("metadata", &format!("Invalid language tag {text:?}"));
                }
            }
            kind @ ("creator" | "contributor") => {
                if let Some(values) = id.and_then(|id| roles.get(id)) {
                    for role in values {
                        credit(book, text, role);
                    }
                } else {
                    let role = node
                        .attributes()
                        .find(|a| a.name() == "role")
                        .map(|a| a.value())
                        .unwrap_or(kind);
                    credit(book, text, role);
                }
            }
            _ => (),
        }
    }
}

#[derive(Default)]
struct Package {
    spine: Vec<String>,
    html: HashSet<String>,
    raster: HashSet<String>,
    cover_page: Option<String>,
    outline: Vec<NavPoint>,
    poetry: bool,
}

struct NavPoint {
    target: Target,
    parent: Option<usize>,
    title: String,
}

/// EPUB 3 HTML navigation and EPUB 2 NCX provide hierarchy, never reading
/// order. An item spanning several files is still a single chapter.
fn navigation(files: &mut Resources, opf: &str, href: &str, ncx: bool) -> Result<Vec<NavPoint>> {
    let path = resolve(opf, href)?;
    let text = files.text(&path)?;
    let mut result = Vec::new();
    let mut ancestors = Vec::new();
    let mut add = |depth: usize, url: &str, title: String| {
        ancestors.truncate(depth);
        let Ok(file) = resolve(&path, url) else {
            return;
        };
        let id = url.split_once('#').map(|(_, id)| id).unwrap_or_default();
        let Ok(id) = percent_decode_str(id).decode_utf8() else {
            return;
        };
        let parent = ancestors.last().copied();
        ancestors.push(result.len());
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if !title.is_empty() {
            result.push(NavPoint {
                target: (file, id.into_owned()),
                parent,
                title,
            });
        } else {
            ancestors.pop();
        }
    };
    if ncx {
        let doc = Document::parse(&text)?;
        for point in doc.descendants().filter(|&n| named(n, "navPoint")) {
            let href = point
                .children()
                .find(|&n| named(n, "content"))
                .and_then(|n| n.attribute("src"));
            let label = point
                .descendants()
                .find(|&n| named(n, "text"))
                .and_then(|n| n.text());
            if let (Some(href), Some(label)) = (href, label) {
                let depth = point
                    .ancestors()
                    .skip(1)
                    .take(MAX_DEPTH + 1)
                    .filter(|&n| named(n, "navPoint"))
                    .count();
                ensure!(depth < MAX_DEPTH, "NCX navigation nested too deeply");
                add(depth, href, label.into());
            }
        }
    } else {
        let doc = Html::parse_document(&text);
        let nav = doc
            .root_element()
            .descendent_elements()
            .find(|el| el.value().name() == "nav" && has(*el, "toc"))
            .context("no EPUB table of contents")?;
        for anchor in nav
            .descendent_elements()
            .filter(|n| n.value().name() == "a")
        {
            let Some(href) = anchor.attr("href") else {
                continue;
            };
            let depth = anchor
                .ancestors()
                .filter_map(ElementRef::wrap)
                .take_while(|&el| el != nav)
                .take(MAX_DEPTH + 1)
                .filter(|el| el.value().name() == "li")
                .count()
                .saturating_sub(1);
            ensure!(depth < MAX_DEPTH, "EPUB navigation nested too deeply");
            add(depth, href, anchor.text().collect());
        }
    }
    ensure!(!result.is_empty(), "no local navigation targets");
    Ok(result)
}

fn package(book: &mut BookBuilder, files: &mut Resources) -> Result<Package> {
    let container = files.text("META-INF/container.xml")?;
    let roots = Document::parse(&container)?;
    let rootfile = roots
        .descendants()
        .filter(|&n| named(n, "rootfile"))
        .find(|n| {
            n.attribute("media-type")
                .is_none_or(|s| s == "application/oebps-package+xml")
        })
        .and_then(|n| n.attribute("full-path"))
        .context("missing EPUB rootfile")?;
    let opf = resolve("", rootfile)?;
    let contents = files.text(&opf)?;
    let package = Document::parse(&contents)?;
    let child = |name: &str| {
        package
            .root_element()
            .children()
            .find(|&n| named(n, name))
            .with_context(|| format!("missing EPUB {name}"))
    };
    let meta = child("metadata")?;
    metadata(book, meta);
    let mut items = HashMap::new();
    let cover_page = package
        .descendants()
        .find(|&n| named(n, "reference") && n.attribute("type") == Some("cover"))
        .and_then(|r| r.attribute("href"))
        .and_then(|href| resolve(&opf, href).ok());
    let mut result = Package {
        cover_page,
        poetry: meta
            .children()
            .filter(|&n| named(n, "subject"))
            .filter_map(|n| n.text())
            .any(|s| {
                s.split_whitespace().any(|word| {
                    word.eq_ignore_ascii_case("poetry") || word.eq_ignore_ascii_case("poems")
                })
            }),
        ..Package::default()
    };
    let mut nav = None;
    let mut ncx = None;
    let mut cover = meta
        .children()
        .find(|n| n.attribute("name") == Some("cover"))
        .and_then(|n| n.attribute("content"));
    for item in child("manifest")?.children().filter(|&n| named(n, "item")) {
        let id = item.attribute("id").context("missing manifest id")?;
        ensure!(
            items.insert(id, item).is_none(),
            "duplicate manifest id {id}"
        );
        for property in item
            .attribute("properties")
            .unwrap_or_default()
            .split_ascii_whitespace()
        {
            match property {
                "cover-image" => cover = Some(id),
                "nav" => nav = item.attribute("href"),
                _ => (),
            }
        }
        if item.attribute("media-type") == Some("application/x-dtbncx+xml") {
            ncx = item.attribute("href");
        }
        if let Some(path) = item
            .attribute("href")
            .and_then(|href| resolve(&opf, href).ok())
        {
            match item.attribute("media-type") {
                Some("application/xhtml+xml" | "text/html") => {
                    result.html.insert(path);
                }
                Some("image/jpeg" | "image/png") => {
                    result.raster.insert(path);
                }
                _ => (),
            }
        }
    }
    let spine = child("spine")?;
    if let Some(item) = spine.attribute("toc").and_then(|id| items.get(id)) {
        ncx = item.attribute("href").or(ncx);
    }
    for (href, is_ncx) in [(nav, false), (ncx, true)] {
        if let Some(href) = href {
            match navigation(files, &opf, href, is_ncx) {
                Ok(points) => {
                    result.outline = points;
                    break;
                }
                Err(e) => book.warn(&opf, &format!("Could not read navigation {href}: {e}")),
            }
        }
    }
    if let Some(id) = cover {
        let path = items
            .get(id)
            .and_then(|item| item.attribute("href"))
            .context("missing manifest cover")
            .and_then(|href| resolve(&opf, href));
        match path {
            Ok(path)
                if result.html.contains(&path)
                    || items[id].attribute("media-type") == Some("image/svg+xml") =>
            {
                result.cover_page = Some(path);
            }
            Ok(path) => match files.image_path(book, &path) {
                Ok(asset) => book.header["cover"] = asset.into(),
                Err(e) => book.warn(&opf, &format!("Skipped cover {id}: {e}")),
            },
            Err(e) => book.warn(&opf, &format!("Skipped cover {id}: {e}")),
        }
    }
    for entry in spine.children().filter(|&n| named(n, "itemref")) {
        ensure!(
            result.spine.len() < 16_384,
            "too many linear EPUB documents"
        );
        let mut id = entry.attribute("idref").context("missing spine idref")?;
        if entry.attribute("linear") == Some("no") {
            book.warn(
                &opf,
                &format!(
                    "Non-linear resource {id} excluded from reading order, available for notes"
                ),
            );
            continue;
        }
        let mut visited = HashSet::new();
        loop {
            ensure!(visited.len() < MAX_DEPTH, "EPUB fallback chain too deep");
            ensure!(visited.insert(id), "cyclic EPUB fallback for {id}");
            let item = items
                .get(id)
                .with_context(|| format!("unknown spine item {id}"))?;
            let href = item
                .attribute("href")
                .filter(|h| !h.is_empty())
                .context("missing spine href")?;
            let mime = item.attribute("media-type").unwrap_or_default();
            if matches!(
                mime,
                "application/xhtml+xml"
                    | "text/html"
                    | "image/svg+xml"
                    | "image/jpeg"
                    | "image/png"
            ) {
                let path =
                    resolve(&opf, href).with_context(|| format!("invalid spine path {href}"))?;
                if result.raster.contains(&path) && cover == Some(id) {
                    result.cover_page = Some(path.clone());
                }
                result.spine.push(path);
                break;
            }
            if let Some(fallback) = item.attribute("fallback") {
                book.warn(
                    &opf,
                    &format!("Using {fallback} for unsupported spine item {id} ({mime})"),
                );
                id = fallback;
            } else {
                book.warn(
                    &opf,
                    &format!("Unsupported spine item {id} ({mime}) omitted"),
                );
                break;
            }
        }
    }
    ensure!(
        !result.spine.is_empty(),
        "EPUB has no readable linear documents"
    );
    if let Some(path) = result
        .cover_page
        .as_ref()
        .filter(|path| book.header["cover"].is_null() && !result.spine.contains(path))
    {
        let loaded = if result.raster.contains(path) {
            files.image_path(book, path)
        } else {
            // A non-linear XHTML cover can wrap an SVG with one raster image.
            // Neither its title nor its contents belong in the reading order.
            files
                .text(path)
                .and_then(|text| Page::parse(&mut BookBuilder::default(), path, &text, false))
                .and_then(|page| {
                    let mut images = page
                        .blocks
                        .iter()
                        .filter_map(|b| b.image.as_ref())
                        .filter_map(|i| i.src.as_deref());
                    let src = images.next().context("no raster image in cover document")?;
                    if images.next().is_some() {
                        book.warn(path, "Multiple cover images. Using the first one.");
                    }
                    files.image(book, path, src)
                })
        };
        match loaded {
            Ok(asset) => book.header["cover"] = asset.into(),
            Err(e) => book.warn(path, &format!("Skipped companion cover: {e}")),
        }
    }
    Ok(result)
}

type Target = (String, String);

enum Annotation {
    Mark(&'static str),
    Link(Target, bool),
}

struct Span {
    range: Range<usize>,
    annotation: Annotation,
}

#[derive(Default)]
struct Inline {
    text: String,
    space: bool,
    explicit_break: bool,
    spans: Vec<Span>,
}

fn html_space(ch: char) -> bool {
    matches!(ch, ' ' | '\n' | '\r' | '\t' | '\x0c')
}

impl Inline {
    /// Generated list labels and table separators must move the source spans
    /// by the same UTF-8 byte count as their text.
    fn append(&mut self, mut other: Inline) {
        let offset = self.text.len();
        for span in &mut other.spans {
            span.range.start += offset;
            span.range.end += offset;
        }
        self.text.push_str(&other.text);
        self.spans.append(&mut other.spans);
    }

    fn add(&mut self, text: &str, style: Style) {
        if style.literal {
            self.text.push_str(text);
            return;
        }
        if style.verse && style.role == "line" {
            // Keep intentional indentation and internal newlines. Whitespace
            // used to indent markup around a line or a <br> is not a verse.
            if text.contains('\n') && text.trim_matches(html_space).is_empty() {
                self.space = !self.text.is_empty() && !self.text.ends_with('\n');
                return;
            }
            if self.space && !text.starts_with(html_space) {
                self.text.push(' ');
            }
            self.space = false;
            let text = if self.text.is_empty() || self.text.ends_with('\n') {
                text.strip_prefix('\n').unwrap_or(text)
            } else {
                text
            };
            let text = text
                .rsplit_once('\n')
                .filter(|(_, tail)| tail.trim_matches(html_space).is_empty())
                .map_or(text, |(line, _)| line);
            self.text.push_str(text);
            return;
        }
        for ch in text.chars() {
            if html_space(ch) {
                self.space = !self.text.is_empty() && !self.text.ends_with('\n');
            } else {
                if self.space {
                    self.text.push(' ');
                }
                self.space = false;
                self.text.push(ch);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Style<'a> {
    role: &'static str,
    lang: Option<&'a str>,
    literal: bool,
    verse: bool,
    cover: bool,
    in_note: bool,
    note_list: bool,
    heading: Option<u8>,
}

struct Section {
    parent: Option<usize>,
    title: Option<String>,
    role: &'static str,
    /// Explicit HTML containers use zero. Inferred subsections use h1..h6.
    rank: u8,
    starts_at: usize,
    id: Option<String>,
}

struct Illustration {
    /// None denotes a raster spine entry, already resolved by the OPF parser.
    src: Option<String>,
    alt: Option<String>,
    cover: bool,
    full: bool,
}

struct Block {
    section: usize,
    role: &'static str,
    lang: Option<String>,
    inline: Inline,
    image: Option<Illustration>,
    omitted: bool,
    start: bool,
    literal: bool,
}

impl Block {
    fn links(&self) -> impl Iterator<Item = &Target> {
        self.inline
            .spans
            .iter()
            .filter_map(|span| match &span.annotation {
                Annotation::Link(target, false) => Some(target),
                _ => None,
            })
    }
}

struct Definition {
    id: String,
    range: Range<usize>,
    semantic: bool,
    role: &'static str,
    linked: bool,
}

struct Note {
    role: &'static str,
    text: String,
    lang: Option<String>,
}

#[derive(Default)]
struct Page {
    path: String,
    title: Option<String>,
    sections: Vec<Section>,
    current: Option<usize>,
    pending: Inline,
    blocks: Vec<Block>,
    definitions: Vec<Definition>,
    anchors: HashMap<String, usize>,
    ambiguous: HashSet<String>,
    table_rows: Vec<Range<usize>>,
    linked_tables: Vec<Range<usize>>,
    warnings: BTreeSet<String>,
}

fn has(el: ElementRef<'_>, token: &str) -> bool {
    ["epub:type", "role", "class", "rel"]
        .iter()
        .filter_map(|key| el.attr(key))
        .flat_map(str::split_ascii_whitespace)
        .any(|s| {
            s.strip_prefix("doc-")
                .or_else(|| s.strip_prefix("z3998:"))
                .unwrap_or(s)
                .eq_ignore_ascii_case(token)
        })
}

fn attr_lang(el: ElementRef<'_>) -> Option<&str> {
    el.attr("xml:lang").or_else(|| el.attr("lang"))
}

fn css(el: ElementRef<'_>, key: &str, values: &[&str]) -> bool {
    el.attr("style")
        .unwrap_or_default()
        .split(';')
        .filter_map(|s| s.split_once(':'))
        .any(|(k, v)| {
            k.trim().eq_ignore_ascii_case(key)
                && values.iter().any(|&value| {
                    v.split('!')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .eq_ignore_ascii_case(value)
                })
        })
}

fn section_role(el: ElementRef<'_>) -> Option<&'static str> {
    let tag = el.value().name();
    if !matches!(
        tag,
        "section" | "article" | "div" | "body" | "main" | "aside" | "nav"
    ) {
        return None;
    }
    let typed = [
        "volume",
        "book",
        "part",
        "chapter",
        "canto",
        "act",
        "scene",
        "poem",
        "epigraph",
        "stanza",
        "preface",
        "introduction",
        "foreword",
        "afterword",
        "epilogue",
        "prologue",
        "appendix",
        "endnotes",
        "footnotes",
        "bibliography",
        "glossary",
        "dedication",
        "titlepage",
        "cover",
        "abstract",
        "acknowledgments",
    ]
    .into_iter()
    .find(|&role| has(el, role));
    // Common print-to-HTML exports wrap just the heading in a div.chapter.
    // Keeping that wrapper open as a heading lets the sibling prose follow it.
    if tag == "div"
        && typed == Some("chapter")
        && el.child_elements().next().is_some()
        && el
            .child_elements()
            .all(|n| heading_level(n.value().name()).is_some())
    {
        return None;
    }
    typed.or(match tag {
        _ if has(el, "toc") || has(el, "contents") => Some("contents"),
        _ if has(el, "poetry") => Some("poem"),
        "section" => Some("section"),
        "article" => Some("article"),
        _ => None,
    })
}

fn heading_level(tag: &str) -> Option<u8> {
    match tag.as_bytes() {
        [b'h', d @ b'1'..=b'6'] => Some(d - b'0'),
        _ => None,
    }
}

fn is_boundary(tag: &str) -> bool {
    matches!(
        tag,
        "body"
            | "main"
            | "p"
            | "section"
            | "article"
            | "div"
            | "aside"
            | "address"
            | "blockquote"
            | "pre"
            | "li"
            | "ul"
            | "ol"
            | "dl"
            | "dt"
            | "dd"
            | "figure"
            | "figcaption"
            | "header"
            | "footer"
            | "hgroup"
            | "details"
            | "summary"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "th"
            | "td"
            | "caption"
            | "hr"
            | "center"
    )
}

fn inline_roles(el: ElementRef<'_>) -> impl Iterator<Item = &'static str> {
    let tag = el.value().name();
    [
        (matches!(tag, "em" | "i" | "cite")
            || has(el, "italic")
            || css(el, "font-style", &["italic", "oblique"]))
        .then_some("emphasis"),
        (matches!(tag, "strong" | "b")
            || has(el, "bold")
            || css(
                el,
                "font-weight",
                &["bold", "bolder", "600", "700", "800", "900"],
            ))
        .then_some("strong"),
        matches!(tag, "code" | "samp" | "kbd").then_some("code"),
        (tag == "sup" || css(el, "vertical-align", &["super"])).then_some("superscript"),
        (tag == "sub" || css(el, "vertical-align", &["sub"])).then_some("subscript"),
    ]
    .into_iter()
    .flatten()
}

fn contents(s: &Section) -> bool {
    s.role == "contents"
        || s.title.as_ref().is_some_and(|title| {
            matches!(
                label(title).trim_end_matches(['.', ':']),
                "contents" | "table of contents"
            )
        })
}

struct List {
    ordered: bool,
    next: i64,
    step: i64,
    indent: String,
}

impl List {
    fn new(el: ElementRef<'_>) -> Self {
        let ordered = el.value().name() == "ol";
        let reversed = ordered && el.attr("reversed").is_some();
        let next = el
            .attr("start")
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or_else(|| {
                if reversed {
                    el.child_elements()
                        .filter(|child| child.value().name() == "li")
                        .count() as i64
                } else {
                    1
                }
            });
        let level = el
            .ancestors()
            .filter_map(ElementRef::wrap)
            .filter(|parent| matches!(parent.value().name(), "ol" | "ul"))
            .count();
        Self {
            ordered,
            next,
            step: if reversed { -1 } else { 1 },
            indent: "  ".repeat(level),
        }
    }

    fn decorate(&mut self, item: ElementRef<'_>, first: Option<&mut Block>) {
        let number = item
            .attr("value")
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(self.next);
        self.next = number.saturating_add(self.step);
        let Some(block) = first.filter(|b| b.role == "item" && b.image.is_none()) else {
            return;
        };
        let label = if self.ordered {
            format!("{number}. ")
        } else {
            "• ".into()
        };
        let existing = block.inline.text.trim_start();
        let literal = existing.starts_with(&label)
            || (!self.ordered && existing.starts_with(['•', '◦', '▪', '‣']));
        let mut prefix = Inline {
            text: self.indent.clone(),
            ..Default::default()
        };
        if !literal && !css(item, "list-style-type", &["none"]) {
            prefix.text.push_str(&label);
        }
        if !prefix.text.is_empty() {
            prefix.append(std::mem::take(&mut block.inline));
            block.inline = prefix;
        }
    }
}

fn target(base: &str, href: &str) -> Option<Target> {
    let href = href.trim();
    let (file, id) = href.split_once('#').unwrap_or((href, ""));
    if file.is_empty() && id.is_empty() {
        return None;
    }
    Some((
        resolve(base, href).ok()?,
        percent_decode_str(id).decode_utf8().ok()?.into_owned(),
    ))
}

fn element_id(el: ElementRef<'_>) -> Option<&str> {
    el.attr("id")
        .or_else(|| el.attr("name"))
        .filter(|s| !s.is_empty())
}

/// HTML5 parsers treat <pre/>, <i/> and other empty, non-void XHTML
/// elements as *start* tags. Expand only actual XML element ranges, never
/// patterns in quoted text, attributes, scripts or comments.
fn html_input<'a>(path: &str, source: &'a str) -> Cow<'a, str> {
    let source = source.trim_start_matches('\u{feff}');
    if !source.contains("/>")
        || !(path.to_ascii_lowercase().ends_with(".xhtml")
            || source.starts_with("<?xml")
            || source.contains("http://www.w3.org/1999/xhtml"))
    {
        return Cow::Borrowed(source);
    }
    let Ok(doc) = Document::parse(source) else {
        return Cow::Borrowed(source);
    };
    let mut expanded = String::new();
    let mut from = 0;
    for node in doc.descendants().filter(Xml::is_element) {
        let range = node.range();
        let tag = &source[range.clone()];
        if !tag.ends_with("/>")
            || matches!(
                node.tag_name().name(),
                "area"
                    | "base"
                    | "br"
                    | "col"
                    | "embed"
                    | "hr"
                    | "img"
                    | "input"
                    | "link"
                    | "meta"
                    | "param"
                    | "source"
                    | "track"
                    | "wbr"
            )
        {
            continue;
        }
        let name = tag[1..]
            .split([' ', '\n', '\r', '\t', '/'])
            .next()
            .unwrap_or_default();
        expanded.push_str(&source[from..range.end - 2]);
        expanded.push_str("></");
        expanded.push_str(name);
        expanded.push('>');
        from = range.end;
    }
    if from == 0 {
        return Cow::Borrowed(source);
    }
    expanded.push_str(&source[from..]);
    Cow::Owned(expanded)
}

impl Page {
    fn raster(path: &str, cover: bool) -> Self {
        let mut page = Self {
            path: path.into(),
            ..Self::default()
        };
        let section = page.section(if cover { "cover" } else { "section" }, 0, None);
        page.blocks.push(Block {
            section,
            role: "figure",
            lang: None,
            inline: Inline::default(),
            omitted: false,
            start: false,
            literal: false,
            image: Some(Illustration {
                src: None,
                alt: None,
                cover,
                full: true,
            }),
        });
        page
    }

    fn parse(book: &mut BookBuilder, path: &str, source: &str, standalone: bool) -> Result<Self> {
        let dom = Html::parse_document(&html_input(path, source));
        let html = dom.root_element();
        let mut page = Self {
            path: path.into(),
            ..Self::default()
        };
        let body = html
            .child_elements()
            .find(|el| el.value().name() == "body")
            .context("no HTML body")?;
        for node in html
            .child_elements()
            .filter(|el| el.value().name() == "head")
            .flat_map(|el| el.child_elements())
        {
            match node.value().name() {
                "title" => {
                    let title = node.text().collect::<String>();
                    let title = title.trim();
                    if !title.is_empty() {
                        page.title = Some(title.to_owned());
                        if book.title.is_none() {
                            book.title = page.title.clone();
                        }
                    }
                }
                "meta" if standalone => {
                    let Some(value) = node.attr("content") else {
                        continue;
                    };
                    match node
                        .attr("name")
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "author" | "dc.creator" | "dcterms.creator" => {
                            credit(book, value, "author")
                        }
                        role @ ("editor" | "translator" | "illustrator") => {
                            credit(book, value, role)
                        }
                        "dc.title" if !value.trim().is_empty() => {
                            book.title = Some(value.trim().into())
                        }
                        "dc.language" => book.lang = language(value),
                        _ => (),
                    }
                }
                "base" => {
                    page.warn("Ignored base URL. Review relative links and images.");
                }
                "script" => {
                    page.warn("Discarded active or embedded content.");
                }
                "style" | "link" if node.value().name() == "style" || has(node, "stylesheet") => {
                    page.warn(
                        "Stylesheets not applied. Check layout, generated text and emphasis.",
                    );
                }
                _ => (),
            }
        }
        let lang = attr_lang(body).or_else(|| attr_lang(html));
        if book.lang.is_none() {
            book.lang = lang.and_then(language);
        }
        let style = Style {
            role: "paragraph",
            lang,
            literal: false,
            verse: false,
            cover: page
                .title
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("cover")),
            in_note: false,
            note_list: false,
            heading: None,
        };
        page.walk(body, style, 0)?;
        if book.title.is_none() {
            book.title = page.sections.iter().find_map(|s| s.title.clone());
        }
        Ok(page)
    }

    fn warn(&mut self, message: &str) {
        self.warnings.insert(message.to_owned());
    }

    fn anchor(&mut self, el: ElementRef<'_>) {
        if let Some(id) = element_id(el) {
            let at = self.blocks.len();
            if *self.anchors.entry(id.into()).or_insert(at) != at {
                self.ambiguous.insert(id.into());
            }
        }
    }

    fn section(&mut self, role: &'static str, rank: u8, title: Option<String>) -> usize {
        let index = self.sections.len();
        self.sections.push(Section {
            parent: self.current,
            title,
            role,
            rank,
            starts_at: self.blocks.len(),
            id: None,
        });
        self.current = Some(index);
        index
    }

    fn heading(&mut self, level: u8, text: &str) {
        let title = Some(text.to_owned());
        while let Some(index) = self.current {
            let section = &mut self.sections[index];
            if section.rank == 0 && section.starts_at == self.blocks.len() {
                section.title = title;
                return;
            }
            if section.rank < level {
                break;
            }
            self.current = section.parent;
        }
        let role = if self.current.is_some() {
            "section"
        } else {
            "chapter"
        };
        self.section(role, level, title);
    }

    fn flush(&mut self, style: Style, image: Option<Illustration>) {
        let inline = std::mem::take(&mut self.pending);
        if image.is_none() && inline.text.trim_matches(html_space).is_empty() {
            return;
        }
        if let Some(level) = style
            .heading
            .filter(|_| image.is_none() && !inline.text.trim().is_empty())
        {
            self.heading(level, &inline.text);
        }
        let section = self
            .current
            .unwrap_or_else(|| self.section("section", 1, self.title.clone()));
        let lang = style.lang.and_then(language);
        if style.lang.is_some() && lang.is_none() {
            self.warn("Invalid block language tag omitted.");
        }
        self.blocks.push(Block {
            section,
            lang,
            inline,
            role: style.role,
            image,
            omitted: false,
            start: false,
            literal: style.literal,
        });
    }

    fn in_contents(&self) -> bool {
        let mut section = self.current;
        while let Some(i) = section {
            if contents(&self.sections[i]) {
                return true;
            }
            section = self.sections[i].parent;
        }
        false
    }

    fn walk_children<'a>(
        &mut self,
        el: ElementRef<'a>,
        style: Style<'a>,
        depth: usize,
    ) -> Result<()> {
        let mut list = (matches!(el.value().name(), "ul" | "ol")
            && !style.in_note
            && !style.note_list
            && !self.in_contents()
            && !css(el, "list-style-type", &["none"])
            && !css(el, "list-style", &["none"]))
        .then(|| List::new(el));
        if list.is_some()
            && (el.attr("type").is_some()
                || css(
                    el,
                    "list-style-type",
                    &[
                        "upper-roman",
                        "lower-roman",
                        "lower-alpha",
                        "upper-alpha",
                        "square",
                        "circle",
                    ],
                ))
        {
            self.warn("List markers normalized to decimal numbers or bullets.");
        }
        for child in el.children() {
            if let Some(text) = child.value().as_text() {
                // Exporters sometimes encode a line boundary twice, as a br
                // followed by a newline. Keep further blank lines and indents.
                let after_br = std::mem::take(&mut self.pending.explicit_break);
                let text = if style.literal && after_br && text.starts_with('\n') {
                    self.warn("Combined adjacent <br> and newline in preformatted text. Check line spacing.");
                    &text[1..]
                } else {
                    text
                };
                self.pending.add(text, style);
            } else if let Some(child) = ElementRef::wrap(child) {
                let first = self.blocks.len();
                self.walk(child, style, depth + 1)?;
                if let Some(counter) = list.as_mut().filter(|_| child.value().name() == "li") {
                    counter.decorate(child, self.blocks.get_mut(first));
                }
            }
        }
        Ok(())
    }

    // Only one-line, rectangular data tables can be represented faithfully as
    // TSV. Keep captions separate. Let the normal walker handle complex cells,
    // contents links and tables with destinations inside them.
    fn table<'a>(&mut self, el: ElementRef<'a>, style: Style<'a>, depth: usize) -> Result<bool> {
        if self.in_contents()
            || has(el, "toc")
            || has(el, "contents")
            || style.literal
            || style.verse
        {
            return Ok(false);
        }
        let mut rows = vec![];
        let mut columns = None;
        for node in el.descendent_elements().skip(1) {
            let tag = node.value().name();
            if element_id(node).is_some()
                || attr_lang(node).is_some()
                || node.attr("hidden").is_some()
                || css(node, "display", &["none"])
                || css(node, "visibility", &["hidden"])
                || css(node, "white-space", &["pre", "pre-wrap", "break-spaces"])
                || node.attr("xml:space") == Some("preserve")
                || ["footnote", "endnote", "line", "verse"]
                    .iter()
                    .any(|t| has(node, t))
            {
                return Ok(false);
            }
            match tag {
                "tr" => {
                    let count = node.child_elements().count();
                    if count < 2 || *columns.get_or_insert(count) != count {
                        return Ok(false);
                    }
                    rows.push(node);
                }
                "td" | "th"
                    if node.attr("rowspan").unwrap_or("1") == "1"
                        && node.attr("colspan").unwrap_or("1") == "1" => {}
                "caption" | "col" | "colgroup" | "thead" | "tbody" | "tfoot" | "span" | "em"
                | "strong" | "b" | "i" | "cite" | "code" | "sub" | "sup" | "samp" | "kbd"
                | "small" | "abbr" | "a" => (),
                _ => return Ok(false),
            }
        }
        if rows.is_empty()
            || rows.iter().all(|row| {
                row.descendent_elements()
                    .any(|n| n.value().name() == "a" && n.attr("href").is_some())
            })
        {
            // Contents tables can be identified by the EPUB navigation map
            // only after parsing. Do not merge their individual link rows.
            return Ok(false);
        }
        self.flush(style, None);
        self.anchor(el);
        let style = Style {
            heading: None,
            lang: attr_lang(el).or(style.lang),
            ..style
        };
        for caption in el
            .child_elements()
            .filter(|node| node.value().name() == "caption")
        {
            self.walk(caption, style, depth + 1)?;
        }
        let mut table = Inline::default();
        for (i, row) in rows.into_iter().enumerate() {
            if i > 0 {
                table.text.push('\n');
            }
            for (j, cell) in row.child_elements().enumerate() {
                if j > 0 {
                    table.text.push('\t');
                }
                let start = table.text.len();
                self.walk_children(cell, style, depth + 3)?;
                table.append(std::mem::take(&mut self.pending));
                if start < table.text.len() {
                    let header = (cell.value().name() == "th").then_some("strong");
                    for role in header.into_iter().chain(inline_roles(cell)) {
                        table.spans.push(Span {
                            annotation: Annotation::Mark(role),
                            range: start..table.text.len(),
                        });
                    }
                }
            }
        }
        self.pending = table;
        self.flush(
            Style {
                role: "code",
                literal: true,
                ..style
            },
            None,
        );
        Ok(true)
    }

    fn walk<'a>(&mut self, el: ElementRef<'a>, inherited: Style<'a>, depth: usize) -> Result<()> {
        ensure!(
            depth < MAX_DEPTH,
            "HTML nesting exceeds {MAX_DEPTH} elements"
        );
        let tag = el.value().name();
        if el.value().attrs().any(|(name, _)| name.starts_with("on")) {
            self.warn("Discarded active or embedded content.");
        }
        let note = tag != "a"
            && !inherited.in_note
            && (has(el, "footnote") || has(el, "endnote") || (inherited.note_list && tag == "li"));
        if inherited.in_note
            && tag == "a"
            && (has(el, "backlink") || has(el, "footnote-backref") || has(el, "reversefootnote"))
        {
            return Ok(());
        }
        if !note
            && (el.attr("hidden").is_some()
                || css(el, "display", &["none"])
                || css(el, "visibility", &["hidden"]))
        {
            self.warn("Omitted hidden content.");
            return Ok(());
        }
        match tag {
            "script" | "iframe" | "embed" | "object" | "audio" | "video" | "canvas"
            | "template" | "noscript" | "input" | "button" | "select" | "textarea" => {
                self.warn("Discarded active or embedded content.");
                return Ok(());
            }
            "style" | "title" | "desc" | "metadata" => return Ok(()),
            "nav" if !has(el, "toc") && !has(el, "contents") => {
                self.warn("Omitted non-contents navigation.");
                return Ok(());
            }
            "br" => {
                self.pending.space = false;
                self.pending.text.push('\n');
                self.pending.explicit_break = true;
                return Ok(());
            }
            "img" | "image" => {
                if !self.pending.text.trim().is_empty() {
                    self.warn("An inline image splits a text block.");
                }
                self.flush(inherited, None);
                self.anchor(el);
                let src = el
                    .attr("src")
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| el.attr("data-src"))
                    .or_else(|| {
                        el.value()
                            .attrs()
                            .find_map(|(k, v)| (k == "href").then_some(v))
                    });
                let alt = ["alt", "aria-label", "title"]
                    .iter()
                    .filter_map(|attr| el.attr(attr))
                    .map(str::trim)
                    .find(|s| !s.is_empty())
                    .map(String::from)
                    .or_else(|| {
                        el.ancestors()
                            .filter_map(ElementRef::wrap)
                            .find(|a| a.value().name() == "svg")
                            .and_then(|svg| {
                                svg.child_elements()
                                    .filter(|n| matches!(n.value().name(), "title" | "desc"))
                                    .map(|n| n.text().collect::<String>().trim().to_owned())
                                    .find(|s| !s.is_empty())
                            })
                    });
                self.flush(
                    inherited,
                    Some(Illustration {
                        src: Some(src.unwrap_or_default().into()),
                        alt,
                        cover: inherited.cover || has(el, "cover"),
                        full: el.attr("width") == Some("100%") || css(el, "width", &["100%"]),
                    }),
                );
                return Ok(());
            }
            "svg" => self.warn("Only embedded raster images and text retained from SVG."),
            "table" => {
                if self.table(el, inherited, depth)? {
                    self.warn("Data table retained as tab-separated rows. Check visual alignment.");
                    return Ok(());
                }
                self.warn("Table cells kept as separate blocks in source order. Check merged cells and layout.");
            }
            "math" => {
                // Never append both the visual formula and its alternate
                // representation. Prefer author-supplied text when available.
                let alternative = el
                    .attr("alttext")
                    .or_else(|| el.attr("aria-label"))
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(text) = alternative {
                    self.anchor(el);
                    self.pending.add(text, inherited);
                    self.warn("MathML represented by the supplied text alternative.");
                    return Ok(());
                }
                self.warn("Math markup flattened to text. Verify notation against the source.");
            }
            "annotation" | "annotation-xml"
                if el
                    .parent()
                    .and_then(ElementRef::wrap)
                    .is_some_and(|node| node.value().name() == "semantics") =>
            {
                return Ok(());
            }
            "hr" => self.warn("Horizontal rule omitted."),
            _ => (),
        }
        let heading = heading_level(tag);
        let section = section_role(el);
        let line = has(el, "line") || has(el, "verse");
        let boundary = is_boundary(tag) || heading.is_some() || section.is_some() || note || line;
        if boundary {
            self.flush(inherited, None);
        }
        let previous = self.current;
        let starts_at = self.blocks.len();
        self.anchor(el);
        if let Some(role) = section {
            let label = el
                .attr("aria-label")
                .filter(|s| !s.trim().is_empty())
                .map(String::from);
            self.section(role, 0, label);
        }
        let mut style = inherited;
        if let Some(lang) = attr_lang(el) {
            if !boundary && !inherited.lang.is_some_and(|s| s.eq_ignore_ascii_case(lang)) {
                self.warn("Mixed inline languages. Check block language assignments.");
            }
            if boundary {
                style.lang = Some(lang);
            }
        }
        style.cover |= has(el, "cover") || el.attr("id") == Some("cover");
        style.note_list |= has(el, "endnotes") || has(el, "footnotes");
        style.in_note |= note;
        style.literal |= tag == "pre"
            || el.attr("xml:space") == Some("preserve")
            || css(el, "white-space", &["pre", "pre-wrap", "break-spaces"]);
        style.verse |= line || has(el, "poetry") || has(el, "poem") || has(el, "stanza");
        if boundary {
            style.heading = heading;
            style.role = match tag {
                _ if style.in_note => "footnote",
                _ if heading.is_some() => "heading",
                "figcaption" | "caption" => "caption",
                _ if has(el, "stage-direction") || has(el, "direction") => "direction",
                _ if style.verse => "line",
                "pre" => "code",
                "li" | "dd" | "dt" => "item",
                "blockquote" => "quotation",
                _ => inherited.role,
            };
        }

        let start = self.pending.text.len();
        let had_space = self.pending.space;
        self.walk_children(el, style, depth)?;

        if boundary {
            if self.blocks.len() == starts_at && !self.pending.text.is_empty() {
                for role in inline_roles(el) {
                    self.pending.spans.push(Span {
                        range: 0..self.pending.text.len(),
                        annotation: Annotation::Mark(role),
                    });
                }
            }
            self.flush(style, None);
            if tag == "tr" && self.blocks.len() == starts_at + 2 {
                self.table_rows.push(starts_at..self.blocks.len());
            }
            if tag == "table"
                && self.blocks[starts_at..]
                    .iter()
                    .flat_map(Block::links)
                    .nth(1)
                    .is_some()
            {
                self.linked_tables.push(starts_at..self.blocks.len());
            }
            // A typed note may keep its id on the first anchor instead of its
            // container. Untyped blocks qualify only for explicit noterefs.
            if self.blocks.len() > starts_at
                && (note || (!inherited.in_note && matches!(tag, "p" | "li" | "aside")))
            {
                let id = element_id(el).or_else(|| {
                    if !note {
                        return None;
                    }
                    el.descendent_elements().find_map(element_id)
                });
                if let Some(id) = id {
                    let endnote = has(el, "endnote")
                        || (inherited.note_list
                            && el
                                .ancestors()
                                .filter_map(ElementRef::wrap)
                                .any(|a| has(a, "endnotes")));
                    self.definitions.push(Definition {
                        id: id.into(),
                        range: starts_at..self.blocks.len(),
                        semantic: note,
                        role: if endnote { "endnote" } else { "footnote" },
                        linked: false,
                    });
                }
            }
            if section.is_some() {
                self.current = previous;
            }
        } else {
            let link = if tag == "a" && el.attr("href").is_some() {
                let required = has(el, "noteref")
                    || has(el, "fnanchor")
                    || has(el, "footnote-ref")
                    || has(el, "footnote");
                if let Some(key) = target(&self.path, el.attr("href").unwrap_or_default()) {
                    Some(Annotation::Link(key, required))
                } else {
                    self.warn(if required {
                        "Invalid or non-local note reference."
                    } else {
                        "External or invalid hyperlink omitted. Link label retained."
                    });
                    None
                }
            } else {
                None
            };
            for annotation in link
                .into_iter()
                .chain(inline_roles(el).map(Annotation::Mark))
            {
                let end = self.pending.text.len();
                if self.blocks.len() != starts_at {
                    self.warn("Inline annotation crossed a block boundary and was omitted.");
                } else if end > start {
                    let start = start
                        + usize::from(had_space && self.pending.text[start..].starts_with(' '));
                    if start < end {
                        self.pending.spans.push(Span {
                            range: start..end,
                            annotation,
                        });
                    }
                } else if matches!(annotation, Annotation::Link(_, true)) {
                    self.warn("Note reference without a text anchor.");
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct References {
    explicit: bool,
    count: usize,
}

fn references(pages: &[Page]) -> HashMap<Target, References> {
    let mut refs: HashMap<Target, References> = HashMap::new();
    for block in pages.iter().flat_map(|page| &page.blocks) {
        if block.role == "footnote" {
            continue;
        }
        for span in &block.inline.spans {
            if let Annotation::Link(key, required) = &span.annotation {
                let entry = refs.entry(key.clone()).or_default();
                entry.explicit |= *required;
                entry.count += 1;
            }
        }
    }
    refs
}

// Notes must immediately follow their citing block. Collect them before
// writing any body records, including notes in a non-linear EPUB document.
fn notes(pages: &mut [Page], refs: &HashMap<Target, References>) -> HashMap<Target, Note> {
    let mut result = HashMap::new();
    let mut remaining = TEXT_BUDGET as usize;
    for page in pages {
        for def in &mut page.definitions {
            let key = (page.path.clone(), def.id.clone());
            let Some(calls) = refs.get(&key) else {
                continue;
            };
            if !calls.explicit && !def.semantic {
                continue;
            }
            if page.ambiguous.contains(&def.id) || result.contains_key(&key) {
                page.warnings
                    .insert(format!("Duplicate note id #{}. Check the target.", def.id));
                continue;
            }
            let rows = &mut page.blocks[def.range.clone()];
            if rows.iter().any(|r| r.omitted) {
                page.warnings
                    .insert("Overlapping note definitions. Check note targets.".into());
                continue;
            }
            // Repeating a large definition at every reference can inflate
            // even a tiny book. Fall back to one lossless linked section.
            let bytes = rows.iter().map(|r| r.inline.text.len() + 1).sum::<usize>();
            let copies = bytes.saturating_mul(calls.count);
            if copies > remaining
                || rows
                    .iter()
                    .any(|r| r.image.is_some() || r.lang != rows[0].lang)
            {
                def.linked = true;
                continue;
            }
            remaining -= copies;
            let text = rows
                .iter()
                .map(|r| r.inline.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if rows.iter().any(|r| !r.inline.spans.is_empty()) {
                page.warnings
                    .insert("Note formatting and links flattened to plain text.".into());
            }
            result.insert(
                key,
                Note {
                    role: def.role,
                    text,
                    lang: rows[0].lang.clone(),
                },
            );
            for row in rows {
                row.omitted = true;
            }
        }
    }
    result
}

/// Map navigation targets to actual blocks. A chapter may start with an
/// empty anchor and continue in the next XHTML file, even through an
/// intervening plate. Keep navigation parents open across these boundaries.
fn organize(book: &mut BookBuilder, pages: &mut [Page], outline: &[NavPoint]) -> Vec<Section> {
    let mut hits = vec![BTreeMap::new(); pages.len()];
    let documents: HashMap<_, _> = pages
        .iter()
        .enumerate()
        .map(|(i, p)| (p.path.as_str(), i))
        .collect();
    for (index, point) in outline.iter().enumerate() {
        let (path, id) = &point.target;
        let Some(&doc) = documents.get(path.as_str()) else {
            continue;
        };
        let page = &pages[doc];
        let at = if id.is_empty() {
            Some(0)
        } else {
            page.anchors.get(id).copied()
        };
        if let Some(at) = at.filter(|&at| page.blocks.get(at).is_some_and(|b| !b.omitted)) {
            hits[doc].entry(at).or_insert(index);
        } else if at.is_none() {
            book.warn(
                path,
                &format!("Unresolved navigation target #{id}. Retained source order."),
            );
        }
    }
    let mut upcoming = vec![None; pages.len()];
    let mut next = None;
    for (i, entries) in hits.iter().enumerate().rev() {
        next = entries.values().next().copied().or(next);
        upcoming[i] = next;
    }
    let mut sections = Vec::new();
    let mut stack: Vec<(usize, usize)> = vec![];
    let mut started = false;
    for (i, page) in pages.iter_mut().enumerate() {
        let base = sections.len();
        for mut s in page.sections.drain(..) {
            s.parent = s.parent.map(|p| base + p);
            sections.push(s);
        }
        let mut active = None;
        if let (Some(&(last, section)), Some(next)) = (stack.last(), upcoming[i]) {
            // Only join a prefix when the two navigation entries actually
            // share an enclosing part. Unrelated front matter stays separate.
            let parent = outline[next].parent;
            let untitled = hits[i].is_empty()
                && page.title == book.title
                && page
                    .blocks
                    .iter()
                    .all(|b| b.role != "heading" && b.image.is_none())
                && sections[base..]
                    .iter()
                    .all(|s| s.title.is_none() && matches!(s.role, "chapter" | "section"));
            if untitled
                || (parent.is_some() && (parent == outline[last].parent || parent == Some(last)))
            {
                active = Some(section);
            }
        }
        // If a document opens with a notice immediately before its named
        // heading, group the whole notice under that heading only once.
        if let Some((&at, &point)) = hits[i].first_key_value() {
            if at > 0
                && active.is_none()
                && page.title.as_deref() == Some(&outline[point].title)
                && page.blocks[..at]
                    .iter()
                    .all(|b| b.role != "heading" && b.image.is_none())
            {
                hits[i].remove(&at);
                hits[i].insert(0, point);
            }
        }
        for (at, block) in page.blocks.iter_mut().enumerate() {
            block.section += base;
            if block.omitted {
                continue;
            }
            if let Some(&index) = hits[i].get(&at) {
                let point = &outline[index];
                while stack
                    .last()
                    .is_some_and(|&(id, _)| Some(id) != point.parent)
                {
                    stack.pop();
                }
                let parent = stack.last().map(|&(_, section)| section);
                if point.parent.is_some() && parent.is_none() {
                    book.warn(&page.path,"Navigation parent unavailable in reading order. Kept its children at top level.");
                }
                let source = &sections[block.section];
                let role = if source.rank == 0 && source.role != "section" {
                    source.role
                } else if parent.is_some() {
                    "section"
                } else {
                    "chapter"
                };
                let section = sections.len();
                sections.push(Section {
                    parent,
                    title: Some(point.title.clone()),
                    role,
                    rank: 0,
                    starts_at: at,
                    id: None,
                });
                stack.push((index, section));
                active = Some(section);
                if !started && block.image.is_none() {
                    block.start = true;
                    started = true;
                }
            }
            if let Some(section) = active {
                // Lesser headings remain citable blocks. Avoid inventing an
                // entire chapter for a subtitle, byline or continuation file.
                block.section = section;
            } else {
                stack.clear();
            }
        }
    }
    separate_after_contents(pages, &mut sections);
    sections
}

/// A printed contents table may be followed by an unnumbered plate and
/// dedication, or an unlisted epigraph in a separate spine document. The
/// navigation outline alone would put these passages inside Contents.
fn separate_after_contents(pages: &mut [Page], sections: &mut Vec<Section>) {
    if pages.iter().all(|p| p.linked_tables.is_empty()) {
        return;
    }
    let documents: HashMap<_, _> = pages
        .iter()
        .enumerate()
        .map(|(i, p)| (p.path.as_str(), i))
        .collect();
    let mut ends = HashMap::new();
    for (doc, page) in pages.iter().enumerate() {
        for table in &page.linked_tables {
            let section = page.blocks[table.end - 1].section;
            // A back-of-book index must not create front matter.
            let mut links = page.blocks[table.clone()].iter().flat_map(Block::links);
            if contents(&sections[section])
                && links.all(|(path, id)| {
                    documents.get(path.as_str()).is_some_and(|&dest| {
                        dest > doc
                            || (dest == doc
                                && page.anchors.get(id).is_some_and(|&at| at >= table.end))
                    })
                })
            {
                ends.insert(section, (doc, table.end));
            }
        }
    }
    // Split only a leaf section after its last table. A nested contents
    // hierarchy can return to its parent after intervening subsections.
    for parent in sections.iter().filter_map(|s| s.parent) {
        ends.remove(&parent);
    }
    for (index, (doc, end)) in ends {
        let across_files = end == pages[doc].blocks.len();
        let trailing: Vec<_> = pages[doc..]
            .iter_mut()
            .enumerate()
            .flat_map(|(i, p)| &mut p.blocks[if i == 0 { end } else { 0 }..])
            // Attached footnotes keep their provisional source section.
            // They must not cut the surrounding reading order in two.
            .filter(|b| !b.omitted)
            .take_while(|b| b.section == index)
            .collect();
        let starts_with_plate = trailing.first().is_some_and(|b| b.image.is_some());
        if (!across_files && !starts_with_plate)
            || !trailing.iter().any(|b| b.image.is_none())
            || trailing.iter().any(|b| b.links().next().is_some())
        {
            continue;
        }
        let section = sections.len();
        sections.push(Section {
            parent: sections[index].parent,
            title: None,
            role: "front-matter",
            rank: 0,
            starts_at: if across_files { 0 } else { end },
            id: None,
        });
        for block in trailing {
            block.section = section;
        }
    }
}

fn label(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

struct Destination {
    section: usize,
    note: bool,
    // An empty anchor can end one XHTML file just before a new chapter
    // starts in another. Confirm the visible label before crossing that seam.
    expected_label: Option<String>,
}

#[derive(Default)]
struct Links {
    targets: HashMap<Target, Destination>,
    // Text for a forward reference can be emitted long before the section
    // has a public ID. Resolve it only after all non-empty sections exist.
    pending: Vec<(usize, usize, Value)>,
}

impl Links {
    fn prepare(pages: &mut [Page], sections: &mut [Section]) -> Self {
        for section in sections.iter_mut() {
            if contents(section) {
                section.role = "contents";
            }
        }
        let mut links = Self::default();
        let mut first = HashMap::new();
        let mut documents = HashSet::new();
        let mut repeated = HashSet::new();
        for (doc, page) in pages.iter().enumerate() {
            if !documents.insert(&page.path) {
                repeated.insert(&page.path);
            }
            for (i, block) in page.blocks.iter().enumerate().filter(|(_, b)| !b.omitted) {
                first.entry(block.section).or_insert((doc, i));
            }
        }
        for (doc, page) in pages.iter().enumerate() {
            if repeated.contains(&page.path) {
                continue;
            }
            let anchors = page
                .anchors
                .iter()
                .map(|(id, &at)| (id.as_str(), at))
                .chain([("", 0)]);
            for (id, at) in anchors {
                if page.ambiguous.contains(id) {
                    continue;
                }
                let crossing = at == page.blocks.len() && !id.is_empty();
                let position = if crossing { (doc + 1, 0) } else { (doc, at) };
                let Some(block) = pages.get(position.0).and_then(|p| p.blocks.get(position.1))
                else {
                    continue;
                };
                if block.omitted || first.get(&block.section) != Some(&position) {
                    continue;
                }
                let expected_label = if crossing {
                    if block.role != "heading" {
                        continue;
                    }
                    Some(label(&block.inline.text))
                } else {
                    None
                };
                links.targets.insert(
                    (page.path.clone(), id.into()),
                    Destination {
                        section: block.section,
                        note: false,
                        expected_label,
                    },
                );
            }
        }
        for page in pages {
            for row in &page.table_rows {
                let [number, title] = &mut page.blocks[row.clone()] else {
                    continue;
                };
                if sections[number.section].role != "contents"
                    || number.section != title.section
                    || title.inline.text.is_empty()
                    || title
                        .inline
                        .spans
                        .iter()
                        .any(|s| matches!(s.annotation, Annotation::Link(..)))
                {
                    continue;
                }
                // A two-cell row can link only the chapter number. Extend
                // its target when both cells together reproduce the actual
                // section title; never absorb an unrelated page number.
                let Some(key) =
                    number
                        .inline
                        .spans
                        .iter()
                        .find_map(|span| match &span.annotation {
                            Annotation::Link(key, false)
                                if span.range == (0..number.inline.text.len()) =>
                            {
                                Some(key)
                            }
                            _ => None,
                        })
                else {
                    continue;
                };
                let Some(dst) = links.targets.get(key) else {
                    continue;
                };
                let Some(destination) = &sections[dst.section].title else {
                    continue;
                };
                let both = format!("{} {}", number.inline.text, title.inline.text);
                if dst.expected_label.is_none() && label(destination) == label(&both) {
                    title.inline.spans.push(Span {
                        range: 0..title.inline.text.len(),
                        annotation: Annotation::Link(key.clone(), false),
                    });
                }
            }
        }
        links
    }

    // A plain note record cannot carry a figure or a change of language.
    // Keep such notes navigable as sections. From non-linear documents only
    // include the requested ranges, never the rest of an auxiliary file.
    fn link_notes(&mut self, pages: &mut [Page], linear: usize, sections: &mut Vec<Section>) {
        for (index, page) in pages.iter_mut().enumerate() {
            let auxiliary = index >= linear;
            if auxiliary {
                for block in &mut page.blocks {
                    block.omitted = true;
                }
            }
            for def in page.definitions.iter().filter(|def| def.linked) {
                let rows = &mut page.blocks[def.range.clone()];
                let parent = (!auxiliary).then_some(rows[0].section);
                if parent.is_some_and(|i| rows.iter().any(|row| row.section != i)) {
                    page.warnings
                        .insert("A note crosses multiple sections. Retained source order.".into());
                    continue;
                }
                let section = sections.len();
                sections.push(Section {
                    parent,
                    title: None,
                    role: def.role,
                    rank: 0,
                    starts_at: def.range.start,
                    id: None,
                });
                for row in rows {
                    row.section = section;
                    row.omitted = false;
                }
                self.targets.insert(
                    (page.path.clone(), def.id.clone()),
                    Destination {
                        section,
                        note: true,
                        expected_label: None,
                    },
                );
                page.warnings.insert(
                    "Complex or frequently repeated note retained as a linked section.".into(),
                );
            }
        }
    }

    fn finish(self, book: &mut BookBuilder, sections: &[Section]) {
        for (row, section, mut mark) in self.pending {
            let Some(to) = &sections[section].id else {
                book.warn(
                    "navigation",
                    "Link to an empty section omitted. Label retained.",
                );
                continue;
            };
            mark["role"] = "link".into();
            mark["to"] = to.clone().into();
            let marks = &mut book.body[row]["marks"];
            if let Some(existing) = marks.as_array_mut() {
                existing.push(mark);
            } else {
                *marks = Value::Array(vec![mark]);
            }
        }
    }
}

// Delay section records until a visible block actually needs one. This also
// handles empty wrappers and chapters consisting entirely of resolved notes.
fn select(book: &mut BookBuilder, sections: &mut [Section], index: usize) -> String {
    if let Some(id) = &sections[index].id {
        return id.clone();
    }
    let parent = sections[index].parent.map(|i| select(book, sections, i));
    let s = &mut sections[index];
    let id = book.section(s.title.as_deref(), s.role, parent.as_deref());
    s.id = Some(id.clone());
    id
}

fn write_text(
    book: &mut BookBuilder,
    path: &str,
    block: &Block,
    notes: &HashMap<Target, Note>,
    links: &mut Links,
) -> Result<()> {
    let inline = &block.inline;
    let lines = block.role == "line" && !inline.text.trim_matches('\n').is_empty();
    // Verse can have thousands of marked lines in one preformatted block.
    // Carry only annotations overlapping the current line to the next one.
    let mut spans: Vec<_> = inline.spans.iter().collect();
    if lines {
        spans.sort_by_key(|s| s.range.start);
    }
    let mut upcoming = spans.into_iter().peekable();
    let mut active = Vec::<&Span>::new();
    let mut from = 0;
    loop {
        let to = if lines {
            // A blank stanza line is an extra newline in the preceding
            // block. Joining preformatted verse blocks with LF then exactly
            // recovers the source text, including visible indentation.
            inline.text[from..]
                .match_indices('\n')
                .map(|(i, _)| from + i)
                .find(|&i| {
                    i > from
                        && !inline.text[i + 1..].starts_with('\n')
                        && (i + 1 < inline.text.len() || !block.literal)
                })
        } else {
            None
        };
        let end = to.unwrap_or(inline.text.len());
        let text = &inline.text[from..end];
        if !text.is_empty() {
            ensure!(book.blocks < 500_000, "too many text blocks in {path}");
            active.retain(|s| s.range.end > from);
            while let Some(span) = upcoming.next_if(|s| s.range.start < end) {
                active.push(span);
            }
            ensure!(
                text.len().saturating_mul(active.len()) <= TEXT_BUDGET as usize,
                "excessive annotation density in a single block in {path}"
            );
            let mut extra = json!({});
            if block.lang.is_some() && book.lang != block.lang {
                extra["lang"] = json!(block.lang);
            }
            let mut marks = vec![];
            let mut marked = HashSet::new();
            let mut attached = vec![];
            let mut last_link_end = 0;
            for span in &active {
                let left = from.max(span.range.start);
                let right = end.min(span.range.end);
                if left >= right {
                    continue;
                }
                let range = (left - from)..(right - from);
                match &span.annotation {
                    Annotation::Mark(role) => {
                        if !marked.insert((*role, left, right)) {
                            continue;
                        }
                        let mut mark = selector(text, range)?;
                        mark["role"] = (*role).into();
                        marks.push(mark);
                    }
                    Annotation::Link(key, required) => {
                        if let Some(note) = notes.get(key).filter(|_| block.role != "footnote") {
                            if left == span.range.start {
                                attached.push((selector(text, range)?, note));
                            }
                        } else if *required && !links.targets.get(key).is_some_and(|d| d.note) {
                            book.warn(
                                path,
                                &format!("Unresolved note {}#{}. Marker retained.", key.0, key.1),
                            );
                        } else if let Some(dst) = links.targets.get(key).filter(|dst| {
                            dst.expected_label
                                .as_ref()
                                .is_none_or(|expected| *expected == label(&text[range.clone()]))
                        }) {
                            if range.start < last_link_end {
                                book.warn(path, "Overlapping hyperlink omitted. Label retained.");
                            } else {
                                last_link_end = range.end;
                                links.pending.push((
                                    book.body.len(),
                                    dst.section,
                                    selector(text, range)?,
                                ));
                            }
                        } else {
                            book.warn(
                                path,
                                &format!(
                                    "No unique section for {}#{}. Link label retained.",
                                    key.0, key.1
                                ),
                            );
                        }
                    }
                }
            }
            if !marks.is_empty() {
                extra["marks"] = Value::Array(marks);
            }
            let id = book.block(Some(text), block.role, extra);
            if block.start && from == 0 && book.header["start"].is_null() {
                book.header["start"] = id.clone().into();
            }
            for (target, note) in attached {
                let lang = note
                    .lang
                    .as_deref()
                    .filter(|&s| Some(s) != book.lang.as_deref())
                    .map(String::from);
                book.note(&id, target, &note.text, note.role, lang.as_deref());
            }
        }
        let Some(boundary) = to else {
            break;
        };
        from = boundary + 1;
    }
    Ok(())
}

fn emit(
    book: &mut BookBuilder,
    files: &mut Resources,
    page: &mut Page,
    sections: &mut [Section],
    notes: &HashMap<Target, Note>,
    links: &mut Links,
) -> Result<()> {
    for block in &page.blocks {
        if block.omitted {
            continue;
        }
        if let Some(image) = &block.image {
            let loaded = match &image.src {
                Some(src) => files.image(book, &page.path, src),
                None => files.image_path(book, &page.path),
            };
            let asset = match loaded {
                Ok(asset) => asset,
                Err(e) => {
                    // Do not echo a signed URL, data payload or URL credentials
                    // into the review report. A local filename is useful.
                    let src = image.src.as_deref().unwrap_or(&page.path);
                    let name = if src.contains(':') || src.starts_with("//") {
                        "non-file reference".to_owned()
                    } else {
                        src.split(['?', '#'])
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .take(96)
                            .collect()
                    };
                    book.warn(&page.path, &format!("Skipped image {name:?}: {e}"));
                    if let Some(alt) = &image.alt {
                        book.parent = Some(select(book, sections, block.section));
                        book.block(Some(alt), "caption", Value::Null);
                    }
                    continue;
                }
            };
            if image.cover && book.header["cover"].is_null() {
                book.header["cover"] = asset.clone().into();
            }
            let is_cover = image.cover || (page.blocks.len() == 1 && book.header["cover"] == asset);
            if is_cover {
                let section = &mut sections[block.section];
                if section.id.is_none() && page.blocks.len() == 1 {
                    section.role = "cover";
                    if section
                        .title
                        .as_deref()
                        .is_none_or(|s| s.trim_matches('"').eq_ignore_ascii_case("cover"))
                    {
                        section.title = Some("Cover".into());
                    }
                }
            }
            let alt = image.alt.as_deref().unwrap_or_else(|| {
                book.warn(
                    &page.path,
                    "Image lacks alternative text. Review the placeholder.",
                );
                if is_cover { "Cover" } else { "Image" }
            });
            let full = is_cover || image.full;
            let size = if full { "full" } else { "inset" };
            book.parent = Some(select(book, sections, block.section));
            book.block(None, "figure", json!({"alt":alt,"size":size,"asset":asset}));
        } else {
            book.parent = Some(select(book, sections, block.section));
            write_text(book, &page.path, block, notes, links)?;
        }
    }
    Ok(())
}

pub fn import(book: &mut BookBuilder, path: &Path) -> Result<()> {
    let epub = path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("epub"));
    let (mut files, package) = if epub {
        let zip = ZipArchive::new(File::open(path)?).context("invalid EPUB archive")?;
        let mut files = Resources::new(Source::Package(zip));
        let package = package(book, &mut files)?;
        (files, package)
    } else {
        let local = path.canonicalize()?;
        let dir = local
            .parent()
            .context("missing source directory")?
            .to_path_buf();
        let name = local
            .file_name()
            .and_then(|s| s.to_str())
            .context("invalid source filename")?;
        (
            Resources::new(Source::Folder(dir)),
            Package {
                spine: vec![name.into()],
                ..Package::default()
            },
        )
    };
    let mut pages = vec![];
    for name in &package.spine {
        let cover = package.cover_page.as_ref() == Some(name);
        if package.raster.contains(name) {
            pages.push(Page::raster(name, cover));
            continue;
        }
        let text = files
            .text(name)
            .with_context(|| format!("reading {name}"))?;
        let mut page =
            Page::parse(book, name, &text, !epub).with_context(|| format!("parsing {name}"))?;
        if package.poetry {
            for block in &mut page.blocks {
                if block.role == "code"
                    && block.inline.text.lines().count() >= 3
                    && !block.inline.text.contains(['|', '{', '}', '\t'])
                    && !block
                        .inline
                        .spans
                        .iter()
                        .any(|s| matches!(s.annotation, Annotation::Mark("code")))
                {
                    block.role = "line";
                }
            }
        }
        if cover {
            for image in page.blocks.iter_mut().filter_map(|b| b.image.as_mut()) {
                image.cover = true;
            }
        }
        pages.push(page);
    }
    finish(book, files, package, pages)
}

/// A semantic fragment from another importer has no filesystem or ZIP root.
/// Its generated asset keys can only reference the supplied image bytes.
pub(crate) fn embedded(
    book: &mut BookBuilder,
    fragment: &str,
    images: HashMap<String, Vec<u8>>,
    cover: Option<&str>,
) -> Result<()> {
    let mut files = Resources::new(Source::Embedded(images));
    if let Some(name) = cover {
        match files.image_path(book, name) {
            Ok(id) => book.header["cover"] = id.into(),
            Err(e) => book.warn("cover", &format!("Skipped cover image: {e}")),
        }
    }
    let page = Page::parse(book, "FictionBook", fragment, false)?;
    finish(book, files, Package::default(), vec![page])
}

fn finish(
    book: &mut BookBuilder,
    mut files: Resources,
    package: Package,
    mut pages: Vec<Page>,
) -> Result<()> {
    let linear = pages.len();
    let refs = references(&pages);
    let in_spine: HashSet<_> = package.spine.iter().collect();
    let extras: BTreeSet<_> = refs
        .keys()
        .map(|(name, _)| name)
        .filter(|name| package.html.contains(*name) && !in_spine.contains(name))
        .collect();
    for name in extras {
        match files
            .text(name)
            .and_then(|text| Page::parse(book, name, &text, false))
        {
            Ok(page) => pages.push(page),
            Err(e) => book.warn(name, &format!("Unable to read a linked document: {e}")),
        }
    }
    let notes = notes(&mut pages, &refs);
    let mut sections = organize(book, &mut pages[..linear], &package.outline);
    let mut links = Links::prepare(&mut pages[..linear], &mut sections);
    links.link_notes(&mut pages, linear, &mut sections);
    for page in &mut pages {
        for warning in &page.warnings {
            book.warn(&page.path, warning);
        }
        emit(book, &mut files, page, &mut sections, &notes, &mut links)?;
    }
    links.finish(book, &sections);
    ensure!(book.blocks > 0, "no readable contents in source");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat};
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn picture(format: ImageFormat) -> Vec<u8> {
        let mut buffer = Cursor::new(vec![]);
        DynamicImage::new_rgb8(4, 3)
            .write_to(&mut buffer, format)
            .unwrap();
        buffer.into_inner()
    }

    fn archive(path: &Path, opf: &str, members: &[(&str, &[u8])]) -> Result<()> {
        let mut zip = ZipWriter::new(File::create(path)?);
        let container = br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
          <rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles>
        </container>"#;
        for (name, bytes) in [
            ("mimetype", b"application/epub+zip".as_slice()),
            ("META-INF/container.xml", container.as_slice()),
            ("OPS/book.opf", opf.as_bytes()),
        ]
        .into_iter()
        .chain(members.iter().copied())
        {
            zip.start_file(name, SimpleFileOptions::default())?;
            zip.write_all(bytes)?;
        }
        zip.finish()?;
        Ok(())
    }

    fn convert(path: &Path) -> Result<nou::Book> {
        let args = crate::convert::Options {
            file: path.to_owned(),
            output: path.with_extension("nou"),
            title: None,
            authors: vec![],
            lang: None,
            work: None,
            edition: None,
            profile: None,
            ocr: None,
        };
        crate::convert::convert(&args)?;
        nou::Book::open(&args.output)
    }

    #[test]
    fn epub_uses_spine_and_opf_roles_and_links_auxiliary_notes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("published.epub");
        let opf = r##"<package xmlns="http://www.idpf.org/2007/opf" xmlns:opf="http://www.idpf.org/2007/opf"
          xmlns:dc="http://purl.org/dc/elements/1.1/" version="3.0">
          <metadata>
            <dc:title>Subtitle</dc:title><dc:title id="t">Wind &amp; Water</dc:title>
            <meta refines="#t" property="title-type">main</meta>
            <dc:language>en_GB</dc:language>
            <dc:creator opf:role="aut">R. Writer</dc:creator>
            <dc:contributor id="tr">T. Traducteur</dc:contributor>
            <meta property="role" refines="#tr" scheme="marc:relators">trl</meta>
            <dc:contributor opf:role="ill">I. Ink</dc:contributor>
          </metadata>
          <manifest>
            <item id="last" href="text/final.xhtml" media-type="application/xhtml+xml"/>
            <item id="extra" href="notes.xhtml" media-type="application/xhtml+xml"/>
            <item id="first" href="text/one%20day.xhtml" media-type="application/xhtml+xml"/>
            <item id="img" href="../art/ink.png" media-type="image/png" properties="cover-image"/>
          </manifest>
          <spine>
            <itemref idref="first"/><itemref idref="last"/><itemref idref="extra" linear="no"/>
          </spine>
        </package>"##;
        let first = r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
          <section epub:type="chapter"><h1>Dawn</h1>
            <p>Stay. <em>Stay</em>.<sup><a epub:type="noteref" href="../notes.xhtml#fn%31">1</a></sup></p>
            <section><h2>At sea</h2><p lang="fr">Encore.</p></section>
            <p>Home.</p><figure><img src="../../art/ink.png" alt="The bay"/><figcaption>A map.</figcaption></figure>
          </section>
        </body></html>"#;
        let notes = r#"<section epub:type="endnotes"><ol>
          <li xml:lang="fr" id="fn1"><p>Le vent.</p><p>La nuit.<a role="doc-backlink" href="text/one%20day.xhtml">↩</a></p></li>
        </ol></section>"#;
        let png = picture(ImageFormat::Png);
        archive(
            &source,
            opf,
            &[
                (
                    "OPS/text/final.xhtml",
                    b"<body><h1>Dusk</h1><p>The end.</p></body>",
                ),
                ("OPS/notes.xhtml", notes.as_bytes()),
                ("OPS/text/one day.xhtml", first.as_bytes()),
                ("art/ink.png", &png),
            ],
        )?;
        let book = convert(&source)?;
        let records = &book.records;
        assert_eq!(records[0]["title"], "Wind & Water");
        assert_eq!(records[0]["lang"], "en-GB");
        assert_eq!(
            records[0]["credits"],
            json!([
                {"name":"R. Writer","role":"author"},{"name":"T. Traducteur","role":"translator"},
                {"name":"I. Ink","role":"illustrator"}
            ])
        );
        let cover = records[0]["cover"].as_str().unwrap();
        assert_eq!(book.assets.len(), 1);
        assert_eq!(book.image(cover)?.0, png);
        let figure = records.iter().find(|r| r["role"] == "figure").unwrap();
        assert_eq!(figure["asset"], cover);
        assert_eq!(figure["alt"], "The bay");
        assert_eq!(records[1]["title"], "Dawn");
        let i = records
            .iter()
            .position(|r| r["text"] == "Stay. Stay.1")
            .unwrap();
        let mark = &records[i]["marks"][0];
        assert_eq!(mark["role"], "emphasis");
        assert_eq!(nou::anchors::locate("Stay. Stay.1", mark)?, 6..10);
        assert_eq!(records[i + 1]["type"], "note");
        assert_eq!(records[i + 1]["target"]["block"], records[i]["id"]);
        assert_eq!(records[i + 1]["target"]["quote"], "1");
        assert_eq!(records[i + 1]["text"], "Le vent.\nLa nuit.");
        assert_eq!(records[i + 1]["lang"], "fr");
        assert_eq!(records[i + 1]["role"], "endnote");
        let sea = records.iter().find(|r| r["title"] == "At sea").unwrap();
        assert_eq!(sea["parent"], records[1]["id"]);
        let french = records.iter().find(|r| r["text"] == "Encore.").unwrap();
        assert_eq!(french["parent"], sea["id"]);
        assert_eq!(french["lang"], "fr");
        assert_eq!(
            records.iter().find(|r| r["text"] == "Home.").unwrap()["parent"],
            records[1]["id"]
        );
        assert_eq!(records.last().unwrap()["text"], "The end.");
        Ok(())
    }

    #[test]
    fn html_retains_unicode_line_indents_code_and_repeated_note_anchors() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("verse.html");
        let html = r##"<!doctype html><html lang="zh-Hant"><head><title>月</title>
            <meta name="author" content="李"><meta name="translator" content="J. B."></head>
            <body><h1>海</h1>
            <div class="poetry"><div class="stanza"><p>  One <em>tide<br>     another</em></p>
            <span class="line">&nbsp;&nbsp;月</span></div></div>
            <pre><code>   let x = 1;
    x += 1;</code></pre>
            <p>月 <strong>月</strong>   <a role="doc-noteref" href="#f">[1]</a>
               repeat <a rel="footnote" href="#f">[1]</a>.</p>
            <aside id="f" role="doc-footnote">The moon.<a role="doc-backlink">↩</a></aside>
            <aside id="unreferenced" role="doc-footnote">Independent note.</aside></body></html>"##;
        fs::write(&source, html)?;
        let book = convert(&source)?;
        let records = &book.records;
        assert_eq!(records[0]["lang"], "zh-Hant");
        assert_eq!(records[0]["credits"][1]["role"], "translator");
        let lines: Vec<_> = records.iter().filter(|r| r["role"] == "line").collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0]["text"], "  One tide");
        assert_eq!(lines[1]["text"], "     another");
        assert_eq!(lines[1]["marks"][0]["role"], "emphasis");
        assert_eq!(lines[2]["text"], "\u{a0}\u{a0}月");
        let code = records.iter().find(|r| r["role"] == "code").unwrap();
        assert_eq!(code["text"], "   let x = 1;\n    x += 1;");
        let i = records
            .iter()
            .position(|r| r["text"] == "月 月 [1] repeat [1].")
            .unwrap();
        let text = records[i]["text"].as_str().unwrap();
        assert_eq!(nou::anchors::locate(text, &records[i]["marks"][0])?, 4..7);
        for (offset, expected) in [(1, text.find("[1]")), (2, text.rfind("[1]"))] {
            assert_eq!(records[i + offset]["text"], "The moon.");
            assert_eq!(
                nou::anchors::locate(text, &records[i + offset]["target"])?.start,
                expected.unwrap()
            );
        }
        assert_eq!(records.last().unwrap()["role"], "footnote");
        assert_eq!(records.last().unwrap()["text"], "Independent note.");
        Ok(())
    }

    #[test]
    fn html_images_are_local_and_active_content_is_omitted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let child = dir.path().join("child");
        fs::create_dir(&child)?;
        let jpg = picture(ImageFormat::Jpeg);
        fs::write(dir.path().join("outside.jpg"), &jpg)?;
        fs::write(child.join("a b.jpg"), &jpg)?;
        let html = r#"<html><head><script>alert('redacted')</script></head><body>
            <p>Before</p><p hidden>redacted</p>
            <script>redacted</script><iframe src="file:///private">redacted</iframe>
            <img src="%2e%2e/outside.jpg" alt="Sibling">
            <img src="https://example.invalid/example.png" alt="Remote">
            <img src="a%20b.jpg" alt="Local">
            <svg><image xlink:href="a%20b.jpg" aria-label="Wrapper"/></svg>
            <p>After</p>
            </body></html>"#;
        let path = child.join("active.htm");
        fs::write(&path, html)?;
        let mut book = BookBuilder::default();
        import(&mut book, &path)?;
        assert!(!serde_json::to_string(&book.body)?.contains("redacted"));
        let alt: Vec<_> = book.body.iter().filter_map(|r| r["alt"].as_str()).collect();
        assert_eq!(alt, ["Local", "Wrapper"]);
        assert!(book.body.iter().any(|r| r["text"] == "Remote"));
        assert!(
            book.issues
                .iter()
                .any(|r| r["message"].as_str().unwrap().contains("active"))
        );
        let written = convert(&path)?;
        assert_eq!(written.assets.len(), 1);
        assert_eq!(written.image("a1")?.0, jpg);
        Ok(())
    }

    #[test]
    fn image_only_spine_supports_svg_wrapped_cover_and_full_page_rasters() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("plates.epub");
        let opf = r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/" version="2.0">
            <metadata><dc:title>Two Plates</dc:title><dc:language>en</dc:language></metadata>
            <manifest>
                <item id="front" media-type="application/xhtml+xml" href="front.xhtml"/>
                <item id="ink" media-type="image/png" href="cover.png"/>
                <item id="plate" media-type="image/jpeg" href="plate.jpg"/>
            </manifest>
            <spine><itemref idref="front"/><itemref idref="plate"/></spine>
            <guide><reference type="cover" title="First plate" href="front.xhtml"/></guide>
        </package>"#;
        let cover = br#"<?xml version="1.0" encoding="UTF-8"?>
        <html xmlns="http://www.w3.org/1999/xhtml"><head><title>Front</title></head>
        <body><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
            <title>Moon above a lake</title><image width="4" height="3" xlink:href="cover.png"/>
        </svg></body></html>"#;
        let png = picture(ImageFormat::Png);
        let jpg = picture(ImageFormat::Jpeg);
        archive(
            &source,
            opf,
            &[
                ("OPS/front.xhtml", cover),
                ("OPS/cover.png", &png),
                ("OPS/plate.jpg", &jpg),
            ],
        )?;
        let book = convert(&source)?;
        let figures: Vec<_> = book
            .records
            .iter()
            .filter(|r| r["role"] == "figure")
            .collect();
        assert_eq!(figures.len(), 2);
        assert!(figures.iter().all(|r| r["size"] == "full"));
        assert_eq!(book.records[0]["cover"], figures[0]["asset"]);
        assert_eq!(figures[0]["alt"], "Moon above a lake");
        assert_eq!(book.image(figures[0]["asset"].as_str().unwrap())?.0, png);
        assert_eq!(book.image(figures[1]["asset"].as_str().unwrap())?.0, jpg);
        Ok(())
    }

    #[test]
    fn companion_cover_does_not_create_an_extra_section() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("nonlinear.epub");
        let opf = r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/">
          <metadata><dc:title>A Story</dc:title><meta name="cover" content="art"/></metadata>
          <manifest>
            <item id="art" media-type="application/xhtml+xml" href="front.xhtml"/>
            <item id="body" media-type="application/xhtml+xml" href="body.xhtml"/>
            <item id="plate" media-type="image/jpeg" href="art.jpg"/>
          </manifest>
          <spine><itemref idref="art" linear="no"/><itemref idref="body"/></spine>
        </package>"#;
        let jpg = picture(ImageFormat::Jpeg);
        archive(&source,opf,&[
            ("OPS/front.xhtml",br#"<html lang="fr"><title>Une couverture</title><body><svg><image href="art.jpg"/></svg></body></html>"#),
            ("OPS/body.xhtml",br#"<html lang="en"><body><p>The story.</p></body></html>"#),
            ("OPS/art.jpg",&jpg),
        ])?;
        let book = convert(&source)?;
        assert_eq!(book.records.len(), 3);
        assert_eq!(book.records[0]["lang"], "en");
        assert_eq!(book.records[2]["text"], "The story.");
        assert_eq!(
            book.image(book.records[0]["cover"].as_str().unwrap())?.0,
            jpg
        );
        Ok(())
    }

    #[test]
    fn malformed_and_external_spine_entries_fail_without_publishing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("broken.epub");
        let opf = r#"<package><metadata/><manifest>
          <item id="body" media-type="application/xhtml+xml" href="SOURCE"/>
        </manifest><spine><itemref idref="body"/></spine></package>"#;
        for href in [
            "https://example.invalid/chapter",
            "../../escape",
            "absent.xhtml",
        ] {
            archive(&source, &opf.replace("SOURCE", href), &[])?;
            assert!(convert(&source).is_err());
            assert!(!source.with_extension("nou").exists());
            assert!(!source.with_extension("nou.review.json").exists());
        }
        Ok(())
    }

    #[test]
    fn prefixed_verse_roles_and_heading_wrappers_preserve_reading_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("body.xhtml");
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
            <body xml:lang="en"><div class="chapter"><h2>One</h2></div>
            <p>Start.</p><section epub:type="z3998:poem"><h3>Haze</h3>
              <div epub:type="z3998:stanza"><p>First
   second<br/>
     third</p></div></section>
            <p>Close.</p><div class="chapter"><h2>Two</h2></div>
            <p epub:type="z3998:stage-direction">Curtain.</p></body></html>"#;
        fs::write(&source, xhtml)?;
        let book = convert(&source)?;
        let records = &book.records;
        let first = records
            .iter()
            .find(|r| r["type"] == "section" && r["title"] == "One")
            .unwrap();
        let second = records
            .iter()
            .find(|r| r["type"] == "section" && r["title"] == "Two")
            .unwrap();
        assert_eq!(first["parent"], second["parent"]);
        for needle in ["Start.", "Close."] {
            assert_eq!(
                records.iter().find(|r| r["text"] == needle).unwrap()["parent"],
                first["id"]
            );
        }
        let poem = records.iter().find(|r| r["role"] == "poem").unwrap();
        assert_eq!(poem["title"], "Haze");
        let stanza = records.iter().find(|r| r["role"] == "stanza").unwrap();
        assert_eq!(stanza["parent"], poem["id"]);
        let lines: Vec<_> = records
            .iter()
            .filter(|r| r["role"] == "line")
            .map(|r| r["text"].as_str().unwrap())
            .collect();
        assert_eq!(lines, ["First", "   second", "     third"]);
        assert_eq!(records.last().unwrap()["role"], "direction");
        Ok(())
    }

    #[test]
    fn xhtml_empty_tags_and_preformatted_diagrams_do_not_leak_into_prose() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("diagrams.xhtml");
        fs::write(
            &source,
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title/></head>
            <body><pre/><p><i/>Ordinary
  prose.</p>
            <pre>  -----<br/>
 |  A  |
 |  B  |<br/>
  -----

  End.</pre>
            <p>Last paragraph.</p></body></html>"#,
        )?;
        let book = convert(&source)?;
        let blocks: Vec<_> = book
            .records
            .iter()
            .filter(|r| r["type"] == "block")
            .collect();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["role"], "paragraph");
        assert_eq!(blocks[0]["text"], "Ordinary prose.");
        assert!(blocks[0].get("marks").is_none());
        assert_eq!(blocks[1]["role"], "code");
        assert_eq!(
            blocks[1]["text"],
            "  -----\n |  A  |\n |  B  |\n  -----\n\n  End."
        );
        assert_eq!(blocks[2]["role"], "paragraph");
        Ok(())
    }

    #[test]
    fn navigation_rejoins_split_chapters_and_keeps_front_matter_in_both_epub_versions() -> Result<()>
    {
        let dir = tempfile::tempdir()?;
        let opf = r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/">
          <metadata><dc:title>Split</dc:title><dc:subject>Poetry</dc:subject></metadata>
          <manifest>
            <item id="body" media-type="application/xhtml+xml" href="a.xhtml"/>
            <item id="insert" media-type="application/xhtml+xml" href="b.xhtml"/>
            <item id="last" media-type="application/xhtml+xml" href="c.xhtml"/>
            NAV
          </manifest>
          <spine><itemref idref="body"/><itemref idref="insert"/><itemref idref="last"/></spine>
        </package>"#;
        let nav = br#"<nav epub:type="toc"><ol><li><a href="a.xhtml#part">Part I</a>
            <ol><li><a href="a.xhtml#one">Canto 1</a></li>
            <li><a href="c.xhtml#two">Canto 2</a></li></ol>
        </li></ol></nav>"#;
        let ncx=br#"<ncx><navMap><navPoint><navLabel><text>Part I</text></navLabel><content src="a.xhtml#part"/>
            <navPoint><navLabel><text>Canto 1</text></navLabel><content src="a.xhtml#one"/></navPoint>
            <navPoint><navLabel><text>Canto 2</text></navLabel><content src="c.xhtml#two"/></navPoint>
        </navPoint></navMap></ncx>"#;
        for (name, entry, contents) in [
            (
                "nav.xhtml",
                r#"<item id="map" properties="nav" media-type="application/xhtml+xml" href="nav.xhtml"/>"#,
                nav.as_slice(),
            ),
            (
                "toc.ncx",
                r#"<item id="map" media-type="application/x-dtbncx+xml" href="toc.ncx"/>"#,
                ncx.as_slice(),
            ),
        ] {
            let file = dir.path().join(format!("{name}.epub"));
            archive(
                &file,
                &opf.replace("NAV", entry),
                &[
                    (&format!("OPS/{name}"), contents),
                    (
                        "OPS/a.xhtml",
                        br#"<header><h2>Copyright</h2><p>Rights.</p></header>
                    <div class="part" id="part"><h2>Part I</h2>
                    <h3 id="one">Canto 1</h3><p>In</p></div>"#,
                    ),
                    ("OPS/b.xhtml", br#"<div class="chapter"><p>the</p></div>"#),
                    (
                        "OPS/c.xhtml",
                        br#"<div class="chapter"><p>middle.</p><h3 id="two">Canto 2</h3>
                    <pre>  Rain
    on slate

  stops.</pre></div>"#,
                    ),
                ],
            )?;
            let book = convert(&file)?;
            let records = &book.records;
            assert_eq!(book.counts["sections"], 4);
            let first = records.iter().find(|r| r["title"] == "Canto 1").unwrap();
            let last = records.iter().find(|r| r["title"] == "Canto 2").unwrap();
            assert_eq!(first["parent"], last["parent"]);
            assert_eq!(
                records
                    .iter()
                    .find(|r| r["id"] == records[0]["start"])
                    .unwrap()["text"],
                "Part I"
            );
            assert!(records.iter().any(|r| r["text"] == "Rights."));
            for word in ["In", "the", "middle."] {
                assert_eq!(
                    records.iter().find(|r| r["text"] == word).unwrap()["parent"],
                    first["id"]
                );
            }
            let lines = records
                .iter()
                .filter(|r| r["role"] == "line")
                .map(|r| r["text"].as_str().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(lines, ["  Rain", "    on slate\n", "  stops."]);
        }
        Ok(())
    }

    #[test]
    fn contents_keep_two_cell_titles_preformatted_links_and_exact_selectors() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("contents.html");
        fs::write(
            &source,
            r##"<h1>CONTENTS.</h1>
          <table><tr><td><a href="#one"><b>I.</b></a></td><td><i>Le vent</i></td></tr>
          <tr><td><a href="#two">II. La nuit</a></td><td>Page 24</td></tr></table>
          <pre> I.   <a href="#one">Read</a>
 II.  <a href="#two">Read</a></pre>
          <h1 id="one">I. Le vent</h1><p>Here.</p>
          <h1><a name="two"></a>II. La nuit</h1><p>There.</p>"##,
        )?;
        let book = convert(&source)?;
        let row = |text: &str| book.records.iter().find(|r| r["text"] == text).unwrap();
        let first = &row("I. Le vent")["parent"];
        let second = &row("There.")["parent"];
        assert_eq!(book.records[1]["role"], "contents");
        assert_eq!(row("I.")["marks"][0]["role"], "strong");
        assert_eq!(row("I.")["marks"][1]["to"], *first);
        assert_eq!(row("Le vent")["marks"][0]["role"], "emphasis");
        assert_eq!(row("Le vent")["marks"][1]["to"], *first);
        assert_eq!(row("II. La nuit")["marks"][0]["to"], *second);
        assert!(row("Page 24").get("marks").is_none());
        let printed = " I.   Read\n II.  Read";
        let entries = &row(printed)["marks"];
        for (index, start, destination) in [
            (0, printed.find("Read"), first),
            (1, printed.rfind("Read"), second),
        ] {
            let link = &entries[index];
            assert_eq!(link["role"], "link");
            assert_eq!(link["to"], *destination);
            assert_eq!(nou::anchors::locate(printed, link)?.start, start.unwrap());
        }
        Ok(())
    }

    #[test]
    fn linked_contents_end_before_a_plate_or_separate_epigraph() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let opf = r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/">
          <metadata><dc:title>Poems</dc:title></metadata><manifest>
          <item id="map" href="map.xhtml" media-type="application/xhtml+xml" properties="nav"/>
          <item id="a" href="a.xhtml" media-type="application/xhtml+xml"/>
          <item id="b" href="b.xhtml" media-type="application/xhtml+xml"/>
          <item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>
          </manifest><spine><itemref idref="a"/><itemref idref="b"/><itemref idref="c"/></spine></package>"#;
        let nav = br#"<nav epub:type="toc"><ol><li><a href="a.xhtml#toc">Contents</a></li>
            <li><a href="c.xhtml#one">First</a></li><li><a href="c.xhtml#two">Second</a></li></ol></nav>"#;
        let table = r#"<h2 id="toc">Contents</h2><table>
            <tr><td><a href="c.xhtml#one">I</a></td></tr>
            <tr><td><a href="c.xhtml#two">II</a></td></tr></table>"#;
        let plate = r#"<img src="plate.png" alt="Portrait"/>"#;
        let extra = r#"<p><a href="c.xhtml#two">More</a></p>"#;
        for (case, same_page, next_page, split) in [
            ("epigraph", String::new(), "<p>Tail.</p>", true),
            (
                "portrait",
                format!(
                    r##"{plate}<p>Tail.</p><p>Note<a role="doc-noteref" href="#n">1</a></p>
                <aside id="n" role="doc-footnote">Footnote.</aside><p>After.</p>"##
                ),
                "",
                true,
            ),
            ("legend", "<p>Tail.</p>".into(), "", false),
            (
                "continued",
                format!("{plate}<p>Tail.</p>{extra}"),
                "",
                false,
            ),
        ] {
            let source = dir.path().join(format!("{case}.epub"));
            let a = format!("{table}{same_page}");
            let b = format!(r#"<title>Poems</title><div class="chapter">{next_page}</div>"#);
            archive(
                &source,
                opf,
                &[
                    ("OPS/map.xhtml", nav),
                    ("OPS/a.xhtml", a.as_bytes()),
                    ("OPS/b.xhtml", b.as_bytes()),
                    (
                        "OPS/c.xhtml",
                        br#"<h2 id="one">First</h2><h2 id="two">Second</h2>"#,
                    ),
                    ("OPS/plate.png", &picture(ImageFormat::Png)),
                ],
            )?;
            let book = convert(&source)?;
            let row = |text: &str| book.records.iter().find(|r| r["text"] == text).unwrap();
            assert_eq!(row("I")["marks"][0]["to"], row("First")["parent"]);
            assert_eq!(row("II")["marks"][0]["to"], row("Second")["parent"]);
            assert_eq!(
                row("Tail.")["parent"] != row("Contents")["parent"],
                split,
                "{case}"
            );
            if split {
                let section = book
                    .records
                    .iter()
                    .find(|r| r["id"] == row("Tail.")["parent"])
                    .unwrap();
                assert_eq!(section["role"], "front-matter");
                assert!(section.get("title").is_none());
            }
            if let Some(image) = book.records.iter().find(|r| r["role"] == "figure") {
                assert_eq!(image["parent"], row("Tail.")["parent"]);
            }
            if case == "portrait" {
                assert_eq!(row("After.")["parent"], row("Tail.")["parent"]);
                assert_eq!(row("Footnote.")["type"], "note");
            }
        }
        let source = dir.path().join("back.html");
        fs::write(dir.path().join("plate.png"), picture(ImageFormat::Png))?;
        fs::write(
            &source,
            format!(
                r#"<h2 id="one">First</h2><h2 id="two">Second</h2>
            {}{plate}<p>Tail.</p>"#,
                table.replace("c.xhtml", "")
            ),
        )?;
        let book = convert(&source)?;
        assert!(!book.records.iter().any(|r| r["role"] == "front-matter"));
        Ok(())
    }

    #[test]
    fn split_file_anchors_require_a_matching_next_heading() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("edges.epub");
        let opf = r#"<package><metadata/><manifest>
            <item id="first" href="first.xhtml" media-type="application/xhtml+xml"/>
            <item id="last" href="final.xhtml" media-type="application/xhtml+xml"/>
            </manifest><spine><itemref idref="first"/><itemref idref="last"/></spine></package>"#;
        let first = br##"<html><body><nav role="doc-toc"><h2>Index</h2><ol>
            <li><a href="#edge">SECOND</a></li>
            <li><a href="#edge">Unrelated label</a></li>
            <li><a href="final.xhtml">Whole file</a></li>
            <li><a href="#duplicate">Ambiguous</a></li>
            <li><a href="#mid">Mid-paragraph</a></li>
            <li><a href="#missing">Missing</a></li></ol></nav>
            <h2 id="duplicate">First</h2><p>Some <span id="mid">prose.</span></p>
            <h2 id="duplicate">More</h2><p><a id="edge"/></p></body></html>"##;
        archive(
            &source,
            opf,
            &[
                ("OPS/first.xhtml", first),
                ("OPS/final.xhtml", b"<h2>Second</h2><p>The end.</p>"),
            ],
        )?;
        let book = convert(&source)?;
        let row = |text: &str| book.records.iter().find(|r| r["text"] == text).unwrap();
        assert_eq!(book.records[1]["role"], "contents");
        for label in ["SECOND", "Whole file"] {
            assert_eq!(row(label)["marks"][0]["to"], row("Second")["parent"]);
        }
        for label in ["Unrelated label", "Ambiguous", "Mid-paragraph", "Missing"] {
            assert!(row(label).get("marks").is_none(), "{label}");
        }
        let review: Value =
            serde_json::from_slice(&fs::read(source.with_extension("nou.review.json"))?)?;
        let failures = review["review"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["message"].as_str().unwrap().contains("No unique section"))
            .count();
        assert_eq!(failures, 4);
        Ok(())
    }

    #[test]
    fn auxiliary_notes_link_figures_and_mixed_languages_without_importing_unrelated_material()
    -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("notes.epub");
        let opf = r#"<package><metadata/><manifest>
            <item id="book" href="book.xhtml" media-type="application/xhtml+xml"/>
            <item id="other" href="other.xhtml" media-type="application/xhtml+xml"/>
            <item id="image" href="art.png" media-type="image/png"/>
        </manifest><spine><itemref idref="book"/><itemref idref="other" linear="no"/></spine></package>"#;
        let text = br#"<html lang="en"><body><h1>Entry</h1>
            <p>A<a href="other.xhtml#image" role="doc-noteref">1</a>
            B<a href="other.xhtml#words" role="doc-noteref">2</a>.</p>
            <p>End.</p></body></html>"#;
        let other = br#"<p>Not a note.</p>
            <aside role="doc-endnote" id="image">
                <p>North.</p><img data-src="art.png" style="width:100%" alt="Map"/>
            </aside>
            <aside role="doc-footnote" id="words">
                <p lang="en">Light.</p><p lang="fr">Lumiere.</p>
            </aside><p>Unrelated.</p>"#;
        let png = picture(ImageFormat::Png);
        archive(
            &file,
            opf,
            &[
                ("OPS/book.xhtml", text),
                ("OPS/other.xhtml", other),
                ("OPS/art.png", &png),
            ],
        )?;
        let book = convert(&file)?;
        let rows = &book.records;
        let find = |text: &str| rows.iter().find(|r| r["text"] == text).unwrap();
        let marks = &find("A1 B2.")["marks"];
        assert_eq!(marks[0]["to"], find("North.")["parent"]);
        assert_eq!(marks[1]["to"], find("Light.")["parent"]);
        assert_eq!(marks[1]["to"], find("Lumiere.")["parent"]);
        assert_eq!(find("Lumiere.")["lang"], "fr");
        let figure = rows.iter().find(|b| b["alt"] == "Map").unwrap();
        assert_eq!(figure["parent"], marks[0]["to"]);
        assert_eq!(figure["size"], "full");
        assert_eq!(book.image(figure["asset"].as_str().unwrap())?.0, png);
        assert!(
            !rows
                .iter()
                .any(|b| b["text"] == "Unrelated." || b["text"] == "Not a note.")
        );
        Ok(())
    }

    #[test]
    fn ambiguous_notes_never_cite_a_guessed_definition_and_math_alternatives_appear_once()
    -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("notes.html");
        fs::write(
            &path,
            r##"<p>First <math alttext="x^2"><msup><mi>x</mi><mn>2</mn></msup></math>
            plus <math><semantics><mi>y</mi><annotation>duplicate</annotation></semantics></math><a href="#n" role="doc-noteref">1</a></p>
            <aside role="doc-footnote" id="n">First note.</aside>
            <aside role="doc-footnote" id="n">Other note.</aside>"##,
        )?;
        let book = convert(&path)?;
        let text = book
            .records
            .iter()
            .filter_map(|r| r["text"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(text, ["First x^2 plus y1", "First note.", "Other note."]);
        assert_eq!(book.counts["notes"], 0);
        let review = fs::read_to_string(path.with_extension("nou.review.json"))?;
        assert!(review.contains("Duplicate note id"));
        Ok(())
    }

    #[test]
    fn rectangular_tables_keep_empty_cells_marks_and_citable_notes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("table.html");
        fs::write(
            &source,
            r##"<h1>Measurements</h1>
            <table><caption>Table 1</caption>
              <thead><tr><th>月</th><th>海</th><th>海</th></tr></thead>
              <tbody><tr><td></td><td><em>重</em></td><td>重<a href="#fn" role="doc-noteref">1</a></td></tr>
              <tr><td><a href="#next">Source</a></td><td></td><td></td></tr></tbody></table>
            <aside id="fn" role="doc-footnote">On water.</aside>
            <h1 id="next">Details</h1><p>Text.</p>
            <table><tr><td colspan="2">Both</td></tr><tr><td>A</td><td>B</td></tr></table>"##,
        )?;
        let book = convert(&source)?;
        let rows = &book.records;
        let i = rows.iter().position(|b| b["role"] == "code").unwrap();
        let table = &rows[i];
        assert_eq!(rows[i - 1]["text"], "Table 1");
        assert_eq!(rows[i - 1]["role"], "caption");
        let text = table["text"].as_str().unwrap();
        assert_eq!(text, "月\t海\t海\n\t重\t重1\nSource\t\t");
        let marks = table["marks"].as_array().unwrap();
        assert_eq!(marks.len(), 5);
        assert_eq!(marks[1]["role"], "strong");
        assert_eq!(
            nou::anchors::locate(text, &marks[1])?.start,
            text.find('海').unwrap()
        );
        assert_eq!(
            nou::anchors::locate(text, &marks[2])?.start,
            text.rfind('海').unwrap()
        );
        assert_eq!(
            nou::anchors::locate(text, &marks[3])?.start,
            text.find('重').unwrap()
        );
        assert_eq!(rows[i + 1]["text"], "On water.");
        assert_eq!(rows[i + 1]["target"]["block"], table["id"]);
        assert_eq!(marks[4]["to"], rows[i + 2]["id"]);
        assert_eq!(rows.iter().filter(|b| b["role"] == "code").count(), 1);
        assert!(rows.iter().any(|b| b["text"] == "Both"));
        Ok(())
    }

    #[test]
    fn nested_lists_keep_counters_indents_and_combined_text_styles() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("list.html");
        fs::write(
            &source,
            r#"<ol start="8" reversed>
          <li>Start<ul><li>海 <span style="font-weight: 800; font-style:italic; vertical-align:super">海</span></li>
          <li>• Literal.</li></ul></li>
          <li value="4"><p>Reset.</p></li><li>End.</li></ol>
          <ul style="list-style-type:none"><li>Plain.</li></ul>"#,
        )?;
        let book = convert(&source)?;
        let items: Vec<_> = book
            .records
            .iter()
            .filter(|b| b["role"] == "item")
            .collect();
        let texts: Vec<_> = items.iter().map(|b| b["text"].as_str().unwrap()).collect();
        assert_eq!(
            texts,
            [
                "8. Start",
                "  • 海 海",
                "  • Literal.",
                "4. Reset.",
                "3. End.",
                "Plain."
            ]
        );
        let marks = items[1]["marks"].as_array().unwrap();
        assert_eq!(
            marks
                .iter()
                .map(|m| m["role"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["emphasis", "strong", "superscript"]
        );
        for mark in marks {
            assert_eq!(
                nou::anchors::locate(texts[1], mark)?.start,
                texts[1].rfind('海').unwrap()
            );
        }
        Ok(())
    }

    #[test]
    fn path_resolution_stays_in_package_root() {
        assert_eq!(
            resolve("foo bar/text/c.xhtml", "../i%23x/%E6%9C%88.png?x#z").unwrap(),
            "foo bar/i#x/月.png"
        );
        for href in [
            "/root",
            "//example.org/test",
            "http://example.org",
            "file:///a",
            "C:/x",
            r"\\computer\share",
            "%2Froot",
            "..%2foutside",
            "%5Cdevice",
            "../%2e%2e/out",
            "%00name",
        ] {
            assert!(resolve("a/b", href).is_err(), "{href}");
        }
    }
}
