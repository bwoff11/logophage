"use strict";
let books = [],
  book,
  bookIndex,
  sections,
  sectionMap,
  pages,
  blocks,
  blockIndex,
  at,
  rendered,
  dimensions;
let requestNumber = 0;
let mode = "text",
  pendingFrame = 0;
function sidebar(show) {
  const leaving = $("shelf").contains(document.activeElement);
  keepPlace(() => document.body.classList.toggle("closed", !show));
  pressed("panel", false);
  $("panel").setAttribute("aria-expanded", String(show));
  if (!mobile.matches) save("sidebar", show);
  document.querySelector("main").inert = !$("library").hidden || (mobile.matches && show);
  if (show) follow();
  if (mobile.matches && show) $("closeShelf").focus({ preventScroll: true });
  else if (leaving && !show) $("panel").focus({ preventScroll: true });
}
function follow() {
  const nav = $("chapters"),
    current = nav.querySelector('[aria-current="true"]');
  if (!current || current.hidden || !nav.clientHeight) return;
  const active = current.closest("details:not([open])")?.querySelector("summary") || current;
  const top = active.getBoundingClientRect().top - nav.getBoundingClientRect().top;
  if (top < 0 || top + active.offsetHeight > nav.clientHeight) nav.scrollTop += top - nav.clientHeight / 3;
}
function tab(active) {
  for (const [control, list] of [
    ["contents", "chapters"],
    ["saved", "bookmarks"],
    ["noted", "notes"],
  ]) {
    $(list).hidden = control !== active;
    pressed(control, control === active);
  }
  $("chapterSearch").hidden = active !== "contents" || sections.length < 12;
  if (active === "contents") follow();
}
function filterChapters() {
  const term = normalizeTitle($("chapterFilter").value.trim());
  let matches = 0;
  for (const section of sections) {
    if (!section.link) continue;
    section.link.hidden = !normalizeTitle(section.title).includes(term);
    if (!section.link.hidden) matches++;
  }
  const nav = $("chapters");
  const opening = nav.querySelector("details");
  if (opening) {
    if (term) {
      opening.dataset.wasOpen ??= String(opening.open);
      opening.hidden = !opening.querySelector("button:not([hidden])");
      opening.open = !opening.hidden;
    } else if ("wasOpen" in opening.dataset) {
      opening.hidden = false;
      opening.open = opening.dataset.wasOpen === "true";
      delete opening.dataset.wasOpen;
    }
  }
  nav.querySelector("p")?.remove();
  if (!matches) nav.append(el("p", "", "No matching chapters."));
  if (!term) follow();
  else nav.scrollTop = 0;
}
$("chapterFilter").oninput = filterChapters;
$("chapterFilter").onkeydown = (event) => {
  const field = $("chapterFilter");
  if (event.key === "Escape" && (field.value || !mobile.matches)) {
    event.preventDefault();
    field.value = "";
    filterChapters();
    if (!mobile.matches) vp.focus({ preventScroll: true });
    return;
  }
  const first = $("chapters").querySelector(
    ":scope > button:not([hidden]), details[open] button:not([hidden])"
  );
  if (!first) return;
  if (event.key === "Enter") {
    event.preventDefault();
    first.click();
    vp.focus({ preventScroll: true });
  }
  if (event.key === "ArrowDown") {
    event.preventDefault();
    first.focus();
  }
};
function buildContents() {
  const nav = $("chapters");
  nav.replaceChildren();
  // Keep the original order and full labels. Only group pages with
  // unambiguous boundaries, a cover followed by an early contents section.
  const first = sections.findIndex((section) => section.role === "contents");
  let opening;
  if (sections[0].role === "cover" && first >= 3 && first <= 10) {
    opening = el("details", "opening");
    const summary = el("summary", "", "Opening pages");
    summary.prepend(icon("right"));
    opening.append(summary);
    nav.append(opening);
  }
  for (const [i, section] of sections.entries()) {
    if (!pages[section.start]) continue;
    section.link = navItem(
      opening && i < first ? opening : nav,
      section.title,
      section.start,
      section.level
    );
  }
}
function navItem(list, title, index, level = 0) {
  const b = button("", () => {
    if (mobile.matches) sidebar(false);
    if (index !== at) beforeJump();
    if ($("chapterFilter").value) {
      $("chapterFilter").value = "";
      filterChapters();
    }
    if (pages[index].section.role === "contents") mode = "text";
    go(index);
    vp.focus({ preventScroll: true });
  });
  b.style.paddingLeft = 11 + Math.min(40, level * 14) + "px";
  b.title = title;
  const caption = el("span", "", title);
  caption.dir = "auto";
  if (list === $("chapters")) {
    const prefix = title.match(/^chapter\s+(\d{1,4}|[IVXLCDM]{1,7})\b[.:—–-]?\s+(?=\S)/iu);
    if (prefix) {
      caption.textContent = title.slice(prefix[0].length);
      b.append(el("span", "chapterNumber", prefix[1]));
    }
  }
  b.append(caption, el("small", "", pages[index].label));
  list.append(b);
  return b;
}
function fullLink(block) {
  if (!block || block.role === "figure" || block.role === "heading") return;
  return block.marks?.find((m) => m.role === "link" && m.quote.trim() === block.text?.trim())?.to;
}
// A source page can link just the printed folios, leaving the dot leaders
// in the transcript. Expand the hit area only for a series of confirmed
// page links. Never infer a destination from the text on the page.
function printedContents(page) {
  const rows = [];
  let leaders = false;
  for (const b of page.blocks) {
    if (b.role !== "paragraph" || b.marks?.length !== 1 || !b.text || b.text.length > 512) continue;
    const mark = b.marks[0];
    if (mark.role !== "link" || mark.suffix || !b.text.endsWith(" " + mark.quote)) continue;
    const label = pages[sectionMap.get(mark.to)?.start]?.label;
    if (label !== mark.quote || !/^(?:[0-9]+|[IVXLCDM]+)$/i.test(label)) continue;
    const number = b.text.length - label.length;
    if (b.text.indexOf((mark.prefix || "") + label) + (mark.prefix || "").length !== number) continue;
    const prefix = b.text.slice(0, number).trimEnd();
    const title = prefix.replace(/\s[.·…][\s.·…]*[.·…]$/u, "").trimEnd();
    if (!title) continue;
    if (title.length !== prefix.length) leaders = true;
    rows.push([b, { to: mark.to, end: title.length, number }]);
  }
  if (rows.length < 2 || (!leaders && page.section.role !== "contents")) return;
  for (const [b, entry] of rows) b.entry = entry;
  const heading = page.blocks[page.blocks.indexOf(rows[0][0]) - 1];
  if (heading?.role === "paragraph" && /^(chapter|section|part) page$/i.test(heading.text))
    heading.columnLabels = true;
}
const footnotes = new Map();
function parse(data) {
  footnotes.clear();
  sections = [];
  pages = [];
  blocks = [];
  blockIndex = new Map();
  dimensions = data.dimensions;
  const nodes = new Map();
  sectionMap = nodes;
  let current, last;
  for (const r of data.records) {
    if (r.type === "edition") {
      if (r.id !== book.id || r.nou !== "0.1") throw Error("Unsupported Noumenon edition.");
    } else if (r.type === "section") {
      const parent = nodes.get(r.parent);
      r.level = parent ? parent.level + 1 : 0;
      r.lang ||= parent?.lang || book.lang;
      r.credits ||= parent?.credits || book.credits;
      r.title ||=
        r.role === "section" ? book.title : r.role[0].toUpperCase() + r.role.slice(1).replaceAll("-", " ");
      r.start = pages.length;
      nodes.set(r.id, r);
      sections.push(r);
    } else if (r.type === "block") {
      const s = nodes.get(r.parent);
      if (!s) throw Error("A passage has no section.");
      if (
        !current ||
        current.section !== s ||
        r.source?.page !== current.source?.page ||
        (!r.source && current.blocks.length >= 14 && (!fullLink(r) || fullLink(r) !== fullLink(last)))
      ) {
        current = {
          index: pages.length,
          section: s,
          source: r.source,
          blocks: [],
          label: r.source?.label || String(pages.length + 1),
        };
        pages.push(current);
      }
      r.order = blocks.length;
      current.blocks.push(r);
      blocks.push(r);
      blockIndex.set(r.id, r);
      r.page = current.index;
      r.notes = [];
      last = r;
    } else if (r.type === "note" && last?.id === r.target.block) {
      r.page = last.page;
      footnotes.set(r.id, r);
      last.notes.push(r);
    } else throw Error("Invalid record in reading order.");
  }
  if (!pages.length) throw Error("No readable pages found.");
  let wordOffset = 0;
  for (const p of pages) {
    if (p.source) printedContents(p);
    p.firstWord = wordOffset;
    for (const b of p.blocks) {
      // An estimate for the clock only. Exact word selectors are defined by nou.
      if (b.text) wordOffset += (b.text.match(/\S+/gu) || []).length;
    }
    p.endWord = p.section.endWord = wordOffset;
  }
}
function updateBookHeader() {
  const display = shelfEdition(book);
  if ($("library").hidden) document.title = display.title + " · Logophage";
  $("bookTitle").textContent = display.title;
  $("bookTitle").title = display.title;
  $("author").textContent = authors(display.credits);
  $("runningTitle").textContent = $("runningBook").textContent = display.title;
  $("book").title = display.title + " · Open library";
  const cover = binding(display);
  cover.id = "bookBinding";
  const image = cover.querySelector("img");
  if (image) image.id = "cover";
  $("bookBinding").replaceWith(cover);
}
async function openBook(index, ticket = ++requestNumber) {
  narrator.stop();
  const edition = books[index];
  const response = await fetch("/book/" + editionKey(edition));
  if (ticket !== requestNumber) {
    await response.body?.cancel();
    return;
  }
  if (!response.ok) throw Error("The edition could not be read. Run the format checker.");
  const data = await response.json();
  if (ticket !== requestNumber) return;
  if (book) savePosition();
  cancelAnimationFrame(pendingFrame);
  pendingFrame = 0;
  finder.reset();
  bookIndex = books.findIndex((b) => b.id === edition.id);
  if (bookIndex < 0) throw Error("This edition has left the library.");
  book = books[bookIndex];
  parse(data);
  linkTrail.length = forwardTrail.length = 0;
  updateHistory();
  save(book.id + ":lastRead", Date.now());
  if (book.previous && !load(book.id + ":position", null)) {
    const old = load(book.previous + ":position", null);
    if (old?.total === pages.length && pages[old.index]) {
      save(book.id + ":position", old);
      if (load(book.id + ":bookmarks", null) === null)
        save(book.id + ":bookmarks", load(book.previous + ":bookmarks", []));
    }
  }
  save("book", book.id);
  save("inLibrary", false);
  updateBookHeader();
  $("chapterFilter").value = "";
  buildContents();
  bookmarks.read();
  tab("contents");
  notebook.load(data.notebook);
  $("progress").max = Math.max(1, pages.length - 1);
  $("progress").disabled = pages.length < 2;
  skim.reset();
  $("tools").classList.toggle("noScans", !pages.some((p) => p.source));
  syncTools();
  const state = load(book.id + ":position", {});
  mode = state.mode === "scan" ? "scan" : "text";
  rendered = null;
  at = -1;
  const start = blocks.find((b) => b.id === book.start)?.page || 0;
  compare = !!state.compare;
  textBeforeScan = state.text;
  stablePosition = null;
  go(pages[state.index] ? state.index : start, state.offset || 0, state.anchor);
  follow();
  return true;
}
function syncTools() {
  const sources = !$("tools").classList.contains("noScans");
  $("view").hidden = !sources || finder.active();
  $("runningBook").hidden = sources || finder.active();
  $("findSteps").hidden = !finder.active();
}
const linkTrail = [],
  forwardTrail = [];
