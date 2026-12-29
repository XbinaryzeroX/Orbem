// The brain map: every note is a dot, every link between two notes a line. The notes come from src-tauri/src/brain.rs.
const bm = { nodes: [], links: [], byId: new Map(), k: 1, x: 0, y: 0, heat: 0, raf: 0, hover: null, open: null, find: "", drag: null, seen: "", timer: 0 };
// the same colors as in Obsidian's graph view of the brain
const BM_KINDS = { Projects: ["Projects", "--text"], Topics: ["Topics", "#5b9dff"], Ideas: ["Ideas", "#ffc857"], Daily: ["Days", "#6fcf97"], Chats: ["Chats", "#bb86fc"], "": ["You and other notes", "#ff7a59"] };
const bmColor = (g) => { const c = (BM_KINDS[g] || BM_KINDS[""])[1]; return c.startsWith("--") ? getComputedStyle(document.body).getPropertyValue(c).trim() : c; };

async function renderBrainMap() {
  const page = $("#brainmap-page");
  if (!$("#bm-canvas")) {
    page.innerHTML = `<div class="bm-head"><h2>Brain map</h2><input class="input" id="bm-find" placeholder="Find a note" aria-label="Find a note"><span class="fill"></span>
        <button class="ghost" id="bm-fit">Show all</button><button class="ghost" id="bm-folder">Open folder</button></div>
      <div class="bm-stage"><canvas id="bm-canvas" tabindex="0" aria-label="Map of your notes. Use the search box to find a note by name."></canvas>
        <div class="bm-legend" id="bm-legend"></div><p class="bm-empty muted" id="bm-empty" hidden></p>
        <aside class="bm-note" id="bm-note" hidden><div class="bm-note-head"><b id="bm-title"></b><button class="icon-btn" id="bm-close" title="Close" aria-label="Close">${icon("x")}</button></div><div class="body" id="bm-body"></div><div id="bm-near"></div></aside></div>`;
    bmEvents();
  }
  await bmLoad(true);
  clearInterval(bm.timer);
  bm.timer = setInterval(() => (state.view === "brainmap" ? document.hidden || bmLoad(false) : clearInterval(bm.timer)), 5000);   // it grows while you watch
}
async function bmLoad(first) {
  const g = await invoke("brain_graph").catch((e) => ({ error: errText(e), nodes: [], links: [] }));
  const now = JSON.stringify([g.nodes, g.links]);
  const empty = $("#bm-empty");
  empty.hidden = !!g.nodes.length; empty.textContent = g.error || "There are no notes yet. Tell Orbem to note something down.";
  if (now === bm.seen) { if (first) { bmSize(); bmDraw(); } return; }
  const fresh = !bm.nodes.length;
  bm.seen = now;
  const old = bm.byId;
  bm.byId = new Map();
  bm.nodes = g.nodes.map((n, i) => {
    const o = old.get(n.id), a = i * 2.4, r = 40 + 14 * Math.sqrt(i) * 3;
    const near = !o && !fresh && g.links.find(([x, y]) => x === n.id || y === n.id), by = near && old.get(near[0] === n.id ? near[1] : near[0]);   // a new note starts beside one it belongs to
    const m = { ...n, name: n.group === "Ideas" || n.group === "Chats" ? n.name.replace(/^\d{4}-\d\d-\d\d (?=.)/, "") : n.name, x: o ? o.x : by ? by.x + 20 * Math.cos(a) : r * Math.cos(a), y: o ? o.y : by ? by.y + 20 * Math.sin(a) : r * Math.sin(a), vx: 0, vy: 0, near: new Set() };
    bm.byId.set(n.id, m);
    return m;
  });
  bm.links = g.links.map(([a, b]) => [bm.byId.get(a), bm.byId.get(b)]).filter(([a, b]) => a && b);
  for (const [a, b] of bm.links) { a.near.add(b); b.near.add(a); }
  for (const n of bm.nodes) n.r = 5 + 2.6 * Math.sqrt(n.near.size);
  const kinds = new Set(bm.nodes.map((n) => (BM_KINDS[n.group] ? n.group : "")));
  $("#bm-legend").innerHTML = Object.entries(BM_KINDS).filter(([k]) => kinds.has(k)).map(([k, [l]]) => `<span><i style="background:${bmColor(k)}"></i>${l}</span>`).join("");
  bm.hover = null;
  if (bm.open && !bm.byId.has(bm.open)) bmClose();
  bm.heat = fresh ? 1 : 0.35;
  bmSize();
  if (fresh) { for (let i = 0; i < 260; i++) bmStep(); bmFit(); }
  bmRun();
}

