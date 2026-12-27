"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

module.exports = (test, session, selectText) => {
  const winter = '.volume[title="The Winter Reading Room"]';
  const crossing = '.volume[title="Last Crossing"]';
  const stored = (page, key) => page.evaluate((k) => JSON.parse(localStorage.getItem("nou:" + k)), key);
  async function read($, page, number) {
    await $(winter).click();
    await $("#library").waitFor({ state: "hidden" });
    await page.keyboard.press("Control+g");
    await $("#pageField").fill(String(number));
    await page.keyboard.press("Enter");
    await $("#where")
      .filter({ hasText: "Page " + number })
      .waitFor();
  }
  async function preview($, term) {
    await $("#scope").selectOption("passages");
    await $("#librarySearch").fill(term);
    await $(".passageGroup button").first().click();
    await $("#paper mark.current").first().waitFor();
  }
  async function gate(page, localPath) {
    const pattern = new URL(localPath, page.url()).href;
    let release;
    const ready = new Promise((resolve) => {
      release = resolve;
    });
    const started = page.waitForRequest(pattern);
    await page.route(
      pattern,
      async (route) => {
        await ready;
        await route.continue();
      },
      { times: 1 }
    );
    return {
      started,
      async finish() {
        const response = page.waitForResponse(pattern);
        release();
        await response;
        await page.evaluate(
          () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
        );
      },
    };
  }
  test("Back from another book restores Resume and Escape without changing its status", async (t) => {
    const { page, $, errors } = await session(t, true);
    await read($, page, 23);
    for (const via of ["resume", "escape"]) {
      await $("#book").click();
      await preview($, "bell");
      await page.keyboard.press("Alt+ArrowLeft");
      await $(".passageGroup").first().waitFor();
      assert.equal(await stored(page, "book"), "winter.1");
      for (const key of ["position", "lastRead", "status"])
        assert.equal(await stored(page, "last-crossing.en.1:" + key), null);
      if (via === "resume") await $("#resume").click();
      else {
        await page.keyboard.press("Escape");
        await page.keyboard.press("Escape");
      }
      await $("#library").waitFor({ state: "hidden" });
      assert.equal(await $("#where").textContent(), "Page 23");
    }
    assert.deepEqual(errors, []);
  });

  test("an ordinary Library visit retires the old result's Back entry", async (t) => {
    const { page, $, errors } = await session(t, true);
    await preview($, "Snowfall on day 15.");
    await $("#book").click();
    await $("#scope").selectOption("titles");
    await $(winter).click({ button: "right" });
    await $("#menuFinished").click();
    await $(winter).click();
    await $("#forward").click();
    assert.equal(await $("#where").textContent(), "Page 16");
    assert.equal(await stored(page, "winter.1:status"), "finished");
    assert.ok(await $("#returnLink").isHidden());
    assert.deepEqual(errors, []);
  });

  test("inspection returns to the reviewed scan without overwriting reading progress", async (t) => {
    const { page, $, errors } = await session(t, true);
    await read($, page, 20);
    await $("#book").click();
    await page.route("**/inspect/@winter.1", async (route) => {
      const response = await route.fetch();
      const meta = await response.json();
      await route.fulfill({
        response,
        json: { ...meta, uncertain: 1, uncertain_pages: [{ page: 31, label: "31" }] },
      });
    });
    await $(winter).click({ button: "right" });
    await $("#menuInspect").click();
    await $("#conversionReview summary").click();
    await $(".reviewPages button").first().click();
    await $("#facsimile").waitFor();
    assert.equal(await $("#where").textContent(), "Page 31");
    await page.keyboard.press("Alt+ArrowLeft");
    await $(".reviewPages button:focus").waitFor();
    assert.equal((await stored(page, "winter.1:position")).index, 19);
    await page.keyboard.press("Escape");
    await $("#resumeCard button").click();
    assert.equal(await $("#where").textContent(), "Page 20");
    assert.ok(await $("#scan").isHidden());
    assert.deepEqual(errors, []);
  });

  test("previewing an updated edition never reimports over a new bookmark", async (t) => {
    const { page, $, dir, errors } = await session(t, true);
    const previous = path.join(dir, "books", "previous");
    fs.mkdirSync(previous);
    fs.writeFileSync(
      path.join(previous, "old.nou"),
      fs.readFileSync(path.join(dir, "books", "winter.nou"), "utf8").replaceAll("winter.1", "winter.0")
    );
    await page.evaluate(() => {
      localStorage.setItem(
        "nou:winter.0:position",
        JSON.stringify({ index: 10, total: 32, percent: 34, finished: false, mode: "text", offset: 0 })
      );
      localStorage.setItem("nou:winter.0:bookmarks", "[2]");
    });
    await page.reload();
    await preview($, "Snowfall on day 21.");
    await $("#pin").click();
    await page.keyboard.press("Alt+ArrowLeft");
    await $("#librarySearch").fill("");
    await $("#scope").selectOption("titles");
    await $(crossing).click();
    await $("#book").click();
    await $(winter).click();
    await $("#library").waitFor({ state: "hidden" });
    assert.deepEqual(await stored(page, "winter.1:bookmarks"), [2, 20]);
    assert.deepEqual(errors, []);
  });

  test("an archived position does not promise a page in an incompatible revision", async (t) => {
    const { page, $, dir, errors } = await session(t, true);
    const previous = path.join(dir, "books", "previous");
    fs.mkdirSync(previous);
    fs.writeFileSync(
      path.join(previous, "old.nou"),
      fs.readFileSync(path.join(dir, "books", "winter.nou"), "utf8").replaceAll("winter.1", "winter.0")
    );
    await page.evaluate(() => {
      localStorage.setItem(
        "nou:winter.0:position",
        JSON.stringify({ index: 20, total: 29, percent: 72, mode: "text", offset: 0 })
      );
      localStorage.setItem("nou:winter.0:bookmarks", "[7]");
    });
    await page.reload();
    await $(winter).waitFor();
    assert.equal(await $(winter + " .readStatus").textContent(), "Unread");
    assert.ok(await $("#resumeCard").isHidden());
    await $(winter).click();
    await $("#library").waitFor({ state: "hidden" });
    assert.equal(await $("#where").textContent(), "Page 1");
    assert.equal(await stored(page, "winter.1:bookmarks"), null);
    assert.deepEqual(errors, []);
  });

  test("Compare pairs a full-page scan with its selectable transcript, restoring disclosures", async (t) => {
    const { $, errors } = await session(t, "replica");
    const picture = $(".pageReplica .enlarge");
    const words = $('.pageReplica [data-block="b1"]');
    await picture.waitFor();
    assert.ok(await words.isHidden());
    await $("#compareButton").click();
    assert.ok(await picture.isHidden());
    assert.ok(await $("#comparisonImage").isVisible());
    assert.ok(await words.isVisible());
    assert.match(await words.innerText(), /Before/);
    await $("#textButton").click();
    assert.ok(await picture.isVisible());
    assert.ok(await words.isHidden());
    await $(".pageReplica summary").click();
    await $("#compareButton").click();
    await $("#textButton").click();
    assert.ok(await picture.isVisible());
    assert.ok(await words.isVisible());
    assert.deepEqual(errors, []);
  });

  test("aligned PDF folios use explicit links and retain the full text for search and notes", async (t) => {
    const { page, $, errors, dir } = await session(t, "linked");
    await $(".printed-row").first().waitFor();
    const row = $('[data-block="entryA"]');
    const source = "One. The crossing . . . . . 2";
    assert.equal(await row.textContent(), source);
    assert.equal(await $(".printed-row").count(), 2);
    assert.equal(await $('[data-block="plain"] a').count(), 0);
    assert.equal(await row.locator(".entry-label").textContent(), "One. The crossing");
    const number = row.locator(".entry-page");
    await selectText(number, "2");
    await $("#highlight").click();
    await number.locator(".highlight").waitFor();
    const note = JSON.parse(fs.readFileSync(path.join(dir, "books/winter.nou.notes.jsonl"), "utf8"));
    assert.equal(note.citations[0].quote, "2");
    assert.equal(await row.textContent(), source);
    await row.locator(".entry-label").click();
    assert.equal(await $("#where").textContent(), "Page 2");
    await page.keyboard.press("Alt+ArrowLeft");
    await page.keyboard.press("Control+f");
    await $("#query").fill("crossing . . . . . 2");
    await page.keyboard.press("Enter");
    await $("#paper mark.current").first().waitFor();
    assert.equal(
      await row.locator("mark.current").evaluateAll((nodes) => nodes.map((n) => n.textContent).join("")),
      "crossing . . . . . 2"
    );
    assert.deepEqual(errors, []);
  });

  test("an interrupted reopen cannot replace the saved reader view with the library", async (t) => {
    const { page, $, errors } = await session(t, true);
    await read($, page, 17);
    await page.route("**/book/@winter.1", (route) => route.fulfill({ status: 503 }), { times: 1 });
    await page.reload();
    await $("#library").waitFor();
    assert.equal(await stored(page, "inLibrary"), false);
    await page.reload();
    await $("#paper .block").first().waitFor();
    assert.equal(await $("#where").textContent(), "Page 17");
    assert.deepEqual(errors, []);
  });

  test("a slow load cannot take over after a later Resume or a new search", async (t) => {
    const { page, $, errors } = await session(t, true);
    await read($, page, 19);
    await $("#book").click();
    for (const action of ["resume", "search"]) {
      const request = await gate(page, "/book/@last-crossing.en.1");
      await $(crossing).click();
      await request.started;
      if (action === "resume") await $("#resumeCard button").click();
      else await $("#librarySearch").fill("Winter");
      await request.finish();
      assert.equal(await stored(page, "book"), "winter.1");
      assert.equal(await stored(page, "last-crossing.en.1:position"), null);
      assert.equal(await $("#library").getAttribute("aria-busy"), null);
      if (action === "resume") {
        assert.equal(await $("#where").textContent(), "Page 19");
        await $("#book").click();
      } else assert.ok(await $(winter).isVisible());
    }
    assert.deepEqual(errors, []);
  });

  test("a highlight saved during a book switch is immediately available in Highlights", async (t) => {
    const { page, $, errors } = await session(t, true);
    await $(winter).click();
    const request = await gate(page, "/notes/@winter.1");
    await selectText($('[data-block="b1"]'), "Before");
    await $("#highlight").click();
    await request.started;
    await $("#book").click();
    await $(crossing).click();
    await $("#library").waitFor({ state: "hidden" });
    await request.finish();
    await $("#book").click();
    await $('[data-shelf="annotated"]').click();
    await $("#passageList button[data-note]").waitFor();
    assert.equal(await $("#shelfName").innerText(), "Highlights");
    assert.equal(await $("#total").textContent(), "1");
    assert.equal(await $("#filterStatus").inputValue(), "");
    assert.deepEqual(errors, []);
  });
};
