// The audio thread: the whole engine lives here, with its own memory. The page
// and the storage worker reach it only by messages (or, the other way, through
// shared memory: `shared`). No allocation while playing, except the messages.

const CHUNK = 4096;

class Sound extends AudioWorkletProcessor {
  constructor({ processorOptions: { bytes, shared } }) {
    super();
    this.x = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports;
    this.x.init(sampleRate);
    const n = this.x.click_frames(), click = this.x.click(); // these may move the memory
    this.click = new Float32Array(this.x.memory.buffer, click, n).slice();
    this.views();
    this.busy = 0;
    this.blocks = 0;
    this.since = 0;
    this.noMic = 0;
    this.pool = [];
    this.peaks = new Float32Array(16);
    if (shared) this.share(shared);
    this.port.onmessage = ({ data }) => this.hear(data);
  }

  views() {
    this.memory = this.x.memory.buffer;
    this.hand = new Float32Array(this.memory, this.x.hand(), 1 << 18);
    this.made = null;
  }

  hear(m) {
    const x = this.x;
    if (m.disk) {
      this.disk = m.disk;
      this.disk.onmessage = ({ data }) => this.sound(data);
      this.disk.postMessage({ at: x.position() });
    }
    if (m.play !== undefined) { x.play(m.play ? 1 : 0); x.clock_restart(); }
    if (m.gain) x.gain(...m.gain);
    if (m.mute) x.mute(...m.mute);
    if (m.note) x.note(...m.note);
    if (m.clear) { x.clock_clear(); this.busy = this.blocks = this.noMic = 0; this.starvedBefore = x.starved(); }
    if (m.rest) x.clock_rest();
    if (m.restart) x.clock_restart();
    if (m.allow) x.clock_allow(m.allow);
    if (m.stall) this.stall = m.stall; // only the self-check asks for this
    if (m.ping) this.ping = { at: 0, heard: new Float32Array(sampleRate) };
    if (m.take !== undefined) {
      if (m.take) this.take = { frames: 0, at: 0, buf: null };
      else if (this.take) { this.send(true); this.port.postMessage({ took: this.take.frames }); this.take = null; }
    }
  }

  // A piece of a track from the storage worker; its buffer goes back for reuse.
  sound({ t, b }) {
    const s = new Float32Array(b);
    this.hand.set(s);
    if (this.x.push(t, s.length) * 2 !== s.length) this.port.postMessage({ spilled: t });
    this.disk.postMessage({ back: b }, [b]);
  }

  share(sab) {
    this.head = new Int32Array(sab, 0, 32);
    this.ring = (sab.byteLength - 128) / 16 / 8;
    this.rings = Array.from({ length: 16 }, (_, t) => new Float32Array(sab, 128 + t * this.ring * 8, this.ring * 2));
    this.pulled = new Float64Array(16);
  }

  pull(n) {
    const at = this.x.position();
    for (let t = 0; t < 16; t++) {
      while (this.pulled[t] < at + n && Atomics.load(this.head, t) - this.pulled[t] >= 128) {
        const from = (this.pulled[t] % this.ring) * 2;
        this.hand.set(this.rings[t].subarray(from, from + 256));
        this.x.push(t, 256);
        this.pulled[t] += 128;
      }
    }
    Atomics.store(this.head, 16, at);
  }

  send(all) {
    const k = this.take;
    if (!k.buf) return;
    const b = all ? k.buf.slice(0, k.at) : k.buf;
    this.disk?.postMessage({ take: b.buffer }, [b.buffer]);
    k.buf = null;
    k.at = 0;
  }

  process(inputs, outputs) {
    const from = globalThis.performance ? performance.now() : Date.now();
    const out = outputs[0];
    const n = out[0].length;
    const mic = inputs[0]?.[0];
    if (this.stall) { const to = Date.now() + this.stall; this.stall = 0; while (Date.now() < to); }
    if (this.rings) this.pull(n);
    this.x.process(n, Date.now());
    if (this.memory !== this.x.memory.buffer) { this.views(); this.port.postMessage({ grew: 1 }); }
    if (this.made?.[0].length !== n) this.made = [0, 1].map((c) => new Float32Array(this.memory, this.x.out(c), n));
    for (let c = 0; c < out.length; c++) out[c].set(this.made[c]);

    if (this.ping) {
      const p = this.ping;
      if (p.at < this.click.length) for (const o of out) o.set(this.click.subarray(p.at, p.at + n));
      if (mic) p.heard.set(mic.subarray(0, Math.min(n, p.heard.length - p.at)), p.at);
      p.at += n;
      if (p.at >= p.heard.length) { this.port.postMessage({ heard: p.heard }, [p.heard.buffer]); this.ping = null; }
    }
    if (this.take) {
      const k = this.take;
      k.buf ??= new Float32Array(CHUNK);
      if (mic) k.buf.set(mic, k.at); else this.noMic++;
      k.at += n;
      k.frames += n;
      if (k.at + n > CHUNK) this.send(false);
    }

    this.busy += (globalThis.performance ? performance.now() : Date.now()) - from;
    this.blocks++;
    this.since += n;
    if (this.since >= 2048) {
      this.since = 0;
      this.disk?.postMessage({ at: this.x.position() });
      if ((this.turn = (this.turn ?? 0) + 1) % 3 === 0) this.tell();
    }
    return true;
  }

  tell() {
    const x = this.x;
    for (let t = 0; t < 16; t++) this.peaks[t] = x.peak(t);
    this.port.postMessage({
      at: x.position(), lost: x.lost_ms(), gaps: x.gaps(), longest: x.longest_ms(), late: x.late(),
      starved: x.starved() - (this.starvedBefore ?? 0), busy: this.busy, blocks: this.blocks,
      noMic: this.noMic, took: undefined, peaks: this.peaks, fine: !!globalThis.performance,
    });
  }
}
registerProcessor("sound", Sound);
