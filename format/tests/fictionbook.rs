#![cfg(feature = "import")]

use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use nou::{Book, anchors};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn convert(dir: &Path, name: &str, bytes: impl AsRef<[u8]>) -> Result<Output> {
    let input = dir.join(name);
    fs::write(&input, bytes)?;
    Ok(Command::new(env!("CARGO_BIN_EXE_nou"))
        .arg("convert")
        .arg(input)
        .arg("-o")
        .arg(dir.join("book.nou"))
        .output()?)
}

fn edition(dir: &Path, bytes: impl AsRef<[u8]>) -> Result<Book> {
    let output = convert(dir, "book.FB2", bytes)?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Book::open(&dir.join("book.nou"))
}

fn plate() -> Result<String> {
    let data: Value =
        serde_json::from_str(include_str!("../examples/fall.nou").lines().last().unwrap())?;
    Ok(data["base64"].as_str().unwrap().to_owned())
}

#[test]
fn structured_book_keeps_exact_notes_verse_and_shared_art() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let png = plate()?;
    let xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
    <FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
      <description>
        <title-info>
          <author><first-name>Vera</first-name><middle-name>I.</middle-name><last-name>Vale</last-name><email>private@example.org</email></author>
          <book-title>Wind &amp; Moon</book-title>
          <annotation><p>A journey.</p></annotation>
          <coverpage><image l:href="#cover.png"/></coverpage>
          <lang>en</lang><translator><nickname>Луна</nickname></translator>
        </title-info>
        <document-info><author><nickname>Digitizer</nickname></author></document-info>
      </description>
      <body><title><p>Wind &amp; Moon</p></title>
        <section id="one"><title><p>One</p><p>At sea</p></title>
          <p>Stay.<a type="note" l:href="#прим"><sup>1</sup></a> <emphasis>Stay.</emphasis><a type="note" l:href="#прим">1</a></p>
          <p>Next <a l:href="#ночь">Night</a>.</p>
          <section id="ночь" xml:lang="ru"><title><p>Night</p></title>
            <poem><title><p>Moon</p></title><stanza><v>  Синяя <strong>ночь</strong></v><v>Луна.</v></stanza>
              <stanza><v>Море.</v></stanza><text-author>V. V.</text-author></poem>
            <image l:href="#cover.png" alt="The &quot;moon&quot; &amp; sea"/>
          </section>
          <cite><p>Home again.</p></cite>
        </section>
      </body>
      <body name="notes"><title><p>Notes</p></title>
        <section id="прим" xml:lang="fr"><p>Reste.</p><p>Encore.</p></section>
      </body>
      <binary id="cover.png" content-type="image/png"> {}
       {} </binary><binary id="unused" content-type="image/png">invalid</binary>
    </FictionBook>"##,
        &png[..28],
        &png[28..]
    );
    let book = edition(dir.path(), xml)?;
    let rows = &book.records;
    let header = &rows[0];
    assert_eq!(header["title"], "Wind & Moon");
    assert_eq!(header["lang"], "en");
    assert_eq!(
        header["credits"],
        json!([
            {"role":"author","name":"Vera I. Vale"}, {"role":"translator","name":"Луна"}
        ])
    );
    assert_eq!(book.assets.len(), 1);
    let figure = rows.iter().find(|r| r["role"] == "figure").unwrap();
    assert_eq!(figure["asset"], header["cover"]);
    assert_eq!(figure["alt"], "The \"moon\" & sea");
    assert_eq!(
        book.image(header["cover"].as_str().unwrap())?.0,
        STANDARD.decode(png)?
    );
    let title = |s: &str| rows.iter().find(|r| r["title"] == s).unwrap();
    let text = |s: &str| rows.iter().find(|r| r["text"] == s).unwrap();
    let chapter = title("One\nAt sea");
    assert_eq!(chapter["role"], "chapter");
    assert_eq!(title("Night")["parent"], chapter["id"]);
    assert_eq!(title("Moon")["parent"], title("Night")["id"]);
    assert_eq!(text("Next Night.")["marks"][0]["to"], title("Night")["id"]);
    assert_eq!(text("Home again.")["parent"], chapter["id"]);
    assert_eq!(text("Home again.")["role"], "quotation");
    assert_eq!(text("  Синяя ночь")["lang"], "ru");
    assert_eq!(text("  Синяя ночь")["marks"][0]["quote"], "ночь");
    assert_eq!(text("Луна.")["role"], "line");
    assert_ne!(text("Луна.")["parent"], text("Море.")["parent"]);
    let sentence = "Stay.1 Stay.1";
    let at = rows.iter().position(|r| r["text"] == sentence).unwrap();
    assert_eq!(rows[at]["marks"][0]["role"], "superscript");
    assert_eq!(anchors::locate(sentence, &rows[at]["marks"][1])?, 7..12);
    for (i, range) in [(at + 1, 5..6), (at + 2, 12..13)] {
        assert_eq!(rows[i]["role"], "footnote");
        assert_eq!(rows[i]["lang"], "fr");
        assert_eq!(rows[i]["text"], "Reste.\nEncore.");
        assert_eq!(rows[i]["target"]["block"], rows[at]["id"]);
        assert_eq!(anchors::locate(sentence, &rows[i]["target"])?, range);
    }
    assert!(
        !rows
            .iter()
            .any(|r| r["text"] == "Notes" || r["text"] == "Reste.")
    );
    let report = fs::read_to_string(dir.path().join("book.nou.review.json"))?;
    assert_eq!(serde_json::from_str::<Value>(&report)?["review"], json!([]));
    Ok(())
}

