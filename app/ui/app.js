// Orbem UI (the app was called aicoder Chat). The Rust backend (src-tauri) owns the model, storage and settings; this file renders
// state and forwards user actions through Tauri commands and events.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (s, root = document) => root.querySelector(s);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

// Linux (WebKitGTK): no speech synthesis or cheap glass blur
const onLinux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent);
if (onLinux) document.documentElement.dataset.platform = "linux";
const hasSpeech = "speechSynthesis" in window;
if (!hasSpeech) {
  window.SpeechSynthesisUtterance = class { constructor(text) { this.text = text; } };
  window.speechSynthesis = { getVoices: () => [], cancel() {}, speak(u) {
    showNote("Read aloud isn't available on this system.", true);
    setTimeout(() => u.onend && u.onend(), 0);
  } };
}

// ---------------------------------------------------------------- icons
const ICONS = {
  panel: '<path d="M5.6 4L18.4 4C20.16 4 21 4.84 21 6.6L21 17.4C21 19.16 20.16 20 18.4 20L5.6 20C3.84 20 3 19.16 3 17.4L3 6.6C3 4.84 3.84 4 5.6 4Z"/><path d="M9 4v16"/>',
  panelRight: '<path d="M5.6 4L18.4 4C20.16 4 21 4.84 21 6.6L21 17.4C21 19.16 20.16 20 18.4 20L5.6 20C3.84 20 3 19.16 3 17.4L3 6.6C3 4.84 3.84 4 5.6 4Z"/><path d="M15 4v16"/>',
  diff: '<path d="M12 3v12M6 9h12M6 20h12"/>',
  expand: '<path d="M14 4.5h5.5V10M19.5 4.5 13 11M10 19.5H4.5V14M4.5 19.5 11 13"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  archive: '<path d="M4.8 4.5L19.2 4.5C20.08 4.5 20.5 4.92 20.5 5.8L20.5 7.2C20.5 8.08 20.08 8.5 19.2 8.5L4.8 8.5C3.92 8.5 3.5 8.08 3.5 7.2L3.5 5.8C3.5 4.92 3.92 4.5 4.8 4.5Z"/><path d="M5 8.5v9a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-9M10 12.5h4"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7"/>',
  dots: '<circle cx="5" cy="12" r="1.3" fill="currentColor"/><circle cx="12" cy="12" r="1.3" fill="currentColor"/><circle cx="19" cy="12" r="1.3" fill="currentColor"/>',
  arrowUp: '<path d="M12 19V5M5.5 11.5 12 5l6.5 6.5"/>',
  stop: '<path d="M8.95 7L15.05 7C16.37 7 17 7.63 17 8.95L17 15.05C17 16.37 16.37 17 15.05 17L8.95 17C7.63 17 7 16.37 7 15.05L7 8.95C7 7.63 7.63 7 8.95 7Z" fill="currentColor"/>',
  copy: '<path d="M10.6 8L17.4 8C19.16 8 20 8.85 20 10.6L20 17.4C20 19.16 19.16 20 17.4 20L10.6 20C8.85 20 8 19.16 8 17.4L8 10.6C8 8.85 8.85 8 10.6 8Z"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  pencil: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>',
  thumbUp: '<path d="M7 10v10H4V10zM7 10l4-7a2 2 0 0 1 3 2l-1 5h6a2 2 0 0 1 2 2.3l-1.4 6A2 2 0 0 1 17.6 20H7"/>',
  thumbDown: '<g transform="rotate(180 12 12)"><path d="M7 10v10H4V10zM7 10l4-7a2 2 0 0 1 3 2l-1 5h6a2 2 0 0 1 2 2.3l-1.4 6A2 2 0 0 1 17.6 20H7"/></g>',
  speaker: '<path d="M4 9.5h3.5L12 5.5v13L7.5 14.5H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  regen: '<path d="M20 12a8 8 0 1 1-2.3-5.6M20 4.5v4h-4"/>',
  pin: '<path d="M9 4h6l-1 6 3 3v2H7v-2l3-3zM12 15v5"/>',
  trash: '<path d="M4.5 7h15M9.5 7V5h5v2M6.5 7l1 12.5h9l1-12.5"/>',
  export: '<path d="M12 15V4M7.5 8.5 12 4l4.5 4.5M5 14v4.5a1.5 1.5 0 0 0 1.5 1.5h11a1.5 1.5 0 0 0 1.5-1.5V14"/>',
  attach: '<path d="M20 11.5 12.5 19a5 5 0 0 1-7-7l8-8a3.3 3.3 0 0 1 4.7 4.7l-8 8a1.7 1.7 0 0 1-2.4-2.4L15 7.5"/>',
  code: '<path d="m8 8-4 4 4 4M16 8l4 4-4 4"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  file: '<path d="M6 3.5h8l4 4v13H6z"/><path d="M14 3.5v4h4"/>',
  chev: '<path d="m7 10 5 5 5-5"/>',
  user: '<circle cx="12" cy="8.5" r="3.5"/><path d="M5 20a7 7 0 0 1 14 0"/>',
  sliders: '<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>',
  cpu: '<path d="M9.6 7L14.4 7C16.16 7 17 7.85 17 9.6L17 14.4C17 16.16 16.16 17 14.4 17L9.6 17C7.85 17 7 16.16 7 14.4L7 9.6C7 7.85 7.85 7 9.6 7Z"/><path d="M10 3v3M14 3v3M10 18v3M14 18v3M3 10h3M3 14h3M18 10h3M18 14h3"/>',
  palette: '<path d="M12 3.5a8.5 8.5 0 1 0 0 17c1.2 0 1.8-.8 1.8-1.7 0-1.3-1.1-1.6-1.1-2.7 0-.9.7-1.6 1.6-1.6h2.2A3.5 3.5 0 0 0 20 11 8 8 0 0 0 12 3.5z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10.5" cy="7.5" r="1"/><circle cx="15" cy="8" r="1"/>',
  keyboard: '<path d="M5.6 6L18.4 6C20.16 6 21 6.85 21 8.6L21 15.4C21 17.16 20.16 18 18.4 18L5.6 18C3.84 18 3 17.16 3 15.4L3 8.6C3 6.85 3.84 6 5.6 6Z"/><path d="M7 10h.01M11 10h.01M15 10h.01M7 14h10"/>',
  database: '<ellipse cx="12" cy="6" rx="7" ry="2.5"/><path d="M5 6v12c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V6M5 12c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5"/>',
  chart: '<path d="M4 20V10M10 20V4M16 20v-7M21 20H3"/>',
  info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/>',
  enter: '<path d="M19 5v7a3 3 0 0 1-3 3H6"/><path d="m9.5 11.5-3.5 3.5 3.5 3.5"/>',
  mic: '<path d="M11.88 3.5L12.12 3.5C14.06 3.5 15 4.44 15 6.38L15 11.62C15 13.56 14.06 14.5 12.12 14.5L11.88 14.5C9.94 14.5 9 13.56 9 11.62L9 6.38C9 4.44 9.94 3.5 11.88 3.5Z"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3"/>',
  wave: '<path d="M4 10v4M8 7v10M12 4v16M16 8v8M20 11v2"/>',
  shield: '<path d="M12 3.5 5 6.5v5c0 4.4 3 7.6 7 9 4-1.4 7-4.6 7-9v-5z"/>',
  mail: '<rect x="3.5" y="5.5" width="17" height="13" rx="2.5"/><path d="m4.5 7.5 7.5 5.5 7.5-5.5"/>',
  bolt: '<path d="M13 3 5 13.5h6L10 21l8-10.5h-6z"/>',
  image: '<path d="M6.75 5L17.25 5C19.44 5 20.5 6.06 20.5 8.25L20.5 15.75C20.5 17.94 19.44 19 17.25 19L6.75 19C4.56 19 3.5 17.94 3.5 15.75L3.5 8.25C3.5 6.06 4.56 5 6.75 5Z"/><circle cx="9" cy="10" r="1.6"/><path d="m20.5 16-5-5-9 8"/>',
  brain: '<path d="M12 5a3 3 0 0 0-5.6-1.5A3 3 0 0 0 4 8a3 3 0 0 0 0 5 3 3 0 0 0 2.5 4.5A3 3 0 0 0 12 19zM12 5a3 3 0 0 1 5.6-1.5A3 3 0 0 1 20 8a3 3 0 0 1 0 5 3 3 0 0 1-2.5 4.5A3 3 0 0 1 12 19z"/>',
  x: '<path d="M6 6l12 12M18 6 6 18"/>',
  branch: '<circle cx="7" cy="5.5" r="2"/><circle cx="7" cy="18.5" r="2"/><circle cx="17" cy="8.5" r="2"/><path d="M7 7.5v9M17 10.5c0 3.5-10 2-10 6"/>',
  back: '<path d="m14 6-6 6 6 6"/>',
  fwd: '<path d="m10 6 6 6-6 6"/>',
  terminal: '<path d="M5.6 4.5L18.4 4.5C20.16 4.5 21 5.34 21 7.1L21 16.9C21 18.66 20.16 19.5 18.4 19.5L5.6 19.5C3.84 19.5 3 18.66 3 16.9L3 7.1C3 5.34 3.84 4.5 5.6 4.5Z"/><path d="m7 9.5 3 2.5-3 2.5M12.5 15h4.5"/>',
  globe: '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.5 2.6 3.5 5.5 3.5 8.5s-1 5.9-3.5 8.5c-2.5-2.6-3.5-5.5-3.5-8.5s1-5.9 3.5-8.5z"/>',
  plug: '<path d="M9 3.5v4M15 3.5v4M6.5 7.5h11v3a5.5 5.5 0 0 1-11 0zM12 16v4.5"/>',
  gauge: '<path d="M4.5 16a8 8 0 1 1 15 0"/><path d="m12 12 3.5-3"/>',
  network: '<circle cx="12" cy="5.5" r="2.3"/><circle cx="5.5" cy="17.5" r="2.3"/><circle cx="18.5" cy="17.5" r="2.3"/><path d="M10.9 7.5 6.6 15.5M13.1 7.5l4.3 8M7.8 17.5h8.4"/>',
  slash: '<path d="M15 4 9 20"/>',
  infinity: '<path d="M12 12c-1.8-2.7-3.3-4-5-4a4 4 0 0 0 0 8c1.7 0 3.2-1.3 5-4s3.3-4 5-4a4 4 0 0 1 0 8c-1.7 0-3.2-1.3-5-4z"/>',
  home: '<path d="M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1z"/>',
  checkSquare: '<path d="M8.55 4L15.45 4C18.52 4 20 5.48 20 8.55L20 15.45C20 18.52 18.52 20 15.45 20L8.55 20C5.48 20 4 18.52 4 15.45L4 8.55C4 5.48 5.48 4 8.55 4Z"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
  at: '<circle cx="12" cy="12" r="3.6"/><path d="M15.6 12v1.4a2.6 2.6 0 0 0 5.2 0V12a8.8 8.8 0 1 0-3.5 7"/>',
  apps: '<path d="M6.6 4L7.9 4C9.65 4 10.5 4.84 10.5 6.6L10.5 7.9C10.5 9.65 9.65 10.5 7.9 10.5L6.6 10.5C4.84 10.5 4 9.65 4 7.9L4 6.6C4 4.84 4.84 4 6.6 4Z"/><path d="M16.62 4L16.88 4C18.99 4 20 5.01 20 7.12L20 7.38C20 9.49 18.99 10.5 16.88 10.5L16.62 10.5C14.51 10.5 13.5 9.49 13.5 7.38L13.5 7.12C13.5 5.01 14.51 4 16.62 4Z"/><path d="M6.6 13.5L7.9 13.5C9.65 13.5 10.5 14.35 10.5 16.1L10.5 17.4C10.5 19.16 9.65 20 7.9 20L6.6 20C4.84 20 4 19.16 4 17.4L4 16.1C4 14.35 4.84 13.5 6.6 13.5Z"/><path d="M16.1 13.5L17.4 13.5C19.16 13.5 20 14.35 20 16.1L20 17.4C20 19.16 19.16 20 17.4 20L16.1 20C14.35 20 13.5 19.16 13.5 17.4L13.5 16.1C13.5 14.35 14.35 13.5 16.1 13.5Z"/>',
  filter: '<path d="M4 6h16M7 12h10M10 18h4"/>',
};
const icon = (n) => `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[n] || ""}</svg>`;
function hydrateIcons(root = document) {
  root.querySelectorAll("[data-icon]").forEach((el) => {
    if (!el.dataset.hyd) { el.insertAdjacentHTML("afterbegin", icon(el.dataset.icon)); el.dataset.hyd = "1"; }
  });
}

// ---------------------------------------------------------------- state
const state = {
  convs: [], projects: [], settings: {}, status: { state: "stopped" },
  view: "chat",            // chat | projects | project | settings
  current: null,           // open conversation id (null = new chat)
  currentProject: null,    // project for the next new chat / open project page
  msgs: [],
  stream: null,            // { genId, convId, text, think, el, rendering, dirty }
  attachments: [],         // pending files for the next message: { name, text, size }
  items: [],               // pending plugin skills/agents for the next message: { slash, kind, name }
  plugins: [],             // Claude-format plugins found on disk
  settingsSection: "profile",
  speakingId: null,
};
const enabledItems = () => state.plugins.filter((p) => p.enabled).flatMap((p) => p.items.map((i) => ({ ...i, plugin: p.name })));
const ui = {
  sidebar: $("#sidebar"), pinned: $("#pinned-list"), pinnedSec: $("#pinned-sec"), recent: $("#recent-list"),
  chatView: $("#view-chat"), messages: $("#messages"), input: $("#input"), send: $("#send"),
  note: $("#composer-note"), attList: $("#att-list"), modelBtn: $("#model-btn"), effortBtn: $("#effort-btn"), permBtn: $("#perm-btn"), projectBtn: $("#project-btn"),
  title: $("#conv-title"), crumb: $("#crumb"), convMenuBtn: $("#conv-menu"),
  pill: $("#status-pill"), pillText: $("#status-text"), panel: $("#status-panel"), menu: $("#menu"),
};

