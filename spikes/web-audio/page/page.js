// The page: a small playground, and the tests that write the report. All sound
// is made in sound.js, all files are disk.js's. Nothing is sent anywhere.

const query = new URLSearchParams(location.search);
// Each build has its own address, so a phone never mixes old files with new.
const VERSION = new URL(import.meta.url).search;
const RATE = Number(query.get("rate")) || 48000;
const SHARED = query.get("way") === "shared";
const NAMES = ["Kick", "Snare", "Clap", "Hats", "Open hat", "Toms", "Ride", "Bass", "Sub", "Keys left", "Keys right", "Pad", "Strings", "Arp", "Lead", "Bells"];
const $ = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const say = (text) => { $("now").textContent = text; };
const clean = (e) => `${e.name}: ${e.message}`;

// ------------------------------------------------------------------ report

const lines = new Map();
const events = [];
const t0 = Date.now();
function note(key, value) { lines.set(key, value); show(); }
function event(what) {
  const s = Math.round((Date.now() - t0) / 1000);
  events.push(`${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")} ${what}`);
  if (events.length > 200) events.splice(100, 1);
  show();
}
let due = false;
function show() {
  if (due) return;
  due = true;
  setTimeout(() => {
    due = false;
    $("report").value = ["Backline sound test, 5", ...[...lines].map(([k, v]) => `${k}: ${v}`), "", "What happened:", ...events].join("\n");
  }, 100);
}

// ------------------------------------------------------------------ worker

let worker, asked = 0, bytes, others;
const waiting = new Map();
function ask(job, more = {}, move = []) {
  return new Promise((ok, no) => {
    waiting.set(++asked, { ok, no });
    worker.postMessage({ id: asked, job, ...more }, move);
  });
}
async function open() {
  if (worker) return;
  worker = new Worker(`disk.js${VERSION}`);
  worker.onerror = (e) => event(`worker failed: ${e.message}`);
  worker.onmessage = ({ data }) => {
    if (data.made) say(`Making the song: ${data.made} of 16`);
    if (data.filled) say(`Written: ${data.filled} MB`);
    const w = waiting.get(data.id);
    if (!w) return;
    waiting.delete(data.id);
    if (data.error) w.no(new Error(data.error)); else w.ok(data.ok);
  };
  const [simd, plain] = await Promise.all(["engine.wasm", "engine-plain.wasm"].map(async (f) => (await fetch(f + VERSION)).arrayBuffer()));
  bytes = WebAssembly.validate(simd) ? simd : plain; // an older browser gets the plain one
  others = plain;
  const o = await ask("open", { bytes, rate: RATE });
  note("Files", o.files ? "private file store works" : `no file store (${o.why}); the song stays in memory. A private tab has none: try an ordinary one`);
  if (o.visits) note("Here before", o.visits.length ? o.visits.map((d) => new Date(d).toISOString().slice(0, 16)).join(", ") : "no, first visit");
  if (o.rescued) note("A take that was cut short", `${o.rescued.toFixed(1)} s of it were still there`);
}

// ------------------------------------------------------------------- sound

let ctx, node, last = {}, playing = false, made = false, lock = null, starting = null;

// What an iPhone lets a page do: "playback" is heard with the silent switch on
// and when the page is left, but refuses the microphone.
function session(records) {
  try { if (navigator.audioSession) navigator.audioSession.type = records ? "play-and-record" : "playback"; } catch { /* older */ }
}

async function connect(hint = "interactive") {
  if (ctx) await ctx.close().catch(() => {});
  session(!!mic);
  ctx = new AudioContext({ latencyHint: hint, sampleRate: RATE });
  const mine = ctx;
  mine.onstatechange = () => { if (mine === ctx) event(`sound is ${mine.state}`); };
  mine.onerror = () => { event("the browser lost the sound device"); if (mine === ctx) say("The browser lost the sound device. Tap Stop, then Play; if that doesn't help, reload the page."); };
  await Promise.race([mine.resume(), sleep(1500)]);
  await mine.audioWorklet.addModule(`sound.js${VERSION}`);
  const shared = SHARED ? new SharedArrayBuffer(128 + 16 * 8 * (1 << 18)) : undefined;
  node = new AudioWorkletNode(mine, "sound", { numberOfInputs: 1, outputChannelCount: [2], processorOptions: { bytes, shared } });
  node.onprocessorerror = () => event("the audio thread failed");
  node.port.onmessage = ({ data }) => heard(data);
  node.connect(mine.destination);
  const { port1, port2 } = new MessageChannel();
  await ask("feed", { port: port2, shared }, [port2]);
  node.port.postMessage({ disk: port1 }, [port1]);
  faders.forEach((f, t) => node.port.postMessage({ gain: [t, f.gain], mute: [t, f.muted ? 1 : 0] }));
  if (mic) { micNode = mine.createMediaStreamSource(mic); micNode.connect(node); }
  await sleep(300);
  const buffer = mine.baseLatency * 1000;
  node.port.postMessage({ allow: Math.max(2 * buffer, buffer + 8), clear: 1 });
}

