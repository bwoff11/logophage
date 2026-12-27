use nou::{
    Book, json,
    reading::{self, Request},
};
use serde_json::{Value, json as object};
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

const CONTENTS: &str = include_str!("../examples/contents.nou");
const PLATE: &str = include_str!("../examples/fall.nou");

fn fixture(text: &str) -> NamedTempFile {
    let mut f = NamedTempFile::new().unwrap();
    f.write_all(text.as_bytes()).unwrap();
    f
}

fn invalid(text: &str, expected: &str) {
    let input = fixture(text);
    let err = Book::open(input.path())
        .err()
        .expect("invalid document accepted");
    let diagnostic = format!("{err:#}");
    assert!(
        diagnostic.contains(expected),
        "{diagnostic:?} did not contain {expected:?}"
    );
}

#[test]
fn shipped_examples_have_valid_headers_and_complete_bodies() {
    for entry in fs::read_dir("examples").unwrap() {
        let path = entry.unwrap().path();
        let book = Book::open(&path).unwrap();
        assert_eq!(Book::header(&path).unwrap(), book.records[0]);
        assert_eq!(Book::text(&path).unwrap().records, book.records);
        for id in book.assets.keys() {
            assert_eq!(Book::preview(&path, id).unwrap(), book.image(id).unwrap());
        }
    }
    for file in ["record.schema.json", "citation.schema.json"] {
        let schema = fs::read_to_string(Path::new("schema").join(file)).unwrap();
        assert!(serde_json::from_str::<Value>(&schema).unwrap().is_object());
    }
}

