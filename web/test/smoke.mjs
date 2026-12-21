// CI check for the web build: the compiled core loads and the page's loader
// (web/core.js) runs real commands through it. Usage: node web/test/smoke.mjs dist/web
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import assert from "node:assert/strict";
import { Core } from "../core.js";

const dir = process.argv[2] ?? "dist/web";
const glue = await import(pathToFileURL(resolve(dir, "backline_core.js")).href);
const core = Core.fromBytes(glue, await readFile(join(dir, "backline_core_bg.wasm")));

assert.ok(core.openDemo().ok, "demo opens");
assert.ok(core.view().nodes.length > 0, "demo has tracks");

assert.ok(core.openEmpty().ok);
assert.ok(core.run("track.add stack Drums").ok);
assert.ok(core.run('track.add audio "Kick In" --in Drums').ok);
assert.ok(core.run('fader.set "Drums/Kick In" -6').ok);
const bad = core.run("fader.set Nobody 0");
assert.equal(bad.ok, false);
assert.match(bad.text, /Nobody/);

let v = core.view();
assert.deepEqual(v.nodes.map((n) => n.path), ["Drums", "Drums/Kick In"]);
assert.equal(v.nodes[1].fader_db, -6);
assert.equal(typeof v.nodes[1].id, "string");

// Saving and reopening keeps the song; garbage is refused.
const bytes = core.save();
assert.ok(bytes && bytes.length > 0);
assert.ok(core.openSaved(new Uint8Array([1, 2, 3])).ok === false);
assert.ok(core.openSaved(bytes).ok);
assert.deepEqual(core.view().nodes.map((n) => n.path), v.nodes.map((n) => n.path));

// Undo, Versions, help, log, stream-safe.
assert.ok(core.run("version.save first").ok);
assert.ok(core.run("track.delete Drums").ok);
assert.equal(core.view().nodes.length, 0);
assert.ok(core.run("undo").ok);
assert.equal(core.view().nodes.length, 2);
assert.match(core.help(""), /fader\.set/);
core.setStreamSafe(true);
assert.match(core.redact("write me at someone@example.com"), /\[email\]/);
assert.equal(core.view().stream_safe, true);

// Hostile input: huge, empty and odd lines are refused or handled, never crash.
for (const line of ["", " ", "x".repeat(100_000), '"unclosed', "\u0000\u0001", "track.add audio " + "é".repeat(5000)])
  core.run(line);
assert.ok(core.run("tracks").ok, "still alive after hostile input");

// The canvas GUI starts and draws (what a browser lacks, such as std's
// clock, panics here rather than on the page).
const ui = await import(pathToFileURL(resolve(dir, "backline_ui.js")).href);
ui.initSync({ module: await readFile(join(dir, "backline_ui_bg.wasm")) });
assert.ok(ui.self_test() > 100, "the canvas GUI draws");

console.log("web smoke test: PASS");
