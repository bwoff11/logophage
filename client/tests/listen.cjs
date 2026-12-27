"use strict";

const assert = require("node:assert/strict");

// No browser voice or audio device is used. Exercise the same reader and
// disposable books as the other UI tests, including the real selection DOM.
module.exports = (test, session) => {
  async function setup(t, fixture = false) {
    const result = await session(t, fixture);
    const { page, $ } = result;
    await page.addInitScript(() => {
      const speech = new EventTarget();
      const local = [
        { name: "Lucia", lang: "es", voiceURI: "a", localService: true },
        { name: "Jane", lang: "en-GB", voiceURI: "b", localService: true },
      ];
      Object.assign(speech, {
        local,
        spoken: [],
        cancelled: 0,
        getVoices() {
          return [
            { name: "Remote", lang: "en", localService: false, default: true },
            { name: "Unspecified", lang: "en" },
            ...this.local,
          ];
        },
        speak(u) {
          if (!this.local.includes(u.voice) || u.voice.localService !== true) throw Error("Nonlocal voice");
          this.spoken.push(u);
          u.onstart();
        },
        pause() {
          this.paused = true;
        },
        resume() {
          this.paused = false;
        },
        cancel() {
          this.cancelled++;
        },
        end() {
          this.spoken.at(-1).onend({ type: "end" });
        },
      });
      Object.defineProperties(window, {
        speechSynthesis: { value: sessionStorage.unsupported ? undefined : speech },
        SpeechSynthesisUtterance: {
          value: class {
            constructor(text) {
              this.text = text;
            }
          },
        },
      });
    });
    await page.reload();
    await $('[data-block="b1"]').waitFor();
    return result;
  }

  test("read aloud requires an explicitly local voice, including on each continuation", async (t) => {
    const { page, $, errors } = await setup(t);
    await page.evaluate(() => {
      speechSynthesis.saved = speechSynthesis.local;
      speechSynthesis.local = [];
    });
    await $("#listen").click();
    assert.ok(await $("#listenToggle").isDisabled());
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.length), 0);
    await page.evaluate(() => {
      speechSynthesis.local = speechSynthesis.saved;
      speechSynthesis.dispatchEvent(new Event("voiceschanged"));
    });
    assert.deepEqual(await $("#listenVoice option").allTextContents(), ["Lucia · es", "Jane · en-GB"]);
    await $("#listenToggle").click();
    assert.equal(await page.evaluate(() => speechSynthesis.spoken[0].voice.name), "Jane");
    // Removal without a voiceschanged event must still be detected.
    await page.evaluate(() => {
      speechSynthesis.local = [];
      speechSynthesis.end();
    });
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.length), 1);
    assert.ok(await $("#listenToggle").isDisabled());
    assert.equal(await $(".spoken").count(), 0);
    await page.evaluate(() => {
      sessionStorage.unsupported = "yes";
    });
    await page.reload();
    await $('[data-block="b1"]').waitFor();
    assert.ok(await $("#listen").isHidden());
    assert.deepEqual(errors, []);
  });

  test("read aloud starts at the selected text, follows pages and respects manual navigation", async (t) => {
    const { page, $, errors } = await setup(t);
    const first = $('[data-block="b1"]');
    const text = await first.textContent();
    await first.evaluate((node) => {
      const start = node.firstChild.data.indexOf("月");
      getSelection().setBaseAndExtent(node.firstChild, start, node.firstChild, start + 1);
    });
    await $("#listen").click();
    await $("#listenToggle").click();
    assert.equal(await page.evaluate(() => speechSynthesis.spoken[0].text), text.slice(text.indexOf("月")));
    assert.ok(await first.evaluate((el) => el.classList.contains("spoken")));
    await $("#listenToggle").click();
    assert.equal(await $("#listenToggle").textContent(), "Resume");
    assert.equal(await page.evaluate(() => speechSynthesis.paused), true);
    await $("#listenToggle").click();
    assert.equal(await page.evaluate(() => speechSynthesis.paused), false);
    await $("#listenRestart").click();
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.at(-1).text), text);
    await page.evaluate(() => speechSynthesis.spoken[0].onend({ type: "end" }));
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.length), 2);
    await page.evaluate(() => speechSynthesis.end());
    await $('[data-block="b2"].spoken').waitFor();
    assert.match(await page.evaluate(() => speechSynthesis.spoken.at(-1).text), /^(?:🌗)+$/u);
    await $("#forward").click();
    await $('[data-block="b3"]').waitFor();
    assert.ok(await $("#listenPanel").isHidden());
    assert.equal(await $(".spoken").count(), 0);
    assert.equal(await page.evaluate(() => speechSynthesis.cancelled), 2);
    await page.evaluate(() => speechSynthesis.end());
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.length), 3);
    assert.deepEqual(errors, []);
  });

  test("read aloud keeps the chosen voice and pace, follows words and stops at the library", async (t) => {
    const { page, $, errors } = await setup(t, "long");
    await $("#listen").click();
    await $("#listenVoice").selectOption({ index: 0 });
    await $("#listenRate").evaluate((input) => {
      input.value = "1.4";
      input.dispatchEvent(new Event("input"));
      input.dispatchEvent(new Event("change"));
    });
    await $("#listenToggle").click();
    assert.deepEqual(
      await page.evaluate(() => {
        const u = speechSynthesis.spoken[0];
        return [u.voice.name, u.rate];
      }),
      ["Lucia", 1.4]
    );
    await page.keyboard.press("Escape");
    assert.ok(await $("#listenPanel").isHidden());
    await page.evaluate(() => {
      document.getElementById("viewport").scrollTop = 2000;
      speechSynthesis.spoken[0].onboundary({ charIndex: 10 });
    });
    assert.ok(await $("#viewport").evaluate((v) => v.scrollTop < 1000));
    await $("#listen").click();
    await $("#listenStop").click();
    assert.equal(await $(".spoken").count(), 0);
    await $("#listenToggle").click();
    await $("button.home").click();
    await $("#library").waitFor();
    assert.equal(await page.evaluate(() => speechSynthesis.cancelled), 2);
    assert.equal(await $(".spoken").count(), 0);
    assert.deepEqual(errors, []);
  });

  test("read aloud follows reflowed columns until a manual page turn", async (t) => {
    const { page, $, errors } = await setup(t, "long");
    await $("#typeButton").click();
    await $('[data-flow="page"]').click();
    await page.keyboard.press("Escape");
    await $("#listen").click();
    await $("#listenToggle").click();
    const advanced = await $("#paper").evaluate((article) => {
      const start = article.scrollLeft;
      for (let i = 0; i < 20 && article.scrollLeft === start; i++) speechSynthesis.end();
      return article.scrollLeft > start;
    });
    assert.ok(advanced);
    assert.equal(await page.evaluate(() => speechSynthesis.cancelled), 0);
    await $("#forward").click();
    assert.equal(await page.evaluate(() => speechSynthesis.cancelled), 1);
    assert.equal(await $(".spoken").count(), 0);
    assert.deepEqual(errors, []);
  });

  test("read aloud leaves highlights and finder marks intact on voice errors", async (t) => {
    const { page, $, errors } = await setup(t);
    const block = $('[data-block="b1"]');
    const text = await block.textContent();
    await block.evaluate((n) => getSelection().setBaseAndExtent(n.firstChild, 0, n.firstChild, 6));
    await $("#highlight").click();
    await $("#paper .highlight").waitFor();
    await page.keyboard.press("Control+f");
    await $("#query").fill("Rain");
    await $("#results button").click();
    await $("#paper mark.current").waitFor();
    const markup = await block.innerHTML();
    await $("#listen").click();
    await $("#listenToggle").click();
    assert.equal(await page.evaluate(() => speechSynthesis.spoken[0].text), text);
    await page.evaluate(() => speechSynthesis.spoken[0].onerror({ type: "error" }));
    assert.equal(await block.innerHTML(), markup);
    assert.equal(await $(".spoken").count(), 0);
    assert.equal(await $("#listenToggle").textContent(), "Play");
    assert.deepEqual(errors, []);
  });

  test("read aloud leaves narrow windows clear and never speaks in scan view", async (t) => {
    const { page, $, errors } = await setup(t);
    await page.setViewportSize({ width: 420, height: 460 });
    await $("#scanButton").click();
    await $("#listen").click();
    assert.ok(await $("#listenToggle").isDisabled());
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.length), 0);
    await $("#textButton").click();
    await $("#listen").click();
    await $("#listenToggle").click();
    assert.ok(await $("#listenPanel").isHidden());
    assert.equal(await page.evaluate(() => speechSynthesis.spoken.length), 1);
    await $("#scanButton").click();
    assert.equal(await page.evaluate(() => speechSynthesis.cancelled), 1);
    assert.deepEqual(errors, []);
  });
};
