// The storage worker: makes the song, keeps it in the browser's private file
// store, and reads it back a few seconds ahead of what's playing.

const FRAMES = 8192; // one piece of one track: 64 KB
const AHEAD = 3; // seconds
let x, bytes, rate, root;
const tracks = []; // {file} or {memory}
let feed = null;
const reads = { ms: 0, bytes: 0, worst: 0 };
const say = (m, move) => postMessage(m, move ?? []);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function file(name, create = true) {
  return (await root.getFileHandle(name, { create })).createSyncAccessHandle();
}

function wasm(b) {
  return new WebAssembly.Instance(new WebAssembly.Module(b), {}).exports;
}

const jobs = {
  async open(m) {
    ({ bytes, rate } = m);
    x = wasm(bytes);
    x.init(rate);
    let why = "";
    try {
      root = await navigator.storage.getDirectory();
      (await file("try")).close();
      await root.removeEntry("try");
    } catch (e) { root = null; why = `${e.name}: ${e.message}`; }
    return { files: !!root, why, ...(root ? await visits() : {}) };
  },

  async make() {
    const from = performance.now();
    const frames = x.song_frames();
    let kept = 0, refused = "";
    for (let t = 0; t < 16; t++) {
      if (tracks[t]) continue;
      let f = null;
      if (root) {
        try {
          f = await file(`song-${rate}-${t}.f32`);
          if (f.getSize() === frames * 8) { tracks[t] = { file: f }; kept++; continue; }
        } catch (e) { refused = `${e.name}: ${e.message}`; f = null; }
      }
      const at = x.song_track(t); // first: it may move the memory
      const made = new Float32Array(x.memory.buffer, at, frames * 2);
      try {
        if (!f) throw new Error("no file");
        f.truncate(0);
        if (f.write(made, { at: 0 }) !== made.byteLength) throw new Error("the disk is full");
        f.flush();
        tracks[t] = { file: f };
      } catch (e) {
        if (f) { refused = `${e.name}: ${e.message}`; f.close(); }
        tracks[t] = { memory: made.slice() };
      }
      say({ made: t + 1 });
    }
    return { ms: performance.now() - from, kept, refused, memory: tracks.filter((t) => t.memory).length };
  },

  // How long a second of the song takes, with no deadline: ms.
  bench({ others }) {
    const once = (b, level, seconds) => {
      const e = wasm(b);
      e.init(rate);
      const hand = new Float32Array(e.memory.buffer, e.hand(), 256);
      let seed = 1;
      for (let i = 0; i < 256; i++) hand[i] = level * (((seed = (seed * 16807) % 2147483647) / 2147483647) - 0.5);
      e.play(1);
      const blocks = Math.round((seconds * rate) / 128);
      const from = performance.now();
      for (let b = 0; b < blocks; b++) {
        if (b % 375 === 0) for (const p of [60, 64, 67, 72]) e.note(0, p, 100);
        for (let t = 0; t < 16; t++) e.push(t, 256);
        e.process(128, b * 2.667);
      }
      return (performance.now() - from) / seconds;
    };
    once(bytes, 0.2, 1);
    const run = (b, level) => Math.min(...[0, 1, 2].map(() => once(b, level, 2)));
    return { simd: run(bytes, 0.2), plain: run(others, 0.2), tiny: run(bytes, 1e-38), blockMs: 128000 / rate };
  },

  feed({ port, shared }) {
    if (feed) feed.port.onmessage = null;
    feed = { port, written: new Float64Array(16), pool: [], at: 0 };
    Object.assign(reads, { ms: 0, bytes: 0, worst: 0 });
    if (shared) {
      feed.head = new Int32Array(shared, 0, 32);
      feed.ring = (shared.byteLength - 128) / 16 / 8;
      feed.rings = Array.from({ length: 16 }, (_, t) => new Float32Array(shared, 128 + t * feed.ring * 8, feed.ring * 2));
      feed.scratch = new Float32Array(FRAMES * 2);
      const mine = feed;
      (async () => { while (feed === mine) { ahead(Atomics.load(mine.head, 16)); await sleep(50); } })();
    }
    port.onmessage = ({ data }) => {
      if (data.back) feed.pool.push(data.back);
      if (data.take) keep(data.take);
      if (data.at !== undefined && !shared) ahead(data.at);
    };
    return {};
  },

  reads: () => ({ ...reads }),

  find({ heard }) {
    new Float32Array(x.memory.buffer, x.hand(), heard.length).set(heard);
    return { at: x.find(heard.length) };
  },

  // Write `mb` of new data, read it back in the song's pieces, and remove it.
  async fill({ mb }) {
    if (!root) return { wrote: 0, why: "no file store here" };
    const f = await file("fill");
    const piece = new Uint8Array(8 << 20);
    crypto.getRandomValues(piece.subarray(0, 65536));
    for (let i = 65536; i < piece.length; i *= 2) piece.copyWithin(i, 0, Math.min(i, piece.length - i));
    let wrote = 0, why = "";
    const from = performance.now();
    try {
      while (wrote < mb << 20) {
        const n = f.write(piece, { at: wrote });
        wrote += n;
        if (n < piece.length) { why = "stopped early: full"; break; }
        if (wrote % (64 << 20) === 0) say({ filled: wrote >> 20 });
      }
      f.flush();
    } catch (e) { why = `${e.name}: ${e.message}`; }
    const writeMs = performance.now() - from;
    const b = new Uint8Array(FRAMES * 8);
    let worst = 0, read = 0;
    const start = performance.now();
    // 16 places at once, as 16 long tracks would be.
    const each = Math.floor(wrote / 16);
    for (let i = 0; i < 100 && each > b.length; i++) {
      for (let t = 0; t < 16; t++) {
        const a = performance.now();
        read += f.read(b, { at: t * each + ((i * b.length) % (each - b.length)) });
        worst = Math.max(worst, performance.now() - a);
      }
    }
    const readMs = performance.now() - start;
    f.close();
    await root.removeEntry("fill");
    return { wrote, why, writeMBs: wrote / 1048.576 / writeMs, readMBs: read / 1048.576 / readMs, worst };
  },

  async take({ on }) {
    if (on) {
      take?.f?.close();
      take = { frames: 0, f: null, memory: [] };
      if (root) try { take.f = await file("take.f32"); take.f.truncate(0); } catch { take.f = null; }
      return {};
    }
    if (!take) return { frames: 0 };
    let sound;
    if (take.f) {
      sound = new Float32Array(take.f.getSize() >> 2);
      take.f.read(sound, { at: 0 });
      take.f.close();
      await root.removeEntry("take.f32"); // whole: nothing to rescue
    } else {
      sound = new Float32Array(take.frames);
      let at = 0;
      for (const p of take.memory) { sound.set(p, at); at += p.length; }
    }
    take = null;
    return { frames: sound.length, sound };
  },

  // Everything this page keeps, gone.
  async forget() {
    for (const t of tracks) t.file?.close();
    tracks.length = 0;
    if (root) for await (const name of root.keys()) await root.removeEntry(name).catch(() => {});
    return {};
  },
};

