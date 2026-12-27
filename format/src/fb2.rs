//! FictionBook 2 XML. Project only known semantics into the same reading-order
//! pipeline as EPUB. No source markup, filenames or URLs pass through directly.

use crate::{
    convert::{BookBuilder, TEXT_BUDGET, decode_text, read_bounded},
    epub,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use roxmltree::{Document, Node, ParsingOptions};
use std::{collections::HashMap, fmt::Write, path::Path};

const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const ENCODING: &str = "resave the FictionBook XML as UTF-8 or UTF-16 with a BOM";

fn child<'a, 's>(node: Node<'a, 's>, name: &str) -> Option<Node<'a, 's>> {
    node.children().find(|n| n.tag_name().name() == name)
}

fn field<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?
        .text()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn metadata(book: &mut BookBuilder, info: Node<'_, '_>) -> Result<()> {
    book.title = field(info, "book-title").map(str::to_owned);
    if let Some(lang) = field(info, "lang") {
        book.lang = epub::language(lang);
        if book.lang.is_none() {
            book.warn("metadata", "Invalid FictionBook language tag.");
        }
    }
    for node in info.children().filter(Node::is_element) {
        let role = node.tag_name().name();
        if matches!(role, "author" | "translator") {
            ensure!(book.credits.len() < 1024, "too many FictionBook credits");
            let name = ["first-name", "middle-name", "last-name"]
                .into_iter()
                .filter_map(|key| field(node, key))
                .collect::<Vec<_>>()
                .join(" ");
            let name = if name.is_empty() {
                field(node, "nickname").unwrap_or_default()
            } else {
                &name
            };
            epub::credit(book, name, role);
        }
    }
    Ok(())
}

fn escape(out: &mut String, text: &str) -> Result<()> {
    for c in text.chars() {
        ensure!(
            out.len() < TEXT_BUDGET as usize,
            "FictionBook markup exceeds 128 MiB"
        );
        match c {
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    Ok(())
}

#[derive(Default)]
struct Fragment<'a, 's> {
    html: String,
    targets: HashMap<&'a str, Option<Node<'a, 's>>>,
    images: HashMap<String, Vec<u8>>,
    cover: Option<String>,
}

impl<'a, 's> Fragment<'a, 's> {
    fn target(&self, node: Node<'a, 's>) -> Option<Node<'a, 's>> {
        let href = node
            .attribute((XLINK, "href"))
            .or_else(|| node.attribute("href"))?;
        *self.targets.get(href.trim().strip_prefix('#')?)?
    }

    fn image(&mut self, book: &mut BookBuilder, node: Node<'a, 's>, cover: bool) -> Result<()> {
        if cover && self.cover.is_some() {
            book.warn("cover", "Multiple cover images. Used the first.");
            return Ok(());
        }
        let alt = node.attribute("alt").or_else(|| node.attribute("title"));
        let Some(binary) = self
            .target(node)
            .filter(|n| n.tag_name().name() == "binary")
        else {
            book.warn(
                "FictionBook",
                "Missing, ambiguous or external image. Retained any alternate text.",
            );
            if let Some(text) = alt.filter(|_| !cover) {
                escape(&mut self.html, text)?;
            }
            return Ok(());
        };
        // Use a synthetic key, independent of both path syntax and XML IDs.
        let key = format!("image{}", binary.id().get());
        self.images.entry(key.clone()).or_insert_with(|| {
            let data = binary
                .children()
                .filter(Node::is_text)
                .filter_map(|n| n.text())
                .flat_map(str::split_ascii_whitespace)
                .collect::<String>();
            STANDARD.decode(data).unwrap_or_else(|_| {
                book.warn("FictionBook", "Invalid Base64 in an embedded image.");
                vec![]
            })
        });
        if cover {
            self.cover = Some(key);
        } else {
            write!(self.html, "<img src=\"{key}\"")?;
            if let Some(text) = alt {
                self.html.push_str(" alt=\"");
                escape(&mut self.html, text)?;
                self.html.push('"');
            }
            self.html.push('>');
        }
        Ok(())
    }

    fn render(
        &mut self,
        book: &mut BookBuilder,
        node: Node<'a, 's>,
        depth: usize,
        notes: Option<&str>,
    ) -> Result<()> {
        ensure!(depth < 64, "FictionBook nesting exceeds 64 elements");
        if node.is_text() {
            return escape(&mut self.html, node.text().unwrap_or_default());
        }
        if !node.is_element() {
            return Ok(());
        }
        let parent = node
            .parent_element()
            .map(|p| p.tag_name().name())
            .unwrap_or_default();
        let name = node.tag_name().name();
        let (tag, role) = match name {
            "body" => match notes {
                Some(role) => ("section", role),
                None if child(node, "title").is_some() => ("section", "book"),
                None => ("div", ""),
            },
            "section"
                if notes.is_some()
                    && node.attribute("id").is_some()
                    && child(node, "section").is_none() =>
            {
                ("aside", "footnote")
            }
            "section" if parent == "body" => ("section", "chapter"),
            "section" => ("section", ""),
            "epigraph" | "poem" | "stanza" => ("section", name),
            "annotation" => ("section", "abstract"),
            "title" if notes.is_some() && parent == "body" => return Ok(()),
            "title" if notes.is_some() && parent == "section" => ("p", ""),
            "title" => ("h1", ""),
            "p" if parent == "title" => {
                if node.prev_sibling_element().is_some() {
                    self.html.push_str("<br>");
                }
                ("span", "")
            }
            "subtitle" | "text-author" | "date" => ("figcaption", ""),
            "cite" => ("blockquote", ""),
            "v" => ("p", "line"),
            "emphasis" => ("em", ""),
            "a" if node.attribute("type") == Some("note") => ("a", "noteref"),
            "a" | "p" | "strong" | "code" | "sub" | "sup" | "table" | "tr" | "th" | "td" => {
                (name, "")
            }
            "image" => return self.image(book, node, false),
            "empty-line" if parent == "title" => {
                self.html.push_str("<br>");
                return Ok(());
            }
            "empty-line" => {
                book.warn("FictionBook", "Extra vertical spacing omitted.");
                return Ok(());
            }
            "binary" | "stylesheet" | "script" => {
                book.warn("FictionBook", "Skipped non-reading content.");
                return Ok(());
            }
            _ => {
                book.warn(
                    "FictionBook",
                    &format!("Unsupported <{name}>. Kept its text without styling."),
                );
                ("span", "")
            }
        };
        write!(self.html, "<{tag}")?;
        if !role.is_empty() {
            write!(self.html, " role=\"{role}\"")?;
        }
        self.attributes(book, node, notes.is_some())?;
        self.html.push('>');
        for n in node.children() {
            self.render(book, n, depth + 1, notes)?;
        }
        write!(self.html, "</{tag}>")?;
        Ok(())
    }

    fn attributes(
        &mut self,
        book: &mut BookBuilder,
        node: Node<'a, 's>,
        notes: bool,
    ) -> Result<()> {
        let name = node.tag_name().name();
        // Avoid an orphan heading after all referenced notes move to their
        // call sites. The section title remains when there are fallback rows.
        if name == "body" && notes {
            if let Some(title) = child(node, "title") {
                self.html.push_str(" aria-label=\"");
                for text in title
                    .descendants()
                    .filter(Node::is_text)
                    .filter_map(|n| n.text())
                {
                    escape(&mut self.html, text)?;
                }
                self.html.push('"');
            }
        }
        if node.attribute("id").is_some() {
            write!(self.html, " id=\"n{}\"", node.id().get())?;
        }
        if let Some(lang) = node.attribute((XML, "lang")) {
            // The shared importer propagates this string to descendant blocks.
            ensure!(lang.len() <= 255, "FictionBook language tag too long");
            if let Some(lang) = epub::language(lang) {
                write!(self.html, " lang=\"{lang}\"")?;
            } else {
                book.warn("FictionBook", "Invalid block language tag omitted.");
            }
        }
        if name == "a" {
            if let Some(target) = self.target(node) {
                write!(self.html, " href=\"#n{}\"", target.id().get())?;
            } else {
                book.warn(
                    "FictionBook",
                    "Missing, ambiguous or external hyperlink. Retained the label.",
                );
            }
        }
        if matches!(name, "td" | "th") {
            for attr in ["rowspan", "colspan"] {
                if let Some(span) = node.attribute(attr).and_then(|s| s.parse::<u32>().ok()) {
                    write!(self.html, " {attr}=\"{span}\"")?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn import(book: &mut BookBuilder, path: &Path) -> Result<()> {
    let text = read_xml(path)?;
    // roxmltree sizes its initial allocations from both delimiters, even in text.
    ensure!(
        text.matches(['<', '=']).take(1_000_001).count() <= 1_000_000,
        "excessive FictionBook markup"
    );
    let doc = Document::parse_with_options(
        &text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 500_000,
        },
    )
    .context("invalid FictionBook XML")?;
    let root = doc.root_element();
    ensure!(
        root.tag_name().name() == "FictionBook",
        "expected a FictionBook 2 XML document"
    );
    let mut fragment = Fragment::default();
    for node in root.descendants().filter(Node::is_element) {
        if let Some(id) = node.attribute("id").filter(|s| !s.is_empty()) {
            if fragment.targets.insert(id, Some(node)).is_some() {
                fragment.targets.insert(id, None);
                book.warn(
                    "FictionBook",
                    "Duplicate XML ID. Disabled ambiguous references.",
                );
            }
        }
    }
    if child(root, "stylesheet").is_some() {
        book.warn(
            "FictionBook",
            "Stylesheet ignored. Check generated text and layout.",
        );
    }
    if let Some(info) = child(root, "description").and_then(|n| child(n, "title-info")) {
        metadata(book, info)?;
        if let Some(cover) = child(info, "coverpage") {
            for image in cover.children().filter(|n| n.tag_name().name() == "image") {
                fragment.image(book, image, true)?;
            }
        }
        if let Some(annotation) = child(info, "annotation") {
            fragment.render(book, annotation, 0, None)?;
        }
    }
    let main = child(root, "body").context("missing FictionBook body")?;
    if book.lang.is_none() {
        book.lang = main
            .attribute((XML, "lang"))
            .or_else(|| root.attribute((XML, "lang")))
            .and_then(epub::language);
    }
    for body in root.children().filter(|n| n.tag_name().name() == "body") {
        let name = body
            .attribute("name")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let notes = match name.as_str() {
            "notes" | "footnotes" => Some("footnotes"),
            "comments" | "endnotes" => Some("endnotes"),
            _ => None,
        };
        fragment.render(book, body, 0, notes)?;
    }
    ensure!(
        fragment.html.len() <= TEXT_BUDGET as usize,
        "FictionBook markup exceeds 128 MiB"
    );
    // Release the XML tree and Base64 source before building reading order.
    let Fragment {
        html,
        images,
        cover,
        targets,
    } = fragment;
    drop(targets);
    drop(doc);
    drop(text);
    epub::embedded(book, &html, images, cover.as_deref())
}

fn read_xml(path: &Path) -> Result<String> {
    let bytes = read_bounded(path)?;
    ensure!(
        !bytes.starts_with(b"PK\x03\x04"),
        "extract the .fb2 XML file first"
    );
    let text = decode_text(bytes).context(ENCODING)?;
    if let Some(encoding) = text
        .strip_prefix("<?xml")
        .and_then(|s| s.split_once("?>"))
        .and_then(|(s, _)| s.split_once("encoding"))
        .and_then(|(_, s)| s.split(['"', '\'']).nth(1))
    {
        ensure!(
            matches!(
                encoding.to_ascii_lowercase().as_str(),
                "utf-8" | "utf8" | "utf-16" | "utf-16le" | "utf-16be"
            ),
            "{ENCODING}"
        );
    }
    Ok(text)
}
