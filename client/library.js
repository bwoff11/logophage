"use strict";
// Keep the shelf cheap. Images load when visible. Only Inspect asks for a full inventory.
const shelfCards = [];
let ordering;
let reverseOrder = load("sortReverse", false);
const dateLabel = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
const collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
let scanIndex = null,
  scanning = null,
  menuIndex,
  shelfRequest = 0;
let pins = new Set(load("pins", []));
const normalizeTitle = (s) =>
  s.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().replace(/\s+/gu, " ");

async function loadLibrary() {
  cancelOpen();
  const version = ++shelfRequest;
  const fresh = await getJSON("/library");
  if (version !== shelfRequest) return;
  const preferred = load("book", "");
  for (const ed of fresh) {
    if (!ed.history) continue;
    ed.previous = ed.history.includes(preferred)
      ? preferred
      : ed.history.find((id) => load(id + ":position", null));
    delete ed.history;
  }
  closeMenu();
  books = fresh;
  if (book) bookIndex = books.findIndex((ed) => ed.id === book.id);
  scanIndex = null;
  scanning = null;
  $("titles").removeAttribute("aria-busy");
  ordering = undefined;
  shelfCards.length = 0;
  $("total").textContent = books.length;
  $("welcome").hidden = !!books.length;
  $("addBooks").hidden = !books.length;
  $("titles").hidden = !books.length;
  document.querySelector(".libraryTools").hidden = !books.length;
  if (!books.length) {
    $("filters").hidden = true;
    $("showFilters").setAttribute("aria-expanded", "false");
  }
  if (!$("library").hidden) {
    buildLibrary();
    arrangeLibrary();
  }
  getJSON("/library/issues")
    .then((problems) => {
      if (version !== shelfRequest) return;
      const notice = $("libraryIssues");
      notice.hidden = !problems.length;
      notice.querySelector("summary").textContent =
        problems.length + " " + (problems.length === 1 ? "file needs" : "files need") + " attention";
      notice.querySelector("ul").replaceChildren(...problems.map((item) => el("li", "", item)));
    })
    .catch(() => {});
}
async function refreshLibrary() {
  $("refresh").disabled = true;
  try {
    await loadLibrary();
    toast("Library refreshed");
  } catch {
    toast("Could not refresh the library.");
  } finally {
    $("refresh").disabled = false;
  }
}
$("refresh").onclick = refreshLibrary;
$("libraryType").onclick = showSettings;
function layout(list) {
  $("titles").classList.toggle("list", list);
  pressed("gridMode", !list);
  pressed("layout", list);
  save("list", list);
}
layout(load("list", false));
$("layout").onclick = () => layout(true);
$("gridMode").onclick = () => layout(false);

function readingState(ed) {
  // Compatibility with an archived edition is checked only after parsing
  // the current book. Until then, never promise a location it may not have.
  const state = load(ed.id + ":position", {});
  const percent =
    state.percent ?? (state.total ? Math.max(1, Math.round(((state.index + 1) * 100) / state.total)) : 0);
  const finished = state.finished ?? state.index === state.total - 1;
  const status = !state.total ? "unread" : finished ? "finished" : "reading";
  const bookmarked = load(ed.id + ":bookmarks", []).length > 0;
  const recent = load(ed.id + ":lastRead", 0);
  const annotated = !!ed.hasNotes;
  const override = load(ed.id + ":status", null);
  return {
    percent: override === "finished" ? 100 : override === "unread" ? 0 : percent,
    status: override || status,
    bookmarked,
    recent,
    annotated,
  };
}
function updateAnnotation(id, hasNotes) {
  const index = books.findIndex((ed) => ed.id === id);
  if (index < 0) return;
  books[index].hasNotes = hasNotes;
  if (!shelfCards[index]) return;
  refreshCard(shelfCards[index]);
  if (!$("library").hidden) arrangeLibrary();
}
function refreshCard(card) {
  ordering = undefined;
  card.edition.hasNotes = !!books[card.index].hasNotes;
  const state = readingState(card.edition);
  const label = card.element.querySelector(".readStatus");
  label.textContent =
    state.status === "unread" ? "Unread" : state.status === "finished" ? "Finished" : state.percent + "%";
  label.dataset.status = state.status;
  label.style.setProperty("--amount", state.percent + "%");
  label.append(el("i"));
  const time = card.element.querySelector(".lastRead");
  const date = state.recent ? new Date(state.recent) : null;
  if (date && Number.isFinite(date.valueOf())) {
    time.textContent = dateLabel.format(date);
    time.dateTime = date.toISOString();
    time.title = date.toLocaleString();
  } else {
    time.textContent = "—";
    time.removeAttribute("datetime");
    time.title = "Never opened";
  }
  card.element.classList.toggle("pinned", pins.has(card.edition.id));
  card.state = state;
}

