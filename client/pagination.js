"use strict";

// Reflow a chapter into columns and move the viewport over them. Column
// numbers are temporary. Persistence and navigation always use book anchors.
const pagination = (() => {
  let count = 1,
    stride = 0,
    column = 0,
    last = 0,
    starts = [];
  let lastWheel = 0,
    touch;
  const active = () => mode === "text" && vp.classList.contains("paged");
  function columnAt(rect) {
    const x = rect.left - paper.getBoundingClientRect().left + paper.scrollLeft;
    return Math.max(0, Math.floor((x + 1) / stride));
  }
  function measure() {
    const gap = parseFloat(getComputedStyle(paper).columnGap);
    stride = (paper.getBoundingClientRect().width + gap) / count;
    starts = rendered.leaves.map((leaf) =>
      columnAt(leaf.getClientRects()[0] || leaf.getBoundingClientRect())
    );
    const rects = rendered.leaves.at(-1).getClientRects();
    last = rects.length ? columnAt(rects[rects.length - 1]) : 0;
  }
  function configure(point) {
    const enabled = settings.flow === "page" || settings.flow === "spread";
    const wide = settings.flow === "spread" && vp.clientWidth >= Math.max(820, settings.font * 35);
    vp.classList.toggle("paged", enabled);
    vp.classList.toggle("spread", wide);
    if (!enabled) {
      paper.scrollLeft = 0;
      return false;
    }
    vp.scrollTo(0, 0);
    paper.style.paddingBottom = "";
    count = wide ? 2 : 1;
    paper.style.setProperty("--plate-height", Math.max(60, paper.clientHeight - 48) + "px");
    const target = anchorRect(point.anchor);
    measure();
    const desired = target ? columnAt(target) : starts[point.index - rendered.first];
    show(desired, point.index);
    return true;
  }
  function indexFor(first) {
    if (!first) return rendered.first;
    let i = 0;
    while (i + 1 < starts.length && starts[i + 1] < first) i++;
    if (starts[i + 1] === first) i++;
    return rendered.first + i;
  }
  function show(wanted, index) {
    column = Math.floor(Math.min(last, Math.max(wanted, 0)) / count) * count;
    paper.scrollLeft = column * stride;
    $("selection").hidden = true;
    const target = index ?? indexFor(column);
    if (target !== at) display(target);
    $("back").disabled = column === 0 && rendered.first === 0;
    $("forward").disabled = column + count > last && rendered.last === pages.length - 1;
  }
  function step(direction) {
    if (!active()) {
      go(at + direction);
      return;
    }
    narrator.navigate();
    const target = column + direction * count;
    if (target < 0 || target > last) {
      const next = target < 0 ? rendered.first - 1 : rendered.last + 1;
      if (!pages[next]) return;
      go(next);
      if (target >= 0) return;
      show(last);
    } else {
      show(target);
    }
    remember();
  }
  function reveal(rect) {
    if (!active() || !rect) return;
    const target = columnAt(rect);
    if (target < column || target >= column + count) {
      show(target);
      remember();
    }
  }
  function anchor() {
    if (!column && at === rendered.first) return;
    const leaf = rendered.leaves[at - rendered.first];
    for (const field of leaf.querySelectorAll("[data-block],[data-footnote]")) {
      const parts = field.getClientRects();
      if (!parts.length || columnAt(parts[parts.length - 1]) < column) continue;
      const nodes = textNodes(field);
      let offset = 0;
      while (nodes.nextNode()) {
        const n = nodes.currentNode;
        if (!n.length) continue;
        if (columnAt(characterRect(n, n.length - 1)) < column) {
          offset += n.length;
          continue;
        }
        let left = 0,
          right = n.length - 1;
        while (left < right) {
          const mid = (left + right) >>> 1;
          if (columnAt(characterRect(n, mid)) < column) left = mid + 1;
          else right = mid;
        }
        return readingAnchor(field, offset + left, 12);
      }
    }
  }
  function progress() {
    let edge = at - rendered.first;
    const end = column + count;
    while (edge + 1 < starts.length && starts[edge + 1] < end) edge++;
    const width = Math.max(1, (starts[edge + 1] ?? last + 1) - starts[edge]);
    return {
      through: rendered.first + edge + Math.min(1, (end - starts[edge]) / width),
      finished: rendered.last === pages.length - 1 && end > last,
    };
  }
  function reflow() {
    if (!active() || !rendered) return;
    measure();
    show(column, at);
    remember();
  }
  paper.addEventListener("toggle", reflow, true);
  paper.addEventListener("focusin", (event) => {
    if (active()) reveal(event.target.getClientRects()[0]);
  });
  vp.addEventListener(
    "wheel",
    (event) => {
      if (!active() || event.ctrlKey || event.metaKey) return;
      const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
      event.preventDefault();
      const now = performance.now(),
        paused = now - lastWheel > 140;
      lastWheel = now;
      if (paused && Math.abs(delta) >= 1) step(Math.sign(delta));
    },
    { passive: false }
  );
  vp.addEventListener(
    "touchstart",
    (event) => {
      touch = event.touches.length === 1 ? event.touches[0] : null;
    },
    { passive: true }
  );
  vp.addEventListener(
    "touchend",
    (event) => {
      if (active() && touch && getSelection().isCollapsed) {
        const end = event.changedTouches[0];
        const dx = touch.clientX - end.clientX;
        if (Math.abs(dx) > 50 && Math.abs(dx) > 2 * Math.abs(touch.clientY - end.clientY))
          step(Math.sign(dx));
      }
      touch = null;
    },
    { passive: true }
  );
  function visible(rect) {
    const target = columnAt(rect);
    return target >= column && target < column + count;
  }
  return { active, configure, step, reveal, anchor, progress, reflow, visible };
})();

function revealPassage(target) {
  const detail = target.closest("details");
  if (detail && !detail.open) {
    detail.open = true;
    pagination.reflow();
  }
  if (pagination.active()) pagination.reveal(target.getClientRects()[0]);
  else target.scrollIntoView({ block: "center" });
}
