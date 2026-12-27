//! Keep native PDF links only when the printed label, link rectangle,
//! local destination and the emitted bookmark agree.
use super::{BookBuilder, Group, Opening, compact};
use nou::anchors::selector;
use pdfium_render::prelude::*;
use serde_json::json;
use std::collections::HashMap;

const MAX_LINKS: usize = 4096;
const MAX_PAGE_LINKS: usize = 128;
const MAX_ANNOTATIONS: usize = 1024;
const MAX_PAGE_TEXT: usize = 64 * 1024;

pub(super) type Point = [f32; 2];

pub(super) fn point(dest: &PdfDestination<'_>) -> Option<Point> {
    match dest.view_settings().ok()? {
        PdfDestinationViewSettings::SpecificCoordinatesAndZoom(Some(x), Some(y), _)
            if x.value.is_finite() && y.value.is_finite() =>
        {
            Some([x.value, y.value])
        }
        _ => None,
    }
}

fn destination(link: &PdfLink<'_>) -> Option<(usize, Point)> {
    let action = link.action();
    let dest = match &action {
        Some(PdfAction::LocalDestination(local)) => local.destination().ok()?,
        None => link.destination()?,
        _ => return None,
    };
    Some((usize::from(dest.page_index().ok()?) + 1, point(&dest)?))
}

fn valid_rect(rect: PdfRect) -> bool {
    [rect.width().value, rect.height().value]
        .into_iter()
        .all(|d| d.is_finite() && d > 0.)
}

// Preserve line breaks, punctuation and running heads until we've established
// which printed line actually owns the annotation. Both boxes use PDF points.
struct PrintedLine {
    text: String,
    last: PdfRect,
}

fn printed_lines(text: &PdfPageText<'_>) -> Vec<PrintedLine> {
    let chars = text.chars();
    let mut lines = Vec::new();
    let mut raw = String::new();
    let mut last = None;
    let values = chars
        .iter()
        .map(|g| g.unicode_char().unwrap_or(char::REPLACEMENT_CHARACTER));
    for (i, ch) in values.chain(['\n']).enumerate() {
        if matches!(ch, '\r' | '\n') {
            if let Some(index) = last.take() {
                let bounds = chars.get(index).and_then(|g| g.tight_bounds());
                lines.push(PrintedLine {
                    text: raw.trim().into(),
                    last: bounds.unwrap_or(PdfRect::ZERO),
                });
            }
            raw.clear();
        } else {
            raw.push(ch);
            if !ch.is_whitespace() {
                last = Some(i);
            }
        }
    }
    lines
}

fn printed_row(
    groups: &[Group],
    lines: &[PrintedLine],
    rect: PdfRect,
    label: &str,
) -> Option<usize> {
    if label.is_empty()
        || label.len() > 16
        || !(label.bytes().all(|c| c.is_ascii_digit())
            || label.chars().all(|c| "IVXLCDMivxlcdm".contains(c)))
    {
        return None;
    }
    let mut hits = lines.iter().flat_map(|g| {
        g.text
            .split_whitespace()
            .filter(|&word| word == label)
            .map(move |_| g)
    });
    let line = hits.next()?;
    let prefix = line.text.strip_suffix(label)?;
    if hits.next().is_some()
        || !prefix.ends_with(char::is_whitespace)
        || !prefix.contains(char::is_alphabetic)
        || !valid_rect(line.last)
        || !line.last.is_inside(&rect)
    {
        return None;
    }
    // Match one complete native line to one block. Reflow may have removed
    // control characters in a word, discarded a margin or merged several rows.
    let source: String = line.text.chars().filter(|ch| !ch.is_control()).collect();
    let mut rows = groups.iter().enumerate().filter(|(_, g)| g.text == source);
    let (i, row) = rows.next()?;
    (rows.next().is_none() && row.marks.is_empty()).then_some(i)
}

fn table_start<'a>(
    groups: &'a [Group],
    continuation: Option<&str>,
) -> Option<(usize, Option<&'a str>)> {
    let heading = groups
        .iter()
        .take(3)
        .position(|g| matches!(compact(&g.text).as_str(), "contents" | "tableofcontents"));
    if let Some(i) = heading {
        let header = groups.get(i + 1).map(|g| g.text.as_str()).filter(|s| {
            s.len() <= 64
                && s.chars()
                    .all(|c| c.is_ascii_alphabetic() || c.is_whitespace())
                && matches!(
                    compact(s).as_str(),
                    "chapterpage" | "sectionpage" | "titlepage" | "page"
                )
        });
        Some((i + 1 + usize::from(header.is_some()), header))
    } else {
        let first = groups.first()?.text.as_str();
        (continuation == Some(first)).then_some((1, Some(first)))
    }
}

