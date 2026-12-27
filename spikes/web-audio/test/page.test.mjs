// The page's own audio thread and storage worker, run without a browser:
//   node --test test/      (after ./build.sh)
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
const out = new URL("../out/", import.meta.url);
const wasm = () => { const b = readFileSync(new URL("engine.wasm", out)); return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength); };
const code = (f) => readFileSync(new URL(f, out), "utf8");
const pair = () => { // two ports that answer at once
  const a = { sent: [], postMessage(m) { this.sent.push(m); b.onmessage?.({ data: m }); } };
  const b = { sent: [], postMessage(m) { this.sent.push(m); a.onmessage?.({ data: m }); } };
  return [a, b];
};
function sound(options = {}) {
  let Made;
  const here = pair(); // what the page holds, what the thread holds
  const g = { sampleRate: 48000, WebAssembly, Float32Array, Float64Array, Int32Array, Atomics, Date, Math, performance,
    AudioWorkletProcessor: class { constructor() { this.port = here[1]; } }, registerProcessor: (_, c) => { Made = c; } };
  g.globalThis = g;
  vm.runInNewContext(code("sound.js"), g);
  return { it: new Made({ processorOptions: { bytes: wasm(), ...options } }), page: here[0] };
}
function disk() {
  const said = [], wait = [];
  const g = { WebAssembly, Float32Array, Float64Array, Int32Array, Uint8Array, ArrayBuffer, Atomics, Date, Math, Object, Array, Promise, performance, crypto, TextEncoder, TextDecoder, setTimeout,
    navigator: {}, postMessage: (m) => { said.push(m); if (m.id) wait.shift()(m); } };
  vm.runInNewContext(code("disk.js"), g);
  return { said, ask: (job, more = {}) => new Promise((r) => { wait.push(r); g.onmessage({ data: { id: 1, job, ...more } }); }) };
}
const block = () => [[new Float32Array(128), new Float32Array(128)]];

test("the song is made, streamed from the worker and heard, with nothing refused or lost", async () => {
  const d = disk(), { it, page } = sound(), said = [];
  page.onmessage = ({ data }) => said.push(data);
  const opened = (await d.ask("open", { bytes: wasm(), rate: 48000 })).ok;
  assert.equal(opened.files, false); // no file store: a private window
  const m = await d.ask("make");
  assert.equal(m.error, undefined);
  assert.equal(m.ok.memory, 16);
  const [a, b] = pair();
  assert.equal((await d.ask("feed", { port: a })).error, undefined);
  page.postMessage({ disk: b });
  page.postMessage({ play: true });
  let peak = 0;
  for (let i = 0; i < 9000; i++) { // 24 s: past the song's end and round again
    const o = block();
    assert.equal(it.process([[]], o), true);
    for (const s of o[0][0]) peak = Math.max(peak, Math.abs(s));
  }
  const last = said.filter((s) => s.at !== undefined).at(-1);
  assert.ok(peak > 0.1 && peak <= 1, `${peak}`);
  assert.equal(last.starved, 0);
  assert.ok(last.at > 1_100_000);
  assert.ok(!said.some((s) => s.spilled !== undefined || s.grew));
});

test("a take keeps every sample, and says when there was no microphone", () => {
  const { it, page } = sound(), [disk, mine] = pair(), kept = [], said = [];
  disk.onmessage = ({ data }) => data.take && kept.push(...new Float32Array(data.take));
  page.onmessage = ({ data }) => said.push(data);
  page.postMessage({ disk: mine });
  page.postMessage({ take: true });
  const mic = new Float32Array(128).fill(0.25);
  for (let i = 0; i < 100; i++) it.process([[mic]], block());
  for (let i = 0; i < 7; i++) it.process([[]], block()); // pulled out
  page.postMessage({ take: false });
  assert.equal(kept.length, 107 * 128);
  assert.equal(kept.filter((s) => s === 0.25).length, 100 * 128);
  assert.equal(said.find((s) => s.took !== undefined).took, 107 * 128);
});

test("a chirp sent and heard 700 frames later is found there", async () => {
  const { it, page } = sound(), d = disk(), line = [];
  let heard;
  page.onmessage = ({ data }) => { heard ??= data.heard; };
  page.postMessage({ ping: 1 });
  for (let i = 0; !heard; i++) {
    const o = block();
    it.process([[Float32Array.from({ length: 128 }, (_, k) => line[i * 128 + k - 700] ?? 0)]], o);
    line.push(...o[0][0]);
  }
  await d.ask("open", { bytes: wasm(), rate: 48000 });
  assert.equal((await d.ask("find", { heard })).ok.at, 700);
});

test("with no file store a take is kept in memory and comes back whole", async () => {
  const d = disk(), { it, page } = sound(), [a, b] = pair();
  await d.ask("open", { bytes: wasm(), rate: 48000 });
  await d.ask("make");
  await d.ask("feed", { port: a });
  page.postMessage({ disk: b });
  assert.equal((await d.ask("take", { on: true })).error, undefined);
  page.postMessage({ take: true });
  const mic = new Float32Array(128).fill(0.25);
  for (let i = 0; i < 6750; i++) it.process([[mic]], block()); // 18 s, as on the phone
  page.postMessage({ take: false });
  const { ok, error } = await d.ask("take", { on: false });
  assert.equal(error, undefined);
  assert.equal(ok.frames, 6750 * 128);
  assert.ok(ok.sound.every((s) => s === 0.25));
});
