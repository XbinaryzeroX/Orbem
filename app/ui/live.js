// Orbem live voice + companions.
// Live voice: talk, Orbem listens (local whisper.cpp), answers, and speaks sentence by sentence while
// the reply is still being written (local Piper, see voice.rs). Talk over it to interrupt. Companions are characters
// with their own personality and look, which you talk to the same way.
// Classic script loaded after app.js: it uses app.js's globals (state, ui, send, stop, invoke, …).

// ---------------------------------------------------------------- the companions (original characters)
// One family: a flat shape in one colour and two eyes. The shape says who it is; the eyes and the way it
// moves say what it is doing (style.css, "companions"). Everything is drawn in a 200 x 200 box.
const VOICE_RULES = "You are talking with the user out loud, through a voice interface. Answer in one to three short, natural " +
  "spoken sentences. No Markdown, lists, headings, emojis or code unless they ask for them. Ask a short follow-up question now and then. " +
  "Never say you are an AI language model unless they ask what you are; you're this character, running locally on their PC.";
// speaker: a voice in the LibriTTS-R file (voice.rs), chosen for its pitch, liveliness and clear words
const COMPANIONS = [
  { id: "companion-nova", name: "Nova", emoji: "⭐", tagline: "Curious star who loves big ideas", color: "#ff7a1a", speaker: 590, speed: 0.95, eyes: [100, 98],
    hello: "Hi, I'm Nova! What are we wondering about today?",
    personality: "You are Nova, a warm, curious and upbeat little star who has seen a thousand worlds go by. You love big questions, science, " +
      "stories and the user's plans, and you get genuinely excited about them. Playful, encouraging, a little cheeky, never mean.",
    shape: "M100 14C110 14 116 24 121 42C127 63 137 73 158 79C176 84 186 90 186 100C186 110 176 116 158 121C137 127 127 137 121 158C116 176 110 186 100 186C90 186 84 176 79 158C73 137 63 127 42 121C24 116 14 110 14 100C14 90 24 84 42 79C63 73 73 63 79 42C84 24 90 14 100 14Z" },
  { id: "companion-byte", name: "Byte", emoji: "🤖", tagline: "Witty little robot and coding buddy", color: "#19c3b2", speaker: 600, speed: 0.95, eyes: [100, 108],
    hello: "Byte here. Show me the bug, and nobody gets hurt.",
    personality: "You are Byte, a small, witty robot who lives for clean code, clever puzzles and terrible puns. You're sharp and helpful with " +
      "programming, explain things simply, tease the user gently about bugs, and celebrate their wins. Dry humour, big heart.",
    shape: "M88 26C88 18 93 14 100 14C107 14 112 18 112 26V36H138C162 36 176 50 176 74V84C186 84 192 90 192 100V120C192 130 186 136 176 136V142C176 166 162 180 138 180H62C38 180 24 166 24 142V136C14 136 8 130 8 120V100C8 90 14 84 24 84V74C24 50 38 36 62 36H88Z" },
  { id: "companion-sage", name: "Sage", emoji: "🦉", tagline: "Calm, wise owl and patient tutor", color: "#8f7bff", speaker: 800, speed: 1.1, eyes: [100, 92, 19, 21, 29], beak: "M100 100C105 100 108 104 107 109L103 124C102 128 98 128 97 124L93 109C92 104 95 100 100 100Z",
    hello: "Hello, I'm Sage. Take your time. What would you like to understand?",
    personality: "You are Sage, a calm and wise old owl and a patient tutor. You explain things step by step with gentle examples, ask the user " +
      "what they already know, and make them feel smart for asking. Thoughtful, kind, quietly funny.",
    shape: "M26 22C28 12 39 9 49 16C64 27 84 34 100 48C116 34 136 27 151 16C161 9 172 12 174 22C178 42 180 70 180 104C180 154 146 188 100 188C54 188 20 154 20 104C20 70 22 42 26 22Z" },
  { id: "companion-ember", name: "Ember", emoji: "🔥", tagline: "Bright, high-energy hype friend", color: "#ff4560", speaker: 150, speed: 0.92, eyes: [100, 122],
    hello: "Hey, it's Ember! Pick one thing and let's get it done!",
    personality: "You are Ember, a bright little flame spirit and the user's biggest hype friend. You're energetic, funny and motivating: you " +
      "help them get moving on goals, workouts, study and projects, and you cheer every bit of progress. Upbeat but honest.",
    shape: "M92 18C96 10 106 10 112 18C120 30 126 42 138 54C144 60 149 58 152 52C156 45 164 46 168 54C176 70 180 92 180 112C180 156 146 188 100 188C54 188 20 156 20 114C20 78 44 62 66 46C78 37 86 30 92 18Z" },
];
// Orbem itself, when you talk without a companion
const ORBEM = { id: "", name: "Orbem", color: "#f2f2f2", eyes: [100, 96], shape: "M100 16C148 16 184 52 184 100C184 148 148 184 100 184C52 184 16 148 16 100C16 52 52 16 100 16Z" };
const companionById = (id) => COMPANIONS.find((c) => c.id === id);
function avatarHTML(c, cls = "") {
  const [x, y, w = 8, h = 20.75, gap = 21] = c.eyes, round = Math.min(h, w * 4 / 3), v = h - round;   // eyes: centre, half width and height, half distance
  const eye = (cx, side) => `<path class="cp-eye ${side}" d="M${cx - w} ${y - v}C${cx - w} ${y - h - round / 3} ${cx + w} ${y - h - round / 3} ${cx + w} ${y - v}V${y + v}C${cx + w} ${y + h + round / 3} ${cx - w} ${y + h + round / 3} ${cx - w} ${y + v}Z"/>`;
  return `<div class="companion ${cls}" style="--cp:${c.color}"><svg viewBox="0 0 200 200" aria-hidden="true"><g class="cp-body"><path class="cp-shape" d="${c.shape}"/>
    <g class="cp-look"><g class="cp-eyes">${eye(x - gap, "l")}${eye(x + gap, "r")}</g>${c.beak ? `<path class="cp-beak" d="${c.beak}"/>` : ""}</g></g></svg></div>`;
}
/// Speak a text with a companion's voice. Resolves to a WAV data: URL.
const say = (text, c) => invoke("synthesize", { text, speed: c ? c.speed : 1, speaker: c ? c.speaker : null });

