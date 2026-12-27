use nou::{
    Book, anchors,
    reading::{Request, Request::*, resolve_lines, run},
};
use serde_json::{Value, json};
use std::{io::Write, path::Path};
use unicode_segmentation::UnicodeSegmentation;

fn example(name: &str) -> Book {
    Book::text(&Path::new("examples").join(format!("{name}.nou"))).unwrap()
}

fn fixture(rows: &[Value]) -> Book {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let header = json!({"type":"edition","nou":"0.1","id":"e","work":"w","title":"T","lang":"en","credits":[]});
    let section = json!({"type":"section","id":"s","parent":"e","role":"chapter"});
    for row in [&header, &section].into_iter().chain(rows) {
        writeln!(file, "{row}").unwrap();
    }
    Book::text(file.path()).unwrap()
}

fn rows(book: &Book, request: Request<'_>) -> Vec<Value> {
    let budget = match &request {
        Read { budget, .. } | Around { budget, .. } => *budget,
        _ => usize::MAX,
    };
    let mut output = Vec::new();
    run(book, request, &mut output).unwrap();
    assert!(output.is_empty() || output.ends_with(b"\n"));
    std::str::from_utf8(&output)
        .unwrap()
        .split_terminator('\n')
        .map(|line| {
            assert!(line.len() <= budget, "{} bytes > {budget}", line.len());
            let parsed: Value = serde_json::from_str(line).unwrap();
            assert_eq!(
                line.len(),
                parsed.to_string().len(),
                "expected compact JSON"
            );
            parsed
        })
        .collect()
}

#[test]
fn outline_and_windows_preserve_reading_order_and_credits() {
    let book = example("tide-marks");
    let outline = rows(&book, Outline);
    assert_eq!(
        outline
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["tide-marks.1", "north", "print", "moon", "south"]
    );
    let north = rows(
        &book,
        Read {
            budget: 4096,
            section: Some("north"),
        },
    );
    assert_eq!(north.len(), 2);
    assert_eq!(north[0]["blocks"][1]["text"], "     One shoe on the shore.");
    assert_eq!(north[0]["path"][1]["credits"], outline[2]["credits"]);
    assert_eq!(north[1]["credits"], outline[0]["credits"]);
    assert_eq!(north[1]["path"][1]["credits"], outline[3]["credits"]);
    assert_eq!(north[1]["path"][1]["lang"], "zh");
    assert_eq!(north[1]["blocks"][1]["notes"][0]["lang"], "en");
    assert!(north[1]["blocks"][0]["notes"][0].get("type").is_none());
    let south = rows(
        &book,
        Read {
            budget: 4096,
            section: Some("south"),
        },
    );
    assert_eq!(
        south[0]["path"],
        json!([{"id":"south","role":"part","title":"South Beach"}])
    );
    assert_eq!(
        south[0]["blocks"][0],
        json!({"id":"log","text":"By dawn the sea had washed the date from every page."})
    );
    let context = &rows(&book, Get("m1"))[0];
    assert_eq!(context["edition"], outline[0]);
    assert_eq!(context["path"], json!([outline[1], outline[3]]));
    assert_eq!(context["notes"][0]["type"], "note");
    assert_eq!(context["notes"][0]["target"]["block"], "m1");
    assert_eq!(context["notes"].as_array().unwrap().len(), 1);
}

#[test]
fn neighborhoods_count_blocks_only_and_keep_each_sections_context() {
    let book = example("tide-marks");
    let around = |block, radius| {
        rows(
            &book,
            Around {
                block,
                radius,
                budget: 1024,
            },
        )
    };
    let frames = around("m1", 1);
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0]["path"][1]["id"], "print");
    assert_eq!(frames[0]["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(frames[0]["blocks"][0]["id"], "p2");
    assert_eq!(frames[1]["path"][1]["id"], "moon");
    assert_eq!(frames[1]["path"][1]["lang"], "zh");
    assert_eq!(frames[1]["blocks"][0]["id"], "m1");
    assert_eq!(frames[1]["blocks"][0]["notes"][0]["id"], "n1");
    assert_eq!(frames[1]["blocks"][1]["id"], "m2");
    let one = around("log", 0);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0]["blocks"][0]["id"], "log");
    let full = rows(
        &book,
        Read {
            budget: 1024,
            section: None,
        },
    );
    assert_eq!(around("m2", usize::MAX), full);
    for block in ["moon", "n1", "missing"] {
        assert!(
            run(
                &book,
                Around {
                    block,
                    radius: 1,
                    budget: 1024
                },
                std::io::sink()
            )
            .is_err()
        );
    }
}