const convById = (id) => state.convs.find((c) => c.id === id);
const projById = (id) => state.projects.find((p) => p.id === id);
const fmtDate = (ts) => {
  const d = new Date(ts), now = new Date();
  const days = Math.floor((new Date(now.toDateString()) - new Date(d.toDateString())) / 86400000);
  if (days === 0) return d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (days === 1) return "Yesterday";
  if (days < 7) return d.toLocaleDateString([], { weekday: "long" });
  return d.toLocaleDateString([], { month: "short", day: "numeric", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
};
const errText = (e) => String(e && e.message ? e.message : e);

// toasts: short messages at the bottom of the window (errors stay a little longer); optional action button
// ---- ASCII skeleton loader (ascii-reveal core, MIT, vendored in ui/vendor/ascii-reveal): glyph-grid
// skeletons with a shimmer, used while a model loads and while a reply hasn't started yet
let asciiCore = null;
const asciiReady = import("./vendor/ascii-reveal/core.js").then((m) => {
  asciiCore = m;
  const st = document.createElement("style");
  st.textContent = m.SKELETON_CSS;  // the skeleton stylesheet, added once
  document.head.appendChild(st);
  return m;
}).catch(() => null);
function skeletonHTML(opts = {}) {
  if (!asciiCore) return '<span class="thinking">…</span>';
  return asciiCore.asciiSkeletonHTML({ variant: "dither", lines: 3, ...opts, css: false });
}
// fill `el` with a skeleton and start its shimmer (stops the previous one in the same element)
function showSkeleton(el, opts) {
  stopSkeleton(el);
  el.innerHTML = skeletonHTML(opts);
  if (asciiCore) { try { el._stopSk = asciiCore.animateSkeletons(el); } catch {} }
}
function stopSkeleton(el) { if (el && el._stopSk) { try { el._stopSk(); } catch {} el._stopSk = null; } }

function showNote(msg, isErr, action) {
  const box = $("#toasts");
  const t = document.createElement("div");
  t.className = "toast" + (isErr ? " err" : "");
  t.setAttribute("role", isErr ? "alert" : "status");
  t.innerHTML = `<span class="ti">${isErr ? "!" : "✓"}</span><span class="tx"></span>`;
  $(".tx", t).textContent = String(msg);
  if (action) {
    const b = document.createElement("button");
    b.textContent = action.label;
    b.onclick = () => { t.remove(); action.act(); };
    t.appendChild(b);
  }
  box.appendChild(t);
  while (box.children.length > 3) box.firstChild.remove();
  setTimeout(() => t.remove(), isErr ? 9000 : 5000);
}

// ---------------------------------------------------------------- popup menu
// replay a one-shot enter animation (see "motion" in style.css)
function animateIn(el, cls = "anim-in") {
  if (!el) return;
  el.classList.remove(cls);
  void el.offsetWidth;  // restart the animation
  el.classList.add(cls);
  el.addEventListener("animationend", () => el.classList.remove(cls), { once: true });
}
function showMenu(anchor, items) {
  hideTip();
  const m = ui.menu;
  m.innerHTML = "";
  for (const it of items) {
    if (it === "sep") { m.insertAdjacentHTML("beforeend", '<div class="sep"></div>'); continue; }
    if (it.header) { m.insertAdjacentHTML("beforeend", `<div class="mh">${esc(it.header)}</div>`); continue; }
    const b = document.createElement("button");
    if (it.danger) b.className = "danger";
    b.disabled = !!it.disabled;
    b.innerHTML = `${it.icon ? icon(it.icon) : ""}<span>${esc(it.label)}${it.badge ? `<i class="badge" title="${esc(it.badgeTitle || "")}">${icon(it.badge)}</i>` : ""}${it.desc ? `<small>${esc(it.desc)}</small>` : ""}</span>` +
      `${it.aside ? `<span class="aside">${esc(it.aside)}</span>` : ""}${it.switchOn != null ? `<span class="switch sm${it.switchOn ? " on" : ""}"></span>` : it.checked ? `<span class="chk">${icon("check")}</span>` : `<span class="chk-space"></span>`}`;
    if (it.danger && it.checked) b.classList.add("on");
    b.addEventListener("click", (e) => { e.stopPropagation(); if (!it.keepOpen) hideMenu(); it.act && it.act(); });
    if (it.tip) {  // description shown beside the item while hovering it
      b.addEventListener("mouseenter", () => showTip(b, it.tip));
      b.addEventListener("mouseleave", hideTip);
    }
    m.appendChild(b);
  }
  placeMenu(anchor);
}
// show the menu box (already filled) next to its anchor
function placeMenu(anchor) {
  const m = ui.menu;
  m.hidden = false;
  const r = anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : { left: anchor.x, right: anchor.x, top: anchor.y, bottom: anchor.y };
  const mw = m.offsetWidth, mh = m.offsetHeight;
  let x = Math.min(r.left, window.innerWidth - mw - 8);
  let y = r.bottom + 4;
  const above = y + mh > window.innerHeight - 8;
  if (above) y = Math.max(8, r.top - mh - 4);
  m.style.left = Math.max(8, x) + "px";
  m.style.top = y + "px";
  m.style.transformOrigin = `${Math.round(Math.min(Math.max(r.left - Math.max(8, x) + 12, 12), mw - 12))}px ${above ? "100%" : "0"}`;
  animateIn(m, "menu-in");
  m._anchor = anchor;
}
const menuTip = document.createElement("div");
menuTip.className = "menu-tip"; menuTip.hidden = true; document.body.appendChild(menuTip);
function showTip(item, text) {
  menuTip.textContent = text; menuTip.hidden = false;
  const r = item.getBoundingClientRect(), m = ui.menu.getBoundingClientRect(), w = menuTip.offsetWidth;
  const right = m.right + 8 + w < window.innerWidth - 8;  // beside the menu, on whichever side has room
  menuTip.style.left = (right ? m.right + 8 : m.left - 8 - w) + "px";
  menuTip.style.top = Math.min(r.top + r.height / 2 - menuTip.offsetHeight / 2, window.innerHeight - menuTip.offsetHeight - 8) + "px";
}
function hideTip() { menuTip.hidden = true; }
new MutationObserver(() => { if (ui.menu.hidden) hideTip(); }).observe(ui.menu, { attributes: true, attributeFilter: ["hidden"] });
function hideMenu() { hideTip(); ui.menu.hidden = true; document.querySelectorAll(".more.open").forEach((b) => b.classList.remove("open")); }
document.addEventListener("mousedown", (e) => {
  if (!ui.menu.hidden && !ui.menu.contains(e.target) && e.target !== ui.menu._anchor && !(ui.menu._anchor?.contains?.(e.target))) hideMenu();
  if (!ui.panel.hidden && !ui.panel.contains(e.target) && !e.target.closest("#status-pill")) toggleStatusPanel(false);
});
window.addEventListener("resize", hideMenu);

// ---------------------------------------------------------------- dialogs
const formDlg = $("#form-dlg");
function formDialog({ title, fields = [], ok = "OK", danger = false, text = "", wide = false }) {
  return new Promise((resolve) => {
    $("#form-dlg-title").textContent = title;
    formDlg.classList.toggle("wide", wide);
    const box = $("#form-dlg-fields");
    box.innerHTML = (text ? `<p class="muted" style="white-space:pre-wrap;max-height:50vh;overflow:auto">${esc(text)}</p>` : "") + fields.map((f) => `
      <label class="field"><span>${esc(f.label)}</span>${f.hint ? `<small>${esc(f.hint)}</small>` : ""}
        ${f.type === "textarea"
          ? `<textarea class="input" name="${f.name}" placeholder="${esc(f.placeholder || "")}">${esc(f.value || "")}</textarea>`
          : f.type === "folder"
          ? `<div class="row" style="flex-wrap:nowrap"><input class="input" name="${f.name}" value="${esc(f.value || "")}" placeholder="${esc(f.placeholder || "")}" autocomplete="off" spellcheck="false">
             <button type="button" class="ghost" data-browse="${f.name}">Browse…</button></div>`
          : `<input class="input" name="${f.name}" value="${esc(f.value || "")}" placeholder="${esc(f.placeholder || "")}" autocomplete="off">`}
      </label>`).join("");
    const okBtn = $("#form-dlg-ok");
    okBtn.textContent = ok;
    okBtn.className = danger ? "danger-btn" : "primary";
    $("#form-dlg-error").hidden = true;
    const form = $("#form-dlg-form");
    const done = (val) => { form.onsubmit = null; formDlg.onclose = null; if (formDlg.open) formDlg.close(); resolve(val); };
    form.onsubmit = (e) => {
      e.preventDefault();
      const vals = {};
      for (const f of fields) vals[f.name] = form.elements[f.name].value;
      done(vals);
    };
    form.querySelector('[data-act="cancel"]').onclick = () => done(null);
    formDlg.onclose = () => done(null);
    formDlg.showModal();
    const first = box.querySelector("input, textarea");
    if (first) { first.focus(); first.select?.(); } else okBtn.focus();
  });
}
$("#form-dlg-fields").addEventListener("click", async (e) => {
  const b = e.target.closest("[data-browse]");
  if (!b) return;
  const dir = await invoke("pick_folder", { title: "Choose a folder" });
  if (dir) $("#form-dlg-form").elements[b.dataset.browse].value = dir;
});
const confirmDialog = (title, text, ok = "Delete") => formDialog({ title, text, ok, danger: true }).then((v) => v !== null);

// ---------------------------------------------------------------- data loading
async function loadConvs() { state.convs = await invoke("list_conversations", { archived: false }); renderSidebar(); renderRecentCards(); }
async function loadProjects() { state.projects = await invoke("list_projects"); }
async function refreshAll() {
  await Promise.all([loadConvs(), loadProjects()]);
  renderTopbar();
  renderHomeControls();
  if (state.view === "projects") renderProjects();
  if (state.view === "project") renderProjectPage();
}

// ---------------------------------------------------------------- sidebar
function convRow(c) {
  const busy = state.stream && state.stream.convId === c.id;
  return `<div class="conv${c.id === state.current && state.view === "chat" ? " sel" : ""}" data-id="${c.id}" title="${esc(c.title)}">
    ${busy ? '<span class="busy"></span>' : ""}<span class="t">${esc(c.title)}</span>
    <button class="more" title="Options" aria-label="Chat options">${icon("dots")}</button></div>`;
}
const FILTERS = { all: "All chats", project: "In a project", assistant: "With an assistant", plain: "Plain chats" };
function renderSidebar() {
  const f = state.chatFilter || "all";
  const keep = (c) => (c.mode || "chat") === state.page &&
    (f === "all" || (f === "project" && c.project_id) || (f === "assistant" && c.assistant_id) || (f === "plain" && !c.project_id && !c.assistant_id));
  const list = state.convs.filter(keep);
  if (state.page === "code") return renderCodeSidebar(list);
  const pinned = list.filter((c) => c.pinned);
  const rest = list.filter((c) => !c.pinned);
  ui.pinnedSec.hidden = !pinned.length;
  ui.pinned.innerHTML = pinned.map(convRow).join("");
  $("#recents-title").innerHTML = f === "all" ? "Recents" : `Recents · <span class="flt">${FILTERS[f]}</span>`;
  // your projects are always in reach, also from the Chat page (they open on Orbem Code)
  const projs = state.projects || [];
  if (projs.length) $("#recents-title").textContent = "Projects";
  const projBlock = projs.length ? projs.map((p) => {
    const n = state.convs.filter((c) => c.project_id === p.id).length;
    return `<div class="proj-row" data-proj-open="${p.id}" title="Open ${esc(p.name)} on Orbem Code">${icon("folder")}<span>${esc(p.name)}</span><small class="proj-n">${n} chat${n === 1 ? "" : "s"}</small></div>`;
  }).join("") + `<div class="sec-title">${f === "all" ? "Recents" : `Recents · <span class="flt">${FILTERS[f]}</span>`}</div>` : "";
  ui.recent.innerHTML = projBlock + (rest.map(convRow).join("") || `<div class="sec-title">${f === "all" ? "No chats yet" : "No chats match this filter"}</div>`) + otherPageHint();
  renderRail();
}

// a link to the other page when it has chats, so work there never looks lost
function otherPageHint() {
  const other = state.page === "code" ? "chat" : "code";
  const n = state.convs.filter((c) => (c.mode || "chat") === other).length;
  if (!n) return "";
  const projects = other === "code" ? (state.projects || []).length : 0;
  const what = other === "code" && projects ? `${projects} project${projects > 1 ? "s" : ""} and ${n} chat${n > 1 ? "s" : ""}` : `${n} chat${n > 1 ? "s" : ""}`;
  return `<button class="other-page" data-other-page="${other}">${icon(other === "code" ? "code" : "pencil")}<span>${what} on ${PAGES[other].label}</span>${icon("fwd")}</button>`;
}
ui.recent.addEventListener("click", (e) => {
  const b = e.target.closest("[data-other-page]");
  if (b) setMode(b.dataset.otherPage === "code" ? "build" : "chat");
});

// Orbem Code's sidebar: each project with its chats underneath (like Codex), then chats outside a project
function renderCodeSidebar(list) {
  const pinned = list.filter((c) => c.pinned);
  ui.pinnedSec.hidden = !pinned.length;
  ui.pinned.innerHTML = pinned.map(convRow).join("");
  const rest = list.filter((c) => !c.pinned);
  const last = (pid) => Math.max(0, ...rest.filter((c) => c.project_id === pid).map((c) => c.updated_at));
  const projects = [...(state.projects || [])].sort((a, b) => last(b.id) - last(a.id));
  $("#recents-title").textContent = "Projects";
  const blocks = projects.map((p) => {
    const chats = rest.filter((c) => c.project_id === p.id);
    return `<div class="proj-row${state.currentProject === p.id && !state.current ? " sel" : ""}" data-proj="${p.id}" title="New chat in ${esc(p.name)}">${icon("folder")}<span>${esc(p.name)}</span>
      <button class="proj-new" data-proj-new="${p.id}" title="New chat in this project">${icon("pencil")}</button></div>
      <div class="proj-chats">${chats.map(convRow).join("")}</div>`;
  }).join("");
  const loose = rest.filter((c) => !c.project_id || !projects.some((p) => p.id === c.project_id));
  ui.recent.innerHTML = (blocks || `<button class="proj-row add" id="side-new-project">${icon("plus")}<span>New project</span></button>`)
    + (loose.length ? `<div class="sec-title">Chats</div>${loose.map(convRow).join("")}` : "") + otherPageHint();
  renderRail();
}
ui.recent.addEventListener("click", async (e) => {
  if (e.target.closest("#side-new-project")) { const p = await newProjectDialog(); if (p) newChat(p.id); return; }
  const open = e.target.closest("[data-proj-open]");
  if (open) {
    const pid = open.dataset.projOpen;
    const latest = state.convs.filter((c) => c.project_id === pid).sort((a, b) => b.updated_at - a.updated_at)[0];
    state.currentAssistant = null;
    if (latest) return openConversation(latest.id);     // switches to Orbem Code
    return newChat(pid);
  }
  const row = e.target.closest("[data-proj]");
  if (row && !e.target.closest(".more")) { state.currentAssistant = null; newChat(row.dataset.proj); renderSidebar(); }
});

// ---- the two pages: Orbem Chat (a plain assistant) and Orbem Code (the coding agent)
const PAGES = {
  chat: { name: "Orbem", label: "Orbem Chat", desc: "Ask, learn and explore", placeholder: "How can I help you today?" },
  code: { name: "Orbem Code", label: "Orbem Code", desc: "Build, debug and ship", placeholder: "What should we build?" },
};
state.page = localStorage.getItem("orbemPage") === "code" ? "code" : "chat";
function applyPage() {
  const changed = document.body.dataset.page !== state.page;
  document.body.dataset.page = state.page;
  if (changed && document.body.dataset.page) animateIn(document.querySelector("#sidebar"), "page-in");
  const spans = $("#brand-btn").querySelectorAll("span");
  spans[spans.length - 1].textContent = PAGES[state.page].name;
  if (typeof syncMode === "function") try { syncMode(); } catch {}
}
function setPage(page, fresh = true) {
  if (page === state.page) return;
  state.page = page;
  localStorage.setItem("orbemPage", page);
  applyPage();
  if (page === "chat") { closePane("changes"); setTerminal(false); state.currentProject = null; }
  if (fresh) newChat(page === "chat" ? null : state.currentProject);
  renderSidebar(); renderRecentCards(); renderPermBtn?.();
}
$("#brand-btn").addEventListener("click", () => {
  if (!ui.menu.hidden && ui.menu._anchor === $("#brand-btn")) return hideMenu();
  showMenu($("#brand-btn"), Object.entries(PAGES).map(([k, p]) => ({ label: p.label, desc: p.desc, checked: state.page === k, act: () => setPage(k) })));
});
applyPage();

// icon rail (left strip)
const RAIL = {
  projects: () => showView("projects"),
  review: () => showView("review"),
  customize: () => openCustomize(),
  assistants: () => showView("assistants"),
  companions: () => showView("companions"),
  brainmap: () => showView("brainmap"),
  more: (btn) => showMenu(btn, [
    { icon: "search", label: "Search chats", desc: "Ctrl+K", act: openSearch },
    { icon: "archive", label: "Archived chats", act: () => openSettings("archived") },
    { icon: "chart", label: "Usage", act: () => openSettings("usage") },
    { icon: "terminal", label: "Terminal", desc: "Ctrl+`", act: () => setTerminal(true) },
    { icon: "globe", label: "Browser", desc: "Ctrl+Shift+B", act: () => setBrowser(true) },
    "sep",
    { icon: "gear", label: "Settings", desc: "Ctrl+,", act: () => openSettings() },
  ]),
};
function renderRail() {
  const v = state.view;
  const active = v === "project" ? "projects" : v;
  $("#rail-brain").hidden = !state.settings.brain;
  document.querySelectorAll("[data-rail]").forEach((b) => b.classList.toggle("active", b.dataset.rail === active));
}
document.querySelector("#rail").addEventListener("click", (e) => {
  const b = e.target.closest("[data-rail]");
  if (b) RAIL[b.dataset.rail](b);
});

// sidebar header: model menu (like a product switcher) + chat filter
// (the brand button switches between Orbem Chat and Orbem Code; see PAGES)
$("#side-filter").addEventListener("click", (e) => showMenu(e.currentTarget, [
  { header: "Show" },
  ...Object.entries(FILTERS).map(([k, l]) => ({ label: l, checked: (state.chatFilter || "all") === k, act: () => { state.chatFilter = k; renderSidebar(); } })),
]));
for (const list of [ui.pinned, ui.recent]) {
  list.addEventListener("click", (e) => {
    const row = e.target.closest(".conv");
    if (!row) return;
    const more = e.target.closest(".more");
    if (more) { more.classList.add("open"); convMenu(more, convById(row.dataset.id)); return; }
    openConversation(row.dataset.id);
  });
  list.addEventListener("contextmenu", (e) => {
    const row = e.target.closest(".conv");
    if (!row) return;
    e.preventDefault();
    convMenu({ x: e.clientX, y: e.clientY }, convById(row.dataset.id));
  });
}

// the sidebar (chat list) can be hidden; the icon rail always stays
function setSidebar(collapsed) {
  sideMadeRoom = false;   // your own choice counts from here on
  ui.sidebar.classList.toggle("hidden-panel", collapsed);
  $("#toggle-side").classList.toggle("on", !collapsed);
  localStorage.setItem("sidebarCollapsed", collapsed ? "1" : "0");
  if (typeof syncBrowserBounds === "function") syncBrowserBounds();
}
const sidebarHidden = () => ui.sidebar.classList.contains("hidden-panel");
// in a narrow window the left sidebar shrinks to its icons while the right panel is open, and comes back after
let sideMadeRoom = false;
function makeRoom(open) {
  if (open && window.innerWidth < 1000 && !sidebarHidden()) sideMadeRoom = true;
  else if (open || !sideMadeRoom) return;
  else sideMadeRoom = false;
  ui.sidebar.classList.toggle("hidden-panel", open);
  $("#toggle-side").classList.toggle("on", !open);
}
$("#toggle-side").addEventListener("click", () => setSidebar(!sidebarHidden()));
$("#nav-new").addEventListener("click", () => { state.currentAssistant = null; newChat(null); });
$("#nav-search").addEventListener("click", openSearch);
$("#profile-btn").addEventListener("click", (e) => showMenu(e.currentTarget, [
  { header: (state.settings.full_name || state.settings.call_me || "You") + " · local" },
  { icon: "user", label: "Profile", act: () => openSettings("profile") },
  { icon: "sliders", label: "Personalization", act: () => openSettings("personalization") },
  { icon: "gear", label: "Settings", desc: "Ctrl+,", act: () => openSettings() },
  "sep",
  { icon: "keyboard", label: "Keyboard shortcuts", act: () => openSettings("shortcuts") },
  { icon: "info", label: "About Orbem", act: () => openSettings("about") },
]));

// usage popover (bottom left): local usage, no limits
function usageRow(label, w) {
  if (!w) return "";
  const n = (x) => Math.round(x).toLocaleString();
  return `<div class="ur two"><span>${esc(label)}</span><b>${n(w.tokens)} tokens written · ${n(w.replies)} replies</b>
    <small>${n(w.prompt_tokens)} tokens read · ${(w.seconds / 60).toFixed(1)} min generating · ${n(w.tool_calls)} tool calls</small></div>`;
}
$("#usage-btn").addEventListener("click", async (e) => {
  e.stopPropagation();
  const pop = $("#usage-pop");
  if (!pop.hidden) { pop.hidden = true; return; }
  const u = await invoke("usage_stats");
  const fmt = (n) => Math.round(n).toLocaleString();
  const dev = (state.status.device || "").replace(/^cuda:0 \((?:NVIDIA )?(?:GeForce )?(.*)\)$/, "$1") || "your GPU";
  pop.innerHTML = `<div class="src">Usage source: <b>${esc(dev)}</b>, on this PC</div>
    <div class="ur"><span>Limits</span><b>None. Free and unlimited</b></div>
    ${usageRow("Last 5 hours", u.window_5h)}${usageRow("Last 7 days", u.window_7d)}
    <div class="ur"><span>Today</span><b>${fmt(u.tokens_today)} tokens · ${fmt(u.replies_today)} replies</b></div>
    <div class="ur"><span>GPU time (7 days)</span><b>${(u.gpu_seconds_week / 60).toFixed(1)} min</b></div>
    <div class="ur"><span>Average speed</span><b>${u.avg_tok_s ? u.avg_tok_s.toFixed(1) + " tok/s" : "–"}</b></div>
    <button id="usage-more">View usage details →</button>`;
  pop.hidden = false;
  $("#usage-more").onclick = () => { pop.hidden = true; openSettings("usage"); };
});
document.addEventListener("mousedown", (e) => { const pop = $("#usage-pop"); if (!pop.hidden && !pop.contains(e.target) && !e.target.closest("#usage-btn")) pop.hidden = true; });

// ---------------------------------------------------------------- conversation menu & actions
function convMenu(anchor, c) {
  if (!c) return;
  showMenu(anchor, [
    { icon: "pin", label: c.pinned ? "Unpin" : "Pin", act: () => act(invoke("set_pinned", { id: c.id, pinned: !c.pinned })) },
    { icon: "pencil", label: "Rename", act: () => renameConv(c) },
    { icon: "folder", label: "Move to project", act: () => moveMenu(anchor, c) },
    { icon: "export", label: "Export as Markdown", act: () => exportConv(c) },
    ...(state.settings.brain ? [{ icon: "brain", label: "Save to brain", act: () => invoke("brain_keep_chat", { id: c.id }).then((n) => showNote(`Saved to your notes: ${n}`)).catch((e) => showNote(errText(e), true)) }] : []),
    ...(c.mode === "code" ? [{ icon: "check", label: "Finished work…", act: () => openSettings("worklog") }] : []),
    { icon: "archive", label: c.archived ? "Unarchive" : "Archive", act: () => archiveConv(c, !c.archived) },
    "sep",
    { icon: "trash", label: "Delete", danger: true, act: () => deleteConv(c) },
  ]);
}
function moveMenu(anchor, c) {
  const items = [{ header: "Move to project" }];
  for (const p of state.projects) items.push({ icon: "folder", label: p.name, checked: c.project_id === p.id, act: () => act(invoke("move_to_project", { id: c.id, projectId: p.id })) });
  if (!state.projects.length) items.push({ label: "No projects yet", disabled: true });
  items.push("sep");
  if (c.project_id) items.push({ icon: "x", label: "Remove from project", act: () => act(invoke("move_to_project", { id: c.id, projectId: null })) });
  items.push({ icon: "plus", label: "New project…", act: async () => { const p = await newProjectDialog(); if (p) act(invoke("move_to_project", { id: c.id, projectId: p.id })); } });
  setTimeout(() => showMenu(anchor, items), 0);
}
async function act(promise) {
  try { await promise; } catch (e) { showNote(errText(e), true); }
  await refreshAll();
}
async function renameConv(c) {
  const v = await formDialog({ title: "Rename chat", fields: [{ name: "title", label: "Title", value: c.title }], ok: "Save" });
  if (v && v.title.trim()) act(invoke("rename_conversation", { id: c.id, title: v.title }));
}
async function exportConv(c) {
  try {
    const path = await invoke("export_conversation", { id: c.id });
    showNote(`Saved to ${path}`);
    invoke("reveal_path", { path }).catch(() => {});
  } catch (e) { showNote(errText(e), true); }
}
async function archiveConv(c, archived) {
  await act(invoke("set_archived", { id: c.id, archived }));
  if (archived && state.current === c.id) newChat(null);
  showNote(archived ? "Chat archived. Find it in Settings → Archived chats." : "Chat restored.");
}
async function deleteConv(c) {
  if (!(await confirmDialog("Delete chat?", `"${c.title}" and all its messages will be permanently deleted.`))) return;
  await act(invoke("delete_conversation", { id: c.id }));
  if (state.current === c.id) newChat(null);
}

// ---------------------------------------------------------------- views & topbar
function showView(v) {
  state.view = v;
  for (const id of ["chat", "projects", "project", "settings", "customize", "assistants", "review", "companions", "brainmap"]) $("#view-" + id).hidden = id !== v;
  if (v === "companions") renderCompanions();
  if (v === "brainmap") renderBrainMap();
  if (v === "projects") renderProjects();
  if (v === "project") renderProjectPage();
  if (v === "assistants") renderAssistants();
  if (v === "review") renderReview();
  renderTopbar();
  renderSidebar();
  renderRail();
  recordNav();
}
function renderTopbar() {
  changesSoon();   // another chat can mean another folder
  const c = state.view === "chat" && state.current ? convById(state.current) : null;
  ui.title.textContent = c ? c.title : "";
  ui.convMenuBtn.hidden = !c;
  const p = c && c.project_id ? projById(c.project_id) : null;
  const a = c && c.assistant_id ? (state.assistants || []).find((x) => x.id === c.assistant_id) : null;
  ui.crumb.hidden = !p && !a;
  if (a) ui.crumb.textContent = `${a.emoji || "🤖"} ${a.name}`;
  else if (p) ui.crumb.textContent = p.name;
}
ui.title.addEventListener("click", () => { const c = convById(state.current); if (c) renameConv(c); });
ui.crumb.addEventListener("click", () => {
  const c = convById(state.current);
  if (c && c.assistant_id) return showView("assistants");
  if (c && c.project_id) { state.currentProject = c.project_id; showView("project"); }
});
ui.convMenuBtn.addEventListener("click", () => convMenu(ui.convMenuBtn, convById(state.current)));

function setHome(on) { ui.chatView.classList.toggle("home", on); }

function greeting() {
  if (state.page === "code") {
    const p = state.currentProject ? projById(state.currentProject) : null;
    return p ? `What should we build in ${p.name}?` : "What should we build?";
  }
  const h = new Date().getHours();
  const part = h < 5 ? "Good evening" : h < 12 ? "Good morning" : h < 17 ? "Good afternoon" : "Good evening";
  const name = (state.settings.call_me || state.settings.full_name || "").trim();
  return name ? `${part}, ${name}` : part;
}

function newChat(projectId) {
  if (projectId && state.page !== "code") setPage("code", false);  // project chats live on the Code page
  if (projectId !== undefined) state.currentProject = projectId;
  state.current = null; state.msgs = [];
  rememberPlace();
  showView("chat");
  ui.messages.innerHTML = "";
  setHome(true);
  $("#greeting").textContent = greeting();
  animateIn($("#greeting"), "rise-in");
  renderHomeControls();
  updateComposer();
  ui.input.focus();
}

function rememberPlace() {
  invoke("remember_place", { page: state.page, conversationId: state.current || null }).catch(() => {});
}
async function openConversation(id) {
  if (cv.cur && cv.cur.conversation_id !== id) closeCanvas();
  const c = convById(id);
  queueMicrotask(rememberPlace);
  if (c && (c.mode || "chat") !== state.page) setPage(c.mode || "chat", false);
  state.current = id;
  state.currentProject = c ? c.project_id : null;
  state.currentAssistant = c ? c.assistant_id : null;
  showView("chat");
  state.msgs = await invoke("get_messages", { conversationId: id });
  if (state.current !== id) return;
  await renderMessages();
  ui.messages.scrollTop = ui.messages.scrollHeight;
  ui.input.focus();
  renderQueue();
  flushQueue();
}

// ---------------------------------------------------------------- home controls (project + recent)
function renderHomeControls() {
  const p = state.currentProject ? projById(state.currentProject) : null;
  ui.projectBtn.innerHTML = `${icon("folder")}<span>${esc(p ? p.name : "No project")}</span>${icon("chev")}`;
  const eff = EFFORTS.find((x) => x[0] === state.settings.effort);
  $("#think-hint").textContent = eff && eff[0] !== "medium" ? `${eff[1]} effort: ${eff[2].toLowerCase()}` : "";
  renderCtxMeter();
  // assistant mode: its emoji, name and conversation starters replace the greeting
  const a = state.currentAssistant ? (state.assistants || []).find((x) => x.id === state.currentAssistant) : null;
  const ha = $("#home-assistant");
  ha.hidden = !a;
  $("#home-greeting").hidden = !!a;
  $("#recent-cards").hidden = !!a;
  const comp = a && typeof companionById === "function" && companionById(a.id);
  if (a) ha.innerHTML = `${comp ? avatarHTML(comp) : `<div class="ae">${esc(a.emoji || "🤖")}</div>`}<h1>${esc(a.name)}</h1><p>${esc(a.description || "")}</p>`;
  const starters = a ? a.starters
    : state.convs.length ? []
    : ["Explain what a Rust lifetime is, with an example", "Write a Python function that parses a CSV file", "Find the bug: def avg(xs): return sum(xs)/len(xs)", "Write unit tests for a stack class in C++"];
  $("#starters").innerHTML = starters.map((s) => `<button data-starter="${esc(s)}">${esc(s)}</button>`).join("");
  ui.input.placeholder = a ? `Message ${a.name}…` : PAGES[state.page].placeholder;
  $("#greeting").textContent = greeting();
}
ui.projectBtn.addEventListener("click", () => {
  const items = [{ header: "Start this chat in" }, { icon: "x", label: "No project", checked: !state.currentProject, act: () => { state.currentProject = null; renderHomeControls(); } }];
  for (const p of state.projects) items.push({ icon: "folder", label: p.name, desc: p.instructions ? p.instructions.slice(0, 60) : "", checked: state.currentProject === p.id, act: () => { state.currentProject = p.id; renderHomeControls(); } });
  items.push("sep", { icon: "plus", label: "New project…", act: async () => { const p = await newProjectDialog(); if (p) { state.currentProject = p.id; renderHomeControls(); } } });
  showMenu(ui.projectBtn, items);
});
function renderRecentCards() {
  const box = $("#recent-cards");
  const recent = state.convs.filter((c) => (c.mode || "chat") === state.page).slice(0, 3);  // this page's chats only
  box.innerHTML = recent.length ? `<div class="head"><span>Recent chats</span><button id="view-all">View all</button></div>
    <div class="cards">${recent.map((c) => `<button class="card" data-id="${c.id}"><span class="ct">${esc(c.title)}</span><span class="cd">${fmtDate(c.updated_at)}</span></button>`).join("")}</div>` : "";
}
$("#recent-cards").addEventListener("click", (e) => {
  if (e.target.closest("#view-all")) return openSearch();
  const card = e.target.closest(".card");
  if (card) openConversation(card.dataset.id);
});

// ---------------------------------------------------------------- model menu
const EFFORTS = [
  ["low", "Low", "Fast, short answers (up to 512 tokens)"],
  ["medium", "Medium", "The model as trained and tested"],
  ["high", "High", "Thinks step by step first"],
  ["extra", "Extra", "Thinks longer and checks its work"],
  ["max", "Max", "Thinks and double-checks everything (slowest)"],
];
const CONTEXTS = [[4096, "4K"], [8192, "8K"], [16384, "16K"], [24576, "24K"]];
const effortName = (e) => (EFFORTS.find((x) => x[0] === e) || EFFORTS[1])[1];
// ---- model speeds: measured on this PC (median of the last 5 replies of 40+ tokens), starting from
// the speeds measured when each model was added (2026-12-09)
const MEASURED_SPEEDS = { "Granite · Base": 23, "Granite · My adapter": 11, "Qwen3.8-27B": 4, "Qwen3.6-35B-A3B": 30,
  "Gemma 4 12B": 31, "Dream 7B": 2, "DiffuCoder 7B": 2 };
const MEASURED_FAST = { "Qwen3.6-35B-A3B": 67, "Qwen3.8-27B": 9.5 };
const speedKey = (m) => `${m.choice}|${m.adapter ? "adapter" : ""}|${(m.path || "").split(/[\\/]/).pop()}${m.fast && state.settings.fast_mode ? "|fast" : ""}`;
function speedLog() { try { return JSON.parse(localStorage.getItem("modelSpeeds") || "{}"); } catch { return {}; } }
function speedOf(m) {
  const xs = speedLog()[speedKey(m)];
  if (xs && xs.length) { const s = [...xs].sort((a, b) => a - b); return Math.round(s[Math.floor(s.length / 2)]); }
  return (m.fast && state.settings.fast_mode && MEASURED_FAST[m.label]) || MEASURED_SPEEDS[m.label] || null;
}
const speedText = (m) => { const v = speedOf(m); return v ? `${v} tok/s` : "–"; };
function recordSpeed(meta) {
  const m = currentModel();
  if (!m || !meta || !(meta.tokens >= 40) || !(meta.tok_s > 0) || meta.reason === "cancelled") return;
  const log = speedLog(), k = speedKey(m);
  log[k] = [...(log[k] || []), meta.tok_s].slice(-5);
  localStorage.setItem("modelSpeeds", JSON.stringify(log));
}

// the model menu entry that matches the current settings
function currentModel() {
  const st = state.settings;
  return (state.models || []).find((m) => m.choice === st.model_choice &&
    (m.choice === "granite" ? m.adapter === !!st.use_adapter : m.path === (m.choice === "gguf" ? st.gguf_path : st.diffusion_path)));
}
function modelLabel() {
  const s = state.status, st = state.settings, cur = currentModel();
  const base = cur && cur.choice !== "granite" ? cur.label : (s.model || "granite-4.2-8b").split("/").pop();
  const variant = st.model_choice === "gguf" ? "llama.cpp" : st.model_choice === "diffusion" ? "diffusion" : st.use_adapter ? (s.adapter || "My adapter") : "Base";
  return `<b>${esc(base)}</b> <span class="dim">${esc(variant)}</span>${icon("chev")}`;
}
function renderModelBtn() { ui.modelBtn.innerHTML = modelLabel(); renderEffortBtn(); renderCtxMeter(); }
function renderEffortBtn() {
  const e = state.settings.effort || "medium";
  ui.effortBtn.innerHTML = `${icon("gauge")}<span class="dim">${esc(effortName(e))}${state.settings.ultracode ? " · Ultracode" : ""}</span>`;
  renderPermBtn(); renderEnterBtn(); renderVoiceBtn();
  ui.effortBtn.title = `Effort: ${effortName(e)}. ${EFFORTS.find((x) => x[0] === e)?.[2] || ""}`;
}
ui.modelBtn.addEventListener("click", async () => {
  state.models = await invoke("list_models").catch(() => state.models || []);  // picks up newly downloaded models
  const st = state.settings, cur = currentModel();
  // switching is always allowed: a running reply is stopped first
  showMenu(ui.modelBtn, [
    { header: "Model" },
    ...state.models.map((m) => ({ icon: m.choice === "diffusion" ? "brain" : "cpu", label: m.label, checked: m === cur, act: () => switchModel(m),
      aside: speedText(m), badge: m.vision ? "image" : null, badgeTitle: "Can read photos",
      tip: m.desc + (m.vision ? " · Can read photos." : "") + (speedOf(m) ? ` · Writes about ${speedOf(m)} tokens a second on this PC.` : " · Speed not measured yet.") })),
    "sep",
    { icon: "bolt", label: "Fast mode", switchOn: !!st.fast_mode, disabled: !(cur && cur.fast),
      desc: cur && cur.fast ? "Same answers, faster (a small helper drafts ahead)" : "Not available for this model",
      tip: "Speculative decoding: a small helper model guesses a few words ahead and the main model checks them in one go. Measured here: Qwen3.6 44 → 67 tok/s, Qwen3.8 3.8 → 9.5 tok/s. Answers don't change.",
      act: () => saveSettings({ fast_mode: !st.fast_mode }).then((r) => r && r.reloaded && showNote(`${st.fast_mode ? "Turning fast mode off" : "Turning fast mode on"}: reloading ${cur.label}…`)) },
    { icon: "brain", label: "Context window…", desc: `${fmtK(ctxNow())} tokens`, act: () => ctxMenu(ui.modelBtn) },
    { icon: "plus", label: "Get more models…", act: () => openSettings("models") },
    { icon: "gear", label: "Model settings…", act: () => openSettings("model") },
  ]);
});

// ---- effort: a 4-step slider in its own popover
ui.effortBtn.addEventListener("click", () => {
  if (!ui.menu.hidden && ui.menu._anchor === ui.effortBtn) return hideMenu();
  hideTip();
  const m = ui.menu, cur = Math.max(0, EFFORTS.findIndex((x) => x[0] === (state.settings.effort || "medium")));
  m.innerHTML = `<div class="mh">Effort</div>
    <div class="effort-pop">
      <input type="range" id="effort-range" min="0" max="${EFFORTS.length - 1}" step="1" value="${cur}" aria-label="Effort">
      <div class="effort-ticks">${EFFORTS.map(([, l], i) => `<span data-i="${i}">${esc(l)}</span>`).join("")}</div>
      <div class="effort-desc" id="effort-desc"></div>
      <label class="ultra-row"><span><b>Ultracode</b><small>Deepest thinking, plus helper agents it can hand subtasks to (llama.cpp models)</small></span>
        <button class="switch${state.settings.ultracode ? " on" : ""}" id="ultra-sw" role="switch" aria-checked="${!!state.settings.ultracode}"></button></label>
    </div>`;
  const range = $("#effort-range", m), desc = $("#effort-desc", m);
  const show = () => {
    const i = Number(range.value), key = EFFORTS[i][0];
    desc.innerHTML = esc(EFFORTS[i][2]) + (key === "medium" ? ' <span class="pill-ok">Recommended</span>' : "")
      + (key === "max" ? ' <span class="pill-warn">⚠ Can take several times longer</span>' : "");
    range.style.setProperty("--fill", `${(i / (EFFORTS.length - 1)) * 100}%`);
    m.querySelectorAll(".effort-ticks span").forEach((t) => t.classList.toggle("on", Number(t.dataset.i) === i));
  };
  range.addEventListener("input", show);
  range.addEventListener("change", () => saveSettings({ effort: EFFORTS[Number(range.value)][0] }).catch(() => {}));
  m.querySelectorAll(".effort-ticks span").forEach((t) => t.addEventListener("click", () => {
    range.value = t.dataset.i; show(); range.dispatchEvent(new Event("change"));
  }));
  $("#ultra-sw", m).addEventListener("click", async (e) => {
    e.stopPropagation();
    const on = !state.settings.ultracode;
    await saveSettings({ ultracode: on }).catch(() => {});
    e.target.classList.toggle("on", on);
    const cur = currentModel();
    if (on && !(cur && cur.choice === "gguf")) showNote("Ultracode's helper agents need a llama.cpp model like Qwen3.6. Switch in the model menu.", true);
  });
  show();
  placeMenu(ui.effortBtn);
  range.focus();
});

// ---- permission mode: what the agent (llama.cpp models) may do without asking
const PERMS = [
  ["auto", "Auto", "Runs what it judges lower-risk, blocks the rest, rarely asks"],
  ["manual", "Manual", "Asks before edits and most commands"],
  ["accept_edits", "Accept edits", "Edits and deletes project files without asking"],
  ["plan", "Plan", "Explores and presents a plan before editing"],
  ["bypass", "Bypass permissions", "Runs even dangerous commands without asking"],
];
const agentModel = () => { const c = currentModel(); return !!c && c.choice === "gguf"; };
function renderPermBtn() {
  const p = PERMS.find((x) => x[0] === (state.settings.permission_mode || "manual")) || PERMS[1];
  renderPcBtn();
  renderPersistBtn();
  ui.permBtn.innerHTML = `<span>${esc(p[1] === "Bypass permissions" ? "Bypass" : p[1])}</span>`;
  ui.permBtn.classList.toggle("danger", p[0] === "bypass");
  ui.permBtn.classList.toggle("off", !agentModel());
  ui.permBtn.title = agentModel() ? `Permission mode: ${p[1]}. ${p[2]}.`
    : `Permission mode: ${p[1]}. The agent tools (files and commands) work with llama.cpp models like Qwen3.6; ${currentModel()?.label || "this model"} only chats.`;
}
// ---- persistence mode: Orbem decides instead of asking, and works until the task is done (agent.rs)
function renderPersistBtn() {
  const b = $("#persist-btn"), on = !!state.settings.persist, can = agentModel();
  b.innerHTML = `${icon("infinity")}<span>${on ? "Persist on" : "Persist"}</span>`;
  b.classList.toggle("on", on && can); b.classList.toggle("off", !can);
  b.setAttribute("aria-pressed", String(on && can));
  b.setAttribute("aria-label", "Persistence mode");
  b.title = !can ? "Persistence mode works with llama.cpp models like Qwen and Gemma" : on
    ? "Persistence mode is on: Orbem decides by itself and keeps working until the task is done. Click to turn it off."
    : "Persistence mode: Orbem decides by itself instead of asking, and keeps working until the task is done";
}
// the permission mode still decides what needs an OK, so say when it will stop for that
function persistNote() {
  const mode = state.settings.permission_mode || "manual", later = state.stream ? " It starts with your next message." : "";
  if (mode === "plan") return "Persistence is on, but Plan mode only plans. Pick Auto beside it to have the work done." + later;
  if (mode === "manual" || mode === "accept_edits") return `Persistence is on: Orbem won't ask you questions. ${mode === "manual" ? "Manual still asks before edits and commands" : "Accept edits still asks before commands"}. Pick Auto beside it for fewer stops.${later}`;
  return "Persistence is on: Orbem decides by itself and works until the task is done. Press Stop at any time." + later;
}
async function setPersist(on) {
  if (on && !agentModel()) return showNote("Persistence mode works with llama.cpp models like Qwen and Gemma. Switch the model first.", true);
  await saveSettings({ persist: on }).catch(() => {});
  renderPersistBtn();
  showNote(on ? persistNote() : "Persistence is off: Orbem may ask you when a decision is yours.");
}
$("#persist-btn").addEventListener("click", () => setPersist(!state.settings.persist));

// ---- PC control: the model opens apps, clicks and types on this PC (src-tauri/src/pc.rs)
function renderPcBtn() {
  const b = $("#pc-btn"), on = !!state.settings.pc_control, can = agentModel();
  document.body.dataset.pc = on && can ? "on" : "off";
  b.innerHTML = `${icon("cpu")}<span>${on ? "PC on" : "PC"}</span>`;
  b.classList.toggle("on", on && can); b.classList.toggle("off", !can);
  b.setAttribute("aria-pressed", String(on && can));
  b.title = !can ? "PC control works with llama.cpp models like Qwen and Gemma" : on
    ? "PC control is on: Orbem can open apps, click and type for you. Esc stops it. Click to turn it off."
    : "Let Orbem use this PC for you: open apps, click and type";
}
// ---- the PC assistant: its own small model in a bar (src-tauri/src/assistant.rs)
async function setAssistant(on) {
  if (on && await formDialog({ title: "Turn on the PC assistant?", ok: "Turn on", text:
    `Press ${state.settings.assistant_keys} in any app to ask it something or have it do something on this PC.\n\n` +
    "• It opens apps, clicks and types when you ask, without asking again for ordinary steps.\n" +
    "• It always asks before buttons like Delete, Send, Buy or Install, and before sending messages.\n" +
    "• It sees the names of your files. It reads what is inside only in folders you add.\n" +
    "• Press Esc at any time, in any app, to stop it.\n\n" +
    "It's a small model and makes mistakes, and text on a web page can try to mislead it. Keep an eye on it. The big model loads again to make room." }) === null) return;
  await saveSettings({ assistant: on }).catch(() => {});
  if (on && !state.settings.background_asked) await offerBackground();
}
/// Asked once: whether the assistant should always be there.
async function offerBackground() {
  if (onLinux || !state.settings.assistant || state.settings.background_asked) return;
  const name = state.settings.assistant_name || "Orbem";
  const yes = await formDialog({ title: `Keep ${name} ready all the time?`, ok: "Yes, always ready", text:
    "• Orbem starts with Windows, without opening its window.\n" +
    "• Closing the window leaves it running as an icon near the clock. Right-click that to mute it, pause it or quit.\n" +
    `• ${name} runs by itself. The big chat model loads only when you write in a chat.\n` +
    "• While a game fills the screen, Orbem gives the graphics memory back and stays quiet.\n" +
    (state.settings.assistant_wake ? `\nThe microphone then listens for “Hey ${name}” all day. What it hears is checked on this PC and thrown away.\n` : "") +
    "\nYou can change each of these in Settings → PC assistant." }) !== null;
  await saveSettings({ background_asked: true, ...(yes ? { keep_running: true, autostart: true, lazy_model: true, game_mode: true } : {}) }).catch(() => {});
  if (state.view === "settings") renderSettingsSection();
}
// ---- its email accounts
const MAIL = { "gmail.com": "gmail", "googlemail.com": "gmail", "proton.me": "proton", "protonmail.com": "proton", "protonmail.ch": "proton", "pm.me": "proton", "icloud.com": "app", "me.com": "app", "mac.com": "app",
  "yahoo.com": "app", "ymail.com": "app", "rocketmail.com": "app", "aol.com": "app", "gmx.com": "app", "gmx.net": "app", "fastmail.com": "app", "outlook.com": "outlook", "hotmail.com": "outlook", "live.com": "outlook", "msn.com": "outlook" };
const mailHelp = {
  gmail: `Google needs an app password, not your normal one. Turn on 2-Step Verification in your Google account, then <button class="link" data-help="gmail">create an app password</button> and paste its 16 letters here.`,
  proton: `Proton Mail is encrypted, so it needs Proton's own <button class="link" data-help="proton">Bridge app</button> on this PC, which comes with their paid plans. Add your account in Bridge, then paste the password that Bridge shows for it.`,
  app: "Create an app password in your account's security settings and paste it here.",
  outlook: "Microsoft doesn't let apps like this one in with a password any more, so Outlook and Hotmail can't be added yet.",
  "": "Your provider's help page lists its servers for IMAP and SMTP.",
};
function mailKind() { const a = $("#ml-address")?.value.trim().toLowerCase() || ""; return a.includes("@") && a.split("@")[1].includes(".") ? MAIL[a.split("@")[1]] ?? "" : null; }
function renderMailHelp() {
  const k = mailKind(), h = $("#ml-help"); if (!h) return;
  h.hidden = k === null; h.innerHTML = k === null ? "" : mailHelp[k];
  $("#ml-servers").hidden = k !== ""; $("#ml-password").hidden = $("#ml-add").hidden = k === "outlook";
}
async function addMail(btn) {
  const address = $("#ml-address").value.trim(), password = $("#ml-password").value, k = mailKind(), say = $("#ml-say");
  const v = (id) => $("#" + id).value.trim();
  btn.disabled = true; say.className = "muted"; say.textContent = "Signing in…";
  try {
    await invoke("mail_add", { address, password, servers: k === "" ? { address, imap_host: v("ml-imap"), imap_port: Number(v("ml-imap-port")) || 0, smtp_host: v("ml-smtp"), smtp_port: Number(v("ml-smtp-port")) || 0 } : null });
    state.settings = await invoke("get_settings");
    showNote(`${address} is connected.`); await renderSettingsSection();
  } catch (e) { say.className = "bad"; say.textContent = errText(e); btn.disabled = false; }
}
async function renderAssistantState(p) {
  const el = $("#as-state"); if (!el) return;
  const a = p || await invoke("assistant_status").catch(() => null); if (!a) return;
  const what = { off: "Off", loading: "Loading…", ready: `Ready ${a.note}${a.model ? `, ${a.model}` : ""}`, error: a.note, paused: a.note }[a.state] || "";
  el.innerHTML = `${esc(what)}${a.keys_note && a.on ? `<br>${esc(a.keys_note)}` : ""}${a.wake && a.wake_note && a.state === "ready" ? `<br>${esc(a.wake_note)}` : ""}${a.state === "ready" ? ` <button class="ghost sm" id="as-try">Open it</button>` : a.state === "paused" ? ` <button class="ghost sm" id="as-resume">Go on</button>` : ""}`;
}
async function setWake(on) {
  if (on) {
    const v = await invoke("voice_available").catch(() => ({}));
    if (!v.stt || !v.tts) return showNote("It needs the voice files first. Open Companions and choose Get voices.", true);
    // ask for the microphone here, where the question can be seen; the bar is hidden
    try { (await openMic(state.settings.microphone)).getTracks().forEach((t) => t.stop()); }
    catch (err) { return showNote(`Orbem can't use the microphone: ${errText(err)}`, true); }
  }
  await saveSettings({ assistant_wake: on }).catch(() => {});
}
// names are known once the microphone was allowed; "default" and "communications" are Windows' own choices
async function listMics() {
  const el = $("#as-mic"); if (!el) return;
  const all = (await navigator.mediaDevices.enumerateDevices().catch(() => [])).filter((d) => d.kind === "audioinput" && d.deviceId && d.label && !["default", "communications"].includes(d.deviceId));
  const now = state.settings.microphone || "";
  if (all.length) el.innerHTML = `<option value="">Windows' choice</option>` + all.map((d) => `<option value="${esc(d.deviceId)}"${d.deviceId === now ? " selected" : ""}>${esc(d.label)}</option>`).join("") +
    (now && !all.some((d) => d.deviceId === now) ? `<option value="${esc(now)}" selected>${esc(state.settings.microphone_name || "Chosen microphone")} (not connected)</option>` : "");
}
async function tryMic(btn) {
  const say = (t) => { const el = $("#as-heard"); if (el) el.textContent = t; };
  let stream; btn.disabled = true;
  try {
    stream = await openMic(state.settings.microphone); listMics();
    const name = stream.getAudioTracks()[0].label, ctx = new AudioContext({ sampleRate: 16000 }), src = ctx.createMediaStreamSource(stream), node = ctx.createScriptProcessor(1024, 1, 1), parts = [];
    node.onaudioprocess = (e) => parts.push(new Float32Array(e.inputBuffer.getChannelData(0)));
    src.connect(node); node.connect(ctx.destination);
    say(`Listening for 5 seconds with ${name}…`);
    await new Promise((r) => setTimeout(r, 5000));
    node.disconnect(); ctx.close();
    const loud = Math.max(0, ...parts.map((p) => Math.sqrt(p.reduce((a, x) => a + x * x, 0) / p.length)));
    say("One moment…");
    const t = (await invoke("transcribe", wav16(parts))).trim();
    say(loud < 0.008 ? `Almost no sound came from ${name}. Try another microphone.` : t ? `Understood: “${t}” (${name})` : `Nothing understood (${name}).`);
  } catch (err) { say(errText(err)); }
  stream?.getTracks().forEach((x) => x.stop()); btn.disabled = false;
}
async function hearAssistant() {
  const machine = state.settings.assistant_voice === "machine", ctx = new AudioContext();
  try {
    const url = await invoke("synthesize", { text: `I am ${state.settings.assistant_name}. I see everything on this PC. What do you need?`, speed: machine ? MACHINE.speed : 1, speaker: machine ? MACHINE.speaker : null });
    const buf = await ctx.decodeAudioData(Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (c) => c.charCodeAt(0)).buffer);
    const src = machine ? machineVoice(ctx, buf) : ctx.createBufferSource();
    if (!machine) { src.buffer = buf; src.connect(ctx.destination); }
    src.onended = () => setTimeout(() => ctx.close().catch(() => {}), 700); src.start();
  } catch (err) { ctx.close().catch(() => {}); showNote(errText(err), true); }
}
// a bigger job from the assistant: a new chat here, sent right away
async function takeOver({ task, kind }) {
  setPage(kind === "code" ? "code" : "chat");
  newChat(null);
  ui.input.value = task;
  autosize();
  if (!state.stream) await send();
}

async function setPcControl(on) {
  if (on && !agentModel()) return showNote("PC control works with llama.cpp models like Qwen and Gemma. Switch the model first.", true);
  if (on && await formDialog({ title: "Let Orbem use this PC?", ok: "Turn on", text:
    "Orbem can then open apps and websites, read what windows show, click, type and press keys, in any chat you ask.\n\n" +
    "• It asks once at the start of each task (not in Bypass mode).\n" +
    "• It always asks before buttons like Delete, Send, Buy or Install, and before sending messages.\n" +
    `• It can't use Orbem's own window, ${onLinux ? "password windows" : "Windows Security"} or password fields.\n` +
    "• Press Esc at any time, in any app, to stop it.\n\n" +
    "Local models make mistakes, and text on a web page can try to mislead them. Keep an eye on it, and don't leave private or banking windows open." }) === null) return;
  await saveSettings({ pc_control: on }).catch(() => {});
  renderPcBtn();
}
$("#pc-btn").addEventListener("click", () => setPcControl(!state.settings.pc_control));

async function setPermission(mode) {
  if (mode === "bypass") {
    const ok = await formDialog({ title: "Bypass permissions?", danger: true, ok: "Turn on Bypass",
      text: "The agent will run every command and edit without asking, including ones that can delete files or change your system. A small local model can make mistakes. Only use this in a folder you don't mind losing." });
    if (ok === null) return;
  }
  await saveSettings({ permission_mode: mode }).catch(() => {});
}
ui.permBtn.addEventListener("click", () => {
  if (!ui.menu.hidden && ui.menu._anchor === ui.permBtn) return hideMenu();
  const cur = state.settings.permission_mode || "manual";
  showMenu(ui.permBtn, [
    { header: agentModel() ? "Permission mode" : "Permission mode (agent tools need a llama.cpp model)" },
    ...PERMS.map(([v, l, d], i) => ({ label: l, desc: d, aside: String(i + 1), checked: v === cur, danger: v === "bypass", act: () => setPermission(v) })),
  ]);
});
document.addEventListener("keydown", (e) => {  // 1-5 pick a mode while the menu is open
  if (ui.menu.hidden || ui.menu._anchor !== ui.permBtn || !/^[1-5]$/.test(e.key)) return;
  e.preventDefault(); hideMenu(); setPermission(PERMS[Number(e.key) - 1][0]);
});

// ---- Enter key, dictation and voice mode
function renderEnterBtn() {
  const on = state.settings.send_with_enter !== false, b = $("#enter-btn");
  b.classList.toggle("on", on);
  b.title = on ? "Enter sends · Shift+Enter adds a line (click to switch)" : "Enter adds a line · Ctrl+Enter sends (click to switch)";
}
$("#enter-btn").addEventListener("click", () => saveSettings({ send_with_enter: state.settings.send_with_enter === false }).then(renderEnterBtn).catch(() => {}));
async function dictate() {
  ui.input.focus();
  try { await invoke("start_dictation"); } catch (e) { showNote(errText(e), true); }
}
$("#mic-btn").addEventListener("click", dictate);
state.voice = false /* replaced by live voice (ui/live.js) */;
function renderVoiceBtn() { $("#voice-btn").classList.toggle("on", state.voice); }
$("#voice-btn").addEventListener("click", () => startLive());   // live voice (ui/live.js)
// voice mode: read a finished reply aloud (no code), then listen again
function voiceReply(text) {
  if (!state.voice || !text) return;
  const said = text.replace(/```[\s\S]*?(```|$)/g, " (code) ").replace(/`([^`]*)`/g, "$1").replace(/[#*_>|]/g, " ").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1");
  const u = new SpeechSynthesisUtterance(said);
  applyVoice(u);
  u.onend = () => { if (state.voice) dictate(); };
  speechSynthesis.cancel(); speechSynthesis.speak(u);
}

// ---- context window: how full the conversation is (from the last reply) + size picker
function contextUsed() {
  const last = [...state.msgs].reverse().find((m) => isSummary(m) || (m.role === "assistant" && m.meta && m.meta.prompt_tokens != null));
  if (!last) return 0;
  if (isSummary(last)) return last.meta.context_after || 0;
  // The last prompt already includes previous steps. Helper tokens never enter this slot.
  return last.meta.prompt_tokens + (last.meta.last_output ?? last.meta.tokens ?? 0);
}

// ---- /compact and /autocompact: summarize a long chat so it keeps fitting in the context window
const isSummary = (m) => m && m.role === "system" && m.meta && m.meta.compact;
const compactPercent = () => state.settings.compact_percent ?? 60;
// ---- /image: SDXL-Turbo pictures (Qwen is paused meanwhile when the GPU has no room)
async function renderImages(body, paths) {
  const grid = document.createElement("div");
  grid.className = "img-grid";
  for (const p of paths) {
    const src = await invoke("image_data", { path: p }).catch(() => "");
    if (!src) continue;
    const fig = document.createElement("figure");
    fig.innerHTML = `<img src="${src}" alt=""><figcaption><button class="ghost sm" data-imgsave>${icon("export")} Save</button></figcaption>`;
    fig.querySelector("[data-imgsave]").addEventListener("click", () => invoke("reveal_path", { path: p }).catch((err) => showNote(errText(err), true)));
    grid.appendChild(fig);
  }
  body.appendChild(grid);
}
async function makeImage(text) {
  const m = /^\/image\s+([\s\S]*?)(?:\s+x([1-4]))?$/i.exec(text.trim());
  if (!m || !m[1].trim()) { showNote("Describe the picture after /image, e.g. /image a cozy cabin in the snow at night", true); return false; }
  if (!state.current) {
    const c = await invoke("create_conversation", { projectId: state.page === "code" ? state.currentProject : null, assistantId: state.currentAssistant || null, mode: state.page });
    state.current = c.id; state.msgs = []; rememberPlace(); ui.messages.innerHTML = "";
  }
  setHome(false);
  state.compacting = true; updateComposer();   // one thing at a time
  const card = document.createElement("div");
  card.className = "compact-mark working msg-enter";
  card.innerHTML = `<div class="cm-line"><span>${icon("palette")}<i class="img-status">Making your image…</i></span></div><div class="cm-sk"></div>`;
  ui.messages.appendChild(card); showSkeleton($(".cm-sk", card), { lines: 3 });
  ui.messages.scrollTop = ui.messages.scrollHeight;
  const conv = state.current;
  const say = (t) => { const s = $(".img-status", card); if (s) s.textContent = t; };
  const un = await listen("image-progress", (e) => {
    if (e.payload.conversation_id !== conv) return;
    const v = e.payload.ev;
    if (v.ev === "pausing") say("Pausing the chat model to free GPU memory…");
    if (v.ev === "loading") say("Loading the image model…");
    if (v.ev === "loaded") say("Drawing…");
    if (v.ev === "image") say(`Drawing… (${v.index + 1} done)`);
    if (v.ev === "reloading") say("Done: reloading the chat model…");
  });
  try {
    const r = await invoke("generate_image", { conversationId: conv, prompt: m[1].trim(), count: m[2] ? Number(m[2]) : 1 });
    stopSkeleton($(".cm-sk", card)); card.remove();
    if (state.current === conv) {
      state.msgs.push(r.user_message, r.assistant_message);
      ui.messages.appendChild(userEl(r.user_message));
      const a = await assistantEl(r.assistant_message); a.classList.add("msg-enter"); ui.messages.appendChild(a);
      markLast(); ui.messages.scrollTop = ui.messages.scrollHeight;
    }
    await loadConvs();
    return true;
  } catch (err) {
    stopSkeleton($(".cm-sk", card)); card.remove();
    showNote(`Could not make the image: ${errText(err)}`, true);
    return false;
  } finally { un(); state.compacting = false; updateComposer(); }
}

// ---- undo: put back every file a reply changed (Orbem kept the originals before each change)
async function undoReply(el, m) {
  if (state.stream) { showNote("Wait for the current reply to finish, then undo.", true); return; }
  let files = [];
  try { files = await invoke("checkpoint_files", { genId: m.meta.checkpoint }); } catch (err) { return showNote(errText(err), true); }
  const name = (p) => p.split(/[\\/]/).slice(-2).join("\\");
  const list = files.map((f) => `${f.existed ? "restore" : "delete"} ${name(f.path)}`).join("\n");
  const ok = await confirmDialog("Undo this reply's file changes?",
    `${files.length} file${files.length === 1 ? "" : "s"} will go back to how they were before this reply:\n\n${list}\n\nChanges made to these files after this reply are lost too. Commands the agent ran are not undone.`, "Undo changes");
  if (!ok) return;
  try {
    const done = await invoke("undo_checkpoint", { genId: m.meta.checkpoint, messageId: m.id });
    m.meta.undone = true; renderAssistantActions(el); markLast();
    showNote(`Undone: ${done.length} file${done.length === 1 ? "" : "s"} back to how they were before this reply.`);
  } catch (err) { showNote(`Could not undo: ${errText(err)}`, true); }
}

async function summaryEl(m) {
  const el = document.createElement("div");
  el.className = "compact-mark";
  const k = (n) => n ? `${(n / 1000).toFixed(1)}k` : "?";
  el.innerHTML = `<div class="cm-line"><span>${icon("brain")}Conversation compacted${m.meta.auto ? " automatically" : ""} · ${k(m.meta.context_before)} → ${k(m.meta.context_after)} tokens</span></div>
    <details class="cm-sum"><summary>What Orbem keeps from the ${m.meta.messages_replaced || "earlier"} earlier messages</summary><div class="cm-body body"></div></details>`;
  $(".cm-body", el).innerHTML = await invoke("render_markdown", { text: m.content });
  return el;
}
const BUILTIN_COMMANDS = () => [
  { slash: "compact", kind: "built-in", argument_hint: "[what to focus on]", description: "Summarize this chat so far to free up the context window; the work continues from the summary" },
  { slash: "image", kind: "built-in", argument_hint: "<description> [x2-x4]", description: "Make a picture with SDXL-Turbo on your GPU (the chat model pauses meanwhile if memory is tight)" },
  { slash: "research", kind: "built-in", argument_hint: "<question>", description: "Deep Research: plan, search and read many sources with helpers, then write a cited report (takes several minutes)" },
  { slash: "check", kind: "built-in", argument_hint: "[command|off]", description: "Orbem Code: run this command after every change to the project's files (tests, a build) and fix what fails, e.g. /check npm test" },
  { slash: "init", kind: "built-in", argument_hint: "", description: "Orbem Code: study this project and write an AGENTS.md that every chat in it reads" },
  { slash: "autocompact", kind: "built-in", argument_hint: "[on|off]", description: `Compact automatically when a chat is ${compactPercent()}% full (now ${state.settings.auto_compact === false ? "off" : "on"})` },
];
async function compactNow(focus, auto) {
  if (!state.current || !state.msgs.length) { showNote("Open a chat with some messages to compact it.", true); return false; }
  if (state.stream || state.compacting) { showNote("Wait for the current reply to finish, then compact.", true); return false; }
  state.compacting = true; updateComposer();
  const card = document.createElement("div");
  card.className = "compact-mark working msg-enter";
  card.innerHTML = `<div class="cm-line"><span>${icon("brain")}${auto ? "This chat is getting full: compacting it before your message…" : "Compacting this conversation…"}</span></div><div class="cm-sk"></div>`;
  ui.messages.appendChild(card);
  showSkeleton($(".cm-sk", card), { lines: 2 });
  ui.messages.scrollTop = ui.messages.scrollHeight;
  const conv = state.current;
  const status = document.createElement("div");
  status.className = "gen-progress";
  status.textContent = "Preparing context…";
  const cancel = document.createElement("button");
  cancel.className = "ghost sm";
  cancel.textContent = "Stop compaction";
  let stopped = false;
  cancel.onclick = async () => {
    stopped = true;
    cancel.disabled = true;
    status.textContent = "Stopping…";
    try { await invoke("stop_generation"); } catch (err) { showNote(errText(err), true); }
  };
  const controls = document.createElement("div");
  controls.className = "compact-controls";
  controls.append(status, cancel);
  card.appendChild(controls);
  let unlisten;
  try {
    unlisten = await listen("compact-progress", ({ payload: p }) => {
      if (p.conversation_id !== conv || stopped) return;
      status.textContent = p.total ? `Reading prompt · ${Math.min(100, Math.floor(p.processed / p.total * 100))}%`
        : `Writing summary · ${(p.tokens || 0).toLocaleString()} tokens`;
    });
    if (stopped) { stopSkeleton($(".cm-sk", card)); card.remove(); return null; }
    const m = await invoke("compact_conversation", { conversationId: conv, focus: focus || null, auto: !!auto });
    stopSkeleton($(".cm-sk", card));
    if (state.current === conv) { state.msgs.push(m); card.replaceWith(await summaryEl(m)); renderCtxMeter(); }
    else card.remove();
    return stopped ? null : true;
  } catch (err) {
    stopSkeleton($(".cm-sk", card)); card.remove();
    if (stopped) showNote("Compaction stopped. Your conversation is unchanged.");
    else showNote(`Could not compact: ${errText(err)}`, true);
    return stopped ? null : false;
  } finally { unlisten?.(); state.compacting = false; updateComposer(); }
}
async function setAutoCompact(arg) {
  const a = (arg || "").trim().toLowerCase();
  const on = a === "on" ? true : a === "off" ? false : state.settings.auto_compact === false;
  await saveSettings({ auto_compact: on });
  showNote(on ? `Auto-compact is on. Orbem summarizes the chat at ${compactPercent()}% before your next message.`
              : "Auto-compact is off. Use /compact when a chat gets long; otherwise the oldest messages are left out once it's full.");
}
// the context window in use: a GGUF model's own size, else Granite's setting
const fileName = (p) => (p || "").split(/[\\/]/).pop();   // Windows paths use \\ too
function ctxNow() {
  const st = state.settings, cur = currentModel();
  if (st.model_choice !== "gguf" || !cur) return st.context_tokens || 8192;
  const mine = (st.gguf_ctx_by_model || {})[fileName(cur.path)];
  return mine >= 2048 ? Math.min(mine, cur.ctx_max) : cur.ctx_default;
}
const fmtK = (n) => n >= 1048576 ? `${n / 1048576}M` : `${Math.round(n / 1024)}K`;
function renderCtxMeter() {
  const el = $("#ctx-meter");
  const total = ctxNow();
  const used = state.view === "chat" && state.current ? contextUsed() : 0;
  const pct = Math.min(100, Math.round((used / total) * 100));
  const color = pct > 85 ? "var(--bad)" : pct > 60 ? "var(--warn)" : "var(--ok)";
  el.innerHTML = `<span class="ctx-ring" style="--p:${pct};--c:${color}"></span>${used ? `${(used / 1000).toFixed(1)}k` : "0"} / ${fmtK(total)}`;
  // the rail's ring mirrors how full this chat's context window is
  const ring = $("#usage-ring");
  if (ring) { ring.style.setProperty("--p", pct); $("#usage-btn").title = `Usage · this chat uses ${pct}% of its context window`; }
  el.title = used
    ? `${used.toLocaleString()} of ${total.toLocaleString()} context tokens used (${pct}%). ${state.settings.auto_compact === false ? "When full, the oldest messages are left out." : `Orbem summarizes automatically at ${compactPercent()}%.`} Type /compact to summarize now.`
    : `Context window: ${total.toLocaleString()} tokens. Click to change.`;
}
function ctxMenu(anchor) {
  const st = state.settings, cur = currentModel();
  if (st.model_choice === "gguf" && cur && cur.ctx_max) {
    // The reply budget is separate from the context window.
    const sizes = [32768, 65536, 131072, 262144, 524288, 1048576].filter((v) => v <= cur.ctx_max);
    const now = ctxNow();
    return showMenu(anchor, [
      { header: `${cur.label} context window` },
      ...sizes.map((v) => ({
        icon: "brain", label: `${fmtK(v)} tokens`, checked: now === v,
        aside: v === 65536 ? "everyday" : v > cur.ctx_trained ? "stretched" : v >= 524288 ? "long chats" : "",
        tip: v > cur.ctx_trained ? `Past the ${fmtK(cur.ctx_trained)} the model was trained on: YaRN stretching, slightly weaker on short prompts.`
          : "Changing the window reloads the model. Larger windows use more memory. Set the reply budget in Model & effort.",
        act: () => saveSettings({ gguf_ctx_by_model: { ...(st.gguf_ctx_by_model || {}), [fileName(cur.path)]: v } }).then((r) => r && r.reloaded && showNote(`Reloading ${cur.label} with a ${fmtK(v)} context…`)),
      })),
    ]);
  }
  showMenu(anchor, [
    { header: "Context window (prompt + reply)" },
    ...CONTEXTS.map(([v, l]) => ({
      icon: "brain", label: `${l} tokens`, checked: st.context_tokens === v,
      desc: v > 16384 ? "Uses about 4 GB more GPU memory: may run out on 12 GB" : v === 8192 ? "Default" : "",
      act: () => saveSettings({ context_tokens: v, max_new_tokens: Math.min(st.max_new_tokens, v - 256) }),
    })),
    "sep", { icon: "gear", label: "Custom size…", act: () => openSettings("model") },
  ]);
}
$("#ctx-meter").addEventListener("click", () => ctxMenu($("#ctx-meter")));
async function switchModel(m) {
  if (m === currentModel()) return;
  const patch = { model_choice: m.choice };
  if (m.choice === "granite") patch.use_adapter = !!m.adapter;
  if (m.choice === "gguf") patch.gguf_path = m.path;
  if (m.choice === "diffusion") patch.diffusion_path = m.path;
  if (state.stream) {  // stop the reply that's being written, then switch
    await stop();
    for (let i = 0; i < 50 && state.stream; i++) await new Promise((r) => setTimeout(r, 100));
  }
  const r = await saveSettings(patch);
  if (r && r.reloaded) showNote(`Loading ${m.label}…`);
}
const switchAdapter = (on) => { const m = (state.models || []).find((x) => x.choice === "granite" && x.adapter === !!on); if (m) switchModel(m); };

// ---------------------------------------------------------------- settings (data)
async function saveSettings(patch) {
  const next = { ...state.settings, ...patch };
  try {
    const r = await invoke("save_settings", { settings: next });
    state.settings = next;
    applyAppearance();
    renderModelBtn();
    renderHomeControls();
    renderProfile();
    return r;
  } catch (e) { showNote(errText(e), true); throw e; }
}
function applyAppearance() {
  const s = state.settings;
  const theme = s.theme === "system" ? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : (s.theme || "dark");
  document.documentElement.dataset.theme = theme;
  document.documentElement.style.setProperty("--fs", (s.font_size || 14.5) + "px");
  // glass: Windows material behind the window + how much tint the panels get
  const backdrop = s.backdrop || "acrylic";
  document.documentElement.dataset.backdrop = backdrop;
  document.documentElement.style.setProperty("--tint", String(s.glass_tint ?? 0.45));
  if (applyAppearance.lastBackdrop !== backdrop) {
    applyAppearance.lastBackdrop = backdrop;
    invoke("set_backdrop", { kind: backdrop }).catch(() => {});
  }
}
matchMedia("(prefers-color-scheme: light)").addEventListener("change", applyAppearance);
function renderProfile() {
  const name = (state.settings.full_name || state.settings.call_me || "").trim();
  $("#profile-name").textContent = name || "You";
  $("#avatar").textContent = name ? name.split(/\s+/).map((w) => w[0]).slice(0, 2).join("").toUpperCase() : "?";
}

// ---------------------------------------------------------------- messages
function attChips(atts, removable) {
  return (atts || []).map((a, i) => a.image
    ? `<span class="att-chip photo" title="${esc(a.name)}"><img src="${esc(a.image)}" alt="${esc(a.name)}">${removable ? `<button data-rm="${i}" title="Remove">✕</button>` : ""}</span>`
    : `<span class="att-chip" title="${esc(a.name)}">${icon("file")}<span>${esc(a.name)}</span>
    <small>${a.text != null ? Math.max(1, Math.round(a.text.length / 1000)) + "k chars" : ""}</small>
    ${removable ? `<button data-rm="${i}" title="Remove">✕</button>` : ""}</span>`).join("");
}
function metaText(m) {
  const meta = m.meta || {};
  const bits = [];
  if (meta.tokens != null) bits.push(`${meta.tokens} tokens`);
  if (meta.tok_s != null) bits.push(`${meta.tok_s} tok/s`);
  if (meta.dropped_messages) bits.push(`${meta.dropped_messages} older messages left out`);
  const model = [meta.model && meta.model.split("/").pop(), meta.adapter].filter(Boolean).join(" + ");
  if (model) bits.push(model);
  let tag = "";
  if (meta.reason === "cancelled") tag = '<span class="tag stopped">stopped</span>';
  if (meta.reason === "length") tag = '<span class="tag stopped">hit max output</span>';
  if (meta.reason === "budget") tag = '<span class="tag stopped">wrapped up at limit</span>';
  if (meta.reason === "loop") tag = '<span class="tag stopped">stopped: going in circles</span>';
  if (meta.compactions) bits.push(`${meta.compactions} compaction${meta.compactions === 1 ? "" : "s"}`);
  if (meta.continuations) bits.push(`${meta.continuations} automatic continuation${meta.continuations === 1 ? "" : "s"}`);
  if (meta.reason === "error") tag = `<span class="tag error" title="${esc(meta.error || "")}">error</span>`;
  return tag + `<span class="meta">${esc(bits.join(" · "))}</span>`;
}

function userEl(m) {
  const el = document.createElement("div");
  el.className = "msg user";
  el.dataset.id = m.id;
  el._m = m;
  const atts = (m.meta && m.meta.attachments) || [];
  const ins = ((m.meta && m.meta.instructions) || []).filter((i) => !(m.meta.command && i.slash === m.meta.command));
  el.innerHTML = `${m.meta && m.meta.research ? `<span class="cmd-tag research-tag" title="Deep Research: searches and reads many sources, then writes a cited report">${icon("globe")} Deep research</span>` : ""}${m.meta && m.meta.command ? `<span class="cmd-tag" title="Expanded from the plugin's .md file">/${esc(m.meta.command)}</span>` : ""}
    ${atts.length || ins.length ? `<div class="att-chips">${itemChips(ins)}${attChips(atts)}</div>` : ""}
    ${m.content ? '<div class="bubble"></div>' : ""}
    <div class="msg-actions"><button class="act" data-a="copy" title="Copy">${icon("copy")}</button>
    <button class="act" data-a="edit" title="Edit">${icon("pencil")}</button></div>`;
  if (m.content) $(".bubble", el).textContent = m.content;
  return el;
}

function assistantShell() {
  const el = document.createElement("div");
  el.className = "msg assistant";
  el.innerHTML = `<details class="thought" hidden><summary>Thinking…</summary><div class="thought-body"></div></details>
    <div class="body"></div><div class="msg-actions"></div>`;
  return el;
}

// ---- agent replies: text with tool cards (files read/written, commands, helper agents) in between
const TOOL_LABEL = { list_files: ["Listed", "folder"], read_file: ["Read", "file"], search_files: ["Searched", "search"],
  write_file: ["Wrote", "file"], edit_file: ["Edited", "pencil"], run_command: ["Ran", "terminal"], spawn_subagent: ["Helper agent", "user"],
  canvas: ["Canvas", "pencil"], web_search: ["Searched the web", "globe"], read_page: ["Read", "globe"], remember: ["Saved to memory", "brain"],
  brain_search: ["Looked in your notes", "brain"], brain_read: ["Read your note", "brain"], brain_add: ["Noted down", "brain"],
  find_files: ["Found files", "search"], check_command: ["Checked on", "terminal"], ask_user: ["Asked you", "info"], user_note: ["Read your message", "user"], run_check: ["Your check", "checkSquare"],
  pc_windows: ["Listed open windows", "cpu"], pc_open: ["Opened", "cpu"], pc_look: ["Looked at", "search"], pc_click: ["Clicked", "cpu"],
  pc_type: ["Typed", "keyboard"], pc_keys: ["Pressed", "keyboard"], pc_scroll: ["Scrolled", "cpu"] };
function toolSummary(t) {
  const a = t.args || {};
  if (t.name === "run_command" || t.name === "run_check") return a.command;
  if (t.name === "brain_search") return a.query;
  if (t.name === "brain_read") return a.note;
  if (t.name === "brain_add") return a.text;
  if (t.name === "find_files") return a.pattern;
  if (t.name === "check_command") return `background command ${a.id || ""}`;
  if (t.name === "ask_user") return a.question;
  if (t.name === "user_note") return "";
  if (/^pc_/.test(t.name || "")) {
    const win = /Window: "(.*?)" \(/.exec(t.result || ""), hit = /^Clicked "(.*?)"\./.exec(t.result || "");
    return { pc_windows: "", pc_open: a.target, pc_look: win ? win[1] : "the window", pc_click: hit ? hit[1] : a.element ? `item ${a.element}` : `${a.x}, ${a.y}`,
      pc_type: a.text, pc_keys: a.keys, pc_scroll: a.direction }[t.name] || "";
  }
  if (t.name === "spawn_subagent") return a.task;
  if (t.name === "web_search") return `"${a.query || ""}"`;
  if (t.name === "remember") return a.fact || "";
  if (t.name === "canvas") return a.title || "";
  if (/^mcp__/.test(t.name || "")) return JSON.stringify(a).slice(0, 140);
  if (t.name === "read_page") { try { const u = new URL(a.url); return u.hostname.replace(/^www\./, "") + u.pathname.replace(/\/$/, ""); } catch { return a.url || ""; } }
  if (t.name === "search_files") return `"${a.text || ""}"${a.path ? ` in ${a.path}` : ""}`;
  return a.path || ".";
}
function inactiveToolLabel(t) {
  if (t.status === "unchanged") return "Unchanged";
  if (t.status === "skipped" || t.status === "denied") return "Skipped " + (t.name || "tool").replaceAll("_", " ");
  return "";
}
// the model's task list: one card, always its newest state
function taskCard(t, all) {
  const newest = [...(all || [])].reverse().find((c) => c.name === "update_tasks" && c.status === "done");
  if (newest !== t) return "";
  const list = (Array.isArray(t.args?.tasks) ? t.args.tasks : []).map((x) => typeof x === "string" ? { task: x } : x || {});
  const st = (x) => /^(done|complete|finish)/i.test(x.status || "") ? "done" : /progress|doing|active|current/i.test(x.status || "") ? "now" : "open";
  const done = list.filter((x) => st(x) === "done").length;
  return `<div class="task-card" role="group" aria-label="Task list"><div class="task-head">${icon("checkSquare")}<b>Tasks</b><span>${done} of ${list.length} done</span></div><ul>` +
    list.map((x) => `<li class="t-${st(x)}"><i aria-hidden="true">${st(x) === "done" ? icon("check") : ""}</i><span>${esc(x.task || x.text || x.title || "")}</span></li>`).join("") + "</ul></div>";
}
// a question from the model: pick an answer or type one
function askCard(t) {
  const a = t.args || {};
  if (t.status !== "waiting") {
    const said = /^The user answered: ([\s\S]*)$/.exec(t.result || "");
    return `<div class="ask-card answered"><b>${esc(a.question || "")}</b><span>${said ? esc(said[1]) : /^Not asked/.test(t.result || "") ? "Not asked: persistence mode is on" : "Skipped"}</span></div>`;
  }
  const opts = (Array.isArray(a.options) ? a.options : []).slice(0, 6);
  return `<div class="ask-card" data-ask="${esc(t.id)}"><b>${esc(a.question || "")}</b>
    <div class="ask-opts">${opts.map((o) => `<button class="ghost sm" data-answer="${esc(o)}">${esc(o)}</button>`).join("")}</div>
    <div class="ask-own"><input class="input" placeholder="Or type your answer" aria-label="Your answer"><button class="primary sm" data-own>Answer</button><button class="ghost sm" data-skip>Let Orbem decide</button></div></div>`;
}
function toolCard(t, all) {
  if (t.name === "update_tasks") return taskCard(t, all);
  if (t.name === "ask_user") return askCard(t);
  if (t.name === "user_note") return `<div class="note-row"><div class="bubble" title="You wrote this while Orbem was working">${esc(t.args?.text || "")}</div></div>`;
  const mcpName = /^mcp__(.+?)__(.+)$/.exec(t.name || "");
  const [verb, ic] = TOOL_LABEL[t.name] || (mcpName ? [`${mcpName[1]} · ${mcpName[2].replace(/_/g, " ")}`, "plug"] : [t.name, "plug"]);
  const st = t.status || "running", a = t.args || {};
  const kids = (all || []).filter((c) => c.parent === t.id);
  const stText = { running: "running…", waiting: "needs your OK", done: "", error: "error", denied: "not run", skipped: "not run", unchanged: "" }[st] ?? st;
  const body = [
    t.name === "write_file" && a.content != null ? `<pre class="tool-io">${esc(String(a.content).slice(0, 6000))}</pre>` : "",
    t.name === "edit_file" ? `<pre class="tool-io diff">${esc(String(a.old_text || "").split("\n").map((l) => "- " + l).join("\n") + "\n" + String(a.new_text || "").split("\n").map((l) => "+ " + l).join("\n"))}</pre>` : "",
    kids.length ? `<div class="tool-kids">${kids.map((k) => toolCard(k, all)).join("")}</div>` : "",
    t.progress && st === "running" ? `<div class="tool-progress">${esc(t.progress)}</div>` : "",
    t.result ? `<pre class="tool-io">${esc(t.result)}</pre>` : "",
  ].join("");
  const open = st === "waiting" || (t.name === "spawn_subagent" && st === "running") || (t.name === "run_check" && st === "error");
  const job = /^Started background command (\w{6})/.exec(t.result || "");
  if (t.name === "canvas" && st === "done") {   // a canvas is a card you open, not a log entry
    return `<button class="canvas-card" data-canvas="${esc(a.title || "")}">${icon("pencil")}<span><b>${esc(a.title || "Canvas")}</b><small>${a.kind === "code" ? esc(a.language || "code") : "document"} · open in canvas</small></span></button>`;
  }
  return `<div class="tool-card st-${esc(st)}" data-call="${esc(t.id)}"><details${open ? " open" : ""}>
    <summary>${icon(ic)}<b>${esc(inactiveToolLabel(t) || verb)}</b><code>${esc(String(toolSummary(t) || "").slice(0, 160))}</code><span class="tool-st">${esc(stText)}</span></summary>${body}</details>
    ${st === "waiting" ? `<div class="tool-ask"><span>${t.ask ? esc(t.ask) : t.name === "run_command" ? "Run this command?" : mcpName ? "Allow this connector action?" : "Make this change?"}</span>
      <button class="primary sm" data-allow="${esc(t.id)}">Allow</button>${t.always ? `<button class="ghost sm" data-allow="${esc(t.id)}" data-always title="Don't ask again in this folder for: ${esc(t.always)}">Always allow</button>` : ""}<button class="ghost sm" data-deny="${esc(t.id)}">Deny</button></div>` : ""}
    ${job ? `<div class="tool-job" data-job="${job[1]}" hidden><span>Running in the background</span><button class="ghost sm" data-stopjob="${job[1]}">Stop</button></div>` : ""}</div>`;
}
// tools sit at UTF-16 offsets into the reply text (JavaScript strings are UTF-16 too)
async function renderAgentBody(body, text, tools, live = null) {
  // Completed cards and prose stay in place during text streaming. Rebuild
  // only on a tool event or when the chat was reopened on a new DOM node.
  const revision = live?.revision || 0;
  if (live?.tail?.parentNode === body && live.rendered === revision) {
    const tail = live.tail;
    tail.innerHTML = await invoke("render_markdown", { text: text.slice(live.tailOffset) });
    return tail;
  }
  const top = tools.filter((t) => !t.parent);
  const parts = [];
  const markdown = async (part) => {
    if (!live) return invoke("render_markdown", { text: part });
    live.prose ||= new Map();
    if (!live.prose.has(part)) live.prose.set(part, await invoke("render_markdown", { text: part }));
    return live.prose.get(part);
  };
  let pos = 0;
  for (const t of top) {
    const off = Math.min(Math.max(t.offset || 0, pos), text.length);
    if (off > pos) parts.push(await markdown(text.slice(pos, off)));
    parts.push(toolCard(t, tools));
    pos = off;
  }
  if (live) {
    const rest = pos < text.length ? await invoke("render_markdown", { text: text.slice(pos) }) : "";   // before clearing: no jump
    const open = [...body.querySelectorAll(".tool-card > details[open]")].map(d => d.parentNode.dataset.call);
    const typed = $(".ask-card[data-ask] input", body), draft = typed && { v: typed.value, focus: document.activeElement === typed };
    body.innerHTML = parts.join("");
    const again = draft && $(".ask-card[data-ask] input", body);
    if (again) { again.value = draft.v; if (draft.focus) again.focus(); }
    refreshJobs();
    for (const card of body.querySelectorAll(".tool-card")) {
      if (open.includes(card.dataset.call)) $("details", card).open = true;
    }
    live.rendered = revision;
    live.tailOffset = pos;
    live.tail = document.createElement("div");
    live.tail.innerHTML = rest;
    body.appendChild(live.tail);
    return live.tail;
  }
  if (pos < text.length) parts.push(await invoke("render_markdown", { text: text.slice(pos) }));
  body.innerHTML = parts.join("");
}
ui.messages.addEventListener("click", async (e) => {
  const ask = e.target.closest(".ask-card[data-ask]");
  if (ask) {
    const b = e.target.closest("button");
    if (!b) return;
    const own = $("input", ask).value.trim();
    if ("own" in b.dataset && !own) return $("input", ask).focus();
    return answerQuestion(ask, "skip" in b.dataset ? "" : "own" in b.dataset ? own : b.dataset.answer);
  }
  const sj = e.target.closest("[data-stopjob]");
  if (sj) {
    sj.disabled = true;
    await invoke("stop_job", { id: sj.dataset.stopjob }).catch((err) => showNote(errText(err), true));
    return refreshJobs();
  }
  const b = e.target.closest("[data-allow],[data-deny]");
  if (!b) return;
  const id = b.dataset.allow || b.dataset.deny, always = "always" in b.dataset;
  b.closest(".tool-ask").innerHTML = "<span>…</span>";
  await invoke("agent_decide", { callId: id, allow: !!b.dataset.allow, always }).catch((err) => showNote(errText(err), true));
});
ui.messages.addEventListener("keydown", (e) => {
  const ask = e.target.closest(".ask-card[data-ask]");
  if (ask && e.key === "Enter" && e.target.matches("input") && !e.isComposing && e.target.value.trim()) { e.preventDefault(); answerQuestion(ask, e.target.value.trim()); }
});
async function answerQuestion(card, text) {
  card.querySelectorAll("button, input").forEach((x) => (x.disabled = true));
  await invoke("agent_decide", { callId: card.dataset.ask, allow: false, text }).catch((err) => showNote(errText(err), true));
}
// Stop buttons only show for background commands that still run
async function refreshJobs() {
  const cards = [...ui.messages.querySelectorAll("[data-job]")];
  if (!cards.length) return;
  const live = await invoke("running_jobs").catch(() => []);
  cards.forEach((c) => (c.hidden = !live.includes(c.dataset.job)));
}
// a web page the agent wrote: show it in the live preview
async function previewAgentFile(convId, path) {
  try {
    if (site.convId !== convId || !site.folder) {
      const info = await invoke("site_open", { conversationId: convId, hint: "" });
      Object.assign(site, info, { convId, written: {}, shownKey: null });
    }
    browserGo(site.url + (/^index\.html?$/i.test(path) ? "" : path.replace(/^\.?[\\/]/, "").replace(/\\/g, "/")));
    renderSiteChip(true);
  } catch (err) { showNote(errText(err), true); }
}

async function assistantEl(m) {
  const el = assistantShell();
  el.dataset.id = m.id;
  el._m = m;
  const reasoning = m.meta && m.meta.reasoning;
  if (reasoning) {
    const t = $(".thought", el);
    t.hidden = false;
    $("summary", t).textContent = "Thought process";
    $(".thought-body", t).textContent = reasoning;
  }
  if (m.meta && Array.isArray(m.meta.tools) && m.meta.tools.length) await renderAgentBody($(".body", el), m.content || "", m.meta.tools);
  else $(".body", el).innerHTML = m.content ? await invoke("render_markdown", { text: m.content }) : "";
  if (m.meta && Array.isArray(m.meta.images) && m.meta.images.length) await renderImages($(".body", el), m.meta.images);
  addRunButtons(el);
  renderAssistantActions(el);
  return el;
}

// shell code blocks get a Run button that opens the terminal (you confirm before anything runs)
const SHELL_LANGS = ["powershell", "ps1", "pwsh", "ps", "cmd", "bat", "shell", "sh", "bash", "console", "terminal"];
function addRunButtons(el) {
  el.querySelectorAll(".codeblock").forEach((cb) => {
    const lang = ($(".lang", cb)?.textContent || "").trim().toLowerCase();
    if (!SHELL_LANGS.includes(lang) || $(".run-code", cb)) return;
    const b = document.createElement("button");
    b.className = "run-code"; b.type = "button"; b.textContent = "▶ Run in terminal";
    $(".code-head", cb).insertBefore(b, $(".copy-code", cb));
  });
}

function canContinue(meta) {
  if (!meta || meta.undone) return false;
  if (["length", "budget", "loop"].includes(meta.reason)) return true;
  // Replies saved by v0.2.0 before the loop guard could recover.
  return meta.reason === "error" && /^blocked a third identical .+ call in the last eight calls$/.test(meta.error || "");
}

function renderAssistantActions(el) {
  const m = el._m;
  const fb = m.feedback || 0;
  $(".msg-actions", el).innerHTML = `
    <button class="act" data-a="copy" title="Copy">${icon("copy")}</button>
    <button class="act${fb === 1 ? " on" : ""}" data-a="up" title="Good response">${icon("thumbUp")}</button>
    <button class="act${fb === -1 ? " on" : ""}" data-a="down" title="Bad response">${icon("thumbDown")}</button>
    <button class="act${state.speakingId === m.id ? " on" : ""}" data-a="speak" title="Read aloud">${icon("speaker")}</button>
    <button class="act regen-act" data-a="regen" title="Regenerate">${icon("regen")}</button>
    <button class="act" data-a="branch" title="Branch: continue from here in a new chat">${icon("branch")}</button>
    ${canContinue(m.meta) ? '<button class="act continue-act" data-a="continue" title="Keep completed work and resume in a new turn">Continue</button>' : ""}
    ${m.meta && m.meta.checkpoint ? (m.meta.undone
      ? `<span class="undo-done" title="This reply's file changes were undone">${icon("regen")} Changes undone</span>`
      : `<button class="act undo-act" data-a="undo" title="Undo this reply's file changes">${icon("regen")}<span>Undo changes</span></button>`) : ""}
    ${state.settings.live_preview && siteFiles(m.content, false).length ? `<button class="act" data-a="site" title="Show this website (saves its files to the project folder)">${icon("globe")}</button>` : ""}
    ${metaText(m)}`;
}

async function renderMessages() {
  ui.messages.innerHTML = "";
  const streaming = state.stream && state.stream.convId === state.current;
  if (!state.msgs.length && !streaming) { setHome(true); renderHomeControls(); updateComposer(); return; }
  setHome(false);
  const frag = document.createDocumentFragment();
  for (const m of state.msgs) frag.appendChild(isSummary(m) ? await summaryEl(m) : m.role === "user" ? userEl(m) : await assistantEl(m));
  ui.messages.appendChild(frag);
  animateIn(ui.messages, "view-in");
  if (streaming) { state.stream.el = assistantShell(); ui.messages.appendChild(state.stream.el); renderStream(true); }
  markLast();
  updateComposer();
  renderCtxMeter();
  refreshJobs();
}

// Only the last reply can be regenerated; a trailing user message with no reply gets a retry button.
function markLast() {
  ui.messages.querySelectorAll(".msg").forEach((x) => x.classList.remove("last"));
  ui.messages.querySelectorAll(".retry-row").forEach((x) => x.remove());
  ui.messages.querySelectorAll(".regen-act").forEach((b) => (b.hidden = true));
  if (state.stream && state.stream.convId === state.current) return;
  const all = ui.messages.querySelectorAll(".msg");
  const last = all[all.length - 1];
  if (!last) return;
  last.classList.add("last");
  if (last.classList.contains("assistant")) { const b = $(".regen-act", last); if (b) b.hidden = false; }
  else last.insertAdjacentHTML("beforeend", `<div class="msg-actions keep retry-row"><button class="act" data-a="regen" title="Retry">${icon("regen")}</button><span class="meta">No reply. Retry</span></div>`);
}

ui.messages.addEventListener("click", async (e) => {
  const a = e.target.closest("a");
  if (a) { e.preventDefault(); showNote(`Links aren't opened from chats: ${a.getAttribute("href")}`); return; }
  const cvc = e.target.closest(".canvas-card");
  if (cvc) return openCanvas(cvc.dataset.canvas);
  const cc = e.target.closest(".copy-code");
  if (cc) return copyText(cc.closest(".codeblock").querySelector("code").innerText, cc);
  const rc = e.target.closest(".run-code");
  if (rc) return runCodeBlock(rc.closest(".codeblock").querySelector("code").innerText);
  const btn = e.target.closest(".act");
  if (!btn) return;
  const el = btn.closest(".msg");
  const m = el._m;
  switch (btn.dataset.a) {
    case "copy": return copyText(m.content, btn);
    case "edit": return startEdit(el);
    case "regen": return regenerate();
    case "branch": {
      btn.disabled = true;
      try {
        const r = await invoke("branch_conversation", { conversationId: state.current, messageId: m.id });
        await loadConvs();
        await openConversation(r.conversation.id);
        showNote(r.note || "This is a new chat that continues from here. The original stays as it was.");
      } catch (err) { showNote(errText(err), true); btn.disabled = false; }
      return;
    }
    case "continue": {
      if (state.stream || state.compacting || state.msgs.at(-1)?.id !== m.id) return;
      if (ui.input.value.trim() || state.attachments.length || state.items.length) {
        showNote("Send or clear your draft before continuing.", true);
        return;
      }
      ui.input.value = "Continue the unfinished task from the last confirmed result. Check the current state before making changes. Avoid repeating completed work.";
      autosize();
      return send();
    }
    case "undo": return undoReply(el, m);
    case "up": case "down": {
      const v = btn.dataset.a === "up" ? 1 : -1;
      const next = m.feedback === v ? 0 : v;
      try { await invoke("set_feedback", { messageId: m.id, value: next }); m.feedback = next; renderAssistantActions(el); markLast(); }
      catch (err) { showNote(errText(err), true); }
      return;
    }
    case "speak": return speak(el);
    case "site": return showMessageSite(m);
  }
});

