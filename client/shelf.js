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
    $("scope").value = status === "annotated" ? "notes" : "titles";
    $("filterStatus").value = status === "annotated" ? "" : status;
    $("filterScans").value = $("filterAuthor").value = "";
    updateShelf();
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
  let renderedBooks;
  function update() {
    const status = $("filterStatus").value;
    const scope = $("scope").value === "notes" ? "annotated" : status;
    const active = quick.find((node) => node.dataset.shelf === scope);
    $("shelfName").textContent =
      selected?.name ||
      active?.dataset.label ||
      $("filterStatus").selectedOptions[0]?.textContent ||
      "All books";
    $("manageCollection").hidden = !selected;
    for (const item of quick) {
      item.setAttribute("aria-current", String(!selected && item === active));
      const category = item.dataset.shelf;
      const count = String(countBy((c) => qualifies(c, category)));
      if (item.lastElementChild.textContent !== count) item.lastElementChild.textContent = count;
    }
    // Leave the focused collection in the DOM while the shelf changes.
    if (renderedBooks !== books) renderCollections();
    for (const [i, group] of lists.entries())
      $("collections").children[i].setAttribute("aria-current", String(group === selected));
  }
  function renderCollections() {
    renderedBooks = books;
    const rows = document.createDocumentFragment();
    for (const group of lists) {
      const row = button("", () => select(group));
      const ids = new Set(group.ids);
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
  // Editing a collection is a draft. Filtering or cancelling never changes membership.
  let chosen, choiceRows;
  function renderChoices() {
    choiceRows = [];
    const fragment = document.createDocumentFragment();
    for (const card of shelfCards) {
      const ed = card.edition;
      const row = el("label");
      const input = el("input");
      input.type = "checkbox";
      input.value = ed.id;
      input.checked = chosen.has(ed.id);
      const label = el("span", "", ed.title);
      if (card.author) label.append(el("small", "", card.author));
      row.append(input, binding(ed), label);
      fragment.append(row);
      choiceRows.push({ row, search: card.search });
    }
    const empty = el("p", "", "No matching titles.");
    empty.hidden = true;
    fragment.append(empty);
    $("membershipList").replaceChildren(fragment);
    $("membershipList").scrollTop = 0;
    updateCount();
  }
  function updateCount() {
    $("membershipCount").textContent = chosen.size + " selected";
  }
  $("membershipList").onchange = ({ target }) => {
    if (target.checked) chosen.add(target.value);
    else chosen.delete(target.value);
    updateCount();
  };
  $("membershipFilter").oninput = () => {
    const term = normalizeTitle($("membershipFilter").value.trim());
    let count = 0;
    for (const { row, search } of choiceRows) {
      row.hidden = !search.includes(term);
      if (!row.hidden) count++;
    }
    $("membershipList").lastElementChild.hidden = !!count;
    $("membershipList").scrollTop = 0;
  };
  dialog.addEventListener("close", () => {
    $("membershipList").replaceChildren();
    chosen = choiceRows = null;
  });
  function edit(group = null, book = null) {
    editing = group;
    edition = book;
    $("collectionHeading").textContent = editing
      ? "Edit collection"
      : edition
        ? "Add to collections"
        : "New collection";
    choices.replaceChildren();
    chosen = new Set(editing?.ids);
    $("membership").hidden = !!edition || !shelfCards.length;
    if (!$("membership").hidden) {
      $("membershipFilter").value = "";
      renderChoices();
    }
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
    if (!commitProfile(["collections", next])) {
      error("Could not save to this reader profile.");
      return;
    }
    lists.splice(0, lists.length, ...next);
    renderedBooks = null;
    selected = lists[selectedIndex] || null;
    members = new Set(selected?.ids);
    dialog.close();
    if (!edition) {
      select(selected);
      if (!small.matches) rail.querySelector('[aria-current="true"]')?.focus({ preventScroll: true });
    } else {
      arrangeLibrary();
      focusVolume(edition.id);
    }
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
      if (group === editing) return { ...group, name, ids: [...chosen] };
      if (!edition) return group;
      const ids = new Set(group.ids);
      if (checks[i].checked) ids.add(edition.id);
      else ids.delete(edition.id);
      return { ...group, ids: [...ids] };
    });
    if (!editing && name) next.push({ name, ids: edition ? [edition.id] : [...chosen] });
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
    if (!commitProfile([id + ":status", finished ? "finished" : "unread"])) {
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
    let recent;
    if (show && !selected) {
      for (const card of shelfCards) {
        if (card.state.status === "reading" && (!recent || card.state.recent > recent.state.recent))
          recent = card;
      }
    }
    area.hidden = !recent;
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
      el("span", "", pos.section || "Reading progress"),
      el("span", "", recent.state.percent + "%")
    );
    const meter = el("i");
    meter.style.setProperty("--amount", recent.state.percent + "%");
    const action = el("span", "continueLabel", "Continue reading");
    action.prepend(icon("book"));
    block.append(action, heading);
    const byline = authors(ed.credits);
    if (byline) block.append(el("span", "continueAuthor", byline));
    block.append(line, meter);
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