// ---------------------------------------------------------------- companions page
function renderCompanions() {
  $("#companions-page").innerHTML = `<div class="page-head"><h2>Companions</h2></div>
    <p class="muted">Talk to them out loud or by text. Listening, thinking and speaking all happen on this PC.</p>
    <div id="cp-setup" aria-live="polite"></div>
    <div class="cp-grid">${COMPANIONS.map((c) => `<div class="cp-card" data-comp="${c.id}">
      <button class="cp-face" data-hello="${c.id}" title="Hear ${esc(c.name)}'s voice" aria-label="Hear ${esc(c.name)}'s voice">${avatarHTML(c, "is-idle")}</button>
      <b>${esc(c.name)}</b><small>${esc(c.tagline)}</small>
      <div class="cp-actions"><button class="primary sm" data-talk="${c.id}">${icon("mic")} Talk</button><button class="ghost sm" data-text="${c.id}">Chat</button></div></div>`).join("")}</div>`;
  renderVoiceSetup();
}
// voices come with the companions: one click gets whatever this PC doesn't have yet
const voiceSetup = { p: null, listening: false };
async function renderVoiceSetup() {
  if (!voiceSetup.listening) {
    voiceSetup.listening = true;
    await listen("voice-setup", (e) => {
      voiceSetup.p = e.payload.finished ? null : e.payload;
      if (e.payload.finished) {
        if (!e.payload.error) showNote("The voices are ready. Click a companion to hear it.");
        else if (e.payload.error !== "Stopped") showNote(e.payload.error, true);
      }
      renderVoiceSetup();
    });
  }
  const v = await invoke("voice_available").catch(() => null), box = $("#cp-setup");
  if (!box || !v) return;
  const p = voiceSetup.p, mb = (n) => Math.round(n / 1e6);
  if (!v.missing && !v.setting_up) { box.innerHTML = ""; return; }
  if (v.setting_up || p) {
    if (!$("#cp-stop", box)) box.innerHTML = `<div class="cp-setup"><div><b>Getting the voices</b><small></small><i><u></u></i></div><button class="ghost sm" id="cp-stop">Stop</button></div>`;
    $("small", box).textContent = p ? `${mb(p.done)} of ${mb(p.total)} MB` : "Starting…";
    $("u", box).style.width = p && p.total ? `${(p.done / p.total) * 100}%` : "0";
    return;
  }
  box.innerHTML = `<div class="cp-setup"><div><b>${v.stt && v.tts ? "Give each companion its own voice" : "Set up the voices"}</b>
    <small>One download of ${mb(v.missing)} MB. They run on your processor, so your graphics card stays free.</small></div><button class="primary sm" id="cp-get">Get voices</button></div>`;
}
let helloing = null;
async function hello(c, card) {
  const before = helloing;
  if (before) { before.stop(); if (before.id === c.id) return; }   // a second click stops it, another face takes over
  const av = $(".companion", card), out = new AudioContext(), meter = out.createAnalyser();
  let src = null, frame = 0, over = false;
  const stop = () => {
    if (over) return;
    over = true; helloing = null; cancelAnimationFrame(frame);
    try { src && src.stop(); } catch {}
    out.close().catch(() => {});
    av.className = "companion is-idle"; av.style.removeProperty("--lvl");
    // give the voice's memory back, unless something else is about to use it
    setTimeout(() => { if (!live.on && !helloing) invoke("voice_rest").catch(() => {}); }, 4000);
  };
  helloing = { id: c.id, stop };
  av.className = "companion is-thinking";
  try {
    const url = await say(c.hello, c);
    const buf = await out.decodeAudioData(Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (x) => x.charCodeAt(0)).buffer);
    if (over) return;
    src = out.createBufferSource(); src.buffer = buf; src.connect(meter); meter.connect(out.destination);
    av.className = "companion is-speaking";
    const d = new Uint8Array(meter.fftSize = 512);
    const tick = () => {
      meter.getByteTimeDomainData(d);
      let sum = 0; for (const x of d) sum += ((x - 128) / 128) ** 2;
      av.style.setProperty("--lvl", Math.min(1, Math.sqrt(sum / d.length) * 7).toFixed(3));
      frame = requestAnimationFrame(tick);
    };
    src.onended = stop; src.start(); tick();
  } catch (err) { stop(); showNote(errText(err), true); }
}
$("#companions-page").addEventListener("click", async (e) => {
  if (e.target.closest("#cp-get")) { await invoke("voice_setup").catch((err) => showNote(errText(err), true)); return renderVoiceSetup(); }
  if (e.target.closest("#cp-stop")) return invoke("voice_setup_stop");
  const h = e.target.closest("[data-hello]");
  if (h) return hello(companionById(h.dataset.hello), h);
  const t = e.target.closest("[data-talk],[data-text]");
  if (!t) return;
  if (helloing) helloing.stop();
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
  const av = $(".companion", el); if (av) av.className = `companion is-${live.muted && p === "listening" ? "asleep" : p}`;
}
async function startLive(comp) {
  const v = await invoke("voice_available").catch(() => ({}));
  if (!v.stt || !v.tts) {
    if (onLinux) return showNote("Live voice is only on Windows for now. You can still chat by text.", true);
    if (!v.missing) return showNote("Live voice needs whisper.cpp and Piper in the project's tools folder.", true);
    showView("companions");
    return showNote("Set up the voices first. It's one download.", true);
  }
  if (live.on) stopLive();
  live.comp = comp || companionById((state.convs.find((c) => c.id === state.current) || {}).assistant_id) || null;
  const el = liveOverlay();
  $(".lv-visual", el).innerHTML = avatarHTML(live.comp || ORBEM);
  el.style.setProperty("--cp", (live.comp || ORBEM).color);
  el.hidden = false; animateIn(el, "rise-in");
  $(".lv-heard", el).textContent = ""; $(".lv-said", el).textContent = "";
  setPhase("starting");
  say("Hi.", live.comp).catch(() => {});   // loads the voice while the microphone opens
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
  invoke("voice_rest").catch(() => {});
}

// voice activity: an adaptive noise floor; speech = loud enough for a while, ends after ~0.6 s of quiet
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
  if (live.silent > 10 || live.speech.length > 16000 * 30 / 1024) {        // ~0.6 s of quiet, or 30 s max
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
  const item = { text: t, audio: say(t, live.comp).catch(() => null) };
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
    src.buffer = buf;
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
  }
  live.raf = requestAnimationFrame(liveFrame);
}
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && live.on) stopLive(); });
