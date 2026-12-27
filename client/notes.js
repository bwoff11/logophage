"use strict";

// The rendered article can add speakers and controls. Only quote the exact text
// of each intersected block, in reading order, without injected labels.
function selectionCitations(range) {
  const root = range.commonAncestorContainer;
  const one = (root.nodeType === Node.ELEMENT_NODE ? root : root.parentElement)?.closest("[data-block]");
  const fields = one ? [one] : paper.querySelectorAll("[data-block]");
  const citations = [];
  for (const field of fields) {
    if (!range.intersectsNode(field) || field.closest("details:not([open])")) continue;
    const b = blockIndex.get(field.dataset.block);
    if (!b?.text) continue;
    const part = document.createRange();
    part.selectNodeContents(field);
    if (field.contains(range.startContainer)) part.setStart(range.startContainer, range.startOffset);
    if (field.contains(range.endContainer)) part.setEnd(range.endContainer, range.endOffset);
    const prefix = document.createRange();
    prefix.selectNodeContents(field);
    prefix.setEnd(part.startContainer, part.startOffset);
    const plain = (r) => {
      const frag = r.cloneContents();
      frag.querySelectorAll(".speaker").forEach((n) => n.remove());
      return frag.textContent;
    };
    const start = plain(prefix).length,
      quote = plain(part);
    if (!quote.trim()) continue;
    if (!b.text.startsWith(quote, start) || citations.length === 256) return [];
    citations.push(makeCitation(b, start, quote));
  }
  return citations;
}

function makeCitation(block, start, quote) {
  const text = block.text,
    end = start + quote.length;
  const citation = { edition: book.id, block: block.id, quote };
  const unique = (value) => text.indexOf(value) === text.lastIndexOf(value);
  if (unique(quote)) return citation;
  const segments =
    typeof Intl.Segmenter === "function"
      ? new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(text)
      : null;
  for (let width = 6; ; width *= 2) {
    const before = Math.max(0, start - width),
      after = Math.min(text.length, end + width);
    const prefix = segments
      ? text.slice(segments.containing(before).index, start)
      : Array.from(text.slice(0, start)).slice(-width).join("");
    const suffix = segments
      ? text.slice(end, segments.containing(after)?.index ?? text.length)
      : Array.from(text.slice(end)).slice(0, width).join("");
    if (prefix && unique(prefix + quote)) return { ...citation, prefix };
    if (suffix && unique(quote + suffix)) return { ...citation, suffix };
    if (prefix && suffix && unique(prefix + quote + suffix)) return { ...citation, prefix, suffix };
  }
}

async function copyReading(text, message) {
  try {
    await navigator.clipboard.writeText(text);
    toast(message);
  } catch {
    window.prompt("Copy text", text);
  }
}

