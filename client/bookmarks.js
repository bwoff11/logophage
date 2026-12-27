"use strict";

// Printed pages keep one marker across Scan and Text. In a reflowable book,
// a logical page may span many screens. Save independent text anchors there.
const bookmarks = (() => {
  const pin = $("pin"),
    list = $("bookmarks");
  let groups = new Map(),
    active;
  const buttons = new WeakMap();
  function read() {
    groups.clear();
    active = null;
    const saved = load(book.id + ":bookmarks", []);
    const spots = load(book.id + ":spots", {});
    for (const index of saved) {
      if (!pages[index]) continue;
      const { others = [], ...first } = spots[index] || { index, offset: 0, mode: "text" };
      groups.set(index, [first, ...others]);
    }
    renderList();
  }
  function current(point) {
    const group = groups.get(point.index);
    if (!group) return;
    if (pages[point.index].source) return group[0];
    const here = point.anchor;
    const exact = group.find(({ anchor: a }) =>
      !a ? !here : a.block === here?.block && a.footnote === here?.footnote && a.char === here?.char
    );
    if (exact) return exact;
    if (!here) return;
    // Font changes move a saved word within a line or column. Do not open
    // collapsed footnotes just to check whether an existing mark is visible.
    const view = vp.getBoundingClientRect();
    return group.find(({ anchor }) => {
      if (!anchor) return false;
      const rect = anchorRect(anchor, false);
      if (!rect?.height) return false;
      if (pagination.active()) return pagination.visible(rect);
      const distance = rect.top - view.top;
      return distance >= -rect.height && distance < Math.max(2 * rect.height, view.height * 0.12);
    });
  }
  function sync(point) {
    const marker = current(point);
    if (marker === active) return;
    buttons.get(active)?.removeAttribute("aria-current");
    active = marker;
    buttons.get(active)?.setAttribute("aria-current", "true");
    pressed("pin", !!marker);
    pin.title = marker ? "Remove bookmark" : "Bookmark page";
    pin.setAttribute("aria-label", pin.title);
  }
  function sortKey(point) {
    const a = point.anchor;
    const b = footnotes.get(a?.footnote) || blockIndex.get(a?.block);
    return [
      b?.order ?? (b ? blockIndex.get(b.target.block)?.order : -1),
      a?.footnote ? 1 : 0,
      a?.char || 0,
    ];
  }
  function comparePoints(a, b) {
    const aa = sortKey(a),
      bb = sortKey(b);
    return aa[0] - bb[0] || aa[1] - bb[1] || aa[2] - bb[2];
  }
  function renderList() {
    list.replaceChildren();
    if (!groups.size) list.append(el("p", "", "Use the bookmark icon to save your place here."));
    for (const index of [...groups.keys()].sort((a, b) => a - b)) {
      const group = groups.get(index),
        page = pages[index];
      for (const [n, point] of group.entries()) {
        const entry = navItem(list, page.section.title, index);
        if (group.length > 1) entry.lastElementChild.textContent = page.label + " · " + (n + 1);
        const a = point.anchor;
        const block =
          footnotes.get(a?.footnote) ||
          blockIndex.get(a?.block) ||
          page.blocks.find((b) => b.text && b.role !== "heading");
        if (block?.text) {
          const offset = a?.char || 0;
          const preview = block.text
            .slice(offset, offset + 145)
            .replace(/[\uD800-\uDBFF]$/, "")
            .trim();
          if (preview) entry.firstElementChild.append(el("em", "", preview));
        }
        entry.onclick = () => {
          if (mobile.matches) sidebar(false);
          beforeJump();
          mode = point.mode;
          go(index, point.offset, point.anchor);
          vp.focus({ preventScroll: true });
        };
        buttons.set(point, entry);
      }
    }
    active = null;
  }
  pin.onclick = (event) => {
    if (event.detail) vp.focus({ preventScroll: true });
    const point = locationNow();
    const marked = current(point);
    const group = groups.get(at) || [];
    const next = marked ? group.filter((item) => item !== marked) : [...group, point].sort(comparePoints);
    const updated = new Map(groups);
    if (next.length) updated.set(at, next);
    else updated.delete(at);
    // Keep the original {page: firstPoint} storage layout readable.
    const spots = {};
    for (const [index, [first, ...others]] of updated)
      spots[index] = others.length ? { ...first, others } : first;
    if (!commitProfile([book.id + ":spots", spots], [book.id + ":bookmarks", [...updated.keys()]])) {
      toast("Could not save bookmarks in this reader profile.");
      return;
    }
    groups = updated;
    renderList();
    sync(point);
    toast(marked ? "Bookmark removed" : "Bookmark added");
  };
  return { read, sync };
})();
