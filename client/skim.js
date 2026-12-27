"use strict";

// A preview is deliberately separate from a reading position. Moving the
// pointer never renders another chapter, stops narration or writes progress.
const skim = (() => {
  const bar = $("progress"),
    ticks = $("chapterTicks"),
    preview = $("skimPreview"),
    label = el("small"),
    title = el("strong"),
    excerpt = el("p");
  title.dir = excerpt.dir = "auto";
  preview.append(label, title, excerpt);
  let pointer = null,
    repeated = false,
    shown;

  function point(index) {
    return pages.length > 1 ? (index / (pages.length - 1)) * 100 : 100;
  }
  function caption(page) {
    const place = page.label.length > 8 ? page.label : (page.source ? "Page " : "Location ") + page.label;
    return pages.length === 1 ? place : place + " · " + Math.round(point(page.index)) + "%";
  }
  function sync(index) {
    const page = pages[index];
    bar.valueAsNumber = index;
    bar.style.setProperty("--pos", point(index) + "%");
    bar.setAttribute("aria-valuetext", page.section.title + " · " + caption(page));
  }
  function update(index) {
    if (pointer === null && pages?.[index]) sync(index);
  }
  function show(index) {
    if (bar.disabled || !pages?.[index]) return;
    const page = pages[index];
    if (shown !== page) {
      const block = page.blocks.find((b) => b.role !== "heading" && b.text);
      const text = block?.text || page.blocks.find((b) => b.alt)?.alt || "";
      const start = text
        .slice(0, 160)
        .replace(/[\uD800-\uDBFF]$/, "")
        .replace(/\s+/gu, " ")
        .trim();
      excerpt.textContent = text.length > 160 ? start.replace(/\s+\S{1,16}$/u, "") + "…" : start;
      excerpt.hidden = !start;
      title.textContent = page.section.title;
      label.textContent = caption(page);
      $("scrubber").style.setProperty("--point", point(index) + "%");
      shown = page;
    }
    preview.hidden = false;
  }
  function move(event) {
    if (bar.disabled || !pages || (pointer !== null && event.pointerId !== pointer)) return;
    if (pointer === null && (event.buttons || event.pointerType === "touch")) return;
    const rect = bar.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
    const index = Math.round(ratio * (pages.length - 1));
    if (pointer !== null && index !== bar.valueAsNumber) sync(index);
    show(index);
  }
  function commit() {
    const index = bar.valueAsNumber;
    if (index === at || !pages?.[index]) return;
    if (!repeated) beforeJump();
    go(index);
  }
  function cancel() {
    preview.hidden = true;
    repeated = false;
    if (pointer === null) return;
    const id = pointer;
    pointer = null;
    if (bar.hasPointerCapture(id)) bar.releasePointerCapture(id);
    update(at);
  }

  // Capture the gesture ourselves so release outside the rail works and
  // Escape can abandon the drag without a native range change on mouseup.
  bar.onpointerdown = (event) => {
    if (bar.disabled || pointer !== null || !event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    pointer = event.pointerId;
    repeated = false;
    bar.setPointerCapture(pointer);
    bar.focus({ preventScroll: true });
    move(event);
  };
  bar.onpointerenter = bar.onpointermove = move;
  bar.onpointerleave = () => {
    if (pointer === null) preview.hidden = true;
  };
  bar.onpointerup = (event) => {
    if (event.pointerId !== pointer) return;
    move(event);
    pointer = null;
    preview.hidden = true;
    commit();
    vp.focus({ preventScroll: true });
  };
  bar.onlostpointercapture = bar.onpointercancel = (event) => {
    if (event.pointerId !== pointer) return;
    cancel();
    vp.focus({ preventScroll: true });
  };
  bar.onblur = cancel;
  addEventListener("blur", cancel);
  bar.onfocus = () => {
    if (pointer === null && bar.matches(":focus-visible")) show(at);
  };
  bar.onkeydown = (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      cancel();
      vp.focus({ preventScroll: true });
    } else if (pointer !== null) event.preventDefault();
    else repeated = event.repeat;
  };
  bar.onkeyup = () => {
    repeated = false;
  };
  bar.oninput = () => {
    if (pointer !== null) return;
    commit();
    show(at);
  };

  function markChapters() {
    ticks.replaceChildren();
    const width = bar.clientWidth;
    if (!width || !sections || pages.length < 2) return;
    // Keep distinct boundaries at least 14px apart even in a dense index.
    const gap = Math.max(1 / 72, 14 / width) * 100;
    let last = 0;
    for (const section of sections) {
      const x = point(section.start);
      if (x - last < gap || x > 100 - gap) continue;
      const tick = el("i");
      tick.style.left = x + "%";
      ticks.append(tick);
      last = x;
    }
  }
  new ResizeObserver(markChapters).observe(bar);
  function reset() {
    cancel();
    shown = undefined;
    markChapters();
  }
  return { reset, update };
})();
