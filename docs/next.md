# Next: the desktop alpha, piece 8k (keep what I just played, for sound too)

**What it's for:** lost recordings are mostly human error: you played it, and Record wasn't on. After this piece an armed track always remembers its last few minutes, and one button turns them into a take, in its place in the song. MIDI has this already. After it: hearing yourself sooner on an older computer (8l), then a headphone mix of its own (8m).

**Model and effort:** Opus 5.6, high (audio thread and memory).

**First:** CI and the nightly for the last push. The Mac and Windows code of pieces 5 and 6 has never been compiled here (`PluginWatch.mm`, `Microphone.mm`, the Windows halves of both, `CrashesByItself.c`), and their C++ tests have only run on Linux. A red there comes first.

**State:** pieces 1 to 6 are done with made-up devices and plugins. By hand they're AJ's: `docs/milestones/alpha-by-hand.md`. Order after this: 8l, 8m, the first half of 8o, 8n, then 8p (one-key commands).

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 8k. Keep
section docs/milestones/alpha-risks.md 2. Recording
section docs/notes.md Recording
```

**Where:** `bl-edit/src/capture.rs` is the rule for MIDI, `capture` its command (`bl-commands/src/window.rs`), its button in `app/bar.rs`. Sound comes in through `engine/src/Recorder` and is written by `bl-record` (`tape.rs`, `passes.rs`). `tests/cpp/Taking.cpp` sends the output back into the input.

**Watch out for:** one `capture` for both, not a second button. Memory is taken when a track is armed and given back when it's disarmed, never on the audio thread. A take made this way needs the same shift for delay as a recorded one, and a place when the song looped or jumped meanwhile. Loopback and "same input on two tracks" are cases.

**Ask AJ:** How the by-hand lists went, piece 6's too. How "Why can't I hear this?", No Sound, Standard View, the mending window, Clean Up, LISTEN, the themes, headers and Arrange feel. Did the Windows app take the typing delay away, and does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019. Has the microphone guide (Stripline, `docs/mic-modelling`) been sent?

**Done when:** 8k's exit test in `alpha.md`. The report says how far back it keeps, what that costs in memory for two inputs, and that what comes back is the same to the sample.
