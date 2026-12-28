# Next: M6b piece 4, our engine: automation, tempo and instruments

**What it's for:** M6b makes the web page a real, free studio. Our own engine now plays recordings through the whole mixer, and sounds the same as the desktop. This piece teaches it the rest: automation on every setting, tempo changes, instruments and their notes, the metronome, the cycle, and edits while it plays without a gap. When it's done, it plays any song made with our own plugins. Piece 5 adds our own EQ, reverb and four more, and in piece 7 the page plays.

**Model and effort:** Opus 5.6, high.

**State:** piece 3 is closed (numbers in M6b.md). Playing already, but only fader lanes are compared with Tracktion: lanes on pans, mutes, sends and plugins, and modulators. They come with `bl_dsp::slot` and `GainStage`. Stretched copies play if their files are there.

**First:** the last finished CI and nightly on main, which has two new steps for our engine. The Intel Mac is the one to watch: "eight times round the cycle" is mended, but never failed here. If "the transport plays, stops and moves" (`TestMain.cpp:1931`) comes back, look at `Transport::poll`'s guard for a device that stops answering.

**From January 3, ask AJ** to open the test page (https://ajhrtmn.github.io/backline/) on their iPhone and send the report: is the song still there after a week ("Song", "Here before")? Write it into ADR-0019.

**Read**
```gw
section docs/milestones/M6b.md 4.
section docs/decisions/0018-our-own-engine.md Decision
section crates/bl-engine/README.md bl-engine
section crates/bl-play/README.md bl-play
section docs/notes.md Tracktion: playing
section docs/notes.md Our engine beside Tracktion's
```

**Where it starts**
- `songOf` in `tests/cpp/OurEngine.cpp`: add lanes, tempo and instruments there first, and see the songs part. Then `examples/nulls.rs` for a loop of seconds (`docs/testing.md` says how).
- Instruments still run in the bridge (`bl-bridge/src/instrument.rs`). Move what isn't C++'s next to `bl-dsp/src/slot.rs`, as piece 3 did for inserts.
- `Maker` carries plugins, faders, delays and sound from one mix to the next. A clip that's edited under the playhead still jumps: `SeamPlugin.cpp` has the rule.

**Watch out for**
- Tracktion's beats are a hair late on purpose (`LATE_BY` in `bl-play/src/song.rs`).
- What a gate or a gain-match does depends on all it has heard: compare those only in songs played from the start.

**Done when:** the exit test of piece 4. The report has the worst null of the 300 songs, and what an edit while playing costs.
