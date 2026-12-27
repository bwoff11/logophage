"use strict";
const $ = (id) => document.getElementById(id);
const icons = {
  books: "M3 4h4v16H3zM10 4h3v16h-3zM16 5l3-1 3 15-3 1z",
  folder: "M3 6q0-1 1-1h6l2 2h8q1 0 1 1v10q0 1-1 1H4q-1 0-1-1Z",
  star: "m12 3 2.8 5.7 6.2 1-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.7l6.2-1Z",
  ring: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM8 12l2.8 2.8L16 9.6",
  keyboard: "M2 6h20v12H2ZM5 10h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1M8 14h8",
  settings:
    "m10 3-.6 2a7 7 0 0 0-2.3 1.4l-2-.4L3 9.5l1.5 1.6v2L3 14.5 5.1 18l2-.4q1 1 2.3 1.4l.6 2h4l.6-2q1.4-.4 2.3-1.4l2 .4 2.1-3.5-1.5-1.5v-2L21 9.5 18.9 6l-2 .4q-1-1-2.3-1.4L14 3ZM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z",
  jacket: "M6 3h13v15H6a2 2 0 0 0 0 4h13M4 20V5q0-2 2-2M9 7h6m-6 3h4",
  marker: "m11 17 9-9a2 2 0 0 0 0-3l-1-1a2 2 0 0 0-3 0l-9 9 4 4Zm-4-4-4 6h6l2-2M3 21h18",
  note: "M4 4h16v12l-5 5H4zM15 21v-5h5M8 9h8M8 13h4",
  edit: "m5 15 11-11 4 4L9 19l-5 1zM14 6l4 4",
  plus: "M5 12h14M12 5v14",
  up: "m5 15 7-7 7 7",
  down: "m5 9 7 7 7-7",
  refresh: "M20 11a8 8 0 1 0-2 6m2-6V5m0 6h-6",
  grid: "M4 4h6v6H4ZM14 4h6v6h-6ZM4 14h6v6H4ZM14 14h6v6h-6Z",
  list: "M4 5v3m0 3v3m0 3v3M9 6.5h11M9 12.5h11M9 18.5h11",
  arrow: "M4 12h16m-7-7 7 7-7 7",
  check: "m4 12 5 5L20 6",
  panel: "M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z M9 4v16",
  split: "M3 4h18v16H3zM12 4v16M6 9h3M6 12h3M6 15h2",
  filters:
    "M3 7h9m5 0h4M3 17h4m5 0h9M17 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0ZM12 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z",
  sort: "M6 4v16m-3-3 3 3 3-3M11 6h10m-10 5h7m-7 5h4",
  info: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5M12 8h.01",
  more: "M4 12h1m6.5 0h1m6.5 0h1",
  copy: "M8 8h12v13H8zM15 8V3H3v13h5",
  close: "M6 6l12 12M6 18 18 6",
  swap: "m8 9 4-4 4 4m-8 6 4 4 4-4",
  left: "m15 6-6 6 6 6",
  right: "m9 6 6 6-6 6",
  book: "M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1Zm0 0v14",
  scan: "M3 8V4h4m10 0h4v4m0 8v4h-4M7 20H3v-4M8 8h8m-8 4h8m-8 4h5",
  search: "M18 10.6a7.4 7.4 0 1 1-14.8 0 7.4 7.4 0 0 1 14.8 0ZM16 16l5 5",
  pin: "M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4.4L6 21Z",
  focus: "M8 4H4v4m12-4h4v4M4 16v4h4m8 0h4v-4",
  link: "m9 15 6-6M12 6l2-2a4.25 4.25 0 0 1 6 6l-3 3m-5 5-2 2a4.25 4.25 0 0 1-6-6l3-3",
};
function icon(name) {
  return lineDrawing(icons[name]);
}
function lineDrawing(lines) {
  const ns = "http://www.w3.org/2000/svg",
    svg = document.createElementNS(ns, "svg");
  const path = document.createElementNS(ns, "path");
  for (const [k, v] of Object.entries({
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    "stroke-width": "1.75",
    "stroke-linejoin": "round",
    "stroke-linecap": "round",
    "aria-hidden": "true",
  }))
    svg.setAttribute(k, v);
  path.setAttribute("d", lines);
  svg.append(path);
  return svg;
}
document.querySelectorAll("[data-icon]").forEach((el) => el.prepend(icon(el.dataset.icon)));
const el = (tag, cls, text) => {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
};
function button(label, click) {
  const b = el("button", "", label);
  b.onclick = click;
  return b;
}
// Only automatic updates may fall back to this window. An explicit Save
// (bookmarks, collections or shelf details) must report a failed write.
const unsaved = new Map();
function load(key, fallback) {
  try {
    return JSON.parse(unsaved.get(key) ?? localStorage.getItem("nou:" + key)) ?? fallback;
  } catch {
    return fallback;
  }
}
function updateProfileWarning() {
  const warning = $("profileWarning");
  const hidden = unsaved.size === 0;
  if (warning.hidden === hidden) return;
  warning.hidden = hidden;
  for (const id of ["libraryType", "typeButton"]) {
    if (hidden) $(id).removeAttribute("aria-describedby");
    else $(id).setAttribute("aria-describedby", warning.id);
  }
  if (!hidden)
    requestAnimationFrame(() => {
      if (!warning.hidden) toast(warning.textContent.trim());
    });
}
function commitProfile(...entries) {
  const previous = [];
  try {
    for (const [key, value] of entries) {
      const name = "nou:" + key;
      const old = entries.length > 1 ? localStorage.getItem(name) : null;
      localStorage.setItem(name, JSON.stringify(value));
      if (entries.length > 1) previous.push([key, old]);
    }
  } catch {
    // The bookmark index and its text anchors share one logical edit.
    for (const [key, old] of previous) {
      const name = "nou:" + key;
      try {
        if (old === null) localStorage.removeItem(name);
        else localStorage.setItem(name, old);
      } catch {
        // Storage can be revoked while the window is open.
        unsaved.set(key, old ?? "null");
        updateProfileWarning();
      }
    }
    return false;
  }
  if (unsaved.size) {
    for (const [key] of entries) unsaved.delete(key);
    updateProfileWarning();
  }
  return true;
}
function save(key, value) {
  if (commitProfile([key, value])) return;
  unsaved.set(key, JSON.stringify(value));
  updateProfileWarning();
}
let toastTimer;
function toast(message) {
  $("toast").textContent = message;
  $("toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    $("toast").hidden = true;
  }, 2400);
}
const mobile = matchMedia("(max-width:900px)");
// Use one measured preference in both views. The narrow drawer is sized
// by the window and never overwrites the desktop width.
function railDividers() {
  const root = document.documentElement;
  const min = 248;
  const max = () => Math.min(380, Math.round(innerWidth * 0.34));
  let saved = load("sidebarWidth", 0);
  function set(width, persist = false) {
    const value = width ? Math.round(Math.min(max(), Math.max(min, width))) : 0;
    if (value) root.style.setProperty("--sidebar-width", value + "px");
    else root.style.removeProperty("--sidebar-width");
    if (persist) {
      saved = value;
      save("sidebarWidth", value);
    }
  }
  if (Number.isFinite(saved) && saved > 0) root.style.setProperty("--sidebar-width", saved + "px");
  for (const rail of document.querySelectorAll(".rail")) {
    const grip = el("div", "divider");
    grip.tabIndex = 0;
    grip.title = "Resize sidebar · Double-click to reset";
    grip.setAttribute("role", "separator");
    grip.setAttribute("aria-label", rail.getAttribute("aria-label"));
    grip.setAttribute("aria-controls", rail.id);
    grip.setAttribute("aria-orientation", "vertical");
    grip.setAttribute("aria-valuemin", min);
    rail.append(grip);
    const measurements = new ResizeObserver(() => {
      if (!rail.clientWidth || mobile.matches) return;
      grip.setAttribute("aria-valuemax", max());
      grip.setAttribute("aria-valuenow", rail.offsetWidth);
      grip.setAttribute("aria-valuetext", rail.offsetWidth + " pixels");
    });
    measurements.observe(rail);
    measurements.observe(root);
    let start;
    grip.onpointerdown = (e) => {
      if (e.button !== 0 || !e.isPrimary) return;
      e.preventDefault();
      grip.setPointerCapture(e.pointerId);
      start = rail.offsetWidth - e.clientX;
    };
    grip.onpointermove = (e) => {
      if (grip.hasPointerCapture(e.pointerId)) set(e.clientX + start);
    };
    grip.onpointerup = (e) => {
      if (grip.hasPointerCapture(e.pointerId)) set(e.clientX + start, true);
    };
    grip.onpointercancel = () => set(saved);
    grip.ondblclick = () => set(0, true);
    grip.onkeydown = (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey) return;
      const step = event.shiftKey ? 32 : 8;
      const target = {
        ArrowLeft: rail.offsetWidth - step,
        ArrowRight: rail.offsetWidth + step,
        Home: min,
        End: max(),
        Enter: 0,
      }[event.key];
      if (typeof target !== "number") return;
      event.preventDefault();
      set(target, true);
    };
  }
}
railDividers();

