"use strict";

// Look through the filtered shelf on demand. Only clipped matching passages
// come back to the interface. A superseded job cannot repaint newer results.
const passages = (() => {
  const panel = $("passages"),
    summary = $("passageSummary"),
    list = $("passageList"),
    stop = $("stopPassages");
  const field = $("librarySearch");
  let current = null,
    timer;
  async function send(path, data = {}) {
    const response = await fetch("/passages" + path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(data),
    });
    if (!response.ok) throw Error("Search could not be completed.");
    return response.json();
  }
  function cancel(preserve = false) {
    if (preserve && current?.done) return;
    clearTimeout(timer);
    if (current?.job && !current.done) send("/" + current.job + "/cancel").catch(() => {});
    current = null;
    stop.hidden = true;
  }
  stop.onclick = () => {
    cancel();
    summary.textContent = "Search stopped";
  };
  function draw(state, row, fragment) {
    const ed = state.volumes.get(row.id);
    const section = el("section", "passageGroup");
    section.dataset.edition = row.id;
    const label = el("header");
    const identity = el("div");
    identity.append(el("h3", "", ed.title), el("span", "", authors(ed.credits)));
    label.append(
      binding(ed),
      identity,
      el("small", "", row.total.toLocaleString() + (row.total === 1 ? " match" : " matches"))
    );
    section.append(label);
    for (const hit of row.results) {
      const item = button("", async () => {
        const index = books.findIndex((b) => b.id === row.id);
        const scroll = $("library").scrollTop;
        // Back from a preview should not turn every book in an Unread
        // search into a book in progress. Opening a hit normally still saves.
        const saved = ["position", "status", "lastRead"].map((key) => {
          const storage = row.id + ":" + key;
          return [storage, load(storage, null)];
        });
        if (!(await readVolume(index))) return;
        if (!finder.jump(state.term, hit)) {
          toast("The passage has changed. Try searching again.");
          return;
        }
        linkTrail.at(-1).shelf = {
          term: state.term,
          scroll,
          limit: state.limit,
          saved,
          edition: row.id,
          block: hit.block,
        };
      });
      item.dataset.block = hit.block;
      const snippet = finder.preview(hit, state.pattern);
      item.append(snippet, icon("right"));
      section.append(item);
    }
    if (row.total > row.results.reduce((n, x) => n + x.count, 0)) {
      const rest = button("Find all in this book", () => section.querySelector("button").click());
      rest.className = "allPassages";
      section.append(rest);
    }
    fragment.append(section);
  }
  const batchSize = 12;
  function drawNext(state) {
    if (!state) return;
    const count = Math.min(state.limit, state.rows.length);
    if (state.rendered < count) {
      const fragment = document.createDocumentFragment();
      while (state.rendered < count) draw(state, state.rows[state.rendered++], fragment);
      list.append(fragment);
    }
    $("moreBooks").hidden = state.rendered >= state.rows.length;
  }
  $("moreBooks").onclick = () => {
    if (!current) return;
    const next = current.rendered;
    current.limit += batchSize;
    drawNext(current);
    list.children[next]?.querySelector("button")?.focus();
  };
  async function run(state) {
    try {
      const { id } = await send("", { term: state.term, ids: [...state.volumes.keys()] });
      if (current !== state) {
        send("/" + id + "/cancel").catch(() => {});
        return;
      }
      state.job = id;
      while (current === state) {
        const reply = await send("/" + id);
        if (current !== state) return;
        for (const row of reply.books) {
          state.checked++;
          if (row.error) state.errors++;
          if (row.total) {
            state.rows.push(row);
            state.count += row.total;
            state.books++;
          }
        }
        drawNext(state);
        const total = state.volumes.size;
        if (!reply.done) {
          summary.textContent = "Searching " + state.checked + " of " + total + " books…";
          if (reply.books.length < 16) await new Promise((resolve) => setTimeout(resolve, 75));
          continue;
        }
        state.done = true;
        stop.hidden = true;
        const found =
          state.count.toLocaleString() +
          (state.count === 1 ? " match" : " matches") +
          " in " +
          state.books +
          (state.books === 1 ? " book" : " books");
        summary.textContent =
          (state.count ? found : "No matching passages") +
          (state.errors ? " · Couldn’t read " + state.errors : "");
        if (state.returnTo) restoreResult(state);
        return;
      }
    } catch {
      if (current !== state) return;
      stop.hidden = true;
      summary.textContent = "Search interrupted. Refresh the library and try again.";
    }
  }
  function start(term, editions, waiting = false) {
    if (
      !waiting &&
      current?.done &&
      current.term === term &&
      current.editions.length === editions.length &&
      editions.every((ed, index) => current.editions[index] === ed)
    )
      return;
    cancel();
    list.replaceChildren();
    $("moreBooks").hidden = true;
    if (waiting) {
      panel.hidden = false;
      summary.textContent = "Checking which books have scans…";
      return;
    }
    panel.hidden = !term;
    if (!term) return;
    if (!editions.length) {
      summary.textContent = "No books match these filters.";
      return;
    }
    const state = {
      term,
      pattern: finder.pattern(term),
      editions,
      rows: [],
      rendered: 0,
      limit: batchSize,
      volumes: new Map(editions.map((ed) => [ed.id, ed])),
      checked: 0,
      errors: 0,
      books: 0,
      count: 0,
    };
    current = state;
    stop.hidden = false;
    summary.textContent = "Searching books…";
    timer = setTimeout(() => run(state), 220);
  }
  $("scope").onchange = () => {
    field.placeholder =
      $("scope").value === "titles" ? "Search titles and authors" : "Find a passage in these books";
    arrangeLibrary();
    field.focus();
    field.select();
  };
  function restoreResult(state) {
    const { edition, block, scroll } = state.returnTo;
    state.returnTo = null;
    const item = list.querySelector(
      '[data-edition="' + CSS.escape(edition) + '"] button[data-block="' + CSS.escape(block) + '"]'
    );
    $("library").scrollTop = scroll;
    if (item) {
      item.focus({ preventScroll: true });
      item.scrollIntoView({ block: "nearest" });
    }
  }
  function back(point) {
    $("scope").value = "passages";
    showLibrary(true, point.term, point.saved);
    if (current) {
      current.limit = point.limit;
      current.returnTo = point;
      if (current.done) restoreResult(current);
    }
  }
  return { start, cancel, back };
})();
