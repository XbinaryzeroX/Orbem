// The machine voice: a deep Piper voice, lowered and made metallic with Web Audio. It is Orbem's own effect, not a copy of an actor.
const MACHINE = { speaker: 738, speed: 0.74 };
/** Plays `buf` through the effect into `ctx.destination`. Returns the source (call start on it; `onended` tells when it is over). */
function machineVoice(ctx, buf) {
  const src = ctx.createBufferSource(); src.buffer = buf; src.playbackRate.value = 0.87;
  const gain = (v) => { const g = ctx.createGain(); g.gain.value = v; return g; };
  const filter = (type, f, db, q = 1) => { const b = ctx.createBiquadFilter(); b.type = type; b.frequency.value = f; b.gain.value = db; b.Q.value = q; return b; };
  // a slight tremble, like a voice made by a machine
  const ring = gain(0.86), osc = ctx.createOscillator(), depth = gain(0.14);
  osc.frequency.value = 52; osc.connect(depth).connect(ring.gain); osc.start();
  const mix = gain(0.8);
  src.connect(ring); ring.connect(mix);
  // close copies of itself give the metal; the feedback lets it resonate
  for (const [t, v, fb] of [[0.0068, 0.42, 0.38], [0.0131, 0.3, 0.24], [0.027, 0.2, 0]]) {
    const d = ctx.createDelay(0.1); d.delayTime.value = t;
    const out = gain(v); ring.connect(d); d.connect(out).connect(mix);
    if (fb) { const f = gain(fb); d.connect(f).connect(d); }
  }
  // a small steel room
  const n = Math.round(ctx.sampleRate * 0.55), room = ctx.createBuffer(2, n, ctx.sampleRate);
  for (let c = 0; c < 2; c++) { const x = room.getChannelData(c); for (let i = 0; i < n; i++) x[i] = (Math.random() * 2 - 1) * Math.exp(-i / (ctx.sampleRate * 0.09)); }
  const conv = ctx.createConvolver(), wet = gain(0.2); conv.buffer = room;
  const low = filter("lowshelf", 170, 6), clear = filter("peaking", 2600, 5, 0.8), top = filter("lowpass", 7800, 0), end = ctx.createDynamicsCompressor(), out = gain(0.9);
  mix.connect(low); low.connect(clear); clear.connect(top); top.connect(end); top.connect(conv); conv.connect(wet).connect(end); end.connect(out).connect(ctx.destination);
  return src;
}

/** The microphone chosen in Settings, or the one Windows prefers when none is chosen or it is unplugged. */
async function openMic(id) {
  const audio = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
  if (id) try { return await navigator.mediaDevices.getUserMedia({ audio: { ...audio, deviceId: { exact: id } } }); } catch (e) { if (e.name === "NotAllowedError") throw e; }
  return navigator.mediaDevices.getUserMedia({ audio });
}
