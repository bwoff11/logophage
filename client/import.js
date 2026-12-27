"use strict";
// The browser supplies only selected bytes and a filename. All conversion stays local.
(() => {
  const input = $("fileInput"),
    dialog = $("importDialog"),
    list = $("queue");
  const CHUNK = 1024 * 1024;
  let entries = [],
    running = false,
    stopping = false,
    finished = false,
    ocr = false;
  getJSON("/capabilities")
    .then((data) => {
      ocr = data.ocr;
    })
    .catch(() => {});

  async function post(path, data = {}) {
    const raw = data instanceof ArrayBuffer;
    const response = await fetch("/import" + path, {
      method: "POST",
      headers: { "Content-Type": raw ? "application/octet-stream" : "application/json" },
      body: raw ? data : JSON.stringify(data),
    });
    const result = await response.json().catch(() => ({}));
    if (!response.ok) throw Error(result.message || "Could not reach the importer.");
    return result;
  }

  function summary(message) {
    $("importStatus").textContent = message;
    const badge = $("importProgress");
    badge.hidden = dialog.open || !(running || finished);
    badge.replaceChildren(icon(running ? "book" : "check"), document.createTextNode(message));
  }
  function update() {
    const count = entries.length;
    const ready = entries.filter((e) => !e.error).length;
    $("importIntro").hidden = running || finished;
    $("queueMore").hidden = running || finished;
    $("stopImport").hidden = !running;
    $("stopImport").disabled = stopping;
    $("stopImport").textContent = stopping ? "Cancelling…" : count === 1 ? "Cancel" : "Cancel remaining";
    $("runImport").disabled = !running && !finished && !ready;
    $("runImport").textContent = running
      ? "Hide"
      : finished
        ? "Done"
        : "Import " + (ready || "") + (ready === 1 ? " book" : " books");
    $("importHeading").textContent = running
      ? "Importing books"
      : finished
        ? "Import results"
        : "Add books";
    if (!running && !finished) summary("");
  }
  function dismiss() {
    // A dialog close event can arrive after a second drop has already reopened it.
    if (dialog.open) return;
    if (running) {
      summary($("importStatus").textContent);
      return;
    }
    entries = [];
    finished = false;
    list.replaceChildren();
    summary("");
  }
  dialog.addEventListener("close", dismiss);
  function reveal() {
    showDialog(dialog);
    $("importProgress").hidden = true;
  }
  function choose() {
    if (running || finished) {
      reveal();
      return;
    }
    input.value = "";
    input.click();
  }
  function metadata(entry, ext) {
    const details = el("details", "importOptions");
    details.append(el("summary", "", "Book details"));
    const field = (key, label, placeholder, max) => {
      const row = el("label", "", label);
      const input = el("input");
      input.type = "text";
      input.placeholder = placeholder;
      input.maxLength = max;
      input.autocomplete = "off";
      input.oninput = () => {
        entry[key] = input.value.trim();
      };
      row.append(input);
      details.append(row);
    };
    field("title", "Title", "Use the book title", 512);
    field("authors", "Authors", "Separate names with a semicolon", 1000);
    field("lang", "Language", "e.g. en or fr", 35);
    if (ext === "pdf") {
      const row = el("label", "ocrOption");
      const input = el("input");
      input.type = "checkbox";
      input.disabled = !ocr;
      input.onchange = () => {
        entry.ocr = input.checked;
      };
      row.append(input, ocr ? "Run local OCR on this PDF" : "Install Tesseract to enable local OCR");
      details.append(row);
    }
    if (["htm", "html", "xhtml"].includes(ext))
      details.append(el("p", "", "Only this file is imported. Use EPUB to include linked images."));
    return details;
  }
  function append(file) {
    const ext = file.name.split(".").at(-1).toLowerCase();
    const entry = { file };
    if (/\.(fb2\.zip|fbz)$/i.test(file.name)) entry.error = "Extract the .fb2 file before importing.";
    else if (!/\.(epub|pdf|fb2|txt|x?html|htm|nou)$/i.test(file.name))
      entry.error = "Unsupported file. Choose EPUB, PDF, FB2, TXT, HTML or .nou.";
    else if (!file.size) entry.error = "Empty file.";
    else if (file.size > 512 * CHUNK) entry.error = "File exceeds 512 MiB.";
    const row = el("div", "importItem");
    row.dataset.kind = entry.error ? "unknown" : ext;
    const info = el("div", "fileInfo"),
      state = el("span", "fileStatus", entry.error || byteSize(file.size));
    const type = el("span", "fileType", ext.length <= 5 ? ext.toUpperCase() : "FILE");
    const name = el("strong", "", file.name);
    info.append(name, state);
    if (!entry.error && ext !== "nou") info.append(metadata(entry, ext));
    const remove = button("", () => {
      entries = entries.filter((item) => item !== entry);
      row.remove();
      if (!entries.length) dialog.close();
      else update();
    });
    remove.title = "Remove from queue";
    remove.setAttribute("aria-label", "Remove " + file.name);
    remove.append(icon("close"));
    row.append(type, info, remove);
    if (entry.error) row.dataset.state = "error";
    list.append(row);
    Object.assign(entry, { row, info, state, name, remove });
    entries.push(entry);
  }
  function add(files) {
    if (!files?.length) return;
    if (!dialog.open && !running && $("importProgress").hidden) dismiss();
    if (running || finished) {
      reveal();
      return;
    }
    for (const file of files) append(file);
    update();
    reveal();
    $("runImport").focus({ preventScroll: true });
  }
  function cancel(path) {
    return post(path + "/cancel").catch(() => ({}));
  }
  async function convert(entry) {
    const { file, state } = entry;
    const fields = { name: file.name, size: file.size };
    if (entry.title) fields.title = entry.title;
    if (entry.lang) fields.lang = entry.lang;
    if (entry.authors)
      fields.authors = entry.authors
        .split(";")
        .map((s) => s.trim())
        .filter(Boolean);
    if (entry.ocr) fields.ocr = true;
    const { id } = await post("", fields);
    const path = "/" + id;
    try {
      for (let offset = 0; offset < file.size; offset += CHUNK) {
        if (stopping) return cancel(path);
        const bytes = await file.slice(offset, offset + CHUNK).arrayBuffer();
        await post(path + "/" + offset, bytes);
        state.textContent =
          "Reading file · " + Math.floor(((offset + bytes.byteLength) * 100) / file.size) + "%";
      }
      if (stopping) return cancel(path);
      state.textContent = /\.nou$/i.test(file.name)
        ? "Checking edition…"
        : entry.ocr
          ? "Reading text with OCR…"
          : "Converting and checking…";
      await post(path + "/finish");
      let delay = 90;
      while (!stopping) {
        const result = await post(path + "/status");
        if (result.state !== "working") return result;
        const phase = {
          text: entry.ocr ? "Recognizing text" : "Reading text",
          scan: "Rendering scans",
          check: "Checking edition",
        }[result.phase];
        if (phase)
          state.textContent =
            result.phase === "check" ? phase + "…" : phase + " · " + result.page + " of " + result.total;
        await new Promise((resolve) => setTimeout(resolve, delay));
        delay = Math.min(500, delay + 60);
      }
      return cancel(path);
    } catch (error) {
      await cancel(path);
      throw error;
    }
  }

  function resultRow(entry, result) {
    const { row, name, state } = entry;
    row.dataset.state = result.state || "cancelled";
    if (!result.edition) {
      state.textContent = result.message || "Cancelled";
      return;
    }
    name.textContent = result.title;
    name.title = entry.file.name;
    const issues = result.issues || 0;
    state.textContent = result.state === "added" ? "Added" : "Already in library";
    if (issues) {
      const details = button("Review conversion", async () => {
        const index = books.findIndex((ed) => ed.id === result.edition);
        if (index < 0) {
          state.textContent = "This edition is in the archive.";
          return;
        }
        await inspectVolume(index);
        if ($("conversionReview")) {
          $("conversionReview").open = true;
          $("conversionReview").scrollIntoView({ block: "start" });
        }
      });
      details.setAttribute("aria-label", "Review conversion of " + result.title);
      details.title = issues.toLocaleString() + (issues === 1 ? " report entry" : " report entries");
      details.className = "reviewLink";
      details.disabled = true;
      entry.review = details;
      state.append(" · ", details);
    }
    const open = button("Open", () => {
      const index = books.findIndex((ed) => ed.id === result.edition);
      if (index < 0) {
        state.textContent = "This edition is in the archive.";
        return;
      }
      dialog.close();
      readVolume(index);
    });
    open.setAttribute("aria-label", "Open " + result.title);
    open.append(icon("arrow"));
    open.disabled = true;
    entry.open = open;
    row.append(open);
  }
  async function run() {
    if (running || finished) {
      dialog.close();
      dismiss();
      return;
    }
    running = true;
    stopping = false;
    const queue = entries.filter((e) => !e.error);
    for (const entry of entries) {
      entry.remove.remove();
      entry.row.querySelector("details")?.remove();
      if (!entry.error) entry.state.textContent = "Queued";
    }
    update();
    let added = 0,
      duplicates = 0,
      failed = entries.length - queue.length;
    for (const [i, entry] of queue.entries()) {
      if (stopping) {
        resultRow(entry, {});
        continue;
      }
      entry.row.dataset.state = "working";
      entry.state.textContent = "Reading file…";
      summary("Importing " + (i + 1) + " of " + queue.length);
      if (dialog.open) entry.row.scrollIntoView({ block: "nearest" });
      const result = await convert(entry).catch((error) => ({ state: "error", message: error.message }));
      if (result.state === "added") added++;
      if (result.state === "duplicate") duplicates++;
      if (result.state === "error") failed++;
      resultRow(entry, result);
    }
    const counts = [added + " added"];
    if (duplicates) counts.push(duplicates + " existing");
    if (failed) counts.push(failed + " failed");
    if (stopping) counts.push("stopped");
    if (added || duplicates) {
      try {
        await loadLibrary();
        for (const entry of entries) {
          if (entry.open) entry.open.disabled = false;
          if (entry.review) entry.review.disabled = false;
        }
      } catch {
        counts.push("refresh library to open");
      }
    }
    running = false;
    finished = true;
    update();
    summary(counts.join(" · "));
    if (dialog.open) {
      list.scrollTop = 0;
      const first = entries.find((entry) => entry.open && !entry.open.disabled);
      if (first) first.row.scrollIntoView({ block: "nearest" });
      (first?.open || $("runImport")).focus({ preventScroll: true });
    }
  }
  $("runImport").onclick = run;
  $("stopImport").onclick = () => {
    stopping = true;
    update();
  };
  $("importProgress").onclick = reveal;
  $("addBooks").onclick = $("queueMore").onclick = $("chooseFirst").onclick = choose;
  input.onchange = () => add(input.files);
  let depth = 0;
  function isFile(event) {
    return event.dataTransfer.types.includes("Files");
  }
  document.addEventListener("dragenter", (event) => {
    if (!isFile(event)) return;
    event.preventDefault();
    depth++;
    if (!document.querySelector("dialog[open]")) $("dropBooks").hidden = false;
  });
  document.addEventListener("dragover", (event) => {
    if (isFile(event)) {
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
    }
  });
  document.addEventListener("dragleave", (event) => {
    if (!isFile(event)) return;
    depth = Math.max(0, depth - 1);
    if (!depth) $("dropBooks").hidden = true;
  });
  document.addEventListener("drop", (event) => {
    if (!isFile(event)) return;
    event.preventDefault();
    depth = 0;
    $("dropBooks").hidden = true;
    if (!document.querySelector("dialog[open]") || dialog.open) add(event.dataTransfer.files);
  });
  document.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "o") {
      event.preventDefault();
      if (!document.querySelector("dialog[open]") || dialog.open) choose();
    }
  });
})();
