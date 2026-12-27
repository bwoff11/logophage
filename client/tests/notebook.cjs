"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

function write(dir, name, notes) {
  fs.writeFileSync(
    path.join(dir, "books", name + ".nou.notes.jsonl"),
    notes.map((n) => JSON.stringify(n) + "\n").join("")
  );
}
function winter(id, block, quote, text = "") {
  return { id, color: "gold", text, citations: [{ edition: "winter.1", block, quote }] };
}

module.exports = (test, session) => {
  test("shelf notes search matches quotes and notes, preserving the exact result, filters and reading state", async (t) => {
    const { page, $, dir, errors } = await session(t, true);
    const common = { edition: "last-crossing.en.1", block: "b2", quote: "Stay" };
    write(dir, "crossing", [
      { id: "one", color: "iris", text: "", citations: [{ ...common, suffix: ". Stay" }] },
      {
        id: "two",
        color: "mint",
        text: "🌒".repeat(180) + " <i>Rain + $?</i>",
        citations: [{ ...common, prefix: "Stay. " }],
      },
    ]);
    const long = winter("one", "b1", "Before", "Stay late");
    long.citations.push({ edition: "winter.1", block: "b25", quote: "Snowfall" });
    write(dir, "winter", [long]);
    await page.reload();
    await $("#scope").selectOption("notes");
    const items = $("#passageList button[data-note]");
    await items.nth(2).waitFor();
    assert.equal(await $(".passageGroup").count(), 2);
    const second = $('#passageList button[data-note="two"]');
    assert.equal(await second.getAttribute("data-color"), "mint");
    assert.ok((await second.innerText()).length < 200);
    await $("#librarySearch").fill("rain + $?");
    await second.locator(".noteBody mark").waitFor();
    assert.equal(await second.locator("i").count(), 0);
    assert.equal(await second.locator(".noteBody mark").textContent(), "Rain + $?");
    await $("#showFilters").click();
    await $("#filterStatus").selectOption("unread");
    await $("#filterAuthor").selectOption("A. Example");
    await $("#librarySearch").fill("sTaY");
    await second.locator(".noteQuote mark").waitFor();
    assert.equal(await items.count(), 2);
    await second.click();
    await $('#paper [data-note="two"]').waitFor();
    await page.keyboard.press("Alt+ArrowLeft");
    await page.waitForFunction(() => document.activeElement.dataset.note === "two");
    assert.equal(await $("#scope").inputValue(), "notes");
    assert.equal(await $("#librarySearch").inputValue(), "sTaY");
    assert.equal(await $("#filterAuthor").inputValue(), "A. Example");
    assert.equal(await $("#filterStatus").inputValue(), "unread");
    assert.deepEqual(
      await page.evaluate(() =>
        ["position", "lastRead", "status"].map((key) =>
          JSON.parse(localStorage.getItem("nou:last-crossing.en.1:" + key))
        )
      ),
      [null, null, null]
    );
    await $("#filterAuthor").selectOption("");
    await $("#librarySearch").fill("snowfall");
    await items.filter({ hasText: "Snowfall" }).click();
    await page.waitForFunction(() => document.getElementById("where").textContent === "Page 25");
    await $('#paper [data-block="b25"] [data-note="one"]').waitFor();
    assert.deepEqual(errors, []);
  });

  test("shelf notes revalidate changed and deleted results before jumping, even for an open book", async (t) => {
    const { page, $, dir, errors } = await session(t, true);
    write(dir, "winter", [winter("old", "b1", "Before", "Original")]);
    await page.reload();
    await $("#scope").selectOption("passages");
    await $("#librarySearch").fill("Snowfall");
    await $(".passageGroup button").first().click();
    await $("#paper mark.current").first().waitFor();
    await $("#book").click();
    await $("#librarySearch").fill("");
    const requests = [];
    page.on("request", (r) => {
      const url = new URL(r.url());
      if (url.pathname.startsWith("/notes/")) requests.push(url.pathname);
    });
    await $("#scope").selectOption("notes");
    const item = $("#passageList button[data-note]");
    await item.waitFor();
    assert.deepEqual(requests, ["/notes/@winter.1"]);
    await item.click();
    await $('#paper [data-note="old"]').waitFor();
    assert.ok(await $("#findSteps").isHidden());
    await page.keyboard.press("Alt+ArrowLeft");
    await item.waitFor();
    write(dir, "winter", [winter("old", "b25", "Snowfall", "Updated")]);
    await item.click();
    await item.filter({ hasText: "Updated" }).waitFor();
    assert.ok(await $("#library").isVisible());
    await item.click();
    await $('#paper [data-block="b25"] [data-note="old"]').waitFor();
    await $('#paper [data-note="old"]').click();
    assert.equal(await $("#noteText").inputValue(), "Updated");
    await $("#noteText").fill("Edited in the reader");
    await $("#saveNote").click();
    await $("#noteDialog").waitFor({ state: "hidden" });
    await page.keyboard.press("Alt+ArrowLeft");
    await item.filter({ hasText: "Edited in the reader" }).waitFor();
    write(dir, "winter", []);
    await item.click();
    await $("#passageSummary").filter({ hasText: "No saved highlights" }).waitFor();
    assert.equal(await item.count(), 0);
    assert.ok(await $("#library").isVisible());
    assert.deepEqual(errors, []);
  });

  test("shelf notes discard cancelled requests and skip a damaged notebook", async (t) => {
    const { page, $, dir, errors } = await session(t, true);
    write(dir, "crossing", [{ broken: true }]);
    write(dir, "winter", [winter("valid", "b1", "Before")]);
    await page.reload();
    let release;
    const gate = new Promise((resolve) => (release = resolve));
    await page.route(
      "**/notes/@last-crossing.en.1",
      async (route) => {
        await gate;
        await route.continue();
      },
      { times: 1 }
    );
    const loading = page.waitForRequest("**/notes/@last-crossing.en.1");
    await $("#scope").selectOption("notes");
    await loading;
    const aborted = page.waitForEvent("requestfailed", (r) =>
      r.url().endsWith("/notes/@last-crossing.en.1")
    );
    await $("#stopPassages").click();
    release();
    await aborted;
    await $("#passageSummary").filter({ hasText: "Search stopped" }).waitFor();
    assert.equal(await $(".passageGroup").count(), 0);
    await $("#librarySearch").fill("Before");
    await $('#passageList button[data-note="valid"]').waitFor();
    assert.equal(await $(".passageGroup").count(), 1);
    assert.match(await $("#passageSummary").textContent(), /Couldn’t read 1/);
    await $("#scope").selectOption("titles");
    assert.ok(await $("#passages").isHidden());
    assert.deepEqual(errors, []);
  });

  test("large notebooks load in batches and return to later highlights", async (t) => {
    const { page, $, dir, errors } = await session(t, true);
    const notes = [];
    for (let i = 4; i <= 32; i++) {
      notes.push(winter("a" + i, "b" + i, "Snowfall"), winter("b" + i, "b" + i, "day"));
    }
    write(dir, "winter", notes);
    await page.reload();
    await $("#scope").selectOption("notes");
    await $("#moreBooks").waitFor();
    const items = $("#passageList button[data-note]");
    assert.ok((await items.count()) < notes.length);
    await $("#moreBooks").click();
    await $("#moreBooks").waitFor({ state: "hidden" });
    const last = items.nth(notes.length - 1);
    await last.waitFor();
    const id = await last.getAttribute("data-note");
    await last.click();
    await $('#paper [data-note="' + id + '"]').waitFor();
    await page.keyboard.press("Alt+ArrowLeft");
    await page.waitForFunction((id) => document.activeElement.dataset.note === id, id);
    assert.equal(await items.count(), notes.length);
    assert.deepEqual(errors, []);
  });
};
