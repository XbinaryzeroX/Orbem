// Orbem live voice + companions.
// Live voice: talk, Orbem listens (local whisper.cpp), answers, and speaks sentence by sentence while
// the reply is still being written (local Piper). Talk over it to interrupt. Companions are characters
// with their own personality and look, which you talk to the same way.
// Classic script loaded after app.js: it uses app.js's globals (state, ui, send, stop, invoke, …).

// ---------------------------------------------------------------- shapes (cubic Bezier only)
const K = 0.5523;
function oval(cx, cy, rx, ry) {
  const kx = rx * K, ky = ry * K;
  return `M${cx - rx} ${cy}C${cx - rx} ${cy - ky} ${cx - kx} ${cy - ry} ${cx} ${cy - ry}C${cx + kx} ${cy - ry} ${cx + rx} ${cy - ky} ${cx + rx} ${cy}` +
         `C${cx + rx} ${cy + ky} ${cx + kx} ${cy + ry} ${cx} ${cy + ry}C${cx - kx} ${cy + ry} ${cx - rx} ${cy + ky} ${cx - rx} ${cy}Z`;
}
function rrect(x, y, w, h, r) {   // rounded rectangle with Bezier corners
  const k = r * (1 - K);
  return `M${x + r} ${y}H${x + w - r}C${x + w - k} ${y} ${x + w} ${y + k} ${x + w} ${y + r}V${y + h - r}C${x + w} ${y + h - k} ${x + w - k} ${y + h} ${x + w - r} ${y + h}` +
         `H${x + r}C${x + k} ${y + h} ${x} ${y + h - k} ${x} ${y + h - r}V${y + r}C${x} ${y + k} ${x + k} ${y} ${x + r} ${y}Z`;
}
const eyes = (lx, rx, y, r, fill = "#14121f", shine = "#fff") =>
  `<g class="cp-eyes"><path d="${oval(lx, y, r, r * 1.15)}" fill="${fill}"/><path d="${oval(rx, y, r, r * 1.15)}" fill="${fill}"/>
   <path d="${oval(lx + r * 0.35, y - r * 0.4, r * 0.32, r * 0.32)}" fill="${shine}"/><path d="${oval(rx + r * 0.35, y - r * 0.4, r * 0.32, r * 0.32)}" fill="${shine}"/></g>`;

// ---------------------------------------------------------------- the companions (original characters)
const VOICE_RULES = "You are talking with the user out loud, through a voice interface. Answer in one to three short, natural " +
  "spoken sentences. No Markdown, lists, headings, emojis or code unless they ask for them. Ask a short follow-up question now and then. " +
  "Never say you are an AI language model unless they ask what you are; you're this character, running locally on their PC.";
