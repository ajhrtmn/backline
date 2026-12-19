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
  r.oninput = () => (r.nextSibling.textContent = fmtDb(+r.value));
  return r;
}

function lane(n) {
  const l = el("div", { className: "lane" });
  const secondsWide = 120;
  for (const [start, len] of n.clips) {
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

// ---------------------------------------------------------------- dev view

const PLAN = [
  { area: "top", name: "Top bar", state: "built", when: "M0", note: "title, transport, tempo, stream-safe badge" },
  { area: "arrange", name: "Arrange", state: "built", when: "M1", note: "tracks, stacks, clips; drag-in audio" },
  { area: "inspector", name: "Inspector", state: "planned", when: "M2", note: "selected track or clip: gain, fades, pitch, stretch" },
  { area: "mixer", name: "Mixer", state: "planned", when: "M3", note: "§2d: strips, sends, VCAs, snapshots, delta listen" },
  { area: "library", name: "Sound library", state: "planned", when: "M5", note: "§2g: Logic's loops + any folder, previews in key and tempo" },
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
  document.querySelectorAll("[data-tab]").forEach((b) => b.setAttribute("aria-pressed", b.dataset.tab === v));
  if (v === "dev" && song) drawDev();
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
