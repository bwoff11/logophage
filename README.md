# Logophage

[![Format](https://img.shields.io/badge/Noumenon-0.1_draft-23584e?style=flat-square)](format/README.md)
[![License](https://img.shields.io/badge/license-MIT-494f55?style=flat-square)](LICENSE)

Logophage is a local ebook reader written in Rust. It reads one format, **Noumenon** (`.nou`).

Convert once. Preserve reading order, authorship, and exact text. Give a human reader and a local model the same edition to cite.

## Read

Put `.nou` files in `books/`. Double-click **Logophage.cmd** on Windows or run **./logophage** on Linux. The launcher uses `bin/` and builds from source with Rust 1.87+ if needed. Books stay outside version control.

Click **Logophage** to return to the library. Filter the shelf or right-click a book to inspect its edition. **Ctrl+F** searches locally. **Search Google** sends the selected phrase to the browser chosen in **Aa**.

## Convert

From a source checkout with Rust installed, run

```sh
cargo run --release -p nou -- convert books/work.epub -o books/work.nou
cargo run --release -p nou -- check books/work.nou
```

The [conversion skill](.agents/skills/convert-to-nou/SKILL.md) covers EPUB, HTML, text and [PDF](format/PDF.md). PDF import needs PDFium. Check the review report before trusting a transcription.

## Cite

A citation names an edition, a block, and an exact quote. Add context until it matches once.

```json
{"edition":"last-crossing.en.1","block":"b2","quote":"Stay","prefix":"Stay. "}
```

[Format](format/README.md) · [Example](format/examples/last-crossing.nou) · [Client](client/) · [MIT](LICENSE)
