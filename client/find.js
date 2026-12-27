"use strict";

// Keep the active highlights while editing a new query. Each result row
// represents a passage, but F3 steps through every individual occurrence.
const finder = (() => {
  const dialog = $("searchDialog"),
    input = $("query"),
    list = $("results");
  const flags = ["caseSensitive", "wholeWord"];
  let draft,
    active,
    current = -1,
    shown = 0,
    timer;
  const checked = (id) => $(id).getAttribute("aria-pressed") === "true";
  function pattern(term, exact = false, whole = false) {
    const escaped = term.replace(/[.*+?^$(){}|[\]\\]/g, "\\$&");
    const word = "[\\p{L}\\p{N}\\p{M}_]";
    return new RegExp(
      whole ? "(?<!" + word + ")" + escaped + "(?!" + word + ")" : escaped,
      exact ? "gu" : "giu"
    );
  }
  // Show whole words at a cut, and keep a bounded excerpt for unspaced text.
  function preview({ before, match, after, start, continues }, pattern) {
    if (start > before.length) {
      before = before.replace(/^[\uDC00-\uDFFF]/, "").replace(/^\S{0,20}\s+/u, "");
      before = "… " + before;
    }
    if (continues) {
      after = after.replace(/[\uD800-\uDBFF]$/, "").replace(/\s+\S{0,20}$/u, "");
      after += "…";
    }
    const snippet = el("span");
    snippet.dir = "auto";
    snippet.append(before, el("mark", "", match));
    // The server returns the first match in a block. Match the remaining
    // context here with the same case and word boundaries as Find.
    const rest = match + after;
    let pos = match.length;
    pattern.lastIndex = pos;
    for (const hit of rest.matchAll(pattern)) {
      snippet.append(rest.slice(pos, hit.index), el("mark", "", hit[0]));
      pos = hit.index + hit[0].length;
    }
    snippet.append(rest.slice(pos));
    return snippet;
  }
  function search(term, exact, whole) {
    const re = pattern(term, exact, whole);
    const groups = [],
      byId = new Map();
    let total = 0;
    function collect(record, page, footnote) {
      const text = record.text;
      if (!text) return;
      const hits = [];
      let hit;
      while ((hit = re.exec(text)) !== null) hits.push(hit.index);
      if (!hits.length) return;
      const group = { page, footnote, text, first: total, starts: Uint32Array.from(hits) };
      total += hits.length;
      groups.push(group);
      byId.set(record.id, group);
    }
    for (const block of blocks) {
      collect(block, block.page, false);
      for (const note of block.notes) collect(note, block.page, true);
    }
    return { term, exact, whole, groups, byId, total };
  }
  function more() {
    const frag = document.createDocumentFragment();
    const end = Math.min(draft.groups.length, shown + 50);
    const re = pattern(draft.term, draft.exact, draft.whole);
    for (; shown < end; shown++) {
      const group = draft.groups[shown],
        page = pages[group.page];
      const { text, starts, first, footnote } = group;
      const pos = starts[0],
        after = pos + draft.term.length;
      const entry = button("", () => choose(draft, first));
      const title =
        page.section.title +
        (page.source ? " · Page " : " · Loc. ") +
        page.label +
        (footnote ? " · Footnote" : "") +
        (starts.length > 1 ? " · " + starts.length + " matches" : "");
      const snippet = preview(
        {
          before: text.slice(Math.max(0, pos - 55), pos),
          match: text.slice(pos, after),
          after: text.slice(after, after + 95),
          start: pos,
          continues: after + 95 < text.length,
        },
        re
      );
      entry.append(el("small", "", title), snippet);
      frag.append(entry);
    }
    list.append(frag);
    $("moreResults").hidden = shown === draft.groups.length;
  }
  function refresh() {
    clearTimeout(timer);
    const term = input.value.trim(),
      exact = checked(flags[0]),
      whole = checked(flags[1]);
    if (draft && draft.term === term && draft.exact === exact && draft.whole === whole) return;
    draft = term ? search(term, exact, whole) : null;
    list.replaceChildren();
    list.scrollTop = 0;
    shown = 0;
    $("moreResults").hidden = true;
    $("resultSummary").textContent = !draft
      ? "Search text and footnotes"
      : !draft.total
        ? "No matches"
        : draft.total.toLocaleString() + (draft.total === 1 ? " match" : " matches");
    if (draft?.total) more();
  }
  function show(prefill = true) {
    const selected = getSelection();
    if (prefill && !selected.isCollapsed && paper.contains(selected.anchorNode)) {
      input.value = selected.toString().trim().slice(0, input.maxLength);
    }
    showDialog(dialog);
    input.focus();
    input.select();
    refresh();
  }
  function spans(id) {
    const group = active?.byId.get(id);
    if (!group) return [];
    // A one-letter query in a long chapter must not create a DOM node per letter.
    const onlyOne = active.total > 2000;
    const start = onlyOne ? current - group.first : 0;
    if (start < 0 || start >= group.starts.length) return [];
    const end = onlyOne ? start + 1 : group.starts.length;
    const ranges = [];
    for (let i = start; i < end; i++) {
      const pos = group.starts[i],
        number = group.first + i;
      ranges.push({
        role: "match",
        start: pos,
        end: pos + active.term.length,
        number,
        current: current === number,
      });
    }
    return ranges;
  }
  function choose(state, number) {
    if (!state?.total) return;
    const firstJump = !active || active !== state;
    if (firstJump) beforeJump();
    active = state;
    current = (number + state.total) % state.total;
    let lo = 0,
      hi = state.groups.length - 1;
    while (lo < hi) {
      const mid = Math.ceil((lo + hi) / 2);
      if (state.groups[mid].first <= current) lo = mid;
      else hi = mid - 1;
    }
    if (dialog.open) dialog.close();
    syncTools();
    $("matchNumber").textContent = state.citation ? "Citation" : current + 1 + " / " + state.total;
    $("earlierMatch").hidden = $("laterMatch").hidden = !!state.citation;
    if (firstJump || state.total > 2000) rendered = null;
    else for (const mark of paper.querySelectorAll("mark.current")) mark.classList.remove("current");
    setMode("text", state.groups[lo].page);
    const marks = paper.querySelectorAll('mark[data-match="' + current + '"]');
    if (marks.length) {
      for (const mark of marks) mark.classList.add("current");
      revealPassage(marks[0]);
    }
    vp.focus({ preventScroll: true });
  }
  function move(direction) {
    if (!active) {
      show();
      return;
    }
    choose(active, current + direction);
  }
  function reset(invalidate = false) {
    clearTimeout(timer);
    current = -1;
    draft = active = null;
    input.value = "";
    list.replaceChildren();
    syncTools();
    if (invalidate) rendered = null;
  }
  function close() {
    const point = locationNow();
    reset(true);
    go(point.index, point.offset, point.anchor);
    vp.focus({ preventScroll: true });
  }
  input.oninput = () => {
    clearTimeout(timer);
    draft = null;
    list.replaceChildren();
    $("moreResults").hidden = true;
    $("resultSummary").textContent = "Searching…";
    timer = setTimeout(refresh, 100);
  };
  dialog.onkeydown = (event) => {
    if (event.target === input && event.key === "Enter") {
      event.preventDefault();
      refresh();
      choose(draft, 0);
      return;
    }
    if (!["ArrowDown", "ArrowUp"].includes(event.key)) return;
    event.preventDefault();
    refresh();
    if (event.target === input) list.firstElementChild?.focus();
    else if (list.contains(event.target)) {
      if (event.key === "ArrowUp") (event.target.previousElementSibling || input).focus();
      else {
        if (!event.target.nextElementSibling && !$("moreResults").hidden) more();
        event.target.nextElementSibling?.focus();
      }
    }
  };
  for (const id of flags)
    $(id).onclick = () => {
      pressed(id, !checked(id));
      refresh();
      input.focus();
    };
  $("earlierMatch").onclick = () => move(-1);
  $("laterMatch").onclick = () => move(1);
  $("endFind").onclick = close;
  $("matchNumber").onclick = () => show(false);
  $("searchButton").onclick = () => show();
  $("moreResults").onclick = () => {
    const next = shown;
    more();
    list.children[next]?.focus();
  };
  function cite(citation) {
    const block = blockIndex.get(citation.block);
    if (!block?.text?.startsWith(citation.quote, citation.start)) return false;
    const group = { page: block.page, first: 0, starts: [citation.start] };
    input.value = citation.quote.slice(0, input.maxLength);
    choose(
      {
        groups: [group],
        byId: new Map([[citation.block, group]]),
        term: citation.quote,
        total: 1,
        citation: true,
      },
      0
    );
    return true;
  }
  function jump(term, hit) {
    for (const id of flags) pressed(id, false);
    input.value = term;
    const state = search(term, false, false),
      group = state.byId.get(hit.block);
    if (!group) return false;
    const match = group.starts.indexOf(hit.start);
    if (match < 0) return false;
    choose(state, group.first + match);
    return true;
  }
  return { spans, show, move, close, reset, jump, cite, preview, pattern, active: () => !!active };
})();