const once = {};
const reply = (key) => new Promise((r) => { once[key] = r; });
function heard(m) {
  if (m.at !== undefined) { last = m; meters(m.peaks); }
  if (m.spilled !== undefined) event(`track ${m.spilled + 1} got more than it had room for`);
  if (m.grew) event("the engine's memory grew while playing");
  for (const k of ["heard", "took"]) if (m[k] !== undefined && once[k]) { once[k](m[k]); once[k] = null; }
}

// The browser's own count of what it dropped, where it keeps one.
function dropped() {
  const s = ctx.playbackStats ?? ctx.playoutStats;
  if (!s) return null;
  return { events: s.underrunEvents ?? s.fallbackFramesEvents ?? 0, ms: s.underrunDuration !== undefined ? s.underrunDuration * 1000 : s.fallbackFramesDuration ?? 0 };
}
// Late against the browser's own buffer, so not where it doesn't tell its size.
const late = () => (ctx.baseLatency ? `${last.late ?? 0} late blocks` : "late blocks not known here");
const load = (m) => (100 * m.busy) / ((m.blocks * 128000) / RATE);
function numbers() {
  const d = dropped();
  return `${last.gaps ?? 0} gaps (${(last.lost ?? 0).toFixed(0)} ms lost), ${late()}, longest pause ${(last.longest ?? 0).toFixed(0)} ms, `
    + `waited for storage ${last.starved ?? 0}, load ${load(last).toFixed(1)}%${last.fine ? "" : " (rough clock)"}`
    + (d ? `, browser counted ${d.events} (${d.ms.toFixed(0)} ms)` : "");
}
const latency = () => `buffer ${(ctx.baseLatency * 1000).toFixed(1)} ms, out ${((ctx.outputLatency ?? 0) * 1000).toFixed(1)} ms`;

async function prepare() {
  // Inside the tap, or a phone won't make sound at all.
  const probe = new AudioContext();
  const own = probe.sampleRate;
  probe.resume();
  say("Starting…");
  await open();
  note("Device rate", `${own} Hz; the song is ${RATE} Hz`);
  note("Way", SHARED ? `shared memory (${self.crossOriginIsolated ? "allowed" : "NOT allowed"})` : "messages");
  const m = await ask("make");
  made = true;
  note("Song", `made in ${(m.ms / 1000).toFixed(1)} s, ${m.kept} of 16 tracks still here from before, ${m.memory} in memory${m.refused ? `; storage said ${m.refused}` : ""}`);
  const b = await ask("bench", { others });
  note("Speed", `a second of the song takes ${b.simd.toFixed(1)} ms (${b.plain.toFixed(1)} without SIMD, ${b.tiny.toFixed(1)} when nearly silent)`);
  await connect();
  probe.close();
}
function ready() {
  return (starting ??= prepare().catch((e) => {
    starting = null;
    say(`That didn't work: ${clean(e)}`);
    event(clean(e));
    throw e;
  }));
}

async function wake() {
  if (!$("awake").checked || lock || !navigator.wakeLock) return;
  try {
    lock = await navigator.wakeLock.request("screen");
    lock.onrelease = () => { lock = null; event("the screen may sleep"); };
  } catch (e) { event(`the screen can't be kept on: ${clean(e)}`); }
}
let rest;
async function awaken() {
  clearTimeout(rest);
  if (ctx.state === "running") return;
  await Promise.race([ctx.resume(), sleep(1000)]);
  node.port.postMessage({ restart: 1 });
}
// Stopped means no work: the audio thread sleeps too.
function idle() {
  clearTimeout(rest);
  rest = setTimeout(() => {
    if (playing || busy || !ctx) return;
    node.port.postMessage({ rest: 1 });
    rest = setTimeout(() => ctx?.suspend(), 100); // once it has heard that
  }, 5000);
}
async function play(on) {
  await ready();
  if (on) await awaken();
  playing = on;
  node.port.postMessage({ play: on });
  $("play").textContent = on ? "Stop" : "Play";
  $("play").setAttribute("aria-pressed", on);
  if (on) wake(); else { lock?.release(); idle(); }
}