async function copyText(text, btn) {
  try { await navigator.clipboard.writeText(text); }
  catch {
    const t = document.createElement("textarea"); t.value = text; document.body.appendChild(t); t.select();
    document.execCommand("copy"); t.remove();
  }
  if (btn.classList.contains("act")) { const old = btn.innerHTML; btn.innerHTML = icon("check"); setTimeout(() => (btn.innerHTML = old), 1200); }
  else { const old = btn.textContent; btn.textContent = "Copied"; setTimeout(() => (btn.textContent = old), 1200); }
}

function applyVoice(u) {
  const v = speechSynthesis.getVoices().find((x) => x.name === state.settings.voice_name);
  if (v) u.voice = v;
  u.rate = state.settings.voice_rate || 1;
}

// a reply finished while you were in another window: flash the taskbar (+ optional chime)
function notifyDone(force) {
  const s = state.settings;
  if (!force && (s.notify_on_done === false || document.hasFocus())) return;
  invoke("request_attention").catch(() => {});
  if (s.notify_sound) {
    try {
      const ctx = new AudioContext();
      [660, 880].forEach((f, i) => {
        const o = ctx.createOscillator(), g = ctx.createGain();
        o.frequency.value = f; o.connect(g); g.connect(ctx.destination);
        const t0 = ctx.currentTime + i * 0.14;
        g.gain.setValueAtTime(0.0001, t0); g.gain.exponentialRampToValueAtTime(0.15, t0 + 0.02); g.gain.exponentialRampToValueAtTime(0.0001, t0 + 0.3);
        o.start(t0); o.stop(t0 + 0.32);
      });
    } catch {}
  }
}

// read aloud with the voices installed in Windows (offline)
function speak(el) {
  const m = el._m;
  speechSynthesis.cancel();
  if (state.speakingId === m.id) { state.speakingId = null; renderAssistantActions(el); markLast(); return; }
  const text = m.content.replace(/```[\s\S]*?(```|$)/g, " (code block) ").replace(/`([^`]*)`/g, "$1")
    .replace(/[#*_>|]/g, " ").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1");
  const u = new SpeechSynthesisUtterance(text);
  applyVoice(u);
  const reset = () => { if (state.speakingId === m.id) { state.speakingId = null; if (el.isConnected) { renderAssistantActions(el); markLast(); } } };
  u.onend = reset; u.onerror = reset;
  state.speakingId = m.id;
  renderAssistantActions(el); markLast();
  speechSynthesis.speak(u);
}

function startEdit(el) {
  if (state.stream) return showNote("Stop the current reply before editing.", true);
  const m = el._m;
  const bubble = $(".bubble", el) || el;
  const box = document.createElement("div");
  box.className = "edit-box";
  box.innerHTML = `<textarea></textarea><div class="row"><button class="ghost" data-e="cancel">Cancel</button><button class="primary" data-e="save">Send</button></div>`;
  $("textarea", box).value = m.content;
  $(".msg-actions", el).hidden = true;
  if ($(".bubble", el)) bubble.replaceWith(box); else el.appendChild(box);
  const ta = $("textarea", box);
  ta.focus(); ta.setSelectionRange(ta.value.length, ta.value.length);
  const cancel = () => openConversation(state.current);
  $('[data-e="cancel"]', box).onclick = cancel;
  const save = async () => {
    const content = ta.value.trim();
    if (!content) return;
    if (!(await modelReady())) return;
    try {
      const genId = await invoke("edit_message", { messageId: m.id, content });
      const idx = state.msgs.findIndex((x) => x.id === m.id);
      state.msgs = state.msgs.slice(0, idx + 1);
      state.msgs[idx] = { ...m, content };
      await renderMessages();
      startStream(genId, state.current);
    } catch (err) { showNote(errText(err), true); }
  };
  $('[data-e="save"]', box).onclick = save;
  ta.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); save(); } if (e.key === "Escape") cancel(); });
}

// ---------------------------------------------------------------- composer: attachments
const MAX_FILE_BYTES = 800 * 1024;
// a photo, shrunk so its longest side is at most 1568 px (what the image readers use), as a data: URL
function loadImage(f) {
  return new Promise((resolve, reject) => {
    // read it as a data: URL (the app's content policy allows images only from itself and data: URLs)
    const reader = new FileReader(), img = new Image();
    reader.onload = () => { img.src = reader.result; };
    reader.onerror = () => reject(new Error(`${f.name} couldn't be read`));
    img.onload = () => {
      const k = Math.min(1, 1568 / Math.max(img.width, img.height));
      const c = document.createElement("canvas");
      c.width = Math.round(img.width * k); c.height = Math.round(img.height * k);
      c.getContext("2d").drawImage(img, 0, 0, c.width, c.height);
      resolve(f.type === "image/png" && f.size < 1.5e6 && k === 1 ? c.toDataURL("image/png") : c.toDataURL("image/jpeg", 0.9));
    };
    img.onerror = () => reject(new Error(`${f.name} couldn't be read as an image`));
    reader.readAsDataURL(f);
  });
}
function warnIfBlind() {
  const cur = currentModel();
  if (cur && cur.vision) return;
  const seeing = (state.models || []).find((m) => m.vision && m.label.startsWith("Gemma")) || (state.models || []).find((m) => m.vision);
  showNote(`${cur ? cur.label : "This model"} can't see photos.` + (seeing ? ` ${seeing.label} can.` : ""), true,
    seeing ? { label: `Switch to ${seeing.label}`, act: () => switchModel(seeing) } : undefined);
}
const MAX_DOC_BYTES = 20e6, DOC_INDEX_CHARS = 60000;
async function addFiles(files) {
  for (const f of files) {
    if (state.attachments.length >= 10) { showNote("At most 10 files per message.", true); break; }
    if (f.type.startsWith("image/")) {
      if (state.attachments.filter((a) => a.image).length >= 4) { showNote("At most 4 photos per message.", true); continue; }
      if (f.size > 25e6) { showNote(`${f.name} is too large (max 25 MB).`, true); continue; }
      try { state.attachments.push({ name: f.name || "photo.jpg", text: "", image: await loadImage(f), size: f.size }); warnIfBlind(); }
      catch (err) { showNote(errText(err), true); }
      continue;
    }
    if (/\.pdf$/i.test(f.name) || f.type === "application/pdf") {
      if (f.size > 60e6) { showNote(`${f.name} is too large (max 60 MB).`, true); continue; }
      try {
        showNote(`Reading ${f.name}…`);
        const text = await invoke("extract_pdf", new Uint8Array(await f.arrayBuffer()));
        state.attachments.push({ name: f.name, text, size: f.size, pdf: true });
      } catch (err) { showNote(errText(err), true); }
      continue;
    }
    if (f.size > MAX_DOC_BYTES) { showNote(`${f.name} is too large (max 20 MB of text).`, true); continue; }
    const text = await f.text();
    if (text.includes("\u0000")) { showNote(`${f.name} looks like a binary file. Only text and code files can be attached.`, true); continue; }
    state.attachments.push({ name: f.name, text, size: f.size });
  }
  renderAttachments();
}
function itemChips(items, removable) {
  return (items || []).map((it, i) => `<span class="att-chip item" title="${esc(it.kind)}: /${esc(it.slash)}">${icon(it.kind === "agent" ? "user" : "plug")}<span>${esc(it.slash)}</span>
    <small>${esc(it.kind)}</small>${removable ? `<button data-rmi="${i}" title="Remove">✕</button>` : ""}</span>`).join("");
}
function renderAttachments() {
  ui.attList.hidden = !state.attachments.length && !state.items.length;
  ui.attList.innerHTML = itemChips(state.items, true) + attChips(state.attachments, true);
}
ui.attList.addEventListener("click", (e) => {
  const b = e.target.closest("[data-rm]");
  if (b) { state.attachments.splice(Number(b.dataset.rm), 1); renderAttachments(); }
  const bi = e.target.closest("[data-rmi]");
  if (bi) { state.items.splice(Number(bi.dataset.rmi), 1); renderAttachments(); }
});
// paste a screenshot or photo straight into the message box
ui.input.addEventListener("paste", (e) => {
  const imgs = [...(e.clipboardData?.files || [])].filter((f) => f.type.startsWith("image/"));
  if (imgs.length) { e.preventDefault(); addFiles(imgs); }
});
$("#file-input").addEventListener("change", async (e) => { await addFiles([...e.target.files]); e.target.value = ""; ui.input.focus(); });
$("#plus-btn").addEventListener("click", () => showMenu($("#plus-btn"), [
  { icon: "attach", label: "Attach files or photos", desc: "Code and text files, or photos for models that can see", act: () => $("#file-input").click() },
  { icon: "plug", label: "Use a plugin skill, agent or command", desc: `${enabledItems().length} available from enabled plugins`, act: () => { ui.input.value = "/"; ui.input.focus(); updateSlash(); } },
  { icon: "globe", label: "Add the open web page", desc: "Attach the browser's current page as text", act: () => addPageToChat() },
  { icon: "terminal", label: "Add the last terminal output", act: () => termToChat() },
  { icon: "code", label: "Insert code block", act: () => insertAtCursor("```\n\n```", 4) },
]));
const drop = $("#drop-zone");
drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("drag"); });
drop.addEventListener("dragleave", () => drop.classList.remove("drag"));
drop.addEventListener("drop", (e) => { e.preventDefault(); drop.classList.remove("drag"); addFiles([...e.dataTransfer.files]); });