// A manual cover choice wins. Otherwise use a cloth binding for near-blank
// monochrome title sheets and distributor covers with a flat color stripe.
const placeholders = new Map();
function placeholder(img) {
  if (img.naturalWidth < 700 || img.naturalHeight < 900) return false;
  try {
    const canvas = document.createElement("canvas");
    canvas.width = 48;
    canvas.height = 72;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
    let blank = 0,
      ink = 0,
      monochrome = true;
    for (let i = 0; i < data.length; i += 4) {
      const low = Math.min(data[i], data[i + 1], data[i + 2]);
      const high = Math.max(data[i], data[i + 1], data[i + 2]);
      if (high - low > 20) {
        monochrome = false;
        break;
      }
      if (low > 244) blank++;
      if (high < 150) ink++;
    }
    const count = canvas.width * canvas.height;
    if (monochrome && blank / count > 0.78 && ink / count < 0.008) return true;
    if (img.naturalWidth !== 1600 || img.naturalHeight !== 2400) return false;
    const pixel = (x, y) => {
      ctx.drawImage(img, x, y, 1, 1, 0, 0, 1, 1);
      return [...ctx.getImageData(0, 0, 1, 1).data].slice(0, 3);
    };
    const stripe = pixel(50, 8);
    return (
      Math.max(...stripe) - Math.min(...stripe) > 185 &&
      pixel(1550, 8).every((c, i) => c === stripe[i]) &&
      [60, 400, 700].every((y) => pixel(1510, y).every((c) => c > 246))
    );
  } catch {
    return false;
  }
}
function clothFor(ed) {
  return !ed.cover || load(ed.id + ":cloth", placeholders.get(ed.id) || false);
}
// A work keeps the same jacket across imports. Eight line drawings are
// shared by the shelf, search hits and the small reader cover.
const clothColors = [
  ["#164941", "#fbf3ce", "#9bdbc1"],
  ["#e95d34", "#261d28", "#ffdc8c"],
  ["#f2d9a2", "#382329", "#9b392d"],
  ["#472653", "#f8deea", "#f5a265"],
  ["#143e77", "#fff8df", "#6cdaea"],
  ["#222536", "#faf0df", "#ff8062"],
  ["#6c292b", "#fff4dc", "#ffaf8f"],
  ["#4a4a93", "#f9f9ff", "#bbd7fb"],
  ["#d0d9cc", "#1e353a", "#546f67"],
  ["#4c3049", "#f9e6ce", "#dfac9d"],
  ["#ede6de", "#1c2645", "#2459aa"],
];
function engraving(count, curve) {
  return Array.from({ length: count }, (_, i) => curve(i)).join(" ");
}
function oval(x, y, radius, height, rotation) {
  const angle = (rotation * Math.PI) / 180;
  const dx = Number((radius * Math.cos(angle)).toFixed(2));
  const dy = Number((radius * Math.sin(angle)).toFixed(2));
  const arc = `a${radius} ${height} ${rotation} 1 0`;
  return `M${x - dx} ${y - dy}${arc} ${2 * dx} ${2 * dy}${arc} ${-2 * dx} ${-2 * dy}Z`;
}
const ornaments = [
  engraving(24, (i) => `M-5 ${19 + i * 2}Q25 ${-23 + i * 3} 51 ${26 + i * 2}T110 ${32 + i}`),
  engraving(23, (i) => oval(28 + 2.25 * i, 36, 17, 32, -28 + i)),
  engraving(20, (i) => `M${3 * i - 7} 81L${52 + i * 2} 6l34 74`),
  engraving(20, (i) => oval(51, 36, 3 + i * 2, 33, 0)),
  engraving(17, (i) => `M0 ${50 + i * 2}C${7 + i * 2} -24 ${65 - i * 2} 80 100 ${2 + 3 * i}`),
  engraving(15, (i) => {
    const angle = i * 0.073;
    const size = 34 - i * 1.37;
    const x = Math.round(size * Math.cos(angle) * 10) / 10;
    const y = Math.round(size * Math.sin(angle) * 10) / 10;
    return `M${52 - x + y} ${38 - x - y}l${2 * x} ${2 * y} ${-2 * y} ${2 * x} ${-2 * x} ${-2 * y}Z`;
  }),
  engraving(30, (i) => oval(52, 37, 16, 35, i * 6)),
  engraving(22, (i) => `M-5 ${25 + i * 3}q28 ${-14 + i} 54 0t57 -3`),
];
function binding(ed, original = false) {
  const cover = el("span", "binding");
  const tint = Array.from(ed.work).reduce((sum, c) => (sum * 31 + c.codePointAt(0)) >>> 0, 0);
  const colors = clothColors[tint % clothColors.length];
  ["cloth", "print", "foil"].forEach((name, i) => cover.style.setProperty("--" + name, colors[i]));
  const motif = (tint >>> 8) % ornaments.length;
  cover.dataset.print = motif;
  cover.setAttribute("aria-hidden", "true");
  const title = el("span", "clothTitle", ed.title);
  title.dir = "auto";
  title.classList.toggle("long", ed.title.length > 33);
  const label = el("span", "clothBy", authors(ed.credits));
  const glyph = lineDrawing(ornaments[motif]);
  glyph.setAttribute("viewBox", "0 0 100 76");
  glyph.setAttribute("preserveAspectRatio", "none");
  cover.append(label, title, glyph);
  if (ed.cover && (original || !clothFor(ed))) {
    const img = el("img");
    img.alt = "";
    img.loading = "lazy";
    img.decoding = "async";
    img.onerror = () => img.remove();
    img.onload = () => {
      if (!placeholders.has(ed.id)) placeholders.set(ed.id, placeholder(img));
      if (!original && clothFor(ed)) img.remove();
    };
    img.src = imageURL(ed.cover, ed);
    cover.append(img);
  }
  return cover;
}
// A jump from the shelf is reversible. Only undo reading progress and
// the active edition. Deliberate edits such as bookmarks and notes survive.
function readingSnapshot(id) {
  return ["position", "status", "lastRead"].map((key) => {
    const storage = id + ":" + key;
    return [storage, load(storage, null)];
  });
}
function shelfVisit(edition) {
  return {
    edition,
    saved: [["book", load("book", null)], ...readingSnapshot(edition)],
    term: $("librarySearch").value,
    scope: $("scope").value,
    scroll: $("library").scrollTop,
  };
}
function backToShelf(visit) {
  $("scope").value = visit.scope;
  showLibrary(true, visit);
  $("library").scrollTop = visit.scroll;
  if (visit.result) passages.restore(visit.result);
  else if (visit.review) restoreReview(visit);
  else {
    const target = mobile.matches ? $("showRail") : $("openCitation");
    target.focus({ preventScroll: true });
  }
}
function resumeIndex() {
  const preferred = load("book", null);
  return preferred ? books.findIndex((ed) => ed.id === preferred || ed.previous === preferred) : -1;
}

