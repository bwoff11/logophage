# Reader UI tests

Run from the repository root with Node.js 20 or newer, Playwright and Chrome. Playwright is a development tool only. If installed outside this checkout, set `NODE_PATH` to the directory containing its `playwright` package.

```sh
cargo build --locked --release -p logophage
node client/tests/reader.cjs
```

Rebuild after editing the embedded HTML, CSS or JavaScript. An optional first argument selects another reader executable. Set `CHROME_PATH` to use a specific Chrome or Chromium binary.

Each case copies the reader into a temporary directory, creates a synthetic library and opens a fresh headless profile. Browser and font choices are simulated. The test intercepts search requests and blocks external page requests before navigation. It tests the reader UI through `--serve` without opening the native window or a search provider.