function insertAtCursor(text, caretOffset) {
  const el = ui.input, s = el.selectionStart, e = el.selectionEnd;
  el.value = el.value.slice(0, s) + text + el.value.slice(e);
  const pos = s + (caretOffset ?? text.length);
  el.focus(); el.setSelectionRange(pos, pos); autosize();
}
function autosize() { ui.input.style.height = "auto"; ui.input.style.height = Math.min(ui.input.scrollHeight, 260) + "px"; }

// ---------------------------------------------------------------- quote selected text from a message
const selQuote = $("#sel-quote");
let pendingQuote = "";
function selectionInMessages() {
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || !sel.rangeCount) return null;
  const text = sel.toString().trim();
  if (!text) return null;
  const node = sel.anchorNode;
  const host = node ? (node.nodeType === 1 ? node : node.parentElement) : null;
  if (!host || !host.closest || !host.closest("#messages")) return null;   // only within a message
  return { text, rect: sel.getRangeAt(0).getBoundingClientRect() };
}
function showSelQuote() {
  const s = selectionInMessages();
  if (!s || !s.rect.width) { hideSelQuote(); return; }
  pendingQuote = s.text;
  selQuote.hidden = false;
  const x = Math.min(Math.max(s.rect.left + s.rect.width / 2, 100), window.innerWidth - 100);
  selQuote.style.left = x + "px";
  selQuote.style.top = Math.max(s.rect.top - 6, 46) + "px";
}
function hideSelQuote() { selQuote.hidden = true; pendingQuote = ""; }
function toBlockquote(t) { return t.replace(/\s+$/, "").split("\n").map((l) => "> " + l).join("\n"); }
ui.messages.addEventListener("mouseup", () => setTimeout(showSelQuote, 0));
ui.messages.addEventListener("keyup", (e) => { if (e.shiftKey) setTimeout(showSelQuote, 0); });
document.addEventListener("selectionchange", () => {
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || !sel.toString().trim()) hideSelQuote();
});
document.addEventListener("scroll", hideSelQuote, true);
window.addEventListener("resize", hideSelQuote);
selQuote.addEventListener("mousedown", (e) => e.preventDefault());   // don't drop the selection
selQuote.addEventListener("click", (e) => {
  const b = e.target.closest("[data-sel]");
  const text = pendingQuote;
  if (!b || !text) return;
  if (b.dataset.sel === "copy") {
    navigator.clipboard.writeText(text).then(() => showNote("Copied."), () => {});
    hideSelQuote(); return;
  }
  if (b.dataset.sel === "add") {
    if (state.attachments.length >= 10) { showNote("At most 10 files per message.", true); return; }
    state.attachments.push({ name: "Quoted text", text });
    renderAttachments(); showNote("Quote added to your next message."); ui.input.focus();
    hideSelQuote(); return;
  }
  // quote: drop it into the composer as a Markdown blockquote
  if (document.activeElement !== ui.input) ui.input.setSelectionRange(ui.input.value.length, ui.input.value.length);
  let q = toBlockquote(text) + "\n\n";
  const before = ui.input.value.slice(0, ui.input.selectionStart);
  if (before && !before.endsWith("\n")) q = "\n" + q;
  insertAtCursor(q);
  window.getSelection()?.removeAllRanges();
  hideSelQuote();
});
// ---- slash menu: /plugin:command, /plugin:skill, /plugin:agent
const slashMenu = $("#slash-menu");
let slashSel = 0, slashMatches = [];
// ---- @file: attach a file from the chat's folder
const chatRef = () => ({ conversationId: state.current || null, projectId: state.current ? null : state.currentProject || null });
const atFiles = { key: "", list: [], at: 0 };
const atWord = () => /(?:^|\s)@([^\s@]*)$/.exec(ui.input.value.slice(0, ui.input.selectionStart));
async function updateAt() {
  const m = atWord();
  if (!m || !(state.current || state.currentProject)) return false;
  const key = `${state.current}|${state.currentProject}`;
  if (atFiles.key !== key || performance.now() - atFiles.at > 15000) {
    atFiles.list = await invoke("project_files", chatRef()).catch(() => []);
    atFiles.key = key; atFiles.at = performance.now();
    if (atWord()?.[1] !== m[1]) return true;   // typed on meanwhile: a newer call draws the menu
  }
  if (!atFiles.list.length) return false;
  const q = m[1].toLowerCase(), name = (p) => p.slice(p.lastIndexOf("/") + 1).toLowerCase();
  const rank = (p) => name(p).startsWith(q) ? 0 : name(p).includes(q) ? 1 : p.toLowerCase().includes(q) ? 2 : 9;
  slashMatches = atFiles.list.map((p) => [rank(p), p]).filter((x) => x[0] < 9).sort((a, b) => a[0] - b[0] || a[1].length - b[1].length)
    .slice(0, 40).map(([, p]) => ({ file: p }));
  if (!slashMatches.length) return false;
  slashSel = Math.min(slashSel, slashMatches.length - 1);
  slashMenu.innerHTML = slashMatches.map((i, k) => `<button data-k="${k}" class="${k === slashSel ? "sel" : ""}"><span class="sn">${esc(i.file)}</span><span class="sk">file</span></button>`).join("");
  slashMenu.hidden = false;
  return true;
}
async function pickFile(path) {
  slashMenu.hidden = true;
  const m = atWord();
  if (m) {
    const end = ui.input.selectionStart, start = end - m[1].length - 1;
    ui.input.setRangeText(path + " ", start, end, "end");
    autosize();
  }
  ui.input.focus();
  if (state.attachments.some((a) => a.name === path)) return;
  if (state.attachments.length >= 10) { showNote("At most 10 files per message.", true); return; }
  try {
    const text = await invoke("read_project_file", { ...chatRef(), path });
    state.attachments.push({ name: path, text });
    renderAttachments();
  } catch (err) { showNote(errText(err), true); }
}
function updateSlash() {
  const v = ui.input.value;
  const m = /^\/(\S*)$/.exec(v);
  if (!m) { slashMatches = []; slashMenu.hidden = true; updateAt(); return; }
  const q = m[1].toLowerCase();
  const all = [...BUILTIN_COMMANDS(), ...enabledItems()];
  slashMatches = all.filter((i) => i.slash.toLowerCase().includes(q) || i.description.toLowerCase().includes(q)).slice(0, 60);
  slashSel = Math.min(slashSel, Math.max(0, slashMatches.length - 1));
  slashMenu.innerHTML = slashMatches.length
    ? slashMatches.map((i, k) => `<button data-k="${k}" class="${k === slashSel ? "sel" : ""}"><span class="sn">/${esc(i.slash)}${i.argument_hint ? ` <span class="sd">${esc(i.argument_hint)}</span>` : ""}</span>
        <span class="sd">${esc(i.description)}</span><span class="sk">${i.kind}</span></button>`).join("")
    : `<div class="empty">${all.length ? "No matching plugin items." : "No plugins enabled. Turn some on in Settings → Plugins."}</div>`;
  slashMenu.hidden = false;
}
function pickSlash(k) {
  const it = slashMatches[k];
  if (!it) return;
  if (it.file) return pickFile(it.file);
  slashMenu.hidden = true;
  if (it.kind === "command" || it.kind === "built-in") {
    ui.input.value = `/${it.slash} `;
  } else {
    if (!state.items.some((x) => x.slash === it.slash)) state.items.push({ slash: it.slash, kind: it.kind, name: it.name });
    ui.input.value = "";
    renderAttachments();
    showNote(`${it.kind === "agent" ? "Agent" : "Skill"} /${it.slash} will be sent with your next message.`);
  }
  autosize(); ui.input.focus();
}
slashMenu.addEventListener("mousedown", (e) => { const b = e.target.closest("[data-k]"); if (b) { e.preventDefault(); pickSlash(Number(b.dataset.k)); } });
ui.input.addEventListener("input", () => { autosize(); slashSel = 0; updateSlash(); });
ui.input.addEventListener("blur", () => setTimeout(() => (slashMenu.hidden = true), 150));
ui.input.addEventListener("keydown", (e) => {
  if (!slashMenu.hidden && slashMatches.length) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      slashSel = (slashSel + (e.key === "ArrowDown" ? 1 : -1) + slashMatches.length) % slashMatches.length;
      slashMenu.querySelectorAll("[data-k]").forEach((b, i) => b.classList.toggle("sel", i === slashSel));
      slashMenu.querySelector(".sel")?.scrollIntoView({ block: "nearest" });
      return;
    }
    if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); pickSlash(slashSel); return; }
    if (e.key === "Escape") { e.preventDefault(); slashMenu.hidden = true; return; }
  }
  const enterSends = state.settings.send_with_enter !== false;
  if (e.key === "Enter" && !e.isComposing && (enterSends ? !e.shiftKey : e.ctrlKey)) { e.preventDefault(); if (state.stream) queueMessage(e.altKey); else send(); }
  if (e.key === "ArrowUp" && !ui.input.value && !state.stream) {          // edit your last message
    const lastUser = [...ui.messages.querySelectorAll(".msg.user")].pop();
    if (lastUser) { e.preventDefault(); startEdit(lastUser); }
  }
});
ui.send.addEventListener("click", () => (state.stream ? stop() : send()));

function updateComposer() {
  const busy = !!state.stream;
  ui.send.disabled = !!state.compacting;
  ui.send.classList.toggle("stop", busy);
  ui.send.title = busy ? "Stop (Esc)" : "Send (Enter)";
  if (state.view === "chat" && state.current) ui.input.placeholder = busy ? (state.settings.model_choice === "gguf" ? "Tell Orbem something while it works (Alt+Enter: after this reply)" : "Type your next message: Enter queues it until this reply is done") : "Reply to Orbem…";
}
$("#starters").addEventListener("click", (e) => {
  const b = e.target.closest("[data-starter]");
  if (!b) return;
  ui.input.value = b.dataset.starter; autosize();
  send();
});

// ---------------------------------------------------------------- send / stream / stop / regenerate
// ---- queue: messages typed during a reply are sent, in order, when it's done
state.queue = [];   // { convId, text, attachments, items, told? }: told = the running reply will read it at its next step
async function queueMessage(after) {
  const text = ui.input.value;
  if (!text.trim() && !state.attachments.length && !state.items.length) return;
  if (/^\/check(\s|$)/.test(text.trim())) return void send();   // needs no model: takes effect at once
  if (state.stream.convId !== state.current) { showNote("Orbem is still replying in another chat. Send this when it's done.", true); return; }
  const s = state.stream, q = { convId: state.current, text, attachments: state.attachments, items: state.items };
  ui.input.value = ""; state.attachments = []; state.items = [];
  autosize(); slashMenu.hidden = true; renderAttachments();
  const plain = !q.items.length && !q.attachments.some((a) => a.image || (a.text || "").length > DOC_INDEX_CHARS) && !text.trim().startsWith("/");
  if (!after && plain && state.settings.model_choice === "gguf") {
    // it asked you something: this is the answer
    const open = s.tools.filter((t) => t.status === "waiting" && !t.parent), ask = open.find((t) => t.name === "ask_user");
    if (ask && !q.attachments.length) { await invoke("agent_decide", { callId: ask.id, allow: false, text: text.trim() }).catch(() => {}); return; }
    const full = [text.trim(), ...q.attachments.map((a) => `Attached file \`${a.name}\`:\n\`\`\`\n${(a.text || "").trimEnd()}\n\`\`\``)].filter(Boolean).join("\n\n");
    const shown = [text.trim(), q.attachments.map((a) => a.name).join(", ")].filter(Boolean).join("\n");
    q.told = crypto.randomUUID(); q.gen = s.genId;
    state.queue.push(q); renderQueue();   // first: the reply can read it before this call returns
    const ok = await invoke("tell_agent", { genId: s.genId, id: q.told, shown, full }).catch(() => false);
    if (!ok) { q.told = null; renderQueue(); if (!state.stream) flushQueue(); return; }
    // an approval is open: your message goes first, and the model asks again if it still needs to
    for (const t of open) invoke("agent_decide", { callId: t.id, allow: false, later: true }).catch(() => {});
    return;
  }
  state.queue.push(q); renderQueue();
}
// back from the running reply before it was read; false when it was read already
const untell = async (q) => !q.told || !state.stream || state.stream.genId !== q.gen || await invoke("untell_agent", { genId: q.gen, id: q.told }).catch(() => false);
function renderQueue() {
  const box = $("#queue-list"), mine = state.queue.filter((q) => q.convId === state.current);
  box.hidden = !mine.length;
  box.innerHTML = mine.map((q) => `<div class="queued"><span class="q-tag">${q.told ? "Reading it at the next step" : "After this reply"}</span><span class="q-text">${esc(q.text.trim() || q.attachments.map((a) => a.name).join(", ") || "/" + q.items[0]?.slash)}</span>
    <button class="icon-btn mini" data-q="${state.queue.indexOf(q)}" title="Take back to edit" aria-label="Take back to edit">${icon("pencil")}</button>
    <button class="icon-btn mini" data-qx="${state.queue.indexOf(q)}" title="Remove" aria-label="Remove">${icon("x")}</button></div>`).join("");
}
$("#queue-list").addEventListener("click", async (e) => {
  const b = e.target.closest("[data-q],[data-qx]");
  if (!b) return;
  const q = state.queue[Number(b.dataset.q ?? b.dataset.qx)];
  if (!q || !(await untell(q)) || !state.queue.includes(q)) return renderQueue();
  state.queue.splice(state.queue.indexOf(q), 1);
  if (b.dataset.q !== undefined) unqueue([q]);
  renderQueue();
});
/// Back into the message box, in front of whatever is being typed there.
function unqueue(list) {
  if (!list.length) return;
  ui.input.value = [...list.map((q) => q.text), ui.input.value].filter((t) => t.trim()).join("\n\n");
  state.attachments = [...list.flatMap((q) => q.attachments), ...state.attachments].slice(0, 10);
  for (const i of list.flatMap((q) => q.items)) if (!state.items.some((x) => x.slash === i.slash)) state.items.push(i);
  autosize(); renderAttachments(); ui.input.focus();
}
function restoreQueue(convId) {
  const mine = state.queue.filter((q) => q.convId === convId);
  if (!mine.length || state.current !== convId) return;
  state.queue = state.queue.filter((q) => q.convId !== convId);
  unqueue(mine); renderQueue();
}
async function flushQueue() {
  if (state.stream || state.compacting || state.view !== "chat") return;
  const i = state.queue.findIndex((q) => q.convId === state.current);
  if (i < 0) return;
  const [q] = state.queue.splice(i, 1);
  renderQueue();
  if (!(await send(q))) { unqueue([q]); return; }
  if (!state.stream) flushQueue();   // a command like /check starts no reply: go on with the next message
}

const INIT_PROMPT = "Study this project and write an AGENTS.md file in its main folder for AI coding agents working here. Read the existing docs, " +
  "the build files and a few central source files first. Cover, in under 80 lines: what the project is; the main folders and what belongs where; the exact commands to " +
  "install, build, run and test it (only commands you found in the project or tried); and the code conventions that are really followed. " +
  "If AGENTS.md or CLAUDE.md exists already, improve it instead of starting over. Leave out anything you did not verify.";
async function setCheck(arg) {
  if (state.page !== "code") { showNote("/check works in Orbem Code.", true); return false; }
  const off = /^(off|none|stop)$/i.test(arg);
  try {
    const r = await invoke("project_check", { ...chatRef(), command: arg ? (off ? "" : arg) : null });
    showNote(r.command ? `After changing files in this folder, Orbem runs: ${r.command}` : arg ? "The check is off for this folder." : "No check is set for this folder. Example: /check npm test");
    return true;
  } catch (err) { showNote(errText(err), true); return false; }
}