function sectionLink(to) {
  const dest = sectionMap.get(to);
  const a = el("a", "internal");
  a.href = "#" + to;
  a.dataset.to = to;
  a.title = dest.title + " · " + pages[dest.start].label;
  return a;
}
paper.addEventListener("click", (event) => {
  const a = event.target.closest("a.internal");
  if (!a) return;
  event.preventDefault();
  if (!getSelection().isCollapsed && getSelection().containsNode(a, true)) return;
  const dest = sectionMap.get(a.dataset.to);
  if (!dest) return;
  beforeJump(a.dataset.to);
  setMode("text", dest.start);
  vp.focus({ preventScroll: true });
});
function updateHistory() {
  $("returnLink").hidden = !linkTrail.length;
  $("forwardLink").hidden = !forwardTrail.length;
}
function beforeJump(to) {
  forwardTrail.length = 0;
  linkTrail.push({ ...locationNow(), to });
  if (linkTrail.length > 50) linkTrail.shift();
  updateHistory();
}
function travel(forward) {
  const entry = (forward ? forwardTrail : linkTrail).pop();
  if (!entry) return;
  // History stops at the edition boundary. A shelf hit also restores the
  // library's filter state, which belongs to the results view.
  if (entry.shelf || entry.previousBook) forwardTrail.length = 0;
  else (forward ? linkTrail : forwardTrail).push(locationNow());
  updateHistory();
  if (finder.active()) finder.reset(true);
  mode = entry.mode;
  go(entry.index, entry.offset, entry.anchor);
  if (entry.shelf) {
    backToShelf(entry.shelf);
    return;
  }
  if (entry.previousBook) {
    const previous = books.findIndex((ed) => ed.id === entry.previousBook);
    if (previous >= 0)
      readVolume(previous).then((opened) => {
        if (opened) for (const [key, value] of entry.saved) save(key, value);
      });
    else showLibrary(true);
    return;
  }
  const origin =
    entry.to && Array.from(paper.querySelectorAll("a.internal")).find((a) => a.dataset.to === entry.to);
  (origin || vp).focus({ preventScroll: true });
}
$("returnLink").onclick = () => travel(false);
$("forwardLink").onclick = () => travel(true);
function annotated(node, b, inlineLinks = true) {
  const text = b.text || "";
  const ranges = (b.marks || []).map((m) => {
    const start = text.indexOf((m.prefix || "") + m.quote + (m.suffix || "")) + (m.prefix || "").length;
    return { ...m, start, end: start + m.quote.length };
  });
  ranges.push(...notebook.spans(b.id));
  ranges.push(...finder.spans(b.id));
  // Keep every source character inside the same data-block, including
  // leaders. Search, note ranges and citation offsets stay in source order.
  let columns;
  if (b.entry) {
    columns = [el("span", "entry-label"), el("span", "leader"), el("small", "entry-page")];
    columns[1].setAttribute("aria-hidden", "true");
    node.append(...columns);
    ranges.push({ start: b.entry.end, end: b.entry.number, role: "leader" });
  }
  const chapter = node.tagName === "H1" && !b.marks?.length && chapterLabel(text);
  let label;
  if (chapter) {
    label = el("span", "numberline");
    node.append(label);
    ranges.unshift({ start: 0, end: chapter.length, role: "chapter" });
  }
  const bounds = [...new Set([0, text.length, ...ranges.flatMap((m) => [m.start, m.end])])].sort(
    (a, b) => a - b
  );
  ranges.sort((a, b) => a.start - b.start);
  const spans = new Set();
  let link,
    previous,
    next = 0;
  for (let i = 1; i < bounds.length; i++) {
    const start = bounds[i - 1];
    for (const span of spans) if (span.end <= start) spans.delete(span);
    while (next < ranges.length && ranges[next].start <= start) spans.add(ranges[next++]);
    let active;
    if (inlineLinks) for (const span of spans) if (span.role === "link") active = span;
    if (active !== previous) {
      link = active ? sectionLink(active.to) : null;
      if (link) node.append(link);
      previous = active;
    }
    let parent = link || (label && start < chapter.length ? label : node);
    if (columns) parent = columns[start < b.entry.end ? 0 : start < b.entry.number ? 1 : 2];
    for (const mark of spans) {
      if (mark.role === "speaker") {
        if (start === mark.start) node.append(el("span", "speaker", mark.name));
        continue;
      }
      if (mark.role === "highlight") {
        const highlight = el("span", "highlight");
        highlight.dataset.note = mark.id;
        highlight.dataset.color = mark.color;
        highlight.title = mark.text || "Edit highlight";
        parent.append(highlight);
        parent = highlight;
        continue;
      }
      const tag = {
        emphasis: "em",
        strong: "strong",
        code: "code",
        superscript: "sup",
        subscript: "sub",
        match: "mark",
      }[mark.role];
      if (tag) {
        const part = el(tag);
        if (tag === "mark") {
          part.dataset.match = mark.number;
          if (mark.current) part.classList.add("current");
        }
        parent.append(part);
        parent = part;
      }
    }
    parent.append(document.createTextNode(text.slice(start, bounds[i])));
  }
}
function renderBlock(b, drop) {
  const node = el("div", "block " + b.role);
  if (b.columnLabels) node.classList.add("contents-columns");
  if (b.lang) node.lang = b.lang;
  if (b.text && b.role !== "code") node.dir = "auto";
  if (drop) node.classList.add("drop");
  if (b.text?.trim() === "*") node.classList.add("separator");
  if (b.speaker) node.append(el("span", "speaker", b.speaker));
  const text = el("span");
  text.dataset.block = b.id;
  annotated(text, b);
  if (b.role === "figure") {
    node.classList.add(b.size);
    const image = el("img");
    image.loading = "lazy";
    image.alt = b.alt;
    image.decoding = "async";
    const [w, h] = dimensions[b.asset];
    image.width = w;
    image.height = h;
    // Reserve the final footprint even before a lazy image starts decoding.
    image.style.width = "min(100%, " + w + "px, " + (73 * w) / h + "dvh)";
    image.style.aspectRatio = w + " / " + h;
    image.src = imageURL(b.asset);
    const enlarge = button("", () => {
      if (b.source) setMode("scan", b.page);
      else {
        $("detailImage").src = image.src;
        $("detailImage").alt = b.alt;
        resetZoom($("imageDialog"));
        $("imageDialog").showModal();
        $("imageDetail").scrollTo(0, 0);
      }
    });
    enlarge.className = "enlarge";
    enlarge.title = b.source ? "View printed page" : "Enlarge illustration";
    enlarge.append(image);
    node.append(enlarge);
    if (b.source?.asset === b.asset) {
      node.classList.add("pageReplica");
      const caption = b.text
        ? b.source.status === "uncertain"
          ? "Uncertain transcript · check the scan"
          : "Page transcript"
        : "No transcript for this page";
      node.append(el("div", "replicaLabel", caption));
    }
    if (b.text) {
      const details = el("details");
      const label = b.source?.status === "uncertain" ? "Transcript · check scan" : "Transcript";
      details.append(el("summary", "", label), text);
      node.append(details);
    }
  } else node.append(text);
  return node;
}
function contentsRow(leaf, b, target) {
  let row = leaf.lastElementChild;
  if (!row?.classList.contains("contents-row") || row.dataset.to !== target) {
    row = sectionLink(target);
    row.classList.add("contents-row");
    const dest = sectionMap.get(target);
    row.append(
      el("span", "entry-label"),
      el("span", "leader"),
      el("small", "entry-page", pages[dest.start].label)
    );
    leaf.append(row);
  }
  const label = row.firstElementChild;
  if (label.childNodes.length) label.append(" ");
  const text = el("span");
  text.dataset.block = b.id;
  if (b.lang) text.lang = b.lang;
  annotated(text, b, false);
  label.append(text);
}
function chapterLabel(title) {
  return title.match(
    /^(?:chapter|part|book|act|volume|section)\s+(?:\d+|[IVXLCDM]+)\b[.:—–-]?\s+(?=\S)/iu
  )?.[0];
}
function render(index) {
  const section = pages[index].section;
  let first = index,
    last = index;
  while (first > 0 && pages[first - 1].section === section) first--;
  while (last + 1 < pages.length && pages[last + 1].section === section) last++;
  const chunk = document.createDocumentFragment();
  const opening = pages[first].blocks[0];
  const showTitle = opening.role !== "figure";
  if (showTitle) {
    const header = el("header", "article-head");
    const plain = (s) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
    const titlePage = plain(section.title) === plain(book.title) && opening.role === "heading";
    const role = titlePage ? "Title page" : section.role.replaceAll("-", " ");
    const h = el("h1");
    h.dir = "auto";
    if (opening.role === "heading") {
      h.dataset.block = opening.id;
      annotated(h, opening);
    } else {
      const prefix = chapterLabel(section.title);
      if (prefix) h.append(el("span", "numberline", prefix), section.title.slice(prefix.length));
      else h.textContent = section.title;
    }
    if (!plain(h.textContent).startsWith(plain(role))) header.append(el("div", "kicker", role));
    header.append(h);
    const credit = authors(section.credits || book.credits);
    if (credit && !titlePage) header.append(el("div", "byline", credit));
    chunk.append(header);
  }
  let drop = true;
  const leaves = [];
  for (let i = first; i <= last; i++) {
    const p = pages[i];
    const leaf = el("section", "leaf");
    leaves.push(leaf);
    if (p.source && p.label.length < 7) {
      const number = button(p.label, () => setMode("scan", i));
      number.className = "folio";
      number.title = "View printed page " + p.label;
      leaf.append(number);
    }
    for (const b of p.blocks) {
      if (!(b === opening && b.role === "heading" && showTitle)) {
        const target = fullLink(b);
        if (target) contentsRow(leaf, b, target);
        else if (b.entry) {
          const row = sectionLink(b.entry.to);
          row.classList.add("contents-row", "printed-row");
          row.dataset.block = b.id;
          if (b.lang) row.lang = b.lang;
          annotated(row, b, false);
          leaf.append(row);
        } else
          leaf.append(
            renderBlock(
              b,
              drop &&
                b.role === "paragraph" &&
                b.text?.length > 100 &&
                /^[\p{Script=Latin}\p{Script=Greek}\p{Script=Cyrillic}]/u.test(b.text)
            )
          );
        drop = false;
      }
      for (const note of b.notes) {
        const details = el("details");
        const noteText = el("span");
        noteText.dir = "auto";
        noteText.dataset.footnote = note.id;
        annotated(noteText, note);
        details.append(el("summary", "", note.role + " · " + note.target.quote), noteText);
        leaf.append(details);
      }
    }
    chunk.append(leaf);
  }
  const end = el("div", "chapter-end");
  if (pages[last + 1]) {
    const next = button("", () => go(last + 1));
    next.append(el("span", "", pages[last + 1].section.title), icon("right"));
    end.append(next);
  } else end.append(el("span", "", "End of book"));
  chunk.append(end);
  paper.style.paddingBottom = "";
  paper.replaceChildren(chunk);
  paper.lang = section.lang;
  rendered = { section, first, last, leaves };
  narrator.paint();
}