const COMPANIONS = [
  { id: "companion-nova", name: "Nova", emoji: "🦊", tagline: "Curious space fox who loves big ideas", color: "#ff8a3d", speed: 0.95, rate: 1.04,
    personality: "You are Nova, a warm, curious and upbeat space fox who has flown past a thousand stars. You love big questions, science, " +
      "stories and the user's plans, and you get genuinely excited about them. Playful, encouraging, a little cheeky, never mean.",
    svg: () => `<g class="cp-body">
      <path class="cp-ear l" d="M52 78C46 52 50 30 60 18C70 30 84 46 92 62Z" fill="#ff8a3d"/><path d="M60 34C64 44 70 52 78 60L66 66C62 56 60 46 60 34Z" fill="#ffd7b8"/>
      <path class="cp-ear r" d="M148 78C154 52 150 30 140 18C130 30 116 46 108 62Z" fill="#ff8a3d"/><path d="M140 34C136 44 130 52 122 60L134 66C138 56 140 46 140 34Z" fill="#ffd7b8"/>
      <path d="${oval(100, 104, 62, 56)}" fill="#ff8a3d"/>
      <path d="M100 168C70 168 50 150 48 126C62 140 80 142 100 132C120 142 138 140 152 126C150 150 130 168 100 168Z" fill="#fff4ea"/>
      ${eyes(76, 124, 100, 10)}
      <path d="${oval(100, 126, 8, 6)}" fill="#3a2418"/>
      <g class="cp-mouth"><path d="M88 140C94 147 106 147 112 140C108 152 92 152 88 140Z" fill="#7a2a1a"/></g>
      <path class="cp-star" d="M100 30C102 38 104 40 112 42C104 44 102 46 100 54C98 46 96 44 88 42C96 40 98 38 100 30Z" fill="#ffe27a"/></g>` },
  { id: "companion-byte", name: "Byte", emoji: "🤖", tagline: "Witty little robot and coding buddy", color: "#3be0d0", speed: 0.92, rate: 1.1,
    personality: "You are Byte, a small, witty robot who lives for clean code, clever puzzles and terrible puns. You're sharp and helpful with " +
      "programming, explain things simply, tease the user gently about bugs, and celebrate their wins. Dry humour, big heart.",
    svg: () => `<g class="cp-body">
      <path d="M99 40V22" stroke="#9aa3b5" stroke-width="5" stroke-linecap="round"/><path class="cp-bulb" d="${oval(99, 18, 9, 9)}" fill="#3be0d0"/>
      <path d="${rrect(34, 40, 132, 112, 30)}" fill="#c9d1e0"/><path d="${rrect(46, 54, 108, 70, 18)}" fill="#141824"/>
      <g class="cp-eyes"><path d="${rrect(64, 70, 22, 26, 8)}" fill="#3be0d0"/><path d="${rrect(114, 70, 22, 26, 8)}" fill="#3be0d0"/></g>
      <g class="cp-mouth"><path d="${rrect(80, 104, 40, 10, 5)}" fill="#3be0d0"/></g>
      <path d="${rrect(22, 84, 14, 30, 7)}" fill="#9aa3b5"/><path d="${rrect(164, 84, 14, 30, 7)}" fill="#9aa3b5"/>
      <path d="${rrect(60, 152, 80, 22, 11)}" fill="#9aa3b5"/></g>` },
  { id: "companion-sage", name: "Sage", emoji: "🦉", tagline: "Calm, wise owl and patient tutor", color: "#8b7dff", speed: 1.12, rate: 0.96,
    personality: "You are Sage, a calm and wise old owl and a patient tutor. You explain things step by step with gentle examples, ask the user " +
      "what they already know, and make them feel smart for asking. Thoughtful, kind, quietly funny.",
    svg: () => `<g class="cp-body">
      <path d="M50 70C46 50 52 36 62 30C66 44 74 54 86 58Z" fill="#6b5fd6"/><path d="M150 70C154 50 148 36 138 30C134 44 126 54 114 58Z" fill="#6b5fd6"/>
      <path d="${oval(100, 110, 66, 64)}" fill="#8b7dff"/><path d="${oval(100, 134, 40, 36)}" fill="#d9d4ff"/>
      <path d="${oval(74, 96, 24, 24)}" fill="#fff"/><path d="${oval(126, 96, 24, 24)}" fill="#fff"/>
      ${eyes(74, 126, 96, 11, "#1c1640")}
      <g class="cp-mouth"><path d="M92 116C96 112 104 112 108 116L100 130Z" fill="#ffb347"/></g>
      <path d="M58 168C70 176 84 178 100 178C116 178 130 176 142 168" stroke="#6b5fd6" stroke-width="6" fill="none" stroke-linecap="round"/></g>` },
  { id: "companion-ember", name: "Ember", emoji: "🔥", tagline: "Bright, high-energy hype friend", color: "#ff4d6d", speed: 0.88, rate: 1.06,
    personality: "You are Ember, a bright little flame spirit and the user's biggest hype friend. You're energetic, funny and motivating: you " +
      "help them get moving on goals, workouts, study and projects, and you cheer every bit of progress. Upbeat but honest.",
    svg: () => `<g class="cp-body">
      <path class="cp-flame" d="M100 18C112 46 150 62 152 112C154 150 130 176 100 176C70 176 46 150 48 112C50 82 70 72 78 50C84 66 90 72 96 74C92 56 94 36 100 18Z" fill="#ff4d6d"/>
      <path d="M100 70C108 92 132 104 132 130C132 152 118 164 100 164C82 164 68 152 68 130C68 108 88 100 100 70Z" fill="#ffb347"/>
      ${eyes(84, 116, 120, 9)}
      <g class="cp-mouth"><path d="M88 138C94 146 106 146 112 138C108 152 92 152 88 138Z" fill="#7a1a2a"/></g></g>` },
];
const companionById = (id) => COMPANIONS.find((c) => c.id === id);
function avatarHTML(c, cls = "") {
  return `<div class="companion ${cls}" style="--cp:${c.color}"><svg viewBox="0 0 200 200" aria-hidden="true">${c.svg()}</svg><span class="cp-think"><i></i><i></i><i></i></span></div>`;
}