/// Sends the message box, or a queued message `q` (what is being typed stays untouched). True when it was handled.
async function send(q) {
  const from = q || state;
  let text = q ? q.text : ui.input.value;
  const clearBox = () => { if (!q) { ui.input.value = ""; autosize(); slashMenu.hidden = true; } };
  if (!text.trim() && !from.attachments.length && !from.items.length) return false;
  if (state.compacting) return false;
  const chk = /^\/check(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (chk) { const ok = await setCheck((chk[1] || "").trim()); if (ok) clearBox(); return ok; }
  if (/^\/init$/.test(text.trim())) {
    if (state.page !== "code") { showNote("/init works in Orbem Code, in a project with a folder.", true); return false; }
    text = INIT_PROMPT;
  }
  const cmd = /^\/(compact|autocompact)(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (cmd) {
    clearBox();
    const back = () => { if (!q) ui.input.value = text; return false; };
    if (cmd[1] === "autocompact") { await setAutoCompact(cmd[2]); return true; }
    if (!(await modelReady())) return back();
    return (await compactNow(cmd[2], false)) ? true : back();
  }
  if (/^\/image\b/i.test(text.trim())) {
    clearBox();
    if (await makeImage(text)) return true;
    if (!q) ui.input.value = text;
    return false;
  }
  const research = /^\/research(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (research && !(research[1] || "").trim()) { showNote("Type your question after /research, for example: /research best budget 4K monitors in 2026", true); return false; }
  if (state.status.state !== "ready") {
    // it loads with the first message; what was typed stays in the box until then
    if (!(await modelReady())) return false;
    if (!q) { text = ui.input.value; if (!text.trim() && !from.attachments.length && !from.items.length) return false; }
    if (state.stream || state.compacting) return false;
  }
  if (state.current && state.settings.auto_compact !== false && state.settings.model_choice === "gguf"
      && contextUsed() >= compactPercent() / 100 * ctxNow()) {
    const chat = state.current;
    // Stop leaves the message in the composer. On summary failure keep the
    // normal history-fitting fallback so a bad summary cannot block a chat.
    if ((await compactNow("", true)) === null || state.current !== chat) return false;
  }
  try {
    if (!state.current) {
      const c = await invoke("create_conversation", { projectId: state.page === "code" ? state.currentProject : null, assistantId: state.currentAssistant || null, mode: state.page });
      state.current = c.id; state.msgs = [];
      rememberPlace();
      ui.messages.innerHTML = "";
    }
    const convId = state.current;
    // long documents (and big PDFs) are indexed for search instead of being pasted whole
    for (const a of from.attachments) {
      if (a.image || a.doc || (a.text || "").length <= DOC_INDEX_CHARS) continue;
      showNote(`Indexing ${a.name} for search (${Math.round(a.text.length / 1000)}k characters)…`);
      const d = await invoke("add_document", { conversationId: convId, name: a.name, text: a.text });
      a.doc = d.id;
      a.text = `[Document "${a.name}" (${d.chars.toLocaleString()} characters, ${d.chunks} parts) is attached${d.project ? " to this project" : ""}. ` +
        `It is too long to include whole: use search_documents to look things up in it.]`;
      showNote(`${a.name} is ready: Orbem searches it ${d.semantic ? "by meaning and keywords" : "by keywords (the document search model is missing)"}.`);
    }
    const attachments = from.attachments.map(({ name, text, image }) => ({ name, text: text || "", image }));
    const items = from.items.map((i) => i.slash);
    clearBox();
    if (!q) { state.attachments = []; state.items = []; renderAttachments(); }
    const r = await invoke("send_message", { conversationId: convId, content: research ? research[1].trim() : text, attachments, items, research: !!research });
    state.msgs.push(r.user_message);
    setHome(false);
    { const ue = userEl(r.user_message); ue.classList.add("msg-enter"); ui.messages.appendChild(ue); }
    if (r.gen_id) startStream(r.gen_id, convId);
    else { ui.messages.insertAdjacentHTML("beforeend", `<div class="inline-error">⚠ ${esc(r.error)}</div>`); markLast(); }
    await loadConvs();
    renderTopbar();
    ui.messages.scrollTop = ui.messages.scrollHeight;
    return true;
  } catch (err) { showNote(errText(err), true); return false; }
}

function progressLabel(p) {
  const parts = [];
  if (p?.total) parts.push(`${Math.min(100, Math.floor(100 * p.processed / p.total))}% of ${p.total.toLocaleString()} prompt tokens`);
  if (p?.budget) parts.push(`${p.tokens.toLocaleString()} / ${p.budget.toLocaleString()} output tokens`);
  if (p?.speed > 0 && p.speed < 10000) parts.push(`${p.speed.toFixed(1)} tok/s`);
  if (p?.calls) parts.push(`${p.calls} / ${p.limit} tools`);
  return parts.join(" · ");
}

function toolStatus(t) {
  if (!t) return "";
  const action = { read_file: "Reading", edit_file: "Editing", write_file: "Writing",
    run_command: "Running command", search_files: "Searching files", web_search: "Searching the web",
    list_files: "Listing files", read_page: "Reading page", spawn_subagent: "Running helper",
    find_files: "Finding files", check_command: "Checking a background command", run_check: "Running your check" };
  const target = ["read_file", "edit_file", "write_file", "list_files", "search_files", "read_page"].includes(t.name)
    ? String(toolSummary(t) || "").slice(0, 96) : "";
  const verb = t.status === "running" ? (action[t.name] || t.name.replaceAll("_", " "))
    : t.status === "error" ? "Failed" : inactiveToolLabel(t) || TOOL_LABEL[t.name]?.[0] || t.name;
  return [verb, target].filter(Boolean).join(" ");
}

function updateProgress(s) {
  if (!s.el || !s.started) return;
  let line = $(".gen-progress", s.el);
  if (!line) {
    line = document.createElement("div");
    line.className = "gen-progress task-progress";
    line.innerHTML = '<div class="task-phase"><strong></strong><span></span></div><div class="task-detail"></div><div class="task-stats"></div><div class="context-track" hidden><i></i></div><div class="task-context"></div>';
    $(".msg-actions", s.el).before(line);
  }
  const p = s.progress || {};
  const elapsed = Math.floor((performance.now() - s.started) / 1000);
  const tool = s.tools.at(-1);
  const running = tool?.status === "running" && p.phase === "Running tool";
  const waiting = /^Waiting for your/.test(p.phase || ""), now = running ? toolStatus(tool) : (p.phase || "Preparing context");
  const say = !waiting && p.note ? p.note : now;   // the model's own words, at most 10
  $(".task-phase strong", line).textContent = say;
  $(".task-phase span", line).textContent = `${Math.floor(elapsed / 60)}:${String(elapsed % 60).padStart(2, "0")}`;
  const info = say === now ? [] : [now];
  if (tool && !running && tool.status !== "waiting") info.push(`Last step · ${toolStatus(tool)}`);
  if (p.continuations) info.push(`Round ${p.continuations + 1}`);
  if (p.compactions) info.push(`Compacted ${p.compactions}×`);
  if (s.notice && performance.now() < s.noticeUntil) info.push(s.notice);
  $(".task-detail", line).textContent = info.join(" · ");
  $(".task-stats", line).textContent = progressLabel(p);
  const track = $(".context-track", line);
  track.hidden = !p.window;
  const pct = Math.min(100, 100 * (p.context || 0) / (p.window || 1));
  $("i", track).style.width = `${pct}%`;
  $(".task-context", line).textContent = p.window ? `Context ${(p.context || 0).toLocaleString()} / ${fmtK(p.window)} tokens · ${pct.toFixed(1)}%${p.completed ? ` · ${p.completed} successful calls` : ""}` : "";
}

// A short response or an immediate server error can beat the command's return.
let earlyFinish = null;
function startStream(genId, convId) {
  const hint = [...state.msgs].reverse().find((m) => m.role === "user")?.content || "";
  state.stream = { genId, convId, text: "", think: "", el: null, rendering: false, dirty: false, hint, hasSite: false, tools: [] };
  if (state.settings.live_preview) {
    invoke("site_exists", { conversationId: convId }).then((v) => { if (state.stream?.genId === genId) state.stream.hasSite = v; }).catch(() => {});
  }
  if (state.current === convId && state.view === "chat") {
    state.stream.el = assistantShell();
    state.stream.live = { births: [], spans: [] };
    const body0 = $(".body", state.stream.el);
    body0.innerHTML = "";
    liveDecorate(body0, state.stream.live);
    state.stream.el.classList.add("msg-enter");
    ui.messages.appendChild(state.stream.el);
  }
  if (state.settings.model_choice === "gguf") {
    const stream = state.stream;
    stream.started = performance.now();
    stream.clock = setInterval(() => updateProgress(stream), 1000);
    updateProgress(stream);
  }
  markLast(); updateComposer(); renderSidebar();
  if (earlyFinish?.genId === genId) earlyFinish.complete();
  earlyFinish = null;
  ui.messages.scrollTop = ui.messages.scrollHeight;
}

const nearBottom = () => ui.messages.scrollHeight - ui.messages.scrollTop - ui.messages.clientHeight < 140;
// ---- live decode while a reply streams (ascii-reveal's "decode" glyphs): every character the model
// writes, in prose, code blocks and thinking alike, arrives as a scrambled glyph and settles into the
// real character ~¼ s later; a shimmering glyph "ghost" waits where the next word will appear. Nothing
// is fixed in advance: the ghost follows the text, and its length is a live estimate of the next word
// (the model itself only decides a word when it writes it).
const LIVE = { ms: 260, fps: 30, reduce: matchMedia("(prefers-reduced-motion: reduce)").matches, raf: 0, last: 0 };
const liveGlyphs = () => (asciiCore && asciiCore.presets && asciiCore.presets.decode && asciiCore.presets.decode.scramble) || "ABCDEFGHJKLMNPQRSTUVWXYZ0123456789#%&*+=?/";
const GHOST_GLYPHS = "░▒▓█▓▒";
function liveTextNodes(root) {
  const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) => n.parentElement && n.parentElement.closest(".tool-card, .live-ghost, .code-head, button") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  });
  const out = [];
  while (w.nextNode()) out.push(w.currentNode);
  return out;
}
// how long the next word will probably be: the typical length of the last words written here
function nextWordGuess(text, inCode) {
  const words = (text.slice(-600).match(inCode ? /[A-Za-z0-9_]+|[^\sA-Za-z0-9_]/g : /[A-Za-z0-9'’-]+/g) || []).slice(-10);
  if (!words.length) return 5;
  const avg = words.reduce((a, w) => a + w.length, 0) / words.length;
  return Math.max(2, Math.min(12, Math.round(avg)));
}
// after every re-render of `root`: date new characters, wrap the still-decoding ones, place the ghost
function liveDecorate(root, st, showGhost = true) {
  const now = performance.now();
  const nodes = liveTextNodes(root);
  let total = 0;
  for (const n of nodes) total += n.data.length;
  if (total < st.births.length) st.births.length = total;          // markdown re-parsed: forget the tail
  for (let i = st.births.length; i < total; i++) st.births.push(now);
  st.spans = [];
  if (!LIVE.reduce) {
    let idx = 0;
    for (const n of nodes) {
      const start = idx, len = n.data.length;
      idx += len;
      if (!len || now - st.births[start + len - 1] >= LIVE.ms) continue;  // nothing new in this node
      let k = 0;
      while (k < len && now - st.births[start + k] >= LIVE.ms) k++;
      const fresh = k > 0 ? n.splitText(k) : n;
      const span = document.createElement("span");
      span.className = "live-dec";
      fresh.replaceWith(span);
      span._real = fresh.data; span._start = start + k;
      st.spans.push(span);
    }
  }
  root.querySelectorAll(".live-ghost").forEach((g) => g.remove());
  st.ghost = null;
  if (showGhost) {
    const ghost = document.createElement("span");
    ghost.className = "live-ghost";
    ghost.setAttribute("aria-hidden", "true");
    const after = st.spans.length ? st.spans[st.spans.length - 1] : nodes[nodes.length - 1];
    const inCode = !!(after && after.parentElement && after.parentElement.closest("pre, code"));
    ghost._n = nextWordGuess(root.textContent || "", inCode);
    if (after && after.parentNode) after.after(ghost); else root.appendChild(ghost);
    st.ghost = ghost;
  }
  liveTick(st, now);
  if (!LIVE.raf) LIVE.raf = requestAnimationFrame(liveLoop);
}
function liveTick(st, now) {
  const glyphs = liveGlyphs(), frame = Math.floor(now / 70);
  for (const span of st.spans) {
    if (!span.isConnected) continue;
    let out = "", busy = false;
    for (let k = 0; k < span._real.length; k++) {
      const ch = span._real[k], age = now - st.births[span._start + k];
      if (age >= LIVE.ms || /\s/.test(ch)) { out += ch; continue; }
      busy = true;
      out += glyphs[(span._start + k * 7 + frame) % glyphs.length];
    }
    if (span.textContent !== out) span.textContent = out;
    if (!busy) span.classList.add("done");
  }
  const g = st.ghost;
  if (g && g.isConnected) {
    let out = "";
    for (let k = 0; k < g._n; k++) out += GHOST_GLYPHS[(k + frame) % GHOST_GLYPHS.length];
    if (g.textContent !== out) g.textContent = out;
  }
}
function liveLoop(t) {
  LIVE.raf = 0;
  const s = state.stream;
  if (!s) return;
  if (t - LIVE.last >= 1000 / LIVE.fps) {
    LIVE.last = t;
    if (s.live) liveTick(s.live, t);
    if (s.liveThink) liveTick(s.liveThink, t);
  }
  LIVE.raf = requestAnimationFrame(liveLoop);
}

async function renderStream(force) {
  const s = state.stream;
  if (!s || !s.el) return;
  if (s.think) {
    const t = $(".thought", s.el);
    if (t.hidden) { t.hidden = false; t.open = true; }
    const tb = $(".thought-body", t);
    tb.textContent = s.think;
    s.liveThink ||= { births: [], spans: [] };
    liveDecorate(tb, s.liveThink, !s.text);
    if (!s.text) {  // only thinking so far: the ghost belongs in the thinking, not the empty answer
      $(".body", s.el).querySelectorAll(".live-ghost").forEach((g) => g.remove());
      if (s.live) s.live.ghost = null;
    }
    $("summary", t).textContent = s.text ? "Thought process" : "Thinking…";
  }
  if (s.rendering) { s.dirty = true; return; }
  s.rendering = true;
  do {
    s.dirty = false;
    if (!s.text && !(s.tools && s.tools.length) && !force) break;
    const stick = nearBottom();
    const body = $(".body", s.el);
    s.live ||= { births: [], spans: [] };
    let active = body;
    if (s.tools && s.tools.length) {
      active = await renderAgentBody(body, s.text, s.tools, s);
      if (state.stream !== s || !s.el) break;
    } else if (s.text) {
      const html = await invoke("render_markdown", { text: s.text });
      if (state.stream !== s || !s.el) break;
      body.innerHTML = html;
    } else {
      body.innerHTML = "";
    }
    liveDecorate(active, s.live, !(s.think && !s.text));
    if (stick) ui.messages.scrollTop = ui.messages.scrollHeight;
    await new Promise((r) => setTimeout(r, 40));
  } while (s.dirty);
  s.rendering = false;
}

async function stop() {
  if (!state.stream) return;
  ui.send.disabled = true;
  try { await invoke("stop_generation"); } catch (err) { showNote(errText(err), true); }
}

async function regenerate() {
  if (state.stream || !state.current || !(await modelReady())) return;
  try {
    const convId = state.current;
    const genId = await invoke("regenerate", { conversationId: convId });
    const last = [...ui.messages.querySelectorAll(".msg")].pop();
    if (last && last.classList.contains("assistant")) { last.remove(); state.msgs.pop(); }
    ui.messages.querySelectorAll(".inline-error").forEach((x) => x.remove());
    startStream(genId, convId);
  } catch (err) { showNote(errText(err), true); }
}

// ---------------------------------------------------------------- search (Ctrl+K)
const searchDlg = $("#search-dlg"), searchInput = $("#search-input"), searchResults = $("#search-results");
let searchTimer, searchSel = 0;
function openSearch() {
  searchInput.value = "";
  renderSearchHits(state.convs.slice(0, 30).map((c) => ({ conversation_id: c.id, title: c.title, snippet: "", updated_at: c.updated_at })), "");
  searchDlg.showModal();
  searchInput.focus();
}
function renderSearchHits(hits, q) {
  searchSel = 0;
  const hl = (s) => { const e = esc(s); if (!q) return e; const re = new RegExp(q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "ig"); return e.replace(re, (x) => `<mark>${x}</mark>`); };
  searchResults.innerHTML = hits.length ? hits.map((h, i) => `<button class="hit${i === 0 ? " sel" : ""}" data-id="${h.conversation_id}">
      <div class="ht"><span>${hl(h.title)}${h.archived ? ' <small>(archived)</small>' : ""}</span><small>${fmtDate(h.updated_at)}</small></div>
      ${h.snippet ? `<div class="hs">${hl(h.snippet)}</div>` : ""}</button>`).join("")
    : `<div class="empty-box">${q ? "No chats match." : "No chats yet."}</div>`;
}
searchInput.addEventListener("input", () => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(async () => {
    const q = searchInput.value.trim();
    if (!q) return renderSearchHits(state.convs.slice(0, 30).map((c) => ({ conversation_id: c.id, title: c.title, snippet: "", updated_at: c.updated_at })), "");
    try { renderSearchHits(await invoke("search", { query: q }), q); } catch (e) { showNote(errText(e), true); }
  }, 120);
});
searchInput.addEventListener("keydown", (e) => {
  const hits = [...searchResults.querySelectorAll(".hit")];
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    searchSel = Math.max(0, Math.min(hits.length - 1, searchSel + (e.key === "ArrowDown" ? 1 : -1)));
    hits.forEach((h, i) => h.classList.toggle("sel", i === searchSel));
    hits[searchSel]?.scrollIntoView({ block: "nearest" });
  }
  if (e.key === "Enter" && hits[searchSel]) { e.preventDefault(); openHit(hits[searchSel].dataset.id); }
});
searchResults.addEventListener("click", (e) => { const h = e.target.closest(".hit"); if (h) openHit(h.dataset.id); });
searchDlg.addEventListener("click", (e) => { if (e.target === searchDlg) searchDlg.close(); });
async function openHit(id) {
  searchDlg.close();
  if (!convById(id)) { // archived chat: load it into the list temporarily
    const arch = await invoke("list_conversations", { archived: true });
    const c = arch.find((x) => x.id === id);
    if (c) state.convs.push(c);
  }
  openConversation(id);
}

// ---------------------------------------------------------------- projects
async function newProjectDialog(init = {}) {
  const v = await formDialog({
    title: init.id ? "Edit project" : "New project", ok: init.id ? "Save" : "Create",
    fields: [
      { name: "name", label: "Name", value: init.name || "", placeholder: "e.g. Hexobot firmware" },
      { name: "instructions", label: "Instructions", type: "textarea", value: init.instructions || "",
        hint: "Sent to the model at the start of every chat in this project.", placeholder: "e.g. Target the ESP32-S3 with ESP-IDF 5. Prefer C++17." },
      { name: "folder", label: "Project folder (optional)", type: "folder", value: init.folder || "",
        hint: "Its CLAUDE.md and AGENTS.md are read at each message and added to the instructions.", placeholder: "e.g. C:\\Users\\you\\code\\my-app" },
    ],
  });
  if (!v) return null;
  try {
    const p = init.id
      ? await invoke("update_project", { id: init.id, name: v.name, instructions: v.instructions, folder: v.folder })
      : await invoke("create_project", { name: v.name, instructions: v.instructions, folder: v.folder });
    await refreshAll();
    return p;
  } catch (e) { showNote(errText(e), true); return null; }
}
$("#new-project").addEventListener("click", async () => {
  const p = await newProjectDialog();
  if (p) { state.currentProject = p.id; showView("project"); }
});
function renderProjects() {
  const grid = $("#project-grid");
  grid.innerHTML = state.projects.length ? state.projects.map((p) => `<div class="card" data-id="${p.id}">
      <span class="ct">${esc(p.name)}</span><span class="cdesc">${esc(p.instructions || "No instructions")}</span>
      <span class="cd">${p.chat_count} chat${p.chat_count === 1 ? "" : "s"}</span></div>`).join("")
    : '<div class="empty-box">No projects yet. Create one to group chats and give the model shared instructions.</div>';
}
$("#project-grid").addEventListener("click", (e) => {
  const card = e.target.closest(".card");
  if (card) { state.currentProject = card.dataset.id; showView("project"); }
});
function renderProjectPage() {
  const p = projById(state.currentProject);
  const page = $("#project-page");
  if (!p) { page.innerHTML = '<div class="empty-box">Project not found.</div>'; return; }
  const chats = state.convs.filter((c) => c.project_id === p.id);
  page.innerHTML = `
    <button class="ghost" data-p="back">${icon("back")} All projects</button>
    <div class="page-head" style="margin-top:8px"><h2>${esc(p.name)}</h2>
      <div class="row"><button class="ghost" data-p="edit">${icon("pencil")} Edit</button>
      <button class="ghost danger" data-p="delete">${icon("trash")} Delete</button>
      <button class="primary" data-p="chat">＋ New chat</button></div></div>
    <div class="field"><span>Instructions</span><div class="muted" style="white-space:pre-wrap">${esc(p.instructions || "None. Add instructions to steer every chat in this project.")}</div></div>
    ${p.folder ? `<div class="field"><span>Folder</span><div class="muted">${esc(p.folder)}<br><small>Its CLAUDE.md / AGENTS.md are added to the instructions.</small></div></div>` : ""}
    <div class="sec-title" style="padding-left:0">Chats</div>
    <div class="list">${chats.map((c) => `<div class="list-item" data-id="${c.id}"><span class="t">${esc(c.title)}</span><small>${fmtDate(c.updated_at)}</small></div>`).join("")
      || '<div class="empty-box">No chats in this project yet.</div>'}</div>`;
  hydrateIcons(page);
}
$("#project-page").addEventListener("click", async (e) => {
  const item = e.target.closest(".list-item");
  if (item) return openConversation(item.dataset.id);
  const b = e.target.closest("[data-p]");
  if (!b) return;
  const p = projById(state.currentProject);
  if (b.dataset.p === "back") return showView("projects");
  if (b.dataset.p === "chat") return newChat(p.id);
  if (b.dataset.p === "edit") { await newProjectDialog(p); return renderProjectPage(); }
  if (b.dataset.p === "delete") {
    if (!(await confirmDialog("Delete project?", `"${p.name}" will be deleted. Its chats are kept and moved out of the project.`))) return;
    await act(invoke("delete_project", { id: p.id }));
    state.currentProject = null;
    showView("projects");
  }
});

// ---------------------------------------------------------------- model status
/// The chat model, loaded if it isn't yet. False: it isn't there, or the user went somewhere else meanwhile.
async function modelReady() {
  const s = () => state.status.state;
  if (s() === "ready") return true;
  if (modelReady.waiting) { showNote("The chat model is still loading. Your message goes out as soon as it's ready."); return false; }
  if (s() === "generating" || s() === "error") { showNote(statusSentence(), true); return false; }
  const place = `${state.view}|${state.current}|${state.page}`;
  modelReady.waiting = true;
  try {
    if (s() === "stopped") {
      state.status = { ...state.status, state: "starting" }; renderStatus();
      await invoke("reload_model");
    }
    while (["starting", "loading"].includes(s())) await new Promise((r) => setTimeout(r, 150));
  } catch (e) { showNote(errText(e), true); return false; }
  finally { modelReady.waiting = false; }
  if (s() !== "ready") { showNote(statusSentence(), true); return false; }
  return place === `${state.view}|${state.current}|${state.page}`;
}
function statusSentence() {
  const s = state.status;
  return ({ ready: "Model ready", generating: "Generating…", loading: "Loading the model onto the GPU…", starting: "Starting the inference process…", error: s.error || "Model error" })[s.state] || "Model stopped";
}
// while a model starts or loads: a skeleton panel above the message box instead of a bare status line
function renderModelLoading() {
  const s = state.status, box = $("#model-loading"), sk = $("#ml-skeleton");
  const loading = s.state === "starting" || s.state === "loading";
  if (!loading) { if (!box.hidden) { box.hidden = true; stopSkeleton(sk); } return; }
  const name = currentModel()?.label || (s.model || "the model").split("/").pop();
  $("#ml-text").textContent = `Loading ${name}…`;
  $("#ml-sub").textContent = s.state === "starting" ? "Starting the engine" : "Reading the weights into memory";
  if (box.hidden || !sk._stopSk) { box.hidden = false; showSkeleton(sk, { lines: 2, widths: ["92%", "64%"], seed: 7 }); }
}
asciiReady.then(() => { if (state.status && !$("#model-loading").hidden) { stopSkeleton($("#ml-skeleton")); $("#model-loading").hidden = true; renderModelLoading(); } });

function renderStatus() {
  const s = state.status;
  renderModelLoading();
  ui.pill.dataset.state = s.state;
  const dev = s.device ? s.device.replace(/^cuda:0 \((?:NVIDIA )?(?:GeForce )?(.*)\)$/, "GPU: $1") : "";
  ui.pillText.textContent = s.state === "ready" || s.state === "generating" ? dev || "Ready"
    : s.state === "error" ? `Error: ${s.error || ""}` : s.state === "loading" ? "Loading model…" : s.state === "starting" ? "Starting…" : state.settings.lazy_model ? "Loads with your first message" : "Stopped";
  renderModelBtn();
  if (!ui.panel.hidden) renderStatusPanel();
  if (state.view === "settings" && state.settingsSection === "model") renderModelStatusTable();
  if (state.view === "settings" && state.settingsSection === "hardware") { renderHardwareUse(); if (s.state === "ready" || s.state === "stopped" || s.state === "error") refreshHardware(); }
}
function statusTable(s) {
  const row = (k, v) => (v == null || v === "" ? "" : `<dt>${k}</dt><dd>${esc(v)}</dd>`);
  return `${s.error ? `<p class="err">${esc(s.error)}</p>` : ""}<dl class="kv">
    ${row("State", s.state)}${row("Model", s.model)}${row("Adapter", s.adapter || "none (base model)")}
    ${row("Inference device", s.device || (s.state === "ready" ? "unknown" : "not loaded yet"))}
    ${row("Weights", s.quantization)}
    ${row("GPU memory", s.vram_allocated_gb != null ? `${s.vram_allocated_gb} GB used by the model${s.vram_total_gb != null ? ` of ${s.vram_total_gb} GB` : ""}` : "")}${row("RAM", s.ram_gb != null ? `${s.ram_gb} GB used by the model` : "")}
    ${row("Load time", s.load_seconds != null ? s.load_seconds + " s" : "")}${row("Runtime", s.backend)}${row("PyTorch", s.torch)}
    ${row("Model folder", s.model_path)}${row("Log file", s.log_path)}</dl>
    ${s.log_tail && s.log_tail.length && s.state === "error" ? `<pre class="log">${esc(s.log_tail.join("\n"))}</pre>` : ""}`;
}
function renderStatusPanel() {
  ui.panel.innerHTML = statusTable(state.status) +
    `<div class="row"><button class="ghost" id="sp-reload">${icon("regen")} Reload model</button><button class="ghost" id="sp-settings">${icon("gear")} Model settings</button></div>`;
  $("#sp-reload").onclick = () => invoke("reload_model");
  $("#sp-settings").onclick = () => { toggleStatusPanel(false); openSettings("model"); };
}
function toggleStatusPanel(open = ui.panel.hidden) {
  ui.panel.hidden = !open;
  ui.pill.setAttribute("aria-expanded", String(open));
  if (open) renderStatusPanel();
}
ui.pill.addEventListener("click", () => toggleStatusPanel());

// ---------------------------------------------------------------- settings page
const SECTIONS = [
  { grp: "Account" }, { id: "profile", label: "Profile", icon: "user" }, { id: "personalization", label: "Personalization", icon: "sliders" }, { id: "memory", label: "Memory", icon: "brain" }, { id: "brain", label: "Second brain", icon: "database" },
  { grp: "App" }, { id: "general", label: "General", icon: "gear" }, { id: "appearance", label: "Appearance", icon: "palette" },
  { id: "assistant", label: "PC assistant", icon: "bolt" }, { id: "mail", label: "Email & calendar", icon: "mail" }, { id: "permissions", label: "Permissions & checks", icon: "shield" }, { id: "notifications", label: "Notifications", icon: "info" }, { id: "voice", label: "Voice", icon: "speaker" }, { id: "shortcuts", label: "Keyboard shortcuts", icon: "keyboard" },
  { grp: "Model" }, { id: "model", label: "Model & effort", icon: "cpu" }, { id: "hardware", label: "GPU, CPU & RAM", icon: "chart" }, { id: "models", label: "Get models", icon: "plus" },
  { grp: "Data & Privacy" }, { id: "import", label: "Import", icon: "export" }, { id: "archived", label: "Archived chats", icon: "archive" },
  { id: "storage", label: "Device storage", icon: "folder" }, { id: "data", label: "Data controls", icon: "database" }, { id: "usage", label: "Usage", icon: "chart" },
  { grp: "Integrations" }, { id: "plugins", label: "Plugins", icon: "plug" }, { id: "connectors", label: "Connectors", icon: "plug" }, { id: "browser", label: "Browser", icon: "globe" },
  { grp: "Coding" }, { id: "worklog", label: "Finished work", icon: "check" }, { id: "terminal", label: "Terminal", icon: "terminal" }, { id: "git", label: "Git & Code Review", icon: "code" },
  { id: "websites", label: "Websites & projects", icon: "globe" },
  { grp: "" }, { id: "about", label: "About", icon: "info" },
];
function openSettings(section) {
  if (section === "plugins") return openCustomize("plugins");
  if (section) state.settingsSection = section;
  showView("settings");
  $("#settings-nav").innerHTML = `<div class="grp" style="font-size:15px;color:var(--text);font-weight:600;padding-top:8px">Settings</div>` +
    SECTIONS.map((s) => s.grp !== undefined ? (s.grp ? `<div class="grp">${s.grp}</div>` : '<div class="grp"></div>')
      : `<button data-s="${s.id}" class="${s.id === state.settingsSection ? "active" : ""}">${icon(s.icon)}${s.label}</button>`).join("");
  renderSettingsSection();
}
$("#settings-nav").addEventListener("click", (e) => { const b = e.target.closest("[data-s]"); if (b) openSettings(b.dataset.s); });

const sw = (key, on) => `<button class="switch${on ? " on" : ""}" data-switch="${key}" role="switch" aria-checked="${!!on}"></button>`;
const seg = (key, value, opts) => `<span class="seg" data-seg="${key}">${opts.map(([v, l]) => `<button data-v="${v}" class="${v === value ? "on" : ""}">${l}</button>`).join("")}</span>`;
const srow = (label, desc, right, stack) => `<div class="srow${stack ? " stack" : ""}"><div class="sl"><b>${label}</b>${desc ? `<small>${desc}</small>` : ""}</div>${stack ? right : `<div class="sr">${right}</div>`}</div>`;

async function renderSettingsSection() {
  const s = state.settings, body = $("#settings-body");
  const sec = state.settingsSection;
  const head = (t, sub) => `<h2>${t}</h2><p class="sub">${sub}</p>`;
  let html = "";
  if (sec === "profile") {
    html = head("Profile", "How Orbem greets you. Your name is told to the model only if you fill in the second field.") +
      srow("Full name", "Shown in the sidebar", `<input class="input" data-field="full_name" value="${esc(s.full_name)}" placeholder="Your name">`) +
      srow("What should Orbem call you?", "Used in the greeting and told to the model", `<input class="input" data-field="call_me" value="${esc(s.call_me)}" placeholder="e.g. Zero">`);
  } else if (sec === "personalization") {
    html = head("Personalization", "Sent to the model as a system prompt in every chat. Leave everything empty to use the model exactly as it was trained and tested.") +
      srow("Response style", "", seg("response_style", s.response_style, [["default", "Default"], ["concise", "Concise"], ["detailed", "Detailed"]])) +
      srow("Custom instructions", "What should the model know about you and how you like answers? e.g. preferred languages, frameworks, code style.",
        `<textarea class="input" id="ci" maxlength="4000" placeholder="I mostly write Rust and Python. Prefer idiomatic code with error handling.">${esc(s.custom_instructions)}</textarea>
         <div class="row" style="justify-content:space-between;margin-top:6px"><small class="muted" id="ci-count"></small><span class="row"><span class="saved" id="ci-saved"></span><button class="primary" id="ci-save">Save</button></span></div>`, true);
  } else if (sec === "model") {
    html = head("Model", "Your model runs on this PC. Save changes below to apply the new limits.") +
      `<div id="model-status-table"></div>` +
      srow("Engine", "Pick a model from the model menu under the message box. Granite runs fully on the GPU and is the one you train; GGUF models run on llama.cpp; diffusion models refine the whole answer at once.",
        seg("model_choice", s.model_choice || "granite", [["granite", "Granite"], ["gguf", "GGUF (llama.cpp)"], ["diffusion", "Diffusion"]])) +
      srow("GGUF file", "The .gguf model llama.cpp runs", `<input class="input" data-path="gguf_path" value="${esc(s.gguf_path || "")}">`, true) +
      srow("Diffusion model folder", "Dream 7B or DiffuCoder 7B (downloaded snapshot folder)", `<input class="input" data-path="diffusion_path" value="${esc(s.diffusion_path || "")}">`, true) +
      srow("GGUF context window", "Click the ring by the message box to change it. Use 64K for everyday work or up to 1M on supported models. Larger windows leave less GPU memory for the model.", "") +
      limitScope() +
      srow("Code tokens per round", "Shared by the model and its helpers. After tool work, up to 1,024 tokens are reserved for a closing answer.",
        limitInput("gguf_code_tokens", "Code tokens per round", 256, 131072)) +
      srow("Code tool calls per round", "A third identical call within the recent tool history still stops the loop.",
        limitInput("gguf_code_tool_limit", "Code tool calls per round", 1, 256)) +
      srow("Automatic Code continuations", "Allow 0–4 extra rounds when tools make progress. Each round adds the budgets above. Set 0 to keep a single round. Persistence mode allows up to 24.",
        limitInput("gguf_code_continuations", "Automatic Code continuations", 0, 4)) +
      srow("GGUF Chat tokens per reply", "Shared across the answer, thinking, tool instructions and helpers.",
        limitInput("gguf_reply_tokens", "GGUF tokens per reply", 256, 131072)) +
      srow("Chat tool calls per reply", "Includes helpers. Orbem also blocks a third identical call within a short sequence.",
        limitInput("gguf_tool_limit", "Tool calls per reply", 1, 256) ) +
      srow("Temperature", "0 uses what the model's makers recommend. Lower values are more predictable, higher ones more varied.", limitInput("temperature", "Temperature", 0, 2)) +
      srow("Model stall timeout (seconds)", "Stops a silent GGUF stream. Prompt processing and generated tokens reset the timer. Tool approvals can wait.",
        `<input aria-label="Model stall timeout in seconds" class="input" style="width:110px" type="number" min="15" max="900" data-num="gguf_stall_seconds" value="${s.gguf_stall_seconds}">`) +
      srow("Auto-compact at (%)", "With /autocompact on, Orbem can summarize between tool steps and before the next message. It keeps your current request.",
        `<input aria-label="Auto-compact percentage" class="input" style="width:110px" type="number" min="25" max="95" data-num="compact_percent" value="${s.compact_percent}">`) +
      srow("GPU, CPU and RAM", "Where the model runs and how much memory it may use", `<button class="ghost" id="model-hw">Open</button>`) +
      srow("Use my trained adapter", `${esc(adapterName(s))} on top of Granite-4.2-8B. Off = the base model (about 2× faster).`, sw("use_adapter", s.use_adapter)) +
      srow("Effort", "Low = quick, short. Medium = as trained. High/Max = Granite's thinking mode, longer answers, slower. Saved immediately.",
        seg("effort", s.effort || "medium", EFFORTS.map(([v, l]) => [v, l]))) +
      srow("Python output tokens", "Base output budget for the Python engine.", `<input class="input" style="width:110px" type="number" min="1" max="16384" step="1" data-num="max_new_tokens" value="${s.max_new_tokens}">`) +
      srow("Python context size", "Prompt and reply budget for the Python engine.", `<input class="input" style="width:110px" type="number" min="512" max="131072" step="1" data-num="context_tokens" value="${s.context_tokens}">`) +
      srow("Model folder", "config.json, tokenizer and .safetensors weights. Used as-is, never modified.", `<input class="input" data-path="model_path" value="${esc(s.model_path)}">`, true) +
      srow("Adapter folder", "adapter_config.json + adapter_model.safetensors", `<input class="input" data-path="adapter_path" value="${esc(s.adapter_path)}">`, true) +
      srow("Project folder", "Holds the aicoder package that runs the model", `<input class="input" data-path="project_root" value="${esc(s.project_root)}">`, true) +
      srow("Python executable", "The project's .venv", `<input class="input" data-path="python_path" value="${esc(s.python_path)}">`, true) +
      srow("GPU memory share", "0.3–0.98. Prevents Windows from silently spilling GPU memory into system RAM.", `<input class="input" style="width:110px" type="number" min="0.3" max="0.98" step="any" data-num="max_vram_fraction" value="${s.max_vram_fraction}">`) +
      `<div class="row" style="justify-content:flex-end;margin-top:14px"><span class="saved" id="model-saved"></span><button class="ghost" id="model-reload">${icon("regen")} Reload model</button><button class="primary" id="model-save">Save</button></div>`;
  } else if (sec === "worklog") {
    const logs = await invoke("work_logs").catch(() => []);
    html = head("Finished work", "What Orbem Code already did in each folder. New chats there start with this list, so the model doesn't do it again.") +
      srow("Remember finished work", "Also stops the model before it puts back code that an earlier fix replaced. It can go on after it has seen what the fix was for.", sw("work_log", s.work_log !== false)) +
      (logs.length ? logs.map((l) => `<div class="wl-head"><h3>${esc(fileName(l.folder) || l.folder)}</h3><button class="ghost sm danger" data-forget-all="${esc(l.folder)}">Forget all</button></div><p class="muted wl-path">${esc(l.folder)}</p>` +
        l.entries.map((e) => srow(esc(e.asked || "Work without a message"), [fmtDate(e.at), e.undone ? "You took this back" : esc(e.did), esc(e.files.join(", ")), e.checked == null ? "" : e.checked ? "Check passed" : "Check failed"].filter(Boolean).join("<br>"),
          `<button class="ghost sm" data-forget="${esc(e.id)}" data-folder="${esc(l.folder)}">Forget</button>`)).join("")).join("")
        : srow("Nothing yet", "Work appears here after Orbem Code changes files. Deleting a chat also removes its work from this list.", ""));
  } else if (sec === "hardware") {
    html = hardwarePage(head);
  } else if (sec === "models") {
    html = head("Get models", "Download a GGUF model from Hugging Face. It's saved in the AI-Models folder in your home folder and appears in the model menu when it's complete.") +
      `<form class="get-form" id="get-form"><input class="input" id="get-link" aria-label="Hugging Face link" placeholder="https://huggingface.co/owner/model-GGUF" value="${esc(getModels.link)}" autocomplete="off" spellcheck="false"><button class="primary" id="get-find">Find</button></form>
      <div id="get-job" aria-live="polite"></div><div id="get-list"></div>`;
  } else if (sec === "appearance") {
    html = head("Appearance", "") +
      srow("Theme", "", seg("theme", s.theme, [["dark", "Dark"], ["light", "Light"], ["system", "System"]])) +
      srow("Window background", "Glass: your desktop and windows show through, blurred (Windows Acrylic). Mica: tinted by your wallpaper. Solid: no transparency (fastest).",
        seg("backdrop", s.backdrop || "acrylic", [["acrylic", "Glass"], ["mica", "Mica"], ["solid", "Solid"]])) +
      srow("Glass tint", "Lower = more see-through, higher = easier to read over busy wallpapers",
        `<input type="range" min="0.15" max="0.9" step="0.05" data-range="glass_tint" value="${s.glass_tint ?? 0.45}"><span id="gt-val">${Math.round((s.glass_tint ?? 0.45) * 100)}%</span>`) +
      srow("Font size", "", `<input type="range" min="12" max="18" step="0.5" data-range="font_size" value="${s.font_size}"><span id="fs-val">${s.font_size}px</span>`) +
      srow("Send with Enter", "Off: Enter adds a new line and Ctrl+Enter sends", sw("send_with_enter", s.send_with_enter !== false));
  } else if (sec === "shortcuts") {
    const keys = [["New chat", "Ctrl+N"], ["Search chats", "Ctrl+K"], ["Toggle sidebar", "Ctrl+B"], ["Terminal", "Ctrl+`"], ["Browser", "Ctrl+Shift+B"], ["Settings", "Ctrl+,"],
      ["Send", s.send_with_enter !== false ? "Enter" : "Ctrl+Enter"], ["New line", s.send_with_enter !== false ? "Shift+Enter" : "Enter"],
      ["Plugin commands, skills, agents", "/ at the start of a message"], ["Stop generating", "Esc"], ["Stop a terminal command", "Ctrl+C in the terminal"], ["Edit last message", "↑ in an empty message box"]];
    html = head("Keyboard shortcuts", "") + `<table class="keys">${keys.map(([a, k]) => `<tr><td>${a}</td><td>${k.split("+").map((x) => `<kbd>${esc(x)}</kbd>`).join(" + ")}</td></tr>`).join("")}</table>`;
  } else if (sec === "general") {
    html = head("General", "") +
      srow("When the app starts", "Open a new chat, or the chat you used last", seg("open_at_start", s.open_at_start || "home", [["home", "New chat"], ["last", "Last chat"]])) +
      srow("Send with Enter", "Off: Enter adds a new line and Ctrl+Enter sends", sw("send_with_enter", s.send_with_enter !== false)) +
      srow("PC control", "Let the model open apps, click and type on this PC when you ask. Esc stops it.", `<button class="switch${s.pc_control ? " on" : ""}" id="g-pc" role="switch" aria-checked="${!!s.pc_control}"></button>`) +
      srow("Chat list", "Show or hide the chat list next to the icon rail (Ctrl+B)", `<button class="ghost" id="g-pins">Show / hide</button>`) +
      srow("Start-up tips", "Suggested prompts on the home screen when you have no chats", "");
  } else if (sec === "notifications") {
    html = head("Notifications", "Long replies (High/Max effort) can take a while. Get a heads-up when they're done.") +
      srow("When a reply finishes", "Flash the taskbar button if the window isn't in front", sw("notify_on_done", s.notify_on_done !== false)) +
      srow("Play a sound", "A short chime with the notification", sw("notify_sound", !!s.notify_sound)) +
      srow("Test", "", `<button class="ghost" id="n-test">Send a test in 3 s</button>`);
  } else if (sec === "assistant") {
    html = head("PC assistant", "A small model of its own that you can call from any app. It knows what is on this PC, opens and clicks things for you, and runs only here.") +
      (onLinux ? srow("Only on Windows for now", "The Ubuntu version doesn't have it yet.", "") :
      srow("PC assistant", "Takes about 3 GB of your graphics card while it's on. A big model that doesn't fit on the card anyway gets slower.", `<button class="switch${s.assistant ? " on" : ""}" id="as-on" role="switch" aria-checked="${!!s.assistant}" aria-label="PC assistant"></button>`) +
      srow("Status", "", `<span id="as-state" class="muted"></span>`) +
      "<h3>Always ready</h3>" +
      srow("Keep running when I close the window", "Orbem stays as an icon near the clock. Right-click it to mute, pause or quit.", sw("keep_running", !!s.keep_running)) +
      srow("Start with Windows", "Without opening the window", sw("autostart", !!s.autostart)) +
      srow("Load the chat model only when I need it", `${esc(s.assistant_name || "Orbem")} runs without it. It loads with your first message in a chat, and goes again five minutes after you close the window.`, sw("lazy_model", !!s.lazy_model)) +
      srow("Game mode", "While a game fills the screen, Orbem gives the graphics memory back, turns the microphone and the shortcut off, and comes back afterwards. If it misses a game, use “Pause for a game” in the icon's menu.", sw("game_mode", !!s.game_mode)) +
      "<h3>Calling it</h3>" +
      srow("Shortcut", "Opens and closes the bar from any app, while Orbem is running", `<select class="input" data-field="assistant_keys" aria-label="Shortcut">${["Ctrl+Shift+Space", "Alt+Space", "Ctrl+Alt+Space", "Ctrl+Alt+O", "Win+Shift+O"].map((k) => `<option${k === s.assistant_keys ? " selected" : ""}>${k}</option>`).join("")}</select>`) +
      srow("Name", "What you call it, for example Ultron", `<input class="input" data-field="assistant_name" maxlength="20" aria-label="Name" value="${esc(s.assistant_name || "Orbem")}">`) +
      srow(`Say “Hey ${esc(s.assistant_name || "Orbem")}”`, "Calls it without the keyboard while Orbem is running. The microphone is then always on. What it hears is checked on this PC and thrown away.", `<button class="switch${s.assistant_wake ? " on" : ""}" id="as-wake" role="switch" aria-checked="${!!s.assistant_wake}" aria-label="Call it by name"></button>`) +
      srow("Microphone", "Also used when you talk to the companions. A desk microphone understands you much better than a Bluetooth headset.", `<select class="input" id="as-mic" aria-label="Microphone"><option value="">Windows' choice</option>${s.microphone ? `<option value="${esc(s.microphone)}" selected>${esc(s.microphone_name || "Chosen microphone")}</option>` : ""}</select>`) +
      srow("Try the microphone", `<span id="as-heard">Say a sentence after you click. You see what was understood.</span>`, `<button class="ghost" id="as-listen">${icon("mic")} Try it</button>`) +
      srow("Voice", "Machine is deep and metallic, and answers in character.", `${seg("assistant_voice", s.assistant_voice || "normal", [["normal", "Normal"], ["machine", "Machine"]])}<button class="ghost" id="as-hear">${icon("speaker")} Hear it</button>`) +
      srow("Read answers aloud", "It always answers aloud when you talk to it.", sw("assistant_speak", !!s.assistant_speak)) +
      srow("Run it on the processor", "Leaves the graphics card to the big model. Answers take a few seconds longer, and using apps for you gets slow.", sw("assistant_on_cpu", !!s.assistant_on_cpu)) +
      "<h3>What it may see</h3>" +
      srow("The web", "For the weather, news, scores and facts. Your question goes to DuckDuckGo, Google News or Open-Meteo. Same switch as web search in chats.", sw("web_search", s.web_search !== false)) +
      srow("Where you are", "Your town, for the weather. Only sent to the weather service.", `<input class="input" data-field="assistant_place" maxlength="80" aria-label="Your town" placeholder="Austin, Texas" value="${esc(s.assistant_place || "")}">`) +
      srow("Email & calendar", "Your email accounts and Dayflow", `<button class="ghost" id="as-mail">Set up</button>`) +
      srow("Everywhere", "Names, sizes and dates of your files, your apps, and facts like free space and what is running. The list stays in memory and never leaves this PC.", "") +
      (s.assistant_folders || []).map((f, i) => srow(`<span style="overflow-wrap:anywhere">${esc(f)}</span>`, "It may also read the files in here, but none that look like passwords or keys.", `<button class="ghost" data-as-rm="${i}">Remove</button>`)).join("") +
      srow("Let it read a folder", "For questions about what is inside your files", `<button class="ghost" id="as-add">${icon("folder")} Add folder…</button>`) +
      `<p class="muted">It always asks before it deletes, sends, buys or installs something, can't use password fields or security windows, and stops when you press Esc.</p>`);
  } else if (sec === "mail") {
    const name = esc(s.assistant_name || "Orbem"), day = await invoke("dayflow_state").catch(() => "none"), list = s.mail_accounts || [];
    html = head("Email & calendar", `What ${name}, your PC assistant, can look up and prepare for you. It works without the chat model and without this window.`) +
      (onLinux ? srow("Only on Windows for now", "The Ubuntu version doesn't have the PC assistant yet.", "") :
      (s.assistant ? "" : srow("The PC assistant is off", "Turn it on first, in Settings → PC assistant.", "")) +
      "<h3>Email accounts</h3>" +
      list.map((a) => srow(`<span style="overflow-wrap:anywhere">${esc(a.address)}</span>`, "Connected", `<button class="ghost" data-mail-rm="${esc(a.address)}">Remove</button>`)).join("") +
      srow(list.length ? "Add another account" : "Add an account", `${name} can list, search and read your email, and write drafts. It never marks anything as read, and an email only goes out when you press Send yourself. Your password is kept in Windows' own password store.`,
        `<div class="mcp-form mail-form"><input class="input" id="ml-address" type="email" placeholder="you@gmail.com" autocomplete="off" spellcheck="false" aria-label="Email address">
         <p class="muted" id="ml-help" hidden></p>
         <div id="ml-servers" class="ml-servers" hidden><input class="input" id="ml-imap" placeholder="Incoming (IMAP) server" aria-label="Incoming server"><input class="input" id="ml-imap-port" placeholder="Port" value="993" inputmode="numeric" aria-label="Incoming port">
         <input class="input" id="ml-smtp" placeholder="Outgoing (SMTP) server" aria-label="Outgoing server"><input class="input" id="ml-smtp-port" placeholder="Port" value="465" inputmode="numeric" aria-label="Outgoing port"></div>
         <input class="input" id="ml-password" type="password" placeholder="App password" autocomplete="new-password" aria-label="App password"><button class="ghost" id="ml-add">Connect</button><p id="ml-say" role="status"></p></div>`, true) +
      "<h3>Calendar</h3>" +
      srow("Dayflow", { none: "Dayflow isn't installed on this PC.", off: `Not connected yet. Open Dayflow, go to its Settings and turn on “Let Orbem use this schedule”.`,
        on: `Connected. ${name} sees your tasks and events, and can add, move, finish and remove them. It asks before it removes something.` }[day], `<span class="muted">${{ none: "", off: "Off", on: "On" }[day]}</span>`));
  } else if (sec === "permissions") {
    state.settings = await invoke("get_settings").catch(() => state.settings);   // rules can change during a reply
    const now = state.settings, rules = Object.entries(now.allow_rules || {}), checks = Object.entries(now.check_commands || {});
    const shown = (r) => r === "file changes" ? "Create and edit files" : r.startsWith("mcp__") ? `Connector: ${r.slice(5).replace("__", " · ")}` : r.replace(/ \*$/, " …");
    html = head("Permissions & checks", "What Orbem Code may do without asking, folder by folder, and the command it runs after changing files.") +
      srow("Persistence mode", "Orbem decides by itself instead of asking you, and keeps working until the task is done. Your permission mode still applies: Manual asks before edits and commands, Auto rarely does.", sw("persist", !!now.persist)) +
      "<h3>Always allowed</h3>" + (rules.length ? rules.map(([f, list]) => list.map((r) =>
        srow(esc(shown(r)), esc(f), `<button class="ghost" data-rmrule="${esc(r)}" data-folder="${esc(f)}">Remove</button>`)).join("")).join("")
        : srow("Nothing yet", "Click “Always allow” on an approval to add something here. Dangerous commands can't be added.", "")) +
      "<h3>Checks after changes</h3>" + (checks.length ? checks.map(([f, c]) =>
        srow(esc(c), esc(f), `<button class="ghost" data-rmcheck="${esc(f)}">Remove</button>`)).join("")
        : srow("Nothing yet", "Type /check in Orbem Code, for example /check npm test. If it fails, the model gets the output and fixes it, up to three times.", ""));
  } else if (sec === "voice") {
    const voices = speechSynthesis.getVoices();
    html = head("Voice", onLinux ? "Read aloud and dictation use Windows features." : "Read aloud uses the voices installed in Windows (offline).") +
      srow("Voice", !hasSpeech ? "Read aloud isn't available on this system." : voices.length ? `${voices.length} voices installed` : "Voices are still loading. Reopen this page in a moment.",
        `<select class="input" data-field="voice_name"><option value="">System default</option>${voices.map((v) => `<option ${v.name === s.voice_name ? "selected" : ""}>${esc(v.name)}</option>`).join("")}</select>`) +
      srow("Speed", "", `<input type="range" min="0.5" max="2" step="0.1" data-range="voice_rate" value="${s.voice_rate || 1}"><span id="vr-val">${(s.voice_rate || 1).toFixed(1)}×</span>`) +
      srow("Try it", "", `<button class="ghost" id="v-test">${icon("speaker")} Play a sample</button>`);
  } else if (sec === "import") {
    html = head("Import", "Bring chats back from an Orbem (or aicoder) export (Settings → Data controls → Export).") +
      srow("Import chats", "Pick an aicoder-chat-export .json file. Chats you already have are kept as they are.", `<button class="primary" id="i-import">${icon("export")} Choose file…</button>`) +
      srow("From other apps", "ChatGPT and Claude exports use different formats and can't be imported yet.", "");
  } else if (sec === "storage") {
    const st = await invoke("storage_info");
    const gb = (b) => (b >= 1e9 ? (b / 1e9).toFixed(2) + " GB" : b >= 1e6 ? (b / 1e6).toFixed(1) + " MB" : Math.round(b / 1e3) + " KB");
    html = head("Device storage", `Everything is on this PC. App data: ${esc(st.data_dir)}`) +
      srow("Chats", "SQLite database", `<b>${gb(st.chats)}</b>`) +
      srow("Model weights", "Granite-4.2-8B (used as-is, never modified)", `<b>${gb(st.model)}</b>`) +
      srow("Adapter", s.use_adapter ? adapterName(s) : "not loaded", `<b>${gb(st.adapter)}</b>`) +
      srow("Your plugins", "Personal skills and plugins", `<b>${gb(st.plugins)}</b>`) +
      srow("Model log", "Output of the inference process, for troubleshooting", `<b>${gb(st.log)}</b><button class="ghost" id="s-clearlog">Clear</button>`) +
      srow("Show app data folder", "", `<button class="ghost" id="s-open">${icon("folder")} Open</button>`);
  } else if (sec === "connectors") {
    const list = s.mcp_servers || [];
    const st = await invoke("mcp_status").catch(() => []);
    const stOf = (n) => st.find((x) => x.name === n) || {};
    html = head("Connectors", "MCP servers give the model extra tools: GitHub, your files, databases, calendars and more. Orbem starts local (command-line) MCP servers on this PC when a chat needs them. Actions that change something always ask for your OK first, except in Bypass mode. Keys you put in a connector's environment are stored in your local settings file.") +
      `<div class="mem-list">${list.length ? list.map((c, i) => {
        const x = stOf(c.name);
        const state_ = !c.enabled ? "off" : x.error ? `<span class="bad">${esc(x.error)}</span>` : x.running ? `connected · ${x.tools.length} tools` : "starts with the next message";
        return `<div class="mem-row"><span><b>${esc(c.name)}</b><br><small><code>${esc([c.command, ...(c.args || [])].join(" "))}</code><br>${state_}</small></span>
          ${sw("mcp:" + i, c.enabled)}<button class="icon-btn" data-mcpdel="${i}" title="Remove">${icon("trash")}</button></div>`;
      }).join("") : '<p class="muted">No connectors yet.</p>'}</div>` +
      srow("Add a connector", "Command and arguments as you'd type them, e.g. <code>npx -y @modelcontextprotocol/server-filesystem C:\\Users\\me\\Documents</code>. Environment: one KEY=value per line.",
        `<div class="mcp-form"><input class="input" id="mcp-name" placeholder="Name (e.g. github)"><input class="input" id="mcp-cmd" placeholder="Command line">
         <textarea class="input" id="mcp-env" rows="2" placeholder="Environment (optional), e.g. GITHUB_PERSONAL_ACCESS_TOKEN=…"></textarea><button class="ghost" id="mcp-add">Add and connect</button></div>`, true) +
      srow("Import from Claude Desktop", "Adds the command-line connectors from Claude Desktop's config, switched off", `<button class="ghost" id="mcp-import">Import</button>`);
  } else if (sec === "brain") {
    const b = await invoke("brain_status").catch(() => ({}));
    html = head("Second brain", "One folder of notes for you and your AIs. Orbem and the PC assistant look things up in it and add to it. They never change or delete what you wrote.") +
      srow("Use the second brain", "Works with llama.cpp models. New facts, finished coding work and anything you ask to note down go in as well.", `<button class="switch${s.brain ? " on" : ""}" id="br-on" role="switch" aria-checked="${!!s.brain}" aria-label="Second brain"></button>`) +
      srow("Folder", `<span style="overflow-wrap:anywhere">${esc(b.folder || "")}</span>`, `<button class="ghost" id="br-pick">Change…</button><button class="ghost" id="br-show">Open folder</button>`) +
      (s.brain ? srow("Brain map", "See your notes and how they connect", `<button class="ghost" id="br-map">Open map</button>`) : "") +
      srow("Obsidian", "The folder is an ordinary Obsidian vault. The first time, choose “Open folder as vault” in Obsidian and pick it.", "") +
      srow("Back up to GitHub", b.git ? `Uploads changes to the folder's repository, only while that is private, and never something that looks like a password or key.${b.note ? `<br>${esc(b.note)}` : ""}` : "This folder has no repository yet, so there is nowhere to back it up to.", sw("brain_backup", !!s.brain_backup && b.git) + (b.git ? `<button class="ghost" id="br-now">Back up now</button>` : "")) +
      srow("Chats", "Stay out of the notes unless you choose “Save to brain” in a chat's menu.", "");
  } else if (sec === "memory") {
    const mems = await invoke("list_memories").catch(() => []);
    const when = (t) => new Date(t).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
    html = head("Memory", "Facts Orbem remembers about you across chats. The model saves them when you tell it something lasting (or ask it to remember); new chats see what was saved before they began. " + (s.brain ? "They are also added to your second brain." : "Everything stays on this PC.")) +
      srow("Use memory", "Let the model save and use memories", sw("memory", s.memory !== false)) +
      srow("Add a memory", "", `<input class="input" id="mem-new" placeholder="e.g. I prefer TypeScript over JavaScript"><button class="ghost" id="mem-add">Add</button>`) +
      `<div class="mem-list">${mems.length ? mems.slice().reverse().map((m) => `<div class="mem-row"><span>${esc(m.content)}</span><small>${when(m.created_at)}</small><button class="icon-btn" data-memdel="${m.id}" title="Forget this">${icon("trash")}</button></div>`).join("")
        : '<p class="muted">Nothing saved yet.</p>'}</div>` +
      (mems.length ? srow("Forget everything", `Delete all ${mems.length} memories`, `<button class="ghost danger" id="mem-clear">Clear memory</button>`) : "");
  } else if (sec === "browser") {
    html = head("Browser", "The in-app browser (Ctrl+Shift+B) is sandboxed: pages can't reach the app, your chats or your files.") +
      srow("Search engine", "Used when you type words instead of an address", seg("search_engine", s.search_engine || "duckduckgo", [["duckduckgo", "DuckDuckGo"], ["google", "Google"], ["bing", "Bing"]])) +
      srow("Home page", "Opens when you start the browser", `<input class="input" data-field="browser_home" value="${esc(s.browser_home || "")}" placeholder="https://…">`) +
      srow("Open the browser", "", `<button class="ghost" id="b-open">${icon("globe")} Open</button>`);
  } else if (sec === "websites") {
    html = head("Websites & projects", "Ask for a website and the AI's files are saved in its projects folder, then shown live in the side panel while it writes them. The preview runs on this PC only (127.0.0.1).") +
      srow("Web search", "Let the model search the web (DuckDuckGo) and read pages, citing its sources. Your search queries go to DuckDuckGo.", sw("web_search", s.web_search !== false)) +
      srow("Live website preview", "Save website answers as files and show them in the side panel as they're written", sw("live_preview", s.live_preview)) +
      srow("Projects folder", "Every website gets its own folder here. New projects without a folder get one here too.", `<input class="input" data-field="workspace_dir" value="${esc(s.workspace_dir || "")}">`, true) +
      srow("Open the projects folder", "", `<button class="ghost" id="w-open">${icon("folder")} Open</button>`);
  } else if (sec === "terminal") {
    html = head("Terminal", "The terminal (Ctrl+`) only runs commands you start. The model never runs anything by itself.") +
      srow("Shell", "", seg("terminal_shell", s.terminal_shell || "powershell", [["powershell", "PowerShell"], ["cmd", onLinux ? "Bash" : "Command Prompt"]])) +
      srow("Start folder", "Where terminals start (empty = the folder of the chat you're in).", `<input class="input" data-field="terminal_start" value="${esc(s.terminal_start || "")}" placeholder="${esc(s.project_root)}">`) +
      srow("Open the terminal", "", `<button class="ghost" id="t-open">${icon("terminal")} Open</button>`);
  } else if (sec === "git") {
    const st = await invoke("git_status", { folder: s.project_root });
    html = head("Git & Code Review", "Code Review reads your repository with git (read-only) and asks the model to review the diff.") +
      srow("git", st.error && st.error.includes("not available") ? "git wasn't found on this PC. Install Git to use Code Review." : "Installed and working", "") +
      srow("Default repository", esc(st.is_repo ? `${st.root} (branch ${st.branch || "detached"}, ${st.files.length} changed files)` : "The project folder isn't a git repository"), `<button class="ghost" id="git-open">${icon("code")} Open Code Review</button>`);
  } else if (sec === "plugins") {
    state.plugins = await invoke("list_plugins");
    const p = await invoke("app_paths");
    const f = state.pluginFilter || { q: "", on: false };
    const list = state.plugins.filter((pl) => (!f.on || pl.enabled) && (!f.q || (pl.name + " " + pl.description).toLowerCase().includes(f.q.toLowerCase())));
    const n = state.plugins.filter((x) => x.enabled).length;
    html = head("Plugins", `Claude Code-format plugins, read from their .md files. ${state.plugins.length} found, ${n} enabled. Commands work as /plugin:command; skills and agents attach their instructions to a message.`) +
      `<div class="filter-row"><input class="input" id="pl-q" placeholder="Filter plugins…" value="${esc(f.q)}" style="flex:1">
        <label class="row muted" style="gap:6px;white-space:nowrap"><input type="checkbox" id="pl-on" ${f.on ? "checked" : ""}> Enabled only</label>
        <button class="ghost" id="pl-add">${icon("plus")} Add folder…</button><button class="ghost" id="pl-open" title="${esc(p.plugins)}">${icon("folder")} App plugins folder</button></div>
      <p class="muted" style="font-size:12.5px">Found in Claude Code's plugin folders (~/.claude/plugins), the app plugins folder, and folders you add. Files are only read, never changed. Your local model follows the instructions in a plugin's .md files; plugin connectors (MCP servers) and hooks can't run here.</p>` +
      (state.settings.plugin_dirs || []).map((d) => `<div class="row muted" style="font-size:12.5px">${icon("folder")} ${esc(d)} <button class="ghost sm" data-rmdir="${esc(d)}">Remove</button></div>`).join("") +
      (list.length ? list.map((pl) => {
        const counts = ["command", "skill", "agent"].map((k) => [k, pl.items.filter((i) => i.kind === k)]).filter(([, a]) => a.length);
        return `<div class="plugin-card"><div class="ph"><div style="flex:1;min-width:0"><span class="pn">${esc(pl.name)}</span> <span class="ps">${esc(pl.version ? "v" + pl.version + " · " : "")}${esc(pl.source)}</span>
          <div class="pd">${esc(pl.description || "No description")}</div></div>${sw("plugin:" + pl.id, pl.enabled)}</div>
          <div class="pi">${counts.map(([k, a]) => a.slice(0, 8).map((i) => `<span title="${esc(k)}: ${esc(i.description)}">/${esc(i.slash)}</span>`).join("") + (a.length > 8 ? `<span>+${a.length - 8} more</span>` : "")).join("") || '<span>no commands, skills or agents</span>'}</div>
          ${pl.unsupported.length ? `<div class="pw">Not supported here: ${esc(pl.unsupported.join(", "))}</div>` : ""}</div>`;
      }).join("") : '<div class="empty-box">No plugins match.</div>');
  } else if (sec === "data") {
    const p = await invoke("app_paths");
    html = head("Data controls", "Everything is stored on this PC only.") +
      srow("Export all chats", "Saves every chat, message and project as a JSON file in your Downloads folder", `<button class="ghost" id="d-export">${icon("export")} Export</button>`) +
      srow("Archive all chats", "Moves every chat to Archived chats", `<button class="ghost" id="d-archive">${icon("archive")} Archive all</button>`) +
      srow("Delete all chats", "Permanently deletes every chat and message (projects are kept)", `<button class="danger-btn" id="d-delete">Delete all</button>`) +
      srow("Chat database", esc(p.database), "") + srow("Settings file", esc(p.settings), "") + srow("Model log", esc(p.log), "");
  } else if (sec === "archived") {
    const arch = await invoke("list_conversations", { archived: true });
    html = head("Archived chats", "Archived chats are hidden from the sidebar but still searchable.") +
      (arch.length ? `<div class="list">${arch.map((c) => `<div class="list-item" data-arch="${c.id}"><span class="t">${esc(c.title)}</span><small>${fmtDate(c.updated_at)}</small>
        <button class="ghost" data-unarch="${c.id}">Unarchive</button><button class="ghost danger" data-delarch="${c.id}" title="Delete" aria-label="Delete chat">${icon("trash")}</button></div>`).join("")}</div>`
        : '<div class="empty-box">No archived chats.</div>');
  } else if (sec === "usage") {
    const u = await invoke("usage_stats");
    const tile = (v, l) => `<div class="stat"><b>${v}</b><span>${l}</span></div>`;
    html = head("Usage", "Measured on this PC from your saved chats.") + `<div class="stat-grid">
      ${tile(u.conversations, "chats")}${tile(u.archived, "archived chats")}${tile(u.projects, "projects")}
      ${tile(u.user_messages, "messages sent")}${tile(u.replies, "replies")}${tile(Math.round(u.tokens_generated).toLocaleString(), "tokens generated")}
      ${tile(u.avg_tok_s ? u.avg_tok_s.toFixed(1) : "–", "avg tokens / s")}${tile(u.stopped, "replies stopped")}${tile(`${u.thumbs_up} / ${u.thumbs_down}`, "👍 / 👎 feedback")}</div>
      <p class="muted" style="margin-top:16px">Thumbs up/down are saved with each reply; they can become preference data for training the next version of your model.</p>`;
  } else if (sec === "about") {
    html = head("About Orbem", "A local desktop chat and coding agent for your own models.") +
      `<div id="update-box"></div>` +
      srow("Look for updates", "Asks GitHub once each time Orbem starts. Uses your GitHub CLI sign-in.", sw("check_updates", s.check_updates !== false)) +
      srow("Model", esc([state.status.model, state.status.adapter].filter(Boolean).join(" + ") || "not loaded"), "") +
      srow("Inference", esc(state.status.backend || ""), "") +
      srow("Device", esc(state.status.device || "not loaded"), "") +
      srow("Open-source licences", "The libraries Orbem is built with", `<button class="ghost" id="ab-lic">Show</button>`) +
      srow("Privacy", "Chats, settings and the model stay on this PC. Only what is in your second brain is uploaded, and only when you back that up to GitHub. Links in replies aren't opened and images aren't loaded.", "");
  }
  body.innerHTML = `<div class="inner">${html}</div>`;
  hydrateIcons(body);
  if (sec === "model") renderModelStatusTable();
  if (sec === "assistant") { renderAssistantState(); listMics(); }
  if (sec === "mail") $("#ml-address")?.addEventListener("input", renderMailHelp);
  if (sec === "hardware") { renderHardwareUse(); refreshHardware(); }
  if (sec === "models") {
    $("#get-form").onsubmit = (e) => { e.preventDefault(); findModels(); };
    renderFound(); renderDownload();
    if (!hw.info) refreshHardware().then(renderFound);
  }
  if (sec === "about") renderUpdate();
  if (sec === "personalization") { const ci = $("#ci"); const upd = () => ($("#ci-count").textContent = `${ci.value.length} / 4000`); ci.oninput = upd; upd(); }
}
function adapterName(s) { const parts = (s.adapter_path || "").split(/[\\/]/).filter(Boolean); return (parts.at(-1) === "adapter" ? parts.at(-2) : parts.at(-1)) || "adapter"; }
function renderModelStatusTable() { const t = $("#model-status-table"); if (t) t.innerHTML = statusTable(state.status); }

// ---------------------------------------------------------------- settings: GPU, CPU & RAM
// Changes wait in hw.draft until Save, because every one of them reloads the model.
const HW_DEFAULTS = { hw_mode: "auto", hw_gpus: [], hw_gpu_limit_mib: 0, gguf_gpu_margin_mib: 1536, hw_ram_limit_mib: 0, hw_cache_ram_mib: 2048, hw_ram_mode: "auto", hw_threads: 0, hw_priority: "normal", hw_kv_place: "gpu", hw_kv_type: "q8_0" };
// limits for every model, or only for the one that is selected
let limitsFor = null;
const ownLimits = () => (state.settings.limits_by_model || {})[fileName(state.settings.gguf_path || "")] || {};
const limitsAreOwn = () => state.settings.model_choice === "gguf" && (limitsFor ?? (Object.keys(ownLimits()).length ? "one" : "all")) === "one";
function limitScope() {
  if (state.settings.model_choice !== "gguf") return "";
  const own = limitsAreOwn(), name = currentModel()?.label || fileName(state.settings.gguf_path || "");
  return srow("Limits below apply to", own ? `Only ${esc(name)}. Anything you leave at the shared value follows it.` : "Every GGUF model that has no limits of its own",
    `<span class="seg" data-limits>${[["all", "All models"], ["one", "This model"]].map(([v, l]) => `<button data-v="${v}" class="${(v === "one") === own ? "on" : ""}" aria-pressed="${(v === "one") === own}">${l}</button>`).join("")}</span>`);
}
function limitInput(key, label, min, max) {
  const own = limitsAreOwn(), v = (own ? ownLimits()[key] : null) ?? state.settings[key];
  return `<input aria-label="${label}" class="input" style="width:110px" type="number" min="${min}" max="${max}" step="${key === "temperature" ? "any" : 1}" data-${own ? "own" : "num"}="${key}" value="${v}">`;
}
const hw = { info: null, draft: {}, asking: false };
const hwGb = (mib) => `${(mib / 1024).toFixed(1).replace(/\.0$/, "")} GB`;
const hwFill = (v, min, max) => `${((v - min) / (max - min || 1)) * 100}%`;
const hwLayers = () => (hw.draft.layers ?? (state.settings.gguf_layers_by_model || {})[fileName(state.settings.gguf_path || "")] ?? 0);
const HW_SLIDERS = {   // what a slider's value means in words
  hw_gpu_limit_mib: (v) => (v ? hwGb(v) : "No limit"), gguf_gpu_margin_mib: hwGb, hw_ram_limit_mib: (v) => (v ? hwGb(v) : "No limit"),
  hw_cache_ram_mib: (v) => (v ? hwGb(v) : "Off"), hw_threads: (v) => (v ? `${v} of ${hw.info?.threads || "?"}` : "Automatic"),
};
function hardwarePage(head) {
  const v = { ...HW_DEFAULTS, ...state.settings, ...hw.draft }, i = hw.info, gguf = state.settings.model_choice === "gguf";
  const pick = (key, opts) => `<span class="seg" data-hw="${key}">${opts.map(([o, l]) => `<button data-v="${o}" class="${o === v[key] ? "on" : ""}" aria-pressed="${o === v[key]}">${l}</button>`).join("")}</span>`;
  // the first step after 0 ("no limit") is the smallest useful one
  const slide = (key, label, min, max, step) => `<input type="range" class="hw-range" aria-label="${label}" data-hw-range="${key}" min="${min}" max="${Math.max(max, v[key])}" step="${step}" value="${v[key]}" style="--fill:${hwFill(v[key], min, Math.max(max, v[key]))}"><output class="hw-val">${HW_SLIDERS[key](v[key])}</output>`;
  const gpus = i?.gpus || [], cardMax = Math.max(0, ...gpus.map((g) => g.total_mib)) || 24576, cpu = v.hw_mode === "cpu";
  const where = { auto: "Uses the GPU first and puts what doesn't fit on the CPU. Best for most models.", gpu: "Fastest, but the whole model and its context have to fit in GPU memory.",
    cpu: "Leaves the GPU free for games and other apps. Much slower.", custom: "You decide how many of the model's layers go on the GPU." }[v.hw_mode];
  return head("GPU, CPU & RAM", "Decide what your models may use on this computer. For GGUF models (llama.cpp).") +
    (gguf ? "" : `<p class="muted">You're using a different engine now, so these choices apply when you pick a GGUF model.</p>`) +
    `<div id="hw-use" aria-live="polite"></div>` +
    srow("Run the model on", where, pick("hw_mode", [["auto", "Automatic"], ["gpu", "GPU only"], ["cpu", "CPU only"], ["custom", "Custom"]])) +
    (v.hw_mode === "custom" ? srow("Layers on the GPU", `For ${esc(currentModel()?.label || "this model")}${state.status.layers ? `, which has ${state.status.layers} layers` : ""}. More layers are faster and need more GPU memory. The rest runs on the CPU.`,
      `<input aria-label="Layers on the GPU" class="input" style="width:110px" type="number" min="0" max="999" id="hw-layers" value="${hwLayers()}">`) : "") +
    (gpus.length > 1 && !cpu ? srow("Graphics cards", "Choose which ones to use. None selected means all of them.",
      `<span class="hw-cards">${gpus.map((g) => `<label><input type="checkbox" data-hw-gpu="${esc(g.id)}"${v.hw_gpus.includes(g.id) ? " checked" : ""}> ${esc(g.name)} <small class="muted">${esc(g.id)}, ${hwGb(g.total_mib)}</small></label>`).join("")}</span>`) : "") +
    (cpu ? "" : srow("GPU memory limit", v.hw_mode === "auto" ? `The most a model may take${gpus.length > 1 ? " on each card" : ""}. What doesn't fit runs on the CPU.` : "A model that needs more than this isn't loaded.", slide("hw_gpu_limit_mib", "GPU memory limit", 0, cardMax, 512))) +
    (v.hw_mode === "auto" ? srow("Keep free on the GPU", "Room for your desktop and other apps", slide("gguf_gpu_margin_mib", "GPU memory to keep free", 512, 8192, 256)) : "") +
    srow("RAM limit", "The most a model may take. The chat cache shrinks first. A model that still needs more isn't loaded.", slide("hw_ram_limit_mib", "RAM limit", 0, i?.ram_total_mib || 65536, 1024)) +
    srow("Chat cache in RAM", "Keeps recent chats ready, so going back to one is quicker", slide("hw_cache_ram_mib", "Chat cache in RAM", 0, 32768, 512)) +
    srow("How the model uses RAM", { auto: "Reads the model from disk as needed. Your system can take the RAM back.", lock: "Keeps the model in RAM so it never slows down after a break. Other apps can't use that RAM.", full: "Copies the whole model into RAM first. Slower to load; helps with slow disks." }[v.hw_ram_mode],
      pick("hw_ram_mode", [["auto", "As needed"], ["lock", "Keep in RAM"], ["full", "Load fully"]])) +
    (cpu ? "" : srow("Keep the context on", "The context window is the model's memory of your chat. In RAM it leaves more GPU memory for the model, but replies get slower.", pick("hw_kv_place", [["gpu", "GPU"], ["ram", "RAM"]]))) +
    srow("Context precision", "Small needs half as much memory as Balanced and can make long chats less accurate. Full needs twice as much.", pick("hw_kv_type", [["q4_0", "Small"], ["q8_0", "Balanced"], ["f16", "Full"]])) +
    srow("CPU threads", "How much of the processor a model may use. Fewer threads leave more for other apps.", slide("hw_threads", "CPU threads", 0, i?.threads || 16, 1)) +
    srow("CPU priority", "Low keeps this computer responsive while a model works", pick("hw_priority", [["low", "Low"], ["normal", "Normal"], ["high", "High"]])) +
    `<div class="row hw-actions"><button class="ghost" id="hw-reset">Reset</button><button class="ghost" id="hw-unload"></button><span class="saved" id="hw-saved"></span><button class="primary" id="hw-save">Save and reload model</button></div>`;
}
const hwChanged = () => Object.keys(hw.draft).length > 0;
function hwSet(key, value) {
  const same = JSON.stringify(value) === JSON.stringify(key === "layers" ? (state.settings.gguf_layers_by_model || {})[fileName(state.settings.gguf_path || "")] ?? 0 : state.settings[key] ?? HW_DEFAULTS[key]);
  if (same) delete hw.draft[key]; else hw.draft[key] = value;
  renderHardwareUse();
}
/// Bars for what is in use now, what the loaded model takes, and the state of the buttons.
function renderHardwareUse() {
  const box = $("#hw-use"), i = hw.info, st = state.status;
  if (!box) return;
  const bar = (name, used, total) => `<div class="hw-bar"><div><b>${esc(name)}</b><span class="muted">${used == null ? hwGb(total) : `${hwGb(used)} of ${hwGb(total)} in use`}</span></div>${used == null ? "" : `<i role="img" aria-label="${Math.round((used / total) * 100)}% in use"><u style="width:${Math.min(100, (used / total) * 100)}%"></u></i>`}</div>`;
  const loaded = st.state === "ready" || st.state === "generating", busy = st.state === "starting" || st.state === "loading";
  const nvidia = (i?.gpus || []).filter((g) => g.id.startsWith("CUDA"));
  const takes = loaded && st.ram_gb != null ? `${st.vram_allocated_gb} GB of GPU memory and ${st.ram_gb} GB of RAM` : "";
  box.innerHTML = (i ? i.gpus.map((g) => bar(g.name, nvidia.length === i.gpu_used.length && nvidia.includes(g) ? i.gpu_used[nvidia.indexOf(g)] : null, g.total_mib)).join("")
      + (i.gpus.length ? "" : `<p class="muted">llama.cpp found no graphics card it can use, so models run on the CPU.</p>`)
      + (i.ram_total_mib ? bar("RAM", i.ram_total_mib - i.ram_free_mib, i.ram_total_mib) : "") : `<p class="muted">Checking this computer…</p>`)
    + `<p class="muted">${st.state === "error" ? `<span class="error">${esc(st.error || "Model error")}</span>` : loaded ? `${esc(st.model || "The model")} is loaded${takes ? ` and takes ${takes}` : ""}. ${esc(st.device || "")}` : busy ? "Loading the model…" : "No model is loaded."}</p>`;
  const un = $("#hw-unload"), save = $("#hw-save");
  un.textContent = loaded ? "Unload model" : "Load model";
  un.disabled = busy;
  save.disabled = !hwChanged();
  if (hwChanged()) $("#hw-saved").textContent = "";
}
async function refreshHardware() {
  if (hw.asking) return;
  hw.asking = true;
  const first = !hw.info;
  try { hw.info = await invoke("hardware_info"); } catch { /* the page works without the bars */ } finally { hw.asking = false; }
  if (state.view !== "settings" || state.settingsSection !== "hardware") return;
  if (first && hw.info) renderSettingsSection(); else renderHardwareUse();   // the first answer also sets the sliders' ranges
}
async function saveHardware() {
  const { layers, ...patch } = hw.draft;
  if (layers != null) patch.gguf_layers_by_model = { ...(state.settings.gguf_layers_by_model || {}), [fileName(state.settings.gguf_path || "")]: layers };
  try {
    const r = await saveSettings(patch);
    hw.draft = {};
    renderHardwareUse();
    $("#hw-saved").textContent = r.reloaded ? "Saved. Reloading the model…" : "Saved";
  } catch { /* saveSettings showed why */ }
}

// ---------------------------------------------------------------- settings: get models
const getModels = { link: "", found: null, error: "", job: null };
const bytes = (n) => (n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(n / 1e6))} MB`);
const working = (btn, on) => { if (btn) { btn.toggleAttribute("data-busy", on); btn.disabled = on; } };
/// Rough: the model plus some room for its context.
function fitText(size) {
  const i = hw.info, need = size / 1048576 * 1.15;
  if (!i || !i.ram_total_mib) return "";
  const gpu = i.gpus.reduce((n, g) => n + g.total_mib, 0);
  if (gpu && need < gpu * 0.92) return "Should fit on your GPU";
  if (need < gpu * 0.9 + i.ram_total_mib * 0.75) return gpu ? "Should run on GPU and CPU together, slower" : "Should run on the CPU";
  return "Probably too big for this computer";
}
async function findModels() {
  const btn = $("#get-find");
  Object.assign(getModels, { link: $("#get-link").value.trim(), found: null, error: "" });
  working(btn, true);
  try { getModels.found = await invoke("find_models", { link: getModels.link }); } catch (e) { getModels.error = errText(e); }
  working(btn, false);
  renderFound();
}
function renderFound() {
  const box = $("#get-list"), f = getModels.found;
  if (!box) return;
  if (getModels.error) return void (box.innerHTML = `<p class="error" role="alert">${esc(getModels.error)}</p>`);
  if (!f) return void (box.innerHTML = `<p class="muted">Paste the link of a model page, a folder or a single file. Smaller versions of the same model are faster and a little less accurate.</p>`);
  if (f.others.length) return void (box.innerHTML = `<h3 class="get-title">${esc(f.repo)}</h3><p class="muted">This page has the original files, which Orbem can't run. These pages have the model as GGUF:</p>` +
    f.others.map((r) => srow(esc(r), "", `<button class="ghost" data-find="${esc(r)}">Show files</button>`)).join(""));
  const busy = ["downloading", "checking"].includes(getModels.job?.state);
  box.innerHTML = `<h3 class="get-title">${esc(f.repo)}</h3>${f.vision ? `<p class="muted">Can read images. Its image reader (${bytes(f.vision.size)}) is included.</p>` : ""}` +
    f.choices.map((c) => srow(esc(c.name), [bytes(c.size), fitText(c.size)].filter(Boolean).join(". "),
      c.have ? `<span class="muted">Downloaded</span>` : `<button class="ghost" data-get="${esc(c.name)}"${busy ? " disabled" : ""}>Download</button>`)).join("");
}
async function startModelDownload(name, btn) {
  working(btn, true);
  try { await invoke("download_model", { link: getModels.link, name }); } catch (e) { showNote(errText(e), true); }
  working(btn, false);
  getModels.job = await invoke("download_progress").catch(() => null);
  renderDownload(); renderFound();
}
function renderDownload() {
  const box = $("#get-job"), j = getModels.job;
  if (!box) return;
  if (!j || j.state === "stopped" && !j.total) return void (box.innerHTML = "");
  const pct = j.total ? (j.done / j.total) * 100 : 0, left = j.per_second ? (j.total - j.done) / j.per_second : 0;
  const time = left > 5400 ? `about ${Math.round(left / 3600)} h left` : left > 90 ? `about ${Math.round(left / 60)} min left` : left ? "about a minute left" : "";
  const line = { downloading: [`${bytes(j.done)} of ${bytes(j.total)}`, j.per_second ? `${bytes(j.per_second)} per second` : "", time].filter(Boolean).join(", "), checking: "Checking what is already downloaded…",
    done: "Ready to use", stopped: `Stopped at ${bytes(j.done)} of ${bytes(j.total)}. Download it again to go on from there.`, error: j.error }[j.state];
  const going = j.state === "downloading" || j.state === "checking";
  box.innerHTML = `<div class="get-job"><div class="hw-bar"><div><b>${esc(j.name)}</b><span class="muted">${going ? Math.floor(pct) + "%" : ""}</span></div>${going ? `<i role="progressbar" aria-valuenow="${Math.floor(pct)}" aria-label="Download"><u style="width:${pct}%"></u></i>` : ""}</div>
    <div class="get-line"><span class="${j.state === "error" ? "error" : "muted"}">${esc(line || "")}</span>${going ? `<button class="ghost sm" id="get-stop">Stop</button>` : j.state === "done" ? `<button class="primary sm" id="get-use">Use this model</button>` : ""}</div></div>`;
}
function onDownload(p) {
  const was = getModels.job?.state;
  getModels.job = p;
  renderDownload();
  if (p.state === was) return;
  if (p.state === "done" && getModels.found) getModels.found.choices.filter((c) => c.name === p.name).forEach((c) => (c.have = true));
  renderFound();
  const away = !(state.view === "settings" && state.settingsSection === "models");
  if (p.state === "done" && away) showNote(`${p.name} is downloaded.`, false, { label: "Use it", act: useDownloaded });
  if (p.state === "error" && away) showNote(`${p.name}: ${p.error}`, true);
}
async function useDownloaded() {
  state.models = await invoke("list_models").catch(() => state.models || []);
  const m = state.models.find((x) => x.path === getModels.job?.path);
  if (m) await switchModel(m).catch(() => {}); else showNote("The model isn't in the menu. Open the model menu to look for it.", true);
}

