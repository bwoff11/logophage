"use strict";

const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { setTimeout: delay } = require("node:timers/promises");
const { chromium, firefox } = require("playwright");
const useFirefox = process.env.TEST_BROWSER === "firefox";

const repo = path.resolve(__dirname, "../..");
const exe = process.platform === "win32" ? "logophage.exe" : "logophage";
const build = path.resolve(process.argv[2] || path.join(repo, "target/release", exe));
const converter = process.platform === "win32" ? "nou.exe" : "nou";
const example = (name) => path.join(repo, "format/examples", name + ".nou");
const phrase = "月 + “Rain” & 50% #1?";

function fixtures(dir, multiple) {
  if (multiple === "many") {
    const source = fs.readFileSync(example("last-crossing"), "utf8");
    for (let i = 1; i <= 35; i++) {
      const title = source
        .replaceAll("last-crossing.en.1", "crossing." + i)
        .replace("Last Crossing", "Crossing " + i);
      fs.writeFileSync(path.join(dir, i + ".nou"), title);
    }
    return;
  }
  // A real cover and an overflowing contents list expose header movement between tabs.
  const rows = [
    {
      type: "edition",
      nou: "0.1",
      id: "winter.1",
      work: "winter",
      lang: "en",
      title: "The Winter Reading Room",
      credits: [
        { role: "author", name: "Ada North" },
        { role: "editor", name: "J. Fox" },
      ],
      cover: "plate",
    },
  ];
  for (let i = 1; i <= 32; ++i) {
    if (i <= 29)
      rows.push({
        type: "section",
        id: "s" + i,
        parent: "winter.1",
        role: i === 3 ? "contents" : "chapter",
        title: "Chapter " + i,
      });
    rows.push({
      type: "block",
      id: "b" + i,
      parent: "s" + Math.min(i, 29),
      role: i === 3 ? "item" : "paragraph",
      text:
        i === 1
          ? "Before. " + phrase + " After."
          : i === 2
            ? "🌗".repeat(2049)
            : "Snowfall on day " + i + ".",
      ...(i === 3 ? { marks: [{ role: "link", quote: "Snowfall on day 3.", to: "s15" }] } : {}),
      source: { asset: "plate", page: i, label: String(i) },
    });
  }
  const art = fs
    .readFileSync(example("fall"), "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line))
    .filter((row) => row.type === "asset" || row.type === "data");
  if (multiple === "linked") {
    const first = rows[2];
    first.text = "Chapter Page";
    rows.splice(
      3,
      0,
      {
        ...first,
        id: "entryA",
        text: "One. The crossing . . . . . 2",
        marks: [{ role: "link", quote: "2", to: "s2" }],
      },
      {
        ...first,
        id: "entryB",
        text: "Two. The island 4",
        marks: [{ role: "link", quote: "4", to: "s4" }],
      },
      { ...first, id: "plain", text: "Three. The boat . . . . . 5" }
    );
    multiple = false;
  }
  if (multiple === "opening") {
    rows[1].role = "cover";
    Object.assign(rows[3], { role: "front-matter", title: "Publisher information" });
    rows[5].role = "chapter";
    rows[7].role = "contents";
    multiple = false;
  }
  if (multiple === "replica") {
    Object.assign(rows[2], { role: "figure", asset: "plate", size: "full", alt: "First page" });
    multiple = false;
  }
  if (multiple === "note") {
    rows.splice(3, 0, {
      type: "note",
      id: "n1",
      role: "footnote",
      target: { block: "b1", quote: "Before" },
      text: "Some context for this note. ".repeat(730) + "Bright cove." + " Continued.".repeat(190),
    });
    multiple = false;
  }
  if (multiple === "mixed" || multiple === "reflow") {
    rows.length = 3;
    delete rows[2].source;
    if (multiple === "reflow")
      rows[2].text = "A long paragraph with room to make several bookmarks. ".repeat(480);
    else {
      rows[2].text = "كان البحر هادئاً في الليل. ".repeat(6);
      rows[2].lang = "ar";
      rows.push(
        { ...rows[2], id: "b2", lang: "en", text: "A ship crossed the bay." },
        { ...rows[2], id: "b3", lang: "he", text: "הספינה הקטנה" }
      );
    }
    multiple = false;
  }
  if (multiple === "long") {
    rows.length = 3;
    rows[2].text = "Long chapter. ".repeat(1300);
    multiple = false;
  }
  fs.writeFileSync(
    path.join(dir, "winter.nou"),
    [...rows, ...art].map((row) => JSON.stringify(row)).join("\n") + "\n"
  );
  if (multiple) fs.copyFileSync(example("last-crossing"), path.join(dir, "crossing.nou"));
}

async function session(t, multiple) {
  const temp = fs.realpathSync(os.tmpdir());
  const dir = fs.mkdtempSync(path.join(temp, "logophage-ui-"));
  let app, browser;
  t.after(async () => {
    await browser?.close();
    if (app?.pid && app.exitCode === null && app.signalCode === null) {
      const closed = once(app, "close");
      app.kill();
      await closed;
    }
    assert.equal(fs.realpathSync(dir), dir);
    assert.equal(path.dirname(dir), temp);
    fs.rmSync(dir, { recursive: true, maxRetries: 5 });
  });
  fs.mkdirSync(path.join(dir, "books"));
  if (multiple !== "empty") fixtures(path.join(dir, "books"), multiple);
  else fs.copyFileSync(path.join(path.dirname(build), converter), path.join(dir, converter));
  const copy = path.join(dir, exe);
  fs.copyFileSync(build, copy);
  const socket = net.createServer().listen(0, "127.0.0.1");
  await once(socket, "listening");
  const { port } = socket.address();
  const origin = "http://127.0.0.1:" + port;
  await new Promise((resolve) => socket.close(resolve));
  app = spawn(copy, ["--serve", String(port)], { cwd: dir, windowsHide: true, stdio: "ignore" });
  await once(app, "spawn");
  browser = useFirefox
    ? await firefox.launch()
    : await chromium.launch(
        process.env.CHROME_PATH
          ? { executablePath: process.env.CHROME_PATH, headless: true }
          : { channel: "chrome", headless: true }
      );
  const context = await browser.newContext({
    serviceWorkers: "block",
    viewport: { width: 1280, height: 820 },
  });
  const searches = [],
    errors = [];
  // Allow writes only in this disposable library. No external request is allowed.
  await context.route("**/*", (route) => {
    const req = route.request(),
      url = new URL(req.url());
    if (url.origin === origin) {
      if (url.pathname === "/search" && req.method() === "POST") {
        searches.push(req.postDataJSON());
        return route.fulfill({ json: {} });
      }
      if (multiple === "empty" && req.method() === "POST" && /^\/import(?:\/|$)/.test(url.pathname))
        return route.continue();
      if (
        req.method() === "POST" &&
        (url.pathname.startsWith("/notes/@") ||
          url.pathname.startsWith("/passages") ||
          url.pathname === "/locate")
      )
        return route.continue();
      if (req.method() === "GET") {
        if (url.pathname === "/fonts") return route.fulfill({ json: ["Winter Serif", "Fixture Sans"] });
        if (url.pathname === "/browsers")
          return route.fulfill({
            json: [
              { id: "default", label: "System default" },
              { id: "firefox", label: "Mozilla Firefox" },
            ],
          });
        if (url.pathname !== "/search") return route.continue();
      }
    }
    errors.push("Blocked " + req.method() + " " + url.origin + url.pathname);
    return route.abort();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  page.on("pageerror", (error) => errors.push(error.message));
  const deadline = Date.now() + 5000;
  while (true) {
    assert.equal(app.exitCode, null, "Reader exited before startup");
    const alive = await fetch(origin + "/alive", { signal: AbortSignal.timeout(500) }).catch(() => null);
    if (alive?.ok) break;
    assert.ok(Date.now() < deadline, "Reader did not start");
    await delay(50);
  }
  await page.goto(origin);
  const $ = (selector) => page.locator(selector);
  return { page, $, searches, errors, dir, origin };
}

async function selectText(block, text) {
  await block.evaluate((node, text) => {
    const start = node.firstChild.data.indexOf(text);
    const range = document.createRange();
    range.setStart(node.firstChild, start);
    range.setEnd(node.firstChild, start + text.length);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  }, text);
}

test("a lone edition opens directly and searches only the selected phrase", async (t) => {
  const { $, searches, errors } = await session(t, false);
  await $('[data-block="b1"]').waitFor();
  assert.ok(await $("#library").isHidden());
  await selectText($('[data-block="b1"]'), phrase);
  await $("#selection").waitFor();
  assert.deepEqual(searches, []);
  await $("#google").click();
  await $("#selection").waitFor({ state: "hidden" });
  assert.deepEqual(searches, [{ browser: "default", text: phrase }]);
  await $("#forward").click();
  await selectText($('[data-block="b2"]'), "🌗".repeat(2048));
  await $("#google:enabled").waitFor();
  await selectText($('[data-block="b2"]'), "🌗".repeat(2049));
  await $("#google:disabled").waitFor();
  assert.equal(searches.length, 1);
  assert.deepEqual(errors, []);
});

test("library, stable sidebar, saved position, typeface and search browser", async (t) => {
  const { page, $, searches, errors } = await session(t, true);
  await $("#library").waitFor();
  assert.equal(await $("#total").innerText(), "2");
  assert.ok(await $("#resume").isHidden());
  await $("#librarySearch").fill("absent");
  assert.ok(await $("#empty").isVisible());
  await $("#librarySearch").fill("north");
  assert.equal(await $(".volume:visible strong").textContent(), "The Winter Reading Room");
  await $(".volume:visible").click();
  await $("#cover").waitFor();
  await $("#cover").evaluate((image) => image.decode());
  const geometry = () =>
    page.evaluate(() =>
      ["book", "cover", "bookTitle", "author", "tabs"].map((id) => {
        const { x, y, width, height } = document.getElementById(id).getBoundingClientRect();
        return [x, y, width, height];
      })
    );
  assert.ok(await $("#chapters").evaluate((nav) => nav.scrollHeight > nav.clientHeight));
  const header = await geometry();
  await $("#saved").click();
  assert.ok(await $("#bookmarks").isVisible());
  assert.deepEqual(await geometry(), header);
  await $("#contents").click();
  assert.deepEqual(await geometry(), header);

  await $("#typeButton").click();
  await $("#face").click();
  await $("#fontSearch").fill("winter");
  await $('#fontList button[data-family="Winter Serif"]').click();
  await $("#browser").selectOption("firefox");
  await page.keyboard.press("Escape");
  await $("#forward").click();
  await $("#pin").click();
  await $("#back").click();
  await $("#saved").click();
  await $("#bookmarks button").click();
  assert.equal(await $("#where").innerText(), "Page 2");
  await page.reload();
  await $('[data-block="b2"]').waitFor();
  assert.ok(await $("#library").isHidden());
  assert.equal(await $("#pin").getAttribute("aria-pressed"), "true");
  assert.match(await $(".block").evaluate((node) => getComputedStyle(node).fontFamily), /Winter Serif/);
  await $("#typeButton").click();
  await $('#browser option[value="firefox"]').waitFor({ state: "attached" });
  assert.equal(await $("#browser").inputValue(), "firefox");
  await page.keyboard.press("Escape");
  await $("#back").click();
  await selectText($('[data-block="b1"]'), phrase);
  await $("#google").click();
  await $("#selection").waitFor({ state: "hidden" });
  assert.deepEqual(searches, [{ browser: "firefox", text: phrase }]);

  await $("#scanButton").click();
  await $("#facsimile").evaluate((image) => image.decode());
  await $("#textButton").click();
  await $("#book").click();
  await $('.volume[title="Last Crossing"]').click();
  await $('[data-block="b5"]').waitFor();
  await $("#saved").click();
  assert.equal(await $("#bookmarks button").count(), 0);
  await page.keyboard.press("Control+f");
  await $("#query").fill("boat");
  await $("#results button").click();
  assert.equal(await $("#paper mark").innerText(), "boat");
  assert.equal(searches.length, 1);
  assert.deepEqual(errors, []);
});

test("shelf filters, inspection and linked contents do not lose the reader’s place", async (t) => {
  const { page, $, errors } = await session(t, true);
  await $("#library").waitFor();
  assert.equal(await $("#librarySearch").evaluate((n) => getComputedStyle(n).textAlign), "left");
  await $("#showFilters").click();
  await $("#filterStatus").selectOption("unread");
  await $("#filterScans").selectOption("yes");
  await page.waitForFunction(() => document.getElementById("total").textContent === "1");
  await $(".volume:visible").click({ button: "right" });
  await $("#menuInspect").click();
  await $("#bookDetails .facts").waitFor();
  assert.match(await $("#inspectDialog").innerText(), /Noumenon 0\.1/);
  assert.match(await $("#bookDetails").innerText(), /J\. Fox/);
  assert.match(await $("#bookDetails").innerText(), /winter\.nou/);
  await page.keyboard.press("Escape");
  assert.ok(await $("#library").isVisible());
  assert.equal(await page.evaluate(() => localStorage.getItem("nou:book")), null);
  await $("#filterScans").selectOption("no");
  assert.equal(await $(".volume:visible strong").textContent(), "Last Crossing");
  await $("#resetFilters").click();
  await $("#filterAuthor").selectOption("Ada North");
  await $(".volume:visible .binding").click();
  await $("#chapters button").nth(2).click();
  await $(".contents-row").click();
  assert.equal(await $("#where").innerText(), "Page 15");
  await page.keyboard.press("Alt+ArrowLeft");
  assert.equal(await $("#where").innerText(), "Page 3");
  await $(".contents-row").click();
  await $("#returnLink").click();
  assert.equal(await $("#where").innerText(), "Page 3");
  await $("#pin").click();
  await $("#book").click();
  await $("#resetFilters").click();
  await $("#filterStatus").selectOption("bookmarked");
  assert.equal(await $(".volume:visible strong").textContent(), "The Winter Reading Room");
  assert.deepEqual(errors, []);
});

test("short pages in one section keep their own position and bookmark", async (t) => {
  const { page, $, errors } = await session(t, false);
  await $("#chapters button").last().click();
  for (const n of [30, 31, 32, 31, 30, 29]) {
    await $(n > Number((await $("#where").innerText()).split(" ")[1]) ? "#forward" : "#back").click();
    await page.evaluate(
      () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))
    );
    assert.equal(await $("#where").innerText(), "Page " + n);
    if (n === 31 && (await $("#pin").getAttribute("aria-pressed")) === "false") await $("#pin").click();
  }
  await $("#saved").click();
  await $("#bookmarks button").click();
  assert.equal(await $("#where").innerText(), "Page 31");
  assert.deepEqual(errors, []);
});

test("a long single page is finished only when the end has been reached", async (t) => {
  const { page, $, errors } = await session(t, "long");
  await $(".block").waitFor();
  await $("#book").click();
  assert.doesNotMatch(await $(".readStatus").textContent(), /Finished|100%/);
  await $(".volume").click();
  await $("#viewport").evaluate((n) => {
    n.scrollTop = n.scrollHeight;
  });
  await page.waitForFunction(() => document.getElementById("percent").textContent === "100%");
  await $("#book").click();
  assert.equal(await $(".readStatus").textContent(), "Finished");
  assert.deepEqual(errors, []);
});

test("local import validates mixed files, keeps the good books and detects duplicates", async (t) => {
  const { page, $, errors, dir, origin } = await session(t, "empty");
  await $("#welcome").waitFor();
  const source = {
    name: "Room.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("A walk in the rain.\n\nThe lanterns went out."),
  };
  const bad = { name: "Damaged.epub", mimeType: "application/epub+zip", buffer: Buffer.from("invalid") };
  const nou = {
    name: "last-crossing.nou",
    mimeType: "application/octet-stream",
    buffer: fs.readFileSync(example("last-crossing")),
  };
  const opening = page.waitForEvent("filechooser");
  await $("#chooseFirst").click();
  await (await opening).setFiles([source, bad, nou]);
  const first = $(".importItem").first();
  await first.locator("summary").click();
  await first.getByLabel("Title").fill("Été à la mer");
  await first.getByLabel("Authors").fill("A. North; J. South");
  await first.getByLabel("Language").fill("fr");
  await $("#runImport").click();
  await page.getByRole("heading", { name: "Import results" }).waitFor();
  assert.equal(await $("#importStatus").textContent(), "2 added · 1 failed");
  assert.equal(await $("#total").textContent(), "2");
  assert.ok(!fs.existsSync(path.join(dir, "books/Damaged.nou")));
  assert.deepEqual(fs.readdirSync(path.join(dir, "books")).sort(), [
    "Room.nou",
    "Room.nou.review.json",
    "last-crossing.nou",
  ]);
  const bytes = fs.readFileSync(path.join(dir, "books/Room.nou"));
  await first.getByRole("button", { name: "Open" }).click();
  await $('[data-block="b1"]').waitFor();
  assert.equal(await $("#author").textContent(), "A. North & J. South");
  assert.match(await $("#paper").innerText(), /lanterns/);
  await $("#book").click();
  await $("#librarySearch").fill("ete");
  assert.equal(await $(".volume:visible strong").textContent(), "Été à la mer");
  await $("#layout").click();
  await $(".volume:visible").click({ button: "right" });
  await $("#menuPin").click();
  await $("#librarySearch").fill("");
  assert.equal(await $(".pinned").count(), 1);
  await $("#fileInput").setInputFiles([nou, source]);
  await $("#runImport").click();
  await page.getByRole("heading", { name: "Import results" }).waitFor();
  assert.equal(await $("#importStatus").textContent(), "1 added · 1 existing");
  assert.equal(await $("#total").textContent(), "3");
  assert.deepEqual(fs.readFileSync(path.join(dir, "books/Room.nou")), bytes);
  await $("#runImport").click();
  await $("#resume").click();
  assert.equal(await $("#bookTitle").innerText(), "Été à la mer");
  const unsafeOrigin = await fetch(origin + "/import", {
    method: "POST",
    headers: { Origin: "https://example.org", "Content-Type": "application/json" },
    body: "{}",
  });
  assert.equal(unsafeOrigin.status, 403);
  assert.deepEqual(errors, []);
});

test("dropping a book streams multiple chunks and a cancelled batch leaves no edition", async (t) => {
  const { page, $, errors, dir } = await session(t, "empty");
  await $("#welcome").waitFor();
  const drop = async () => {
    const dataTransfer = await page.evaluateHandle(() => {
      const data = new DataTransfer();
      const text = ("A small room. ".repeat(80) + "\n\n").repeat(1020);
      data.items.add(new File([text], "Many pages.txt", { type: "text/plain" }));
      return data;
    });
    await page.dispatchEvent("#library", "dragenter", { dataTransfer });
    await $("#dropBooks").waitFor();
    await page.dispatchEvent("#library", "drop", { dataTransfer });
    await dataTransfer.dispose();
  };
  await drop();
  await page.evaluate(() => {
    document.getElementById("runImport").click();
    document.getElementById("stopImport").click();
  });
  await page.getByRole("heading", { name: "Import results" }).waitFor();
  assert.deepEqual(fs.readdirSync(path.join(dir, "books")), []);
  await $("#runImport").click();
  await $("#importDialog").waitFor({ state: "hidden" });
  await drop();
  await $("#runImport").click();
  await page.getByRole("heading", { name: "Import results" }).waitFor();
  assert.equal(await $("#importStatus").textContent(), "1 added", await $("#queue").innerText());
  assert.ok(fs.statSync(path.join(dir, "books/Many pages.nou")).size > 1048576);
  await page.getByRole("button", { name: /Review conversion of Many pages/i }).click();
  await $("#conversionReview[open] li").first().waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /Open Many pages/i }).click();
  await $("#paper .block").first().waitFor();
  assert.equal(await $("dialog[open]").count(), 0);
  assert.deepEqual(errors, []);
});

