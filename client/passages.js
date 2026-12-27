"use strict";

// Full-text search streams clipped passages. Notes are fetched only for
// annotated editions on the filtered shelf, one validated notebook at a time.
const passages = (() => {
  const panel = $("passages"),
    summary = $("passageSummary"),
    list = $("passageList"),
    stop = $("stopPassages"),
    more = $("moreBooks"),
    scope = $("scope"),
    field = $("librarySearch");
  const batchSize = 12,
    noteBatch = 36;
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
    // Unlike the immutable book, a notebook can change while we are away.
    if (preserve && current?.done && !current.notes) return;
    clearTimeout(timer);
    current?.controller?.abort();
    if (current?.notes) list.replaceChildren();
    if (current?.job && !current.done) send("/" + current.job + "/cancel").catch(() => {});
    current = null;
    stop.hidden = more.hidden = true;
  }
  stop.onclick = () => {
    cancel();
    summary.textContent = "Search stopped";
  };

  async function readNotes(state, ed) {
    try {
      const response = await fetch("/notes/" + editionKey(ed), {
        signal: state.controller.signal,
        cache: "no-store",
      });
      if (response.ok) return await response.json();
    } catch {
      // Cancellation and a notebook that cannot be read are handled by the caller.
    }
    return null;
  }
  function changed(point) {
    cancel();
    arrangeLibrary();
    if (point) restore(point);
    toast("Notes changed. Results refreshed.");
  }
  async function openResult(state, edition, hit) {
    const point = {
      term: state.term,
      scroll: $("library").scrollTop,
      limit: state.limit,
      edition,
      block: hit.block,
      note: hit.note,
    };
    let fresh;
    if (state.notes) {
      // Check before leaving the shelf, including when the reader already has
      // this edition open and readVolume would reuse its in-memory notebook.
      if (state.opening || current !== state) return;
      state.opening = true;
      fresh = await readNotes(state, state.volumes.get(edition));
      state.opening = false;
      if (current !== state) return;
      if (notebook.busy()) return toast("Finish saving the current note first.");
      if (fresh?.version !== hit.version) return changed(point);
    }
    const visit = shelfVisit(edition);
    visit.result = point;
    const alreadyOpen = book?.id === edition && load("book", null) === edition;
    if (!(await readVolume(books.findIndex((b) => b.id === edition)))) return;
    if (state.notes) {
      if (alreadyOpen) {
        const stale = notebook.version() !== hit.version;
        if (stale) notebook.load(fresh);
        // Clear any previous search and repaint in place before recording Back.
        if (stale || finder.active()) finder.close();
      }
      if (!notebook.visitId(hit.note, hit.version, hit.block)) {
        backToShelf(visit);
        toast("Notes changed. Results refreshed.");
        return;
      }
    } else if (!finder.jump(state.term, hit)) {
      backToShelf(visit);
      toast("The passage has changed. Try searching again.");
      return;
    }
    linkTrail.at(-1).shelf = visit;
  }
  function countLabel(count, notes) {
    const [singular, plural] = notes ? ["highlight", "highlights"] : ["match", "matches"];
    return count.toLocaleString() + " " + (count === 1 ? singular : plural);
  }
  function group(ed, count, notes) {
    const section = el("section", "passageGroup");
    section.dataset.edition = ed.id;
    const label = el("header");
    const identity = el("div");
    identity.append(el("h2", "", ed.title), el("span", "", authors(ed.credits)));
    label.append(binding(ed), identity, el("small", "", countLabel(count, notes)));
    section.append(label);
    return section;
  }
  function draw(state, row, fragment) {
    const section = group(state.volumes.get(row.id), row.total, false);
    for (const hit of row.results) {
      const item = button("", () => openResult(state, row.id, hit));
      item.dataset.block = hit.block;
      const snippet = finder.preview(hit, state.pattern);
      const excerpt = el("span", "passageExcerpt");
      const label = [
        hit.section,
        hit.page && "Page " + hit.page,
        hit.footnote && "Footnote",
        hit.count > 1 && countLabel(hit.count, false),
      ]
        .filter(Boolean)
        .join(" · ");
      if (label) {
        const location = el("small", "", label);
        location.dir = "auto";
        location.title = label;
        excerpt.append(location);
      }
      excerpt.append(snippet);
      item.append(excerpt, icon("right"));
      section.append(item);
    }
    if (row.total > row.results.reduce((n, x) => n + x.count, 0)) {
      const rest = button("Find all in this book", () => section.querySelector("button").click());
      rest.className = "allPassages";
      section.append(rest);
    }
    fragment.append(section);
  }
  function drawNext(state) {
    if (!state) return;
    const count = Math.min(state.limit, state.rows.length);
    if (state.rendered < count) {
      const fragment = document.createDocumentFragment();
      while (state.rendered < count) draw(state, state.rows[state.rendered++], fragment);
      list.append(fragment);
    }
    more.hidden = state.rendered >= state.rows.length;
  }
  more.onclick = () => {
    if (!current) return;
    if (current.notes) {
      current.limit += noteBatch;
      runNotes(current, true);
      return;
    }
    const next = current.rendered;
    current.limit += batchSize;
    drawNext(current);
    list.children[next]?.querySelector("button")?.focus();
  };
  function finish(state) {
    stop.hidden = true;
    const found =
      countLabel(state.count, state.notes) +
      " in " +
      state.books +
      (state.books === 1 ? " book" : " books");
    const empty = state.notes
      ? state.term
        ? "No matching highlights or notes"
        : "No saved highlights in these books"
      : "No matching passages";
    summary.textContent =
      (state.count ? (state.done ? "" : "Showing ") + found : empty) +
      (state.errors ? " · Couldn’t read " + state.errors : "");
    if (state.returnTo) restoreResult(state);
  }
  function excerpt(state, text, name) {
    const start = state.term ? text.search(state.pattern) : -1;
    const end = start + state.term.length;
    const span =
      start < 0
        ? el(
            "span",
            "",
            text.length > 155 ? text.slice(0, 155).replace(/[\uD800-\uDBFF]$/, "") + "…" : text
          )
        : finder.preview(
            {
              before: text.slice(Math.max(0, start - 55), start),
              match: text.slice(start, end),
              after: text.slice(end, end + 95),
              start,
              continues: end + 95 < text.length,
            },
            state.pattern
          );
    span.className = name;
    span.dir = "auto";
    return span;
  }
  function noteButton(state, edition, version, note) {
    // A highlight can cross many blocks. Open the matching quote, even if
    // it appears well after the start of the selection.
    const quote = state.term && note.citations.find((c) => c.quote.search(state.pattern) !== -1);
    const hit = { note: note.id, version, block: quote?.block };
    const item = button("", () => openResult(state, edition, hit));
    item.dataset.note = note.id;
    item.dataset.color = note.color;
    item.title = "Open " + note.color + " highlight";
    const text = el("span");
    text.append(excerpt(state, note.citations.map((c) => c.quote).join("\n\n"), "noteQuote"));
    if (note.text) text.append(excerpt(state, note.text, "noteBody"));
    item.append(text, icon("right"));
    return item;
  }
  async function runNotes(state, extend = false) {
    more.hidden = true;
    stop.hidden = false;
    let first;
    const matches = (note) =>
      !state.term ||
      note.text.search(state.pattern) !== -1 ||
      note.citations.some((c) => c.quote.search(state.pattern) !== -1);
    for (; state.checked < state.editions.length; state.checked++) {
      const ed = state.editions[state.checked];
      if (state.checked > 0 && state.checked % 8 === 0)
        summary.textContent = "Searching " + state.checked + " of " + state.editions.length + " notebooks…";
      const data = await readNotes(state, ed);
      if (current !== state) return;
      if (state.partial && state.partial.version !== data?.version) return changed();
      if (!data) {
        state.errors++;
        continue;
      }
      const hits = data.notes.filter(matches).reverse();
      if (!hits.length) continue;
      if (state.count === state.limit) break;
      if (!state.partial) {
        list.append(group(ed, hits.length, true));
        state.books++;
      }
      let index = state.partial?.index || 0;
      while (index < hits.length && state.count < state.limit) {
        const item = noteButton(state, ed.id, data.version, hits[index++]);
        list.lastElementChild.append(item);
        first ||= item;
        state.count++;
      }
      // Retain only a cursor when a notebook spans batches. Check its revision
      // again before appending so edits cannot shift the remaining results.
      if (index < hits.length) {
        state.partial = { index, version: data.version };
        break;
      }
      state.partial = null;
    }
    state.done = state.checked === state.editions.length;
    more.hidden = state.done;
    finish(state);
    if (extend) first?.focus();
  }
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
        finish(state);
        return;
      }
    } catch {
      if (current !== state) return;
      stop.hidden = true;
      summary.textContent = "Search interrupted. Refresh the library and try again.";
    }
  }
  function start(term, editions, waiting = false) {
    const notes = scope.value === "notes";
    field.placeholder = notes
      ? "Notes and highlights"
      : scope.value === "titles"
        ? "Search titles and authors"
        : "Search passages";
    if (
      !notes &&
      !waiting &&
      current?.done &&
      !current.notes &&
      current.term === term &&
      current.editions.length === editions.length &&
      editions.every((ed, index) => current.editions[index] === ed)
    )
      return;
    cancel();
    list.replaceChildren();
    panel.setAttribute("aria-label", notes ? "Highlights and notes" : "Full text search results");
    more.textContent = notes ? "Show more highlights" : "Show more books";
    if (waiting) {
      panel.hidden = false;
      summary.textContent = "Checking which books have scans…";
      return;
    }
    panel.hidden = !books.length || (!term && !notes);
    if (panel.hidden) return;
    if (!editions.length) {
      summary.textContent =
        notes && !shelfCards.some((card) => card.state.annotated)
          ? "No saved highlights yet. Select text in a book to highlight it or add a note."
          : "No books match these filters.";
      return;
    }
    if (notes) editions = editions.filter((ed) => ed.hasNotes);
    const state = {
      term,
      notes,
      controller: notes ? new AbortController() : null,
      pattern: term ? finder.pattern(term) : null,
      editions,
      rows: [],
      rendered: 0,
      limit: notes ? noteBatch : batchSize,
      volumes: new Map(editions.map((ed) => [ed.id, ed])),
      checked: 0,
      errors: 0,
      books: 0,
      count: 0,
    };
    current = state;
    stop.hidden = false;
    summary.textContent = notes ? "Searching notes…" : "Searching books…";
    timer = setTimeout(() => (notes ? runNotes(state) : run(state)), term ? 220 : 0);
  }
  scope.onchange = () => {
    updateShelf();
    field.focus();
    field.select();
  };
  function restoreResult(state) {
    const { edition, block, note, scroll } = state.returnTo;
    state.returnTo = null;
    const group = list.querySelector('[data-edition="' + CSS.escape(edition) + '"]');
    const key = note ? "data-note" : "data-block";
    const item = group?.querySelector("button[" + key + '="' + CSS.escape(note || block) + '"]');
    $("library").scrollTop = scroll;
    if (item) {
      item.focus({ preventScroll: true });
      item.scrollIntoView({ block: "nearest" });
    } else if (note) field.focus();
  }
  function restore(point) {
    if (current) {
      current.limit = point.limit;
      current.returnTo = point;
      if (current.done) restoreResult(current);
    }
  }
  return { start, cancel, restore };
})();