fn bookmark(entries: &[Opening], at: Point) -> Option<usize> {
    // outline() accepts a parent followed by its children on the same page.
    // A part can share its exact destination with its first chapter. Prefer
    // the chapter in that one case. Reject discarded siblings and other ties.
    if entries.iter().any(|e| e.point.is_none()) {
        return None;
    }
    let mut matches = entries.iter().filter(|e| e.point == Some(at));
    let first = matches.next()?;
    match matches.next() {
        None => Some(first.id),
        Some(child)
            if first.section.role.as_deref() == Some("part")
                && child.parent == Some(first.id)
                && matches.next().is_none() =>
        {
            Some(child.id)
        }
        _ => None,
    }
}

pub(super) struct Link {
    pub(super) target: usize,
    row: usize,
    label: String,
}

impl Link {
    pub(super) fn attach(&self, book: &mut BookBuilder) {
        let row = &mut book.body[self.row];
        let Some(text) = row["text"].as_str() else {
            return;
        };
        let Some(prefix) = text.strip_suffix(&self.label) else {
            return;
        };
        if let Ok(mut mark) = selector(text, prefix.len()..text.len()) {
            mark["role"] = "link".into();
            mark["to"] = json!(book.parent);
            row["marks"] = json!([mark]);
        }
    }
}

#[derive(Default)]
pub(super) struct Contents {
    continuation: Option<(usize, String)>,
    pending: HashMap<usize, Vec<Link>>,
    count: usize,
}

impl Contents {
    pub(super) fn collect(
        &mut self,
        page: &PdfPage<'_>,
        number: usize,
        first: usize,
        groups: &[Group],
        sections: &HashMap<usize, Vec<Opening>>,
    ) {
        if sections.is_empty()
            || self.count >= MAX_LINKS
            || groups.len() > 512
            || groups.iter().map(|g| g.text.len()).sum::<usize>() > MAX_PAGE_TEXT
        {
            return;
        }
        let continuation = self
            .continuation
            .as_ref()
            .filter(|(n, _)| *n == number)
            .map(|(_, s)| s.as_str());
        let Some((start, header)) = table_start(groups, continuation) else {
            return;
        };
        let mut candidates = Vec::new();
        for (i, link) in page.links().iter().enumerate() {
            if i == MAX_ANNOTATIONS {
                return;
            }
            let Some((dest, at)) = destination(&link) else {
                continue;
            };
            // The remaining outline contains only pages after this one.
            let Some(target) = sections
                .get(&dest)
                .and_then(|entries| bookmark(entries, at))
            else {
                continue;
            };
            let Ok(rect) = link.rect() else { continue };
            if !valid_rect(rect) {
                continue;
            }
            candidates.push((dest, target, rect));
            if candidates.len() > MAX_PAGE_LINKS {
                return;
            }
        }
        if candidates.is_empty() {
            return;
        }
        let Ok(text) = page.text() else { return };
        if !(1..=MAX_PAGE_TEXT as i32).contains(&text.len()) {
            return;
        }
        let lines = printed_lines(&text);
        let mut rows = HashMap::new();
        for (dest, target, rect) in candidates {
            let value = text.inside_rect(rect);
            let label = value.trim();
            let Some(row) = printed_row(&groups[start..], &lines, rect, label) else {
                continue;
            };
            let hit = Link {
                row: first + start + row,
                label: label.to_owned(),
                target,
            };
            rows.entry(row)
                .and_modify(|slot| *slot = None)
                .or_insert(Some((dest, hit)));
        }
        if rows.values().all(Option::is_none) || self.count + rows.len() > MAX_LINKS {
            return;
        }
        self.continuation = header.map(|s| (number + 1, s.into()));
        for (target, hit) in rows.into_values().flatten() {
            self.pending.entry(target).or_default().push(hit);
            self.count += 1;
        }
    }