// -------------------------------------------------------------- playground

const faders = NAMES.map(() => ({ gain: 0.7, muted: false }));
const bars = NAMES.map((name, t) => {
  const make = (tag, props = {}, aria = {}) => {
    const e = Object.assign(document.createElement(tag), props);
    for (const [k, v] of Object.entries(aria)) e.setAttribute(`aria-${k}`, v);
    return e;
  };
  const f = faders[t];
  const mute = make("button", { textContent: "M" }, { label: `Mute ${name}`, pressed: false });
  mute.onclick = () => {
    f.muted = !f.muted;
    mute.setAttribute("aria-pressed", f.muted);
    node?.port.postMessage({ mute: [t, f.muted ? 1 : 0] });
  };
  const fader = make("input", { type: "range", min: 0, max: 1.4, step: 0.01, value: f.gain }, { label: `${name} level` });
  fader.oninput = () => { f.gain = Number(fader.value); node?.port.postMessage({ gain: [t, f.gain] }); };
  const row = make("div", { className: "track" }), box = make("div"), bar = make("i");
  box.append(fader, bar);
  row.append(make("span", { textContent: name }), mute, box);
  $("tracks").append(row);
  return bar;
});
function meters(peaks) {
  if (!document.hidden) peaks.forEach((p, t) => { bars[t].style.transform = `scaleX(${Math.min(1, p).toFixed(3)})`; });
}

function pad(into, name, player, pitch) {
  const b = Object.assign(document.createElement("button"), { textContent: name });
  const send = async (velocity) => {
    if (!node) { if (velocity) await ready().catch(() => {}); return; }
    if (velocity) await awaken();
    node.port.postMessage({ note: [player, pitch, velocity] });
    if (!velocity && !playing) idle();
  };
  b.onpointerdown = (e) => { b.setPointerCapture(e.pointerId); send(100); };
  b.onpointerup = b.onpointercancel = () => send(0);
  b.onclick = (e) => { if (e.detail === 0) { send(100); setTimeout(() => send(0), 200); } }; // by keyboard
  b.oncontextmenu = (e) => e.preventDefault();
  $(into).append(b);
}
for (const [n, p] of [["A", 57], ["B", 59], ["C", 60], ["D", 62], ["E", 64], ["F", 65], ["G", 67], ["A", 69]]) pad("keys", n, 0, p);
for (const [n, p] of [["Kick", 36], ["Snare", 38], ["Clap", 39], ["Hat", 42], ["Open", 46], ["Low tom", 41], ["High tom", 48], ["Crash", 49]]) pad("drums", n, 1, p);

$("play").onclick = async () => {
  if (taking) return $("take").click(); // Stop stops everything, a take first
  try {
    const first = !made;
    await play(!playing);
    if (!first) return;
    await sleep(6000);
    note("First answer", `${numbers()}; ${latency()}`);
    say(last.gaps || last.starved ? "It had trouble keeping up. Try the tests below." : "It keeps up so far. Play with it, or try the tests below.");
  } catch { /* said already */ }
};

// ------------------------------------------------------------------- tests

let busy = false, taking = 0, gone = [];
/** How loud a take is while the page was away, beside the rest of it. */
function loudness(sound) {
  const sum = [0, 0], count = [0, 0];
  for (let i = 0; i < sound.length; i++) {
    const ms = (i / RATE) * 1000;
    // Half a second off each end: the clocks differ a little.
    const away = gone.some(([a, b]) => ms > a + 500 && ms < b - 500), near = gone.some(([a, b]) => ms > a - 500 && ms < b + 500);
    if (near && !away) continue;
    const k = away ? 1 : 0;
    sum[k] += sound[i] * sound[i];
    count[k]++;
  }
  const db = (k) => (count[k] ? `${(10 * Math.log10(sum[k] / count[k] + 1e-12)).toFixed(0)} dB over ${(count[k] / RATE).toFixed(1)} s` : "nothing to tell");
  return `loudness while away ${db(1)}, otherwise ${db(0)}`;
}
/** One test at a time; whatever goes wrong is said, and the page goes on. */
function test(id, run) {
  $(id).onclick = async () => {
    if (busy && !(id === "take" && taking)) return say("One test at a time: another is still running.");
    busy = true;
    try { await run(); } catch (e) { say(`That didn't work: ${clean(e)}`); note($(id).textContent, `failed, ${clean(e)}`); }
    busy = !!taking;
  };
}

