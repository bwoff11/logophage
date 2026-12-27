# Reader UI tests

Run from the repository root with Node.js 20 or newer, Playwright and Chrome or Playwright Firefox. Playwright is a development tool only. If installed outside this checkout, set `NODE_PATH` to the directory containing its `playwright` package.

```sh
cargo build --locked --release --workspace
node client/tests/reader.cjs
```

Rebuild after editing the embedded HTML, CSS or JavaScript. An optional first argument selects another reader executable. Set `CHROME_PATH` to use a specific Chrome or Chromium binary. For Playwright Firefox on Linux, run `TEST_BROWSER=firefox node client/tests/reader.cjs` after installing the browser with Playwright. Firefox uses an in-memory clipboard for citation export.

Each case copies the reader into a temporary directory, creates a synthetic library and opens a fresh headless profile. Import tests run the sibling `nou` converter against disposable files. Browser and font choices are simulated. The test intercepts search requests and blocks external page requests before navigation. It tests the reader UI through `--serve` without opening the native window or a search provider.

The suite compares sidebar, logo, toolbar and search geometry across desktop and compact windows. It covers long chapters, reflow, split scans, printed contents links, footnotes, keyboard selection, bookmark restoration, shelf filters, collections, mixed imports, notebook conflicts and exact citation jumps. It checks that navigation through results and previews preserves the previous place. It exercises successful and cancelled requests, blocked profile writes, bookmark rollback and recovery after storage becomes available again. Read-aloud tests use deterministic voice doubles. Verify the installed voices separately on each desktop.
