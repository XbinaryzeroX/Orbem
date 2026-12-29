// Listens for "Hey <name>". Sound is only looked at while someone speaks: the first seconds are turned into words on this PC
// (whisper.cpp), and unless they begin with the name, they are dropped.
const wake = (() => {
  const RATE = 16000, SIZE = 1024, HEAD = Math.round(2.4 * RATE / SIZE), LONGEST = Math.round(14 * RATE / SIZE);
  let on = null, starting = false;

  const distance = (a, b) => {
    let row = [...Array(b.length + 1).keys()];
    for (let i = 1; i <= a.length; i++) { let last = i - 1; row[0] = i; for (let j = 1; j <= b.length; j++) { const up = row[j]; row[j] = Math.min(up + 1, row[j - 1] + 1, last + (a[i - 1] !== b[j - 1])); last = up; } }
    return row[b.length];
  };
  /** What was said after "Hey <name>", or null when it wasn't said. Near misses count: "hey altron", "hey ultra on". */
  function after(said, name) {
    const raw = said.trim().split(/\s+/).filter(Boolean), low = raw.map((w) => w.toLowerCase().replace(/[^\p{L}\p{N}]/gu, ""));
    const want = name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, ""), slack = want.length >= 8 ? 2 : 1;
    const greets = (w) => ["hey", "hay", "hi", "ok", "okay", "yo", "hello", "hei", "aye"].includes(w);
    for (let i = 0; i < Math.min(3, low.length); i++) {
      if (!greets(low[i])) continue;
      // the name can come out as two or three words: take the closest
      const best = [1, 2, 3].filter((n) => i + n < low.length).map((n) => [distance(low.slice(i + 1, i + 1 + n).join(""), want), n]).sort((a, b) => a[0] - b[0])[0];
      if (best && best[0] <= slack) return raw.slice(i + 1 + best[1]).join(" ").replace(/^[\s,.!?-]+/, "");
    }
    // run together, as in "Hail Tron" or "Heotron": it starts like "hey", ends like the name, and is close to both together
    const both = "hey" + want, tail = want.slice(-4);
    for (const n of want.length >= 5 ? [1, 2, 3] : []) {
      const got = low.slice(0, n).join("");
      if (n <= low.length && /^(h|a|e)/.test(got) && got.endsWith(tail) && Math.abs(got.length - both.length) <= 2 && distance(got, both) <= 3) return raw.slice(n).join(" ").replace(/^[\s,.!?-]+/, "");
    }
    // "The Ultron": the greeting was lost, but the name is exact
    if (low.length > 1 && ["the", "be", "he", "a"].includes(low[0]) && low[1] === want) return raw.slice(2).join(" ");
    // without "hey" only the exact name, at the very start, followed by something
    return low[0] === want && low.length > 1 ? raw.slice(1).join(" ") : null;
  }

  /** What was asked, once it is known that the name came first: also when the name itself was written down wrong ("A tron, open…"). */
  function cut(said, name) {
    const known = after(said, name);
    if (known !== null) return known;
    const raw = said.trim().split(/\s+/).filter(Boolean), clean = (w) => w.toLowerCase().replace(/[^\p{L}\p{N}]/gu, ""), want = clean(name);
    for (let i = 0; i < Math.min(3, raw.length); i++) {
      const w = clean(raw[i]);
      if (distance(w, want) <= 3 && w.slice(-3) === want.slice(-3)) return raw.slice(i + 1).join(" ");
    }
    return raw.slice(/^(hey|hay|hi|ok|okay|a|he|hello)$/.test(clean(raw[0] || "")) ? 1 : 0).join(" ");
  }

  async function start(name, heard, tell, mic = "") {
    if (on && !on.dead && on.mic === mic) { if (on.name !== name) { on.name = name; tell(`Listening for “Hey ${name}”`); } return; }
    stop();
    if (starting) return;
    starting = true;
    let stream;
    try { stream = await openMic(mic); }
    catch (e) { starting = false; return tell(`Can't use the microphone: ${(e && e.message) || e}`); }
    starting = false;
    const ctx = new AudioContext({ sampleRate: RATE }), src = ctx.createMediaStreamSource(stream), node = ctx.createScriptProcessor(SIZE, 1, 1);
    const me = (on = { name, mic, stream, ctx, node, floor: 0.008, pre: [], parts: null, loud: 0, quiet: 0, state: "", checking: false });
    // after the microphone was unplugged: try again every few seconds
    stream.getAudioTracks()[0].onended = () => { me.dead = true; if (on === me) { tell("The microphone went away. Trying again…"); setTimeout(() => on === me && start(me.name, heard, tell, mic), 5000); } };
    // the name is a hint for the small model, used when the good one isn't there
    const words = async (parts, all) => { try { return (await invoke("transcribe", wav(parts), !all && /^[\x20-\x7e]+$/.test(me.name) ? { headers: { hint: me.name } } : {})).trim(); } catch { return ""; } };
    // state: "" nobody speaks · head: first seconds · mine: the name was heard, record to the end · skip: not for us, wait for quiet
    const check = async () => {
      me.checking = true;
      const said = await words(me.parts.slice());
      me.checking = false;
      if (on !== me) return;
      if (after(said, me.name) === null) { me.state = me.over ? "" : "skip"; me.parts = null; return; }
      me.state = "mine";
      if (me.over) finish(said);
    };
    const finish = async (said) => {
      const parts = me.parts; me.state = ""; me.parts = null;
      const rest = cut(said ?? await words(parts, true), me.name);
      if (on === me) heard(rest);
    };
    node.onaudioprocess = ({ inputBuffer }) => {
      if (on !== me) return;
      const b = new Float32Array(inputBuffer.getChannelData(0));
      let sum = 0; for (const x of b) sum += x * x;
      const level = Math.sqrt(sum / b.length), loud = level > Math.max(0.01, me.floor * 3);
      if (!loud) me.floor = me.floor * 0.98 + level * 0.02;
      if (rec) { me.state = ""; me.parts = null; me.pre = []; return; }   // the bar's own recording has the floor
      if (!me.state) {
        me.pre.push(b); if (me.pre.length > 8) me.pre.shift();
        me.loud = loud ? me.loud + 1 : 0;
        if (me.loud >= 2) { me.state = "head"; me.parts = me.pre; me.pre = []; me.quiet = 0; me.over = false; me.asked = false; }
        return;
      }
      me.quiet = loud ? 0 : me.quiet + 1;
      if (me.state === "skip") { if (me.quiet > 10) { me.state = ""; me.loud = 0; } return; }
      if (!me.over) me.parts.push(b);
      const end = me.quiet > 9 || me.parts.length > LONGEST;                 // about 0.6 s of quiet
      if (end) me.over = true;
      if (me.state === "head" && !me.asked && (end || me.parts.length >= HEAD)) { me.asked = true; check(); }
      else if (me.state === "mine" && end) finish();
    };
    src.connect(node); node.connect(ctx.destination);
    tell(`Listening for “Hey ${name}”`);
  }
  function stop() {
    if (!on) return;
    const o = on; on = null;
    o.node.disconnect(); o.stream.getTracks().forEach((t) => { t.onended = null; t.stop(); }); o.ctx.close().catch(() => {});
  }
  return { start, stop, after, cut };
})();
