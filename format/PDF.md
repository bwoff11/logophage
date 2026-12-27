# PDF import

Every physical page gets an embedded image, including blank leaves. Text blocks retain the page number, printed label and image reference. Choose **Scan** to inspect the print. The embedded image is a rendering. Keep the original PDF.

## Build and run

Build the converter with `cargo build --release --locked -p nou`. The examples use `nou` for that binary. PDF import loads a compatible PDFium shared library at runtime. Both the app and the CLI check `NOU_PDFIUM` first. Otherwise the converter checks for `pdfium.dll` (Windows) or `libpdfium.so` (Linux) beside its executable, then tries the system library. Reading and checking a converted edition require neither PDFium nor OCR.

```sh
nou convert "books/source.pdf" -o ".work/first.nou" --lang en
nou check ".work/first.nou"
nou outline ".work/first.nou"
```

Inspect `first.nou.review.json`. Each page reports the extraction engine, character counts, removed margins, and first and last blocks. Compare sample passages against the PDF, especially columns, hyphenated words, footnotes, running heads and mathematics. A count of every page proves coverage. It says nothing about spelling or reading order.

## Printed contents

Automatic import can retain native links below **Contents** or **Table of Contents**. A continuation page must repeat a recognized column header such as **Chapter Page**. Only the trailing printed number becomes a link. The original wording, dotted leaders and scan stay intact.

The annotation must cover a unique decimal or Roman page label at the end of a source line and point to a later page with the same label and matching bookmark coordinates. The source line must correspond to one complete block. Rows merged during reflow, external actions and ambiguous targets remain plain text. Imports with `--ocr` or `--profile` skip this step. Use a reviewed `contents` mapping for exceptions.

## Local OCR

In **Add books**, expand **Book details** for a PDF and select **Run local OCR on this PDF**. Install Tesseract and the language data first. The desktop reader looks in `Program Files\Tesseract-OCR` on Windows and `/usr/bin` or `/usr/local/bin` on Linux. Set `NOU_TESSERACT` to the full path of `tesseract.exe` or `tesseract` before starting Logophage to use another installation.

The CLI accepts an executable name on your path or a complete path.

```sh
nou convert "books/source.pdf" --ocr tesseract -o ".work/ocr.nou"
```

Set `NOU_OCR_LANG` to the installed language code, such as `eng` (default) or `fra+eng`. The importer compares OCR confidence and coverage with the embedded text, page by page. A page without defensible text remains an image. OCR stops if Tesseract takes more than two minutes on one page. Cancelling or failing a conversion leaves the source intact and publishes no partial edition.

The CLI also accepts a cache directory with `--ocr`. A cache contains `source.json` with `source` (lowercase SHA-256 of the PDF) and `pages` (physical page count). Each `1.json`, `2.json` and subsequent file describes a single page. Coordinates are PDF points measured from the top left. Confidence ranges from 0 to 100.

```json
{"page":1,"confidence":94,"lines":[{"text":"The Crossing","box":[42,70,198,89],"first":true}]}
```

## Reviewed profile

Corrections belong to one exact source. Compute the digest with `sha256sum books/source.pdf` on Linux or `(Get-FileHash -LiteralPath books/source.pdf -Algorithm SHA256).Hash.ToLowerInvariant()` in PowerShell. Replace the placeholder below. Page numbers are **one-based physical positions**. Ranges include both ends.

```json
{
  "source": "<lowercase SHA-256>",
  "title": "The Crossing",
  "lang": "en",
  "credits": [{"role":"author","name":"A. Example"}],
  "cover": 1,
  "start": 3,
  "sections": {
    "1": {"role":"front-matter","title":"Front matter"},
    "2": {"role":"contents","title":"Contents"},
    "3": {"role":"chapter","title":"The Landing"},
    "6": {"role":"poem","title":"Steps"}
  },
  "contents": {"2":["s3",{"to":"s4","text":"Steps (a poem)"}]},
  "single_column": [[3, 5]],
  "literal": [[6, 6]],
  "plates": [[6, 6, "The lines of the poem trace a descending staircase."]],
  "replace": {
    "3": [
      {"role":"heading","text":"The Landing"},
      {"role":"paragraph","text":"A bell in the fog.","marks":[{"role":"emphasis","quote":"bell"}]}
    ]
  }
}
```

- `sections` adds or replaces entries in the PDF outline. An entry can declare `title`, `role`, `credits`, `lang` and `parent` (an open section ID from the outline).
- `contents` reconstructs a printed table from verified section IDs. First apply the section overrides and run `nou outline`. Then list the destinations in printed order for each physical contents page. An ID uses the section title. Supply `to` and `text` to preserve different printed wording. Do not also declare that page a plate or replacement. The scan remains available.
- `single_column` reorders fragments by vertical position and joins fragments on a shared baseline. Use only after checking the layout.
- `literal` retains extracted line breaks. `plates` displays the full image with an optional, searchable transcript. Prefer plates when position carries meaning.
- `monochrome` accepts ranges like `[[3,5]]`. It opts into compact rendering for suitable text pages. Check fine lines, shading and color before accepting it.
- `replace` replaces the **entire transcript** for each named page. Supply every block, preserving any confirmed emphasis. Select marked text within its own block. The converter keeps selectors unambiguous when merging blocks into a plate transcript. An empty list is allowed only for a described plate, such as a verified blank leaf with stray OCR noise. The converter keeps the page image.

Uncertain transcripts carry `source.status` of `uncertain`, including automatically transcribed plates. Reviewed replacements carry `reviewed` unless invalid text is still detected. `nou read` includes that status with each affected block.

```sh
nou convert "books/source.pdf" --profile "books/reviewed.profile.json" -o "books/The Crossing.nou"
nou check "books/The Crossing.nou"
```

Use `--ocr` again if the profile depends on OCR. Keep the profile, source and report with the private library. The converter refuses to overwrite an edition or report.