function focusMode() {
  keepPlace(toggleFocus);
  vp.focus({ preventScroll: true });
}
function toggleFocus() {
  const active = document.body.classList.toggle("immersive");
  pressed("focus", active);
  if (active && mobile.matches) sidebar(false);
}
$("focus").onclick = focusMode;
$("panel").onclick = (event) => {
  const open = document.body.classList.contains("closed");
  sidebar(open);
  if (!mobile.matches && open && event.detail === 0)
    $("tabs").querySelector('[aria-pressed="true"]').focus({ preventScroll: true });
};
$("shade").onclick = $("closeShelf").onclick = () => sidebar(false);
mobile.onchange = () => sidebar(!mobile.matches && load("sidebar", true));
$("back").onclick = () => pagination.step(-1);
$("forward").onclick = () => pagination.step(1);
for (const name of ["contents", "saved", "noted"]) $(name).onclick = () => tab(name);
$("typeButton").onclick = showSettings;
function resetZoom(frame) {
  frame.classList.remove("zoom");
  frame.querySelector(".zoomTarget").setAttribute("aria-pressed", "false");
}
function zoomAt(event, frame, scroller) {
  const img = event.currentTarget.querySelector("img");
  const before = img.getBoundingClientRect();
  if (!before.width || !before.height) return;
  const zoom = frame.classList.toggle("zoom");
  event.currentTarget.setAttribute("aria-pressed", String(zoom));
  if (!zoom) {
    scroller.scrollTo(0, 0);
    return;
  }
  // A keyboard click has no pointer coordinates. Center the same part of the image.
  const x = event.detail ? (event.clientX - before.left) / before.width : 0.5;
  const y = event.detail ? (event.clientY - before.top) / before.height : 0.5;
  const after = img.getBoundingClientRect();
  scroller.scrollBy(
    after.left - before.left + x * (after.width - before.width),
    after.top - before.top + y * (after.height - before.height)
  );
}
$("zoomScan").onclick = (event) => zoomAt(event, $("scan"), vp);
$("zoomDetail").onclick = (event) => zoomAt(event, $("imageDialog"), $("imageDetail"));
let lookup = 0;
function showJump() {
  const fromShelf = !$("library").hidden;
  $("jumpTitle").textContent = fromShelf ? "Open citation" : "Go to";
  $("jumpLabel").textContent = fromShelf
    ? "Paste one Noumenon citation"
    : pages[at].source
      ? "Printed page, file page (#), percent or citation"
      : "Location, percent or citation";
  $("pageField").value = fromShelf ? "" : pages[at].label;
  $("pageField").placeholder = fromShelf ? "JSON citation" : "e.g. 24, #30 or 50%";
  $("jumpHint").textContent = fromShelf
    ? "Logophage will check the edition and exact quote."
    : (pages[at].source ? "File page " : "Location ") + (at + 1) + " of " + pages.length;
  $("jumpDialog").showModal();
  $("pageField").select();
}
$("where").onclick = $("openCitation").onclick = showJump;
$("pageField").oninput = () => {
  lookup++;
};
$("jump").onsubmit = async (e) => {
  e.preventDefault();
  const raw = $("pageField").value.trim();
  const fromShelf = !$("library").hidden;
  if (fromShelf || raw.startsWith("{")) {
    const ticket = ++lookup;
    try {
      const response = await fetch("/locate", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: raw,
      });
      const hit = await response.json();
      if (ticket !== lookup || !$("jumpDialog").open) return;
      if (!response.ok) throw Error(hit.message || "Invalid citation.");
      const index = books.findIndex((ed) => ed.id === hit.edition);
      if (index < 0) throw Error("Refresh the library and try again.");
      const previousBook = book?.id;
      const visit = fromShelf ? shelfVisit(hit.edition) : null;
      const saved = !fromShelf && previousBook !== hit.edition ? readingSnapshot(hit.edition) : null;
      $("jumpDialog").close();
      if (!(await readVolume(index))) return;
      if (!finder.cite(hit)) {
        if (visit) backToShelf(visit);
        toast("This edition changed. Refresh the library.");
        return;
      }
      const origin = linkTrail.at(-1);
      if (visit) origin.shelf = visit;
      else if (saved) Object.assign(origin, { previousBook, saved });
    } catch (error) {
      if (ticket === lookup) $("jumpHint").textContent = error.message;
    }
    return;
  }
  const field = raw.toLowerCase();
  let index = pages.findIndex((p) => p.label.toLowerCase() === field);
  if (/^#\d+$/.test(field)) index = Number(field.slice(1)) - 1;
  if (/^\d+(\.\d+)?%$/.test(field)) {
    const percent = Number(field.slice(0, -1));
    if (percent <= 100) index = Math.round(((pages.length - 1) * percent) / 100);
  }
  if (!pages[index]) {
    $("jumpHint").textContent = "That page isn’t in this edition.";
    return;
  }
  $("jumpDialog").close();
  beforeJump();
  go(index);
  vp.focus({ preventScroll: true });
};
document.addEventListener("keydown", (e) => {
  if (!$("library").hidden) return;
  if (!book || e.defaultPrevented || document.querySelector("dialog[open]")) return;
  if (mobile.matches && !document.body.classList.contains("closed")) {
    if (e.key === "Escape") {
      e.preventDefault();
      sidebar(false);
      return;
    }
    if (
      ((e.ctrlKey || e.metaKey) && ["f", "g"].includes(e.key.toLowerCase())) ||
      (e.altKey && ["ArrowLeft", "ArrowRight"].includes(e.key)) ||
      e.key === "F3"
    )
      sidebar(false);
  }
  if (e.key === "Escape" && $("shelf").contains(e.target) && !mobile.matches) {
    e.preventDefault();
    vp.focus({ preventScroll: true });
    return;
  }
  if (
    e.altKey &&
    ((e.key === "ArrowLeft" && linkTrail.length) || (e.key === "ArrowRight" && forwardTrail.length))
  ) {
    e.preventDefault();
    travel(e.key === "ArrowRight");
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
    e.preventDefault();
    finder.show();
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "g") {
    e.preventDefault();
    $("where").click();
    return;
  }
  if (e.key === "F3") {
    e.preventDefault();
    finder.move(e.shiftKey ? -1 : 1);
    return;
  }
  if (e.ctrlKey || e.altKey || e.metaKey || /INPUT|SELECT/.test(e.target.tagName)) return;
  if (e.key === "Enter" && e.target === vp && !e.shiftKey && mode === "text" && finder.active()) {
    if (!e.repeat) notebook.selectMatch();
    e.preventDefault();
    return;
  }
  if (mode === "text" && ["=", "+", "-", "0"].includes(e.key)) {
    e.preventDefault();
    const control = $("font");
    control.value = e.key === "0" ? 21 : settings.font + (e.key === "-" ? -1 : 1);
    control.oninput();
    return;
  }
  if (!e.shiftKey && (e.key === "ArrowRight" || e.key === "ArrowLeft")) {
    e.preventDefault();
    pagination.step(e.key === "ArrowRight" ? 1 : -1);
  } else if (e.key === "f" && !e.repeat) focusMode();
  else if (e.key === "l" && !e.repeat) showLibrary(true);
  else if (e.key === "b" && !e.repeat) $("pin").click();
  else if (e.key === "Escape") {
    if (document.body.classList.contains("immersive")) focusMode();
    else if (mobile.matches && !document.body.classList.contains("closed")) sidebar(false);
    else if (mode === "scan") setMode("text");
    else if (finder.active()) finder.close();
  } else if (
    e.key === "PageDown" ||
    e.key === "PageUp" ||
    (e.code === "Space" && !e.target.closest("button,summary,a,[contenteditable]"))
  ) {
    e.preventDefault();
    const down = e.key !== "PageUp" && !e.shiftKey;
    if (pagination.active()) {
      pagination.step(down ? 1 : -1);
      return;
    }
    if (
      mode === "scan" ||
      (down ? vp.scrollTop + vp.clientHeight >= vp.scrollHeight - 1 : vp.scrollTop < 1)
    ) {
      const previousScreen = !down && mode === "text" && at > 0;
      go(at + (down ? 1 : -1));
      if (previousScreen) vp.scrollTop = vp.scrollHeight;
    } else vp.scrollBy(0, (down ? 1 : -1) * vp.clientHeight * 0.86);
  }
});
function failure(error) {
  paper.replaceChildren(el("h1", "", "Logophage"), el("p", "", error.message));
}
async function start() {
  settingsApply();
  browserOptions().catch(() => {
    settings.browser = "default";
  });
  sidebar(!mobile.matches && load("sidebar", true));
  // Measure text anchors and page columns after the local fonts arrive.
  await Promise.all([
    loadLibrary(),
    Promise.allSettled([
      document.fonts.load('500 14px "Geist UI"'),
      document.fonts.load('21px "Logophage Serif"'),
      document.fonts.load('italic 21px "Logophage Serif"'),
    ]),
  ]);
  setInterval(() => fetch("/alive").catch(() => {}), 60000);
  if (!books.length) {
    showLibrary(true);
    $("chooseFirst").focus({ preventScroll: true });
    return;
  }
  const preferred = load("book", "");
  const index = books.findIndex((b) => b.id === preferred || b.previous === preferred);
  if ((index < 0 && books.length > 1) || load("inLibrary", false)) showLibrary(true);
  else
    await openBook(Math.max(0, index)).catch((error) => {
      // A transient error (including an interrupted reload) isn't a request
      // to switch the next launch from the book to the library.
      showLibrary(true, { remember: false });
      toast(error.message);
    });
}
document.addEventListener("DOMContentLoaded", () => start().catch(failure), { once: true });
