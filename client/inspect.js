"use strict";
let inspectId,
  inspectData,
  inspectRequest = 0;

// A local correction is display-only. Inspection, notes, citations and imported
// records continue to refer to the original edition.
function shelfEdition(edition) {
  const label = load(edition.id + ":label", null);
  if (!label || typeof label.title !== "string" || !Array.isArray(label.authors)) return edition;
  const credits = label.authors
    .map((name) => ({ role: "author", name }))
    .concat(edition.credits.filter((c) => c.role !== "author"));
  return { ...edition, title: label.title, credits };
}

function authorLine(edition) {
  return edition.credits
    .filter((c) => c.role === "author")
    .map((c) => c.name)
    .join("; ");
}

const shelfEditor = (() => {
  const dialog = $("labelDialog"),
    title = $("labelTitle"),
    byline = $("labelByline"),
    error = $("labelError");
  let original;
  function populate(ed) {
    title.value = ed.title;
    byline.value = authorLine(ed);
    error.hidden = true;
  }
  function open(ed) {
    original = ed;
    populate(shelfEdition(ed));
    showDialog(dialog);
    title.select();
  }
  $("labelRestore").onclick = () => {
    populate(original);
    title.focus();
  };
  $("labelForm").onsubmit = (event) => {
    event.preventDefault();
    const names = byline.value
      .split(";")
      .map((s) => s.trim())
      .filter(Boolean);
    const name = title.value.trim();
    if (!name) {
      error.textContent = "Enter a title.";
      error.hidden = false;
      title.focus();
      return;
    }
    const label =
      name === original.title && names.join("; ") === authorLine(original)
        ? null
        : { title: name, authors: names };
    if (!commitProfile([original.id + ":label", label])) {
      error.textContent = "Could not save to this reader profile.";
      error.hidden = false;
      return;
    }
    dialog.close();
    if (book?.id === original.id) updateBookHeader();
    if (!$("library").hidden) {
      buildLibrary();
      arrangeLibrary();
    }
    const index = books.findIndex((b) => b.id === original.id);
    if (index >= 0) inspectVolume(index);
  };
  return { open };
})();

$("inspectDialog").addEventListener("close", () => {
  if (
    !$("library").hidden &&
    !$("library").hasAttribute("aria-busy") &&
    !document.querySelector("dialog[open]")
  )
    focusVolume(inspectId);
});
$("inspectRead").onclick = () => {
  const index = books.findIndex((b) => b.id === inspectId);
  if (index < 0) toast("This edition has left the library.");
  else readVolume(index);
};