test("a private notebook retains exact repeated and multi-block citations across reloads", async (t) => {
  const { page, $, dir, errors, origin } = await session(t, true);
  const edition = path.join(dir, "books/crossing.nou");
  const notePath = edition + ".notes.jsonl";
  const original = fs.readFileSync(edition);
  if (useFirefox) {
    // Playwright cannot grant background clipboard reads in Firefox.
    await page.addInitScript(() => {
      let text = "";
      Object.defineProperty(navigator, "clipboard", {
        value: {
          writeText: async (value) => {
            text = value;
          },
          readText: async () => text,
        },
      });
    });
  } else await page.context().grantPermissions(["clipboard-read", "clipboard-write"], { origin });
  await $('.volume[title="Last Crossing"]').click();
  await $('span[data-block="b2"] em').waitFor();
  await selectText($('span[data-block="b2"] em'), "Stay");
  await $("#addNote").click();
  await $("#noteText").fill("Second voice? <script> is only text.");
  await $('#noteColors [data-color="mint"]').click();
  await page.keyboard.press("Control+Enter");
  await $("#noteDialog").waitFor({ state: "hidden" });
  await $('[data-block="b2"] .highlight').waitFor();
  assert.equal(await $(".highlight").textContent(), "Stay");
  let first = JSON.parse(fs.readFileSync(notePath, "utf8").trim());
  assert.equal(first.color, "mint");
  assert.equal(first.citations[0].quote, "Stay");
  assert.equal(first.citations[0].prefix, "Stay. ");
  await page.reload();
  await $(".highlight").waitFor();
  await page.evaluate(() => {
    const range = document.createRange();
    range.setStart(document.querySelector('[data-block="b3"]').firstChild, 4);
    range.setEnd(document.querySelector('[data-block="b5"]').firstChild, 8);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  });
  await $("#highlight").click();
  await $('[data-block="b5"] .highlight').waitFor();
  await $("#noted").click();
  assert.equal(await $(".noteRow").count(), 2);
  await $("#noteSearch").fill("voice");
  assert.equal(await $(".noteRow").count(), 1);
  await $("#noteSearch").fill("boat");
  assert.equal(await $(".noteRow").count(), 1);
  await $('#noteFilter [data-color="iris"]').click();
  assert.equal(await $(".noteRow").count(), 0);
  assert.ok(await $("#copyCitations").isDisabled());
  await $("#noteSearch").fill("");
  await $('#noteFilter [data-color="iris"]').click();
  await $("#copyCitations").click();
  const citations = await page.evaluate(() => navigator.clipboard.readText());
  const output = execFileSync(path.join(path.dirname(build), converter), ["resolve", edition, "--jsonl"], {
    input: citations,
    encoding: "utf8",
    windowsHide: true,
  });
  const verified = output
    .trim()
    .split("\n")
    .map((s) => JSON.parse(s).citation);
  assert.deepEqual(
    verified.map((c) => c.block),
    ["b2", "b3", "b4", "b5"]
  );
  assert.deepEqual(
    verified.map((c) => c.quote),
    ["Stay", "last boat left an hour ago.", "…", "Then why"]
  );
  assert.deepEqual(fs.readFileSync(edition), original);
  await $(".editNote").first().click();
  await $("#noteText").fill("Edited");
  await $("#saveNote").click();
  await $("#noteDialog").waitFor({ state: "hidden" });
  assert.equal(await $(".noteBody").innerText(), "Edited");
  await $(".editNote").last().click();
  await $("#removeNote").click();
  await $("#removeNote").click();
  await $("#noteDialog").waitFor({ state: "hidden" });
  assert.equal(await $(".noteRow").count(), 1);
  await $("#book").click();
  await $("#showFilters").click();
  await $("#filterStatus").selectOption("annotated");
  assert.equal(await $(".volume:visible strong").innerText(), "Last Crossing");
  await $(".volume:visible").click();
  const external = { ...first, text: "Saved in another window." };
  fs.writeFileSync(notePath, JSON.stringify(external) + "\n");
  await $(".highlight").click();
  await $("#noteText").fill("My unsaved changes");
  await $("#saveNote").click();
  await $("#noteError").waitFor();
  assert.match(await $("#noteError").innerText(), /another window/i);
  assert.equal(await $("#noteText").inputValue(), "My unsaved changes");
  assert.deepEqual(JSON.parse(fs.readFileSync(notePath, "utf8")), external);
  assert.deepEqual(errors, []);
});

