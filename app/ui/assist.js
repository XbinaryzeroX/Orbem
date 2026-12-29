// The PC assistant's bar (src-tauri/src/assistant.rs). It only sends messages and shows what comes back.
const { invoke } = window.__TAURI__.core, { listen } = window.__TAURI__.event;
const $ = (s) => document.querySelector(s);
const talk = $("#talk"), text = $("#text"), mic = $("#mic");
const err = (e) => String((e && e.message) || e);
let st = {}, busy = false, answer = null, raw = "", asking = null, spoken = false, rec = null, out = null;

// ---- size: the window is as high as what is in it
let sized = 0;
function fit() {
  text.style.height = "38px";
  text.style.height = Math.min(120, text.scrollHeight) + "px";
  const h = Math.ceil((talk.hidden ? 0 : talk.scrollHeight) + ($("#ask").hidden ? 0 : $("#ask").offsetHeight + 8) + ($("#mail").hidden ? 0 : $("#mail").offsetHeight + 8) + $("#row").offsetHeight + 10);
  const want = Math.min(h, $("#mail").hidden ? 460 : 560);
  if (Math.abs(want - sized) > 1) { sized = want; invoke("assistant_size", { height: want }); }
  talk.scrollTop = talk.scrollHeight;
}
function add(cls, t) {
  const el = document.createElement("div");
  el.className = cls;
  if (t != null) el.textContent = t;
  talk.hidden = false; talk.append(el);
  return el;
}
// a little Markdown, built from text nodes only: paragraphs, lists, **bold** and `code`
function rich(el, src) {
  const inline = (to, s) => {
    for (const part of s.split(/(\*\*[^*]+\*\*|`[^`]+`)/)) {
      const tag = /^\*\*/.test(part) ? "b" : /^`/.test(part) ? "code" : "";
      if (!tag) { to.append(part); continue; }
      const x = document.createElement(tag); x.textContent = tag === "b" ? part.slice(2, -2) : part.slice(1, -1); to.append(x);
    }
  };
  el.replaceChildren();
  let list = null;
  for (const line of src.split("\n")) {
    const item = /^\s*(?:[-*•]|\d+\.)\s+(.*)/.exec(line);
    if (item) { if (!list) { list = document.createElement("ul"); el.append(list); } const li = document.createElement("li"); inline(li, item[1]); list.append(li); continue; }
    list = null;
    if (!line.trim()) continue;
    const p = document.createElement("p"); inline(p, line.replace(/^#+\s*/, "")); el.append(p);
  }
}
function setBusy(on) {
  busy = on;
  document.body.classList.toggle("busy", on);
  $("#send").title = on ? "Stop (Esc)" : "Send (Enter)"; $("#send").setAttribute("aria-label", on ? "Stop" : "Send");
}
function clear() { talk.replaceChildren(); talk.hidden = true; answer = null; raw = ""; fit(); }

async function send(said) {
  const t = (said ?? text.value).trim();
  if (!t || busy) return;
  hush();
  if (said == null) text.value = "";
  // one question and its answer at a time stay in view, with the one before
  const mine = talk.querySelectorAll(".me");
  if (mine.length > 1) while (talk.firstChild && talk.firstChild !== mine[mine.length - 1]) talk.firstChild.remove();
  add("me", t); answer = null; raw = ""; spoken = said != null; setBusy(true); fit();
  const now = new Date().toLocaleString("en-US", { weekday: "long", year: "numeric", month: "long", day: "numeric", hour: "numeric", minute: "2-digit" });
  try { await invoke("assistant_ask", { text: t, now }); } catch (e) { add("bad", err(e)); setBusy(false); fit(); }
}

listen("assist", ({ payload: p }) => {
  if (p.ev === "step") { answer = null; raw = ""; }
  else if (p.ev === "text" || p.ev === "replace") {
    raw = p.ev === "text" ? raw + p.text : p.text;
    if (!raw.trim()) { if (answer) { answer.remove(); answer = null; fit(); } return; }
    answer ||= add("it"); rich(answer, raw);
  } else if (p.ev === "tool") {
    let el = document.getElementById("t-" + p.id);
    // the step says what it is doing; the model's own announcement of it isn't needed as well
    if (answer) { answer.remove(); answer = null; raw = ""; }
    if (!el) { el = add("step"); el.id = "t-" + p.id; el.append(document.createElement("i"), document.createElement("span")); }
    el.className = "step " + p.status; el.lastChild.textContent = p.label;
    if (p.status !== "running" && asking === p.id) closeAsk();
  } else if (p.ev === "ask") {
    asking = p.id;
    if (p.mail) showMail(p.mail);
    else { $("#ask-text").textContent = p.text; $("#ask").hidden = false; $("#no").focus(); }
  } else if (p.ev === "done") {
    closeAsk(); setBusy(false);
    talk.querySelectorAll(".step.running").forEach((e) => (e.className = "step denied"));
    if (p.error) add("bad", p.error);
    else if (p.stopped) add("bad", "Stopped.");
    else if (answer && (st.speak || spoken)) speak(raw);
    else tidy();
    if (!called) text.focus();
  }
  fit();
});
function closeAsk() { asking = null; $("#ask").hidden = true; $("#mail").hidden = true; }
// ---- a draft: the user can change everything, and only this Send button sends it
function showMail(m) {
  const from = $("#mail-from"), all = st.accounts?.length ? st.accounts : [m.from];
  from.replaceChildren(...all.map((a) => { const o = document.createElement("option"); o.textContent = o.value = a; o.selected = a === m.from; return o; }));
  $("#mail-from-row").hidden = all.length < 2;
  $("#mail-to").value = m.to; $("#mail-subject").value = m.subject; $("#mail-body").value = m.body; $("#mail-say").textContent = "";
  $("#mail").hidden = false;
  (m.to ? $("#mail-body") : $("#mail-to")).focus();
}
function mailDone(action) {
  const id = asking; if (!id) return;
  const mail = { from: $("#mail-from").value, to: $("#mail-to").value.trim(), subject: $("#mail-subject").value.trim(), body: $("#mail-body").value };
  if (action && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test((mail.to.split(/[,;]/)[0].match(/<([^>]+)>/)?.[1] || mail.to.split(/[,;]/)[0]).trim())) { $("#mail-say").textContent = "Fill in who it goes to."; return $("#mail-to").focus(); }
  if (action && !mail.body.trim()) { $("#mail-say").textContent = "The email is empty."; return $("#mail-body").focus(); }
  closeAsk(); fit();
  invoke("agent_decide", action ? { callId: id, allow: true, text: JSON.stringify({ action, mail }) } : { callId: id, allow: false });
}
$("#mail-no").onclick = () => mailDone(null);
$("#mail-draft").onclick = () => mailDone("draft");
$("#mail-send").onclick = () => mailDone("send");
function decide(allow) { const id = asking; if (!id) return; closeAsk(); fit(); invoke("agent_decide", { callId: id, allow }); }
$("#yes").onclick = () => decide(true);
$("#no").onclick = () => decide(false);

listen("assist-show", ({ payload }) => { apply(payload); if (!called) text.focus(); sized = 0; fit(); });   // it reopens as a single line
listen("assistant-state", ({ payload }) => { apply(payload); keepListening(); });
function apply(s) {
  st = s;
  document.documentElement.dataset.theme = s.theme === "system" ? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : s.theme;
  text.placeholder = s.state === "loading" ? "Getting ready…" : s.state === "error" || s.state === "paused" ? s.note : "Ask about this PC, or tell me what to do";
}

$("#row").onsubmit = (e) => { e.preventDefault(); busy ? invoke("assistant_stop") : send(); };
$("#new").onclick = () => { if (!busy) { invoke("assistant_new"); clear(); text.focus(); } };
text.oninput = fit;
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    if (rec) return stopMic(false);
    if (playing()) return hush();
    if (asking && !$("#mail").hidden) return mailDone(null);
    if (busy) return invoke("assistant_stop");
    return invoke("assistant_hide");
  }
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing && e.target === text) { e.preventDefault(); send(); }
  if (e.ctrlKey && e.key.toLowerCase() === "n") { e.preventDefault(); $("#new").click(); }
});