function cancelOpen() {
  if (!$("library").hasAttribute("aria-busy")) return;
  requestNumber++;
  $("library").removeAttribute("aria-busy");
}
let shelfPosition;
async function readVolume(index, focusOnReturn = false) {
  if (!books[index]) return false;
  if (!$("library").hidden) {
    shelfPosition =
      $("titles").hidden || $("importDialog").open
        ? null
        : {
            edition: books[index].id,
            term: $("librarySearch").value,
            scroll: $("library").scrollTop,
            focused: focusOnReturn,
          };
  }
  closeMenu();
  if ($("inspectDialog").open) $("inspectDialog").close();
  if ($("importDialog").open) $("importDialog").close();
  if (mobile.matches) sidebar(false);
  const id = books[index].id;
  // The loaded book can be a dismissed preview. Reuse it only while it
  // is also the active edition in the reader profile.
  const reuse = id === book?.id && load("book", null) === id;
  const request = ++requestNumber;
  $("library").setAttribute("aria-busy", "true");
  try {
    if (!reuse && (!(await openBook(index, request)) || requestNumber !== request || book?.id !== id))
      return false;
    const key = id + ":status";
    if (load(key, null) === "unread") save(key, null);
    if (reuse) save(id + ":lastRead", Date.now());
    showLibrary(false);
    return true;
  } catch (error) {
    if (request === requestNumber) toast(error.message);
    return false;
  } finally {
    if (request === requestNumber) $("library").removeAttribute("aria-busy");
  }
}
function buildLibrary() {
  const previousAuthor = $("filterAuthor").value;
  ordering = undefined;
  shelfCards.length = 0;
  $("filterAuthor").options.length = 1;
  const list = document.createDocumentFragment();
  const names = new Set();
  books.forEach((original, i) => {
    const ed = shelfEdition(original);
    const wrapper = el("div", "shelf-item");
    // Keyboard and assistive activation have no pointer click count. A focus
    // ring alone doesn't reliably identify them across browser engines.
    const b = button("", (event) => readVolume(i, event.detail === 0));
    b.className = "volume";
    b.title = ed.title;
    const people = ed.credits.filter((c) => c.role === "author").map((c) => c.name);
    people.forEach((person) => names.add(person));
    const author = authors(ed.credits);
    const status = el("span", "readStatus");
    const heading = el("strong", "", ed.title);
    const marker = icon("pin");
    marker.classList.add("pinnedMark");
    heading.prepend(marker);
    b.append(binding(ed), heading, el("small", "", author || ed.lang), el("time", "lastRead"), status);
    const more = button("", () => openMenu(i));
    more.className = "more";
    more.setAttribute("aria-label", "Actions for " + ed.title);
    more.setAttribute("aria-haspopup", "menu");
    more.title = "Book actions";
    more.append(icon("more"));
    wrapper.append(b, more);
    wrapper.oncontextmenu = (e) => {
      e.preventDefault();
      openMenu(i, e);
    };
    wrapper.onkeydown = (e) => {
      if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
        e.preventDefault();
        openMenu(i);
      }
    };
    const card = {
      index: i,
      element: wrapper,
      edition: ed,
      author,
      people,
      search: normalizeTitle(
        [ed.title, ...ed.credits.map((c) => c.name), original.title, authors(original.credits)].join(" ")
      ),
    };
    refreshCard(card);
    shelfCards.push(card);
    list.append(wrapper);
  });
  $("titles").replaceChildren(list);
  for (const name of Array.from(names).sort(collator.compare))
    $("filterAuthor").add(new Option(name, name));
  if (names.has(previousAuthor)) $("filterAuthor").value = previousAuthor;
  const sort = load("sort", "title");
  if (Array.from($("sort").options).some((o) => o.value === sort)) $("sort").value = sort;
}
function arrangeLibrary() {
  const raw = $("librarySearch").value.trim();
  const notes = $("scope").value === "notes";
  const full = books.length > 0 && (notes || ($("scope").value === "passages" && !!raw));
  const term = full ? "" : normalizeTitle(raw);
  const status = $("filterStatus").value,
    author = $("filterAuthor").value,
    scan = $("filterScans").value;
  const count = [status, author, scan].filter(Boolean).length;
  const waiting = !!(books.length && scan && !scanIndex);
  $("shelfLayout").inert = !!full;
  $("filterCount").hidden = !count;
  $("filterCount").textContent = count;
  $("resetFilters").disabled = !count && !raw;
  const order = $("sort").value;
  if (ordering?.order !== order || ordering.reverse !== reverseOrder) {
    const descending = (order === "recent" || order === "progress") !== reverseOrder;
    const direction = descending ? "descending" : "ascending";
    $("sortOrder").dataset.direction = direction;
    $("sortOrder").title = "Sort " + (descending ? "ascending" : "descending");
    $("sortOrder").setAttribute("aria-label", $("sortOrder").title);
    for (const column of $("listHead").children) {
      const active = column.dataset.order === order;
      const name = column.textContent;
      column.setAttribute("aria-label", "Sort by " + name + (active ? ", currently " + direction : ""));
      column.setAttribute("aria-pressed", String(active));
      column.replaceChildren(document.createTextNode(name));
      if (active) column.append(icon(descending ? "down" : "up"));
    }
    const sorted = [...shelfCards].sort((a, b) => {
      const pin = Number(pins.has(b.edition.id)) - Number(pins.has(a.edition.id));
      if (pin) return pin;
      let delta = 0;
      if (order === "recent") delta = b.state.recent - a.state.recent;
      if (order === "progress") delta = b.state.percent - a.state.percent;
      if (order === "author") delta = collator.compare(a.author, b.author);
      if (order === "title") delta = collator.compare(a.edition.title, b.edition.title);
      if (delta) return reverseOrder ? -delta : delta;
      return collator.compare(a.edition.title, b.edition.title) || a.index - b.index;
    });
    const list = $("titles");
    for (const [rank, card] of sorted.entries())
      if (list.children[rank] !== card.element) list.insertBefore(card.element, list.children[rank]);
    ordering = { order, sorted, reverse: reverseOrder };
  }
  const matches = [];
  for (const card of ordering.sorted) {
    const hide =
      (notes && !card.state.annotated) ||
      !card.search.includes(term) ||
      (author && !card.people.includes(author)) ||
      !shelves.accepts(card, status) ||
      (scan && scanIndex && scanIndex.get(card.edition.id) !== (scan === "yes"));
    if (card.element.hidden !== !!hide) card.element.hidden = !!hide;
    if (!hide) matches.push(card.edition);
  }
  shelves.update();
  shelves.resume(!count && !raw && !notes);
  $("empty").hidden = waiting || matches.length > 0 || !books.length || !!full;
  const emptyList = shelves.hasSelection() && !count && !raw;
  const hints = {
    pinned: "Pin a book from its menu to keep it at the top of your library.",
    reading: "Open a book to start reading. Books in progress will appear here.",
    finished: "Books you finish or mark as finished will appear here.",
    bookmarked: "Bookmark a place in a book to find it here.",
    unread: "All your books have been opened.",
    annotated: "Select text in a book to highlight it or add a note.",
  };
  const hint = !raw && !author && !scan && !shelves.hasSelection() && hints[status];
  $("emptyMessage").textContent = emptyList
    ? "This collection is empty. Choose Edit collection to add books."
    : hint || "No matching titles.";
  $("emptyReset").textContent = emptyList || hint ? "Browse all books" : "Clear search and filters";
  $("total").textContent = waiting ? "…" : matches.length;
  $("titles").hidden = waiting || !!full || !books.length;
  $("listHead").hidden = $("titles").hidden || !matches.length;
  $("titles").classList.toggle("large", shelfCards.length > 24);
  $("resume").hidden = !$("resumeCard").hidden || resumeIndex() < 0;
  passages.start(full ? raw : "", matches, waiting);
  if (books.length && scan && !scanIndex && !scanning) indexScans();
}
function indexScans() {
  $("titles").setAttribute("aria-busy", "true");
  const version = shelfRequest;
  scanning = (async () => {
    while (version === shelfRequest && $("filterScans").value) {
      const data = await getJSON("/scans");
      if (version !== shelfRequest) return;
      if (data !== null) {
        scanIndex = new Map(data);
        arrangeLibrary();
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, 150));
    }
  })()
    .catch(() => {
      if (version !== shelfRequest) return;
      $("filterScans").value = "";
      toast("Could not read page scan information.");
      arrangeLibrary();
    })
    .finally(() => {
      if (version === shelfRequest) {
        scanning = null;
        $("titles").removeAttribute("aria-busy");
      }
    });
}
function showLibrary(show, { term, saved = [], remember = true } = {}) {
  if (remember) save("inLibrary", show);
  if (show) narrator.stop();
  if (show && mobile.matches && !document.body.classList.contains("closed")) sidebar(false);
  if (show && book) {
    savePosition();
    // Going to Library accepts the new place. Never replay a snapshot
    // from an earlier visit after the book is opened again.
    const boundary = linkTrail.findLastIndex((entry) => entry.shelf || entry.previousBook);
    if (boundary >= 0) {
      linkTrail.splice(0, boundary + 1);
      updateHistory();
    }
  }
  for (const [key, value] of saved) save(key, value);
  shelves.railOpen(false);
  if (!show) passages.cancel(true);
  $("selection").hidden = true;
  $("toast").hidden = true;
  getSelection().removeAllRanges();
  $("library").hidden = !show;
  document.title = show
    ? "Library · Logophage"
    : book?.title
      ? shelfEdition(book).title + " · Logophage"
      : "Logophage";
  $("shelf").inert = show;
  document.querySelector("main").inert = show;
  if (!show) {
    if (book) savePosition();
    vp.focus({ preventScroll: true });
    return;
  }
  const position = term === undefined && shelfPosition?.edition === book?.id ? shelfPosition : null;
  $("librarySearch").value = term ?? position?.term ?? "";
  $("library").scrollTop = 0;
  if (!shelfCards.length) buildLibrary();
  else if (book && bookIndex >= 0) refreshCard(shelfCards[bookIndex]);
  arrangeLibrary();
  if (position && (position.scroll || position.focused)) {
    $("library").scrollTop = position.scroll;
    focusVolume(position.edition);
  }
}
$("quickHome").onclick =
  $("book").onclick =
  document.querySelector("button.home").onclick =
    () => showLibrary(true);
