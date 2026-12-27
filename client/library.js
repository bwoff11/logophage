"use strict";
// Keep the shelf cheap. Images load when visible. Only Inspect asks for a full inventory.
const shelfCards = [];
let ordering;
const collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
let scanIndex = null,
  scanning = null,
  menuIndex,
  shelfRequest = 0;
let pins = new Set(load("pins", []));
const normalizeTitle = (s) =>
  s.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().replace(/\s+/gu, " ");

async function loadLibrary() {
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
$("libraryType").onclick = () => showDialog($("settings"));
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
  const state = load(ed.id + ":position", ed.previous ? load(ed.previous + ":position", {}) : {});
  const percent =
    state.percent ?? (state.total ? Math.max(1, Math.round(((state.index + 1) * 100) / state.total)) : 0);
  const finished = state.finished ?? state.index === state.total - 1;
  const status = !state.total ? "unread" : finished ? "finished" : "reading";
  const bookmarked =
    load(ed.id + ":bookmarks", ed.previous ? load(ed.previous + ":bookmarks", []) : []).length > 0;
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
function refreshCard(card) {
  ordering = undefined;
  const state = readingState(card.edition);
  const label = card.element.querySelector(".readStatus");
  label.textContent =
    state.status === "unread" ? "Unread" : state.status === "finished" ? "Finished" : state.percent + "%";
  label.style.setProperty("--amount", state.percent + "%");
  label.append(el("i"));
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
const clothColors = [
  "#425848",
  "#944825",
  "#344c68",
  "#714561",
  "#254d61",
  "#814338",
  "#325649",
  "#45396a",
  "#773148",
  "#513650",
  "#976122",
];
// Small, scalable line ornaments for editions without their own cover.
const ornaments = [
  "M4 17Q8 9 12 17T20 17 M3 14Q8 6 12 14T21 14 M4 11Q8 3 12 11T20 11 M6 8Q9 4 12 8T18 9",
  "M12 2 14 10 22 12 14 14 12 22 10 14 2 12 10 10Z M6 6l5 4m2 0 5-4M6 18l5-4m2 0 5 4M12 5a7 7 0 1 0 .01 0",
  "M2 14h20M3 17h18M5 20h14M6 14a6 6 0 0 1 12 0M12 2v4M5 5l2.2 2.2M19 5l-2.2 2.2M2 9l2 1M22 9l-2 1",
  "M3 18 12 3l9 15Zm4 3L3 9h18l-4 12L12 6ZM12 13v9M4 11l16 5M4 16l16-5",
  "M12 3a9 9 0 1 0 .01 0M12 3c-7 4-7 14 0 18 7-4 7-14 0-18ZM3 12h18M12 2v20M5 6q7 4 14 0M5 18q7-4 14 0",
  "M4 4h16v16H4z M12 1l11 11-11 11L1 12Z M12 6a6 6 0 1 0 .01 0M12 9l3 3-3 3-3-3Z",
];
function binding(ed, original = false) {
  const cover = el("span", "binding");
  const tint = Array.from(ed.work).reduce((sum, c) => (sum * 31 + c.codePointAt(0)) >>> 0, 0);
  cover.style.setProperty("--cloth", clothColors[tint % clothColors.length]);
  const title = el("span", "clothTitle", ed.title);
  title.classList.toggle("long", ed.title.length > 35);
  const label = el("span", "clothBy", authors(ed.credits));
  const seal = el("span", "clothSeal");
  const glyph = lineDrawing(ornaments[(tint >>> 8) % ornaments.length]);
  seal.append(glyph);
  cover.append(title, seal, label);
  for (const detail of [title, seal, label]) detail.setAttribute("aria-hidden", "true");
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
async function readVolume(index) {
  if (!books[index]) return false;
  closeMenu();
  if ($("inspectDialog").open) $("inspectDialog").close();
  if ($("importDialog").open) $("importDialog").close();
  if (mobile.matches) sidebar(false);
  const key = books[index].id + ":status";
  if (load(key, null) === "unread") save(key, null);
  if (books[index].id === book?.id) {
    showLibrary(false);
    save(book.id + ":lastRead", Date.now());
    return true;
  }
  const id = books[index].id;
  const request = requestNumber + 1;
  $("library").setAttribute("aria-busy", "true");
  try {
    if (!(await openBook(index)) || book?.id !== id) return false;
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
    const b = button("", () => readVolume(i));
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
    b.append(binding(ed), heading, el("small", "", author || ed.lang), status);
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
  const full = $("scope").value === "passages" && raw;
  const term = full ? "" : normalizeTitle(raw);
  const status = $("filterStatus").value,
    author = $("filterAuthor").value,
    scan = $("filterScans").value;
  const count = [status, author, scan].filter(Boolean).length;
  const waiting = !!(books.length && scan && !scanIndex);
  $("filterCount").hidden = !count;
  $("filterCount").textContent = count;
  $("resetFilters").disabled = !count && !raw;
  const order = $("sort").value;
  if (ordering?.order !== order) {
    const sorted = [...shelfCards].sort((a, b) => {
      const pin = Number(pins.has(b.edition.id)) - Number(pins.has(a.edition.id));
      if (pin) return pin;
      let delta = 0;
      if (order === "recent") delta = b.state.recent - a.state.recent;
      if (order === "progress") delta = b.state.percent - a.state.percent;
      if (order === "author") delta = collator.compare(a.author, b.author);
      return delta || collator.compare(a.edition.title, b.edition.title) || a.index - b.index;
    });
    const list = $("titles");
    for (const [rank, card] of sorted.entries())
      if (list.children[rank] !== card.element) list.insertBefore(card.element, list.children[rank]);
    ordering = { order, sorted };
  }
  const matches = [];
  for (const card of ordering.sorted) {
    const hide =
      !card.search.includes(term) ||
      (author && !card.people.includes(author)) ||
      !shelves.accepts(card, status) ||
      (scan && scanIndex && scanIndex.get(card.edition.id) !== (scan === "yes"));
    if (card.element.hidden !== !!hide) card.element.hidden = !!hide;
    if (!hide) matches.push(card.edition);
  }
  shelves.update();
  shelves.resume(!count && !raw);
  $("empty").hidden = waiting || matches.length > 0 || !books.length || !!full;
  const emptyList = shelves.hasSelection() && !count && !raw;
  $("emptyMessage").textContent = emptyList
    ? "Add books to this collection from the book menu."
    : "No matching titles.";
  $("emptyReset").textContent = emptyList ? "Browse all books" : "Clear search and filters";
  $("total").textContent = waiting ? "…" : matches.length;
  $("titles").hidden = waiting || !!full || !books.length;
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
function showLibrary(show, term = "", restore = []) {
  save("inLibrary", show);
  if (show) narrator.stop();
  if (show && mobile.matches && !document.body.classList.contains("closed")) sidebar(false);
  if (show && book) savePosition();
  for (const [key, value] of restore) save(key, value);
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
  $("librarySearch").value = term;
  $("library").scrollTop = 0;
  if (!shelfCards.length) buildLibrary();
  else if (book && bookIndex >= 0) refreshCard(shelfCards[bookIndex]);
  arrangeLibrary();
  $("resume").hidden = !book || bookIndex < 0;
  if (!mobile.matches && books.length) $("librarySearch").focus({ preventScroll: true });
}
$("book").onclick = document.querySelector("button.home").onclick = () => showLibrary(true);
$("resume").onclick = () => readVolume(bookIndex);
$("librarySearch").oninput = arrangeLibrary;
$("sort").onchange = () => {
  save("sort", $("sort").value);
  arrangeLibrary();
};
$("showFilters").onclick = () => {
  const show = $("filters").hidden;
  $("filters").hidden = !show;
  $("showFilters").setAttribute("aria-expanded", String(show));
};
for (const id of ["filterStatus", "filterAuthor", "filterScans"]) $(id).onchange = arrangeLibrary;
$("emptyReset").onclick = $("resetFilters").onclick = (event) => {
  if (
    event.currentTarget.id === "emptyReset" &&
    shelves.hasSelection() &&
    $("filterCount").hidden &&
    !$("librarySearch").value
  )
    shelves.reset();
  for (const id of ["filterStatus", "filterAuthor", "filterScans", "librarySearch"]) $(id).value = "";
  arrangeLibrary();
};

function openMenu(index, event) {
  menuIndex = index;
  shelves.prepareMenu(books[index], shelfCards[index].state);
  $("menuPin").lastChild.textContent = pins.has(books[index].id) ? "Unpin" : "Pin to top";
  const menu = $("volumeMenu");
  menu.hidden = false;
  const rect = shelfCards[index].element.querySelector(".more").getBoundingClientRect();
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
$("library").addEventListener("scroll", () => closeMenu(), { passive: true });
addEventListener("resize", () => closeMenu());
document.addEventListener("keydown", (e) => {
  if ($("library").hidden || document.querySelector("dialog[open]")) return;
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
  if (e.key === "Escape" && book && !$("librarySearch").value) showLibrary(false);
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
  shelfCards[menuIndex].element.scrollIntoView({ block: "nearest" });
};