function byteSize(n) {
  if (n < 1024) return n + (n === 1 ? " byte" : " bytes");
  const unit = n >= 1048576 ? 1048576 : 1024;
  return Number((n / unit).toFixed(1)).toLocaleString() + (unit === 1024 ? " KB" : " MB");
}
function languageName(tag) {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" }).of(tag);
  } catch {
    return tag;
  }
}
function metadataRow(list, key, value) {
  if (value !== undefined && value !== null && value !== "") {
    list.append(el("dt", "", key), el("dd", "", String(value)));
  }
}
async function inspectVolume(index) {
  closeMenu(true);
  const request = ++inspectRequest;
  inspectId = books[index].id;
  inspectData = null;
  const ed = books[index];
  const title = el("div", "description");
  title.append(
    el("h3", "", ed.title),
    el("p", "", authors(ed.credits)),
    el("span", "format", "Noumenon " + ed.nou + " · .nou")
  );
  const edit = button("Edit shelf details", () => shelfEditor.open(ed));
  edit.className = "editShelf";
  title.append(edit);
  $("inspectIdentity").replaceChildren(binding(ed, true), title);
  $("bookDetails").replaceChildren(el("p", "", "Reading edition…"));
  $("copyMetadata").disabled = true;
  showDialog($("inspectDialog"));
  $("inspectScroll").scrollTop = 0;
  try {
    const response = await fetch("/inspect/" + editionKey(ed));
    if (!response.ok) throw Error();
    const meta = await response.json();
    if (request !== inspectRequest || !$("inspectDialog").open) return;
    const edition = { ...ed };
    delete edition.previous;
    delete edition.hasNotes;
    inspectData = JSON.stringify({ edition, ...meta }, null, 2);
    $("copyMetadata").disabled = false;
    const facts = el("dl", "facts");
    const display = shelfEdition(ed);
    if (display.title !== ed.title) metadataRow(facts, "Shelf title", display.title);
    if (authorLine(display) !== authorLine(ed))
      metadataRow(facts, "Shelf authors", authors(display.credits) || "None");
    const groups = new Map();
    for (const { role, name } of meta.credits) {
      const whole = ed.credits.some((credit) => credit.role === role && credit.name === name);
      if (whole && role === "author") continue;
      const key = whole ? role : "section-" + role;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(name);
    }
    for (const [role, names] of groups) {
      const label = role[0].toUpperCase() + role.slice(1).replaceAll("-", " ");
      metadataRow(facts, label + (names.length > 1 ? "s" : ""), names.join(", "));
    }
    metadataRow(facts, "Language", languageName(ed.lang));
    metadataRow(facts, "Words", meta.words?.toLocaleString());
    metadataRow(facts, "File", meta.file + " · " + byteSize(meta.bytes));
    metadataRow(facts, "Imported from", meta.source);
    metadataRow(facts, "Work ID", ed.work);
    metadataRow(facts, "Edition ID", ed.id);
    const counts = el("div", "counts");
    for (const [label, value] of [
      ["Sections", meta.counts.sections],
      ["Blocks", meta.counts.blocks],
      ["Notes", meta.counts.notes],
      ["Images", meta.counts.assets],
      ["Page scans", meta.counts.source_pages],
      ["Links", meta.links],
    ]) {
      const item = el("span");
      item.append(el("strong", "", value.toLocaleString()), label);
      counts.append(item);
    }
    $("bookDetails").replaceChildren(counts, facts);
    if (meta.uncertain || meta.issues) $("bookDetails").append(reviewPanel(ed, meta));
  } catch {
    if (request === inspectRequest)
      $("bookDetails").replaceChildren(
        el("p", "", "Could not inspect this edition. Run nou check on the file.")
      );
  }
}
async function restoreReview(visit) {
  const index = books.findIndex((ed) => ed.id === visit.edition);
  if (index < 0) return;
  await inspectVolume(index);
  const review = $("conversionReview");
  if (!$("inspectDialog").open || inspectId !== visit.edition || !review) return;
  review.open = true;
  const source = review.querySelector('[data-page="' + visit.review.page + '"]');
  $("inspectScroll").scrollTop = visit.review.scroll;
  source?.focus({ preventScroll: true });
}
function reviewPanel(ed, meta) {
  const details = el("details", "review");
  details.id = "conversionReview";
  const total = meta.uncertain;
  const heading = total
    ? total.toLocaleString() + " " + (total === 1 ? "page" : "pages") + " to check"
    : "Conversion details";
  details.append(el("summary", "", heading));
  if (total) {
    const message = "Compare uncertain transcripts with the original page before quoting.";
    details.append(el("p", "", message));
    const links = el("div", "reviewPages");
    for (const { page, label } of meta.uncertain_pages) {
      const link = button(label || "#" + page, async () => {
        const index = books.findIndex((b) => b.id === ed.id);
        const visit = shelfVisit(ed.id);
        visit.review = { page, scroll: $("inspectScroll").scrollTop };
        if (!(await readVolume(index))) return;
        const target = pages.findIndex((p) => p.source?.page === page);
        if (target === -1) {
          backToShelf(visit);
          return;
        }
        beforeJump();
        linkTrail.at(-1).shelf = visit;
        setMode("scan", target);
      });
      link.dataset.page = page;
      link.title = "View scan · File page " + page;
      links.append(link);
    }
    details.append(links);
    if (total > links.childElementCount)
      details.append(
        el("small", "", "Showing the first " + links.childElementCount.toLocaleString() + " pages.")
      );
  }
  const list = el("ul");
  for (const { message, count } of meta.review || []) {
    const item = el("li", "", message);
    if (count > 1) item.append(el("small", "", "× " + count));
    list.append(item);
  }
  if (list.childElementCount) details.append(list);
  else if (meta.issues) details.append(el("p", "", "See the review file beside this edition."));
  return details;
}
$("copyMetadata").onclick = async () => {
  if (!inspectData) return;
  try {
    await navigator.clipboard.writeText(inspectData);
    const button = $("copyMetadata");
    button.lastChild.textContent = "Copied";
    setTimeout(() => {
      button.lastChild.textContent = "Copy details";
    }, 1500);
  } catch {
    window.prompt("Copy book details", inspectData);
  }
};