#[test]
fn exact_fit_includes_comma_and_excludes_newline() {
    let book = example("tide-marks");
    let read = |budget| {
        rows(
            &book,
            Read {
                budget,
                section: Some("print"),
            },
        )
    };
    let full = read(4096);
    let bytes = full[0].to_string().len();
    assert_eq!(read(bytes), full);
    let split = read(bytes - 1);
    assert_eq!(split.len(), 2);
    assert_eq!(split[0]["blocks"][0], full[0]["blocks"][0]);
    assert_eq!(split[1]["blocks"][0], full[0]["blocks"][1]);
}

#[test]
fn oversized_blocks_preserve_graphemes_escapes_and_following_context() {
    let text = format!("origin {}", "👩🏽‍💻e\u{301}\r\n\"\\\t\0月".repeat(250));
    let book = fixture(&[
        json!({"type":"section","id":"c","role":"scene","parent":"s"}),
        json!({"type":"block","id":"b","parent":"c","role":"paragraph","text":text,
            "marks":[{"role":"strong","quote":"origin"}]}),
        json!({"type":"note","id":"n","role":"comment","target":{"block":"b","quote":"origin"},"text":"A note."}),
        json!({"type":"block","id":"a","parent":"c","role":"paragraph","text":"After."}),
        json!({"type":"block","id":"z","parent":"s","role":"paragraph","text":"Back."}),
    ]);
    let windows = rows(
        &book,
        Read {
            budget: 245,
            section: None,
        },
    );
    let count = windows.len() - 2;
    assert!(count >= 100);
    let mut joined = String::new();
    let mut boundaries = text.grapheme_indices(true).map(|(i, _)| i);
    for (i, frame) in windows[..count].iter().enumerate() {
        assert_eq!(frame["blocks"].as_array().unwrap().len(), 1);
        let part = &frame["blocks"][0];
        assert_eq!(part["part"], i + 1);
        assert_eq!(part["details"], true);
        assert!(part.get("marks").is_none() && part.get("notes").is_none());
        assert!(boundaries.any(|start| start == joined.len()));
        joined.push_str(part["text"].as_str().unwrap());
    }
    assert_eq!(joined, text);
    assert_eq!(windows[count]["blocks"][0]["id"], "a");
    assert_eq!(windows[count + 1]["path"].as_array().unwrap().len(), 1);
    assert_eq!(windows[count + 1]["blocks"][0]["id"], "z");
    let context = &rows(&book, Get("b"))[0];
    assert_eq!(context["block"]["marks"][0]["quote"], "origin");
    assert_eq!(context["notes"][0]["id"], "n");
}

#[test]
fn figure_alt_and_source_labels_are_readable_but_not_citable() {
    let mut book = example("fall");
    assert!(book.assets.is_empty());
    assert_eq!(rows(&book, Words("drop"))[0]["quote"], "FALL");
    assert!(rows(&book, Find("ledge")).is_empty());
    let alt = "灯🕯️".repeat(90);
    let figure = &mut book.records[2];
    figure.as_object_mut().unwrap().remove("text");
    figure["alt"] = json!(alt);
    figure["source"] = json!({"asset":"plate","page":1,"label":"ix"});
    assert!(rows(&book, Words("drop")).is_empty());
    let windows = rows(
        &book,
        Read {
            budget: 300,
            section: None,
        },
    );
    assert!(windows.len() > 1);
    let mut joined = String::new();
    for frame in windows {
        let b = &frame["blocks"][0];
        assert_eq!(b["page"], "ix");
        assert_eq!(b["asset"], "plate");
        assert!(b.get("source").is_none());
        joined.push_str(b["alt"].as_str().unwrap());
    }
    assert_eq!(joined, alt);
    assert_eq!(rows(&book, Get("drop"))[0]["block"]["source"]["page"], 1);

    let transcription = "FALL\n".repeat(100);
    book.records[2]["text"] = json!(transcription);
    let windows = rows(
        &book,
        Read {
            budget: 300,
            section: None,
        },
    );
    let mut words = String::new();
    let mut description = String::new();
    for (i, frame) in windows.iter().enumerate() {
        let b = &frame["blocks"][0];
        assert_eq!(b["part"], i + 1);
        match (b["text"].as_str(), b["alt"].as_str()) {
            (Some(text), None) => words.push_str(text),
            (None, Some(alt)) => description.push_str(alt),
            _ => panic!("a split figure must have one explicitly labeled field per part"),
        }
    }
    assert_eq!((words, description), (transcription, alt));
}

