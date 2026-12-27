"use strict";

// Keep one utterance in flight. Only decoded block text reaches a voice,
// never labels, notes, markup or the surrounding reader.
const narrator = (() => {
  const inactive = { stop() {}, navigate() {}, paint() {} };
  let synth;
  try {
    synth = window.speechSynthesis;
    if (!synth?.getVoices || !synth.speak || !synth.cancel || !window.SpeechSynthesisUtterance)
      return inactive;
  } catch {
    return inactive;
  }

  const trigger = $("listen");
  icons.listen = "M3 10v4m4-8v12m5-16v20m5-15v10m4-7v4";
  trigger.append(icon("listen"));
  trigger.hidden = false;
  const control = (tag, name, label) => {
    const node = el(tag, "", label);
    node.id = "listen" + name;
    return node;
  };
  const panel = control("section", "Panel"),
    header = el("header"),
    close = button("", () => hide(true));
  panel.hidden = true;
  panel.setAttribute("aria-label", "Read aloud");
  close.setAttribute("aria-label", "Close read aloud controls");
  close.append(icon("close"));
  header.append(el("h2", "", "Read aloud"), close);
  const voice = control("select", "Voice"),
    voicesLabel = el("label", "", "On-device voice");
  voicesLabel.append(voice);
  const rate = control("input", "Rate"),
    pace = el("label", "", "Speed"),
    speed = el("output");
  Object.assign(rate, { type: "range", min: "0.6", max: "2", step: "0.1", value: load("listenRate", 1) });
  rate.oninput = () => {
    speed.textContent = rate.value + "×";
    rate.setAttribute("aria-valuetext", speed.textContent);
  };
  rate.oninput();
  pace.htmlFor = rate.id;
  pace.append(speed, rate);
  const actions = el("div", "actions"),
    play = control("button", "Toggle", "Play");
  const restart = control("button", "Restart"),
    end = control("button", "Stop", "Stop");
  restart.title = "Restart paragraph";
  restart.setAttribute("aria-label", restart.title);
  restart.append(icon("refresh"));
  play.className = "primary";
  actions.append(play, restart, end);
  const status = control("div", "Status");
  status.setAttribute("role", "status");
  panel.append(header, voicesLabel, pace, actions, status);
  trigger.after(panel);

  let cursor,
    utterance,
    marked,
    selection,
    timer,
    turning = false;
  const voiceId = (v) => JSON.stringify([v.voiceURI, v.name, v.lang]);
  function localVoices() {
    try {
      return synth.getVoices().filter((v) => v.localService === true);
    } catch {
      return [];
    }
  }
  function refresh() {
    const voices = localVoices(),
      preferred = cursor?.voice || load("listenVoice", "");
    const language = book?.lang?.toLowerCase().split("-")[0];
    const match = voices.find((v) => voiceId(v) === preferred);
    const pick = match || voices.find((v) => v.lang.toLowerCase().split("-")[0] === language) || voices[0];
    voice.replaceChildren();
    for (const v of voices) {
      const option = el("option", "", v.name + " · " + v.lang);
      option.value = voiceId(v);
      voice.append(option);
    }
    if (pick) voice.value = voiceId(pick);
    else voice.append(el("option", "", "No local voices"));
    voice.disabled = !pick;
    if (cursor && !match) finish("Voice unavailable. Choose another local voice.");
    else update();
  }
  function update(message) {
    const hint = !pages?.[at]
      ? "Open a book to listen."
      : mode !== "text"
        ? "Switch to Text to listen."
        : voice.disabled
          ? "Install a voice in your system settings."
          : "";
    play.disabled = !!hint;
    rate.disabled = voice.disabled;
    restart.disabled = end.disabled = !cursor;
    play.textContent = !cursor ? "Play" : cursor.paused ? "Resume" : "Pause";
    trigger.classList.toggle("listening", !!cursor);
    trigger.title = cursor ? "Read aloud · " + (cursor.paused ? "Paused" : "Playing") : "Read aloud";
    trigger.setAttribute("aria-label", trigger.title);
    const page = pages?.[cursor ? blocks[cursor.index]?.page : at];
    const text = message || hint || (!cursor && selection ? "From selected text" : "Page " + page?.label);
    if (status.textContent !== text) status.textContent = text;
  }
  function selected() {
    const s = getSelection();
    if (!s?.rangeCount || s.isCollapsed) return;
    const range = s.getRangeAt(0);
    if (!paper.contains(range.commonAncestorContainer)) return;
    const c = selectionCitations(range)[0];
    if (!c) return;
    const prefix = c.prefix || "";
    const char = blockIndex.get(c.block).text.indexOf(prefix + c.quote + (c.suffix || "")) + prefix.length;
    return { block: c.block, char };
  }
  function hide(focus = false) {
    panel.hidden = true;
    selection = null;
    trigger.setAttribute("aria-expanded", "false");
    if (focus) trigger.focus({ preventScroll: true });
  }
  function discard() {
    clearTimeout(timer);
    if (!utterance) return;
    utterance = null; // Ignore late boundary, error and end events after cancellation.
    try {
      synth.cancel();
      if (synth.paused) synth.resume();
    } catch {
      /* The host may have already shut down the voice. */
    }
  }
  function finish(message) {
    discard();
    cursor = null;
    selection = null;
    paint();
    update(message);
    if (message && panel.hidden) toast(message);
  }
  function stop() {
    if (cursor) finish();
    if (!panel.hidden) hide();
  }
  function paint() {
    const b = cursor && blocks[cursor.index];
    const node = b && paper.querySelector('[data-block="' + b.id + '"]');
    if (node === marked) return;
    marked?.classList.remove("spoken");
    marked = node;
    marked?.classList.add("spoken");
  }
  function reveal() {
    if (!marked) return;
    const nodes = textNodes(marked);
    let n = cursor.char;
    while (nodes.nextNode()) {
      const node = nodes.currentNode;
      if (n >= node.length) {
        n -= node.length;
        continue;
      }
      const rect = characterRect(node, n);
      if (typeof pagination !== "undefined" && pagination.active()) pagination.reveal(rect);
      else {
        const view = vp.getBoundingClientRect();
        if (rect.top < view.top || rect.bottom > view.bottom)
          vp.scrollTop += rect.top - view.top - view.height * 0.24;
      }
      return;
    }
  }
  function nextBlock() {
    for (; cursor.index < blocks.length; cursor.index++, cursor.char = 0) {
      const b = blocks[cursor.index];
      if (!b.text || cursor.char >= b.text.length || (!cursor.char && b.text.trim() === "*")) continue;
      while (cursor.char < b.text.length && /\s/.test(b.text[cursor.char])) cursor.char++;
      if (cursor.char === b.text.length) continue;
      if (b.role === "figure" && !paper.querySelector('details[open] [data-block="' + b.id + '"]'))
        continue;
      if (!rendered || b.page < rendered.first || b.page > rendered.last) {
        turning = true;
        try {
          go(b.page);
        } finally {
          turning = false;
        }
      }
      paint();
      if (marked && !marked.closest("details:not([open]),[hidden]")) return b;
    }
  }
  // Keep requests short, prefer a sentence or word break and never split a
  // surrogate pair in long unspaced runs.
  function phrase(text, start) {
    const part = text.slice(start, start + 240);
    if (start + part.length === text.length) return part;
    const stop =
      Math.max(...[". ", "? ", "! ", "。", "！", "？", "\n"].map((c) => part.lastIndexOf(c))) + 1;
    const space = part.lastIndexOf(" ") + 1;
    return part.slice(
      0,
      stop > 50 ? stop : space > 0 ? space : part.length - Number(/[\uD800-\uDBFF]$/.test(part))
    );
  }
  function failed() {
    finish("The local voice could not read this passage.");
  }
  function watch(delay) {
    clearTimeout(timer);
    timer = setTimeout(failed, delay);
  }
  function speak() {
    if (!cursor || cursor.paused) return;
    if (mode !== "text" || !$("library").hidden || cursor.book !== book) return stop();
    // Re-enumerate immediately before every request. A removed voice must
    // never turn into a request for the platform's default voice.
    const local = localVoices().find((v) => voiceId(v) === cursor.voice);
    if (!local) {
      refresh();
      if (cursor) finish("Voice unavailable.");
      return;
    }
    const b = nextBlock();
    if (!b) return finish("End of text.");
    const start = cursor.char,
      text = phrase(b.text, start);
    try {
      const u = new SpeechSynthesisUtterance(text);
      u.voice = local;
      if (u.voice !== local || u.voice.localService !== true) return failed();
      u.lang = local.lang;
      u.rate = Number(rate.value);
      utterance = u;
      u.onboundary = (e) => {
        if (
          utterance !== u ||
          cursor.paused ||
          !Number.isInteger(e.charIndex) ||
          e.charIndex < 0 ||
          e.charIndex >= text.length
        )
          return;
        cursor.char = start + e.charIndex;
        reveal();
      };
      u.onend = u.onerror = (e) => {
        if (utterance !== u) return;
        clearTimeout(timer);
        utterance = null;
        if (cursor.paused) return;
        if (e.type === "error") return failed();
        cursor.char = start + text.length;
        speak();
      };
      u.onstart = () => {
        if (utterance === u && !cursor.paused) watch(180000);
      };
      watch(12000);
      update();
      reveal();
      synth.speak(u);
    } catch {
      failed();
    }
  }
  play.onclick = () => {
    if (!cursor) {
      const anchor = selection || captureAnchor();
      const first = blockIndex.get(anchor?.block) || pages[at].blocks[0];
      cursor = { book, index: first.order, char: anchor?.char || 0, voice: voice.value, paused: false };
      selection = null;
    } else {
      cursor.paused = !cursor.paused;
      clearTimeout(timer);
      if (utterance) {
        try {
          if (cursor.paused) synth.pause();
          else {
            watch(180000);
            synth.resume();
          }
        } catch {
          discard();
        }
      }
    }
    if (!cursor) return;
    if (utterance || cursor.paused) update();
    else speak();
    if (cursor && !cursor.paused && mobile.matches) hide(true);
  };
  end.onclick = () => finish();
  restart.onclick = () => {
    discard();
    cursor.char = 0;
    cursor.paused = false;
    speak();
  };
  voice.onchange = rate.onchange = (e) => {
    if (e.target === voice) save("listenVoice", voice.value);
    else save("listenRate", Number(rate.value));
    if (cursor) {
      discard();
      cursor.voice = voice.value;
      speak();
    }
  };
  trigger.onpointerdown = () => {
    if (panel.hidden) selection = selected();
  };
  trigger.onclick = () => {
    if (!panel.hidden) return hide();
    selection ||= selected();
    panel.hidden = false;
    trigger.setAttribute("aria-expanded", "true");
    refresh();
    (play.disabled ? close : play).focus({ preventScroll: true });
  };
  function outside(e) {
    if (!panel.hidden && !panel.contains(e.target) && !trigger.contains(e.target)) hide();
  }
  document.addEventListener("pointerdown", outside);
  document.addEventListener("focusin", outside);
  document.addEventListener(
    "keydown",
    (e) => {
      if (!panel.hidden && e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        hide(true);
      }
    },
    true
  );
  synth.addEventListener?.("voiceschanged", () => {
    if (cursor || !panel.hidden) refresh();
  });
  addEventListener("pagehide", stop);
  return {
    stop,
    paint,
    navigate() {
      if (!turning) stop();
    },
  };
})();
