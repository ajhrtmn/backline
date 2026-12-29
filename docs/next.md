# Next: green again, then M6b piece 4 (automation, tempo and instruments in our engine)

**What it's for:** M6b makes the web page a real, free studio. Our own engine plays recordings through the whole mixer, the same as the desktop. Piece 4 teaches it automation on every setting, tempo changes, instruments, the metronome, the cycle, and edits while it plays. Then it plays any song made with our own plugins. Piece 5 adds our own EQ, reverb and four more; in piece 7 the page plays.

**Model and effort:** Opus 5.6, high.

**State:** piece 3 is closed. Dec 28 added the typing button and keys on screen, a level in every track header, DELAY in the bar, painting only what changed, and the Windows app as a download. All of it is on main (`c61598f`), green here and on CI's Windows and Linux.

**First, the reds** (CI run 52405466241, nightly 52352364109):
1. **Both Mac apps:** "the playing window is painted right" finds 712 pixels off by at most 3 of 255 (arm64) and 8 by at most 5 (Intel). Linux finds none. So small that it may be the driver's rounding at an area's edge, but nobody has checked: see where they lie before giving the test a tolerance (`crates/bl-canvas/src/painter.rs`, `checkPainting`).
2. **Intel Mac:** `twenty_thousand_files_are_searched_as_you_type`: every filter at once took 374.6 ms. Nothing in `bl-library` changed: compare with earlier runs first.
3. **Nightly, both systems, before that day's work:** `random_brings_never_lose_anything` (`bl-commands/tests/sequences.rs:1160`): bringing the same stretch twice brings something again. Songs with four empty clips on Keys do it, one after `song.tempo 1e308`. The inputs are in the run's `proptest-regressions` artifacts.

**Ask AJ:** did the Windows app take the typing delay away (they felt 650 ms; 280 are explained)? Does the window resize? From January 3: is the song still on their iPhone at https://ajhrtmn.github.io/backline/ ("Song", "Here before")? Into ADR-0019.

**Read**
```gw
section docs/milestones/M6b.md 4.
section docs/decisions/0018-our-own-engine.md Decision
section crates/bl-engine/README.md bl-engine
section crates/bl-play/README.md bl-play
section docs/notes.md Our engine beside Tracktion's
```

**Done when:** main and the nightly's tests are green, then the exit test of piece 4. The report has the worst null of the 300 songs, and what an edit while playing costs.
