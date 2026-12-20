// Backline web view. Every change goes through a command (ADR-0004), the
// same ones the desktop app and the `backline` CLI run, so what works here
// works there. The song is kept in this browser's storage.

import { Core } from "./core.js";

const $ = (id) => document.getElementById(id);
const STORE = "backline.song.v1";
const PREFS = "backline.prefs.v1";

let core, song;
const prefs = { streamSafe: false, actions: false, view: "use", ...JSON.parse(localStorage.getItem(PREFS) || "{}") };
const history = [];
let historyAt = 0;

// ---------------------------------------------------------------- start

async function start() {
  await applyTokens();
  try {
    core = await Core.load();
  } catch (e) {
    return fatal(`The Backline core didn't load: ${e.message}. ` +
      `Serve this folder over http (it can't run from a file:// path).`);
  }
  core.setStreamSafe(prefs.streamSafe);
  const saved = localStorage.getItem(STORE);
  const opened = saved ? core.openSaved(fromBase64(saved)) : core.openDemo();
  if (!opened.ok) core.openDemo(); // a damaged save shouldn't lock you out
  wire();
  setView(prefs.view);
  refresh();
}

/** CSS variables from design/tokens.json, so the page never holds literal design values. */
async function applyTokens() {
  try {
    const t = await (await fetch("tokens.json")).json();
    const root = document.documentElement.style;
    for (const [k, v] of Object.entries(t.color)) root.setProperty(`--${k}`, v);
    t.type.sizes.forEach((v, i) => root.setProperty(`--size-${i}`, `${v}px`));
    t.space.forEach((v, i) => root.setProperty(`--space-${i}`, `${v}px`));
    root.setProperty("--radius-control", `${t.radius.control}px`);
    root.setProperty("--radius-tile", t.radius.tile.map((r) => `${r}px`).join(" "));
  } catch { /* the stylesheet has fallbacks */ }
}

// ---------------------------------------------------------------- commands

/** Run a command line; returns {ok, text}. `keys` is the shortcut, for the overlay. */
function run(line, keys = "") {
  const r = core.run(line);
  if (r.ok) {
    showAction(line, keys);
    persist();
    refresh();
  }
  return r;
}

const q = (s) => /^[\w.\-+@]+$/.test(s) ? s : `"${s.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"`;

function persist() {
  const bytes = core.save();
  if (bytes) localStorage.setItem(STORE, toBase64(bytes));
}

// ---------------------------------------------------------------- drawing

function refresh() {
  song = core.view();
  $("title").textContent = song.title;
  $("info").textContent = `${Math.round(song.tempo_bpm)} BPM · ${song.sample_rate} Hz · ${song.nodes.filter((n) => n.kind !== "stack").length} tracks`;
  $("badge").hidden = !song.stream_safe;
  $("menu-stream").setAttribute("aria-pressed", song.stream_safe);
  $("menu-actions").setAttribute("aria-pressed", prefs.actions);
  drawRows();
  drawVersions();
  $("log").textContent = core.log();
  if (prefs.view === "dev") drawDev();
  if (prefs.view === "mixer") drawMixer();
}

function drawRows() {
  const rows = $("rows");
  rows.replaceChildren(...song.nodes.map((n) => {
    const li = el("li", { className: `row ${n.kind}`, style: `--depth:${n.depth}` });
    li.append(
      el("span", { className: "name", textContent: n.name, title: n.path }),
      toggle("M", "mute", n.mute, () => run(`mute ${q(n.path)} ${n.mute ? "off" : "on"}`)),
      toggle("S", "solo", n.solo, () => run(`solo ${q(n.path)} ${n.solo ? "off" : "on"}`)),
      fader(n),
      el("output", { className: "db", textContent: fmtDb(n.fader_db) }),
      lane(n),
    );
    return li;
  }));
}

function toggle(label, kind, on, onclick) {
  const b = el("button", { className: `toggle ${kind}`, textContent: label, onclick });
  b.setAttribute("aria-pressed", on);
  return b;
}

function fader(n) {
  const r = el("input", { type: "range", min: -60, max: 12, step: 0.5, value: Math.max(-60, n.fader_db), className: "fader" });
  r.setAttribute("aria-label", `${n.name} fader`);
  // One command (one undo step) when the drag ends, not one per pixel.
  r.onchange = () => run(`fader.set ${q(n.path)} ${r.value <= -60 ? "-inf" : r.value}`);
  const fill = () => r.style.setProperty("--fill", `${((+r.value + 60) / 72) * 100}%`);
  fill();
  r.oninput = () => { fill(); r.nextSibling.textContent = fmtDb(+r.value); };
  return r;
}