const vp = $("viewport"),
  paper = $("paper");
const authors = (credits) =>
  (credits || [])
    .filter((c) => c.role === "author")
    .map((c) => c.name)
    .join(" & ");
const editionKey = (ed) => "@" + encodeURIComponent(ed.id);
const imageURL = (key, ed = book) => "/book/" + editionKey(ed) + "/" + encodeURIComponent(key);
const pressed = (id, yes) => $(id).setAttribute("aria-pressed", String(yes));
const defaultType = {
  face: "serif",
  font: 21,
  leading: 1.65,
  width: 680,
  flow: "scroll",
  justify: false,
  indent: false,
  hyphens: false,
};
const settings = { ...defaultType, theme: "paper", ...load("settings", {}) };
const palettes = {
  paper: ["#fdfbf6", "#22212a", "#5b47d6", "#f3f4f9"],
  light: ["#ffffff", "#181e29", "#2659ba", "#f0f4f9"],
  night: ["#121522", "#e5e7f3", "#b2a4ff", "#191d2c"],
  material: ["#121212", "#e6e1e5", "#bb86fc", "#1e1e1e"],
};
settings.colors ||= {};
settings.browser ||= "default";
$("resetType").onclick = () => {
  Object.assign(settings, defaultType);
  settingsApply();
};
const paragraphOptions = ["justify", "indent", "hyphens"];
for (const id of paragraphOptions)
  $(id).onclick = () => {
    settings[id] = !settings[id];
    settingsApply();
  };
