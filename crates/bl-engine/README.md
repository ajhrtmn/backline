# bl-engine: our own engine

Plays a song into a buffer (ADR-0018). It's Backline's engine in the browser;
on the desktop it takes over from Tracktion a piece at a time, each once it
sounds the same. No files, threads, clocks or browser in here.

```rust
let mix = maker.make(&song, &mut sounds);  // allocates: off the audio path
let old = engine.put(mix)?;                // between two blocks; let go of `old` elsewhere
engine.play(&mut left, &mut right);        // the audio path: any block size
```

`song` is `bl_play::EngineSong`: what's played is worked out there, also where
each strip leads and what a mute silences (`bl-play/src/ways.rs`).

| File | What it does |
|---|---|
| `src/route.rs` | The way through the mixer: who comes before whom, who is heard, how late everything is, and what can be done at the same time |
| `src/maker.rs` | Makes a song ready: a `Mix`, every step of a block and all its memory |
| `src/mix.rs` | Plays a mix, step by step, in one part or several at once (`Crew`) |
| `src/clips.rs`, `fades.rs` | Which clips sound, what they read, and how loud |
| `src/sound.rs`, `feed.rs` | Sound in pieces, the port it comes through (`Sounds`), and which pieces are due |
| `src/delay.rs`, `buffer.rs` | Holding sound back; a block of it |
| `src/engine.rs` | What sits where the sound comes out |
| `src/render.rs` | A song from start to end: an export |
| `src/trap.rs` | Debug builds: the audio path that asks for memory panics, and shows where |

**An edit costs what it changed.** Plugins with all they've heard, faders,
delays and sound go on from the mix before, by the strip's and the plugin's
own id. So mixes of one maker go into one engine in turn; `put` refuses others.

**Late sound is silence and a count** (`Engine::late`), never a wait.

**What Backline runs plays here:** `bl_dsp::slot::Slot` is one insert with its
blend, bypass, gain-match, lanes and modulators, the same one the desktop's
`DspPlugin` runs. Plugins that aren't ours are passed by (`Mix::passed`).

**Not yet** (M6b piece 4): instruments and MIDI, the metronome, the cycle,
smooth jumps in a clip that's edited while it plays. Lanes and modulators do
play, but only fader lanes are compared with Tracktion's so far.

Test: `cargo test -p bl-engine` (more: `BL_SONGS=500 BL_SEED=7`) · budgets:
`cargo test --release -p bl-engine --test perf -- --ignored` · beside
Tracktion: `scripts/any-song.sh "as Tracktion does" 300`, and while working on
it, in seconds, `crates/bl-project/examples/nulls.rs`.
