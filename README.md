# Logophage

[![Release](https://img.shields.io/badge/Logophage-1.0.0-5b47d6?style=flat-square)](https://github.com/bwoff11/logophage/releases/tag/v1.0.0)
[![Format](https://img.shields.io/badge/Noumenon-0.1_draft-23584e?style=flat-square)](format/README.md)
[![License](https://img.shields.io/badge/license-MIT-494f55?style=flat-square)](LICENSE)

A local ebook reader written in Rust. One format. **Noumenon** (`.nou`).

Convert once. Keep reading order, attribution and media in one file. Give the reader and a local model the same text to cite.

## Read

[Windows](https://github.com/bwoff11/logophage/releases/download/v1.0.0/Logophage-1.0.0-windows-x64.msi) · [Debian / Ubuntu](https://github.com/bwoff11/logophage/releases/download/v1.0.0/logophage_1.0.0-1_amd64.deb) · [Fedora](https://github.com/bwoff11/logophage/releases/download/v1.0.0/logophage-1.0.0-1.x86_64.rpm) · [AppImage](https://github.com/bwoff11/logophage/releases/download/v1.0.0/Logophage-1.0.0-x86_64.AppImage) · [Portable builds and checksums](https://github.com/bwoff11/logophage/releases/tag/v1.0.0)

Install an x64 build and open **Logophage**. Windows uses WebView2. Linux opens the reader in your browser. [Running from source](client/#from-source) requires Rust 1.87+.

Drop books into the window or press **Ctrl+O**. Import EPUB, FB2, PDF, HTML, text or an existing edition. Originals stay untouched. [Library location](client/#library-location) depends on the build.

Choose **Scroll**, **Page** or **Spread** under **Aa**. Search the whole shelf, compare a transcript with the print, or select a passage to highlight and cite.

Downloads include PDFium for [PDF import](format/PDF.md). Check the conversion report before trusting a transcription.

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