$("resume").onclick = () => readVolume(resumeIndex());
function updateShelf() {
  cancelOpen();
  $("library").scrollTop = 0;
  arrangeLibrary();
}
$("librarySearch").oninput = updateShelf;
$("librarySearch").onkeydown = (e) => {
  if (e.isComposing || e.ctrlKey || e.altKey || e.metaKey) return;

  if (e.key !== "ArrowDown" && e.key !== "Enter") return;
  const result = $("titles").hidden
    ? $("passageList").querySelector(".passageGroup button")
    : $("titles").querySelector(".shelf-item:not([hidden]) .volume");
  if (!result) return;
  e.preventDefault();
  result.focus();
  if (e.key === "Enter") result.click();
};
function sortShelf(order, reverse) {
  $("sort").value = order;
  reverseOrder = reverse;
  save("sort", order);
  save("sortReverse", reverse);
  updateShelf();
}
$("sort").onchange = () => sortShelf($("sort").value, false);
$("sortOrder").onclick = () => sortShelf($("sort").value, !reverseOrder);
for (const column of $("listHead").children)
  column.onclick = () =>
    sortShelf(column.dataset.order, column.dataset.order === $("sort").value && !reverseOrder);
$("showFilters").onclick = () => {
  const show = $("filters").hidden;
  if (show) $("library").scrollTop = 0;
  $("filters").hidden = !show;
  $("showFilters").setAttribute("aria-expanded", String(show));
};
for (const id of ["filterStatus", "filterAuthor", "filterScans"]) $(id).onchange = updateShelf;
$("emptyReset").onclick = $("resetFilters").onclick = (event) => {
  if (
    event.currentTarget.id === "emptyReset" &&
    shelves.hasSelection() &&
    $("filterCount").hidden &&
    !$("librarySearch").value
  )
    shelves.reset();
  for (const id of ["filterStatus", "filterAuthor", "filterScans", "librarySearch"]) $(id).value = "";
  updateShelf();
  if (event.currentTarget.id === "emptyReset") $("librarySearch").focus();
};