for (const option of $("layoutModes").children)
  option.onclick = () => {
    settings.flow = option.dataset.flow;
    settingsApply();
  };
const swatches = ["cPage", "cInk", "cAccent", "cRail"];
function luminance(hex) {
  const channels = hex.match(/[0-9a-f]{2}/gi).map((x) => parseInt(x, 16) / 255);
  const [r, g, b] = channels.map((c) => (c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4)));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function colorContrast(one, two) {
  const [a, b] = [luminance(one), luminance(two)].sort((x, y) => x - y);
  return (b + 0.05) / (a + 0.05);
}
function foreground(background) {
  for (const color of ["#171927", "#ffffff"]) if (colorContrast(background, color) >= 4.5) return color;
  return "#000000";
}
function applyColors() {
  const root = document.documentElement;
  const custom = settings.colors[settings.theme];
  const chosen = custom || palettes[settings.theme];
  const [page, ink, accent, rail] = chosen;
  // Custom text belongs to the book. Keep the controls readable even
  // when the user chooses identical foreground and background colors.
  const surface = settings.theme === "paper" && page === palettes.paper[0] ? "#ffffff" : page;
  const railInk = foreground(rail);
  const ratio = colorContrast(page, ink);
  const uiInk = ratio >= 4.5 && colorContrast(surface, ink) >= 4.5 ? ink : foreground(surface);
  const active =
    colorContrast(page, accent) >= 4.5 && colorContrast(surface, accent) >= 4.5 ? accent : uiInk;
  const props = {
    page,
    ink: uiInk,
    "reader-ink": ink,
    active,
    rail,
    surface,
    "on-active": foreground(active),
    "rail-ink": railInk,
    "rail-active": colorContrast(rail, accent) >= 4.5 ? accent : railInk,
    "muted-weight": colorContrast(surface, uiInk) < 8 ? "100%" : "70%",
    "hint-weight": colorContrast(rail, railInk) < 8 ? "100%" : "68%",
  };
  for (const [key, value] of Object.entries(props)) root.style.setProperty("--" + key, value);
  root.style.colorScheme = luminance(page) < 0.18 ? "dark" : "light";
  for (const [index, id] of swatches.entries()) $(id).value = chosen[index];
  $("resetTheme").disabled = !custom;
  for (const button of $("themes").children) {
    const name = button.dataset.theme,
      preview = settings.colors[name] || palettes[name];
    button.style.setProperty("--sample-page", preview[0]);
    button.style.setProperty("--sample-ink", preview[1]);

    button.setAttribute("aria-pressed", name === settings.theme);
  }
  $("contrast").classList.toggle("low", ratio < 4.5);
  $("contrast").textContent = (ratio < 4.5 ? "Low contrast · " : "Contrast · ") + ratio.toFixed(1) + "∶1";
}
for (const id of swatches)
  $(id).oninput = () => {
    settings.colors[settings.theme] = swatches.map((key) => $(key).value);
    settingsApply();
  };
