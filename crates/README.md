# crates/ — the Rust core

Everything about a song that isn't sound or pixels lives here: the document,
the project folder, the asset list, file formats and metrics. The C++ app
(`../app`, `../engine`) reaches it only through `bl-bridge`.

```text
   backline-cli        bl-bridge ── the only door to C++ (cxx)
          \          /    \
          bl-commands     bl-metrics  (real-time-safe counters + logs)
           /   |
  bl-explain   |
 (help texts)  |
           bl-project
            /      \
      bl-engine   bl-assets ── bl-record
     (our engine)  (files, hashes, BWF)  (input to files and passes)
          |
       bl-play
  (what's played)
          |
      bl-model
     (the song)
```

| Crate | What it owns | Start with |
|---|---|---|
| [`bl-model`](bl-model) | The song as a Loro CRDT: tracks and stacks, clips, undo, Versions, limits | `src/lib.rs` (`Project`, `ProjectSnapshot`), `src/versions.rs` |
| [`bl-assets`](bl-assets) | The readable project folder, content-hashed asset list, safe file names, BWF `bext` | `src/lib.rs` (`ProjectFolder`), `src/bwf.rs` |
| [`bl-project`](bl-project) | A song on disk: save/open, session lock, autosave and recovery, audio import, rate conversion cache, recordings | `src/lib.rs` (`ProjectBundle`), `src/media.rs`, `src/recording.rs` |
| [`bl-record`](bl-record) | Recording: input blocks to files on a thread of its own, and which part of them each pass and punch is | `README.md`, `src/passes.rs`, `src/tape.rs` |
| [`bl-play`](bl-play) | What is played of a song: clips with their fades and loops, lanes, modulators and routes, and the steps from one song to the next. No engine in it; also for the web | `README.md`, `src/song.rs`, `src/steps.rs` |
| [`bl-engine`](bl-engine) | Our own engine: plays what `bl-play` says into a buffer. Clips, fades, the mixer, delay compensation; no files or threads in it. In the browser, and for renders beside Tracktion's | `README.md`, `src/route.rs`, `src/mix.rs` |
| [`bl-commands`](bl-commands) | Every user action as a named command (ADR-0004): parser, lookup by name, help, log and replay | `src/lib.rs`, then a family like `src/mixer.rs` |
| [`bl-library`](bl-library) | What's this computer's and not a song's: the sound library and its search, recent songs, templates, and which plugins are off here and why | `src/lib.rs`, `src/blame.rs`, `src/runs.rs` |
| [`bl-dsp`](bl-dsp) | Backline's own plugins and instruments, safe on the audio thread | `src/lib.rs` |
| [`bl-loops`](bl-loops) | What a loop is (tempo, key, beats) and how it fits a song | `src/lib.rs` |
| [`bl-templates`](bl-templates) | Strips, patches and song templates in one readable format | `src/lib.rs` |
| [`bl-explain`](bl-explain) | The "What is this doing?" explainers: reads `content/explainers`, finds a topic, draws nothing | `src/lib.rs`, then `content/explainers/README.md` |
| [`bl-privacy`](bl-privacy) | Stream-safe display: home as ~, and in stream-safe mode short paths and no names or emails | `src/lib.rs` |
| [`bl-stretch`](bl-stretch) | The good time stretcher: Rubber Band behind `bl_dsp::stretcher`, along a map, hits kept on the beat | `README.md`, `src/lib.rs` |
| [`bl-edit`](bl-edit) | Editing logic with no drawing: timeline and zoom, waveform peaks, grid and nudge, smart-tool zones, edit modes (slip, grid, shuffle, spot) as plans, keymaps | `src/lib.rs`, then `src/modes.rs` |
| [`bl-webui`](bl-webui) | The canvas GUI (egui) for the page and the native window: edit window, inspector, mixer, knob, faders | `src/app.rs`, `src/edit.rs` |
| [`bl-canvas`](bl-canvas) | The canvas GUI inside the desktop app: JUCE input in, `bl-webui` frames painted with OpenGL on JUCE's context (ADR-0005) | `src/lib.rs` |
| [`bl-meters`](bl-meters) | Smart meters, audio-thread safe: peak with hold, RMS, true peak, LUFS (momentary, short-term, integrated), loudness range | `src/lib.rs`, then `src/loudness.rs` |
| [`bl-web`](bl-web) | The core for the browser (WebAssembly) used by `web/` | `src/lib.rs` |
| [`backline-cli`](backline-cli) | The `backline` command: `run`, `script`, `info`, `doctor`, `render` | `src/lib.rs` |
| [`bl-metrics`](bl-metrics) | Counters and an event ring the audio thread may touch; log files | `src/lib.rs` |
| [`bl-bridge`](bl-bridge) | The `cxx` bridge: every function C++ may call | `src/lib.rs` |

Rules that hold across crates: no panics on outside data, everything read
from disk or a collaborator is checked (see the hardening checklist in
[`../CLAUDE.md`](../CLAUDE.md)), and nothing here talks to the audio device.

Test: `cargo test --workspace` · budgets: see [`../docs/testing.md`](../docs/testing.md).