// ---------------------------------------------------------------- settings: updates
const upd = { version: "", release: null, state: "", error: "" };   // state: "" | checking | installing | installed
function renderUpdate() {
  const box = $("#update-box");
  if (!box) return;
  const r = upd.release, linux = document.documentElement.dataset.platform === "linux";
  const say = upd.state === "installed" ? (linux ? "Installed. Close Orbem and open it again to use it." : "Installed. Restart Orbem to use it.")
    : upd.state === "installing" ? `Downloading Orbem ${r.tag}…` : upd.error ? `<span class="error" role="alert">${esc(upd.error)}</span>`
    : r?.newer ? `Orbem ${esc(r.tag)} is available${r.size ? ` (${bytes(r.size)})` : ""}. Your chats and settings stay.` : r ? "You have the latest version." : "";
  const btn = upd.state === "installed" ? (linux ? "" : `<button class="primary" id="up-restart">Restart Orbem</button>`)
    : r?.newer ? `<button class="primary" id="up-install"${upd.state ? " data-busy disabled" : ""}>Update to ${esc(r.tag)}</button>` : `<button class="ghost" id="up-check"${upd.state ? " data-busy disabled" : ""}>Check for updates</button>`;
  box.innerHTML = srow(`Orbem ${esc(upd.version)}`, say, btn) + (r?.newer && r.notes ? `<details class="up-notes"><summary>What's new in ${esc(r.tag)}</summary><div class="body" id="up-notes"></div></details>` : "");
  if (r?.newer && r.notes) invoke("render_markdown", { text: r.notes }).then((h) => { const n = $("#up-notes"); if (n) n.innerHTML = h; }).catch(() => {});
}
async function checkUpdate(quiet) {
  if (upd.state) return;
  Object.assign(upd, { state: "checking", error: "" }); renderUpdate();
  try { upd.release = await invoke("check_update"); } catch (e) { if (!quiet) upd.error = errText(e); }
  upd.state = ""; renderUpdate();
  if (quiet && upd.release?.newer) showNote(`Orbem ${upd.release.tag} is available.`, false, { label: "See update", act: () => openSettings("about") });
}
async function installUpdate() {
  Object.assign(upd, { state: "installing", error: "" }); renderUpdate();
  try { await invoke("install_update"); upd.state = "installed"; } catch (e) { upd.state = ""; upd.error = errText(e); }
  renderUpdate();
}

const settingsBody = $("#settings-body");
settingsBody.addEventListener("change", async (e) => {
  if (e.target.id === "as-mic") { const o = e.target.selectedOptions[0]; return void saveSettings({ microphone: o.value, microphone_name: o.value ? o.textContent : "" }).catch(() => {}); }
  const f = e.target.dataset.field;
  if (f) { await saveSettings({ [f]: e.target.value.trim() }).catch(() => {}); }
  const r = e.target.dataset.range;
  if (r) await saveSettings({ [r]: Number(e.target.value) }).catch(() => {});
});
let plFilterTimer;
settingsBody.addEventListener("input", (e) => {
  const range = e.target.dataset.hwRange;
  if (range) {
    let n = Number(e.target.value);
    const least = { hw_gpu_limit_mib: 1024, hw_ram_limit_mib: 2048 }[range];
    if (n && least && n < least) n = least;
    e.target.nextElementSibling.textContent = HW_SLIDERS[range](n);
    e.target.style.setProperty("--fill", hwFill(n, Number(e.target.min), Number(e.target.max)));
    return hwSet(range, n);
  }
  if (e.target.id === "hw-layers") return hwSet("layers", Math.max(0, Math.min(999, Math.round(Number(e.target.value) || 0))));
  if (e.target.dataset.hwGpu) return hwSet("hw_gpus", [...settingsBody.querySelectorAll("[data-hw-gpu]:checked")].map((c) => c.dataset.hwGpu));
  if (e.target.id === "pl-q") {
    clearTimeout(plFilterTimer);
    plFilterTimer = setTimeout(async () => {
      state.pluginFilter = { ...(state.pluginFilter || {}), q: e.target.value };
      await renderSettingsSection();
      const q = $("#pl-q"); q.focus(); q.setSelectionRange(q.value.length, q.value.length);
    }, 200);
  }
  if (e.target.id === "pl-on") { state.pluginFilter = { ...(state.pluginFilter || {}), on: e.target.checked }; renderSettingsSection(); }
  if (e.target.dataset.range === "font_size") { $("#fs-val").textContent = e.target.value + "px"; document.documentElement.style.setProperty("--fs", e.target.value + "px"); }
  if (e.target.dataset.range === "voice_rate") $("#vr-val").textContent = Number(e.target.value).toFixed(1) + "×";
  if (e.target.dataset.range === "glass_tint") { $("#gt-val").textContent = Math.round(e.target.value * 100) + "%"; document.documentElement.style.setProperty("--tint", e.target.value); }
});
settingsBody.addEventListener("click", async (e) => {
  const t = e.target.closest("button, .list-item");
  if (!t) return;
  const sec = state.settingsSection;
  if (t.dataset.switch && t.dataset.switch.startsWith("plugin:")) {
    const id = t.dataset.switch.slice(7);
    try {
      state.plugins = await invoke("set_plugin_enabled", { id, enabled: !t.classList.contains("on") });
      state.settings = await invoke("get_settings");
      t.classList.toggle("on");
    } catch (err) { showNote(errText(err), true); }
    return;
  }
  if (t.id === "pl-add") {
    try {
      state.plugins = await invoke("add_plugin_dir", {});
      state.settings = await invoke("get_settings");
      showNote("Plugin folder added and its plugins enabled.");
    } catch (err) { if (errText(err) !== "cancelled") showNote(errText(err), true); }
    return renderSettingsSection();
  }
  if (t.id === "pl-open") { const p = await invoke("app_paths"); return invoke("reveal_path", { path: p.plugins }).catch((err) => showNote(errText(err), true)); }
  if (t.dataset.rmdir) {
    state.plugins = await invoke("remove_plugin_dir", { path: t.dataset.rmdir });
    state.settings = await invoke("get_settings");
    return renderSettingsSection();
  }
  if (t.dataset.mcpdel != null || t.id === "mcp-add" || t.id === "mcp-import" || (t.dataset.switch || "").startsWith("mcp:")) {
    const list = [...(state.settings.mcp_servers || [])];
    if (t.dataset.mcpdel != null) list.splice(Number(t.dataset.mcpdel), 1);
    if ((t.dataset.switch || "").startsWith("mcp:")) { const i = Number(t.dataset.switch.slice(4)); list[i] = { ...list[i], enabled: !list[i].enabled }; }
    if (t.id === "mcp-add") {
      const parts = ($("#mcp-cmd").value.match(/"[^"]*"|\S+/g) || []).map((p) => p.replace(/^"|"$/g, ""));
      const env = Object.fromEntries($("#mcp-env").value.split("\n").map((l) => l.trim()).filter((l) => l.includes("=")).map((l) => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()]));
      if (!$("#mcp-name").value.trim() || !parts.length) return showNote("Give the connector a name and a command.", true);
      list.push({ name: $("#mcp-name").value.trim(), command: parts[0], args: parts.slice(1), env, enabled: true });
    }
    if (t.id === "mcp-import") {
      try {
        const found = await invoke("import_claude_desktop_mcp");
        const fresh = found.filter((f) => !list.some((x) => x.name.toLowerCase() === f.name.toLowerCase()));
        list.push(...fresh);
        showNote(fresh.length ? `Imported ${fresh.length} connector${fresh.length === 1 ? "" : "s"} (switched off: turn on the ones you want).` : "Nothing new to import.");
      } catch (err) { return showNote(errText(err), true); }
    }
    showNote("Saving connectors…");
    try { await invoke("save_mcp_servers", { servers: list }); state.settings = await invoke("get_settings"); }
    catch (err) { showNote(errText(err), true); }
    return renderSettingsSection();
  }
  if (t.dataset.help) return invoke("open_help", { page: t.dataset.help }).catch((e) => showNote(errText(e), true));
  if (t.dataset.mailRm) {
    if (!(await confirmDialog("Remove this account?", `Orbem forgets the password for ${t.dataset.mailRm}. Your emails stay where they are.`, "Remove"))) return;
    await act(invoke("mail_remove", { address: t.dataset.mailRm }));
    state.settings = await invoke("get_settings");
    return renderSettingsSection();
  }
  if (t.dataset.asRm) {
    await saveSettings({ assistant_folders: (state.settings.assistant_folders || []).filter((_, i) => i !== Number(t.dataset.asRm)) }).catch(() => {});
    return renderSettingsSection();
  }
  if (t.dataset.rmrule || t.dataset.rmcheck) {
    await (t.dataset.rmrule ? invoke("remove_allow_rule", { folder: t.dataset.folder, rule: t.dataset.rmrule }) : invoke("project_check", { folder: t.dataset.rmcheck, command: "" }))
      .catch((err) => showNote(errText(err), true));
    return renderSettingsSection();
  }
  if (t.dataset.memdel) { await invoke("delete_memory", { id: Number(t.dataset.memdel) }).catch((err) => showNote(errText(err), true)); return renderSettingsSection(); }
  if (t.id === "mem-add") {
    const v = $("#mem-new").value.trim();
    if (v) { await invoke("add_memory", { content: v }).catch((err) => showNote(errText(err), true)); return renderSettingsSection(); }
    return;
  }
  if (t.id === "mem-clear") {
    if (await confirmDialog("Clear memory?", "Every saved memory will be deleted. Chats are not affected.", "Clear memory")) { await invoke("clear_memories"); renderSettingsSection(); }
    return;
  }
  if (t.dataset.switch) {
    const key = t.dataset.switch;
    if (sec === "model") { t.classList.toggle("on"); return; }          // model section saves with the Save button
    await saveSettings({ [key]: !t.classList.contains("on") }).catch(() => {});
    return renderSettingsSection();
  }
  if (t.dataset.forget || t.dataset.forgetAll) {
    if (t.dataset.forgetAll && !(await confirmDialog("Forget this folder's work?", "New chats won't know what was already done there. Your files and chats don't change.", "Forget all"))) return;
    await act(invoke("forget_work", { folder: t.dataset.folder || t.dataset.forgetAll, id: t.dataset.forget || null }));
    return renderSettingsSection();
  }
  if (t.closest("[data-limits]")) { limitsFor = t.dataset.v; return renderSettingsSection(); }
  if (t.dataset.find) { $("#get-link").value = t.dataset.find; return findModels(); }
  if (t.dataset.get) return startModelDownload(t.dataset.get, t);
  const hwSeg = t.closest("[data-hw]");
  if (hwSeg && t.dataset.v) {
    hwSet(hwSeg.dataset.hw, t.dataset.v);
    await renderSettingsSection();
    return settingsBody.querySelector(`[data-hw="${hwSeg.dataset.hw}"] [data-v="${t.dataset.v}"]`)?.focus();
  }
  const segEl = t.closest("[data-seg]");
  if (segEl && t.dataset.v) { await saveSettings({ [segEl.dataset.seg]: t.dataset.v }).catch(() => {}); return renderSettingsSection(); }
  switch (t.id) {
    case "g-pc": await setPcControl(!state.settings.pc_control); return renderSettingsSection();
    case "br-on": if (!state.settings.brain) await invoke("brain_create").catch((e) => showNote(errText(e), true)); await saveSettings({ brain: !state.settings.brain }).catch(() => {}); renderRail(); return renderSettingsSection();
    case "br-map": return showView("brainmap");
    case "br-pick": { const f = await invoke("pick_folder", {}).catch(() => null); if (f) await saveSettings({ brain_dir: f }).catch(() => {}); return renderSettingsSection(); }
    case "br-show": { const b = await invoke("brain_status"); return invoke("open_folder", { path: b.folder }).catch((e) => showNote(errText(e), true)); }
    case "br-now": t.disabled = true; showNote(await invoke("brain_backup_now").catch(errText)); return renderSettingsSection();
    case "as-on": await setAssistant(!state.settings.assistant); return renderSettingsSection();
    case "as-try": return invoke("assistant_toggle");
    case "as-resume": return invoke("assistant_resume");
    case "as-mail": return openSettings("mail");
    case "ml-add": return addMail(t);
    case "as-hear": return hearAssistant();
    case "as-listen": return tryMic(t);
    case "as-wake": await setWake(!state.settings.assistant_wake); return renderSettingsSection();
    case "as-add": {
      const f = await invoke("pick_folder", {}).catch(() => null);
      if (!f) return;
      const list = state.settings.assistant_folders || [];
      if (!list.includes(f)) await saveSettings({ assistant_folders: [...list, f] }).catch(() => {});
      return renderSettingsSection();
    }
    case "g-pins": return setSidebar(!sidebarHidden());
    case "n-test": showNote("Switch to another window. The notification comes in 3 seconds."); setTimeout(() => notifyDone(true), 3000); return;
    case "v-test": { const u = new SpeechSynthesisUtterance("Hi! This is how Orbem reads replies aloud."); applyVoice(u); speechSynthesis.cancel(); speechSynthesis.speak(u); return; }
    case "i-import":
      try {
        const r = await invoke("import_data");
        await refreshAll();
        showNote(`Imported ${r.conversations} chats (${r.messages} messages) and ${r.projects} projects.`);
      } catch (err) { if (errText(err) !== "cancelled") showNote(errText(err), true); }
      return;
    case "s-clearlog": await invoke("clear_log"); showNote("Model log cleared."); return renderSettingsSection();
    case "s-open": { const p = await invoke("app_paths"); return invoke("reveal_path", { path: p.database }); }
    case "b-open": setBrowser(true); if (!br.opened && state.settings.browser_home) browserGo(state.settings.browser_home); return;
    case "t-open": return setTerminal(true);
    case "w-open": return invoke("open_folder", { path: state.settings.workspace_dir }).catch((err) => showNote(errText(err), true));
    case "git-open": review.folder = state.settings.project_root; return showView("review");
    case "ci-save": {
      try { await saveSettings({ custom_instructions: $("#ci").value }); $("#ci-saved").textContent = "Saved"; } catch {}
      return;
    }
    case "model-save": {
      const patch = {};
      settingsBody.querySelectorAll("[data-num]").forEach((i) => (patch[i.dataset.num] = Number(i.value)));
      settingsBody.querySelectorAll("[data-path]").forEach((i) => (patch[i.dataset.path] = i.value.trim()));
      const own = [...settingsBody.querySelectorAll("[data-own]")];
      if (own.length) {
        const all = { ...(state.settings.limits_by_model || {}) }, name = fileName(state.settings.gguf_path || ""), mine = {};
        for (const i of own) if (Number(i.value) !== state.settings[i.dataset.own]) mine[i.dataset.own] = Number(i.value);
        if (Object.keys(mine).length) all[name] = mine; else delete all[name];
        patch.limits_by_model = all;
      }
      settingsBody.querySelectorAll("[data-switch]").forEach((b) => (patch[b.dataset.switch] = b.classList.contains("on")));
      try {
        const r = await saveSettings(patch);
        $("#model-saved").textContent = r.reloaded ? "Saved. Reloading the model…" : "Saved";
      } catch (err) { $("#model-saved").textContent = ""; }
      return;
    }
    case "model-reload": return invoke("reload_model");
    case "model-hw": return openSettings("hardware");
    case "get-stop": return invoke("stop_download");
    case "get-use": return useDownloaded();
    case "ab-lic": return void formDialog({ title: "Open-source licences", ok: "Close", wide: true, text: await invoke("licenses") });
    case "up-check": return checkUpdate(false);
    case "up-install": return installUpdate();
    case "up-restart": return invoke("restart_app").catch((err) => showNote(errText(err), true));
    case "hw-save": return saveHardware();
    case "hw-reset": for (const [k, d] of Object.entries(HW_DEFAULTS)) hwSet(k, d); return renderSettingsSection();
    case "hw-unload":
      try { await invoke(["ready", "generating"].includes(state.status.state) ? "unload_model" : "reload_model"); } catch (err) { showNote(errText(err), true); }
      return;
    case "d-export": {
      try { const path = await invoke("export_all"); showNote(`Saved to ${path}`); invoke("reveal_path", { path }).catch(() => {}); } catch (err) { showNote(errText(err), true); }
      return;
    }
    case "d-archive":
      if (await confirmDialog("Archive all chats?", "Every chat moves to Archived chats. You can unarchive them later.", "Archive all")) { await act(invoke("archive_all")); newChat(null); openSettings("data"); }
      return;
    case "d-delete":
      if (await confirmDialog("Delete all chats?", "Every chat and message will be permanently deleted. This can't be undone.", "Delete all")) { await act(invoke("delete_all_conversations")); newChat(null); openSettings("data"); }
      return;
  }
  if (t.dataset.unarch) { await act(invoke("set_archived", { id: t.dataset.unarch, archived: false })); return renderSettingsSection(); }
  if (t.dataset.delarch) {
    if (await confirmDialog("Delete chat?", "This archived chat will be permanently deleted.")) { await act(invoke("delete_conversation", { id: t.dataset.delarch })); renderSettingsSection(); }
    return;
  }
  if (t.dataset.arch) { await openHit(t.dataset.arch); }
});

