# Next: M6b piece 2, what's played, out of the bridge

**What it's for:** M6b makes the web page a real, free studio. The rules for what's heard of a song (which clip plays where, crossfades, lanes, modulation) sit in the crate that talks to C++, so a page can't use them. This piece moves them into a crate of their own. You'll see and hear no difference; that's the test. After it, piece 3 builds our own engine on that crate, and plays clips and a mixer with it.

**Model and effort:** Opus 5.6, high. One chat, this piece only.

**State:** piece 1 is closed: a page plays 16 tracks on AJ's iPhone and PC, the engine inside its audio thread, fed by messages (ADR-0019). The test page is public at https://ajhrtmn.github.io/backline/. Android and Chromebook aren't measured.

**First:** the last finished CI and nightly on main, the app jobs above all. CI hasn't built any app since M6.17 (pushes cancelled each run), and the Intel Mac one hasn't passed since before M6.13.

**From January 3, ask AJ** to open the test page on their iPhone and send the report: is the song still there after a week ("Song", "Here before")? Write it into ADR-0019.

**Read**
```gw
section docs/milestones/M6b.md 2.
section docs/milestones/M6b.md 3.
section docs/decisions/0010-binder-changes-only-what-changed.md Decision
section docs/architecture.md Module boundaries
section docs/notes.md Bridge
section docs/notes.md Speed
```

**Where it starts**
- `crates/bl-bridge/src/`: `steps.rs` (`EngineSong`, `plan`), `lanes.rs`, `modulation.rs`, `xfade.rs`, `dress.rs`; tests in `steps_tests.rs` and `follow_tests.rs`.
- Measure before you change anything: `BL_MEASURE=1 build/tests/cpp/BacklineTests --only measure`, optimised build, two minutes, on a quiet PC.

**Watch out for**
- `cxx` types can't leave the bridge: the new crate has its own, and the bridge translates. Copying every clip on every edit would break the budget; ADR-0010 shares them.
- `steps.rs` takes each struct apart field by field, so a new field doesn't compile until someone decides what it changes. Keep that.

**Done when:** the exit test of piece 2: every C++ and golden test passes unchanged and the crate builds for the web. The report has the bench before and after, at 1,024 tracks.