$("resetTheme").onclick = () => {
  delete settings.colors[settings.theme];
  settingsApply();
};
const baseFaces = {
  serif: ["Literata", "var(--serif)"],
  sans: ["Geist", "var(--sans)"],
  mono: ["Monospace", "Consolas,monospace"],
};
function faceInfo(name) {
  return Object.hasOwn(baseFaces, name) ? baseFaces[name] : [name, JSON.stringify(name) + ",var(--serif)"];
}
let systemFonts = [],
  fontRequest;
async function loadFonts() {
  if (!fontRequest) {
    fontRequest = getJSON("/fonts")
      .then((list) => {
        systemFonts = list;
      })
      .catch(() => {
        fontRequest = null;
      });
  }
  await fontRequest;
}
function renderFonts() {
  const q = $("fontSearch").value.trim().toLowerCase();
  const fragment = document.createDocumentFragment();
  for (const name of [...Object.keys(baseFaces), ...systemFonts]) {
    const [title, css] = faceInfo(name);
    if (!title.toLowerCase().includes(q)) continue;
    const row = button(title, () => {
      settings.face = name;
      settingsApply();
      $("fontDialog").close();
    });
    row.dataset.family = name;
    row.style.fontFamily = css;
    row.setAttribute("aria-pressed", String(name === settings.face));
    if (name === settings.face) row.append(el("small", "", "Selected"));
    fragment.append(row);
  }
  if (!fragment.childNodes.length) fragment.append(el("p", "", "No matching fonts."));
  $("fontList").replaceChildren(fragment);
}
$("face").onclick = async () => {
  $("fontSearch").value = "";
  $("fontDialog").showModal();
  $("fontSearch").focus();
  // An empty query can show the built-ins while the system font list arrives.
  renderFonts();
  if (!systemFonts.length) {
    await loadFonts();
    if (!$("fontDialog").open) return;
    renderFonts();
  }
  $("fontList").querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "center" });
};
$("fontLicenses").onclick = async () => {
  const text = $("licenseText");
  showDialog($("licenseDialog"));
  text.scrollTop = 0;
  try {
    const result = await fetch("/fonts/licenses");
    if (!result.ok) throw Error();
    text.textContent = await result.text();
  } catch {
    text.textContent = "Could not load font licenses. Try again.";
  }
};
$("fontSearch").oninput = renderFonts;
$("fontDialog").onkeydown = (event) => {
  if (event.isComposing) return;
  const input = $("fontSearch"),
    list = $("fontList");
  if (event.target === input && event.key === "Enter") {
    event.preventDefault();
    list.querySelector("button")?.click();
    return;
  }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const direction = event.key === "ArrowDown";
    if (event.target === input && direction) list.querySelector("button")?.focus();
    else if (list.contains(event.target)) {
      if (direction) event.target.nextElementSibling?.focus();
      else (event.target.previousElementSibling || input).focus();
    } else return;
    event.preventDefault();
  }
};

