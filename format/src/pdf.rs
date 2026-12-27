//! PDF reflow is a transcription. Every block also points to its physical page.
mod links;

use crate::{
    convert::{BookBuilder, identity},
    ocr::{Engine, Line, read_json},
};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ExtendedColorType, RgbImage, codecs::jpeg::JpegEncoder};
use nou::anchors::{locate, selector};
use pdfium_render::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Profile {
    source: String,
    title: Option<String>,
    lang: Option<String>,
    credits: Option<Vec<Value>>,
    cover: Option<usize>,
    start: Option<usize>,
    sections: HashMap<usize, Section>,
    literal: Vec<(usize, usize)>,
    single_column: Vec<(usize, usize)>,
    monochrome: Vec<(usize, usize)>,
    plates: Vec<(usize, usize, String)>,
    replace: HashMap<usize, Vec<Group>>,
    contents: HashMap<usize, Vec<ContentsEntry>>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ContentsEntry {
    Section(String),
    Display { to: String, text: String },
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Section {
    title: Option<String>,
    role: Option<String>,
    parent: Option<String>,
    lang: Option<String>,
    credits: Option<Vec<Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    role: String,
    text: String,
    #[serde(default)]
    marks: Vec<Value>,
}

impl Group {
    fn new(role: &str, text: String) -> Self {
        Self {
            role: role.into(),
            text,
            marks: vec![],
        }
    }
}

/// A plate has one transcript. A selector unique inside one source block can
/// become ambiguous when the same text occurs in a neighboring block.
fn plate_transcript(blocks: &[Group]) -> Result<(String, Vec<Value>)> {
    let value = blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let mut marks = Vec::new();
    let mut offset = 0;
    for block in blocks {
        for mark in &block.marks {
            let span = locate(&block.text, mark)?;
            let mut anchored = mark.clone();
            if locate(&value, mark).is_err() {
                let context = selector(&value, offset + span.start..offset + span.end)?;
                let fields = anchored.as_object_mut().context("invalid plate mark")?;
                fields.remove("prefix");
                fields.remove("suffix");
                fields.extend(context.as_object().unwrap().clone());
            }
            marks.push(anchored);
        }
        offset += block.text.len() + 1;
    }
    Ok((value, marks))
}

impl Profile {
    fn load(path: Option<&Path>, source: &str, count: usize) -> Result<Self> {
        let Some(path) = path else {
            return Ok(Self::default());
        };
        let p: Self = read_json(path)?;
        ensure!(
            p.source == source,
            "PDF profile must specify the SHA-256 of this source"
        );
        for &n in p
            .sections
            .keys()
            .chain(p.replace.keys())
            .chain(p.contents.keys())
            .chain(&p.start)
            .chain(&p.cover)
        {
            ensure!(
                (1..=count).contains(&n),
                "profile page {n} is outside the PDF"
            );
        }
        for (a, b) in p
            .literal
            .iter()
            .chain(&p.single_column)
            .chain(&p.monochrome)
            .copied()
            .chain(p.plates.iter().map(|(a, b, _)| (*a, *b)))
        {
            ensure!(
                a > 0 && a <= b && b <= count,
                "invalid profile page range {a}-{b}"
            );
        }
        for (n, groups) in &p.replace {
            // An explicit empty transcript can remove scan noise from a
            // reviewed plate. The page image and description are mandatory.
            let plate = p
                .plates
                .iter()
                .any(|(a, b, alt)| (*a..=*b).contains(n) && !alt.trim().is_empty());
            ensure!(
                (plate || !groups.is_empty()) && groups.iter().all(|g| !g.text.is_empty()),
                "empty replacement on PDF page {n}"
            );
        }
        for (n, entries) in &p.contents {
            ensure!(!entries.is_empty(), "empty contents on PDF page {n}");
            ensure!(
                !p.replace.contains_key(n)
                    && !p.plates.iter().any(|(a, b, _)| (*a..=*b).contains(n)),
                "contents on PDF page {n} cannot also have plates or replacements"
            );
        }
        Ok(p)
    }
}

fn includes(ranges: &[(usize, usize)], n: usize) -> bool {
    ranges.iter().any(|&(a, b)| (a..=b).contains(&n))
}

/// Bound both dimensions before asking PDFium to allocate a bitmap.
pub fn render(page: &PdfPage<'_>, scale: f32, longest: i32) -> Result<DynamicImage> {
    let (w, h) = (page.width().value, page.height().value);
    ensure!(
        w.is_finite() && h.is_finite() && w > 0. && h > 0.,
        "invalid PDF page dimensions"
    );
    let factor = scale.min(longest as f32 / w.max(h));
    let size = |points: f32| ((points * factor).ceil() as i32).clamp(1, longest);
    Ok(page.render(size(w), size(h), None)?.as_image())
}

/// Pack each scanline separately. The last byte may include unused bits.
fn bilevel(gray: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let stride = width.div_ceil(8) as usize;
    let mut packed = vec![0; stride * height as usize];
    for (row, dst) in gray
        .chunks_exact(width as usize)
        .zip(packed.chunks_exact_mut(stride))
    {
        for (x, &v) in row.iter().enumerate() {
            if v > 155 {
                dst[x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::One);
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&packed)?;
    writer.finish()?;
    Ok(data)
}

/// Printed text with one spot color (often cross-references) still fits
/// two bits per pixel. Reject continuous-tone art and mixed inks.
fn spot_color(image: &RgbImage) -> Result<Option<Vec<u8>>> {
    let (w, h) = image.dimensions();
    let stride = w.div_ceil(4) as usize;
    let mut packed = vec![0; stride * h as usize];
    let mut accent = None;
    let mut midtones = 0;
    let mut dark = false;
    for (x, y, pixel) in image.enumerate_pixels() {
        let [r, g, b] = pixel.0;
        let value = r.min(g).min(b);
        if value == 255 {
            continue;
        }
        if (40..220).contains(&value) {
            midtones += 1;
        }
        dark |= value < 40;
        let ink = if r == g && g == b {
            1
        } else {
            // A solid primary or secondary color blended only with white.
            if pixel.0.iter().any(|&v| v != value && v != 255) {
                return Ok(None);
            }
            let color = pixel.0.map(|v| if v == 255 { 255 } else { 0 });
            if accent.is_some_and(|prev| prev != color) {
                return Ok(None);
            }
            accent = Some(color);
            2
        };
        if value <= 155 {
            packed[y as usize * stride + x as usize / 4] |= ink << (6 - 2 * (x % 4));
        }
    }
    let Some([r, g, b]) = accent else {
        return Ok(None);
    };
    if !dark || midtones * 20 >= w * h {
        return Ok(None);
    }
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, w, h);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_palette(vec![255, 255, 255, 0, 0, 0, r, g, b]);
    encoder.set_depth(png::BitDepth::Two);
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&packed)?;
    writer.finish()?;
    Ok(Some(data))
}

fn raster(page: &PdfPage<'_>, mono: bool) -> Result<Vec<u8>> {
    let image = render(page, if mono { 5. } else { 3.4 }, 2550)?.into_rgb8();
    let (w, h) = image.dimensions();
    let mut data = Vec::new();
    let mut jpeg = JpegEncoder::new_with_quality(&mut data, 88);
    if image.pixels().all(|p| p[0] == p[1] && p[1] == p[2]) {
        let gray: Vec<_> = image.pixels().map(|p| p[0]).collect();
        // Threshold only requested, predominantly black-and-white scans.
        // Keep color illustrations and grayscale plates in continuous tone.
        if mono
            && gray.iter().any(|&v| v < 40)
            && gray.iter().filter(|&&v| (40..220).contains(&v)).count() * 20 < gray.len()
        {
            return bilevel(&gray, w, h);
        }
        jpeg.encode(&gray, w, h, ExtendedColorType::L8)?;
    } else {
        if mono {
            if let Some(data) = spot_color(&image)? {
                return Ok(data);
            }
        }
        jpeg.encode(&image, w, h, ExtendedColorType::Rgb8)?;
    }
    Ok(data)
}

/// In older TeX PDFs, a Computer Modern extension font can expose glyph
/// slots instead of Unicode. Only decode those slots in that specific font.
fn extension_symbol(ch: char) -> Option<char> {
    Some(match ch {
        '\0' | '\u{10}' | '\u{12}' => '(',
        '\u{1}' | '\u{11}' | '\u{13}' => ')',
        '\u{2}' | '\u{14}' | '"' => '[',
        '\u{3}' | '\u{15}' | '#' => ']',
        '\u{8}' | '\u{1a}' | 'n' | '\u{f8f1}' => '{',
        '\t' | '\u{1b}' | 'o' | '\u{f8fe}' => '}',
        'P' | 'X' => '∑',
        'R' | 'Z' => '∫',
        'p'..='s' | 'v' => '√',
        // Repeatable pieces of a tall radical or brace.
        't' | 'u' | '\u{f8f2}'..='\u{f8f4}' | '\u{f8fc}' | '\u{f8fd}' => '\0',
        _ => return None,
    })
}

fn native(book: &mut BookBuilder, page: &PdfPage<'_>) -> Result<(Vec<Line>, f32)> {
    let text = page.text()?;
    let chars = text.chars();
    let mut width = page.width().value;
    let mut height = page.height().value;
    // Some PDFs use /Rotate to turn an otherwise horizontal text layer
    // sideways. Undo that for reflow only. Leave compensated glyphs alone.
    use PdfPageRenderRotation as Rotation;
    let mut rotation = page.rotation()?;
    if rotation != Rotation::None {
        let sample: Vec<_> = chars
            .iter()
            .take(64)
            .filter_map(|c| c.angle_degrees().ok())
            .collect();
        if sample.iter().filter(|a| a.abs() < 1.).count() * 2 <= sample.len() {
            rotation = Rotation::None;
        }
    }
    if matches!(rotation, Rotation::Degrees90 | Rotation::Degrees270) {
        std::mem::swap(&mut width, &mut height);
        rotation = if rotation == Rotation::Degrees90 {
            Rotation::Degrees270
        } else {
            Rotation::Degrees90
        };
    }
    let mut lines = Vec::new();
    let mut value = String::new();
    let mut bounds: Option<[f32; 4]> = None;
    // Transform glyph coordinates through PDFium to account for page rotation
    // and non-zero crop origins. No bitmap is allocated by points_to_pixels.
    let config = PdfRenderConfig::new()
        .set_fixed_size(100_000, 100_000)
        .rotate(rotation, false);
    let point = |x, y| -> Result<(f32, f32)> {
        let (x, y) = page.points_to_pixels(PdfPoints::new(x), PdfPoints::new(y), &config)?;
        Ok((x as f32 * width / 100_000., y as f32 * height / 100_000.))
    };
    let mut flush = |value: &mut String, bounds: Option<[f32; 4]>| -> Result<()> {
        let s = value.trim();
        if !s.is_empty() {
            let [a, b, c, d] = bounds.unwrap_or_default();
            let (x, y) = point(a, b)?;
            let (right, bottom) = point(c, d)?;
            lines.push(Line {
                text: s.into(),
                first: false,
                bounds: [x.min(right), y.min(bottom), x.max(right), y.max(bottom)],
            });
        }
        value.clear();
        Ok(())
    };
    let mut math = false;
    for glyph in chars.iter() {
        let mut ch = glyph.unicode_char().unwrap_or(char::REPLACEMENT_CHARACTER);
        if let Some(symbol) = extension_symbol(ch) {
            if glyph.font_name().rsplit('+').next() == Some("CMEX10") {
                math = true;
                ch = symbol;
            }
        }
        match ch {
            '\r' | '\n' => {
                flush(&mut value, bounds.take())?;
                continue;
            }
            '\t' => value.push(' '),
            '\u{ad}' | '\u{fffe}' => continue,
            c if c.is_control() => continue,
            c => value.push(c),
        }
        if !ch.is_whitespace() {
            if let Ok(r) = glyph.tight_bounds() {
                let (x, y) = (r.left().value, r.top().value);
                let (right, bottom) = (r.right().value, r.bottom().value);
                bounds = Some(match bounds {
                    Some([a, b, c, d]) => [a.min(x), b.max(y), c.max(right), d.min(bottom)],
                    None => [x, y, right, bottom],
                });
            }
        }
    }
    flush(&mut value, bounds)?;
    if math {
        book.warn("edition", "Check mathematical notation against the page images. Transcripts can lose fraction bars, exponents and diagram layout.");
    }
    if rotation != Rotation::None {
        lines.sort_by(|a, b| a.bounds[1].total_cmp(&b.bounds[1]));
    }
    Ok((lines, height))
}

/// Reunite fragments only on pages explicitly identified as a single column.
fn ordered(mut lines: Vec<Line>) -> Vec<Line> {
    let center = |line: &Line| line.bounds[1] + line.bounds[3];
    lines.sort_by(|a, b| center(a).total_cmp(&center(b)));
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some(prev) = out.last_mut() {
            let [x, y, right, bottom] = line.bounds;
            let [a, b, c, d] = prev.bounds;
            if (center(&line) - center(prev)).abs() < 0.8 * line.height().min(prev.height())
                && (x > c || a > right)
            {
                if x < a {
                    prev.text = format!("{} {}", line.text, prev.text);
                    prev.first = line.first;
                } else {
                    prev.text.push(' ');
                    prev.text.push_str(&line.text);
                }
                prev.bounds = [a.min(x), b.min(y), c.max(right), d.max(bottom)];
                continue;
            }
        }
        out.push(line);
    }
    out
}

fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn joined(lines: &[Line], original: &str) -> String {
    let mut text = String::new();
    for line in lines {
        let word = &line.text;
        if text.ends_with('-') && word.starts_with(char::is_lowercase) {
            // Never guess whether an end-of-line hyphen is lexical. Remove
            // it only if the embedded page also supplies the unbroken word.
            let boundary = |c: char| !c.is_alphanumeric() && c != '_';
            let left = text[..text.len() - 1]
                .rsplit(boundary)
                .next()
                .unwrap_or_default();
            let right = word.split(boundary).next().unwrap_or_default();
            if !left.is_empty() && original.contains(&format!("{left}{right}")) {
                text.pop();
            }
        } else if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
    }
    text
}

/// Match a bookmark against a display heading despite a few OCR errors.
/// Use a bounded longest common subsequence, never rewriting the source.
fn heading(title: &str, sample: &str) -> bool {
    let s = compact(sample);
    if title.is_empty() || s.is_empty() {
        return false;
    }
    if title == s {
        return true;
    }
    let (a, b) = (title.chars().count(), s.chars().count());
    if a.max(b) > 512 || a.min(b) * 200 <= (a + b) * 89 {
        return false;
    }
    let mut lcs = vec![0usize; b + 1];
    for c in title.chars() {
        let mut prev = 0;
        for (i, other) in s.chars().enumerate() {
            let old = lcs[i + 1];
            lcs[i + 1] = if c == other {
                prev + 1
            } else {
                old.max(lcs[i])
            };
            prev = old;
        }
    }
    lcs[b] * 200 > (a + b) * 89
}

fn groups(mut lines: &[Line], original: &str, title: Option<&str>, literal: bool) -> Vec<Group> {
    if lines.is_empty() {
        return vec![];
    }
    if literal {
        return vec![Group::new(
            "line",
            lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )];
    }
    let mut out = Vec::new();
    if let Some(title) = title {
        let title = compact(title);
        for n in (1..=lines.len().min(6)).rev() {
            let text = joined(&lines[..n], original);
            if heading(&title, &text) {
                out.push(Group::new("heading", text));
                lines = &lines[n..];
                break;
            }
        }
    }
    if lines.is_empty() {
        return out;
    }
    let left = lines
        .iter()
        .map(|l| l.bounds[0])
        .fold(f32::INFINITY, f32::min);
    let right = lines
        .iter()
        .map(|l| l.bounds[2])
        .fold(f32::NEG_INFINITY, f32::max);
    let mut sizes: Vec<_> = lines.iter().map(Line::height).collect();
    sizes.sort_by(f32::total_cmp);
    let h = ((sizes[(sizes.len() - 1) / 2] + sizes[sizes.len() / 2]) / 2.).max(1.);
    let (mut start, mut role) = (0, "paragraph");
    for i in 1..lines.len() {
        let (prev, line) = (&lines[i - 1], &lines[i]);
        let [x, top, _, _] = line.bounds;
        let [a, b, c, d] = prev.bounds;
        let gap = top - d;
        let short = c < right - (right - left) * 0.09;
        let indent = x > left + h && a < x - h * 0.6;
        let footnote = line.height() < h * 0.83
            && line.text.chars().count() > 3
            && gap > h
            && i * 100 >= lines.len() * 45;
        if gap > h * 1.05
            || top < b - h
            || (indent && role != "footnote")
            || (line.first && (short || gap > h * 0.65))
            || (short
                && !prev.text.ends_with('-')
                && (x <= left + 3. || line.text.chars().count() < 6))
        {
            out.push(Group::new(role, joined(&lines[start..i], original)));
            start = i;
            if footnote {
                role = "footnote";
            }
        }
    }
    out.push(Group::new(role, joined(&lines[start..], original)));
    out
}

struct Opening {
    id: usize,
    parent: Option<usize>,
    section: Section,
    point: Option<links::Point>,
}

fn outline(
    book: &mut BookBuilder,
    doc: &PdfDocument<'_>,
    profile: &mut Profile,
    collect_points: bool,
) -> HashMap<usize, Vec<Opening>> {
    let mut pages: HashMap<usize, Vec<Opening>> = HashMap::new();
    let mut seen = HashMap::new();
    for (i, bm) in doc.bookmarks().iter().enumerate() {
        let title = bm
            .title()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let destination = bm.destination();
        let index = destination.as_ref().and_then(|dest| dest.page_index().ok());
        let Some(index) = index.filter(|&n| n < doc.pages().len() && !title.is_empty()) else {
            book.warn("outline", "Check bookmarks without a local page or title.");
            continue;
        };
        let page = usize::from(index) + 1;
        let entries = pages.entry(page).or_default();
        let parent = bm.parent().and_then(|p| seen.get(&p).copied());
        // A parent and its first child can open together. Two distinct sibling
        // starts within one page cannot be placed using page numbers alone.
        if let Some(prev) = entries.last() {
            if parent != Some(prev.id) {
                // A dropped sibling makes page-level navigation ambiguous.
                entries[0].point = None;
                book.warn(
                    &page.to_string(),
                    "Multiple bookmarks start here. Check section breaks.",
                );
                continue;
            }
        }
        let role = (bm.parent().is_none() && bm.children_len() > 0).then(|| "part".to_owned());
        seen.insert(bm, i);
        entries.push(Opening {
            id: i,
            parent,
            point: destination
                .as_ref()
                .filter(|_| collect_points)
                .and_then(links::point),
            section: Section {
                title: Some(title),
                role,
                ..Section::default()
            },
        });
    }
    for (page, section) in profile.sections.drain() {
        let entries = pages.entry(page).or_default();
        if let Some(prev) = entries.last_mut() {
            prev.section = section;
        } else {
            entries.push(Opening {
                id: usize::MAX,
                parent: None,
                point: None,
                section,
            });
        }
    }
    pages
}

#[derive(Default)]
struct OutlinePath(Vec<(usize, String)>);

impl OutlinePath {
    fn open(&mut self, book: &mut BookBuilder, opening: Opening) -> Result<Option<String>> {
        let s = opening.section;
        if let Some(parent) = &s.parent {
            let at = self
                .0
                .iter()
                .position(|(_, id)| id == parent)
                .with_context(|| format!("profile section parent {parent} is not open"))?;
            self.0.truncate(at + 1);
        } else if let Some(parent) = opening.parent {
            if let Some(at) = self.0.iter().position(|(id, _)| *id == parent) {
                self.0.truncate(at + 1);
            } else {
                self.0.clear();
                book.warn("outline", "Check nested bookmarks out of reading order.");
            }
        } else {
            self.0.clear();
        }
        let parent = self.0.last().map(|(_, id)| id.as_str());
        let id = book.section(
            s.title.as_deref(),
            s.role.as_deref().unwrap_or("chapter"),
            parent,
        );
        let row = book.body.last_mut().unwrap();
        if let Some(lang) = s.lang {
            row["lang"] = lang.into();
        }
        if let Some(credits) = s.credits {
            row["credits"] = credits.into();
        }
        self.0.push((opening.id, id));
        Ok(s.title)
    }
}

struct Page {
    lines: Vec<Line>,
    height: f32,
    label: String,
    original: String,
    engine: &'static str,
    confidence: Option<f32>,
}

fn transcribe(
    book: &mut BookBuilder,
    page: &PdfPage<'_>,
    number: usize,
    ocr: Option<&Engine>,
    single_column: bool,
) -> Result<Page> {
    let (mut lines, mut height) = native(book, page).unwrap_or_else(|error| {
        book.warn(
            &number.to_string(),
            &format!("Could not extract embedded text. Check the page image. {error}"),
        );
        (vec![], page.height().value)
    });
    let original = lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let (mut engine, mut confidence) = ("embedded", None);
    if let Some(ocr) = ocr {
        let candidate = ocr.recognize(number, page)?;
        confidence = Some(candidate.confidence);
        let chars = candidate
            .lines
            .iter()
            .map(|l| l.text.chars().count())
            .sum::<usize>();
        if !candidate.lines.is_empty()
            && (lines.is_empty()
                || (candidate.confidence >= 75. && chars * 100 >= original.chars().count() * 87))
        {
            lines = candidate.lines;
            engine = "ocr";
            height = page.height().value;
        }
    }
    if single_column {
        lines = ordered(lines);
    }
    Ok(Page {
        lines,
        height,
        label: page
            .label()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| number.to_string()),
        original,
        engine,
        confidence,
    })
}