// ---- moving: dots push each other away, lines pull, everything is drawn to the middle
function bmStep() {
  const N = bm.nodes, h = bm.heat;
  for (let i = 0; i < N.length; i++) {
    const a = N[i];
    for (let j = i + 1; j < N.length; j++) {
      const b = N[j]; let dx = a.x - b.x, dy = a.y - b.y, d2 = dx * dx + dy * dy;
      if (d2 > 360000) continue;
      if (d2 < 1) { dx = (i % 7) - 3; dy = (j % 5) - 2; d2 = dx * dx + dy * dy + 1; }
      const f = (5200 / d2) * h, d = Math.sqrt(d2);
      a.vx += (dx / d) * f; a.vy += (dy / d) * f; b.vx -= (dx / d) * f; b.vy -= (dy / d) * f;
    }
    a.vx -= a.x * 0.006 * h; a.vy -= a.y * 0.006 * h;
  }
  for (const [a, b] of bm.links) {
    const dx = b.x - a.x, dy = b.y - a.y, d = Math.hypot(dx, dy) || 1, f = (d - 105) * 0.045 * h / Math.sqrt(Math.min(a.near.size, b.near.size));
    a.vx += (dx / d) * f; a.vy += (dy / d) * f; b.vx -= (dx / d) * f; b.vy -= (dy / d) * f;
  }
  for (const n of N) {
    if (bm.drag?.node === n) { n.vx = n.vy = 0; continue; }
    const v = Math.hypot(n.vx, n.vy), s = v > 14 ? 14 / v : 1;
    n.x += n.vx * s; n.y += n.vy * s; n.vx *= 0.82; n.vy *= 0.82;
  }
  bm.heat *= 0.985;
}
function bmRun() {
  cancelAnimationFrame(bm.raf);
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const go = () => {
    if (state.view !== "brainmap") return;
    if (calm) while (bm.heat > 0.02) bmStep();
    if (bm.heat > 0.02) { bmStep(); bmDraw(); bm.raf = requestAnimationFrame(go); } else bmDraw();   // still: nothing runs
  };
  go();
}

// ---- drawing
function bmSize() {
  const c = $("#bm-canvas"), r = c.parentElement.getBoundingClientRect(), d = devicePixelRatio || 1;
  if (c.width !== Math.round(r.width * d) || c.height !== Math.round(r.height * d)) { c.width = Math.round(r.width * d); c.height = Math.round(r.height * d); }
}
function bmFit() {
  const c = $("#bm-canvas"), d = devicePixelRatio || 1, w = c.width / d, h = c.height / d;
  if (!bm.nodes.length || !w) return;
  const xs = bm.nodes.map((n) => n.x), ys = bm.nodes.map((n) => n.y), x0 = Math.min(...xs), x1 = Math.max(...xs), y0 = Math.min(...ys), y1 = Math.max(...ys);
  bm.k = Math.min(1.6, (w - 160) / (x1 - x0 + 1), (h - 130) / (y1 - y0 + 1)); bm.k = Math.max(0.15, bm.k);
  bm.x = w / 2 - bm.k * (x0 + x1) / 2; bm.y = h / 2 - bm.k * (y0 + y1) / 2;
}
function bmDraw() {
  const c = $("#bm-canvas"); if (!c) return;
  const g = c.getContext("2d"), d = devicePixelRatio || 1, css = getComputedStyle(document.body), text = css.getPropertyValue("--text").trim();
  g.setTransform(d, 0, 0, d, 0, 0); g.clearRect(0, 0, c.width, c.height);
  const focus = bm.hover || (bm.open && bm.byId.get(bm.open)), q = bm.find.toLowerCase();
  const lit = (n) => (q ? n.name.toLowerCase().includes(q) : !focus || n === focus || focus.near.has(n));
  const X = (n) => bm.x + n.x * bm.k, Y = (n) => bm.y + n.y * bm.k;
  for (const [a, b] of bm.links) {
    const on = focus && !q && (a === focus || b === focus);
    g.strokeStyle = text; g.globalAlpha = on ? 0.75 : focus || q ? 0.07 : 0.2; g.lineWidth = on ? 1.6 : 1;
    g.beginPath(); g.moveTo(X(a), Y(a)); g.lineTo(X(b), Y(b)); g.stroke();
  }
  const zoom = Math.max(0.6, Math.min(1.5, Math.sqrt(bm.k)));
  for (const n of bm.nodes) {
    g.globalAlpha = lit(n) ? 1 : 0.18; g.fillStyle = bmColor(n.group);
    g.beginPath(); g.arc(X(n), Y(n), n.r * zoom, 0, 7); g.fill();
    if (n === focus) { g.strokeStyle = text; g.lineWidth = 2; g.beginPath(); g.arc(X(n), Y(n), n.r * zoom + 4, 0, 7); g.stroke(); }
  }
  // names: all when there is room, otherwise the ones that matter now
  g.textAlign = "center"; g.textBaseline = "top"; g.fillStyle = text;
  for (const n of bm.nodes) {
    if (!(bm.k > 0.55 || (focus || q ? lit(n) : n.near.size > 5))) continue;
    g.globalAlpha = lit(n) ? 0.95 : 0.12; g.font = `${n === focus ? 600 : 400} ${n.near.size > 5 ? 13 : 12}px "Segoe UI Variable Text", "Segoe UI", sans-serif`;
    g.fillText(n.name.length > 34 ? n.name.slice(0, 33) + "…" : n.name, X(n), Y(n) + n.r * zoom + 5);
  }
  g.globalAlpha = 1;
}