const notebook = (() => {
  let data,
    draft,
    selection,
    writing = false;
  const dialog = $("noteDialog"),
    menu = $("selection");
  const grouped = new Map();
  const quoteOf = (note) => note.citations.map((c) => c.quote).join("\n\n");
  const jsonLines = (rows) => rows.map((row) => JSON.stringify(row)).join("\n");
  let color = "";
  const matches = () => {
    const query = normalizeTitle($("noteSearch").value.trim());
    return data.notes
      .filter((note) => {
        if (color && color !== note.color) return false;
        if (!query) return true;
        const page = pages[blockIndex.get(note.citations[0].block).page];
        return [note.text, quoteOf(note), page.section.title].some((text) =>
          normalizeTitle(text).includes(query)
        );
      })
      .sort((a, b) => {
        const pos = (note) => blockIndex.get(note.citations[0].block).order;
        const delta = pos(a) - pos(b);
        if (delta) return delta;
        const col = (note) =>
          grouped.get(note.citations[0].block).find((item) => item.id === note.id).start;
        return col(a) - col(b);
      });
  };
  $("noteSearch").oninput = list;
  for (const button of $("noteFilter").querySelectorAll("button"))
    button.onclick = () => {
      color = color === button.dataset.color ? "" : button.dataset.color;
      list();
    };
  function index(value) {
    data = value;
    grouped.clear();
    for (const note of data?.notes || [])
      for (const c of note.citations) {
        const text = blockIndex.get(c.block).text;
        const prefix = c.prefix || "";
        const start = text.indexOf(prefix + c.quote + (c.suffix || "")) + prefix.length;
        if (!grouped.has(c.block)) grouped.set(c.block, []);
        grouped
          .get(c.block)
          .push({
            role: "highlight",
            id: note.id,
            color: note.color,
            text: note.text,
            start,
            end: start + c.quote.length,
          });
      }
    if (data) {
      book.hasNotes = !!data.notes.length;
      if (books[bookIndex]) books[bookIndex].hasNotes = book.hasNotes;
    }
    list();
  }
  function list() {
    const panel = $("noteList");
    panel.replaceChildren();
    $("noteFilter").hidden = !(data?.notes.length > 1);
    if ($("noteFilter").hidden) {
      $("noteSearch").value = "";
      color = "";
    }
    for (const item of $("noteFilter").querySelectorAll("button"))
      item.setAttribute("aria-pressed", String(color === item.dataset.color));
    $("noteTools").hidden = !data?.notes.length;
    if (!data) {
      panel.append(
        el("p", "", "Could not load the notebook. Check the .nou.notes.jsonl file beside this edition.")
      );
      return;
    }
    if (!data.notes.length) panel.append(el("p", "", "Select a passage to highlight it or add a note."));
    const filtered = matches();
    $("copyNotes").disabled = $("copyCitations").disabled = !filtered.length;
    if (!filtered.length && data.notes.length) panel.append(el("p", "", "No matching highlights."));
    for (const note of filtered) {
      const first = blockIndex.get(note.citations[0].block);
      const page = pages[first.page];
      const row = el("div", "noteRow");
      row.dataset.color = note.color;
      const jump = button("", () => visit(note));
      jump.className = "noteJump";
      const label = el("small", "", page.section.title + " · " + page.label);
      jump.append(label, el("span", "noteExcerpt", quoteOf(note)));
      if (note.text) jump.append(el("span", "noteBody", note.text));
      const change = button("", () => edit(note));
      change.title = "Edit note";
      change.className = "editNote";
      change.setAttribute("aria-label", "Edit note");
      change.append(icon("edit"));
      row.append(jump, change);
      panel.append(row);
    }
  }
  function visit(note) {
    if (mobile.matches) sidebar(false);
    const block = blockIndex.get(note.citations[0].block);
    beforeJump();
    setMode("text", block.page);
    const target = paper.querySelector('[data-note="' + note.id + '"]');
    if (!target) return;
    revealPassage(target);
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
      target.animate(
        [
          { outline: "2px solid var(--active)", outlineOffset: "3px" },
          { outline: "2px solid transparent", outlineOffset: "8px" },
        ],
        800
      );
  }
  function repaint() {
    if (!rendered) return;
    for (const node of paper.querySelectorAll("[data-block]")) {
      const id = node.dataset.block;
      if (!grouped.has(id) && !node.querySelector(".highlight")) continue;
      node.replaceChildren();
      annotated(node, blockIndex.get(id), !node.closest(".contents-row"));
    }
  }

  async function persist(notes, success) {
    if (writing || !data) return;
    const edition = book;
    const version = data.version;
    // The user can keep typing, or open another highlight, during a disk write.
    const editor = dialog.open ? draft : null;
    const submittedText = $("noteText").value;
    const submittedColor = editor?.color;
    writing = true;
    $("saveNote").disabled = $("removeNote").disabled = true;
    try {
      const result = await fetch("/notes/" + editionKey(edition), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ version, notes }),
      });
      const value = await result.json();
      if (!result.ok) throw Error(value.message || "Check that your library is writable.");
      if (edition !== book) return;
      index(value);
      getSelection().removeAllRanges();
      repaint();
      if (editor && dialog.open && draft === editor) {
        if ($("noteText").value !== submittedText || draft.color !== submittedColor) {
          $("noteHeading").textContent = "Unsaved changes";
          $("removeNote").hidden = !value.notes.some((n) => n.id === editor.id);
          $("removeNote").textContent = "Remove";
          return;
        }
        dialog.close();
      }
      toast(success);
    } catch (error) {
      const message = "Could not save. " + error.message;
      if (editor && dialog.open && draft === editor) {
        $("noteError").hidden = false;
        $("noteError").textContent = message;
      } else toast(message);
    } finally {
      writing = false;
      $("saveNote").disabled = $("removeNote").disabled = false;
    }
  }
  function paintChoice() {
    for (const item of $("noteColors").children) {
      const active = item.dataset.color === draft.color;
      item.setAttribute("aria-pressed", String(active));
      item.replaceChildren(...(active ? [icon("check")] : []));
    }
  }
  function edit(note) {
    draft = { ...note };
    $("noteQuote").textContent = quoteOf(note);
    $("noteText").value = note.text;
    $("noteError").hidden = true;
    const existing = data.notes.some((n) => n.id === note.id);
    $("noteHeading").textContent = existing ? "Edit highlight" : "Add note";
    $("removeNote").hidden = !existing;
    $("removeNote").textContent = "Remove";
    paintChoice();
    menu.hidden = true;
    showDialog(dialog);
    $("noteText").focus();
  }
  $("noteColors").onclick = (event) => {
    const button = event.target.closest("button");
    if (button) {
      draft.color = button.dataset.color;
      paintChoice();
    }
  };
  $("saveNote").onclick = () => {
    draft.text = $("noteText").value.trim();
    save("highlightColor", draft.color);
    const updated = data.notes.filter((note) => note.id !== draft.id);
    persist([...updated, draft], "Saved to Notes");
  };
  dialog.onkeydown = (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      $("saveNote").click();
    }
  };
  $("removeNote").onclick = () => {
    const button = $("removeNote");
    if (button.textContent === "Remove") {
      button.textContent = "Confirm removal";
      return;
    }
    persist(
      data.notes.filter((note) => note.id !== draft.id),
      "Highlight removed"
    );
  };
  paper.addEventListener("click", (event) => {
    if (!getSelection().isCollapsed || event.target.closest("a")) return;
    const id = event.target.closest("[data-note]")?.dataset.note;
    if (!id) return;
    const note = data.notes.find((n) => n.id === id);
    if (note) edit(note);
  });
  $("copyNotes").onclick = () => {
    const rows = matches().map((note) => {
      const page = pages[blockIndex.get(note.citations[0].block).page];
      const quote = quoteOf(note)
        .split("\n")
        .map((line) => "> " + line)
        .join("\n");
      return (
        "## " +
        page.section.title +
        " · " +
        page.label +
        "\n\n" +
        quote +
        (note.text ? "\n\n" + note.text : "")
      );
    });
    copyReading("# " + book.title + "\n\n" + rows.join("\n\n"), "Notes copied as Markdown");
  };
  $("copyCitations").onclick = () =>
    copyReading(jsonLines(matches().flatMap((n) => n.citations)), "Citations copied as JSON Lines");

  function position(range) {
    const r = range.getBoundingClientRect();
    const height = menu.offsetHeight + 8;
    const top = r.top > height ? r.top - height : Math.min(innerHeight - height, r.bottom + 6);
    menu.style.top = Math.max(5, top) + "px";
    menu.style.left =
      Math.max(6, Math.min(innerWidth - menu.offsetWidth - 6, r.left + (r.width - menu.offsetWidth) / 2)) +
      "px";
  }
  function onSelection() {
    menu.hidden = true;
    selection = null;
    const selected = getSelection();
    if (
      !selected.rangeCount ||
      selected.isCollapsed ||
      !$("library").hidden ||
      document.querySelector("dialog[open]")
    )
      return;
    const range = selected.getRangeAt(0);
    if (!paper.contains(range.commonAncestorContainer)) return;
    const text = selected.toString();
    if (!text.trim()) return;
    const citations = selectionCitations(range);
    selection = { citations, text };
    $("google").disabled = text.length > 4096 || Array.from(text).length > 2048;
    $("google").title = $("google").disabled
      ? "Select up to 2,048 characters"
      : "Send this exact phrase to Google";
    $("copy").hidden = !citations.length;
    $("copy").lastChild.textContent = citations.length > 1 ? "Copy citations" : "Copy citation";
    $("highlight").hidden = $("addNote").hidden = !data || !citations.length;
    menu.hidden = false;
    position(range);
  }
  function selectedNote() {
    const citations = selection.citations;
    const existing = data.notes.find(
      (n) =>
        n.citations.length === citations.length &&
        n.citations.every((c, i) =>
          ["block", "quote", "prefix", "suffix"].every((k) => c[k] === citations[i][k])
        )
    );
    if (existing) return existing;
    const id = Array.from(crypto.getRandomValues(new Uint32Array(4)), (n) =>
      n.toString(16).padStart(8, "0")
    ).join("");
    return { id, color: load("highlightColor", "gold"), text: "", citations };
  }
  $("highlight").onclick = () => {
    const note = selectedNote();
    if (data.notes.includes(note)) {
      edit(note);
      return;
    }
    persist([...data.notes, note], "Highlighted · See Notes");
  };
  $("addNote").onclick = () => edit(selectedNote());
  $("copy").onclick = async () => {
    await copyReading(jsonLines(selection.citations), "Citation copied");
    getSelection().removeAllRanges();
  };
  $("google").onclick = async () => {
    if (!selection) return;
    try {
      const response = await fetch("/search", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ browser: settings.browser, text: selection.text }),
      });
      if (!response.ok) throw Error();
      menu.hidden = true;
    } catch {
      toast("Could not open the browser. Check Reading settings.");
    }
  };
  document.addEventListener("selectionchange", onSelection);
  vp.addEventListener(
    "scroll",
    () => {
      menu.hidden = true;
    },
    { passive: true }
  );
  menu.onmousedown = (event) => event.preventDefault();
  return {
    load: (value) => {
      $("noteSearch").value = "";
      color = "";
      index(value);
    },
    spans: (id) => grouped.get(id) || [],
  };
})();