#[test]
fn comments_preserve_numbered_titles_and_keep_illustrations_navigable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let xml = format!(
        r##"<FictionBook xml:lang="fr">
          <body><section>
            <title><p>Le jour</p></title>
            <p>Voir <a type="note" href="#c1">1</a> et <a href="#c2">planche</a>.</p>
            <table><tr><th>Jour</th><th>Mesure</th></tr><tr><td>1</td><td>m<sup>2</sup></td></tr></table>
          </section></body>
          <body name="comments"><title><p>Commentaires</p></title>
            <section id="c1"><title><p>1</p></title><p>Note.</p></section>
            <section id="c2"><p>La planche.</p><image href="#image" title="Lune"/></section>
            <section id="c3"><p>Autre commentaire.</p></section>
          </body>
          <binary id="image" content-type="image/png">{}</binary>
        </FictionBook>"##,
        plate()?
    );
    let book = edition(dir.path(), xml)?;
    let rows = &book.records;
    let text = |s: &str| rows.iter().find(|r| r["text"] == s).unwrap();
    assert_eq!(rows[0]["lang"], "fr");
    assert_eq!(text("1\nNote.")["role"], "endnote");
    let linked = &text("Voir 1 et planche.")["marks"][0];
    assert_eq!(linked["quote"], "planche");
    assert_eq!(linked["to"], text("La planche.")["parent"]);
    assert_eq!(
        rows.iter().find(|r| r["alt"] == "Lune").unwrap()["parent"],
        linked["to"]
    );
    let comments = rows.iter().find(|r| r["title"] == "Commentaires").unwrap();
    assert_eq!(text("Autre commentaire.")["parent"], comments["id"]);
    let table = text("Jour\tMesure\n1\tm2");
    assert_eq!(table["role"], "code");
    assert!(
        table["marks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["role"] == "superscript" && m["quote"] == "2")
    );
    Ok(())
}

#[test]
fn unsafe_links_and_markup_cannot_import_sibling_files_or_invent_notes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("private.png"), STANDARD.decode(plate()?)?)?;
    let xml = r##"<?xml version="1.0" encoding="UTF-16"?>
    <FictionBook xmlns:xlink="http://www.w3.org/1999/xlink">
       <stylesheet>private-style</stylesheet>
       <body><section>
         <p><![CDATA[<img src="private.png">]]></p>
         <p><a xlink:href="https://example.org/?key=private-token">Web</a> and <a type="note" href="#n">1</a></p>
         <image xlink:href="private.png" alt="Local alt"/>
         <image href="#bad" alt="Damaged alt"/>
         <p><strikethrough>Old</strikethrough></p>
         <script>private-script</script>
       </section></body>
       <body name="notes"><section id="n"><p>First</p></section><section id="n"><p>Second</p></section></body>
       <binary id="bad">!broken!</binary>
    </FictionBook>"##;
    let input = std::iter::once(0xfeff)
        .chain(xml.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let book = edition(dir.path(), input)?;
    assert!(book.assets.is_empty());
    let rows = &book.records;
    assert!(!rows.iter().any(|r| r["type"] == "note"));
    for text in [
        "<img src=\"private.png\">",
        "Web and 1",
        "Local alt",
        "Damaged alt",
        "Old",
        "First",
        "Second",
    ] {
        assert!(rows.iter().any(|r| r["text"] == text), "{text}");
    }
    let report = fs::read_to_string(dir.path().join("book.nou.review.json"))?;
    assert!(report.contains("Duplicate XML ID"));
    assert!(report.contains("Invalid Base64"));
    assert!(report.contains("external image"));
    assert!(report.contains("external hyperlink"));
    assert!(!report.contains("private-") && !serde_json::to_string(rows)?.contains("private-"));
    Ok(())
}

#[test]
fn unsuitable_inputs_leave_no_partial_edition() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let deep = format!(
        "<FictionBook><body>{}x{}</body></FictionBook>",
        "<section>".repeat(70),
        "</section>".repeat(70)
    );
    let long_lang = format!(
        r#"<FictionBook><body xml:lang="{}"><p>Text</p></body></FictionBook>"#,
        "en-".repeat(100)
    );
    for (filename, input, reason) in [
        ("book.fb2.zip", "PK", "extract"),
        ("book.fb2", "PK\x03\x04", "extract"),
        (
            "book.fb2",
            "<?xml version='1.0' encoding='windows-1251'?><FictionBook/>",
            "UTF-8",
        ),
        (
            "book.fb2",
            "<!DOCTYPE x [<!ENTITY e 'x'>]><FictionBook><body>&e;</body></FictionBook>",
            "invalid FictionBook XML",
        ),
        (
            "book.fb2",
            "<html><body>Other</body></html>",
            "expected a FictionBook",
        ),
        ("book.fb2", deep.as_str(), "nesting"),
        ("book.fb2", long_lang.as_str(), "language tag too long"),
    ] {
        let output = convert(dir.path(), filename, input)?;
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(reason), "{stderr}");
        assert!(!dir.path().join("book.nou").exists());
        assert!(!dir.path().join("book.nou.review.json").exists());
    }
    Ok(())
}
