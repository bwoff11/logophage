# Reader UI tests

Run from the repository root with Node.js 20 or newer, Playwright and Chrome. Playwright is a development tool only. If installed outside this checkout, set `NODE_PATH` to the directory containing its `playwright` package.

```sh
cargo build --locked --release --workspace
node client/tests/reader.cjs
```

Rebuild after editing the embedded HTML, CSS or JavaScript. An optional first argument selects another reader executable. Set `CHROME_PATH` to use a specific Chrome or Chromium binary.

Each case copies the reader into a temporary directory, creates a synthetic library and opens a fresh headless profile. Import tests run the sibling `nou` converter against disposable files. Browser and font choices are simulated. The test intercepts search requests and blocks external page requests before navigation. It tests the reader UI through `--serve` without opening the native window or a search provider.

The suite covers layout centering, long chapters, split scans, footnotes, bookmark restoration, shelf filters, collections, batch imports, concurrent notebook edits and exact citation jumps. It exercises both successful and cancelled requests. Read-aloud tests use deterministic voice doubles. Verify the installed voices separately on each desktop.
