"use strict";

const assert = require("node:assert/strict");

module.exports = (test, session, selectText) => {
  const active = (page) => page.evaluate(() => document.activeElement.id);
  const frame = (page) =>
    page.evaluate(
      () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    );

  test("the library and reader share the rail, logo, saved width and compact drawer", async (t) => {
    const { page, $, errors } = await session(t, true);
    const geometry = (id) =>
      $(id).evaluate((rail) => {
        const box = (el) => {
          const { x, y, width, height } = el.getBoundingClientRect();
          return [x, y, width, height];
        };
        return [box(rail), box(rail.querySelector(".home")), box(rail.querySelector(".home img"))];
      });
    await $("#libraryRail").waitFor();
    const handle = $("#libraryRail .divider");
    const box = await handle.boundingBox();
    const drag = box.x + box.width / 2;
    await page.mouse.move(drag, 140);
    await page.mouse.down();
    await page.mouse.move(drag + 60, 140, { steps: 4 });
    await page.mouse.up();
    const adjusted = await geometry("#libraryRail");
    assert.ok(adjusted[0][2] > 300);
    const winter = $('.volume[title="The Winter Reading Room"]');
    await winter.click();
    await $("#library").waitFor({ state: "hidden" });
    assert.deepEqual(await geometry("#shelf"), adjusted);
    const readerGrip = $("#shelf .divider");
    await readerGrip.focus();
    await page.keyboard.press("ArrowLeft");
    assert.equal(await $("#where").textContent(), "Page 1");
    assert.equal((await geometry("#shelf"))[0][2], adjusted[0][2] - 8);
    await page.reload();
    await $("#paper .block").first().waitFor();
    assert.equal((await geometry("#shelf"))[0][2], adjusted[0][2] - 8);
    await page.setViewportSize({ width: 901, height: 820 });
    await frame(page);
    await frame(page);
    assert.equal(await readerGrip.getAttribute("aria-valuemax"), "306");
    await page.setViewportSize({ width: 1020, height: 820 });
    await frame(page);
    assert.equal(await readerGrip.getAttribute("aria-valuemax"), "347");
    await page.setViewportSize({ width: 1380, height: 820 });
    await frame(page);
    assert.equal(await readerGrip.getAttribute("aria-valuemax"), "380");
    await readerGrip.focus();
    await page.keyboard.press("Enter");
    for (const width of [1600, 1360, 1024, 901, 900, 420, 340]) {
      await page.setViewportSize({ width, height: width < 600 ? 460 : 820 });
      await frame(page);
      if (width <= 900) await $("#panel").click();
      const reading = await geometry("#shelf");
      await $("button.home").click();
      if (width <= 900) await $("#showRail").click();
      const library = await geometry("#libraryRail");
      assert.deepEqual(reading, library, "sidebar geometry changed at " + width);
      assert.equal(!!library[0][2], true);
      if (width <= 900) await $("#hideRail").click();
      await winter.click();
      await $("#library").waitFor({ state: "hidden" });
    }
    assert.deepEqual(errors, []);
  });

  test("typing a title, returning to a result, chapter and font choice work from the keyboard", async (t) => {
    const { page, $, errors } = await session(t, true);
    const key = (k) => page.keyboard.press(k);
    await $("#library").waitFor();
    await key("Control+f");
    await $("#librarySearch").fill("north");
    await key("ArrowDown");
    assert.equal(await page.locator(":focus").getAttribute("title"), "The Winter Reading Room");
    await key("Escape");
    assert.equal(await $("#librarySearch").inputValue(), "");
    await $("#librarySearch").fill("north");
    await key("Enter");
    await $("#paper .block").first().waitFor();
    await key("l");
    assert.equal(await $("#librarySearch").inputValue(), "north");
    await key("Escape");
    assert.equal(await $(".volume:visible").count(), 2);
    await key("Escape");
    await $("#library").waitFor({ state: "hidden" });
    await $("#panel").click();
    await $("#panel").focus();
    await key("Enter");
    assert.equal(await active(page), "contents");
    await $("#chapters button").nth(1).click();
    assert.equal(await active(page), "viewport");
    await key("Space");
    assert.ok(await $("#viewport").evaluate((n) => n.scrollTop > 0));
    await $("#pin").click();
    assert.equal(await active(page), "viewport");
    await key("Space");
    assert.ok((await $("#pin").getAttribute("aria-pressed")) === "true");
    await key("Control+g");
    await $("#pageField").fill("8");
    await key("Enter");
    assert.equal(await active(page), "viewport");
    await $("#typeButton").click();
    await page.getByRole("dialog", { name: "Reading settings" }).waitFor();
    for (const name of [/Font size/, /Line spacing/, /Text width/])
      assert.ok(await page.getByRole("slider", { name }).isVisible());
    assert.ok(
      (await $("#paper").boundingBox()).x + (await $("#paper").boundingBox()).width <=
        (await $("#settings").boundingBox()).x
    );
    await $("#face").click();
    await $("#fontLicenses").click();
    await page.waitForFunction(() =>
      document.querySelector("#licenseText").textContent.includes("Literata")
    );
    assert.match(await $("#licenseText").textContent(), /Geist Project Authors/);
    await key("Escape");
    assert.equal(await active(page), "fontLicenses");
    await $("#fontSearch").fill("winter");
    await $('#fontList button[data-family="Winter Serif"]').waitFor();
    await key("ArrowDown");
    assert.equal(await page.locator(":focus").getAttribute("data-family"), "Winter Serif");
    await key("Enter");
    assert.equal(await $("#face").textContent(), "Winter Serif");
    await $("#resetType").click();
    assert.equal(await $("#face").textContent(), "Literata");
    await key("Escape");
    assert.equal(await active(page), "viewport");
    assert.deepEqual(errors, []);
  });

  test("Enter selects a whole search match across styles for keyboard highlighting", async (t) => {
    const { page, $, errors } = await session(t, true);
    await $("#librarySearch").fill("Last Crossing");
    await page.keyboard.press("Enter");
    await $("#paper .block").first().waitFor();
    await page.keyboard.press("Control+f");
    await $("#query").fill("Stay. Stay.");
    await page.keyboard.press("Enter");
    await $("#viewport:focus").waitFor();
    assert.ok((await $("#paper mark.current").count()) > 1);
    await page.keyboard.press("Enter");
    await $("#highlight:focus").waitFor();
    assert.equal(await page.evaluate(() => getSelection().toString()), "Stay. Stay.");
    await page.keyboard.press("Enter");
    await $("#paper .highlight").first().waitFor();
    await $("#viewport:focus").waitFor();
    assert.equal(
      await $("#paper .highlight").evaluateAll((marks) => marks.map((n) => n.textContent).join("")),
      "Stay. Stay."
    );
    assert.deepEqual(errors, []);
  });
  test("mixed import batches keep the first available Open button in the visible queue", async (t) => {
    const { page, $, errors } = await session(t, "empty");
    await page.setViewportSize({ width: 420, height: 460 });
    await $("#chooseFirst:focus").waitFor();
    const files = Array.from({ length: 6 }, (_, i) => ({
      name: "Empty-" + i + ".txt",
      mimeType: "text/plain",
      buffer: Buffer.alloc(0),
    }));
    files.push({
      name: "Tide.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("The sea was very far away."),
    });
    await $("#fileInput").setInputFiles(files);
    await $("#runImport:focus").waitFor();
    await page.keyboard.press("Enter");
    await page.getByRole("heading", { name: "Import results" }).waitFor();
    const target = $("#queue button:focus");
    await target.waitFor();
    const list = await $("#queue").boundingBox(),
      button = await target.boundingBox();
    assert.ok(button.y >= list.y - 1 && button.y + button.height <= list.y + list.height + 1);
    await page.keyboard.press("Enter");
    await $("#paper .block").first().waitFor();
    assert.deepEqual(errors, []);
  });

  test("selection actions and unsaved notes survive keyboard navigation and dismissal", async (t) => {
    const { page, $, errors } = await session(t, false);
    const key = (k) => page.keyboard.press(k);
    const block = $('[data-block="b1"]');
    await block.waitFor();
    await selectText(block, "Before");
    await $("#selection").waitFor();
    await key("Tab");
    assert.equal(await active(page), "highlight");
    await key("Escape");
    assert.equal(await active(page), "viewport");
    assert.ok(await $("#selection").isHidden());
    await selectText(block, "Before");
    await $("#selection").waitFor();
    await page.setViewportSize({ width: 420, height: 460 });
    await frame(page);
    const box = await $("#selection").boundingBox();
    if (box) assert.ok(box.x >= 0 && box.x + box.width <= 420);
    await selectText(block, "After");
    await $("#addNote").click();
    await $("#noteText").fill("Do not lose this draft.");
    await key("Escape");
    await $("#keepDraft").waitFor();
    await key("Escape");
    assert.equal(await active(page), "noteText");
    assert.equal(await $("#noteText").inputValue(), "Do not lose this draft.");
    await page.mouse.click(3, 3);
    await $("#keepDraft").click();
    await key("Control+Enter");
    await $("#noteDialog").waitFor({ state: "hidden" });
    await $(".highlight").click();
    await $("#noteText").fill("Discard me");
    await $("#noteDialog header button").click();
    await $("#discardDraft").click();
    await $(".highlight").click();
    assert.equal(await $("#noteText").inputValue(), "Do not lose this draft.");
    await key("Escape");
    await selectText(block, "Before");
    await $('#highlightChoices [data-color="mint"]').click();
    await $('.highlight[data-color="mint"]').waitFor();
    assert.deepEqual(errors, []);
  });

  test("one collection editor retains membership through filtering, cancellation and rename", async (t) => {
    const { page, $, errors } = await session(t, true);
    await $(".firstCollection").click();
    await $("#collectionName").fill("Study");
    for (const term of ["crossing", "north"]) {
      await $("#membershipFilter").fill(term);
      await $("#membershipList input:visible").check();
    }
    assert.equal(await $("#membershipCount").textContent(), "2 selected");
    await $("#collectionSave").click();
    assert.equal(await $(".volume:visible").count(), 2);
    await $("#manageCollection").click();
    await $("#membershipList input:visible").first().uncheck();
    await page.keyboard.press("Escape");
    await $("#manageCollection").click();
    assert.equal(await $("#membershipList input:checked").count(), 2);
    await $("#membershipFilter").fill("north");
    await $("#membershipList input:visible").uncheck();
    await $("#collectionName").fill("Selected");
    await $("#collectionSave").click();
    assert.equal(await $(".volume:visible").getAttribute("title"), "Last Crossing");
    await page.reload();
    await $("#collections button").click();
    assert.equal(await $("#shelfName").textContent(), "Selected");
    assert.equal(await $("#collections button").evaluate((b) => b === document.activeElement), true);
    assert.equal(await $(".volume:visible").count(), 1);
    assert.deepEqual(errors, []);
  });

  test("returning to a deep shelf keeps the selected book in view", async (t) => {
    const { page, $, errors } = await session(t, "many");
    await $("#layout").click();
    const target = $(".volume").nth(29);
    await target.scrollIntoViewIfNeeded();
    await target.click();
    await $("#paper .block").first().waitFor();
    await page.keyboard.press("l");
    await $("#library").waitFor();
    assert.equal(await target.evaluate((n) => n === document.activeElement), true);
    assert.equal(
      await target.evaluate((n) => {
        const r = n.getBoundingClientRect();
        return (
          r.top >= document.querySelector(".shelfHeader").getBoundingClientRect().bottom &&
          r.bottom <= innerHeight
        );
      }),
      true
    );
    assert.deepEqual(errors, []);
  });

  test("search stays put as the reading card, results, filters and scrollbar change", async (t) => {
    const { page, $, errors } = await session(t, true);
    await $('.volume[title="The Winter Reading Room"]').click();
    await $("#paper .block").first().waitFor();
    await page.keyboard.press("l");
    await $("#resumeCard button").waitFor();
    for (const width of [1440, 1090, 850, 620, 340]) {
      await page.setViewportSize({ width, height: width > 900 ? 810 : 540 });
      await frame(page);
      const input = $("#librarySearch");
      const origin = await input.boundingBox();
      const positions = () =>
        Promise.all(["#showFilters", "#sortOrder", "#sort"].map((id) => $(id).boundingBox()));
      const targets = await positions();
      await input.fill("unlikely to exist");
      assert.ok(await $("#resumeCard").isHidden());
      assert.ok(await $("#empty").isVisible());
      assert.deepEqual(await input.boundingBox(), origin);
      await $("#showFilters").click();
      assert.deepEqual(await input.boundingBox(), origin);
      await $("#showFilters").click();
      await $("#scope").selectOption("passages");
      assert.deepEqual(await positions(), targets);
      assert.ok(await $("#shelfLayout").isHidden());
      assert.deepEqual(await input.boundingBox(), origin);
      await $("#scope").selectOption("titles");
      await input.fill("");
      assert.ok(await $("#resumeCard button").isVisible());
      assert.deepEqual(await input.boundingBox(), origin);
      assert.ok(await $("#library").evaluate((n) => n.scrollWidth === n.clientWidth));
    }
    assert.deepEqual(errors, []);
  });

  test("list headings and grid order agree, including after a reload and with pinned books", async (t) => {
    const { page, $, errors } = await session(t, true);
    const first = () => $(".volume:visible").first().getAttribute("title");
    await $("#layout").click();
    assert.equal(await first(), "Last Crossing");
    await $('#listHead [data-order="title"]').click();
    assert.equal(await first(), "The Winter Reading Room");
    await $("#gridMode").click();
    await page.reload();
    await $(".volume").first().waitFor();
    assert.equal(await first(), "The Winter Reading Room");
    await $(".volume").last().click({ button: "right" });
    await $("#menuPin").click();
    assert.equal(await first(), "Last Crossing");
    await $("#sortOrder").click();
    await $("#layout").click();
    await $('#listHead [data-order="author"]').click();
    assert.equal(await first(), "Last Crossing");
    assert.equal(await $("#sort").inputValue(), "author");
    await $('.volume[title="The Winter Reading Room"]').click();
    await $("#paper .block").first().waitFor();
    await page.keyboard.press("l");
    await $("#titles.list").waitFor();
    const date = await $('.volume[title="The Winter Reading Room"] time').getAttribute("datetime");
    assert.ok(Number.isFinite(Date.parse(date)));
    assert.deepEqual(errors, []);
  });

  test("opening pages remain searchable and a collapsed sidebar still offers the library", async (t) => {
    const { page, $, errors } = await session(t, "opening");
    const nav = $("#chapters details");
    await nav.waitFor();
    assert.equal(await nav.evaluate((n) => n.open), false);
    await $("#chapterFilter").fill("Publisher");
    assert.equal(await nav.evaluate((n) => n.open), true);
    assert.equal(await $("#chapters button:visible").count(), 1);
    await page.keyboard.press("Enter");
    assert.equal(await $("#where").textContent(), "Page 2");
    assert.equal(await nav.evaluate((n) => n.open), false);
    await $("#chapters summary").click();
    assert.equal(await $("#chapters details button:visible").count(), 3);
    await $("#panel").click();
    await $("#quickHome").click();
    await $("#library").waitFor();
    assert.deepEqual(errors, []);
  });

  test("pinning and returning to a filtered shelf never strand keyboard focus", async (t) => {
    const { page, $, errors } = await session(t, "many");
    const selected = $('.volume[title="Crossing 25"]');
    await selected.focus();
    await page.keyboard.press("Shift+F10");
    await $("#menuPin").click();
    assert.ok(await selected.evaluate((n) => n === document.activeElement));
    await $("#showFilters").click();
    await $("#filterStatus").selectOption("unread");
    await selected.focus();
    await page.keyboard.press("Enter");
    await $("#paper .block").first().waitFor();
    await page.keyboard.press("l");
    assert.equal(await active(page), "librarySearch");
    assert.deepEqual(errors, []);
  });

  test("custom colors keep a route back to readable defaults", async (t) => {
    const { page, $, errors } = await session(t, false);
    await $("#typeButton").click();
    const setColor = (id, hex) =>
      $(id).evaluate((node, color) => {
        node.value = color;
        node.dispatchEvent(new Event("input"));
      }, hex);
    const color = (id, property = "color") => $(id).evaluate((n, k) => getComputedStyle(n)[k], property);
    await setColor("#cRail", "#ffffff");
    const surface = await color("#settings", "backgroundColor");
    await setColor("#cAccent", "#ffffff");
    assert.equal(await color("#settings", "backgroundColor"), surface);
    for (const hex of ["#ffffff", "#777777", "#000000"]) {
      await setColor("#cPage", hex);
      await setColor("#cInk", hex);
      assert.match(await $("#contrast").textContent(), /Low contrast/);
      assert.equal(await color("#paper"), await color("#settings", "backgroundColor"));
      assert.notEqual(await color("#resetTheme"), await color("#settings", "backgroundColor"));
      assert.notEqual(await color("#settings"), await color("#settings", "backgroundColor"));
    }
    await $("#resetTheme").click();
    assert.doesNotMatch(await $("#contrast").textContent(), /Low contrast/);
    assert.equal(await $("#cPage").inputValue(), "#fdfbf6");
    await page.keyboard.press("Escape");
    assert.deepEqual(errors, []);
  });

  test("compact toolbars fit both history controls, search and the current page", async (t) => {
    const { page, $, errors } = await session(t, false);
    await $("#chapters button").nth(2).click();
    await $("#paper a.internal").first().click();
    await $("#returnLink").click();
    await $("#panel").click();
    await $("#readingStats").click();
    const check = async () => {
      for (const width of [621, 470, 420, 415, 375, 320]) {
        await page.setViewportSize({ width, height: 510 });
        await frame(page);
        const overlaps = await page.evaluate(() => {
          const found = [];
          for (const selector of [
            "#tools .actions > button, #view, #findSteps",
            "#readingStats, footer .pager, #readingActions",
          ]) {
            const boxes = Array.from(document.querySelectorAll(selector))
              .map((n) => ({ name: n.id || n.className, box: n.getBoundingClientRect() }))
              .filter(({ box }) => box.width)
              .sort((a, b) => a.box.x - b.box.x);
            for (const [i, { name, box }] of boxes.entries()) {
              if (box.left < 0 || box.right > innerWidth || box.left < boxes[i - 1]?.box.right - 0.5)
                found.push(name);
            }
          }
          return found;
        });
        assert.deepEqual(overlaps, [], "Overlapping controls at " + width);
      }
    };
    await $("#forwardLink").waitFor();
    await check();
    await page.keyboard.press("Control+f");
    await $("#query").fill("🌗");
    await page.keyboard.press("Enter");
    await page.keyboard.press("Shift+F3");
    await $("#findSteps").waitFor();
    // A result can share the bar with both navigation controls after a jump.
    await page.evaluate(() => {
      document.getElementById("forwardLink").hidden = false;
      document.getElementById("matchNumber").textContent = "1075871 / 1189453";
    });
    await check();
    assert.deepEqual(errors, []);
  });

  test("an unavailable profile keeps the current place in memory and recovers on the next save", async (t) => {
    const { page, $, errors } = await session(t, true);
    const winter = $('.volume[title="The Winter Reading Room"]');
    await winter.click();
    await $("#paper .block").first().waitFor();
    assert.ok(await page.getByRole("button", { name: /The Winter Reading Room Ada North/ }).isVisible());
    assert.ok(await page.getByRole("button", { name: /Logophage.*Open library/ }).isVisible());
    const persisted = () =>
      page.evaluate(() => JSON.parse(localStorage.getItem("nou:winter.1:position")).index);
    await page.waitForFunction(() => localStorage.getItem("nou:winter.1:position"));
    assert.equal(await persisted(), 0);
    await page.evaluate(() => {
      const write = Storage.prototype.setItem;
      Storage.prototype.setItem = function (key, value) {
        if (key === "nou:winter.1:position" && !window.spaceAvailable)
          throw new DOMException("Profile full", "QuotaExceededError");
        write.call(this, key, value);
      };
    });
    await $("#chapters button").nth(7).click();
    await $("#typeButton[aria-describedby=profileWarning]").waitFor();
    await $("#typeButton").click();
    assert.match(await $("#profileWarning").innerText(), /storage is full or blocked/);
    await page.keyboard.press("Escape");
    await $("#book").click();
    await $('.volume[title="Last Crossing"]').click();
    await $("#library").waitFor({ state: "hidden" });
    await $("#book").click();
    await winter.click();
    await $("#library").waitFor({ state: "hidden" });
    assert.equal(await $("#where").textContent(), "Page 8");
    assert.equal(await persisted(), 0);
    await page.evaluate(() => {
      window.spaceAvailable = true;
    });
    await $("#forward").click();
    await $("#typeButton[aria-describedby=profileWarning]").waitFor({ state: "detached" });
    assert.equal(await persisted(), 8);
    await page.reload();
    await $("#paper .block").first().waitFor();
    assert.equal(await $("#where").textContent(), "Page 9");
    assert.deepEqual(errors, []);
  });

  test("a failed bookmark index write leaves the saved text anchors unchanged", async (t) => {
    const { page, $, errors } = await session(t, false);
    await $("#pin").click();
    const snapshot = () =>
      page.evaluate(() => ["bookmarks", "spots"].map((key) => localStorage.getItem("nou:winter.1:" + key)));
    const saved = await snapshot();
    assert.deepEqual(JSON.parse(saved[0]), [0]);
    await page.evaluate(() => {
      const write = Storage.prototype.setItem;
      Storage.prototype.setItem = function (key, value) {
        if (key === "nou:winter.1:bookmarks") throw new DOMException("Profile full", "QuotaExceededError");
        write.call(this, key, value);
      };
    });
    await $("#pin").click();
    assert.match(await $("#toast").innerText(), /Could not save bookmarks/);
    assert.equal(await $("#pin").getAttribute("aria-pressed"), "true");
    assert.deepEqual(await snapshot(), saved);
    await $("#forward").click();
    await $("#pin").click();
    assert.equal(await $("#pin").getAttribute("aria-pressed"), "false");
    assert.deepEqual(await snapshot(), saved);
    await page.reload();
    await $("#saved").click();
    await $("#bookmarks button").click();
    assert.equal(await $("#where").textContent(), "Page 1");
    assert.deepEqual(errors, []);
  });

  test("history steps forward after Back and drops the old branch on a new jump", async (t) => {
    const { page, $, errors } = await session(t, false);
    const key = (k) => page.keyboard.press(k);
    await $("#chapters button").nth(2).click();
    await $("#paper a.internal").first().click();
    const width = (await $("#shelf").boundingBox()).width;
    await $("#shelf .divider").focus();
    await key("Alt+ArrowLeft");
    assert.equal(await $("#where").textContent(), "Page 3");
    assert.equal((await $("#shelf").boundingBox()).width, width);
    assert.ok(await $("#forwardLink").isVisible());
    await key("Alt+ArrowRight");
    assert.equal(await $("#where").textContent(), "Page 15");
    await $("#returnLink").click();
    await $("#chapters button").nth(7).click();
    assert.ok(await $("#forwardLink").isHidden());
    assert.equal(await $("#where").textContent(), "Page 8");
    assert.deepEqual(errors, []);
  });
};