fn running_head(lines: &[Line], height: f32, label: &str) -> Option<(String, bool)> {
    let first = lines.first().filter(|l| l.bounds[1] < height * 0.105)?;
    let raw = first.text.trim();
    // Normalize only the actual printed folio at either end of the line.
    // Chapter numbers and years in titles must remain distinguishable.
    let head = raw
        .strip_suffix(label)
        .filter(|s| s.ends_with(char::is_whitespace))
        .or_else(|| {
            raw.strip_prefix(label)
                .filter(|s| s.starts_with(char::is_whitespace))
        });
    let key = compact(head.unwrap_or(raw));
    (!key.is_empty()).then_some((key, head.is_some() || raw == label))
}

fn strip_margins(
    lines: &mut Vec<Line>,
    height: f32,
    label: &str,
    title: Option<&str>,
    heads: &HashMap<(String, bool), usize>,
) -> Vec<String> {
    let mut removed = Vec::new();
    if let Some(key) = running_head(lines, height, label) {
        let repeats = heads.get(&key).copied().unwrap_or(0);
        let (key, numbered) = key;
        let near_edge = lines[0].bounds[1] < height * 0.04;
        let header = repeats >= 3
            || (numbered && repeats >= 2)
            || (near_edge
                && (numbered || (repeats >= 2 && !lines[0].text.contains(char::is_lowercase))));
        if header
            && (title.is_none_or(|t| compact(t) != key)
                || !lines[0].text.contains(char::is_lowercase))
        {
            removed.push(lines.remove(0).text);
        }
    }
    if let Some(last) = lines.last() {
        let s = last.text.trim();
        // A date or mathematical value at the foot is not a page number.
        if last.bounds[1] > height * 0.9 && s == label {
            removed.push(lines.pop().unwrap().text);
        }
    }
    removed
}