// ---- using it
function bmAt(e) {
  const r = $("#bm-canvas").getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
  let best = null, far = 1e9;
  for (const n of bm.nodes) { const d = Math.hypot(bm.x + n.x * bm.k - x, bm.y + n.y * bm.k - y) - n.r; if (d < 9 && d < far) { far = d; best = n; } }
  return { x, y, node: best };
}
function bmEvents() {
  const c = $("#bm-canvas");
  c.addEventListener("pointerdown", (e) => { const p = bmAt(e); bm.drag = { ...p, sx: p.x, sy: p.y, moved: false }; c.setPointerCapture(e.pointerId); });
  c.addEventListener("pointermove", (e) => {
    const p = bmAt(e), d = bm.drag;
    if (!d) { if (p.node !== bm.hover) { bm.hover = p.node; c.style.cursor = p.node ? "pointer" : "grab"; bmDraw(); } return; }
    if (Math.hypot(p.x - d.sx, p.y - d.sy) > 4) d.moved = true;
    if (!d.moved) return;
    if (d.node) { d.node.x = (p.x - bm.x) / bm.k; d.node.y = (p.y - bm.y) / bm.k; if (bm.heat < 0.25) { const still = bm.heat <= 0.02; bm.heat = 0.25; if (still) bmRun(); } }
    else { bm.x += p.x - d.x; bm.y += p.y - d.y; d.x = p.x; d.y = p.y; bmDraw(); }
  });
  const up = () => { const d = bm.drag; bm.drag = null; if (d && !d.moved) d.node ? bmOpen(d.node.id) : bmClose(); };
  c.addEventListener("pointerup", up);
  c.addEventListener("pointercancel", () => (bm.drag = null));
  c.addEventListener("pointerleave", () => { if (bm.hover && !bm.drag) { bm.hover = null; bmDraw(); } });
  c.addEventListener("wheel", (e) => {
    e.preventDefault();
    const p = bmAt(e), k = Math.max(0.12, Math.min(5, bm.k * Math.exp(-e.deltaY * 0.0013)));
    bm.x = p.x - (p.x - bm.x) * (k / bm.k); bm.y = p.y - (p.y - bm.y) * (k / bm.k); bm.k = k; bmDraw();
  }, { passive: false });
  new ResizeObserver(() => { if (state.view === "brainmap") { bmSize(); bmDraw(); } }).observe(c.parentElement);
  $("#bm-find").addEventListener("input", (e) => { bm.find = e.target.value.trim(); bmDraw(); });
  $("#bm-find").addEventListener("keydown", (e) => {
    if (e.key === "Escape") { e.target.value = bm.find = ""; bmDraw(); }
    if (e.key !== "Enter" || !bm.find) return;
    const q = bm.find.toLowerCase(), hits = bm.nodes.filter((n) => n.name.toLowerCase().includes(q)).sort((a, b) => a.name.length - b.name.length);
    if (hits[0]) { e.target.value = bm.find = ""; bmOpen(hits[0].id); } else showNote("No note with that name.");
  });
  $("#bm-fit").onclick = () => { bmFit(); bmDraw(); };
  $("#bm-folder").onclick = async () => invoke("open_folder", { path: (await invoke("brain_status")).folder }).catch((e) => showNote(errText(e), true));
  $("#bm-close").onclick = bmClose;
  $("#bm-near").onclick = (e) => { const b = e.target.closest("[data-note]"); if (b) bmOpen(b.dataset.note); };
}
function bmClose() { bm.open = null; $("#bm-note").hidden = true; bmDraw(); }
async function bmOpen(id) {
  const n = bm.byId.get(id); if (!n) return;
  bm.open = id; bm.hover = null; bmDraw();
  const text = await invoke("brain_note", { note: id }).catch((e) => errText(e)), html = await invoke("render_markdown", { text: text.replace(/^# .*\n+/, "") });
  if (bm.open !== id) return;
  $("#bm-title").textContent = n.name; $("#bm-body").innerHTML = html;
  const near = [...n.near].sort((a, b) => a.name.localeCompare(b.name));
  $("#bm-near").innerHTML = near.length ? `<h3>Connected to</h3>${near.map((x) => `<button class="ghost sm" data-note="${esc(x.id)}">${esc(x.name)}</button>`).join("")}` : `<p class="muted">Not connected to another note yet.</p>`;
  const box = $("#bm-note"); box.hidden = false; box.scrollTop = 0;
  // the note must not cover its own dot
  const left = box.offsetLeft - 50, at = bm.x + n.x * bm.k;
  if (at > left) bm.x -= at - Math.max(60, left - 60);
  bmDraw();
}