// ---------------------------------------------------------------- customize: plugins & skills
const CAT_ORDER = ["development", "productivity", "database", "testing", "security", "monitoring", "deployment", "design", "automation", "learning", "migration", "math", "location", "other"];
const catLabel = (c) => c.charAt(0).toUpperCase() + c.slice(1);
const cust = { tab: "plugins", scope: "public", q: "", cat: null, catalog: [] };
function avatar(name, small) {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  const size = small ? "width:20px;height:20px;font-size:11px;border-radius:6px;" : "";
  // monochrome: shades of grey from the name, so icons still differ
  return `<span class="pav" style="${size}background:hsl(0 0% ${18 + (h % 5) * 6}%);color:#f2f2f2">${esc((name[0] || "?").toUpperCase())}</span>`;
}
async function openCustomize(tab) {
  if (tab) cust.tab = tab;
  showView("customize");
  await loadCustomize();
}
async function loadCustomize() {
  cust.catalog = await invoke("plugin_catalog");
  state.plugins = await invoke("list_plugins");
  renderCustomize();
}
function renderCustomizeNav() {
  document.querySelectorAll("[data-ctab]").forEach((b) => b.classList.toggle("active", b.dataset.ctab === cust.tab));
  const inst = state.plugins.filter((p) => p.enabled);
  $("#cust-installed").innerHTML = inst.length
    ? inst.map((p) => `<button class="inst" data-pid="${esc(p.id)}">${avatar(p.name, true)}${esc(p.name)}</button>`).join("")
    : '<div class="none">Nothing installed yet</div>';
}
function pluginRows(entries) {
  return entries.map((e) => {
    const action = !e.path ? `<span class="ext" title="Not downloaded on this PC. Install it in Claude Code (/plugin install ${esc(e.name)}) and it appears here.">Get in Claude Code</span>`
      : e.enabled ? `<button class="pa added" data-pmenu="${esc(e.path)}" title="Installed: options">${icon("dots")}</button>`
      : `<button class="pa" data-pinstall="${esc(e.path)}" title="Install (enable)">${icon("plus")}</button>`;
    return `<div class="prow" data-pdetail="${esc(e.path || "")}" data-pname="${esc(e.name)}">${avatar(e.name)}<div class="pt"><b>${esc(e.name)}</b><span>${esc(e.description || "No description")}</span></div>${action}</div>`;
  }).join("");
}
function renderCustomize() {
  renderCustomizeNav();
  const body = $("#cust-body");
  if (cust.tab === "skills") return renderSkillsTab(body);
  const q = cust.q.toLowerCase();
  const personal = state.plugins.filter((p) => !p.source.startsWith("claude:"))
    .map((p) => ({ name: p.name, description: p.description, category: "personal", author: "", marketplace: p.source, path: p.id, enabled: p.enabled }));
  let list = cust.scope === "public" ? cust.catalog : personal;
  if (q) list = list.filter((e) => (e.name + " " + e.description + " " + e.category).toLowerCase().includes(q));
  const downloaded = cust.catalog.filter((e) => e.path).length;
  let html = `<div class="inner"><div class="cust-head"><div><h2>Plugins</h2>
      <p>Give your local model new commands, skills and agents. ${downloaded} of ${cust.catalog.length} Claude Code plugins are on this PC.</p></div>
    <div class="cust-tools"><label class="search-box">${icon("search")}<input id="cust-q" placeholder="Search plugins" value="${esc(cust.q)}"></label>
      <button class="icon-btn" id="cust-refresh" title="Rescan plugin folders">${icon("regen")}</button>
      <button class="add-btn" id="cust-add">Add ${icon("chev")}</button></div></div>
    <div class="tabs"><button data-scope="public" class="${cust.scope === "public" ? "on" : ""}">Public</button><button data-scope="personal" class="${cust.scope === "personal" ? "on" : ""}">Personal</button></div>`;
  if (cust.scope === "personal" && !personal.length) {
    html += `<div class="empty-box"><div class="eb-icon">${icon("plug")}</div><h4>No personal plugins yet</h4>
      Create a skill, or add a folder that contains Claude Code-format plugins.
      <div class="row"><button class="primary" id="cust-new-skill">Create a skill</button><button class="ghost" id="cust-add-folder">Add plugin folder…</button></div></div>`;
  } else if (!list.length) {
    html += `<div class="empty-box">No plugins match "${esc(cust.q)}".</div>`;
  } else if (cust.cat || q || cust.scope === "personal") {
    const title = cust.cat ? catLabel(cust.cat) : q ? `Results for "${esc(cust.q)}"` : "Your plugins";
    const shown = cust.cat ? list.filter((e) => e.category === cust.cat) : list;
    html += `<div class="cat-head">${cust.cat ? `<button id="cust-back">${icon("back")}</button>` : ""}${title} <small>${shown.length}</small></div><div class="pgrid">${pluginRows(shown)}</div>`;
  } else {
    // public overview: installed-on-this-PC first, then every category (6 each, "›" shows all)
    const avail = list.filter((e) => e.path);
    html += `<div class="cat-head">On this PC <small>${avail.length} ready to install</small></div><div class="pgrid">${pluginRows(avail.slice(0, 10))}</div>`;
    const cats = [...new Set(list.map((e) => e.category))].sort((a, b) => (CAT_ORDER.indexOf(a) + 99 * (CAT_ORDER.indexOf(a) < 0)) - (CAT_ORDER.indexOf(b) + 99 * (CAT_ORDER.indexOf(b) < 0)));
    for (const c of cats) {
      const inCat = list.filter((e) => e.category === c).sort((a, b) => (b.path ? 1 : 0) - (a.path ? 1 : 0));
      html += `<div class="cat-head"><button data-cat="${esc(c)}">${catLabel(c)} ${icon("chev")}</button><small>${inCat.length}</small></div><div class="pgrid">${pluginRows(inCat.slice(0, 6))}</div>`;
    }
  }
  body.innerHTML = html + "</div>";
  const qi = $("#cust-q");
  if (qi && document.activeElement !== qi && cust.focusSearch) { qi.focus(); qi.setSelectionRange(qi.value.length, qi.value.length); }
}
function renderSkillsTab(body) {
  const personal = state.plugins.find((p) => p.name === "personal" && p.source === "app folder");
  const mine = personal ? personal.items.filter((i) => i.kind === "skill") : [];
  const fromPlugins = state.plugins.filter((p) => p.enabled && p !== personal).flatMap((p) => p.items.filter((i) => i.kind !== "command").map((i) => ({ ...i, plugin: p.name })));
  const row = (i, own) => `<div class="prow" data-skill="${esc(i.slash)}">${avatar(i.name)}<div class="pt"><b>${esc(i.name)} <small class="muted" style="font-weight:400">${own ? "your skill" : esc(i.kind + " · " + i.plugin)}</small></b><span>${esc(i.description || "No description")}</span></div>
    ${own ? `<button class="pa" data-skillmenu="${esc(i.name)}" title="Options">${icon("dots")}</button>` : `<button class="pa" data-useskill="${esc(i.slash)}" title="Use in a new chat">${icon("arrowUp")}</button>`}</div>`;
  body.innerHTML = `<div class="inner"><div class="cust-head"><div><h2>Skills</h2><p>Reusable instructions the model follows when you attach them to a message (type / in the message box).</p></div>
    <div class="cust-tools"><button class="add-btn" id="cust-new-skill">${icon("plus")} Create skill</button></div></div>
    <div class="cat-head">Your skills <small>${mine.length}</small></div>
    ${mine.length ? `<div class="pgrid">${mine.map((i) => row(i, true)).join("")}</div>` : `<div class="empty-box"><div class="eb-icon">${icon("brain")}</div><h4>Teach the model your way of working</h4>e.g. "House Rust style", "How we write commit messages", "Review checklist".<div class="row"><button class="primary" id="cust-new-skill2">Create your first skill</button></div></div>`}
    <div class="cat-head">From installed plugins <small>${fromPlugins.length}</small></div>
    ${fromPlugins.length ? `<div class="pgrid">${fromPlugins.map((i) => row(i, false)).join("")}</div>` : '<div class="empty-box">Install plugins in the Plugins tab to get their skills and agents.</div>'}</div>`;
}
async function skillDialog(init = {}) {
  let text = "";
  if (init.slash) text = await invoke("plugin_item_text", { slash: init.slash }).catch(() => "");
  const v = await formDialog({
    title: init.name ? "Edit skill" : "Create a skill", ok: "Save", wide: true,
    fields: [
      { name: "name", label: "Name", value: init.name || "", placeholder: "e.g. rust-style" },
      { name: "description", label: "When to use it", value: init.description || "", placeholder: "e.g. Rust code style rules for my projects" },
      { name: "instructions", label: "Instructions", type: "textarea", value: text, placeholder: "e.g. Use anyhow for errors. Prefer iterators over index loops. Add doc comments to public items." },
    ],
  });
  if (!v) return;
  try {
    state.plugins = await invoke("create_skill", { name: v.name, description: v.description, instructions: v.instructions });
    showNote(`Skill saved. Use it with /personal:${v.name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")}`);
    state.settings = await invoke("get_settings");
    renderCustomize();
  } catch (e) { showNote(errText(e), true); }
}
async function pluginDetails(path, name) {
  const p = state.plugins.find((x) => x.id === path);
  const e = cust.catalog.find((x) => x.name === name) || {};
  const items = p ? p.items : [];
  const v = await formDialog({
    title: name, ok: !p ? "Close" : p.enabled ? "Uninstall" : "Install", danger: !!(p && p.enabled), wide: true,
    text: `${e.description || (p && p.description) || ""}\n\n${[e.category && "Category: " + catLabel(e.category), e.author && "By " + e.author, p ? "Source: " + p.source : "Not downloaded on this PC: install it in Claude Code first."].filter(Boolean).join(" · ")}`
      + (p && p.unsupported.length ? `\n\nNot supported here: ${p.unsupported.join(", ")}.` : "")
      + (items.length ? `\n\nIncludes ${items.length}: ` + items.map((i) => `/${i.slash} (${i.kind})`).join(", ") : p ? "\n\nNo commands, skills or agents." : ""),
  });
  if (v !== null && p) await setPluginEnabled(p.id, !p.enabled);
}
async function setPluginEnabled(id, on) {
  try {
    state.plugins = await invoke("set_plugin_enabled", { id, enabled: on });
    state.settings = await invoke("get_settings");
    cust.catalog = await invoke("plugin_catalog");
    const p = state.plugins.find((x) => x.id === id);
    showNote(on ? `${p ? p.name : "Plugin"} installed. Type / in a message to use it.` : `${p ? p.name : "Plugin"} uninstalled.`);
    renderCustomize();
  } catch (e) { showNote(errText(e), true); }
}
document.querySelectorAll("[data-ctab]").forEach((b) => b.addEventListener("click", () => { cust.tab = b.dataset.ctab; cust.cat = null; renderCustomize(); }));
$("#cust-installed").addEventListener("click", (e) => { const b = e.target.closest("[data-pid]"); if (b) { const p = state.plugins.find((x) => x.id === b.dataset.pid); pluginDetails(p.id, p.name); } });
$("#cust-body").addEventListener("input", (e) => {
  if (e.target.id !== "cust-q") return;
  clearTimeout(cust.t);
  cust.t = setTimeout(() => { cust.q = e.target.value; cust.cat = null; cust.focusSearch = true; renderCustomize(); cust.focusSearch = false; }, 180);
});
$("#cust-body").addEventListener("click", async (e) => {
  const t = e.target.closest("button, .prow");
  if (!t) return;
  if (t.dataset.scope) { cust.scope = t.dataset.scope; cust.cat = null; return renderCustomize(); }
  if (t.dataset.cat) { cust.cat = t.dataset.cat; return renderCustomize(); }
  if (t.id === "cust-back") { cust.cat = null; return renderCustomize(); }
  if (t.id === "cust-refresh") { await loadCustomize(); return showNote("Plugin folders rescanned."); }
  if (t.id === "cust-new-skill" || t.id === "cust-new-skill2") return skillDialog();
  if (t.id === "cust-add-folder") return addPluginFolder();
  if (t.id === "cust-add") return showMenu(t, [
    { icon: "brain", label: "Create a skill", desc: "Your own reusable instructions", act: () => skillDialog() },
    { icon: "folder", label: "Add plugin folder…", desc: "A Claude Code-format plugin or a folder of them", act: () => addPluginFolder() },
    { icon: "export", label: "Open the app's plugins folder", act: async () => { const p = await invoke("app_paths"); invoke("reveal_path", { path: p.plugins }); } },
  ]);
  if (t.dataset.pinstall) { e.stopPropagation(); return setPluginEnabled(t.dataset.pinstall, true); }
  if (t.dataset.pmenu) {
    e.stopPropagation();
    const id = t.dataset.pmenu, name = t.closest(".prow").dataset.pname;
    return showMenu(t, [
      { icon: "info", label: "Details", act: () => pluginDetails(id, name) },
      { icon: "x", label: "Uninstall", danger: true, act: () => setPluginEnabled(id, false) },
    ]);
  }
  if (t.dataset.skillmenu) {
    e.stopPropagation();
    const name = t.dataset.skillmenu;
    const it = state.plugins.find((p) => p.name === "personal").items.find((i) => i.name === name);
    return showMenu(t, [
      { icon: "arrowUp", label: "Use in a new chat", act: () => useSkill(it.slash) },
      { icon: "pencil", label: "Edit", act: () => skillDialog(it) },
      { icon: "trash", label: "Delete", danger: true, act: async () => {
        if (!(await confirmDialog("Delete skill?", `"${name}" will be deleted from your personal skills.`))) return;
        try { state.plugins = await invoke("delete_skill", { name }); renderCustomize(); showNote("Skill deleted."); } catch (err) { showNote(errText(err), true); }
      } },
    ]);
  }
  if (t.dataset.useskill) { e.stopPropagation(); return useSkill(t.dataset.useskill); }
  if (t.classList.contains("prow") && t.dataset.pname) return pluginDetails(t.dataset.pdetail, t.dataset.pname);
});
function useSkill(slash) {
  const it = enabledItems().find((i) => i.slash === slash);
  if (!it) return showNote("Install that plugin first.", true);
  state.currentAssistant = null;
  newChat(null);
  state.items = [{ slash: it.slash, kind: it.kind, name: it.name }];
  renderAttachments();
  showNote(`/${slash} will be sent with your next message.`);
}
async function addPluginFolder() {
  try {
    state.plugins = await invoke("add_plugin_dir", {});
    state.settings = await invoke("get_settings");
    showNote("Plugin folder added and its plugins installed.");
    if (state.view === "customize") { cust.scope = "personal"; await loadCustomize(); }
  } catch (err) { if (errText(err) !== "cancelled") showNote(errText(err), true); }
}

// ---------------------------------------------------------------- assistants (like GPTs)
async function loadAssistants() { state.assistants = (await invoke("list_assistants")).filter((a) => !a.id.startsWith("companion-")); }
async function renderAssistants() {
  await loadAssistants();
  const list = state.assistants;
  $("#assistants-page").innerHTML = `<div class="page-head"><h2>Assistants</h2><button class="primary" id="as-new">＋ Create</button></div>
    <p class="muted">Your own assistants: each one has its own instructions and conversation starters, and runs on your local model.</p>
    <div class="agrid">${list.map((a) => `<div class="acard" data-aid="${a.id}"><span class="ae">${esc(a.emoji || "🤖")}</span><b>${esc(a.name)}</b><span>${esc(a.description || a.instructions)}</span>
      <button class="more" data-amenu="${a.id}" title="Options">${icon("dots")}</button></div>`).join("")}
      <div class="acard new" id="as-new2">${icon("plus")}<b>Create an assistant</b><span>e.g. a Rust tutor, a SQL helper, a strict code reviewer</span></div></div>`;
}
async function assistantDialog(init = {}) {
  const v = await formDialog({
    title: init.id ? "Edit assistant" : "Create an assistant", ok: "Save", wide: true,
    fields: [
      { name: "emoji", label: "Icon (an emoji)", value: init.emoji || "🤖" },
      { name: "name", label: "Name", value: init.name || "", placeholder: "e.g. Rust Tutor" },
      { name: "description", label: "Description", value: init.description || "", placeholder: "e.g. Explains Rust concepts step by step" },
      { name: "instructions", label: "Instructions", type: "textarea", value: init.instructions || "", placeholder: "e.g. You are a patient Rust tutor. Explain with small examples, then give one exercise." },
      { name: "starters", label: "Conversation starters (one per line)", type: "textarea", value: (init.starters || []).join("\n"), placeholder: "Explain ownership\nWhat is a trait object?" },
    ],
  });
  if (!v) return null;
  try {
    const a = await invoke("save_assistant", { assistant: { id: init.id || "", emoji: v.emoji, name: v.name, description: v.description, instructions: v.instructions, starters: v.starters.split("\n") } });
    await loadAssistants();
    showNote(`${a.name} saved.`);
    return a;
  } catch (e) { showNote(errText(e), true); return null; }
}
function chatWithAssistant(id) {
  state.currentAssistant = id;
  newChat(null);
}
$("#assistants-page").addEventListener("click", async (e) => {
  if (e.target.closest("#as-new, #as-new2")) { const a = await assistantDialog(); if (a) renderAssistants(); return; }
  const m = e.target.closest("[data-amenu]");
  if (m) {
    e.stopPropagation();
    const a = state.assistants.find((x) => x.id === m.dataset.amenu);
    return showMenu(m, [
      { icon: "arrowUp", label: "Start a chat", act: () => chatWithAssistant(a.id) },
      { icon: "pencil", label: "Edit", act: async () => { if (await assistantDialog(a)) renderAssistants(); } },
      { icon: "trash", label: "Delete", danger: true, act: async () => {
        if (!(await confirmDialog("Delete assistant?", `"${a.name}" will be deleted. Its chats are kept as normal chats.`))) return;
        await act(invoke("delete_assistant", { id: a.id })); renderAssistants();
      } },
    ]);
  }
  const card = e.target.closest("[data-aid]");
  if (card) chatWithAssistant(card.dataset.aid);
});

// ---------------------------------------------------------------- code review (git changes → review chat)
const review = { folder: null, scope: "working", status: null };
async function renderReview() {
  if (review.folder === null) review.folder = (state.currentProject && projById(state.currentProject)?.folder) || state.settings.project_root || "";
  const page = $("#review-page");
  page.innerHTML = `<div class="page-head"><h2>Code Review</h2></div>
    <p class="muted">Let your local model review the changes in a git repository: your uncommitted work, or the last commit.</p>
    <div class="rv-bar"><input class="input" id="rv-folder" value="${esc(review.folder)}" placeholder="Repository folder" spellcheck="false">
      <button class="ghost" id="rv-browse">Browse…</button><button class="ghost" id="rv-refresh" title="Refresh">${icon("regen")}</button></div>
    <div id="rv-body"><div class="muted">Checking the repository…</div></div>`;
  hydrateIcons(page);
  refreshReview();
}
async function refreshReview() {
  const body = $("#rv-body");
  if (!body) return;
  const st = await invoke("git_status", { folder: review.folder });
  review.status = st;
  if (!st.is_repo) {
    body.innerHTML = `<div class="empty-box"><div class="eb-icon">${icon("code")}</div><h4>No git repository here</h4>${esc(st.error || "")}<br>Pick a folder that is a git repository (it has a .git folder).
      <div class="row"><button class="primary" id="rv-browse2">Choose folder…</button></div></div>`;
    return;
  }
  const files = st.files;
  const letter = (s) => (s.trim()[0] === "?" ? "N" : s.trim()[0] || "M");
  body.innerHTML = `<div class="rv-meta"><span>Repository <b>${esc(st.root)}</b></span><span>Branch <b>${esc(st.branch || "(detached)")}</b></span>
      <span class="seg" id="rv-scope"><button data-v="working" class="${review.scope === "working" ? "on" : ""}">Uncommitted changes</button><button data-v="last" class="${review.scope === "last" ? "on" : ""}">Last commit</button></span></div>
    ${review.scope === "working" ? (files.length ? `<div class="rv-files">${files.slice(0, 200).map((f) => `<div class="rv-file"><span class="rv-st ${letter(f.status)}" title="${esc(f.status)}">${letter(f.status)}</span>${esc(f.path)}</div>`).join("")}</div>
      ${files.length > 200 ? `<p class="muted">…and ${files.length - 200} more</p>` : ""}` : '<div class="empty-box">No uncommitted changes. Switch to "Last commit" to review the latest commit.</div>') : '<p class="muted">Reviews the most recent commit (HEAD).</p>'}
    <div class="rv-actions"><button class="primary" id="rv-go" ${review.scope === "working" && !files.length ? "disabled" : ""}>Review with Orbem</button>
      <span class="muted" style="font-size:12.5px">Opens a new chat with the diff attached. Large diffs are cut at 120k characters; the context window decides how much the model sees.</span></div>`;
}
$("#review-page").addEventListener("change", (e) => { if (e.target.id === "rv-folder") { review.folder = e.target.value.trim(); refreshReview(); } });
$("#review-page").addEventListener("click", async (e) => {
  const t = e.target.closest("button");
  if (!t) return;
  if (t.id === "rv-browse" || t.id === "rv-browse2") {
    const dir = await invoke("pick_folder", { title: "Choose a git repository" });
    if (dir) { review.folder = dir; $("#rv-folder").value = dir; refreshReview(); }
  }
  if (t.id === "rv-refresh") refreshReview();
  if (t.dataset.v) { review.scope = t.dataset.v; refreshReview(); }
  if (t.id === "rv-go") {
    if (!(await modelReady())) return;
    t.disabled = true; t.textContent = "Preparing the diff…";
    try {
      const diff = await invoke("git_diff", { folder: review.folder, scope: review.scope });
      const repo = (review.status.root || review.folder).split(/[\\/]/).pop();
      state.currentAssistant = null;
      newChat(state.currentProject);
      state.attachments = [{ name: `${repo}-${review.scope === "last" ? "last-commit" : "changes"}.diff`, text: diff }];
      renderAttachments();
      ui.input.value = `Review these ${review.scope === "last" ? "commit" : "uncommitted"} changes in ${repo}. List real problems first (bugs, security, missing error handling), each with the file, why it matters and a fix. Then smaller suggestions. Say clearly if the changes look good.`;
      autosize();
      await send();
    } catch (err) { showNote(errText(err), true); t.disabled = false; t.textContent = "Review with Orbem"; }
  }
});

// ---------------------------------------------------------------- terminal
const term = { el: $("#terminal"), out: $("#term-out"), cmd: $("#term-cmd"), running: null, exited: new Set(), history: [], hpos: -1, lastCmd: "", lastOut: "" };
function setTerminal(open) {
  if (!open) return closePane("terminal");
  showPane("terminal");
  refreshCwd(); term.cmd.focus();
}
// a terminal nobody has used yet follows the chat you are in (terminal.rs, home_for)
async function refreshCwd() {
  const tab = term.tab, dir = await invoke("terminal_here", { tab, ...chatRef() }).catch(() => "");
  if (tab === term.tab) $("#term-cwd").textContent = dir;
}
// ---- tabs: every tab is its own PowerShell session (folder, history, running command, output)
term.tab = 1;
term.tabs = [{ id: 1, pre: term.out }];
const TAB_FIELDS = ["running", "exited", "history", "hpos", "lastCmd", "lastOut"];
function saveTab() { const t = term.tabs.find((x) => x.id === term.tab); TAB_FIELDS.forEach((k) => (t[k] = term[k])); }
function showTab(id) {
  saveTab();
  const t = term.tabs.find((x) => x.id === id);
  term.tab = id;
  term.out.replaceWith(t.pre); term.out = t.pre;
  TAB_FIELDS.forEach((k) => (term[k] = t[k]));
  $("#term-stop").disabled = !term.running;
  renderTermTabs(); refreshCwd(); term.cmd.focus();
}
function renderTermTabs() {
  $("#term-tabs").innerHTML = term.tabs.map((t, i) => `<button class="term-tab${t.id === term.tab ? " on" : ""}" data-tab="${t.id}">${icon("terminal")}<span>Terminal${i ? " " + (i + 1) : ""}</span>${t.id !== 1 ? `<i class="x" data-close="${t.id}">✕</i>` : ""}</button>`).join("");
}
$("#term-tabs").addEventListener("click", async (e) => {
  const close = e.target.closest("[data-close]");
  if (close) {
    const id = Number(close.dataset.close);
    await invoke("terminal_close_tab", { tab: id }).catch(() => {});
    if (term.tab === id) showTab(1);
    term.tabs = term.tabs.filter((t) => t.id !== id);
    return renderTermTabs();
  }
  const b = e.target.closest("[data-tab]");
  if (b && Number(b.dataset.tab) !== term.tab) showTab(Number(b.dataset.tab));
});
$("#term-new").addEventListener("click", async () => {
  const id = await invoke("terminal_new_tab");
  const pre = document.createElement("pre"); pre.className = "term-out";
  term.tabs.push({ id, pre, running: null, exited: new Set(), history: [], hpos: -1, lastCmd: "", lastOut: "" });
  showTab(id);
});
function writeTo(pre, text, cls) {
  const span = document.createElement("span");
  if (cls) span.className = cls;
  span.textContent = text;
  pre.appendChild(span);
  if (pre.childNodes.length > 4000) pre.removeChild(pre.firstChild);
}
renderTermTabs();
function termWrite(text, cls) {
  const stick = term.out.scrollHeight - term.out.scrollTop - term.out.clientHeight < 40;
  const span = document.createElement("span");
  if (cls) span.className = cls;
  span.textContent = text;
  term.out.appendChild(span);
  if (term.out.childNodes.length > 4000) term.out.removeChild(term.out.firstChild);
  if (stick) term.out.scrollTop = term.out.scrollHeight;
}
async function termRun(command) {
  const c = command.trim();
  if (!c) return;
  if (term.running) return showNote("A command is still running in the terminal. Stop it first.", true);
  if (c === "cls" || c === "clear") { term.out.textContent = ""; return; }
  term.running = -1; // starting
  setTerminal(true);
  await refreshCwd();
  term.history.push(c); term.hpos = -1;
  termWrite(`\n${$("#term-cwd").textContent}> ${c}\n`, "cmd");
  term.lastCmd = c; term.lastOut = "";
  try {
    const id = await invoke("terminal_run", { command: c, tab: term.tab });
    if (term.exited.has(id)) { term.running = null; return; } // already finished
    term.running = id;
    $("#term-stop").disabled = false;
  } catch (e) { term.running = null; termWrite(errText(e) + "\n", "err"); }
}
term.cmd.addEventListener("keydown", (e) => {
  if (e.key === "Enter") { const v = term.cmd.value; term.cmd.value = ""; termRun(v); }
  if (e.key === "ArrowUp" || e.key === "ArrowDown") {
    if (!term.history.length) return;
    e.preventDefault();
    term.hpos = term.hpos < 0 ? term.history.length : term.hpos;
    term.hpos = Math.max(0, Math.min(term.history.length, term.hpos + (e.key === "ArrowUp" ? -1 : 1)));
    term.cmd.value = term.history[term.hpos] || "";
  }
  if (e.key === "c" && e.ctrlKey && term.running && !term.cmd.selectionEnd) { e.preventDefault(); invoke("terminal_kill", { tab: term.tab }); }
});
$("#term-clear").addEventListener("click", () => (term.out.textContent = ""));
$("#term-stop").addEventListener("click", () => invoke("terminal_kill", { tab: term.tab }));
$("#term-to-chat").addEventListener("click", () => termToChat());
function termToChat() {
  if (!term.lastCmd) return showNote("Run a command in the terminal first.", true);
  state.attachments.push({ name: "terminal-output.txt", text: `PS> ${term.lastCmd}\n${term.lastOut || "(no output)"}`.slice(0, 200000) });
  renderAttachments();
  showNote("Terminal output attached to your next message.");
  ui.input.focus();
}
// Run from a code block: one-liners go into the prompt for you to press Enter; scripts ask first.
async function runCodeBlock(code) {
  const c = code.replace(/^\s*(PS[^>]*>|\$|>)\s*/gm, "").trim();
  if (!c) return;
  setTerminal(true);
  if (!c.includes("\n")) { term.cmd.value = c; term.cmd.focus(); showNote("Check the command, then press Enter in the terminal to run it."); return; }
  const ok = await formDialog({ title: "Run this script in the terminal?", text: c.length > 1500 ? c.slice(0, 1500) + "\n…" : c, ok: "Run", danger: true });
  if (ok !== null) termRun(c);
}