/** An iPhone starts a new sound only inside a tap: wait for one, anywhere. */
async function tapped() {
  const before = $("now").textContent;
  say("Your phone wants a tap for each step: tap anywhere to go on.");
  await new Promise((go) => document.addEventListener("click", () => { ctx.resume().then(go); }, { once: true, capture: true }));
  say(before);
}
async function buffers() {
  await play(false);
  const found = [];
  for (const hint of [0, 0.01, 0.02, 0.04, 0.08, "playback"]) {
    say(`Trying a buffer of ${hint === 0 ? "as little as possible" : hint === "playback" ? "as much as it likes" : `${hint * 1000} ms`}`);
    await connect(hint);
    if (ctx.state !== "running") await tapped();
    await play(true);
    node.port.postMessage({ clear: 1 });
    const before = dropped();
    await sleep(8000);
    const after = dropped();
    found.push(`${hint}: ${latency()}, ${last.gaps} gaps, ${late()}, longest ${last.longest.toFixed(0)} ms, load ${load(last).toFixed(1)}%${after ? `, browser ${after.events - before.events}` : ""}`);
    note("Buffers", `\n  ${found.join("\n  ")}`);
    await play(false);
  }
  await connect();
  say("Done: see Buffers in the report.");
}
test("buffers", buffers);

async function long(minutes) {
  await play(true);
  node.port.postMessage({ clear: 1 });
  await sleep(300);
  const from = Date.now(), at = last.at, before = dropped();
  event(`${minutes} minutes begin`);
  let seen = 0;
  while (Date.now() - from < minutes * 60000 && playing) {
    await sleep(1000);
    if (last.gaps > seen) { seen = last.gaps; event(`dropout ${seen}: ${last.lost.toFixed(0)} ms lost so far${document.hidden ? ", page hidden" : ""}`); }
    const s = (Date.now() - from) / 1000;
    say(`${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")} of ${minutes}:00, ${seen} dropouts`);
    const r = await ask("reads"), after = dropped();
    note(`${minutes} minutes`, `${(s / 60).toFixed(2)} min; song moved ${((last.at - at) / RATE / 60).toFixed(2)} min; ${numbers()}`
      + (after ? `, ${after.events - before.events} of them in this run` : "")
      + `; ${latency()}; storage read ${(r.bytes / 1048576).toFixed(0)} MB, ${((100 * r.ms) / (s * 1000)).toFixed(1)}% of the time, slowest ${r.worst.toFixed(1)} ms`
      + (performance.memory ? `; page memory ${(performance.memory.usedJSHeapSize / 1048576).toFixed(0)} MB` : ""));
  }
  await play(false);
  event(`${minutes} minutes end`);
  say("Done: see the report.");
}
test("ten", () => long(10));

let mic = null, micNode = null;
async function listen() {
  await ready();
  if (mic?.active) return;
  if (!navigator.mediaDevices?.getUserMedia) throw new Error("no microphone here (the page has to come over HTTPS)");
  session(true); // before asking
  try { mic = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false } }); }
  catch (e) { session(false); throw e; }
  const [t] = mic.getAudioTracks();
  t.onmute = () => event("the microphone went quiet");
  t.onunmute = () => event("the microphone is back");
  t.onended = () => { event("the microphone ended"); mic = micNode = null; };
  const s = t.getSettings();
  note("Microphone", `${s.sampleRate ?? "?"} Hz, delay ${s.latency !== undefined ? `${(s.latency * 1000).toFixed(1)} ms` : "not said"}, echo cancelling ${s.echoCancellation}, noise ${s.noiseSuppression}, gain ${s.autoGainControl}`);
  await connect();
}
function hush() {
  mic?.getTracks().forEach((t) => { t.onended = null; t.stop(); });
  micNode?.disconnect();
  mic = micNode = null;
  session(false);
}