test("search navigates every occurrence, wraps and handles literal characters and footnotes", async (t) => {
  const { page, $, errors } = await session(t, true);
  await $('.volume[title="The Winter Reading Room"]').click();
  await $('[data-block="b1"]').waitFor();
  await page.keyboard.press("Shift+ArrowRight");
  assert.equal(await $("#where").innerText(), "Page 1");
  await page.keyboard.press("Control+f");
  await $("#query").fill(phrase);
  await $("#results button").click();
  assert.equal(await $("#paper mark.current").textContent(), phrase);
  await $("#endFind").click();
  await page.keyboard.press("Control+f");
  await $("#query").fill("rain");
  await $("#results button").waitFor();
  await $("#caseSensitive").click();
  assert.equal(await $("#resultSummary").innerText(), "No matches");
  await $("#caseSensitive").click();
  await $("#query").fill("ain");
  await $("#results button").waitFor();
  await $("#wholeWord").click();
  assert.equal(await $("#resultSummary").innerText(), "No matches");
  await $("#query").fill("🌗");
  await page.keyboard.press("Enter");
  assert.equal(await $("#matchNumber").textContent(), "1 / 2049");
  await page.keyboard.press("Shift+F3");
  assert.equal(await $("#matchNumber").textContent(), "2049 / 2049");
  assert.equal(await $("mark.current").textContent(), "🌗");
  assert.equal(await $("#paper mark").count(), 1);
  await page.keyboard.press("F3");
  assert.equal(await $("#matchNumber").textContent(), "1 / 2049");
  await page.keyboard.press("Alt+ArrowLeft");
  assert.equal(await $("#where").innerText(), "Page 1");
  await $("#book").click();
  await $('.volume[title="Last Crossing"]').click();
  await $("#paper summary").waitFor();
  await $("#paper summary").focus();
  await page.keyboard.press("Space");
  assert.ok(await $("#paper details").evaluate((n) => n.open));
  await page.keyboard.press("Space");
  await page.keyboard.press("Control+f");
  await $("#query").fill("bell");
  await page.keyboard.press("Enter");
  assert.equal(await $("#matchNumber").textContent(), "1 / 3");
  await $("#laterMatch").click();
  assert.equal(await $("#paper details[open] mark.current").textContent(), "bell");
  await $("#earlierMatch").click();
  assert.equal(await $('[data-block="b1"] mark.current').textContent(), "bell");
  await page.keyboard.press("Escape");
  assert.equal(await $("#paper mark").count(), 0);
  assert.deepEqual(errors, []);
});