let take = null;
function keep(b) {
  if (!take) return;
  const s = new Float32Array(b);
  if (take.f) {
    take.f.write(s, { at: take.frames * 4 });
    take.unsafe = (take.unsafe ?? 0) + s.length;
    if (take.unsafe > rate) { take.f.flush(); take.unsafe = 0; } // at most a second at risk
  } else take.memory.push(s);
  take.frames += s.length;
}

function ahead(at) {
  const frames = x.song_frames();
  for (let more = true; more;) {
    more = false;
    for (let t = 0; t < 16; t++) {
      if (feed.written[t] + FRAMES > at + AHEAD * rate) continue;
      more = true;
      const buffer = feed.rings ? null : feed.pool.pop() ?? new ArrayBuffer(FRAMES * 8);
      const into = feed.rings ? feed.scratch : new Float32Array(buffer);
      for (let got = 0; got < FRAMES;) {
        const from = (feed.written[t] + got) % frames;
        const n = Math.min(FRAMES - got, frames - from);
        const part = into.subarray(got * 2, (got + n) * 2);
        const a = performance.now();
        if (tracks[t].file) tracks[t].file.read(part, { at: from * 8 });
        else part.set(tracks[t].memory.subarray(from * 2, (from + n) * 2));
        const ms = performance.now() - a;
        reads.ms += ms;
        reads.bytes += n * 8;
        reads.worst = Math.max(reads.worst, ms);
        got += n;
      }
      feed.written[t] += FRAMES;
      if (feed.rings) {
        const from = (feed.written[t] - FRAMES) % feed.ring; // the ring is whole pieces long
        feed.rings[t].set(into, from * 2);
        Atomics.store(feed.head, t, feed.written[t]);
      } else feed.port.postMessage({ t, b: buffer }, [buffer]);
    }
  }
}

// When this browser first opened the page, and whether a take was cut short.
async function visits() {
  const out = {};
  try {
    const f = await file("visits.json");
    const b = new Uint8Array(f.getSize());
    f.read(b, { at: 0 });
    let days = [];
    try { days = JSON.parse(new TextDecoder().decode(b)); } catch { /* the first visit */ }
    if (!Array.isArray(days)) days = [];
    out.visits = days.slice(-20);
    f.truncate(0);
    f.write(new TextEncoder().encode(JSON.stringify([...days.slice(-19), Date.now()])), { at: 0 });
    f.flush();
    f.close();
  } catch { /* open in another tab */ }
  try {
    const f = await file("take.f32", false);
    out.rescued = (f.getSize() >> 2) / rate;
    f.close();
    await root.removeEntry("take.f32");
  } catch { /* none */ }
  return out;
}

onmessage = async ({ data }) => {
  try { say({ id: data.id, ok: await jobs[data.job](data) }); }
  catch (e) { say({ id: data.id, error: `${e.name}: ${e.message}` }); }
};
