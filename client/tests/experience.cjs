"use strict";
const assert = require("node:assert/strict");

module.exports = (test, session) => {
  test("Go to verifies exact AI citations and preserves the previous book and shelf", async (t) => {
    const { page, $, errors } = await session(t, true);
    const query = JSON.stringify({ edition: "last-crossing.en.1", block: "b2", quote: "Stay" });
    const exact = JSON.stringify({ ...JSON.parse(query), prefix: "Stay. " });
    await $("#openCitation").click();
    await $("#pageField").fill(query);
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.getElementById("jumpHint").textContent.includes("ambiguous"));
    assert.ok(await $("#jumpDialog").isVisible());
    await $("#pageField").fill(exact);
    await page.keyboard.press("Enter");
    await $("#paper em mark.current,#paper mark.current em").waitFor();
    assert.equal(await $("#matchNumber").textContent(), "Citation");
    await page.keyboard.press("Alt+ArrowLeft");
    await $("#library").waitFor();
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem("nou:book"))), null);
    assert.ok(await $("#resume").isHidden());
    assert.equal(
      await page.evaluate(() => JSON.parse(localStorage.getItem("nou:last-crossing.en.1:position"))),
      null
    );
    await $('.volume[title="The Winter Reading Room"]').click();
    await $("#where").click();
    await $("#pageField").fill("50%");
    await page.keyboard.press("Enter");
    assert.equal(await $("#where").innerText(), "Page 17");
    await page.keyboard.press("Control+g");
    await $("#pageField").fill(exact);
    await page.keyboard.press("Enter");
    await $("#paper mark.current").waitFor();
    await page.keyboard.press("Alt+ArrowLeft");
    await page.waitForFunction(() => document.getElementById("where").textContent === "Page 17");
    assert.deepEqual(errors, []);
  });

  test("collection membership, covers and reading status survive a refresh", async (t) => {
    const { page, $, errors } = await session(t, true);
    const winter = $('.volume[title="The Winter Reading Room"]');
    const menu = async (id) => {
      await winter.click({ button: "right" });
      await $(id).click();
    };
    await menu("#menuShelve");
    await $("#collectionName").fill("Essays & notes");
    await $("#collectionSave").click();
    await $("#collections button").click();
    assert.equal(await $(".volume:visible").count(), 1);
    assert.equal(await $("#shelfName").textContent(), "Essays & notes");
    await menu("#menuCover");
    assert.equal(await winter.locator("img").count(), 0);
    await menu("#menuInspect");
    await $("#inspectIdentity img").waitFor();
    await page.keyboard.press("Escape");
    await menu("#menuFinished");
    await page.reload();
    await $("#collections button").click();
    assert.equal(await winter.locator("img").count(), 0);
    assert.equal(await winter.locator(".readStatus").textContent(), "Finished");
    await $("#manageCollection").click();
    await $("#collectionName").fill("New name");
    await $("#collectionSave").click();
    assert.equal(await $("#shelfName").textContent(), "New name");
    await menu("#menuShelve");
    await $("#collectionChoices input").uncheck();
    await $("#collectionSave").click();
    await $("#empty").waitFor();
    await $("#manageCollection").click();
    await $("#collectionDelete").click();
    await $("#collectionDelete").click();
    assert.equal(await $(".volume:visible").count(), 2);
    await menu("#menuCover");
    await winter.locator("img").waitFor();
    await menu("#menuFinished");
    assert.equal(await winter.locator(".readStatus").textContent(), "Unread");
    assert.deepEqual(errors, []);
  });

  test("manual reading status and the last view survive a restart", async (t) => {
    const { page, $, errors } = await session(t, true);
    const winter = $('.volume[title="The Winter Reading Room"]');
    const mark = async () => {
      await winter.click({ button: "right" });
      await $("#menuFinished").click();
    };
    await winter.click();
    await $("#book").click();
    await mark();
    await page.reload();
    await $("#library").waitFor();
    assert.equal(await winter.locator(".readStatus").textContent(), "Finished");
    await winter.click();
    await $('[data-block="b1"]').waitFor();
    await page.reload();
    await $("#book").click();
    assert.equal(await winter.locator(".readStatus").textContent(), "Finished");
    await mark();
    await page.reload();
    assert.equal(await winter.locator(".readStatus").textContent(), "Unread");
    await winter.click();
    await $("#book").click();
    assert.match(await winter.locator(".readStatus").textContent(), /%$/);
    assert.deepEqual(errors, []);
  });

  test("library text results honor filters, open a note and return to the filtered shelf", async (t) => {
    const { page, $, errors } = await session(t, true);
    await $("#scope").selectOption("passages");
    await $("#librarySearch").fill("snowfall");
    await $(".passageGroup h2").waitFor();
    assert.equal(await $(".passageGroup button:not(.allPassages)").count(), 8);
    assert.match(await $(".passageExcerpt small").first().innerText(), /Page 3$/);
    await $("#showFilters").click();
    await $("#filterStatus").selectOption("unread");
    await $("#filterAuthor").selectOption("A. Example");
    await page.waitForFunction(() =>
      document.getElementById("passageSummary").textContent.startsWith("No matching")
    );
    await $("#librarySearch").fill("BELl");
    await page.waitForFunction(() => document.querySelectorAll(".passageGroup button").length === 3);
    assert.equal(await $(".passageGroup h2").textContent(), "Last Crossing");
    assert.equal(await $(".passageExcerpt small").nth(1).innerText(), "The Landing · Footnote");
    await $(".passageGroup button").nth(1).click();
    await $("#paper details[open] mark.current").waitFor();
    assert.equal(await $("#matchNumber").textContent(), "2 / 3");
    await page.keyboard.press("Alt+ArrowLeft");
    await $(".passageGroup h2").waitFor();
    assert.equal(await $("#filterAuthor").inputValue(), "A. Example");
    assert.equal(await $(".passageGroup button").count(), 3);
    assert.equal(
      await page.evaluate(() => JSON.parse(localStorage.getItem("nou:last-crossing.en.1:position"))),
      null
    );
    assert.equal(await $("#librarySearch").inputValue(), "BELl");
    await $("#filterAuthor").selectOption("");
    await $("#librarySearch").fill("Stay");
    await page.waitForFunction(
      () => document.querySelector(".passageGroup button mark")?.textContent === "Stay"
    );
    assert.equal(await $(".passageGroup button").first().locator("mark").count(), 2);
    await $("#librarySearch").fill("月 + “Rain”");
    await $(".passageGroup mark").waitFor();
    await $(".passageGroup button").first().click();
    await $("#paper mark.current").waitFor();
    assert.equal(await $("#paper mark.current").textContent(), "月 + “Rain”");
    assert.deepEqual(errors, []);
  });

  test("shelf corrections are reversible, searchable and separate from edition credits", async (t) => {
    const { page, $, errors } = await session(t, true);
    const winter = $(".volume").filter({ hasText: "Winter Reading" });
    await winter.click({ button: "right" });
    await $("#menuInspect").click();
    await $(".editShelf").click();
    await $("#labelTitle").fill("Deep snow");
    await $("#labelByline").fill("Eva Snow; U. Sage");
    await $("#labelSave").click();
    await $("#bookDetails .facts").waitFor();
    assert.match(await $("#bookDetails").innerText(), /Eva Snow & U\. Sage/);
    assert.match(await $("#inspectIdentity").innerText(), /Ada North/);
    await $("#inspectRead").click();
    await $("#paper .block").first().waitFor();
    assert.equal(await $("#bookTitle").textContent(), "Deep snow");
    assert.equal(await $("#author").textContent(), "Eva Snow & U. Sage");
    await $("#book").click();
    await page.reload();
    await $("#librarySearch").waitFor();
    for (const term of ["Ada North", "U. Sage", "Deep snow", "Winter Reading"]) {
      await $("#librarySearch").fill(term);
      assert.equal(await $(".volume:visible strong").innerText(), "Deep snow");
    }
    await $("#librarySearch").fill("");
    await $("#showFilters").click();
    await $("#filterAuthor").selectOption("Eva Snow");
    await $(".volume:visible").click({ button: "right" });
    await $("#menuInspect").click();
    await $(".editShelf").click();
    await $("#labelRestore").click();
    await $("#labelSave").click();
    await $("#bookDetails .facts").waitFor();
    await page.keyboard.press("Escape");
    assert.equal(await winter.count(), 1);
    await winter.click();
    await $("#library").waitFor({ state: "hidden" });
    assert.equal(await $("#author").innerText(), "Ada North");
    assert.deepEqual(errors, []);
  });

  test("compact drawers contain focus, restore it, and allow keyboard scan zoom", async (t) => {
    const { page, $, errors } = await session(t, true);
    const key = (k) => page.keyboard.press(k);
    const focused = () => page.evaluate(() => document.activeElement.id);
    await page.setViewportSize({ width: 420, height: 460 });
    await $("#showRail").click();
    await key("Escape");
    assert.equal(await focused(), "showRail");
    await $("#showRail").click();
    await key("Control+f");
    assert.equal(await focused(), "librarySearch");
    await $("#librarySearch").fill("Winter");
    await $(".volume:visible").click();
    await $("#panel").click();
    assert.equal(await focused(), "closeShelf");
    await key("Tab");
    assert.equal(await focused(), "book");
    assert.ok(await $("main").evaluate((n) => n.inert));
    await key("Escape");
    assert.equal(await focused(), "panel");
    await $("#scanButton").click();
    await $("#facsimile").evaluate((i) => i.decode());
    await $("#zoomScan").focus();
    await key("Enter");
    assert.equal(await $("#zoomScan").getAttribute("aria-pressed"), "true");
    await key("Space");
    assert.equal(await $("#zoomScan").getAttribute("aria-pressed"), "false");
    await key("Enter");
    await key("ArrowRight");
    assert.equal(await $("#zoomScan").getAttribute("aria-pressed"), "false");
    await page.setViewportSize({ width: 1400, height: 820 });
    await $("#compareButton").click();
    await $("#expandScan").click();
    await $("#detailImage").evaluate((i) => i.decode());
    await $("#zoomDetail").focus();
    await key("Space");
    assert.equal(await $("#zoomDetail").getAttribute("aria-pressed"), "true");
    await key("Escape");
    assert.deepEqual(errors, []);
  });

  test("large result sets render in batches and respect pending scan filters", async (t) => {
    const { page, $, errors } = await session(t, "many");
    let ready = false,
      started = 0;
    await page.route("**/scans", (route) =>
      ready ? route.continue() : route.fulfill({ body: "null", contentType: "application/json" })
    );
    page.on("request", (req) => {
      if (new URL(req.url()).pathname === "/passages") started++;
    });
    await $("#showFilters").click();
    await $("#filterScans").selectOption("yes");
    await $("#scope").selectOption("passages");
    await $("#librarySearch").fill("bell");
    await page.waitForFunction(() =>
      document.getElementById("passageSummary").textContent.includes("scans")
    );
    await page.waitForTimeout(340);
    assert.equal(started, 0);
    ready = true;
    await page.waitForFunction(() =>
      document.getElementById("passageSummary").textContent.includes("No books")
    );
    await $("#filterScans").selectOption("no");
    await page.waitForFunction(() =>
      document.getElementById("passageSummary").textContent.includes("105 matches")
    );
    assert.equal(await $(".passageGroup").count(), 12);
    await $("#moreBooks").click();
    assert.equal(await $(".passageGroup").count(), 24);
    await $(".passageGroup").nth(22).locator("button").first().click();
    await $("#paper mark.current").waitFor();
    await page.keyboard.press("Alt+ArrowLeft");
    await $("#passageList").waitFor();
    assert.equal(await $(".passageGroup").count(), 24);
    assert.equal(started, 1);
    assert.ok(
      await $(".passageGroup")
        .nth(22)
        .locator("button")
        .first()
        .evaluate((n) => document.activeElement === n)
    );
    await $("#moreBooks").click();
    assert.equal(await $(".passageGroup").count(), 35);
    assert.ok(await $("#moreBooks").isHidden());
    assert.deepEqual(errors, []);
  });

  test("a position inside a long footnote survives closing search and reopening the book", async (t) => {
    const { page, $, errors } = await session(t, "note");
    await $("#paper details").waitFor();
    for (const layout of ["scroll", "page"]) {
      await $("#typeButton").click();
      await $('[data-flow="' + layout + '"]').click();
      await page.keyboard.press("Escape");
      await $("#searchButton").click();
      await $("#query").fill("Bright cove");
      await $("#results button").click();
      await $("#paper details[open] mark.current").waitFor();
      await $("#endFind").click();
      const position = () =>
        page.evaluate(() => {
          const prose = document.querySelector('[data-footnote="n1"]');
          const content = prose.firstChild;
          const range = document.createRange();
          const at = content.data.indexOf("Bright cove");
          range.setStart(content, at);
          range.setEnd(content, at + 1);
          const r = range.getBoundingClientRect(),
            vp = document.getElementById("viewport").getBoundingClientRect();
          return (
            r.width > 0 &&
            r.top >= vp.top - 1 &&
            r.right <= vp.right + 1 &&
            r.bottom <= vp.bottom + 1 &&
            r.left >= vp.left - 1
          );
        });
      assert.ok(await position(), layout + " after closing");
      await page.reload();
      await $("#paper details[open]").waitFor();
      assert.ok(await position(), layout + " after reload");
    }
    assert.deepEqual(errors, []);
  });

  test("reflowable chapters keep separate bookmarks on different screens of a single paragraph", async (t) => {
    const { page, $, errors } = await session(t, "reflow");
    const key = (k) => page.keyboard.press(k);
    await $("#typeButton").click();
    await $('[data-flow="page"]').click();
    await key("Escape");
    const turn = async () => {
      await key("ArrowRight");
      await key("ArrowRight");
    };
    const marked = async () => await $("#pin").getAttribute("aria-pressed");
    const pos = async () => $("#paper").evaluate((n) => n.scrollLeft);
    await turn();
    await key("b");
    const first = await pos();
    assert.equal(await marked(), "true");
    await turn();
    assert.equal(await marked(), "false");
    await key("b");
    const second = await pos();
    assert.ok(second > first);
    await page.reload();
    await $("#viewport.paged").waitFor();
    await $("#saved").click();
    const rows = $("#bookmarks button");
    assert.equal(await rows.count(), 2);
    await rows.first().click();
    assert.equal(await pos(), first);
    assert.equal(await marked(), "true");
    await key("b");
    assert.equal(await rows.count(), 1);
    await rows.click();
    assert.equal(await pos(), second);
    await key("b");
    assert.equal(await rows.count(), 0);
    assert.deepEqual(errors, []);
  });

  test("mixed script text keeps its direction, matches and font shortcuts", async (t) => {
    const { page, $, errors } = await session(t, "mixed");
    const key = (k) => page.keyboard.press(k);
    await $("#paper .paragraph").first().waitFor();
    assert.deepEqual(
      await $("#paper .paragraph").evaluateAll((nodes) => nodes.map((n) => getComputedStyle(n).direction)),
      ["rtl", "ltr", "rtl"]
    );
    assert.equal(await $("#paper .drop").count(), 0);
    await $("#viewport").focus();
    const font = () => $("#paper").evaluate((n) => getComputedStyle(n).fontSize);
    assert.equal(await font(), "21px");
    await key("=");
    assert.equal(await font(), "22px");
    await key("-");
    await key("-");
    assert.equal(await font(), "20px");
    await key("0");
    assert.equal(await font(), "21px");
    await key("Control+f");
    await $("#query").fill("الليل");
    await key("Enter");
    await $("#paper mark.current").waitFor();
    assert.equal(await $("#paper mark.current").textContent(), "الليل");
    assert.deepEqual(errors, []);
  });

  test("page and spread turn by visible text and restore the same chapter after resizing", async (t) => {
    const { page, $, errors } = await session(t, "long");
    const key = (k) => page.keyboard.press(k);
    await $("#typeButton").click();
    await $('[data-flow="spread"]').click();
    await key("Escape");
    await $("#viewport.spread").waitFor();
    const first = await $("#paper").evaluate((n) => n.scrollLeft);
    assert.equal(first, 0);
    await key("ArrowRight");
    const left = await $("#paper").evaluate((n) => n.scrollLeft);
    assert.ok(left > 700);
    await key("ArrowRight");
    await $("#pin").click();
    const saved = await page.evaluate(
      () => JSON.parse(localStorage.getItem("nou:winter.1:spots"))[0].anchor.char
    );
    assert.ok(saved > 0);
    const inView = async () => {
      await page.waitForFunction((char) => {
        const r = document.createRange(),
          field = document.querySelector('[data-block="b1"]');
        const page = document.getElementById("paper").getBoundingClientRect();
        r.setStart(field.firstChild, char);
        r.setEnd(field.firstChild, char + 1);
        const box = r.getBoundingClientRect();
        return (
          box.left >= page.left - 1 &&
          box.right <= page.right + 1 &&
          box.bottom > page.top &&
          box.top < page.bottom
        );
      }, saved);
    };
    await page.setViewportSize({ width: 610, height: 650 });
    await $("#viewport.paged:not(.spread)").waitFor();
    await inView();
    await page.setViewportSize({ width: 1280, height: 820 });
    await $("#viewport.spread").waitFor();
    await inView();
    await key("ArrowLeft");
    await $("#saved").click();
    await $("#bookmarks button").click();
    await inView();
    await page.reload();
    await $("#viewport.spread").waitFor();
    await inView();
    await $("#typeButton").click();
    await $('[data-flow="page"]').click();
    await key("Escape");
    await inView();
    const turns = await page.evaluate(() => {
      const next = document.getElementById("forward");
      let steps = 0;
      while (!next.disabled && steps < 200) {
        next.click();
        steps++;
      }
      return steps;
    });
    assert.ok(turns > 3 && turns < 200);
    assert.equal(await $("#percent").textContent(), "100%");
    await $("#viewport").focus();
    await key("Shift+Space");
    assert.ok(await $("#forward").isEnabled());
    await key("Control+f");
    await $("#query").fill("Long");
    await key("Enter");
    await key("Shift+F3");
    assert.equal(await $("#matchNumber").textContent(), "1300 / 1300");
    const visible = await $("#paper mark.current").evaluate((n) => {
      const r = n.getBoundingClientRect(),
        paper = document.getElementById("paper").getBoundingClientRect();
      return r.x >= paper.x - 1 && r.right <= paper.right + 1;
    });
    assert.equal(visible, true);
    await $("#endFind").click();
    await $("#typeButton").click();
    await $('[data-flow="scroll"]').click();
    await key("Escape");
    assert.ok(await $("#viewport").evaluate((n) => n.scrollTop > n.scrollHeight * 0.8));
    assert.deepEqual(errors, []);
  });

  test("toolbar, page and pager stay centered and controls never overlap", async (t) => {
    const { page, $, errors } = await session(t, false);
    await $("#chapters button").last().click();
    for (const width of [1600, 1280, 1030, 915, 860, 629, 540, 420, 370, 340]) {
      await page.setViewportSize({ width, height: 690 });
      await page.evaluate(
        () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))
      );
      const measurements = await page.evaluate(() => {
        const box = (s) => document.querySelector(s).getBoundingClientRect();
        const center = (s) => box(s).x + box(s).width / 2;
        const main = center("main");
        return {
          switch: center("#view") - main,
          pager: center(".pager") - main,
          text: center("#paper") - main,
          right: box("#view").right - box("#searchButton").left,
          left: box("#returnLink").right - box("#view").left,
          side: box("#forward").right - box("#readingActions").left,
        };
      });
      for (const metric of ["switch", "pager", "text"])
        assert.ok(
          Math.abs(measurements[metric]) <= 1,
          width + " " + metric + " " + JSON.stringify(measurements)
        );
      for (const metric of ["right", "left", "side"])
        assert.ok(measurements[metric] <= 1, width + " " + metric + " " + JSON.stringify(measurements));
    }
    await $("#book").evaluate((n) => n.click());
    await $("#showRail").click();
    await $("#libraryRail").waitFor();
    await page.keyboard.press("Escape");
    await $("#libraryRail").waitFor({ state: "hidden" });
    assert.deepEqual(errors, []);
  });
};