function lane(n) {
  const l = el("div", { className: "lane" });
  const secondsWide = 120;
  for (const { start, length: len } of n.clips) {
    const s = start / song.sample_rate, d = len / song.sample_rate;
    l.append(el("span", { className: "clip", style: `left:${(s / secondsWide) * 100}%;width:${Math.max(0.5, (d / secondsWide) * 100)}%` }));
  }
  return l;
}

function drawVersions() {
  $("versions").replaceChildren(...[...song.versions].reverse().map((v) => {
    const li = el("li");
    li.append(
      el("span", { textContent: v.name }),
      el("time", { textContent: new Date(v.created_ms).toLocaleString() }),
      el("button", { textContent: "Restore", onclick: () => answer(run(`version.restore ${q(v.id)}`)) }),
    );
    return li;
  }));
}

const fmtDb = (db) => (db <= -60 ? "−∞" : `${db > 0 ? "+" : ""}${db.toFixed(1)}`);

// ---------------------------------------------------------------- mixer

// Fader taper: dB at points along the travel (0 = bottom, 1 = top). Most of
// the travel goes to the range people mix in; below -60 is silence.
const TAPER = [[-Infinity, 0], [-60, 0.03], [-48, 0.08], [-36, 0.16], [-24, 0.28], [-18, 0.37],
  [-12, 0.48], [-6, 0.61], [0, 0.75], [6, 0.88], [12, 1]];
const SCALE_MARKS = [12, 6, 0, -6, -12, -18, -24, -36, -48, -60];

function dbToPos(db) {
  if (db <= -60) return db === -Infinity || db <= -144 ? 0 : 0.03 * Math.max(0, (db + 144) / 84);
  for (let i = 1; i < TAPER.length; i++) {
    const [d1, p1] = TAPER[i - 1], [d2, p2] = TAPER[i];
    if (db <= d2) return d1 === -Infinity ? p2 : p1 + ((db - d1) / (d2 - d1)) * (p2 - p1);
  }
  return 1;
}

function posToDb(p) {
  if (p <= 0.005) return -Infinity;
  for (let i = 1; i < TAPER.length; i++) {
    const [d1, p1] = TAPER[i - 1], [d2, p2] = TAPER[i];
    if (p <= p2) return d1 === -Infinity ? -60 - (1 - p / p2) * 84 : d1 + ((p - p1) / (p2 - p1)) * (d2 - d1);
  }
  return 12;
}

const roundDb = (db) => (db === -Infinity ? db : Math.round(db * 10) / 10);
const dbText = (db) => (db === -Infinity || db <= -144 ? "−∞" : `${db > 0 ? "+" : ""}${db.toFixed(1)}`);

function drawMixer() {
  const tracks = song.nodes;
  $("strips").replaceChildren(...tracks.map(strip));
}