/// Reserve block IDs in page order, then resolve references against the
/// sections that were actually emitted, including later pages.
struct ContentsPage {
    first: usize,
    audit: usize,
    entries: Vec<ContentsEntry>,
}

impl ContentsPage {
    fn reserve(book: &mut BookBuilder, source: &Value, entries: Vec<ContentsEntry>) -> Self {
        let first = book.body.len();
        for _ in &entries {
            book.block(None, "item", json!({"source":source}));
        }
        Self {
            first,
            audit: book.audit.len(),
            entries,
        }
    }

    fn resolve(book: &mut BookBuilder, pages: Vec<Self>) -> Result<()> {
        if pages.is_empty() {
            return Ok(());
        }
        let titles: HashMap<_, _> = book
            .body
            .iter()
            .filter(|row| row["type"] == "section")
            .map(|row| {
                (
                    row["id"].as_str().unwrap().to_owned(),
                    row["title"].as_str().map(str::to_owned),
                )
            })
            .collect();
        for page in pages {
            let audit = &mut book.audit[page.audit];
            let n = &audit["page"];
            let mut chars = 0;
            for (row, entry) in book.body[page.first..].iter_mut().zip(page.entries) {
                let (to, display) = match entry {
                    ContentsEntry::Section(id) => (id, None),
                    ContentsEntry::Display { to, text } => (to, Some(text)),
                };
                let title = titles
                    .get(&to)
                    .with_context(|| format!("unknown contents section {to:?} on PDF page {n}"))?;
                let text = display
                    .as_ref()
                    .or(title.as_ref())
                    .filter(|s| !s.trim().is_empty())
                    .with_context(|| format!("empty contents title for {to} on PDF page {n}"))?;
                chars += text.chars().count();
                row["text"] = json!(text);
                row["marks"] = json!([{"role":"link","quote":text,"to":to}]);
            }
            audit["output_chars"] = chars.into();
        }
        Ok(())
    }
}

