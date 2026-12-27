"use strict";

// A collection belongs to this reader profile. The edition on disk is immutable.
const shelves = (() => {
  const rail = $("libraryRail"),
    dialog = $("collectionDialog"),
    field = $("collectionName");
  const small = matchMedia("(max-width: 900px)");
  const choices = $("collectionChoices");
  const lists = load("collections", []);
  let selected = null,
    editing = null,
    edition = null;
  let members = new Set();
  const countBy = (predicate) => shelfCards.filter(predicate).length;
  function railOpen(show) {
    const wasOpen = $("library").classList.contains("railOpen");
    $("library").classList.toggle("railOpen", show && small.matches);
    $("showRail").setAttribute("aria-expanded", String(show && small.matches));
    rail.inert = small.matches && !show;
    document.querySelector(".shelves").inert = small.matches && show;
    if (show && small.matches) $("hideRail").focus();
    else if (wasOpen && small.matches) $("showRail").focus({ preventScroll: true });
  }
  $("shelfShade").onclick = $("hideRail").onclick = () => railOpen(false);
  $("showRail").onclick = () => railOpen(true);
  small.onchange = () => railOpen(false);
  railOpen(false);
  $("libraryKeys").onclick = () => showDialog($("keys"));
  const quick = Array.from($("quickShelves").children);
  for (const item of quick) {
    item.dataset.label = item.textContent;
    item.append(el("small"));
    item.onclick = () => select(null, item.dataset.shelf);
  }
  function select(list, status = "") {
    selected = list;
    members = new Set(list?.ids);
    railOpen(false);
    $("librarySearch").value = "";
    $("filterStatus").value = status;
    $("filterScans").value = $("filterAuthor").value = "";
    $("library").scrollTop = 0;
    arrangeLibrary();
  }
  function qualifies(card, value) {
    if (!value) return true;
    if (value === "pinned") return pins.has(card.edition.id);
    if (value === "bookmarked" || value === "annotated") return card.state[value];
    return card.state.status === value;
  }
  function accepts(card, status) {
    return qualifies(card, status) && (!selected || members.has(card.edition.id));
  }
  function update() {
    const status = $("filterStatus").value;
    const active = quick.find((node) => node.dataset.shelf === status);
    $("shelfName").textContent =
      selected?.name ||
      active?.dataset.label ||
      $("filterStatus").selectedOptions[0]?.textContent ||
      "All books";
    $("manageCollection").hidden = !selected;
    for (const item of quick) {
      item.setAttribute("aria-current", String(!selected && item === active));
      item.lastElementChild.textContent = countBy((c) => qualifies(c, item.dataset.shelf));
    }
    const rows = document.createDocumentFragment();
    for (const group of lists) {
      const row = button("", () => select(group));
      const ids = new Set(group.ids);
      row.setAttribute("aria-current", String(group === selected));
      row.append(
        icon("folder"),
        el("span", "", group.name),
        el(
          "small",
          "",
          countBy((c) => ids.has(c.edition.id))
        )
      );
      row.title = group.name;
      rows.append(row);
    }
    if (!lists.length) {
      const add = button("New collection", () => edit());
      add.className = "firstCollection";
      add.prepend(icon("plus"));
      rows.append(add);
    }
    $("collections").replaceChildren(rows);
  }
  function edit(group = null, book = null) {
    editing = group;
    edition = book;
    $("collectionHeading").textContent = editing
      ? "Edit collection"
      : edition
        ? "Add to collections"
        : "New collection";
    choices.replaceChildren();
    if (edition) {
      choices.append(el("p", "", edition.title));
      for (const list of lists) {
        const row = el("label");
        const input = el("input");
        input.type = "checkbox";
        input.checked = list.ids.includes(edition.id);
        row.append(input, document.createTextNode(list.name));
        choices.append(row);
      }
    }
    $("collectionDelete").hidden = !editing;
    $("collectionDelete").textContent = "Delete collection";
    $("collectionSave").textContent = edition || editing ? "Save" : "Create";
    $("namePrompt").textContent = edition ? "New collection" : "Collection name";
    $("collectionError").hidden = true;
    field.value = editing?.name || "";
    field.required = !edition || !lists.length;
    showDialog(dialog);
    (choices.querySelector("input") || field).focus();
  }
  function error(message) {
    $("collectionError").textContent = message;
    $("collectionError").hidden = false;
  }
  function commit(next, selectedIndex) {
    if (!save("collections", next)) {
      error("Could not save to this reader profile.");
      return;
    }
    lists.splice(0, lists.length, ...next);
    selected = lists[selectedIndex] || null;
    members = new Set(selected?.ids);
    dialog.close();
    if (!edition) select(selected);
    else arrangeLibrary();
  }
  $("collectionForm").onsubmit = (event) => {
    event.preventDefault();
    const name = field.value.trim();
    if (!name && field.required) {
      error("Enter a collection name.");
      return;
    }
    if (name && lists.some((c) => c !== editing && collator.compare(name, c.name) === 0)) {
      error("That collection already exists.");
      return;
    }
    const checks = choices.querySelectorAll("input");
    const next = lists.map((group, i) => {
      if (group === editing) return { ...group, name };
      if (!edition) return group;
      const ids = new Set(group.ids);
      if (checks[i].checked) ids.add(edition.id);
      else ids.delete(edition.id);
      return { ...group, ids: [...ids] };
    });
    if (!editing && name) next.push({ name, ids: edition ? [edition.id] : [] });
    commit(next, editing ? lists.indexOf(editing) : edition ? lists.indexOf(selected) : next.length - 1);
  };
  $("collectionDelete").onclick = () => {
    if (!editing) return;
    const action = $("collectionDelete");
    if (action.textContent === "Delete collection") {
      action.textContent = "Confirm deletion";
      error("Only this collection will be removed. All books will remain in the library.");
      return;
    }
    commit(
      lists.filter((group) => group !== editing),
      -1
    );
  };
  $("manageCollection").onclick = () => edit(selected);
  $("newCollection").onclick = () => edit();
  $("menuShelve").onclick = () => {
    const ed = books[menuIndex];
    closeMenu(true);
    edit(null, shelfEdition(ed));
  };
  $("menuFinished").onclick = () => {
    const id = books[menuIndex].id;
    const card = shelfCards[menuIndex];
    const finished = card.state.status !== "finished";
    if (!save(id + ":status", finished ? "finished" : "unread")) {
      toast("Could not update reading status.");
      return;
    }
    closeMenu(true);
    refreshCard(card);
    arrangeLibrary();
    toast(finished ? "Marked as finished" : "Marked as unread. Reading position kept.");
  };
  $("menuCover").onclick = () => {
    const ed = books[menuIndex];
    const cloth = !clothFor(ed);
    save(ed.id + ":cloth", cloth);
    closeMenu(true);
    shelfCards[menuIndex].element.querySelector(".binding").replaceWith(binding(shelfEdition(ed)));
    if (book?.id === ed.id) updateBookHeader();
    resumeKey = "";
    arrangeLibrary();
  };
  let resumeKey = "";
  function resume(show) {
    const area = $("resumeCard");
    const recent = shelfCards
      .filter((c) => c.state.status === "reading")
      .sort((a, b) => b.state.recent - a.state.recent)[0];
    area.hidden = !show || !!selected || !recent;
    if (area.hidden) return;
    const ed = recent.edition;
    const pos = load(ed.id + ":position", {});
    const next = JSON.stringify([
      ed.id,
      ed.title,
      authors(ed.credits),
      recent.state.recent,
      recent.state.percent,
      pos.index,
    ]);
    if (next === resumeKey) return;
    resumeKey = next;
    const open = button("", () => readVolume(books.findIndex((b) => b.id === ed.id)));
    const block = el("span", "continueText");
    const heading = el("span", "continueTitle", ed.title);
    heading.title = ed.title;
    const line = el("span", "continueInfo");
    line.append(
      el("span", "", pos.section || authors(ed.credits)),
      el("span", "", recent.state.percent + "%")
    );
    const meter = el("i");
    meter.style.setProperty("--amount", recent.state.percent + "%");
    block.append(el("span", "continueLabel", "Continue reading"), heading, line, meter);
    const arrow = el("span", "continueArrow");
    arrow.append(icon("arrow"));
    open.append(binding(ed), block, arrow);
    area.replaceChildren(open);
  }
  function prepareMenu(ed, state) {
    $("menuFinished").lastChild.textContent = state.status === "finished" ? "Mark unread" : "Mark finished";
    $("menuCover").hidden = !ed.cover;
    $("menuCover").lastChild.textContent = clothFor(ed) ? "Use original cover" : "Use cloth cover";
  }
  return {
    accepts,
    update,
    resume,
    prepareMenu,
    railOpen,
    hasSelection: () => !!selected,
    reset: () => {
      selected = null;
    },
  };
})();