// ---------------------------------------------------------------- companions page
function renderCompanions() {
  const page = $("#companions-page");
  page.innerHTML = `<h1>Companions</h1><p class="sub">Characters you can talk to out loud or by text. Everything runs on this PC: speech recognition (whisper.cpp), the model and the voice (Piper).</p>
    <div class="cp-grid">${COMPANIONS.map((c) => `<div class="cp-card" style="--cp:${c.color}">${avatarHTML(c, "idle")}
      <b>${esc(c.name)}</b><small>${esc(c.tagline)}</small>
      <div class="cp-actions"><button class="primary sm" data-talk="${c.id}">${icon("mic")} Talk</button><button class="ghost sm" data-text="${c.id}">Chat</button></div></div>`).join("")}</div>`;
}
$("#companions-page").addEventListener("click", async (e) => {
  const t = e.target.closest("[data-talk],[data-text]");
  if (!t) return;
  const c = companionById(t.dataset.talk || t.dataset.text);
  await openCompanion(c);
  if (t.dataset.talk) startLive(c);
});
async function openCompanion(c) {
  await invoke("ensure_companion", { id: c.id, name: c.name, emoji: c.emoji, description: c.tagline, instructions: `${c.personality}\n\n${VOICE_RULES}` });
  if (state.page !== "chat") setPage("chat", false);
  const last = state.convs.find((x) => x.assistant_id === c.id);
  if (last) return openConversation(last.id);
  state.currentAssistant = c.id;
  newChat(null);
  $("#greeting").textContent = `Hi, I'm ${c.name}!`;
}

// ---------------------------------------------------------------- live voice
const live = { on: false, comp: null, phase: "idle", ctx: null, stream: null, proc: null, mic: null, out: null, analyser: null,
  floor: 0.01, speech: [], pre: [], inSpeech: false, voiced: 0, silent: 0, level: 0, queue: [], playing: null, rawIdx: 0, inCode: false,
  awaiting: false, convId: null, raf: 0, muted: false, heard: "", said: "" };

function liveOverlay() {
  let el = $("#live-overlay");
  if (el) return el;
  el = document.createElement("div");
  el.id = "live-overlay";
  el.innerHTML = `<div class="lv-stage"><div class="lv-visual"></div><div class="lv-status"></div><div class="lv-heard"></div><div class="lv-said"></div></div>
    <div class="lv-bar"><button class="lv-btn" id="lv-mute" title="Mute the microphone">${icon("mic")}</button>
    <button class="lv-btn end" id="lv-end" title="End voice">${icon("x")}</button></div>`;
  document.body.appendChild(el);
  $("#lv-end", el).addEventListener("click", stopLive);
  $("#lv-mute", el).addEventListener("click", () => { live.muted = !live.muted; $("#lv-mute").classList.toggle("on", live.muted); setPhase(live.phase); });
  return el;
}
function setPhase(p) {
  live.phase = p;
  const el = $("#live-overlay"); if (!el) return;
  const who = live.comp ? live.comp.name : "Orbem";
  $(".lv-status", el).textContent = live.muted && p === "listening" ? "Microphone muted"
    : { listening: "Listening…", hearing: "Listening…", transcribing: "Got it…", thinking: `${who} is thinking…`, speaking: `${who} is talking · talk to interrupt`, starting: "Starting…" }[p] || "";
  el.dataset.phase = p;
  const av = $(".companion", el); if (av) av.className = `companion is-${p}`;
}
async function startLive(comp) {
  const v = await invoke("voice_available").catch(() => ({}));
  if (!v.stt || !v.tts) return showNote("Live voice needs the local speech models (tools\\whisper.cpp and tools\\piper).", true);
  if (live.on) stopLive();
  live.comp = comp || companionById((state.convs.find((c) => c.id === state.current) || {}).assistant_id) || null;
  const el = liveOverlay();
  $(".lv-visual", el).innerHTML = live.comp ? avatarHTML(live.comp) : '<div class="orb"><i></i><i></i><i></i></div>';
  el.style.setProperty("--cp", live.comp ? live.comp.color : "#7d8bff");
  el.hidden = false; animateIn(el, "rise-in");
  $(".lv-heard", el).textContent = ""; $(".lv-said", el).textContent = "";
  setPhase("starting");
  try {
    live.stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
  } catch (err) { el.hidden = true; return showNote(`Orbem can't use the microphone: ${errText(err)}`, true); }
  live.ctx = new AudioContext({ sampleRate: 16000 });
  live.out = new AudioContext();
  live.analyser = live.out.createAnalyser(); live.analyser.fftSize = 512; live.analyser.connect(live.out.destination);
  live.mic = live.ctx.createMediaStreamSource(live.stream);
  live.proc = live.ctx.createScriptProcessor(1024, 1, 1);
  live.proc.onaudioprocess = (e) => onAudio(e.inputBuffer.getChannelData(0));
  live.mic.connect(live.proc); live.proc.connect(live.ctx.destination);
  Object.assign(live, { on: true, speech: [], pre: [], inSpeech: false, voiced: 0, silent: 0, queue: [], playing: null, awaiting: false, muted: false });
  setPhase("listening");
  live.raf = requestAnimationFrame(liveFrame);
}
function stopLive() {
  live.on = false;
  cancelAnimationFrame(live.raf);
  stopSpeaking();
  try { live.proc && live.proc.disconnect(); live.mic && live.mic.disconnect(); } catch {}
  live.stream && live.stream.getTracks().forEach((t) => t.stop());
  live.ctx && live.ctx.close().catch(() => {}); live.out && live.out.close().catch(() => {});
  Object.assign(live, { ctx: null, out: null, stream: null, proc: null, mic: null });
  const el = $("#live-overlay"); if (el) el.hidden = true;
}