async function getJSON(url) {
  const result = await fetch(url);
  if (!result.ok) throw Error("Could not read " + url.split("/")[1] + ".");
  return result.json();
}
function showDialog(dialog) {
  if (!dialog.open) dialog.showModal();
}
for (const dialog of document.querySelectorAll("dialog")) {
  const dismiss = () => {
    if (dialog.dispatchEvent(new Event("cancel", { cancelable: true }))) dialog.close();
  };
  dialog.querySelector("header button").onclick = dismiss;
  dialog.addEventListener("click", (e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) dismiss();
  });
}

// The drawer changes the text measure. Reflow before the next key event,
// including when Escape is immediately followed by a page turn.
function showSettings() {
  loadFonts();
  keepPlace(() => showDialog($("settings")));
}
$("settings").addEventListener("cancel", (event) => {
  event.preventDefault();
  keepPlace(() => $("settings").close());
  if ($("library").hidden) vp.focus({ preventScroll: true });
});
function settingsApply() {
  keepPlace(applyTypography);
}
function applyTypography() {
  const root = document.documentElement;
  root.dataset.theme = settings.theme;
  for (const id of paragraphOptions) {
    pressed(id, !!settings[id]);
    paper.classList.toggle(id, !!settings[id]);
  }
  for (const option of $("layoutModes").children)
    option.setAttribute("aria-pressed", String(option.dataset.flow === settings.flow));
  const [family, css] = faceInfo(settings.face);
  root.style.setProperty("--body-face", css);
  $("face").replaceChildren(icon("swap"), document.createTextNode(family));
  $("face").style.fontFamily = css;
  for (const k of ["font", "width", "leading"]) {
    const value = settings[k] + (k === "leading" ? "" : "px");
    const control = $(k);
    root.style.setProperty("--" + k, value);
    control.value = settings[k];
    control.setAttribute("aria-valuetext", value);
    $(k + "Value").value = value;
    const amount = (100 * (control.value - control.min)) / (control.max - control.min);
    control.style.setProperty("--fill", amount + "%");
  }
  applyColors();
  save("settings", settings);
}
for (const k of ["font", "width", "leading"]) {
  $(k).oninput = () => {
    settings[k] = Number($(k).value);
    settingsApply();
  };
}
for (const b of $("themes").children)
  b.onclick = () => {
    settings.theme = b.dataset.theme;
    settingsApply();
  };

$("browser").onchange = () => {
  settings.browser = $("browser").value;
  save("settings", settings);
};
async function browserOptions() {
  const list = await (await fetch("/browsers")).json();
  $("browser").replaceChildren(...list.map((b) => new Option(b.label, b.id)));
  if (!list.some((b) => b.id === settings.browser)) settings.browser = "default";
  $("browser").value = settings.browser;
}

$("keyHelp").onclick = () => showDialog($("keys"));
document.addEventListener("keydown", (event) => {
  if (
    event.key !== "?" ||
    event.ctrlKey ||
    event.altKey ||
    event.metaKey ||
    document.querySelector("dialog[open]")
  )
    return;
  if (event.target.closest("input,textarea,select,[contenteditable]")) return;
  event.preventDefault();
  showDialog($("keys"));
});
