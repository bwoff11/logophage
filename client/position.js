"use strict";
// Text offsets are UTF-16 offsets in the decoded block, never in UI labels.
// A text anchor survives line wrapping. Page and scroll offset are the fallback.
const pane = $("readingPane");
let compare = false,
  positionTimer,
  stablePosition,
  textBeforeScan;
let layoutSize, stableScroll;

function sizeKey() {
  return [pane.clientWidth, pane.clientHeight, innerWidth, innerHeight].join("/");
}

function textNodes(field) {
  return document.createTreeWalker(field, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) =>
      node.parentElement.closest(".speaker") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  });
}
function characterRect(node, i) {
  const range = document.createRange();
  range.setStart(node, i);
  range.setEnd(node, Math.min(i + 1, node.length));
  return range.getBoundingClientRect();
}
function readingAnchor(field, char, y) {
  return field.dataset.footnote
    ? { footnote: field.dataset.footnote, char, y }
    : { block: field.dataset.block, char, y };
}
function captureAnchor() {
  if (!rendered || mode !== "text" || !pages?.[at]) return;
  if (pagination.active()) return pagination.anchor();
  if (vp.scrollTop <= offset(at) + 1) return;
  const leaf = rendered.leaves[at - rendered.first];
  if (!leaf) return;
  const { top, bottom } = vp.getBoundingClientRect();
  const line = top + Math.min(16, settings.font / 2);
  for (const field of leaf.querySelectorAll("[data-block],[data-footnote]")) {
    const rect = field.getBoundingClientRect();
    if (rect.bottom < line || !rect.height) continue;
    if (rect.top >= bottom) break;
    const nodes = textNodes(field);
    let count = 0;
    while (nodes.nextNode()) {
      const node = nodes.currentNode;
      if (!node.length) continue;
      if (characterRect(node, node.length - 1).bottom < line) {
        count += node.length;
        continue;
      }
      // Binary search the line at the top, even for a chapter in one paragraph.
      let left = 0,
        right = node.length - 1;
      while (left < right) {
        const mid = (left + right) >>> 1;
        if (characterRect(node, mid).bottom < line) left = mid + 1;
        else right = mid;
      }
      const y = characterRect(node, left).top - top;
      return readingAnchor(field, count + left, y);
    }
  }
}
function anchorRect(anchor, openNotes = true) {
  if (!anchor) return;
  const record = anchor.footnote ? footnotes.get(anchor.footnote) : blockIndex.get(anchor.block);
  if (!record || record.page !== at) return;
  const kind = anchor.footnote ? "footnote" : "block";
  const field = paper.querySelector("[data-" + kind + '="' + record.id + '"]');
  if (!field) return;
  const nodes = textNodes(field);
  let n = anchor.char;
  if (!Number.isSafeInteger(n) || n < 0) return;
  while (nodes.nextNode()) {
    const node = nodes.currentNode;
    if (n < node.length) {
      const details = field.closest("details");
      if (details && !details.open) {
        if (!openNotes) return;
        details.open = true;
      }
      return characterRect(node, n);
    }
    n -= node.length;
  }
}
function locationNow() {
  return {
    index: at,
    mode,
    offset: mode === "text" && rendered && !pagination.active() ? vp.scrollTop - offset(at) : 0,
    anchor: captureAnchor(),
  };
}
function keepPlace(change) {
  const point =
    mode === "text" && pages?.[at] && rendered
      ? stablePosition?.index === at && (sizeKey() !== layoutSize || vp.scrollTop === stableScroll)
        ? stablePosition
        : locationNow()
      : null;
  change();
  if (point) {
    if (layoutSize !== sizeKey()) updateComparison();
    restoreLayout(point);
  }
}
function restoreLayout(point) {
  if (!point || mode !== "text" || !rendered || at !== point.index) return;
  place(point);
  remember(false, point.anchor);
}
function place(point) {
  if (pagination.configure(point)) return;
  const rect = anchorRect(point.anchor);
  padEnd();
  if (rect) vp.scrollTop += rect.top - vp.getBoundingClientRect().top - point.anchor.y;
  else vp.scrollTop = offset(at) + point.offset;
  $("back").disabled = at === 0;
  $("forward").disabled = at === pages.length - 1;
}
function padEnd() {
  // Make the last short page independently addressable at the top.
  const height = paper.offsetHeight - (parseFloat(paper.style.paddingBottom) || 0);
  paper.style.paddingBottom = Math.max(0, offset(rendered.last) + vp.clientHeight - height) + "px";
}
function offset(index) {
  if (index === rendered.first) return 0;
  return Math.max(0, rendered.leaves[index - rendered.first].offsetTop - 28);
}
function savePosition() {
  clearTimeout(positionTimer);
  if (!pages?.[at] || !$("library").hidden) return;
  if (
    !stablePosition ||
    stablePosition.index !== at ||
    stablePosition.mode !== mode ||
    (mode === "text" && vp.scrollTop !== stableScroll && layoutSize === sizeKey())
  )
    stablePosition = locationNow();
  const percent = Number($("percent").textContent.replace("%", ""));
  save(book.id + ":position", {
    ...stablePosition,
    total: pages.length,
    percent,
    finished: percent === 100,
    section: pages[at].section.title,
    compare,
    text: mode === "scan" && textBeforeScan?.index === at ? textBeforeScan : undefined,
  });
}
function remember(defer = false, anchor) {
  if (!pages?.[at]) return;
  layoutSize = sizeKey();
  stableScroll = vp.scrollTop;
  stablePosition = anchor
    ? { index: at, mode, offset: pagination.active() ? 0 : vp.scrollTop - offset(at), anchor }
    : locationNow();
  bookmarks.sync(stablePosition);
  const total = pages.length;
  let finished = at === total - 1;
  let fraction = 1;
  if (pagination.active()) {
    const page = pagination.progress();
    fraction = page.through - at;
    finished = page.finished;
  } else if (mode === "text") {
    const end = at === rendered.last ? paper.lastElementChild.offsetTop : offset(at + 1);
    const visible = vp.scrollTop + vp.clientHeight;
    fraction = Math.min(1, Math.max(0, (visible - offset(at)) / Math.max(1, end - offset(at))));
    finished = finished && end <= visible + 1;
  }
  const percent = finished ? 100 : Math.max(1, Math.min(99, Math.round(((at + fraction) * 100) / total)));
  $("percent").textContent = percent + "%";
  readingProgress(at + fraction);
  clearTimeout(positionTimer);
  if (defer) positionTimer = setTimeout(savePosition, 120);
  else savePosition();
}
let readThrough = 0;
function readingProgress(through) {
  readThrough = through;
  const readout = settings.readout || "percent";
  const page = pages[Math.min(pages.length - 1, Math.max(0, Math.ceil(through) - 1))];
  const visible = page.firstWord + (page.endWord - page.firstWord) * (through - page.index);
  const remaining = (end) => Math.max(0, Math.round((end - visible) / 240));
  function duration(minutes) {
    if (minutes < 1) return "<1 min";
    return minutes < 60 ? minutes + " min" : Math.floor(minutes / 60) + " h " + (minutes % 60) + " min";
  }
  const chapter = duration(remaining(page.section.endWord));
  const volume = duration(remaining(pages.at(-1).endWord));
  const summary = chapter + " in chapter · " + volume + " in book";
  const button = $("readingStats");
  button.title = summary + " · Estimated at 240 words per minute. Click to change display.";
  button.setAttribute("aria-label", $("percent").textContent + " · " + button.title);
  $("percent").hidden = readout !== "percent";
  $("timeLeft").hidden = readout === "percent";
  $("timeLeft").textContent =
    through >= pages.length
      ? "Finished"
      : readout === "chapter"
        ? chapter + " in chapter"
        : volume + " in book";
}
$("readingStats").onclick = () => {
  const next = { percent: "chapter", chapter: "book", book: "percent" };
  settings.readout = next[settings.readout || "percent"];
  save("settings", settings);
  readingProgress(readThrough);
};
function updateComparison() {
  const p = pages?.[at];
  const visible = !!(p?.source && compare && mode === "text" && pane.clientWidth >= 830);
  $("comparison").hidden = !visible;
  pane.classList.toggle("comparing", visible);
  // A full-page figure can be the same image as the comparison scan.
  // Use its existing selectable transcript on the left and keep manual
  // disclosure choices when returning to a single pane.
  if (rendered && !!rendered.comparing !== visible) {
    rendered.comparing = visible;
    for (const details of paper.querySelectorAll(".pageReplica details")) {
      if (visible && !details.open) {
        details.dataset.autoOpen = "";
        details.open = true;
      } else if (!visible && "autoOpen" in details.dataset) {
        details.open = false;
        delete details.dataset.autoOpen;
      }
    }
  }
  pressed("compareButton", visible);
  pressed("textButton", !visible && mode === "text");
  pressed("scanButton", mode === "scan");
  $("compareButton").disabled = !p?.source;
  if (!visible) return;
  const url = imageURL(p.source.asset);
  const img = $("comparisonImage");
  if (img.getAttribute("src") !== url) img.src = url;
  img.alt = "Printed page " + p.label;
  const caution = p.source.status === "uncertain";
  $("scanLabel").classList.toggle("caution", caution);
  $("scanLabel").textContent = "Page " + p.label + (caution ? " · Check transcript" : "");
}
function display(index) {
  const former = pages[at]?.section;
  const p = pages[index];
  at = index;
  $("back").disabled = index === 0;
  $("forward").disabled = index === pages.length - 1;
  skim.update(index);
  $("where").textContent = p.label.length > 8 ? p.label : (p.source ? "Page " : "Loc. ") + p.label;
  $("where").title = (p.source ? "Go to page" : "Go to location") + " (Ctrl+G)";
  $("chapterTitle").textContent = p.section.title;
  $("scanButton").disabled = !p.source;
  updateComparison();
  $("scanButton").title =
    p.source?.status === "uncertain"
      ? "Check the uncertain transcript against the scan"
      : "View printed page";
  if (former !== p.section) {
    former?.link?.removeAttribute("aria-current");
    p.section.link?.setAttribute("aria-current", "true");
    follow();
  }
}

