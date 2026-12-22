# bl-stretch: the good time stretcher

Makes a recording longer or shorter along a map of moments, at the same pitch
or another one. It is Rubber Band's finer engine (ADR-0012) behind
`bl_dsp::stretcher::Stretcher`; `Light` there is the quick stand-in with the
same port.

| File | What it does |
|---|---|
| `src/lib.rs` | The port: finds the hits, makes the key frames, feeds the engine, keeps the length exact |
| `src/wrap.cpp` | The engine as plain C calls; nothing it throws gets out |
| `build.rs` | Compiles the engine, optimised even in debug builds |
| `vendor/rubberband` | Its source, with one change: `CHANGES-BACKLINE.md` there |

**Hits stay on the beat.** A stretcher of this kind moves whole windows of
sound, so a drum hit off the middle of a window lands off the beat. Around each
hit the recording keeps its own speed (15 ms before, 30 ms after; transposed, the
speed its new pitch goes with) and the sound between hits makes up for it:
`TimeMap::held`. A click recorded at 60 BPM lands
within 0.05 ms at 130 and along a ramp; without this, up to 3.7 ms off.

**Speed.** At least five times real time on one core: `tests/perf.rs`.

**Changing it.** Anything that changes the sound changes `name()`, so cached
files are made again.

Test: `cargo test -p bl-stretch` · budget: `cargo test --release -p bl-stretch --test perf -- --ignored`
