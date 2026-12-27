"use strict";
const $ = (id) => document.getElementById(id);
const icons = {
  books: "M4 4v16m4-16v16m4-16v16m3-15 5 14",
  folder: "M3 6q0-1 1-1h6l2 2h8q1 0 1 1v10q0 1-1 1H4q-1 0-1-1Z",
  star: "m12 3 2.8 5.7 6.2 1-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.7l6.2-1Z",
  ring: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM8 12l2.8 2.8L16 9.6",
  keyboard: "M2 6h20v12H2ZM5 10h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1M8 14h8",
  settings:
    "m10 3-.6 2a7 7 0 0 0-2.3 1.4l-2-.4L3 9.5l1.5 1.6v2L3 14.5 5.1 18l2-.4q1 1 2.3 1.4l.6 2h4l.6-2q1.4-.4 2.3-1.4l2 .4 2.1-3.5-1.5-1.5v-2L21 9.5 18.9 6l-2 .4q-1-1-2.3-1.4L14 3ZM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z",
  jacket: "M6 3h13v15H6a2 2 0 0 0 0 4h13M4 20V5q0-2 2-2M9 7h6m-6 3h4",
  marker: "M4 19h6l10-10-6-6L4 13v6Zm3-9 6 6M3 21h18",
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
  filters: "M4 6h3m4 0h9M4 12h10m4 0h2M4 18h5m4 0h7M7 4v4h4V4ZM14 10v4h4v-4ZM9 16v4h4v-4Z",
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
  link: "M9 14l6-6M8 9l3-3a5 5 0 1 1 7 7l-3 3M9 8l-3 3a5 5 0 1 0 7 7l3-3",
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
    "stroke-width": "1.7",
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
function load(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem("nou:" + key)) ?? fallback;
  } catch {
    return fallback;
  }
}
function save(key, value) {
  try {
    localStorage.setItem("nou:" + key, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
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
const settings = load("settings", { face: "serif", font: 21, leading: 1.65, width: 680, theme: "paper" });
const palettes = {
  paper: ["#faf8f2", "#242620", "#225648", "#142724"],
  light: ["#ffffff", "#202523", "#225648", "#142724"],
  night: ["#17211f", "#e2e1d8", "#a4cfbd", "#0e1917"],
  material: ["#121212", "#e6e1e5", "#bb86fc", "#1e1e1e"],
};
settings.colors ||= {};
settings.browser ||= "default";
settings.flow ||= "scroll";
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
function foreground(background) {
  return luminance(background) > 0.18 ? "#16201e" : "#f6f1df";
}
function applyColors() {
  const root = document.documentElement;
  const chosen = settings.colors[settings.theme] || palettes[settings.theme];
  const [page, ink, accent, rail] = chosen;
  const custom = !!settings.colors[settings.theme] || settings.theme === "material";
  const props = { page, ink, active: accent, rail };
  const mix = (a, n, b) => "color-mix(in srgb, " + a + " " + n + "%, " + b + ")";
  if (custom) {
    const font = foreground(rail);
    Object.assign(props, {
      muted: mix(ink, 70, page),
      rule: mix(ink, 17, page),
      soft: mix(ink, 8, page),
      accent,
      "rail-ink": font,
      "nav-ink": mix(font, 86, rail),
      hint: mix(font, 71, rail),
      line: mix(font, 15, rail),
      gold: mix(font, 64, accent),
    });
  }
  for (const key of [
    "page",
    "ink",
    "active",
    "rail",
    "muted",
    "rule",
    "soft",
    "accent",
    "rail-ink",
    "nav-ink",
    "hint",
    "line",
    "gold",
  ])
    root.style.setProperty("--" + key, props[key] || "");
  root.style.colorScheme = luminance(page) < 0.18 ? "dark" : "light";
  for (const [index, id] of swatches.entries()) $(id).value = chosen[index];
  for (const button of $("themes").children) {
    const name = button.dataset.theme,
      preview = settings.colors[name] || palettes[name];
    button.style.setProperty("--sample-page", preview[0]);
    button.style.setProperty("--sample-ink", preview[1]);
    button.setAttribute("aria-pressed", name === settings.theme);
  }
  const [a, b] = [luminance(page), luminance(ink)].sort((x, y) => x - y);
  const ratio = (b + 0.05) / (a + 0.05);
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
  serif: ["Serif", "var(--serif)"],
  sans: ["Sans serif", "var(--sans)"],
  mono: ["Monospace", "Consolas,monospace"],
};
function faceInfo(name) {
  return Object.hasOwn(baseFaces, name) ? baseFaces[name] : [name, JSON.stringify(name) + ",var(--serif)"];
}
let systemFonts = [];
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
  if (!systemFonts.length) {
    try {
      systemFonts = await (await fetch("/fonts")).json();
    } catch {
      systemFonts = [];
    }
  }
  renderFonts();
  $("fontList").querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "center" });
};
$("fontSearch").oninput = renderFonts;

async function getJSON(url) {
  const result = await fetch(url);
  if (!result.ok) throw Error("Could not read " + url.split("/")[1] + ".");
  return result.json();
}
function showDialog(dialog) {
  if (!dialog.open) dialog.showModal();
}
for (const dialog of document.querySelectorAll("dialog")) {
  dialog.querySelector("header button").onclick = () => dialog.close();
  dialog.addEventListener("click", (e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom)
      dialog.close();
  });
}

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