// GUI imports and the command-line converter share the same discovery order.
// Only inspect the executable directory, never the directory of the source PDF.
fn companion(executable: &Path) -> Option<PathBuf> {
    let path = executable.with_file_name(Pdfium::pdfium_platform_library_name());
    let meta = path.symlink_metadata().ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    meta.is_file().then_some(path)
}

pub fn import(
    book: &mut BookBuilder,
    path: &Path,
    profile: Option<&Path>,
    ocr: Option<&Path>,
) -> Result<()> {
    let library = env::var_os("NOU_PDFIUM")
        .map(PathBuf::from)
        .or_else(|| env::current_exe().ok().and_then(|exe| companion(&exe)));
    let bindings = match library {
        Some(dll) => Pdfium::bind_to_library(&dll),
        None => Pdfium::bind_to_system_library(),
    }
    .context("loading PDFium. Set NOU_PDFIUM to the full path of a compatible PDFium library")?;
    let pdfium = Pdfium::new(bindings);
    let doc = pdfium
        .load_pdf_from_file(path, None)
        .context("opening PDF. Use an accessible, unprotected source")?;
    let count = usize::from(doc.pages().len());
    ensure!(count > 0, "PDF contains no pages");
    // Only the desktop reader requests progress. Keep CLI output unchanged.
    let report = env::var_os("NOU_READER_PIPE").is_some();
    let mut last = Instant::now();
    let mut progress = |phase: &str, n: usize| {
        if report && (n == 1 || n == count || last.elapsed() >= Duration::from_millis(250)) {
            let _ = writeln!(std::io::stderr(), "@nou {phase} {n} {count}");
            last = Instant::now();
        }
    };
    let digest = if profile.is_some() || ocr.is_some() {
        identity(path)?
    } else {
        String::new()
    };
    let mut options = Profile::load(profile, &digest, count)?;
    let engine = ocr.map(|p| Engine::open(p, &digest, count)).transpose()?;
    let metadata = |tag| {
        doc.metadata()
            .get(tag)
            .map(|item| item.value().trim().to_owned())
            .filter(|s| !s.is_empty())
    };
    book.title = options
        .title
        .take()
        .or_else(|| metadata(PdfDocumentMetadataTagType::Title));
    book.lang = options.lang.take();
    book.credits = options.credits.take().unwrap_or_else(|| {
        metadata(PdfDocumentMetadataTagType::Author)
            .into_iter()
            .map(|name| json!({"role":"author","name":name}))
            .collect()
    });
    let automatic = profile.is_none() && ocr.is_none();
    let mut sections = outline(book, &doc, &mut options, automatic);
    let mut automatic = (automatic && !sections.is_empty()).then(links::Contents::default);
    book.warn("edition", "Compare reflow against the supplied page images. Paragraphs and reading order are inferred.");

    // Count recurring running heads before removing any text. Keep only
    // transcription data here, reopening pages one at a time for rendering.
    let mut pages = Vec::with_capacity(count);
    let mut heads = HashMap::new();
    for index in 0..doc.pages().len() {
        let n = usize::from(index) + 1;
        progress("text", n);
        let page = doc
            .pages()
            .get(index)
            .with_context(|| format!("reading PDF page {n}"))?;
        let text = transcribe(
            book,
            &page,
            n,
            engine.as_ref(),
            includes(&options.single_column, n),
        )
        .with_context(|| format!("transcribing PDF page {n}"))?;
        if let Some(key) = running_head(&text.lines, text.height, &text.label) {
            *heads.entry(key).or_insert(0) += 1;
        }
        pages.push(text);
    }

    let mut ancestry = OutlinePath::default();
    let mut contents_pages = Vec::new();
    for (index, mut text) in pages.into_iter().enumerate() {
        let n = index + 1;
        progress("scan", n);
        let page = doc.pages().get(index as PdfPageIndex)?;
        let mut title = None;
        if let Some(entries) = sections.remove(&n) {
            let links = automatic
                .as_mut()
                .map(|toc| toc.targets(n, page.label()))
                .unwrap_or_default();
            for entry in entries {
                let id = entry.id;
                title = ancestry.open(book, entry)?;
                for link in links.iter().filter(|l| l.target == id) {
                    link.attach(book);
                }
            }
        } else if n == 1 {
            book.section(None, "section", None);
        }
        let label = text.label;
        let data = raster(&page, includes(&options.monochrome, n))
            .with_context(|| format!("rendering PDF page {n}"))?;
        let asset = book.image(&data)?;
        let mut source = json!({"page":n,"label":label,"asset":asset});
        let first = format!("b{}", book.blocks + 1);
        if n == options.cover.unwrap_or(1) {
            book.header["cover"] = json!(asset);
        }
        if Some(n) == options.start {
            book.header["start"] = json!(first);
        }
        let removed = strip_margins(
            &mut text.lines,
            text.height,
            &label,
            title.as_deref(),
            &heads,
        );
        let contents = options.contents.remove(&n);
        let blocks = if contents.is_some() {
            text.engine = "reviewed";
            vec![]
        } else if let Some(replacement) = options.replace.remove(&n) {
            text.engine = "reviewed";
            replacement
        } else {
            groups(
                &text.lines,
                &text.original,
                title.as_deref(),
                includes(&options.literal, n),
            )
        };
        let plate = options
            .plates
            .iter()
            .find(|(a, b, _)| (*a..=*b).contains(&n));
        let suspect = blocks
            .iter()
            .any(|b| b.text.contains(char::REPLACEMENT_CHARACTER))
            || (text.engine != "reviewed" && text.confidence.is_some_and(|c| c < 84.));
        if suspect && !blocks.is_empty() {
            source["status"] = "uncertain".into();
            book.warn(&n.to_string(), "Check uncertain text against the scan.");
        } else if text.engine == "reviewed" {
            source["status"] = "reviewed".into();
        } else if plate.is_some() && !blocks.is_empty() {
            // Reading order and spatial relationships in a plate cannot be
            // inferred from a high OCR score alone.
            source["status"] = "uncertain".into();
            book.warn("edition", "Automatic plate transcripts may lose spatial relationships. Check the page images.");
        }
        let body_start = book.body.len();
        if let Some(entries) = contents {
            contents_pages.push(ContentsPage::reserve(book, &source, entries));
        } else if blocks.is_empty() || plate.is_some() {
            let alt = if let Some((_, _, desc)) = plate {
                desc.clone()
            } else {
                book.warn(
                    &n.to_string(),
                    "Image only. Check for a blank leaf, illustration or missing text.",
                );
                format!("Source page {label}. No readable text detected.")
            };
            let (value, marks) = plate_transcript(&blocks)
                .with_context(|| format!("checking plate selectors on PDF page {n}"))?;
            let mut extra = json!({"source":source,"asset":asset,"alt":alt,"size":"full"});
            if !marks.is_empty() {
                extra["marks"] = json!(marks);
            }
            book.block((!value.is_empty()).then_some(&value), "figure", extra);
        } else {
            if let Some(toc) = &mut automatic {
                if !suspect && text.engine == "embedded" {
                    toc.collect(&page, n, body_start, &blocks, &sections);
                }
            }
            for block in &blocks {
                let mut extra = json!({"source":source});
                if !block.marks.is_empty() {
                    extra["marks"] = json!(block.marks);
                }
                book.block(Some(&block.text), &block.role, extra);
            }
        }
        book.audit.push(json!({
            "page":n,"label":label,"engine":text.engine,"confidence":text.confidence,
            "status":source["status"],
            "first":first,"last":format!("b{}",book.blocks),"removed":removed,
            "embedded_chars":text.original.chars().count(),
            "output_chars":book.body[body_start..].iter().filter_map(|r|r["text"].as_str()).map(|s| s.chars().count()).sum::<usize>()
        }));
    }
    ContentsPage::resolve(book, contents_pages)?;
    progress("check", count);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converter_finds_only_regular_library_files_beside_its_executable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let program = dir.path().join("nou");
        let dll = dir.path().join(Pdfium::pdfium_platform_library_name());
        assert!(companion(&program).is_none());
        std::fs::create_dir(&dll)?;
        assert!(companion(&program).is_none());
        std::fs::remove_dir(&dll)?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&program, &dll)?;
            assert!(companion(&program).is_none());
            std::fs::remove_file(&dll)?;
        }
        std::fs::write(&dll, b"fixture")?;
        assert_eq!(companion(&program), Some(dll));
        Ok(())
    }

    fn line(text: &str, x: f32, y: f32) -> Line {
        Line {
            text: text.into(),
            first: false,
            bounds: [x, y, x + 20., y + 10.],
        }
    }

    #[test]
    fn checked_profile_requires_the_same_source_and_valid_page_ranges() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profile.json");
        std::fs::write(&path, "\u{feff}{\"source\":\"test\",\"literal\":[[1,3]]}").unwrap();
        assert!(Profile::load(Some(&path), "other", 3).is_err());
        assert!(Profile::load(Some(&path), "test", 2).is_err());
        let profile = Profile::load(Some(&path), "test", 3).unwrap();
        assert!(includes(&profile.literal, 3));
    }

    #[test]
    fn plate_marks_remain_bound_to_the_original_occurrence() -> Result<()> {
        let mut one = Group::new("line", "月. Stay.".into());
        one.marks.push(json!({"role":"emphasis","quote":"Stay"}));
        let mut two = Group::new("line", "月. Stay.".into());
        two.marks
            .push(json!({"role":"link","quote":"Stay","to":"s2"}));
        let (text, marks) = plate_transcript(&[one, two])?;
        assert_eq!(text, "月. Stay.\n月. Stay.");
        assert_eq!(locate(&text, &marks[0])?.start, text.find("Stay").unwrap());
        assert_eq!(locate(&text, &marks[1])?.start, text.rfind("Stay").unwrap());
        assert_eq!(marks[1]["to"], "s2");
        Ok(())
    }

    #[test]
    fn reviewed_silence_requires_a_described_plate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.json");
        let mut profile = json!({"source":"test","replace":{"1":[]}});
        std::fs::write(&path, profile.to_string()).unwrap();
        assert!(Profile::load(Some(&path), "test", 1).is_err());
        profile["plates"] = json!([[1, 1, "Blank leaf."]]);
        std::fs::write(&path, profile.to_string()).unwrap();
        assert!(Profile::load(Some(&path), "test", 1).is_ok());
    }

    #[test]
    fn contents_resolve_forward_links_without_moving_page_boundaries() {
        let mut book = BookBuilder::default();
        book.section(Some("Contents"), "contents", None);
        let source = json!({"page":8,"label":"vi","asset":"a8","status":"reviewed"});
        let entries = serde_json::from_value(json!(["s3", {"to":"s2","text":"Préface"}])).unwrap();
        let page = ContentsPage::reserve(&mut book, &source, entries);
        book.audit
            .push(json!({"page":8,"first":"b1","last":"b2","output_chars":0}));
        book.section(Some("Introduction"), "section", None);
        assert_eq!(book.block(Some("Opening"), "paragraph", Value::Null), "b3");
        book.section(Some("月夜"), "chapter", None);
        ContentsPage::resolve(&mut book, vec![page]).unwrap();
        for (i, to, title) in [(1, "s3", "月夜"), (2, "s2", "Préface")] {
            let row = &book.body[i];
            assert_eq!(row["id"], format!("b{i}"));
            assert_eq!(row["parent"], "s1");
            assert_eq!(row["role"], "item");
            assert_eq!(row["source"], source);
            assert_eq!(row["text"], title);
            assert_eq!(row["marks"], json!([{"role":"link","quote":title,"to":to}]));
        }
        assert_eq!(book.blocks, 3);
        assert_eq!(
            book.audit[0],
            json!({"page":8,"first":"b1","last":"b2","output_chars":9})
        );
    }

    #[test]
    fn contents_require_real_sections_and_nonblank_display_text() {
        for entry in [
            json!("s9"),
            json!("s1"),
            json!({"to":"b1","text":"Block"}),
            json!({"to":"s2","text":"  "}),
        ] {
            let mut book = BookBuilder::default();
            book.section(None, "contents", None);
            let entries = serde_json::from_value(json!([entry])).unwrap();
            let page = ContentsPage::reserve(&mut book, &json!({"page":1}), entries);
            book.audit.push(json!({"page":1}));
            book.section(Some("Chapter"), "chapter", None);
            assert!(ContentsPage::resolve(&mut book, vec![page]).is_err());
        }
    }

    #[test]
    fn contents_pages_must_be_in_range_nonempty_and_exclusive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.json");
        for profile in [
            json!({"source":"a","contents":{"2":["s1"]}}),
            json!({"source":"a","contents":{"1":[]}}),
            json!({"source":"a","contents":{"1":["s1"]},"plates":[[1,1,"Cover"]]}),
            json!({"source":"a","contents":{"1":["s1"]},"replace":{"1":[{"role":"line","text":"x"}]}}),
        ] {
            std::fs::write(&path, profile.to_string()).unwrap();
            assert!(Profile::load(Some(&path), "a", 1).is_err());
        }
    }

    #[test]
    fn scanline_padding_preserves_right_edge_and_row_order() {
        let gray = [0, 255, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0];
        let bytes = bilevel(&gray, 9, 2).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().into_luma8();
        assert_eq!(decoded.dimensions(), (9, 2));
        assert_eq!(decoded.as_raw(), &gray);
    }

    #[test]
    fn reflow_uses_source_words_and_preserves_literal_lines() {
        let lines = [
            line("The", 0., 10.),
            line("Voyage", 0., 24.),
            line("A sea-", 0., 80.),
            line("bird.", 0., 94.),
        ];
        let text = groups(&lines, "A seabird.", Some("The Voyage"), false);
        assert_eq!(text[0].role, "heading");
        assert_eq!(text[0].text, "The Voyage");
        assert_eq!(text[1].text, "A seabird.");
        assert_eq!(joined(&lines[2..], "sea-bird"), "A sea-bird.");
        let literal = groups(&lines, "A seabird.", None, true);
        assert_eq!(literal[0].role, "line");
        assert_eq!(literal[0].text, "The\nVoyage\nA sea-\nbird.");
    }

    #[test]
    fn fragments_rejoin_in_reading_order_and_removals_are_auditable() {
        let mut lines = ordered(vec![
            line("tail", 40., 200.),
            line("head", 10., 201.),
            line("RUNNING TITLE", 70., 5.),
            line("vi", 80., 480.),
        ]);
        let heads = HashMap::from([(("runningtitle".to_owned(), false), 3)]);
        let removed = strip_margins(&mut lines, 500., "vi", None, &heads);
        assert_eq!(removed, ["RUNNING TITLE", "vi"]);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "head tail");
    }

    #[test]
    fn nested_sections_retain_credits_and_close_previous_siblings() {
        let mut book = BookBuilder::default();
        let mut path = OutlinePath::default();
        let opening = |id, parent| Opening {
            id,
            parent,
            point: None,
            section: Section {
                credits: Some(vec![json!({"role":"editor","name":"N. Example"})]),
                ..Section::default()
            },
        };
        path.open(&mut book, opening(1, None)).unwrap();
        path.open(&mut book, opening(2, Some(1))).unwrap();
        book.block(Some("Introduction."), "paragraph", Value::Null);
        path.open(&mut book, opening(3, Some(1))).unwrap();
        assert_eq!(book.body[3]["parent"], book.body[0]["id"]);
        assert_eq!(book.body[1]["credits"][0]["name"], "N. Example");
    }

    #[test]
    fn numbered_headings_do_not_remove_title_page_or_year() {
        let heads = HashMap::from([(("booktitle".to_owned(), true), 5)]);
        let mut body = vec![line("BOOK TITLE 4", 70., 5.), line("text", 10., 60.)];
        assert_eq!(
            strip_margins(&mut body, 500., "4", None, &heads),
            ["BOOK TITLE 4"]
        );
        let mut title = vec![line("BOOK TITLE", 70., 5.), line("1914", 60., 480.)];
        assert!(strip_margins(&mut title, 500., "iii", None, &heads).is_empty());
    }

    #[test]
    fn single_ink_pages_retain_colored_links_and_mixed_pages_fall_back() {
        let mut image = RgbImage::from_pixel(17, 3, image::Rgb([255, 255, 255]));
        image.put_pixel(0, 0, image::Rgb([0, 0, 0]));
        image.put_pixel(16, 1, image::Rgb([0, 0, 255]));
        let bytes = spot_color(&image).unwrap().unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().into_rgb8(), image);
        image.put_pixel(6, 2, image::Rgb([255, 0, 0]));
        assert!(spot_color(&image).unwrap().is_none());
    }

    #[test]
    fn tex_extension_slots_have_distinct_math_symbols() {
        assert_eq!(extension_symbol('Z'), Some('∫'));
        assert_eq!(extension_symbol('R'), Some('∫'));
        assert_eq!(extension_symbol('P'), Some('∑'));
        assert_eq!(extension_symbol('r'), Some('√'));
        assert_eq!(extension_symbol('A'), None);
    }
}