#[test]
fn rejects_ambiguous_json_and_unknown_format_versions() {
    for record in [
        r#"{"quote":"first","quote":"second"}"#,
        r#"{"marks":[{"quote":"on","\u0071uote":"off"}]}"#,
        r#"{"text":null}"#,
        r#"{"width":1.2}"#,
        r#"{"id":"a"} {"id":"b"}"#,
    ] {
        assert!(json::parse(record).is_err(), "{record}");
    }
    invalid(
        &CONTENTS.replace(r#""nou":"0.1""#, r#""nou":"1.0""#),
        "edition header",
    );
    invalid(
        &CONTENTS.replace(r#""id":"entry""#, r#""id":"entry","id":"entry""#),
        "duplicate key",
    );
    invalid(
        &CONTENTS.replace(
            r#""work":"crossing""#,
            r#""work":"crossing","style":"bold""#,
        ),
        "unexpected key style",
    );
    invalid(&CONTENTS.replacen('\n', "\n\n", 1), "line 2");
    let crlf = fixture(&CONTENTS.replace('\n', "\r\n"));
    assert!(Book::open(crlf.path()).is_ok());
}

#[test]
fn links_resolve_forward_to_sections_only_and_cannot_overlap() {
    let doc = fixture(CONTENTS);
    let book = Book::open(doc.path()).unwrap();
    let mut result = Vec::new();
    reading::run(
        &book,
        Request::Read {
            section: Some("contents"),
            budget: 2048,
        },
        &mut result,
    )
    .unwrap();
    let window: Value = serde_json::from_slice(&result).unwrap();
    assert_eq!(window["blocks"][0]["marks"][0]["to"], "s1");
    for dest in ["missing", "b1", "crossing.en.2"] {
        invalid(
            &CONTENTS.replace(r#""to":"s1""#, &format!(r#""to":"{dest}""#)),
            "must identify a section",
        );
    }
    invalid(
        &CONTENTS.replace(r#""to":"s1""#, r#""to":"https://example.com""#),
        "invalid to",
    );
    invalid(
        &CONTENTS.replace(
            r#""to":"s1"}"#,
            r#""to":"s1"},{"role":"link","to":"s2","quote":"Landing"}"#,
        ),
        "overlapping links",
    );
    invalid(
        &CONTENTS.replace(r#""quote":"The Landing""#, r#""quote":"Missing""#),
        "not found",
    );
}

#[test]
fn ids_section_order_start_and_notes_have_unambiguous_targets() {
    invalid(
        &CONTENTS.replace(r#""id":"entry2""#, r#""id":"entry""#),
        "duplicate id",
    );
    invalid(
        &CONTENTS.replace(r#""parent":"s2""#, r#""parent":"s1""#),
        "empty section",
    );
    invalid(
        &CONTENTS.replace(r#""parent":"contents""#, r#""parent":"closed""#),
        "empty section",
    );
    invalid(
        &CONTENTS.replacen(r#""lang":"en""#, r#""lang":"en","start":"s1""#, 1),
        "start must identify a block",
    );
    let note = object!({"type":"note","id":"n","role":"comment","text":"note","target":{"block":"b1","quote":"Stay"}});
    invalid(
        &format!("{}\n{note}\n", CONTENTS.trim_end()),
        "note must follow its block",
    );
    let start = CONTENTS
        .split(r#"{"type":"section","id":"s2""#)
        .next()
        .unwrap();
    invalid(&format!("{start}{note}\n"), "ambiguous quote");
}

#[test]
fn page_status_survives_a_compact_read_and_must_agree_across_blocks() {
    let mut lines: Vec<Value> = PLATE
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    lines[2]["source"] = object!({"page":1,"label":"iv","asset":"plate","status":"uncertain"});
    let render = |rows: &[Value]| {
        rows.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let doc = fixture(&render(&lines));
    let mut output = vec![];
    reading::run(
        &Book::text(doc.path()).unwrap(),
        Request::Read {
            section: None,
            budget: 800,
        },
        &mut output,
    )
    .unwrap();
    let data: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(data["blocks"][0]["status"], "uncertain");
    assert_eq!(data["blocks"][0]["page"], "iv");
    let mut next = lines[2].clone();
    next["id"] = "again".into();
    next["source"]["status"] = "reviewed".into();
    lines.insert(3, next);
    invalid(&render(&lines), "inconsistent page");
    lines[2]["source"]["status"] = "invented".into();
    invalid(&render(&lines), "unknown transcription status");
}

#[test]
fn asset_checks_reject_missing_or_invalid_payloads_while_read_skips_the_appendix() {
    let text = PLATE.lines().take(3).collect::<Vec<_>>().join("\n");
    invalid(&text, "missing asset");
    let meta = PLATE.lines().take(4).collect::<Vec<_>>().join("\n");
    invalid(&meta, "missing image chunk");
    let doc = fixture(&format!(
        "{meta}\n{{\"type\":\"data\",\"base64\":\"AAAA\"}}\n"
    ));
    assert!(Book::text(doc.path()).unwrap().assets.is_empty());
    assert!(Book::open(doc.path()).unwrap().image("plate").is_err());
    assert!(Book::preview(doc.path(), "plate").is_err());
    invalid(
        &PLATE.replace(r#""width":600"#, r#""width":999999"#),
        "megapixels",
    );
    invalid(
        &PLATE.replace(r#""size":"full""#, r#""size":"auto""#),
        "figure size",
    );
    let next = object!({"type":"section","id":"late","parent":"fall.en.1","role":"chapter"});
    invalid(
        &format!("{}\n{next}", PLATE.trim_end()),
        "text after image appendix",
    );
}

#[test]
fn bounded_input_applies_to_shelf_preview_text_and_full_import() {
    let header = format!("{}{}", " ".repeat(256 * 1024), PLATE);
    let file = fixture(&header);
    assert!(Book::header(file.path()).is_err());
    assert!(Book::preview(file.path(), "plate").is_err());
    assert!(Book::text(file.path()).is_err());
    invalid(&header, "header exceeds");

    let long = PLATE.replacen('\n', &format!("\n{}", " ".repeat(8 * 1024 * 1024)), 1);
    let file = fixture(&long);
    assert!(Book::header(file.path()).is_ok());
    assert!(Book::preview(file.path(), "plate").is_err());
    assert!(Book::text(file.path()).is_err());
    invalid(&long, "record exceeds");

    let giant = PLATE.replace(r#""bytes":5454"#, r#""bytes":18446744073709551615"#);
    invalid(&giant, "exceeds 512 MiB");
    assert!(Book::preview(fixture(&giant).path(), "plate").is_err());
    let chunk = PLATE.replace(
        r#""base64":""#,
        &format!(r#""base64":"{}"#, "A".repeat(66000)),
    );
    invalid(&chunk, "image chunk");
    assert!(Book::preview(fixture(&chunk).path(), "plate").is_err());
}

#[test]
fn a_plate_without_a_transcript_is_readable_but_cannot_have_text_anchors() {
    let silent = PLATE.replace(r#""text":"FALL","#, "");
    let file = fixture(&silent);
    let book = Book::open(file.path()).unwrap();
    assert_eq!(book.counts["blocks"], 1);
    assert!(book.records[2].get("text").is_none());
    assert_eq!(book.image("plate").unwrap().0.len(), 5454);
    assert_eq!(
        book.image("plate").unwrap(),
        Book::preview(file.path(), "plate").unwrap()
    );
    let mut out = vec![];
    reading::run(&book, Request::Words("drop"), &mut out).unwrap();
    assert!(out.is_empty());
    let assumed = object!({"edition":"fall.en.1","block":"drop","quote":"FALL"});
    assert!(reading::run(&book, Request::Resolve(&assumed), &mut out).is_err());
    for (extra, error) in [
        (r#""text":"""#, "invalid text"),
        (r#""speaker":"A""#, "speaker requires text"),
        (r#""marks":[{"role":"strong","quote":"FALL"}]"#, "not found"),
    ] {
        invalid(
            &silent.replace(r#""alt":"#, &format!(r#"{extra},"alt":"#)),
            error,
        );
    }
}
