# Logophage

[![Format](https://img.shields.io/badge/Noumenon-0.1_draft-23584e?style=flat-square)](format/README.md)
[![License](https://img.shields.io/badge/license-MIT-494f55?style=flat-square)](LICENSE)

A local ebook reader written in Rust. One format. **Noumenon** (`.nou`).

Convert once. Keep reading order, attribution and media in one file. Give the reader and a local model the same text to cite.

## Read

Double-click **Logophage.cmd** on Windows. Run **./logophage** on Linux. The launcher uses `bin/` or builds both binaries with Rust 1.87+.

Drop books into the window or press **Ctrl+O**. Import EPUB, FB2, PDF, HTML, text or an existing edition. Originals stay untouched. Editions live in `books/`, outside Git.

Choose **Scroll**, **Page** or **Spread** under **Aa**. Search the whole shelf, compare a transcript with the print, or select a passage to highlight and cite.

[PDF import](format/PDF.md) needs PDFium. Check the conversion report before trusting a transcription.

## Cite

An edition, a block and an exact quote. Add context until the quote matches once.

```json
{"edition":"last-crossing.en.1","block":"b2","quote":"Stay","prefix":"Stay. "}
```

Paste it into **Open citation**, or resolve a stream of matches locally.

```sh
nou find format/examples/last-crossing.nou "Stay" | nou resolve format/examples/last-crossing.nou --jsonl
```

[Reader](client/) · [Format](format/README.md) · [Conversion skill](.agents/skills/convert-to-nou/SKILL.md) · [MIT](LICENSE)