test("a text anchor survives a split scan, resizing, settings, a bookmark and a restart", async (t) => {
  const { page, $, errors } = await session(t, "long");
  await $('[data-block="b1"]').waitFor();
  await $("#viewport").evaluate((n) => {
    n.scrollTop = n.scrollHeight * 0.55;
  });
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem("nou:winter.1:position"))?.anchor?.char > 1000
  );
  const anchor = await page.evaluate(
    () => JSON.parse(localStorage.getItem("nou:winter.1:position")).anchor
  );
  async function checkPlace(label) {
    const y = await page.evaluate(({ block, char }) => {
      const range = document.createRange();
      const node = document.querySelector('[data-block="' + block + '"]').firstChild;
      range.setStart(node, char);
      range.setEnd(node, char + 1);
      return (
        range.getBoundingClientRect().top - document.getElementById("viewport").getBoundingClientRect().top
      );
    }, anchor);
    assert.ok(Math.abs(y - anchor.y) < 82, label + " moved the anchor to " + y + " from " + anchor.y);
  }
  await $("#pin").click();
  await $("#compareButton").click();
  await $("#comparison").waitFor();
  await checkPlace("compare");
  await page.setViewportSize({ width: 760, height: 690 });
  await $("#comparison").waitFor({ state: "hidden" });
  await checkPlace("narrow");
  await page.setViewportSize({ width: 1280, height: 820 });
  await $("#comparison").waitFor();
  await checkPlace("wide");
  await $("#typeButton").click();
  await $("#font").fill("25");
  await page.keyboard.press("Escape");
  await checkPlace("font");
  await $("#scanButton").click();
  await $("#facsimile").waitFor();
  await $("#textButton").click();
  await checkPlace("text");
  await page.keyboard.press("f");
  assert.ok((await $("#viewport").boundingBox()).height > 740);
  await page.keyboard.press("Escape");
  await $("#viewport").evaluate((n) => {
    n.scrollTop = 0;
  });
  await $("#saved").click();
  await $("#bookmarks em").waitFor();
  await $("#bookmarks button").click();
  await checkPlace("bookmark");
  await page.reload();
  await $('[data-block="b1"]').waitFor();
  await checkPlace("restart");
  assert.deepEqual(errors, []);
});