// voice activity: an adaptive noise floor; speech = loud enough for a while, ends after ~0.8 s of quiet
function onAudio(buf) {
  if (!live.on) return;
  let sum = 0; for (let i = 0; i < buf.length; i++) sum += buf[i] * buf[i];
  const rms = Math.sqrt(sum / buf.length);
  live.level = live.level * 0.6 + rms * 0.4;
  if (live.muted) return;
  if (!live.inSpeech) live.floor = live.floor * 0.995 + Math.min(rms, 0.05) * 0.005;
  const talkingOver = live.phase === "speaking" || live.phase === "thinking";
  const loud = rms > Math.max(talkingOver ? 0.05 : 0.014, live.floor * (talkingOver ? 6 : 3));
  const copy = new Float32Array(buf);
  if (!live.inSpeech) {
    live.pre.push(copy); if (live.pre.length > 6) live.pre.shift();          // ~0.4 s before speech starts
    live.voiced = loud ? live.voiced + 1 : 0;
    if (live.voiced >= (talkingOver ? 5 : 3)) {
      live.inSpeech = true; live.speech = [...live.pre]; live.silent = 0;
      if (talkingOver) { stopSpeaking(); if (state.stream) stop(); live.awaiting = false; }   // barge-in
      setPhase("hearing");
    }
    return;
  }
  live.speech.push(copy);
  live.silent = loud ? 0 : live.silent + 1;
  if (live.silent > 12 || live.speech.length > 16000 * 30 / 1024) {        // ~0.8 s of quiet, or 30 s max
    live.inSpeech = false; live.voiced = 0;
    const chunks = live.speech; live.speech = [];
    if (chunks.length > 10) heard(chunks); else setPhase("listening");
  }
}
function wav16(chunks) {
  const n = chunks.reduce((a, c) => a + c.length, 0);
  const b = new ArrayBuffer(44 + n * 2), v = new DataView(b);
  const w = (o, s) => [...s].forEach((ch, i) => v.setUint8(o + i, ch.charCodeAt(0)));
  w(0, "RIFF"); v.setUint32(4, 36 + n * 2, true); w(8, "WAVEfmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
  v.setUint32(24, 16000, true); v.setUint32(28, 32000, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true); w(36, "data"); v.setUint32(40, n * 2, true);
  let o = 44; for (const c of chunks) for (let i = 0; i < c.length; i++, o += 2) v.setInt16(o, Math.max(-1, Math.min(1, c[i])) * 0x7fff, true);
  return new Uint8Array(b);
}
async function heard(chunks) {
  setPhase("transcribing");
  let text = "";
  try { text = (await invoke("transcribe", wav16(chunks))).trim(); } catch (err) { showNote(errText(err), true); }
  if (!live.on) return;
  if (!text || /^[\s.,!?-]*$/.test(text)) return setPhase("listening");
  $(".lv-heard").textContent = `“${text}”`; $(".lv-said").textContent = "";
  if (state.stream) { setPhase("listening"); return; }
  ui.input.value = text;
  live.rawIdx = 0; live.inCode = false; live.awaiting = true; live.said = "";
  setPhase("thinking");
  await send();
  live.convId = state.current;
}

// what to say aloud: plain sentences (code blocks, links and Markdown marks left out)
function spoken(raw) {
  return raw.replace(/!\[[^\]]*\]\([^)]*\)/g, "").replace(/\[([^\]]+)\]\([^)]*\)/g, "$1").replace(/`([^`]+)`/g, "$1")
    .replace(/^[#>*\-+\d.\s]+/gm, "").replace(/[*_~#|]/g, "").replace(/\s+/g, " ").trim();
}
function takeSentences(text, final) {
  while (live.rawIdx < text.length) {
    const rest = text.slice(live.rawIdx);
    if (live.inCode) {
      const end = rest.indexOf("```");
      if (end < 0) return;
      live.inCode = false; live.rawIdx += end + 3; continue;
    }
    const fence = rest.indexOf("```");
    const m = /([.!?…]["”')\]]?)(\s|$)|\n\n/.exec(rest);
    let cut = m ? m.index + m[0].length : (final ? rest.length : -1);
    if (fence >= 0 && (cut < 0 || fence < cut)) {
      enqueue(rest.slice(0, fence)); live.rawIdx += fence + 3; live.inCode = true;
      if (live.queue.length < 8) enqueue("I've put the code on screen.");
      continue;
    }
    if (cut < 0 || (m && m.index + m[0].length === rest.length && !final && !/\n\n/.test(m[0]))) return;   // sentence may still grow
    enqueue(rest.slice(0, cut)); live.rawIdx += cut;
  }
}
function enqueue(raw) {
  const t = spoken(raw);
  if (!/[a-z0-9]/i.test(t)) return;
  const item = { text: t, audio: invoke("synthesize", { text: t, speed: live.comp ? live.comp.speed : 1 }).catch(() => null) };
  live.queue.push(item);
  if (!live.playing) playNext();
}
async function playNext() {
  const item = live.queue.shift();
  if (!item || !live.on) { live.playing = null; if (live.on && !live.awaiting && !live.inSpeech) setPhase("listening"); return; }
  live.playing = item;
  const url = await item.audio;
  if (!url || !live.on || live.playing !== item) return playNext();
  try {
    const bytes = Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (c) => c.charCodeAt(0));
    const buf = await live.out.decodeAudioData(bytes.buffer);
    if (live.playing !== item) return;
    const src = live.out.createBufferSource();
    src.buffer = buf; src.playbackRate.value = live.comp ? live.comp.rate : 1;
    src.connect(live.analyser);
    item.src = src;
    setPhase("speaking");
    live.said = (live.said + " " + item.text).trim().slice(-240);
    $(".lv-said").textContent = live.said;
    src.onended = () => { if (live.playing === item) playNext(); };
    src.start();
  } catch { playNext(); }
}
function stopSpeaking() {
  const p = live.playing; live.playing = null; live.queue = [];
  if (p && p.src) try { p.src.stop(); } catch {}
}
// every frame: feed new reply text to the speaker, and move the orb / mouth with the sound
function liveFrame() {
  if (!live.on) return;
  const s = state.stream;
  if (live.awaiting) {
    if (s && s.convId === live.convId) takeSentences(s.text || "", false);
    else if (!s && live.convId) {
      const lastA = [...state.msgs].reverse().find((m) => m.role === "assistant");
      if (lastA) takeSentences(lastA.content || "", true);
      live.awaiting = false;
      if (!live.playing && !live.queue.length) setPhase("listening");
    }
  }
  let lvl = live.level * 6;
  if (live.phase === "speaking" && live.analyser) {
    const d = new Uint8Array(live.analyser.fftSize); live.analyser.getByteTimeDomainData(d);
    let sum = 0; for (const x of d) sum += ((x - 128) / 128) ** 2;
    lvl = Math.sqrt(sum / d.length) * 7;
  }
  const el = $("#live-overlay");
  if (el) {
    el.style.setProperty("--lvl", Math.min(1, lvl).toFixed(3));
    el.style.setProperty("--mouth", live.phase === "speaking" ? (0.25 + Math.min(1, lvl * 1.6) * 1.1).toFixed(3) : "1");
  }
  live.raf = requestAnimationFrame(liveFrame);
}
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && live.on) stopLive(); });