function focusVolume(id) {
  const item = shelfCards.find((card) => card.edition.id === id)?.element;
  if (item && !item.hidden && !$("titles").hidden) {
    const volume = item.querySelector(".volume");
    volume.focus({ preventScroll: true });
    volume.scrollIntoView({ block: "nearest" });
  } else if (books.length) $("librarySearch").focus();
  else $("chooseFirst").focus();
}

let menuAnchor;
function openMenu(index, event) {
  menuIndex = index;
  shelves.prepareMenu(books[index], shelfCards[index].state);
  $("menuPin").lastChild.textContent = pins.has(books[index].id) ? "Unpin" : "Pin to top";
  const menu = $("volumeMenu");
  menu.hidden = false;
  const rect = shelfCards[index].element.querySelector(".more").getBoundingClientRect();
  menuAnchor = rect.top;
  const x = event?.clientX || rect.right - menu.offsetWidth;
  const y = event?.clientY || rect.bottom + 4;
  menu.style.left = Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 8)) + "px";
  menu.style.top = Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 8)) + "px";
  $("menuInspect").focus({ preventScroll: true });
}
function closeMenu(restore = false) {
  if ($("volumeMenu").hidden) return;
  $("volumeMenu").hidden = true;
  if (restore) shelfCards[menuIndex].element.querySelector(".volume").focus({ preventScroll: true });
}
document.addEventListener("pointerdown", (e) => {
  if (!e.target.closest("#volumeMenu,.more")) closeMenu();
});
document.addEventListener("focusin", (e) => {
  if (!e.target.closest("#volumeMenu")) closeMenu();
});
$("library").addEventListener(
  "scroll",
  ({ currentTarget }) => {
    // Scroll anchoring can adjust scrollTop as jackets come into view
    // without moving the book that owns the menu.
    if (!$("volumeMenu").hidden) {
      const anchor = shelfCards[menuIndex].element.querySelector(".more").getBoundingClientRect();
      if (Math.abs(anchor.top - menuAnchor) > 1) closeMenu();
    }
    currentTarget.classList.toggle("scrolled", currentTarget.scrollTop > 0);
  },
  { passive: true }
);
addEventListener("resize", () => closeMenu());
document.addEventListener("keydown", (e) => {
  if (e.defaultPrevented || $("library").hidden || document.querySelector("dialog[open]")) return;
  if (e.key === "Escape" && $("library").classList.contains("railOpen")) {
    e.preventDefault();
    shelves.railOpen(false);
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "g") {
    e.preventDefault();
    showJump();
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
    e.preventDefault();
    shelves.railOpen(false);
    if (books.length) {
      $("librarySearch").focus();
      $("librarySearch").select();
    } else $("chooseFirst").focus();
    return;
  }
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) {
    e.preventDefault();
    refreshLibrary();
    return;
  }
  if (!$("volumeMenu").hidden) {
    if (e.key === "Escape") {
      e.preventDefault();
      closeMenu(true);
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const items = Array.from($("volumeMenu").children).filter((b) => !b.hidden);
      const delta = e.key === "ArrowDown" ? 1 : -1;
      items[(items.indexOf(document.activeElement) + delta + items.length) % items.length].focus();
    }
    return;
  }
  if (e.key === "Escape" && !e.isComposing) {
    const field = $("librarySearch");
    e.preventDefault();
    if (field.value) {
      field.value = "";
      updateShelf();
      field.focus();
    } else if (!$("filters").hidden) {
      $("showFilters").click();
      $("showFilters").focus();
    } else readVolume(resumeIndex());
  }
});
$("menuRead").onclick = () => readVolume(menuIndex);
$("menuInspect").onclick = () => inspectVolume(menuIndex);
$("menuPin").onclick = () => {
  const ed = books[menuIndex];
  if (pins.has(ed.id)) pins.delete(ed.id);
  else pins.add(ed.id);
  save("pins", [...pins]);
  refreshCard(shelfCards[menuIndex]);
  closeMenu(true);
  arrangeLibrary();
  focusVolume(ed.id);
};