function strip(n) {
  const s = el("div", { className: `ch ${n.kind}` });
  // The fader is drawn on a canvas (drawFader); the page keeps the parts that
  // need text, focus and screen readers.
  const fader = el("canvas", { className: "ch-fader", tabIndex: 0 });
  fader.setAttribute("role", "slider");
  fader.setAttribute("aria-label", `${n.name} level`);
  const readout = el("output", { className: "ch-db" });

  let db = n.fader_db <= -144 ? -Infinity : n.fader_db;
  let hot = false;
  const show = () => {
    drawFader(fader, dbToPos(db), hot);
    readout.textContent = dbText(db);
    fader.setAttribute("aria-valuenow", db === -Infinity ? -144 : db);
    fader.setAttribute("aria-valuetext", `${dbText(db)} dB`);
  };
  const commit = () => {
    if (roundDb(db) !== roundDb(n.fader_db <= -144 ? -Infinity : n.fader_db))
      run(`fader.set ${q(n.path)} ${db === -Infinity ? "-inf" : roundDb(db)}`);
  };
  const travel = () => fader.clientHeight - 2 * FADER.pad;
  const posAt = (y) => Math.min(1, Math.max(0, 1 - (y - fader.getBoundingClientRect().top - FADER.pad) / travel()));

  // Grab the cap and it follows your hand; click the rail and it jumps there.
  // Shift for fine moves. One command when you let go.
  fader.onpointerdown = (e) => {
    fader.setPointerCapture(e.pointerId);
    let p = dbToPos(db);
    const capY = fader.getBoundingClientRect().top + FADER.pad + (1 - p) * travel();
    if (Math.abs(e.clientY - capY) > FADER.capH / 2 + 2) { p = posAt(e.clientY); db = roundDb(posToDb(p)); }
    let lastY = e.clientY;
    hot = true; show();
    fader.onpointermove = (m) => {
      p = Math.min(1, Math.max(0, p + (lastY - m.clientY) / travel() * (m.shiftKey ? 0.1 : 1)));
      lastY = m.clientY;
      db = roundDb(posToDb(p)); show();
    };
    fader.onpointerup = () => { fader.onpointermove = fader.onpointerup = null; hot = false; show(); commit(); };
  };
  fader.ondblclick = () => { db = 0; show(); commit(); };
  fader.onkeydown = (e) => {
    const d = { ArrowUp: 0.5, ArrowDown: -0.5, PageUp: 3, PageDown: -3 }[e.key];
    if (d === undefined) return;
    e.preventDefault();
    db = roundDb(Math.min(12, Math.max(-60, (db === -Infinity ? -60 : db) + (e.shiftKey ? d / 5 : d))));
    show(); commit();
  };
  new ResizeObserver(show).observe(fader);

  const buttons = el("div", { className: "ch-buttons" });
  buttons.append(
    toggle("M", "mute", n.mute, () => run(`mute ${q(n.path)} ${n.mute ? "off" : "on"}`)),
    toggle("S", "solo", n.solo, () => run(`solo ${q(n.path)} ${n.solo ? "off" : "on"}`)),
  );
  s.append(buttons, fader, readout, el("div", { className: "ch-name", textContent: n.name, title: n.path }));
  return s;
}

// Fader geometry, in CSS pixels.
const FADER = { pad: 12, railX: 46, railW: 6, capW: 36, capH: 20 };
const cssVar = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** Draw one fader: scale, deep rail, mid-tone fill to the level, bright cap. */
function drawFader(canvas, p, hot) {
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (!w || !h) return;
  const dpr = window.devicePixelRatio || 1;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
  }
  const g = canvas.getContext("2d");
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, h);
  const { pad, railX, railW, capW, capH } = FADER;
  const top = pad, bottom = h - pad, travel = bottom - top;
  const yOf = (pos) => bottom - pos * travel;
  const c = { deep: cssVar("--accentDeep"), dim: cssVar("--accentDim"), mid: cssVar("--accent"), bright: cssVar("--accentBright"),
              muted: cssVar("--muted"), line: cssVar("--line"), bg: cssVar("--bg") };

  // Scale: ticks and dB labels; 0 dB gets a longer tick.
  g.font = "9px 'JetBrains Mono', monospace";
  g.textAlign = "right"; g.textBaseline = "middle";
  for (const m of [...SCALE_MARKS, -Infinity]) {
    const y = Math.round(yOf(dbToPos(m))) + 0.5;
    g.fillStyle = c.muted;
    g.fillText(m === -Infinity ? "−∞" : m > 0 ? `+${m}` : `${m}`, railX - 14, y);
    g.strokeStyle = m === 0 ? c.muted : c.line;
    g.beginPath(); g.moveTo(railX - (m === 0 ? 11 : 8), y); g.lineTo(railX - 3, y); g.stroke();
  }

  // Rail (deepest), then the fill up to the level (mid tone, brighter toward the cap).
  const r = railW / 2;
  g.fillStyle = c.deep;
  roundRect(g, railX, top, railW, travel, r); g.fill();
  const y = yOf(p);
  if (p > 0) {
    const grad = g.createLinearGradient(0, bottom, 0, y);
    grad.addColorStop(0, c.dim); grad.addColorStop(1, c.mid);
    g.fillStyle = grad;
    roundRect(g, railX, y, railW, bottom - y, r); g.fill();
  }

  // Cap: the brightest thing on the strip, with a soft glow, grip lines and a centre line.
  const cx = railX + railW / 2, x0 = cx - capW / 2, y0 = y - capH / 2;
  g.save();
  g.shadowColor = "rgba(0,0,0,0.65)"; g.shadowBlur = 8; g.shadowOffsetY = 3;
  const body = g.createLinearGradient(0, y0, 0, y0 + capH);
  body.addColorStop(0, hot ? "#ffffff" : c.bright); body.addColorStop(0.5, c.bright); body.addColorStop(1, c.mid);
  g.fillStyle = body;
  roundRect(g, x0, y0, capW, capH, 4); g.fill();
  g.restore();
  g.save();
  g.shadowColor = c.mid; g.shadowBlur = hot ? 16 : 10;
  g.strokeStyle = "rgba(255,255,255,0.55)"; g.lineWidth = 1;
  roundRect(g, x0 + 0.5, y0 + 0.5, capW - 1, capH - 1, 4); g.stroke();
  g.restore();
  g.strokeStyle = "rgba(255,255,255,0.35)";
  for (const dy of [-6, -3, 3, 6]) { g.beginPath(); g.moveTo(x0 + 5, y + dy + 0.5); g.lineTo(x0 + capW - 5, y + dy + 0.5); g.stroke(); }
  g.strokeStyle = c.deep; g.lineWidth = 2;
  g.beginPath(); g.moveTo(x0 + 3, y); g.lineTo(x0 + capW - 3, y); g.stroke();
}