// ---------------------------------------------------------------- in-app browser
const br = { panel: $("#browser-panel"), host: $("#browser-host"), url: $("#br-url"), opened: false };
function hostRect() { const r = br.host.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; }
function menuOverBrowser() {
  if (ui.menu.hidden || br.panel.hidden) return false;
  const a = ui.menu.getBoundingClientRect(), b = br.host.getBoundingClientRect();
  return a.right > b.left && a.left < b.right && a.bottom > b.top && a.top < b.bottom;
}
// ---- browser tabs: each tab is its own web view; only the current one is shown
br.tabs = [{ id: 1, opened: false, url: "", title: "", loading: false }];
br.tab = 1;
br.nextId = 2;
const curTab = () => br.tabs.find((t) => t.id === br.tab);
Object.defineProperty(br, "opened", { get: () => curTab().opened, set: (v) => (curTab().opened = v) });
const tabName = (t) => t.title || (t.url ? t.url.replace(/^https?:\/\/(www\.)?/, "").split(/[/?#]/)[0] : "New tab");
function renderBrowserTabs() {
  $("#br-tabs").innerHTML = br.tabs.map((t) => `<div class="br-tab${t.id === br.tab ? " on" : ""}${t.loading ? " loading" : ""}" data-btab="${t.id}" title="${esc(t.title || t.url || "New tab")}">
    ${icon("globe")}<span>${esc(tabName(t))}</span><button class="x" data-bclose="${t.id}" title="Close tab">✕</button></div>`).join("");
  const empty = $(".browser-empty", br.host);
  if (empty) empty.hidden = br.opened;
}
function switchBrowserTab(id) {
  br.tab = id;
  const t = curTab();
  br.url.value = t.url || "";
  renderBrowserTabs();
  if (t.opened) syncBrowserBounds(); else { invoke("browser_visible", { visible: false }).catch(() => {}); br.url.focus(); }
}
function newBrowserTab(url) {
  const t = { id: br.nextId++, opened: false, url: "", title: "", loading: false };
  br.tabs.push(t);
  setBrowser(true);
  switchBrowserTab(t.id);
  if (url) browserGo(url);
}
async function closeBrowserTab(id) {
  const i = br.tabs.findIndex((t) => t.id === id);
  if (i < 0) return;
  await invoke("browser_close", { tab: id }).catch(() => {});
  br.tabs.splice(i, 1);
  if (!br.tabs.length) br.tabs.push({ id: br.nextId++, opened: false, url: "", title: "", loading: false });
  if (br.tab === id) switchBrowserTab(br.tabs[Math.min(i, br.tabs.length - 1)].id); else renderBrowserTabs();
}
$("#br-tabs").addEventListener("click", (e) => {
  const x = e.target.closest("[data-bclose]");
  if (x) { e.stopPropagation(); return closeBrowserTab(Number(x.dataset.bclose)); }
  const t = e.target.closest("[data-btab]");
  if (t && Number(t.dataset.btab) !== br.tab) switchBrowserTab(Number(t.dataset.btab));
});
$("#br-tabs").addEventListener("auxclick", (e) => {  // middle-click closes a tab
  const t = e.target.closest("[data-btab]");
  if (t && e.button === 1) closeBrowserTab(Number(t.dataset.btab));
});
$("#br-new").addEventListener("click", () => newBrowserTab());
document.addEventListener("keydown", (e) => {
  if (br.panel.hidden || !e.ctrlKey || e.shiftKey || e.altKey) return;
  if (e.key.toLowerCase() === "t") { e.preventDefault(); newBrowserTab(); }
  else if (e.key.toLowerCase() === "w" && br.tabs.length) { e.preventDefault(); closeBrowserTab(br.tab); }
  else if (e.key === "Tab") { e.preventDefault(); const i = br.tabs.findIndex((t) => t.id === br.tab); switchBrowserTab(br.tabs[(i + 1) % br.tabs.length].id); }
});
function syncBrowserBounds() {
  requestAnimationFrame(() => {
    const visible = br.opened && !br.panel.hidden && !document.querySelector("dialog[open]") && !menuOverBrowser();
    invoke("browser_visible", { visible, tab: br.tab }).catch(() => {});
    if (visible) { const r = hostRect(); invoke("browser_bounds", { ...r, tab: br.tab }).catch(() => {}); }
  });
}
// ---------------------------------------------------------------- canvas (side panel)
const cv = { panel: $("#canvas-panel"), list: [], cur: null, ver: -1, editing: false };
const cvContent = () => (cv.cur && cv.cur.versions[cv.ver] && cv.cur.versions[cv.ver].content) || "";
async function openCanvas(idOrTitle) {
  if (!state.current) return showNote("Open a chat first: a canvas belongs to a chat.");
  cv.list = await invoke("list_canvases", { conversationId: state.current }).catch(() => []);
  const c = cv.list.find((x) => x.id === idOrTitle || x.title.toLowerCase() === String(idOrTitle || "").toLowerCase()) || cv.list[cv.list.length - 1];
  if (!c) return showNote(idOrTitle ? "This canvas is gone." : "This chat has no canvas yet. Ask Orbem to write a document or some code.", !!idOrTitle);
  cv.cur = c; cv.ver = c.versions.length - 1; cv.editing = false;
  showPane("canvas");
  renderCanvas();
}
function closeCanvas() { closePane("canvas"); }
async function renderCanvas() {
  const c = cv.cur; if (!c) return;
  const v = c.versions[cv.ver] || {};
  $("#cv-title").textContent = c.title;
  $("#cv-ver").textContent = `v${cv.ver + 1} of ${c.versions.length}${v.by === "user" ? " · edited by you" : ""}`;
  $("#cv-prev").disabled = cv.ver <= 0; $("#cv-next").disabled = cv.ver >= c.versions.length - 1;
  $("#cv-edit").textContent = cv.editing ? "Done" : "Edit";
  $("#cv-text").hidden = !cv.editing; $("#cv-body").hidden = cv.editing;
  if (cv.editing) { $("#cv-text").value = cvContent(); $("#cv-text").focus(); return; }
  const md = c.kind === "code" ? "```" + (c.language || "") + "\n" + cvContent() + "\n```" : cvContent();
  $("#cv-body").innerHTML = await invoke("render_markdown", { text: md });
}
$("#cv-prev").addEventListener("click", () => { if (cv.ver > 0) { cv.ver--; renderCanvas(); } });
$("#cv-next").addEventListener("click", () => { if (cv.cur && cv.ver < cv.cur.versions.length - 1) { cv.ver++; renderCanvas(); } });
$("#cv-copy").addEventListener("click", (e) => copyText(cv.editing ? $("#cv-text").value : cvContent(), e.currentTarget));
$("#cv-save").addEventListener("click", async () => {
  const c = cv.cur; if (!c) return;
  const ext = c.kind === "code" ? ({ python: "py", javascript: "js", typescript: "ts", html: "html", css: "css", rust: "rs", json: "json", bash: "sh", powershell: "ps1" }[(c.language || "").toLowerCase()] || "txt") : "md";
  const name = /\.[a-z0-9]{1,5}$/i.test(c.title) ? c.title : `${c.title.replace(/[\\/:*?"<>|]/g, "")}.${ext}`;
  try { const p = await invoke("save_text_file", { name, content: cv.editing ? $("#cv-text").value : cvContent() }); showNote(`Saved ${p}`); }
  catch (err) { if (errText(err) !== "cancelled") showNote(errText(err), true); }
});
$("#cv-edit").addEventListener("click", async () => {
  if (!cv.editing) { cv.editing = true; return renderCanvas(); }
  const text = $("#cv-text").value;
  cv.editing = false;
  if (text !== cvContent()) {
    try {
      cv.cur = await invoke("save_canvas_edit", { conversationId: state.current, title: cv.cur.title, content: text });
      cv.ver = cv.cur.versions.length - 1;
      showNote("Saved. Orbem sees your edit with your next message.");
    } catch (err) { showNote(errText(err), true); }
  }
  renderCanvas();
});

function setBrowser(open) {
  if (!open) return closePane("browser");
  showPane("browser");
  if (!br.opened) br.url.focus();
}
async function browserGo(input) {
  if (!input.trim()) return;
  setBrowser(true);
  try {
    const r = hostRect();
    const tab = br.tab;
    const url = await invoke("browser_open", { url: input, ...r, tab });
    const t = br.tabs.find((x) => x.id === tab);
    if (t) { t.opened = true; t.url = url; }
    invoke("browser_visible", { visible: true, tab: br.tab }).catch(() => {});
    br.url.value = url;
    renderBrowserTabs();
  } catch (e) { showNote(errText(e), true); }
}
async function addPageToChat() {
  const url = br.opened ? await invoke("browser_url", { tab: br.tab }) : null;
  if (!url) return showNote("Open a page in the browser first.", true);
  showNote("Fetching the page…");
  try {
    const att = await invoke("fetch_page", { url });
    state.attachments.push(att);
    renderAttachments();
    showNote(`Attached ${att.name} (${Math.round(att.text.length / 1000)}k chars).`);
  } catch (e) { showNote(errText(e), true); }
}
// ---------------------------------------------------------------- live website preview
// When the model writes a website, its files are saved in the AI's projects folder
// (Documents\Orbem Projects\<site>) and the browser panel shows them from a local server
// (127.0.0.1) that reloads the page whenever a file changes, so you watch the site being built.
const site = { convId: null, folder: null, url: null, name: null, written: {}, timer: null, pending: null, busy: false, again: false, shownKey: null };
const WEB_KIND = { html: "html", htm: "html", css: "css", js: "js", javascript: "js", mjs: "js", json: "json", svg: "svg" };
const FILE_NAME = /([A-Za-z0-9_][\w\-./]*\.(?:html?|css|m?js|json|svg))(?![\w.])/i;
const isFullPage = (code) => /<!doctype html|<html[\s>]|<head[\s>]|<body[\s>]/i.test(code);
const extKind = (name) => WEB_KIND[(name || "").split(".").pop().toLowerCase()];

// fenced code blocks of a (possibly still streaming) answer
function codeBlocks(text) {
  text = text.replace(/^\s*<think>\s*<\/think>/, "\n");  // an empty think block glued to the first fence
  const out = [], re = /^[ \t]{0,3}(`{3,}|~{3,})[ \t]*([^\n`]*)\n/gm;
  let m;
  while ((m = re.exec(text))) {
    const fence = m[1], start = m.index + m[0].length, rest = text.slice(start);
    const close = new RegExp(`^[ \\t]{0,3}${fence[0] === "~" ? "~" : "`"}{${fence.length},}[ \\t]*$`, "m").exec(rest);
    out.push({ info: m[2].trim(), code: close ? rest.slice(0, close.index) : rest, open: !close, before: text.slice(Math.max(0, m.index - 240), m.index) });
    if (!close) break;
    re.lastIndex = start + close.index + close[0].length;
  }
  return out;
}

// which file a code block is: ```html index.html, a name on the line above (**style.css**), or a
// first-line comment (<!-- about.html -->); otherwise just its language
function blockFile(b) {
  const words = b.info.split(/\s+/).filter(Boolean).map((w) => w.replace(/^(?:title|file|filename|name)=/i, "").replace(/["'`{}]/g, ""));
  const langKind = WEB_KIND[(words[0] || "").toLowerCase()];
  let name = words.map((w) => w.match(FILE_NAME)?.[1]).find(Boolean), nameLine = false;
  if (!name) {  // the name alone on the block's first line (how Granite writes it): ```html then index.html
    const guess = b.code.split("\n", 1)[0].match(/^\s*([\w\-./]+\.(?:html?|css|m?js|json|svg))\s*$/i)?.[1];
    if (guess && (!langKind || extKind(guess) === langKind)) { name = guess; nameLine = true; }
  }
  if (!name) {
    const line = b.before.replace(/\s+$/, "").split("\n").pop() || "";
    const guess = line.length < 160 ? line.match(FILE_NAME)?.[1] : null;
    if (guess && (!langKind || extKind(guess) === langKind)) name = guess;
  }
  if (!name) {
    const guess = b.code.split("\n", 1)[0].match(/^\s*(?:<!--|\/\*|\/\/)\s*(?:file(?:name)?\s*:\s*)?([\w\-./]+\.(?:html?|css|m?js|json|svg))\b/i)?.[1];
    if (guess && (!langKind || extKind(guess) === langKind)) name = guess;
  }
  const kind = langKind || extKind(name);
  return kind ? { kind, name: name ? name.replace(/^\.?\//, "") : null, nameLine } : null;
}

// the website files in an answer: named web code blocks, a full HTML page (index.html) and the
// CSS/JS it links. Without a full page (and no site yet for this chat) nothing counts: snippets stay snippets.
function siteFiles(text, hasSite) {
  const blocks = codeBlocks(text || "").map((b) => ({ ...b, ...(blockFile(b) || {}) })).filter((b) => b.kind);
  const page = blocks.find((b) => b.kind === "html" && isFullPage(b.code));
  if (!page && !(hasSite && blocks.some((b) => b.name))) return [];
  const refs = { css: [], js: [] };
  if (page) {
    for (const m of page.code.matchAll(/<link[^>]+href=["']([^"':?#]+\.css)["']/gi)) refs.css.push(m[1].replace(/^\.?\//, ""));
    for (const m of page.code.matchAll(/<script[^>]+src=["']([^"':?#]+\.m?js)["']/gi)) refs.js.push(m[1].replace(/^\.?\//, ""));
  }
  const files = new Map();
  for (const b of blocks) {
    let name = b.name;
    if (!name) {
      if (b === page) name = "index.html";
      else if (page && (b.kind === "css" || b.kind === "js")) name = refs[b.kind].shift() || (b.kind === "css" ? "style.css" : "script.js");
      else continue;
    }
    if (b.name && refs[b.kind]) refs[b.kind] = refs[b.kind].filter((r) => r !== b.name);
    // the name line isn't part of the file; an open block never gets a half-typed last line
    let code = !b.nameLine ? b.code : b.code.includes("\n") ? b.code.slice(b.code.indexOf("\n") + 1) : "";
    if (b.open) code = code.slice(0, code.lastIndexOf("\n") + 1);
    if (b.open && !code) continue;
    files.set(name, code);
  }
  return [...files].map(([path, content]) => ({ path, content }));
}

// called for every streamed piece (throttled) and once when the answer is done
function siteTick(key, convId, text, hint, hasSite, final) {
  if (!state.settings.live_preview || agentModel()) return;
  site.pending = { key, convId, text, hint, hasSite };
  if (final) { clearTimeout(site.timer); site.timer = null; siteRun(); return; }
  if (!site.timer) site.timer = setTimeout(() => { site.timer = null; siteRun(); }, 300);
}
async function siteRun() {
  if (site.busy) { site.again = true; return; }
  const p = site.pending; site.pending = null;
  if (!p) return;
  site.busy = true;
  try {
    const mine = site.convId === p.convId && site.folder;
    const files = siteFiles(p.text, mine || p.hasSite);
    if (files.length) {
      if (!mine) await siteOpen(p.convId, p.hint);
      await siteWrite(files);
      siteShow(files, p.key);
    }
  } catch (e) { showNote(errText(e), true); }
  finally {
    site.busy = false;
    if (site.again) { site.again = false; siteRun(); }
  }
}
async function siteOpen(convId, hint) {
  const info = await invoke("site_open", { conversationId: convId, hint: hint || "" });
  Object.assign(site, info, { convId, written: {}, shownKey: null });
}
async function siteWrite(files) {
  const changed = files.filter((f) => site.written[f.path] !== f.content);
  if (!changed.length) return;
  await invoke("site_write", { folder: site.folder, files: changed });
  changed.forEach((f) => (site.written[f.path] = f.content));
}
// open the panel on the site once per answer (closing it while the AI writes keeps it closed)
function siteShow(files, key) {
  if (site.shownKey === key) return;
  site.shownKey = key;
  const html = files.find((f) => /\.html?$/i.test(f.path));
  browserGo(site.url + (html && html.path !== "index.html" ? html.path : ""));
  renderSiteChip(true);
}
async function showMessageSite(m) {
  const files = siteFiles(m.content, true);
  if (!files.length) return showNote("This answer has no website files.", true);
  try {
    if (site.convId !== state.current || !site.folder) await siteOpen(state.current, state.msgs.find((x) => x.role === "user")?.content || "");
    site.written = {};
    await siteWrite(files);
    siteShow(files, `msg-${m.id}-${Date.now()}`);
    showNote(`Saved to ${site.folder}`);
  } catch (e) { showNote(errText(e), true); }
}
function renderSiteChip(on) {
  const c = $("#br-site");
  c.hidden = !on || !site.folder;
  if (!c.hidden) { c.innerHTML = `${icon("folder")}<span>${esc(site.name)}</span>`; c.title = `Live preview of ${site.folder}. Click to open the folder.`; }
}
$("#br-site").addEventListener("click", () => site.folder && invoke("open_folder", { path: site.folder }).catch((e) => showNote(errText(e), true)));

br.url.addEventListener("keydown", (e) => { if (e.key === "Enter") browserGo(br.url.value); });
br.url.addEventListener("focus", () => br.url.select());
$("#br-back").addEventListener("click", () => br.opened && invoke("browser_nav", { action: "back", tab: br.tab }));
$("#br-fwd").addEventListener("click", () => br.opened && invoke("browser_nav", { action: "forward", tab: br.tab }));
$("#br-reload").addEventListener("click", () => br.opened && invoke("browser_nav", { action: "reload", tab: br.tab }));
renderBrowserTabs();
$("#br-add").addEventListener("click", addPageToChat);
new ResizeObserver(syncBrowserBounds).observe(br.host);
window.addEventListener("resize", syncBrowserBounds);
// keep dialogs and menus visible: the browser is a native view drawn above the page, so hide it meanwhile
new MutationObserver(syncBrowserBounds).observe(document.body, { subtree: true, attributes: true, attributeFilter: ["open"] });
new MutationObserver(syncBrowserBounds).observe(ui.menu, { attributes: true, attributeFilter: ["hidden", "style"] });
// ---------------------------------------------------------------- the right panel
// One panel with a tab for each thing you opened: changes, terminal, browser, canvas. + opens another.
const PANES = {
  changes: { label: "Changes", icon: "diff", el: $("#changes-pane"), code: true, hint: "What changed in this chat's folder", open: () => { showPane("changes"); renderChanges(); } },
  terminal: { label: "Terminal", icon: "terminal", el: term.el, code: true, key: "Ctrl+`", hint: "Run commands yourself", open: () => setTerminal(true) },
  browser: { label: "Browser", icon: "globe", el: br.panel, key: "Ctrl+Shift+B", hint: "Look something up, or see your site", open: () => setBrowser(true) },
  canvas: { label: "Canvas", icon: "pencil", el: cv.panel, hint: "Documents and code from this chat", open: () => openCanvas("") },
};
const pn = { el: $("#panel"), open: [], cur: null, shown: false, wide: false };
const panesHere = () => Object.entries(PANES).filter(([, p]) => !p.code || state.page === "code");   // Orbem Chat has no folder
function showPane(id) {
  if (!pn.open.includes(id)) pn.open.push(id);
  pn.cur = id; pn.shown = true;
  renderPanel();
}
function closePane(id) {
  const i = pn.open.indexOf(id);
  if (i < 0) return;
  pn.open.splice(i, 1);
  if (id === "canvas") cv.cur = null;
  if (pn.cur === id) pn.cur = pn.open[Math.max(0, i - 1)] || null;
  if (!pn.open.length) pn.shown = false;
  renderPanel();
}
function setPanel(shown) { pn.shown = shown; renderPanel(); if (shown && pn.cur === "changes") renderChanges(); }
function renderPanel() {
  const was = !pn.el.hidden;
  if (!pn.shown) pn.wide = false;
  pn.el.hidden = !pn.shown;
  for (const [id, p] of Object.entries(PANES)) p.el.hidden = !(pn.shown && pn.cur === id);
  $("#pn-tabs").innerHTML = pn.open.map((id) => { const p = PANES[id], name = (id === "canvas" && cv.cur && cv.cur.title) || p.label;
    return `<div class="pn-tab${id === pn.cur ? " on" : ""}" data-pane="${id}" title="${esc(name)}"><button role="tab" aria-selected="${id === pn.cur}">${icon(p.icon)}<span>${esc(name)}</span></button><button class="x" data-paneclose="${id}" aria-label="Close ${esc(name)}">${icon("x")}</button></div>`; }).join("");
  const start = $("#pn-start");
  start.hidden = !!pn.cur;
  if (!pn.cur) start.innerHTML = panesHere().map(([id, p]) => `<button data-paneopen="${id}">${icon(p.icon)}<span><b>${p.label}</b><small>${p.hint}</small></span>${p.key ? `<kbd>${p.key}</kbd>` : ""}</button>`).join("");
  $("#main").classList.toggle("pn-wide", pn.wide);
  $("#pn-wide").title = pn.wide ? "Back beside the chat" : "Expand over the chat";
  $("#toggle-panel").classList.toggle("on", pn.shown);
  if (was !== pn.shown) makeRoom(pn.shown);
  syncBrowserBounds();
}
pn.el.addEventListener("click", (e) => {
  const x = e.target.closest("[data-paneclose]"), tab = e.target.closest("[data-pane]"), go = e.target.closest("[data-paneopen]");
  if (x) return closePane(x.dataset.paneclose);
  if (tab) { showPane(tab.dataset.pane); if (tab.dataset.pane === "changes") renderChanges(); if (tab.dataset.pane === "terminal") refreshCwd(); return; }
  if (go) PANES[go.dataset.paneopen].open();
});
pn.el.addEventListener("auxclick", (e) => { const t = e.target.closest("[data-pane]"); if (t && e.button === 1) closePane(t.dataset.pane); });
$("#pn-add").addEventListener("click", (e) => showMenu(e.currentTarget, panesHere().map(([id, p]) => ({ icon: p.icon, label: p.label, desc: p.key || "", checked: pn.open.includes(id), act: p.open }))));
$("#pn-wide").addEventListener("click", () => { pn.wide = !pn.wide; renderPanel(); });
$("#pn-close").addEventListener("click", () => setPanel(false));
$("#toggle-panel").addEventListener("click", () => setPanel(!pn.shown));
pn.el.style.width = localStorage.getItem("panelWidth") || "";
$("#pn-resize").addEventListener("mousedown", (e) => {
  e.preventDefault();
  const startX = e.clientX, startW = pn.el.offsetWidth, most = $("#work").offsetWidth - 330;   // the chat keeps its room
  const move = (ev) => { pn.el.style.width = Math.max(320, Math.min(most, startW + (startX - ev.clientX))) + "px"; };
  const up = () => { window.removeEventListener("mousemove", move); window.removeEventListener("mouseup", up); localStorage.setItem("panelWidth", pn.el.style.width); syncBrowserBounds(); };
  window.addEventListener("mousemove", move); window.addEventListener("mouseup", up);
});

// ---- changes: what is different in this chat's folder (read only, from git)
const ch = { scope: "working", run: 0, timer: 0, folder: "", shut: new Set() };
/// A unified diff as [{ path, add, del, note, lines: [[kind, number, text]] }]. New files come without a git header.
function parseDiff(text) {
  const files = [], rows = text.split("\n");
  let f = null, head = false, a = 0, b = 0;
  const start = (path) => { f = { path, add: 0, del: 0, note: "", lines: [] }; files.push(f); };
  for (let i = 0; i < rows.length; i++) {
    const l = rows[i];
    if (l.startsWith("diff --git ")) { start((/ b\/(.+)$/.exec(l) || [, "?"])[1]); head = true; continue; }
    if (l === "--- /dev/null" && /^\+\+\+ b\/.+ \(new file\)$/.test(rows[i + 1] || "")) { start(rows[++i].slice(6, -11)); f.note = "new"; head = false; b = 1; continue; }
    if (!f) continue;
    if (head && !l.startsWith("@@")) {
      if (l.startsWith("new file")) f.note = "new"; else if (l.startsWith("deleted file")) f.note = "deleted";
      else if (l.startsWith("rename from ")) f.note = "renamed"; else if (l.startsWith("Binary files")) f.note = "binary";
      continue;
    }
    const h = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/.exec(l);
    if (h) { head = false; a = +h[1]; b = +h[2]; if (f.lines.length || h[3]) f.lines.push(["gap", "", h[3]]); continue; }
    if (l[0] === "+") { f.add++; f.lines.push(["add", b++, l.slice(1)]); }
    else if (l[0] === "-") { f.del++; f.lines.push(["del", a++, l.slice(1)]); }
    else if (l[0] === " ") { a++; f.lines.push(["", b++, l.slice(1)]); }
    else if (l.startsWith("[diff truncated")) f.lines.push(["gap", "", "The rest is too long to show"]);
  }
  return files;
}
function changesSoon() { clearTimeout(ch.timer); ch.timer = setTimeout(() => { if (!PANES.changes.el.hidden) renderChanges(); if (!term.el.hidden) refreshCwd(); }, 500); }
async function renderChanges() {
  const run = ++ch.run, box = $("#ch-body"), say = (h, p) => { $("#ch-info").innerHTML = ""; $("#ch-review").hidden = true; box.innerHTML = `<div class="ch-none"><b>${esc(h)}</b><p>${esc(p)}</p></div>`; };
  const at = await invoke("project_check", { ...chatRef(), command: null }).then((r) => r.folder, () => "");
  const st = at ? await invoke("git_status", { folder: at }) : null;
  const diff = st && st.is_repo ? await invoke("git_diff", { folder: at, scope: ch.scope }).catch(() => "") : "";
  if (run !== ch.run) return;   // a newer look is on its way
  $("#ch-scope").querySelectorAll("button").forEach((b) => b.classList.toggle("on", b.dataset.v === ch.scope));
  if (!at) return say("No folder yet", "Pick a project with a folder, or send the first message. Then your changes show up here.");
  if (!st.is_repo) return say("Not tracked by git", "Changes are shown for folders that use git. Orbem can set that up: ask it to run git init.");
  if (ch.folder !== st.root) { ch.folder = st.root; ch.shut.clear(); }
  const files = parseDiff(diff);
  // files git knows about but the diff leaves out (large or binary new ones)
  if (ch.scope === "working") for (const f of st.files) { const p = f.path.split(" -> ").pop(); if (!files.some((x) => x.path === p)) files.push({ path: p, add: 0, del: 0, note: "not shown", lines: [] }); }
  if (!files.length) { say("No changes", ch.scope === "working" ? "Everything in this folder is committed." : "The last commit changed no files."); $("#ch-info").innerHTML = `<span>${esc(st.branch || "no branch")}</span>`; return; }
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0), many = add + del > 1500;
  $("#ch-info").innerHTML = `<span title="Branch">${esc(st.branch || "no branch")}</span><span>${files.length} file${files.length === 1 ? "" : "s"}</span><b class="add">+${add}</b><b class="del">−${del}</b>`;
  $("#ch-review").hidden = false;
  const top = box.scrollTop;
  box.innerHTML = files.map((f) => { const cut = f.path.lastIndexOf("/") + 1, most = 1200;
    return `<details class="ch-file" data-path="${esc(f.path)}"${ch.shut.has(f.path) !== many ? "" : " open"}><summary title="${esc(f.path)}">${icon("chev")}<span class="p"><bdi><i>${esc(f.path.slice(0, cut))}</i>${esc(f.path.slice(cut))}</bdi></span>${f.note ? `<small>${f.note}</small>` : ""}${f.add ? `<b class="add">+${f.add}</b>` : ""}${f.del ? `<b class="del">−${f.del}</b>` : ""}</summary>
      ${f.lines.length ? `<div class="ch-code"><div>${f.lines.slice(0, most).map(([k, n, t]) => `<div class="${k}"><i>${n}</i><code>${esc(t) || " "}</code></div>`).join("")}${f.lines.length > most ? `<div class="gap"><i></i><code>${f.lines.length - most} more lines</code></div>` : ""}</div></div>` : ""}</details>`; }).join("");
  box.scrollTop = top;
}
$("#ch-body").addEventListener("click", (e) => { const s = e.target.closest("summary"); if (!s) return; const p = s.parentElement.dataset.path; if (ch.shut.has(p)) ch.shut.delete(p); else ch.shut.add(p); });
$("#ch-scope").addEventListener("click", (e) => { const b = e.target.closest("[data-v]"); if (b) { ch.scope = b.dataset.v; ch.shut.clear(); renderChanges(); } });
$("#ch-refresh").addEventListener("click", renderChanges);
$("#ch-review").addEventListener("click", () => { review.folder = ch.folder; review.scope = ch.scope; showView("review"); });

// ---------------------------------------------------------------- keyboard
document.addEventListener("keydown", (e) => {
  const k = e.key.toLowerCase();
  if (e.ctrlKey && k === "n") { e.preventDefault(); newChat(null); }
  else if (e.ctrlKey && k === "k") { e.preventDefault(); searchDlg.open ? searchDlg.close() : openSearch(); }
  else if (e.ctrlKey && e.shiftKey && k === "b") { e.preventDefault(); setBrowser(br.panel.hidden); }
  else if (e.ctrlKey && e.altKey && k === "b") { e.preventDefault(); setPanel(!pn.shown); }
  else if (e.ctrlKey && k === "b") { e.preventDefault(); setSidebar(!sidebarHidden()); }
  else if (e.ctrlKey && e.key === "`") { e.preventDefault(); setTerminal(term.el.hidden); }
  else if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); goHist(-1); }
  else if (e.altKey && e.key === "ArrowRight") { e.preventDefault(); goHist(1); }
  else if (e.ctrlKey && (e.key === "=" || e.key === "+")) { e.preventDefault(); zoom(1); }
  else if (e.ctrlKey && e.key === "-") { e.preventDefault(); zoom(-1); }
  else if (e.ctrlKey && e.key === "0") { e.preventDefault(); zoom(0); }
  else if (e.ctrlKey && e.key === ",") { e.preventDefault(); openSettings(); }
  else if (e.key === "Escape") {
    if (!ui.menu.hidden) hideMenu();
    else if (!ui.panel.hidden) toggleStatusPanel(false);
    else if (state.stream && !document.querySelector("dialog[open]")) stop();
  }
});

// ---------------------------------------------------------------- title strip
const appWin = window.__TAURI__.window.getCurrentWindow();
$("#win-min").addEventListener("click", () => appWin.minimize());
$("#win-max").addEventListener("click", () => appWin.toggleMaximize());
$("#win-close").addEventListener("click", () => appWin.close());
async function syncMaxIcon() {
  const max = await appWin.isMaximized().catch(() => false);
  $("#win-max").innerHTML = max
    ? '<svg viewBox="0 0 12 12"><path d="M3.3 3.5L7.2 3.5C8.08 3.5 8.5 3.92 8.5 4.8L8.5 8.7C8.5 9.58 8.08 10 7.2 10L3.3 10C2.42 10 2 9.58 2 8.7L2 4.8C2 3.92 2.42 3.5 3.3 3.5Z"/><path d="M4 3.5V2.5a.5.5 0 0 1 .5-.5H9.5a.5.5 0 0 1 .5.5V7.5a.5.5 0 0 1-.5.5H8.5"/></svg>'
    : '<svg viewBox="0 0 12 12"><path d="M3.3 2L8.7 2C9.58 2 10 2.42 10 3.3L10 8.7C10 9.58 9.58 10 8.7 10L3.3 10C2.42 10 2 9.58 2 8.7L2 3.3C2 2.42 2.42 2 3.3 2Z"/></svg>';
  $("#win-max").title = max ? "Restore" : "Maximize";
  document.documentElement.classList.toggle("maximized", max);
}
appWin.onResized(() => syncMaxIcon());

// back / forward through what you looked at (chats, pages, settings sections)
const hist = { stack: [], idx: -1, restoring: false };
function navKey(e) { return `${e.view}|${e.conv || ""}|${e.section || ""}|${e.project || ""}|${e.assistant || ""}`; }
function recordNav() {
  if (hist.restoring) return;
  const e = { view: state.view, conv: state.view === "chat" ? state.current : null, section: state.view === "settings" ? state.settingsSection : null,
              project: state.view === "project" ? state.currentProject : null, assistant: state.view === "chat" && !state.current ? state.currentAssistant : null };
  if (hist.idx >= 0 && navKey(hist.stack[hist.idx]) === navKey(e)) return;
  hist.stack = hist.stack.slice(0, hist.idx + 1);
  hist.stack.push(e);
  if (hist.stack.length > 100) hist.stack.shift();
  hist.idx = hist.stack.length - 1;
  syncNavButtons();
}
function syncNavButtons() {
  $("#tb-back").disabled = hist.idx <= 0;
  $("#tb-fwd").disabled = hist.idx >= hist.stack.length - 1;
}
async function goHist(delta) {
  const i = hist.idx + delta;
  if (i < 0 || i >= hist.stack.length) return;
  hist.idx = i;
  const e = hist.stack[i];
  hist.restoring = true;
  try {
    if (e.view === "chat") {
      if (e.conv && convById(e.conv)) await openConversation(e.conv);
      else { state.currentAssistant = e.assistant; newChat(null); }
    } else if (e.view === "settings") openSettings(e.section);
    else if (e.view === "project") { state.currentProject = e.project; showView("project"); }
    else if (e.view === "customize") openCustomize();
    else showView(e.view);
  } finally { hist.restoring = false; syncNavButtons(); }
}
$("#tb-back").addEventListener("click", () => goHist(-1));
$("#tb-fwd").addEventListener("click", () => goHist(1));
window.addEventListener("mouseup", (e) => { if (e.button === 3) goHist(-1); if (e.button === 4) goHist(1); });

// Chat | Code at the top: switches between the Orbem Chat and Orbem Code pages (same as the name menu)
function setMode(mode) {
  setPage(mode === "build" ? "code" : "chat");
  syncMode();
}
document.querySelectorAll("[data-mode]").forEach((b) => b.addEventListener("click", () => setMode(b.dataset.mode)));
function syncMode() {
  document.querySelectorAll("[data-mode]").forEach((b) => b.classList.toggle("on", b.dataset.mode === (state.page === "code" ? "build" : "chat")));
}

// File / Edit / View / Help
function editCmd(cmd) { document.execCommand(cmd); }
const MENUS = {
  file: () => [
    { icon: "pencil", label: "New chat", desc: "Ctrl+N", act: () => { state.currentAssistant = null; newChat(null); } },
    { icon: "folder", label: "New project…", act: async () => { const p = await newProjectDialog(); if (p) { state.currentProject = p.id; showView("project"); } } },
    { icon: "apps", label: "New assistant…", act: async () => { showView("assistants"); if (await assistantDialog()) renderAssistants(); } },
    { icon: "brain", label: "New skill…", act: () => { openCustomize("skills"); skillDialog(); } },
    "sep",
    { icon: "export", label: "Export this chat as Markdown", disabled: !state.current, act: () => exportConv(convById(state.current)) },
    { icon: "database", label: "Export all chats…", act: async () => { try { const path = await invoke("export_all"); showNote(`Saved to ${path}`); invoke("reveal_path", { path }).catch(() => {}); } catch (e) { showNote(errText(e), true); } } },
    { icon: "export", label: "Import chats…", act: () => openSettings("import") },
    "sep",
    { icon: "gear", label: "Settings", desc: "Ctrl+,", act: () => openSettings() },
    { icon: "x", label: "Exit", act: () => appWin.close() },
  ],
  edit: () => [
    { label: "Undo", desc: "Ctrl+Z", act: () => editCmd("undo") },
    { label: "Redo", desc: "Ctrl+Y", act: () => editCmd("redo") },
    "sep",
    { label: "Cut", desc: "Ctrl+X", act: () => editCmd("cut") },
    { label: "Copy", desc: "Ctrl+C", act: () => editCmd("copy") },
    { label: "Paste", desc: "Ctrl+V", act: () => navigator.clipboard.readText().then((t) => document.activeElement?.setRangeText?.(t, document.activeElement.selectionStart, document.activeElement.selectionEnd, "end")).catch(() => editCmd("paste")) },
    { label: "Select all", desc: "Ctrl+A", act: () => editCmd("selectAll") },
    "sep",
    { icon: "search", label: "Find in chats…", desc: "Ctrl+K", act: openSearch },
    { icon: "pencil", label: "Edit last message", desc: "↑ in an empty box", act: () => { const u = [...ui.messages.querySelectorAll(".msg.user")].pop(); if (u) startEdit(u); } },
  ],
  view: () => {
    const s = state.settings;
    return [
      { icon: "panel", label: "Chat list", desc: "Ctrl+B", checked: !sidebarHidden(), act: () => setSidebar(!sidebarHidden()) },
      { icon: "panelRight", label: "Side panel", desc: "Ctrl+Alt+B", checked: pn.shown, act: () => setPanel(!pn.shown) },
      { icon: "diff", label: "Changes", checked: !PANES.changes.el.hidden, disabled: state.page !== "code", act: PANES.changes.open },
      { icon: "terminal", label: "Terminal", desc: "Ctrl+`", checked: !term.el.hidden, act: () => setTerminal(term.el.hidden) },
      { icon: "globe", label: "Browser", desc: "Ctrl+Shift+B", checked: !br.panel.hidden, act: () => setBrowser(br.panel.hidden) },
      "sep", { header: "Theme" },
      ...[["dark", "Dark"], ["light", "Light"], ["system", "System"]].map(([v, l]) => ({ label: l, checked: s.theme === v, act: () => saveSettings({ theme: v }) })),
      "sep", { header: "Window background" },
      ...[["acrylic", "Glass"], ["mica", "Mica"], ["solid", "Solid"]].map(([v, l]) => ({ label: l, checked: (s.backdrop || "acrylic") === v, act: () => saveSettings({ backdrop: v }) })),
      "sep",
      { label: "Bigger text", desc: "Ctrl+=", act: () => zoom(1) },
      { label: "Smaller text", desc: "Ctrl+-", act: () => zoom(-1) },
      { label: "Reset text size", desc: "Ctrl+0", act: () => zoom(0) },
    ];
  },
  help: () => [
    { icon: "keyboard", label: "Keyboard shortcuts", act: () => openSettings("shortcuts") },
    { icon: "cpu", label: "Model status", act: () => toggleStatusPanel(true) },
    { icon: "file", label: "Open the model log", act: async () => { const p = await invoke("app_paths"); invoke("reveal_path", { path: p.log }).catch((e) => showNote(errText(e), true)); } },
    { icon: "folder", label: "Open app data folder", act: async () => { const p = await invoke("app_paths"); invoke("reveal_path", { path: p.database }); } },
    "sep",
    { icon: "info", label: "About Orbem", act: () => openSettings("about") },
  ],
};
function zoom(dir) {
  const cur = state.settings.font_size || 14.5;
  const next = dir === 0 ? 14.5 : Math.max(12, Math.min(18, cur + dir));
  saveSettings({ font_size: next }).catch(() => {});
}
document.querySelector(".tb-menus").addEventListener("click", (e) => {
  const b = e.target.closest("[data-menu]");
  if (!b) return;
  if (!ui.menu.hidden && ui.menu._anchor === b) return hideMenu();
  document.querySelectorAll(".tb-menus button").forEach((x) => x.classList.toggle("open", x === b));
  showMenu(b, MENUS[b.dataset.menu]());
});
// moving across the menu bar while a menu is open switches menus, like a native menu bar
document.querySelector(".tb-menus").addEventListener("mouseover", (e) => {
  const b = e.target.closest("[data-menu]");
  if (b && !ui.menu.hidden && ui.menu._anchor !== b && ui.menu._anchor?.dataset?.menu) {
    document.querySelectorAll(".tb-menus button").forEach((x) => x.classList.toggle("open", x === b));
    showMenu(b, MENUS[b.dataset.menu]());
  }
});
new MutationObserver(() => { if (ui.menu.hidden) document.querySelectorAll(".tb-menus button").forEach((x) => x.classList.remove("open")); })
  .observe(ui.menu, { attributes: true, attributeFilter: ["hidden"] });

// ---------------------------------------------------------------- reflective glass
// One light source follows the pointer; every glass surface reflects it at the same screen position
// (CSS: fixed-attachment sheen + lit edges). When the pointer leaves, the light rests overhead.
(() => {
  const root = document.documentElement;
  let raf = 0, x = innerWidth * 0.5, y = -innerHeight * 0.3;
  const apply = () => { raf = 0; root.style.setProperty("--mx", x + "px"); root.style.setProperty("--my", y + "px"); };
  const move = (nx, ny, rest) => { x = nx; y = ny; root.classList.toggle("light-rest", !!rest); if (!raf) raf = requestAnimationFrame(apply); };
  // pointer light disabled (static glass)
  return;
  window.addEventListener("pointermove", (e) => move(e.clientX, e.clientY, false), { passive: true });
  document.documentElement.addEventListener("pointerleave", () => move(innerWidth * 0.35, -innerHeight * 0.25, true));
  window.addEventListener("blur", () => move(innerWidth * 0.35, -innerHeight * 0.25, true));
  apply();
})();

// ---------------------------------------------------------------- backend events & startup
async function init() {
  hydrateIcons();
  const style = document.createElement("style");
  style.textContent = await invoke("code_css");
  document.head.appendChild(style);

  await listen("model-download", (e) => onDownload(e.payload));
  await listen("model-status", (e) => { state.status = e.payload; renderStatus(); });
  await listen("assistant-state", (e) => renderAssistantState(e.payload));
  await listen("assistant-handover", (e) => takeOver(e.payload));
  // changed from the icon near the clock
  await listen("settings-changed", async () => { state.settings = await invoke("get_settings"); if (state.view === "settings" && ["assistant", "mail"].includes(state.settingsSection)) renderSettingsSection(); });
  const onPiece = (kind) => (e) => {
    const s = state.stream;
    if (!s || s.genId !== e.payload.gen_id) return;
    s[kind] += e.payload.text;
    renderStream(false);
    if (kind === "text") siteTick(s.genId, s.convId, s.text, s.hint, s.hasSite, false);
  };
  // one command runs at a time, so every output event belongs to the current command (events can
  // arrive before terminal_run has even returned its id for very fast commands)
  await listen("term-out", (e) => {
    const tab = e.payload.tab ?? 1;
    if (tab !== term.tab) {  // a background tab
      const t = term.tabs.find((x) => x.id === tab);
      if (t) { t.lastOut = ((t.lastOut || "") + e.payload.text).slice(-200000); writeTo(t.pre, e.payload.text, e.payload.stream === "err" ? "err" : ""); }
      return;
    }
    term.lastOut = (term.lastOut + e.payload.text).slice(-200000);
    termWrite(e.payload.text, e.payload.stream === "err" ? "err" : "");
  });
  await listen("term-exit", (e) => {
    const tab = e.payload.tab ?? 1;
    if (tab !== term.tab) {
      const t = term.tabs.find((x) => x.id === tab);
      if (t) { (t.exited ||= new Set()).add(e.payload.id); t.running = null; if (e.payload.code) writeTo(t.pre, `[exit code ${e.payload.code}]
`, "sys"); }
      return;
    }
    term.exited.add(e.payload.id);
    term.running = null;
    $("#term-stop").disabled = true;
    $("#term-cwd").textContent = e.payload.cwd;
    if (e.payload.code) termWrite(`[exit code ${e.payload.code}]\n`, "sys");
  });
  await listen("browser-load", (e) => {
    const t = br.tabs.find((x) => x.id === (e.payload.tab ?? 1));
    if (t) { t.url = e.payload.url; t.loading = e.payload.loading; if (!e.payload.loading && !t.title) t.title = ""; }
    renderBrowserTabs();
    if ((e.payload.tab ?? 1) !== br.tab) return;
    if (document.activeElement !== br.url) br.url.value = e.payload.url;
    renderSiteChip(!!site.url && e.payload.url.startsWith(site.url));
    $("#br-reload").style.opacity = e.payload.loading ? ".4" : "";
  });
  await listen("browser-title", (e) => {
    const t = br.tabs.find((x) => x.id === e.payload.tab);
    if (t) { t.title = e.payload.title; renderBrowserTabs(); }
  });
  await listen("gen-token", onPiece("text"));
  await listen("gen-progress", ({ payload }) => {
    const s = state.stream;
    if (!s || payload.gen_id !== s.genId) return;
    if (["Continuing task", "Resuming after compaction", "Summary unavailable, keeping history"].includes(payload.phase)) {
      s.notice = payload.phase;
      s.noticeUntil = performance.now() + 8000;
    }
    s.progress = payload;
    updateProgress(s);
  });
  await listen("canvas-changed", (e) => { if (e.payload.conversation_id === state.current) openCanvas(e.payload.id); });
  await listen("gen-tool", (e) => {
    const s = state.stream, c = e.payload.call;
    if (!s || s.genId !== e.payload.gen_id || !c) return;
    if (c.name === "user_note") { state.queue = state.queue.filter((q) => !q.told || `note_${q.told}` !== c.id); renderQueue(); }
    const i = s.tools.findIndex((t) => t.id === c.id);
    s.revision = (s.revision || 0) + 1;
    if (i >= 0) s.tools[i] = c; else s.tools.push(c);
    if (c.status === "waiting") {
      s.progress = { ...s.progress, phase: c.name === "ask_user" ? "Waiting for your answer" : "Waiting for your approval" };
      updateProgress(s);
    } else if (c.status !== "waiting" && /^Waiting for your/.test(s.progress?.phase || "")) {
      s.progress.phase = "Running tool";
      updateProgress(s);
    }
    updateProgress(s);
    renderStream(true);
    if (c.status === "done" && /^(write_file|edit_file|run_command)$/.test(c.name)) changesSoon();
    if (c.status === "waiting") { notifyDone(false); invoke("request_attention").catch(() => {}); }
    if (c.status === "done" && c.name === "write_file" && /\.html?$/i.test(c.args?.path || "")) previewAgentFile(s.convId, c.args.path);
  });
  // a diffusion model sends its whole current draft each step: it replaces what's shown
  await listen("gen-replace", (e) => {
    const s = state.stream;
    if (!s || s.genId !== e.payload.gen_id) return;
    s.text = e.payload.text;
    renderStream(false);
  });
  await listen("gen-think-replace", (e) => {
    const s = state.stream;
    if (!s || s.genId !== e.payload.gen_id) return;
    s.think = e.payload.text;
    renderStream(false);
  });
  await listen("gen-think", onPiece("think"));
  const finishStream = async (e) => {
    const p = e.payload, s = state.stream;
    if (!s || s.genId !== p.gen_id) {
      earlyFinish = { genId: p.gen_id, complete: () => finishStream(e) };
      loadConvs();
      return;
    }
    clearInterval(s.clock);
    state.stream = null;
    if (p.message) recordSpeed(p.message.meta);
    if (p.message && p.reason !== "cancelled") voiceReply(p.message.content);
    if (s.text || p.message) siteTick(s.genId, s.convId, p.message?.content ?? s.text, s.hint, s.hasSite, true);
    if (p.reason !== "cancelled") notifyDone(false);
    const here = () => p.conversation_id === state.current && state.view === "chat";
    // Build the finished reply first and swap it in place: removing the live one before that made the page
    // shorter for a moment, and the browser scrolled up.
    const done = here() && p.message ? await assistantEl(p.message) : null;
    const stick = nearBottom(), top = ui.messages.scrollTop;
    if (here() && done) {
      state.msgs.push(p.message);
      if (s.el?.isConnected) s.el.replaceWith(done); else ui.messages.appendChild(done);
    } else if (s.el) s.el.remove();
    if (here()) {
      if (p.error) ui.messages.insertAdjacentHTML("beforeend", `<div class="inline-error">⚠ ${esc(p.error)}</div>`);
      markLast();
      renderCtxMeter();
      ui.messages.scrollTop = stick ? ui.messages.scrollHeight : top;
    }
    updateComposer();
    await loadConvs();
    refreshJobs();
    if (p.reason === "cancelled" || p.error) restoreQueue(p.conversation_id);
    else flushQueue();
  };
  await listen("gen-done", finishStream);
  state.plugins = await invoke("list_plugins").catch(() => []);

  state.settings = await invoke("get_settings");
  applyAppearance(); renderProfile();
  // a test or development copy says so in the title bar, so it is never mistaken for your real Orbem
  invoke("app_version").then((v) => (upd.version = v)).catch(() => {});
  invoke("data_profile").then((d) => {
    if (!d || !d.profile) {
      if (state.settings.check_updates !== false) setTimeout(() => checkUpdate(true), 8000);
      return;
    }
    const logo = document.querySelector(".tb-logo");
    if (logo) logo.insertAdjacentHTML("afterend", `<span class="profile-badge" title="Separate data in ${esc(d.data_dir)}. Your real chats are not shown here.">${esc(d.profile)} copy</span>`);
  }).catch(() => {});
  state.status = await invoke("model_status");
  state.models = await invoke("list_models").catch(() => []);
  renderStatus();
  setSidebar(localStorage.getItem("sidebarCollapsed") === "1");
  syncMaxIcon();
  await loadAssistants().catch(() => (state.assistants = []));
  renderRail();
  hydrateIcons();
  await refreshAll();
  // reopen where you left off: the same page, and the same chat when "When the app starts" is "Last chat"
  state.page = state.settings.last_page === "code" ? "code" : "chat";
  applyPage(); renderSidebar(); renderRecentCards();
  const lastConv = state.settings.open_at_start === "last" &&
    (convById(state.settings.last_conversation) || (!state.settings.last_conversation && state.convs[0]));
  if (lastConv) await openConversation(lastConv.id);
  else newChat(null);
  speechSynthesis.getVoices(); // starts loading the voice list
  offerBackground();
}

init().catch((err) => document.body.insertAdjacentHTML("afterbegin", `<pre class="error">UI failed to start: ${esc(errText(err))}</pre>`));
