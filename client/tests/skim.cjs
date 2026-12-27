"use strict";

const assert = require("node:assert/strict");

module.exports = (test, session) => {
  test("skim previews do not navigate or persist until one reversible jump", async (t) => {
    const { page, $, errors } = await session(t, false);
    const bar = $("#progress");
    await $('[data-block="b1"]').waitFor();
    const position = () => page.evaluate(() => localStorage.getItem("nou:winter.1:position"));
    const original = await position();
    const { x, y, width, height } = await bar.boundingBox();
    const move = (index, steps = 1) => page.mouse.move(x + (index * width) / 31, y + height / 2, { steps });
    await move(6);
    await $("#skimPreview").waitFor();
    assert.match(await $("#skimPreview small").textContent(), /Page 7 · 19%/);
    assert.equal(await $("#skimPreview strong").textContent(), "Chapter 7");
    assert.equal(await $("#skimPreview p").textContent(), "Snowfall on day 7.");
    assert.equal(await bar.inputValue(), "0");
    assert.ok((await $("#chapterTicks i").count()) > 0);
    await page.mouse.down();
    await move(24, 12);
    assert.equal(await bar.inputValue(), "24");
    assert.match(await bar.getAttribute("aria-valuetext"), /Chapter 25 · Page 25/);
    assert.equal(await $("#skimPreview strong").textContent(), "Chapter 25");
    assert.ok(await $('[data-block="b1"]').isVisible());
    assert.ok(await $("#returnLink").isHidden());
    assert.equal(await position(), original);
    await page.mouse.up();
    await $('[data-block="b25"]').waitFor();
    assert.ok(await $("#viewport:focus").count());
    assert.equal(JSON.parse(await position()).index, 24);
    await page.mouse.click(x + (24 * width) / 31, y + height / 2);
    await page.keyboard.press("Alt+ArrowLeft");
    await $('[data-block="b1"]').waitFor();
    assert.ok(await $("#returnLink").isHidden());
    assert.deepEqual(errors, []);
  });

  test("Escape and pointer cancellation abandon the preview while keyboard steps stay reversible", async (t) => {
    const { page, $, errors } = await session(t, false);
    await $('[data-block="b1"]').waitFor();
    await page.setViewportSize({ width: 420, height: 540 });
    const bar = $("#progress");
    const { x, y, width, height } = await bar.boundingBox();
    await page.mouse.move(x + width - 2, y + height / 2);
    await page.mouse.down();
    const rect = await $("#skimPreview").boundingBox();
    assert.ok(rect.x >= 0 && rect.x + rect.width <= 420);
    await page.keyboard.press("Escape");
    await page.mouse.up();
    assert.ok(await $("#skimPreview").isHidden());
    assert.equal(await bar.inputValue(), "0");
    await bar.evaluate((node) => {
      node.addEventListener(
        "pointerdown",
        (e) => {
          node.dispatchEvent(new PointerEvent("pointercancel", { pointerId: e.pointerId }));
        },
        { once: true }
      );
    });
    await page.mouse.click(x + width / 2, y + height / 2);
    assert.equal(await bar.inputValue(), "0");
    assert.ok(await $("#returnLink").isHidden());
    await bar.focus();
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    assert.ok(await $("#skimPreview").isVisible());
    await page.keyboard.down("ArrowRight");
    await page.keyboard.down("ArrowRight");
    await page.keyboard.up("ArrowRight");
    assert.equal(await bar.inputValue(), "2");
    assert.match(await bar.getAttribute("aria-valuetext"), /Chapter 3 · Page 3/);
    await page.keyboard.press("Alt+ArrowLeft");
    await $('[data-block="b1"]').waitFor();
    assert.ok(await $("#returnLink").isHidden());
    assert.deepEqual(errors, []);
  });
};