function roundRect(g, x, y, w, h, r) {
  g.beginPath();
  g.roundRect ? g.roundRect(x, y, w, h, r) : g.rect(x, y, w, h);
}

// ---------------------------------------------------------------- dev view

const PLAN = [
  { area: "top", name: "Top bar", state: "built", when: "M0", note: "title, transport, tempo, stream-safe badge" },
  { area: "arrange", name: "Arrange", state: "built", when: "M1", note: "tracks, stacks, clips; drag-in audio" },
  { area: "inspector", name: "Inspector", state: "planned", when: "M2", note: "selected track or clip: gain, fades, pitch, stretch" },
  { area: "mixer", name: "Mixer", state: "planned", when: "M3", note: "§2d: strips, sends, VCAs, snapshots, delta listen" },
  { area: "library", name: "Sound library", state: "planned", when: "M5", note: "§2g: installed loop libraries + any folder, previews in key and tempo" },
  { area: "diag", name: "Diagnostics", state: "built", when: "M0", note: "audio load, dropouts, the live log" },
];

function drawDev() {
  const dev = $("dev");
  const frame = el("div", { className: "frame" });
  for (const p of PLAN) {
    const r = el("div", { className: `region ${p.state}`, style: `grid-area:${p.area}` });
    r.append(
      el("strong", { textContent: p.name }),
      el("span", { className: "tag", textContent: `${p.state} · ${p.when}` }),
      el("small", { textContent: p.note }),
    );
    if (p.area === "arrange") {
      const mini = el("ol", { className: "mini" });
      for (const n of song.nodes.slice(0, 14))
        mini.append(el("li", { textContent: n.name, style: `--depth:${n.depth}`, className: n.kind }));
      r.append(mini);
    }
    if (p.area === "mixer") {
      const strips = el("div", { className: "strips" });
      for (const n of song.nodes.filter((n) => n.kind !== "stack").slice(0, 16)) {
        const s = el("div", { className: "strip", title: n.name });
        s.append(el("i", { style: `--level:${Math.min(1, Math.max(0, (n.fader_db + 60) / 72))}` }), el("b", { textContent: n.name }));
        strips.append(s);
      }
      r.append(strips);
    }
    frame.append(r);
  }
  dev.replaceChildren(
    el("p", { className: "devnote", textContent: "The desktop app's layout in concept, drawn from this song. Solid = built, dashed = planned. Change the song in Use and this follows." }),
    frame,
  );
}

function setView(v) {
  prefs.view = v;
  savePrefs();
  document.body.dataset.view = v;
  $("dev").hidden = v !== "dev";
  $("mixer").hidden = v !== "mixer";
  document.querySelectorAll("[data-tab]").forEach((b) => b.setAttribute("aria-pressed", b.dataset.tab === v));
  if (v === "dev" && song) drawDev();
  if (v === "mixer" && song) drawMixer();
}

// ---------------------------------------------------------------- overlay, stream-safe