// ---- talking: record until it is quiet, turn it into text on this PC (whisper.cpp), and answer aloud (Piper)
mic.onclick = () => (rec ? stopMic(true) : startMic());
async function startMic() {
  if (busy) return;
  hush();
  const v = await invoke("voice_available").catch(() => ({}));
  if (!v.stt) { add("bad", "Talking needs the voice files. In Orbem, open Companions and choose Get voices."); return fit(); }
  let stream;
  try { stream = await openMic(st.microphone); }
  catch (e) { add("bad", `I can't use the microphone: ${err(e)}`); return fit(); }
  const ctx = new AudioContext({ sampleRate: 16000 }), src = ctx.createMediaStreamSource(stream), node = ctx.createScriptProcessor(1024, 1, 1);
  rec = { stream, ctx, node, parts: [], spoke: 0, quiet: 0, floor: 0.01 };
  node.onaudioprocess = ({ inputBuffer }) => {
    if (!rec) return;
    const b = inputBuffer.getChannelData(0), loud = Math.sqrt(b.reduce((a, x) => a + x * x, 0) / b.length);
    rec.parts.push(new Float32Array(b));
    if (loud > Math.max(0.014, rec.floor * 3)) { rec.spoke++; rec.quiet = 0; } else { rec.quiet++; rec.floor = rec.floor * 0.99 + loud * 0.01; }
    if (rec.spoke > 3 ? rec.quiet > 10 : rec.quiet > 120) stopMic(rec.spoke > 3);   // about 0.7 s after the last word, or 8 s without one
    else if (rec.parts.length > 900) stopMic(true);
  };
  src.connect(node); node.connect(ctx.destination);
  mic.classList.add("on"); mic.title = "Listening. Click when you're done";
  text.placeholder = "Listening…";
}
async function stopMic(use) {
  const r = rec; if (!r) return;
  rec = null; mic.classList.remove("on"); mic.title = "Talk"; apply(st);
  r.node.disconnect(); r.stream.getTracks().forEach((t) => t.stop()); r.ctx.close();
  if (!use) return;
  text.placeholder = "Got it…";
  try {
    const t = (await invoke("transcribe", wav(r.parts))).trim();
    if (/[\p{L}\p{N}]/u.test(t)) await send(t);
  } catch (e) { add("bad", err(e)); fit(); }
  apply(st);
}
function wav(parts) {
  const n = parts.reduce((a, c) => a + c.length, 0), v = new DataView(new ArrayBuffer(44 + n * 2));
  const w = (o, s) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  w(0, "RIFF"); v.setUint32(4, 36 + n * 2, true); w(8, "WAVEfmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
  v.setUint32(24, 16000, true); v.setUint32(28, 32000, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true); w(36, "data"); v.setUint32(40, n * 2, true);
  let o = 44; for (const c of parts) for (const x of c) { v.setInt16(o, Math.max(-1, Math.min(1, x)) * 0x7fff, true); o += 2; }
  return new Uint8Array(v.buffer);
}
const playing = () => !!out;
function hush() { tidy(); if (!out) return; const o = out; out = null; try { o.src?.stop(); } catch {} o.ctx.close().catch(() => {}); }
async function speak(md) {
  // the first two sentences; the rest can be read in the bar
  const all = md.replace(/[*`#]/g, "").replace(/[A-Z]:\\\S+/g, (p) => p.split("\\").pop()).trim();
  const said = (all.match(/[^.!?\n]+(?:[.!?](?!\s|$)[^.!?\n]*)*[.!?]*/g) || []).map((x) => x.trim()).filter((x) => /[\p{L}\p{N}]/u.test(x)).slice(0, 2);
  if (!said.length) return tidy();
  const me = (out = { ctx: new AudioContext(), src: null }), machine = st.voice === "machine";
  // the second sentence is made while the first one plays
  const make = async (t) => {
    const url = await invoke("synthesize", { text: t.slice(0, 350), speed: machine ? MACHINE.speed : 0.9, speaker: machine ? MACHINE.speaker : null });
    return me.ctx.decodeAudioData(Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (c) => c.charCodeAt(0)).buffer);
  };
  try {
    let next = make(said[0]);
    for (let i = 0; i < said.length; i++) {
      const buf = await next;
      if (out !== me) return;
      if (i + 1 < said.length) { next = make(said[i + 1]); next.catch(() => {}); }
      me.src = machine ? machineVoice(me.ctx, buf) : me.ctx.createBufferSource();
      if (!machine) { me.src.buffer = buf; me.src.connect(me.ctx.destination); }
      await new Promise((done) => { me.src.onended = done; me.src.start(); });
      if (out !== me) return;
    }
    await new Promise((r) => setTimeout(r, machine ? 350 : 0));   // let the room ring out
  } catch {}
  if (out === me) hush();
}

// ---- "Hey <name>": opened by voice, the bar goes away by itself again
let called = false, away = 0;
function tidy() {
  clearTimeout(away);
  if (called) away = setTimeout(() => { if (called && !busy && !playing() && !rec && !text.value) { called = false; invoke("assistant_hide"); } }, 15000);
}
for (const e of ["pointerdown", "keydown"]) document.addEventListener(e, () => { called = false; }, true);   // now they are using it by hand
async function onName(rest) {
  if (/^(stop|cancel|quiet|be quiet|shut up|never ?mind|that'?s enough)\b/i.test(rest)) { hush(); if (busy) invoke("assistant_stop"); return; }
  if (busy || rec) return;
  called = called || !(await invoke("assistant_open"));
  await invoke("assistant_call");
  hush();
  if (rest) return send(rest);
  await speak(st.voice === "machine" ? "I am listening." : "Yes?");
  while (playing()) await new Promise((r) => setTimeout(r, 80));
  if (!busy && !rec) startMic();
}
function keepListening() {
  const want = st.on && st.wake && st.state === "ready";
  if (want) wake.start(st.name, onName, (note) => invoke("assistant_wake_state", { note }), st.microphone || ""); else wake.stop();
}

invoke("assistant_status").then((s) => { apply(s); fit(); keepListening(); });