let trips = 0;
test("trip", async () => {
  await play(false);
  await listen();
  await awaken();
  const found = [];
  for (let i = 0; i < 5; i++) {
    say(`Chirp ${i + 1} of 5`);
    const h = reply("heard");
    node.port.postMessage({ ping: 1 });
    const { at } = await ask("find", { heard: await h });
    if (at >= 0) found.push((at / RATE) * 1000);
    await sleep(150 + i * 37);
  }
  found.sort((a, b) => a - b);
  note(`Round trip ${++trips}`, found.length
    ? `${found[found.length >> 1].toFixed(1)} ms (${found.length} of 5 heard, ${found[0].toFixed(1)} to ${found.at(-1).toFixed(1)}); ${latency()}`
    : `the microphone didn't hear it; ${latency()}`);
  say("Done: see Round trip in the report.");
  hush();
  idle();
});

test("take", async () => {
  if (!taking) {
    await listen();
    await ask("take", { on: true });
    await play(true);
    node.port.postMessage({ clear: 1, take: true });
    taking = Date.now();
    gone = [];
    $("take").textContent = "Stop recording";
    event("a take begins");
    say("Recording. Tap Stop recording when you're done.");
    return;
  }
  const s = (Date.now() - taking) / 1000;
  taking = 0;
  $("take").textContent = "Record";
  const took = reply("took");
  node.port.postMessage({ take: false });
  const frames = await Promise.race([took, sleep(3000).then(() => -1)]);
  await sleep(200);
  const { frames: kept, sound } = await ask("take", { on: false });
  await play(false);
  let quiet = 0;
  for (const v of sound ?? []) if (v === 0) quiet++;
  note("Take", `${s.toFixed(1)} s by the clock, ${(frames / RATE).toFixed(1)} s heard, ${(kept / RATE).toFixed(1)} s kept, ${((100 * quiet) / Math.max(1, kept)).toFixed(0)}% exact silence, ${last.noMic ?? 0} blocks with no microphone, ${last.gaps ?? 0} gaps; ${loudness(sound ?? [])}`);
  event("the take ends");
  hush();
  if (!kept) return say("Nothing was recorded: see Take in the report.");
  await awaken();
  const b = ctx.createBuffer(1, kept, RATE);
  b.copyToChannel(sound, 0);
  const p = ctx.createBufferSource();
  p.buffer = b;
  p.connect(ctx.destination);
  p.onended = idle;
  clearTimeout(rest);
  p.start();
  say("This is your take. It's gone when you leave the page.");
});

test("midi", async () => {
  if (!navigator.requestMIDIAccess) { note("MIDI", "this browser has none"); return say("This browser has no MIDI."); }
  await ready();
  const midi = await navigator.requestMIDIAccess();
  const wire = () => {
    for (const i of midi.inputs.values()) i.onmidimessage = ({ data: [kind, pitch, velocity], timeStamp }) => {
      if ((kind & 0xe0) !== 0x80) return;
      awaken().then(() => node.port.postMessage({ note: [0, pitch, (kind & 0x10) ? velocity : 0] }));
      note("MIDI delay to the page", `${(performance.now() - timeStamp).toFixed(1)} ms, the last note`);
    };
    note("MIDI", `works, ${midi.inputs.size} keyboards or controllers`);
  };
  midi.onstatechange = wire;
  wire();
  say(midi.inputs.size ? "Play something: it goes to the keys." : "MIDI works here, but nothing is plugged in.");
});