function showAction(what, keys = "") {
  if (!prefs.actions) return;
  const o = $("overlay");
  const line = el("div", { className: "action" });
  line.append(el("span", { textContent: core.redact(what.split("\n")[0].slice(0, 160)) }));
  if (keys) line.append(el("kbd", { textContent: keys }));
  o.append(line);
  while (o.children.length > 5) o.firstChild.remove();
  setTimeout(() => line.classList.add("fade"), 6000);
  setTimeout(() => line.remove(), 7500);
}

function setStreamSafe(on) {
  prefs.streamSafe = on;
  savePrefs();
  core.setStreamSafe(on);
  refresh();
}

const savePrefs = () => localStorage.setItem(PREFS, JSON.stringify(prefs));

// ---------------------------------------------------------------- command bar

function openBar() {
  $("cmdbar").hidden = false;
  $("cmd").focus();
}

function answer(r) {
  const a = $("cmd-answer");
  const lines = r.text.split("\n");
  a.textContent = lines.length > 1 ? `${lines[0]}   (+${lines.length - 1} more lines in the log)` : r.text;
  a.classList.toggle("error", !r.ok);
  if (!r.ok) $("cmdbar").hidden = false;
}

// ---------------------------------------------------------------- wiring

const mod = /Mac|iPhone|iPad/.test(navigator.platform) ? "Cmd" : "Ctrl";

function wire() {
  $("menu-cmd").textContent = `Commands  ${mod === "Cmd" ? "⌘K" : "Ctrl+K"}`;
  $("menu-stream").title = `${mod}+Alt+S`;
  document.querySelectorAll("[data-tab]").forEach((b) => (b.onclick = () => setView(b.dataset.tab)));
  $("menu-cmd").onclick = openBar;
  $("menu-stream").onclick = () => setStreamSafe(!prefs.streamSafe);
  $("menu-actions").onclick = () => { prefs.actions = !prefs.actions; savePrefs(); refresh(); };
  $("undo").onclick = () => answer(run("undo", `${mod}+Z`));
  $("redo").onclick = () => answer(run("redo", `${mod}+Shift+Z`));
  $("add-audio").onclick = () => answer(run(`track.add audio ${q(nextName("Audio"))}`));
  $("add-stack").onclick = () => answer(run(`track.add stack ${q(nextName("Stack"))}`));
  $("version-form").onsubmit = (e) => {
    e.preventDefault();
    const name = $("version-name").value.trim() || new Date().toLocaleString();
    answer(run(`version.save ${q(name)}`));
    $("version-name").value = "";
  };

  const cmd = $("cmd");
  cmd.onkeydown = (e) => {
    if (e.key === "Enter") {
      const line = cmd.value.trim();
      if (!line) return;
      if (history.at(-1) !== line) history.push(line);
      historyAt = history.length;
      const r = line === "help" || line.startsWith("help ") ? { ok: true, text: core.help(line.slice(5)) } : run(line);
      answer(r);
      if (r.ok) cmd.value = "";
    } else if (e.key === "Escape") {
      $("cmdbar").hidden = true;
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      historyAt = Math.max(0, Math.min(history.length, historyAt + (e.key === "ArrowUp" ? -1 : 1)));
      cmd.value = history[historyAt] ?? "";
    }
  };

  document.addEventListener("keydown", (e) => {
    const c = e.ctrlKey || e.metaKey;
    if (c && e.key.toLowerCase() === "k") { e.preventDefault(); openBar(); }
    else if (c && e.altKey && e.key.toLowerCase() === "s") { e.preventDefault(); setStreamSafe(!prefs.streamSafe); }
    else if (e.target.tagName === "INPUT") return;
    else if (c && e.key.toLowerCase() === "z") { e.preventDefault(); answer(run(e.shiftKey ? "redo" : "undo", `${mod}+${e.shiftKey ? "Shift+" : ""}Z`)); }
  });
}

function nextName(base) {
  const names = new Set(song.nodes.map((n) => n.name));
  for (let i = 1; ; i++) if (!names.has(`${base} ${i}`)) return `${base} ${i}`;
}

// ---------------------------------------------------------------- helpers

function el(tag, props = {}) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "style") e.setAttribute("style", v);
    else e[k] = v;
  }
  return e;
}

function fatal(text) {
  $("fatal").hidden = false;
  $("fatal").textContent = text;
}

const toBase64 = (bytes) => { let s = ""; for (const b of bytes) s += String.fromCharCode(b); return btoa(s); };
const fromBase64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

start();
