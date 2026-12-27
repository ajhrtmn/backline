# Next: M6b piece 1, the spike: sound in the browser

**What it's for:** M6b makes the web page a real, free studio: record, comp, mix and export with no account, also on a phone or a Chromebook. This piece makes a small page that plays 16 tracks and measures the machine it's opened on, so we know what works before we build on it. You open it on your devices and send back the numbers. After it, the song's playing rules move out of the C++ bridge, so our own engine can use them.

**Model and effort:** Opus 5.6, high. One chat, this piece only.

**State:** M6 is built; piece 17 of `M6.md` says whether its last runs passed. M6b is planned in `docs/milestones/M6b.md`, with the look behind it in `M6b-ux.md`. AJ said yes to a public test page on GitHub Pages (Dec 27), and it may be a playground people can try. Marked as a test, linked from nowhere; the studio stays offline. Pages isn't switched on yet. Devices: AJ's iPhone and this PC. Android and Chromebook stay open.

**First:** the last finished CI and nightly on main.

**Not measured, and say so:** Android and Chromebook. The budgets marked * that name a Chromebook stay aims.

**Read**
```gw
section docs/milestones/M6b.md Decisions
section docs/milestones/M6b.md Decided here
section docs/milestones/M6b.md 1.
section docs/milestones/M6b.md Risks
section docs/decisions/0018-our-own-engine.md Decision
```

**Where it starts**
- `scripts/build-web.sh` builds the Rust for the page; `bl_dsp::bench` times a typical strip; `bl_dsp::make` makes the compressor, and `instrument.rs` the instruments.
- The spike is a folder of its own (`spikes/`), outside the app's build. ADR-0019 from `docs/decisions/0000-template.md`.
- openDAW is AGPL: look at how it behaves, not at its code.

**Watch out for**
- A page may only make sound after a tap. An audio thread's module can't use what the page's has: no `fetch`, and wasm-bindgen's glue expects a `TextDecoder` that isn't there.
- Phones need HTTPS for sound and microphone; localhost counts on this PC only.
- What's published holds only that page: check that no studio file is among them before it goes up.
- localhost:8080 has AJ's song: use another port.
- A hidden browser pane slows timers. Measure in a window that's in front.

**Done when:** the exit test of piece 1; ADR-0019 is written and AJ has said yes; the budgets marked * that this PC and the iPhone can settle are confirmed or changed. The report has a table of devices and numbers.