async function room() {
  try {
    const e = await navigator.storage.estimate();
    note("Room", `${(e.usage / 1048576).toFixed(0)} MB used of ${(e.quota / 1073741824).toFixed(1)} GB; lasting: ${(await navigator.storage.persisted()) ? "yes" : "no"}`);
  } catch { note("Room", "this browser doesn't say"); }
}
async function fill(mb) {
  await play(false);
  const f = await ask("fill", { mb });
  note("Storage", f.wrote ? `wrote ${(f.wrote / 1048576).toFixed(0)} MB at ${f.writeMBs.toFixed(0)} MB/s, read at ${f.readMBs.toFixed(0)} MB/s, slowest piece ${f.worst.toFixed(1)} ms${f.why ? `; ${f.why}` : ""} (16 tracks need 6 MB/s)` : `none: ${f.why}`);
  await room();
  say("Done: see Storage in the report.");
}
test("fill", () => fill(1024));
test("lasting", async () => {
  const ok = await navigator.storage?.persist?.();
  note("Asked for lasting storage", ok === undefined ? "can't be asked" : ok ? "yes" : "refused");
  await room();
  say(ok ? "This browser will keep it." : "This browser didn't promise to keep it.");
});
const plainAgain = async () => { for (const r of (await navigator.serviceWorker?.getRegistrations?.()) ?? []) await r.unregister(); };
test("forget", async () => {
  if (made) await play(false);
  await open();
  await ask("forget");
  await plainAgain();
  await ctx?.close();
  worker.terminate();
  ctx = node = worker = starting = null;
  made = false;
  say("Everything this page kept is gone.");
});
test("way", async () => {
  if (SHARED) { await plainAgain(); location.search = ""; return; }
  if (!navigator.serviceWorker) throw new Error("this browser can't here");
  await navigator.serviceWorker.register("sw.js");
  await navigator.serviceWorker.ready;
  location.search = "?way=shared";
});
if (SHARED) $("way").textContent = "Back to messages";

$("copy").onclick = async () => {
  try {
    await navigator.clipboard.writeText($("report").value);
    $("copy").textContent = "Copied";
    setTimeout(() => { $("copy").textContent = "Copy the report"; }, 1500);
  } catch { $("report").focus(); $("report").select(); }
};

// ---------------------------------------------------------- what may happen

let away = null;
document.addEventListener("visibilitychange", () => {
  if (document.hidden) { away = { wall: Date.now(), sound: ctx?.currentTime ?? 0 }; event("page hidden"); return; }
  if (!away) return;
  const wall = (Date.now() - away.wall) / 1000, sound = (ctx?.currentTime ?? 0) - away.sound;
  event(`page back after ${wall.toFixed(1)} s${playing ? `; sound went on for ${sound.toFixed(1)} s of them` : ""}${ctx ? `, sound is ${ctx.state}` : ""}`);
  if (taking) gone.push([away.wall - taking, Date.now() - taking]);
  if (!playing) return;
  wake();
  if (ctx.state !== "running") say("The sound was stopped while you were away. Tap Stop, then Play.");
});
navigator.mediaDevices?.addEventListener?.("devicechange", () => event(`headphones, speakers or microphones changed${ctx ? `; ${latency()}` : ""}`));
addEventListener("pagehide", () => event("page left"));
addEventListener("error", (e) => event(`error: ${e.message}`));
addEventListener("unhandledrejection", (e) => event(`error: ${e.reason?.message ?? e.reason}`));

(async () => {
  try {
    const t = await (await fetch("tokens.json")).json();
    const s = document.documentElement.style;
    for (const [k, v] of Object.entries(t.color)) s.setProperty(`--${k}`, v);
    t.type.sizes.forEach((v, i) => s.setProperty(`--size-${i}`, `${v}px`));
    t.space.forEach((v, i) => s.setProperty(`--space-${i}`, `${v}px`));
    s.setProperty("--radius-control", `${t.radius.control}px`);
  } catch { /* the stylesheet's own */ }
})();
const can = {
  worklet: "AudioWorkletNode" in self, "file store": !!navigator.storage?.getDirectory, MIDI: !!navigator.requestMIDIAccess,
  "keep the screen on": !!navigator.wakeLock, "audio session": !!navigator.audioSession,
  "own dropout count": "playbackStats" in AudioContext.prototype || "playoutStats" in AudioContext.prototype,
};
note("Browser", navigator.userAgent);
note("Machine", `${navigator.hardwareConcurrency ?? "?"} threads, memory ${navigator.deviceMemory ?? "not said"}, screen ${innerWidth}×${innerHeight}`);
note("Opened", matchMedia("(display-mode: standalone)").matches || navigator.standalone ? "from the home screen" : "in the browser");
note("Can", Object.entries(can).map(([k, v]) => `${k} ${v ? "yes" : "no"}`).join(", "));
room();

// For the check that drives this page from outside: test/drive.mjs.
self.spike = { play, long, buffers, fill, ready, dropped, connect, lines, events, stall: (ms) => node.port.postMessage({ stall: ms }), last: () => last };