#[test]
fn words_and_repeated_matches_resolve_to_exact_spans() {
    let book = example("last-crossing");
    let words = rows(&book, Words("b2"));
    assert_eq!(
        words
            .iter()
            .map(|r| r["quote"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Stay", "Stay", "I", "can’t"]
    );
    assert!(rows(&book, Words("b4")).is_empty());
    assert_eq!(rows(&book, Find("Stay")), words[..2]);
    assert_eq!(rows(&book, Find("bell")).len(), 2); // Excludes the performance note.
    assert!(rows(&book, Find("stay")).is_empty());
    for (i, citation) in words.iter().enumerate() {
        let context = &rows(&book, Resolve(citation))[0];
        assert_eq!(context["citation"], *citation);
        assert_eq!(context["block"]["marks"][1]["name"], "Eli");
        let text = context["block"]["text"].as_str().unwrap();
        assert_eq!(
            anchors::locate(text, citation).unwrap().start,
            [0, 6, 12, 14][i]
        );
    }
    let text = "月月月月";
    let book = fixture(&[json!({"type":"block","id":"b","parent":"s","role":"line","text":text})]);
    let found = rows(&book, Find("月月"));
    assert_eq!(found.len(), 3);
    for (i, citation) in found.iter().enumerate() {
        assert_eq!(
            anchors::locate(text, citation).unwrap().start,
            i * "月".len()
        );
        assert_eq!(rows(&book, Resolve(citation))[0]["block"]["text"], text);
    }
}

#[test]
fn repeated_quotes_keep_whole_graphemes_at_context_boundaries() {
    for (text, field, context) in [
        ("👩🏽‍💻Stay. Stay.", "prefix", "👩🏽‍💻"),
        ("Stay👩🏽‍💻Stay", "suffix", "👩🏽‍💻"),
        ("a\u{301}12345Stay. Stay.", "prefix", "a\u{301}12345"),
    ] {
        let at = text.find("Stay").unwrap();
        let selected = at..at + 4;
        let citation = anchors::selector(text, selected.clone()).unwrap();
        assert_eq!(citation[field], context);
        assert_eq!(anchors::locate(text, &citation).unwrap(), selected);
    }
}

#[test]
fn streams_citations_in_input_order_and_stops_at_the_first_invalid_line() {
    let book = example("tide-marks");
    let first = rows(&book, Find("one up"));
    assert!(first.is_empty(), "translations are notes, not block text");
    let moon = &rows(&book, Find("月亮"))[0];
    let sand = &rows(&book, Find("sand"))[0];
    let input = format!("{moon}\r\n{sand}\r\n{moon}");
    let mut output = vec![];
    resolve_lines(&book, input.as_bytes(), &mut output).unwrap();
    let mut expected = vec![];
    for citation in [moon, sand, moon] {
        run(&book, Resolve(citation), &mut expected).unwrap();
    }
    assert_eq!(output, expected);
    let mut valid = vec![];
    run(&book, Resolve(moon), &mut valid).unwrap();
    for invalid in [
        "",
        "not JSON",
        r#"{"edition":"e","edition":"e"}"#,
        r#"{"edition":"other","block":"m1","quote":"月亮"}"#,
        r#"{"edition":"tide-marks.1","block":"m1","quote":"wrong"}"#,
        r#"{"edition":"tide-marks.1","block":"moon","quote":"月亮"}"#,
    ] {
        let input = format!("{moon}\n{invalid}\n{sand}\n");
        output.clear();
        let err = resolve_lines(&book, input.as_bytes(), &mut output).unwrap_err();
        assert!(err.to_string().contains("citation line 2"));
        assert_eq!(output, valid);
    }
    assert!(resolve_lines(&book, &b""[..], std::io::sink()).is_ok());
    assert!(resolve_lines(&book, input.as_bytes(), &mut [0u8; 1][..]).is_err());
}

#[test]
fn rejects_bad_lookups_citations_and_insufficient_budgets() {
    let book = example("last-crossing");
    let ambiguous = json!({"edition":"last-crossing.en.1","block":"b2","quote":"Stay"});
    for request in [
        Find(""),
        Get("n1"),
        Words("missing"),
        Resolve(&ambiguous),
        Read {
            budget: 1,
            section: None,
        },
        Read {
            budget: 4096,
            section: Some("b1"),
        },
    ] {
        assert!(run(&book, request, std::io::sink()).is_err());
    }
    for (field, value) in [
        ("prefix", "wrong"),
        ("edition", "other"),
        ("block", "b3"),
        ("quote", ""),
        ("offset", "0"),
    ] {
        let mut citation = rows(&book, Find("Stay"))[1].clone();
        citation[field] = json!(value);
        assert!(run(&book, Resolve(&citation), std::io::sink()).is_err());
    }
    let single = format!("a{}", "\u{301}".repeat(1024));
    let book =
        fixture(&[json!({"type":"block","id":"b","parent":"s","role":"line","text":single})]);
    let mut out = Vec::new();
    let error = run(
        &book,
        Read {
            budget: 1024,
            section: None,
        },
        &mut out,
    )
    .unwrap_err();
    assert!(error.to_string().contains("grapheme"));
    assert!(out.is_empty());
    assert!(run(&book, Outline, &mut [0u8; 1][..]).is_err());
}

#[cfg(feature = "import")]
#[test]
fn cli_reads_sections_and_resolves_search_hits_from_stdin_or_file() {
    use std::process::{Command, Stdio};
    let nou = |args: &[&str], stdin: Option<&Value>| -> Vec<Value> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nou"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(value) = stdin {
            serde_json::to_writer(child.stdin.take().unwrap(), value).unwrap();
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    let tide = "examples/tide-marks.nou";
    let frames = nou(
        &["read", tide, "--section", "moon", "--bytes", "4096"],
        None,
    );
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["blocks"][0]["id"], "m1");
    assert_eq!(nou(&["outline", tide], None).len(), 5);
    let file = "examples/last-crossing.nou";
    let hits = nou(&["find", file, "Stay"], None);
    assert_eq!(hits, nou(&["words", file, "b2"], None)[..2]);
    let context = nou(&["resolve", file], Some(&hits[1]));
    assert_eq!(context[0]["citation"], hits[1]);
    assert_eq!(
        context[0]["block"],
        nou(&["get", file, "b2"], None)[0]["block"]
    );
    let mut source = tempfile::NamedTempFile::new().unwrap();
    writeln!(source, "{}", hits[1]).unwrap();
    assert_eq!(
        nou(&["resolve", file, source.path().to_str().unwrap()], None),
        context
    );
    writeln!(source, "{}", hits[0]).unwrap();
    let from_file = nou(
        &["resolve", file, "--jsonl", source.path().to_str().unwrap()],
        None,
    );
    assert_eq!(from_file[0], context[0]);
    assert_eq!(from_file[1]["citation"], hits[0]);
    assert_eq!(nou(&["resolve", file, "--jsonl"], Some(&hits[1])), context);
    let local = nou(&["read", file, "--around", "b2", "--radius", "0"], None);
    assert_eq!(local[0]["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(local[0]["blocks"][0]["id"], "b2");
    for args in [
        vec!["read", file, "--radius", "0"],
        vec!["read", file, "--around", "b2", "--section", "landing"],
        vec!["resolve", file, source.path().to_str().unwrap()],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_nou"))
            .args(&args)
            .output()
            .unwrap();
        assert!(!output.status.success(), "accepted {args:?}");
        assert!(output.stdout.is_empty());
    }
}