    pub(super) fn targets(&mut self, number: usize, label: Option<&str>) -> Vec<Link> {
        self.pending
            .remove(&number)
            .into_iter()
            .flatten()
            .filter(|hit| Some(hit.label.as_str()) == label)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::Section;
    use nou::anchors::locate;

    fn opening(id: usize, parent: Option<usize>, y: f32) -> Opening {
        Opening {
            id,
            parent,
            section: Section::default(),
            point: Some([36., y]),
        }
    }

    fn row(s: &str) -> Group {
        Group::new("paragraph", s.into())
    }

    fn line(s: &str, y: f32) -> PrintedLine {
        PrintedLine {
            text: s.into(),
            last: PdfRect::new_from_values(y, 10., y + 8., 14.),
        }
    }

    const BOX: PdfRect = PdfRect::new_from_values(99., 9., 109., 15.);

    #[test]
    fn begin_after_the_heading_and_repeat_only_a_column_header() {
        let groups = [
            row("Preface . . 2"),
            row("Table of Contents"),
            row("Chapter Page"),
            row("One . . 5"),
        ];
        let (start, header) = table_start(&groups, None).unwrap();
        assert_eq!(start, 3);
        assert_eq!(
            printed_row(&groups[start..], &[line("Preface . . 2", 100.)], BOX, "2"),
            None
        );
        assert_eq!(table_start(&groups[2..], header), Some((1, header)));
        assert_eq!(table_start(&groups[3..], header), None);
        for text in ["Part One", "Chapter 2", "Page 2", "Preface . . ix", "1"] {
            let table = [row("Contents"), row(text), row("One . . 5")];
            let (start, header) = table_start(&table, None).unwrap();
            assert_eq!(start, 1);
            assert_eq!(header, None);
            assert_eq!(table_start(&table[1..], header), None);
        }
    }

    #[test]
    fn require_the_same_native_line_end_and_skip_merged_rows() {
        let visible = [row("One . . 1")];
        let lines = [line("Fig. 1.", 100.), line("One . . 1", 70.)];
        assert_eq!(printed_row(&visible, &lines, BOX, "1"), None);
        let lines = [line("Page 1", 100.), line("One . . 1", 70.)];
        assert_eq!(printed_row(&visible, &lines, BOX, "1"), None);
        let lines = [line("One . . 1", 100.), line("Two . . 2", 70.)];
        let merged = [row("One . . 1 Two . . 2")];
        assert_eq!(printed_row(&merged, &lines, BOX, "1"), None);
        assert_eq!(printed_row(&merged, &lines, lines[1].last, "2"), None);
        assert_eq!(printed_row(&visible, &lines, BOX, "1"), Some(0));
    }

    #[test]
    fn only_a_unique_page_token_at_the_end_of_a_row_is_eligible() {
        let find = |groups: &[Group], label: &str| {
            let lines: Vec<_> = groups.iter().map(|group| line(&group.text, 100.)).collect();
            printed_row(groups, &lines, BOX, label)
        };
        let groups = [
            row("Contents"),
            row("Prologue . . ix"),
            row("Door 11 . . 1"),
        ];
        assert_eq!(find(&groups, "ix"), Some(1));
        assert_eq!(find(&groups, "1"), Some(2));
        for label in ["", "IX", "11", "Prologue", "ix\n1", "Door 11 . . 1"] {
            assert_eq!(find(&groups, label), None);
        }
        for groups in [
            [row("Part 1"), row("Page 1")],
            [row("Contents"), row("Part 1 . . 1")],
            [row("Contents"), row("Scene . . 11")],
            [row("Contents"), row("1")],
        ] {
            assert_eq!(find(&groups, "1"), None);
        }
    }

    #[test]
    fn same_page_destinations_require_exact_coordinates_or_a_part_and_first_child() {
        let mut entries = [opening(4, None, 500.), opening(5, Some(4), 240.)];
        assert_eq!(bookmark(&entries, [36., 500.]), Some(4));
        assert_eq!(bookmark(&entries, [36., 240.]), Some(5));
        assert_eq!(bookmark(&entries, [36., 241.]), None);
        entries[1].point = entries[0].point;
        assert_eq!(bookmark(&entries, [36., 500.]), None);
        entries[0].section.role = Some("part".into());
        assert_eq!(bookmark(&entries, [36., 500.]), Some(5));
        entries[1].parent = None;
        assert_eq!(bookmark(&entries, [36., 500.]), None);
        entries[0].point = None;
        assert_eq!(bookmark(&entries, [36., 500.]), None);
    }

    #[test]
    fn follow_a_verified_forward_destination_without_rewriting_the_block() {
        let mut book = BookBuilder::default();
        book.section(None, "chapter", None);
        let text = "Room 11 . . . 1";
        book.block(Some(text), "paragraph", json!({"source":{"page":2}}));
        let to = book.section(None, "chapter", None);
        for label in [None, Some("2"), Some("1")] {
            let mut toc = Contents::default();
            toc.pending.insert(
                3,
                vec![Link {
                    row: 1,
                    label: "1".into(),
                    target: 9,
                }],
            );
            let matches = toc.targets(3, label);
            if label != Some("1") {
                assert!(matches.is_empty());
                continue;
            }
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0].target, 9);
            matches[0].attach(&mut book);
        }
        let block = &book.body[1];
        let mark = &block["marks"][0];
        assert_eq!(block["text"], text);
        assert_eq!(block["source"]["page"], 2);
        assert_eq!(mark["to"], to);
        assert_eq!(mark["quote"], "1");
        assert_eq!(locate(text, mark).unwrap(), text.len() - 1..text.len());
    }
}