test("typing during a slow notebook save preserves the new draft", async (t) => {
  const { page, $, errors, dir } = await session(t, false);
  await $('[data-block="b1"]').waitFor();
  await selectText($('[data-block="b1"]'), phrase);
  await $("#addNote").click();
  await $("#noteText").fill("First");
  let release;
  const barrier = new Promise((resolve) => {
    release = resolve;
  });
  await page.route(
    "**/notes/*",
    async (route) => {
      await barrier;
      await route.continue();
    },
    { times: 1 }
  );
  await $("#saveNote").click();
  await $("#noteText").fill("Second revision");
  release();
  await $("#saveNote:enabled").waitFor();
  assert.equal(await $("#noteText").inputValue(), "Second revision");
  await $("#saveNote").click();
  await $("#noteDialog").waitFor({ state: "hidden" });
  const lines = fs.readFileSync(path.join(dir, "books/winter.nou.notes.jsonl"), "utf8").trim().split("\n");
  assert.equal(lines.length, 1);
  assert.equal(JSON.parse(lines[0]).text, "Second revision");
  assert.deepEqual(errors, []);
});

require("./listen.cjs")(test, session);

require("./experience.cjs")(test, session);

require("./skim.cjs")(test, session);
require("./notebook.cjs")(test, session);

require("./interface.cjs")(test, session, selectText);
require("./preview.cjs")(test, session, selectText);