function go(index, y = 0, anchor) {
  if (!pages[index]) return;
  narrator.navigate();
  cancelAnimationFrame(pendingFrame);
  pendingFrame = 0;
  $("selection").hidden = true;
  const page = pages[index];
  if (!page.source) mode = "text";
  const scan = mode === "scan";
  $("scan").hidden = !scan;
  paper.hidden = scan;
  if (!scan && (!rendered || index < rendered.first || index > rendered.last)) render(index);
  display(index);
  if (scan) {
    vp.classList.remove("paged", "spread");
    resetZoom($("scan"));
    $("facsimile").src = imageURL(page.source.asset);
    $("facsimile").alt = "Scanned page " + page.label;
    $("scanHeading").textContent = page.section.title + " · " + $("facsimile").alt;
    vp.scrollTo(0, 0);
  } else {
    place({ index, offset: y, anchor });
  }
  remember(false, scan ? undefined : anchor);
}
function setMode(newMode, index = at) {
  if (newMode === "scan" && mode === "text" && rendered) textBeforeScan = locationNow();
  const restore =
    newMode === "text" && mode === "scan" && textBeforeScan?.index === index ? textBeforeScan : null;
  mode = newMode;
  go(index, restore?.offset || 0, restore?.anchor);
}
function viewText(withScan) {
  if (mode === "scan") {
    compare = withScan;
    setMode("text");
  } else {
    keepPlace(() => {
      compare = withScan;
      updateComparison();
    });
  }
}
function scrollState() {
  pendingFrame = 0;
  if (!rendered || mode !== "text" || pagination.active() || !$("library").hidden) return;
  if (layoutSize !== sizeKey()) {
    resizeReader();
    return;
  }
  if (vp.scrollTop === stableScroll) return;
  let i = rendered.first,
    end = rendered.last;
  const top = vp.scrollTop + 1;
  while (i < end) {
    const mid = Math.ceil((i + end) / 2);
    if (offset(mid) <= top) i = mid;
    else end = mid - 1;
  }
  if (i !== at) display(i);
  remember(true);
}
vp.addEventListener(
  "scroll",
  () => {
    if (!pendingFrame && mode === "text" && !pagination.active())
      pendingFrame = requestAnimationFrame(scrollState);
  },
  { passive: true }
);

$("compareButton").onclick = () => viewText(true);
$("textButton").onclick = () => viewText(false);
$("scanButton").onclick = () => {
  if (mode !== "scan") setMode("scan");
};
$("expandScan").onclick = () => {
  $("detailImage").src = $("comparisonImage").src;
  $("detailImage").alt = $("comparisonImage").alt;
  resetZoom($("imageDialog"));
  $("imageDialog").showModal();
  $("imageDetail").scrollTo(0, 0);
};
function resizeReader() {
  if (!pages?.[at] || mode !== "text" || !rendered || layoutSize === sizeKey()) return;
  updateComparison();
  if (stablePosition?.index === at) restoreLayout(stablePosition);
  else padEnd();
}
new ResizeObserver(resizeReader).observe(pane);
addEventListener("resize", resizeReader);
addEventListener("pagehide", savePosition);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) savePosition();
});
