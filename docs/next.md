# Next: M6 piece 10, sections

**Model and effort:** Opus 5.6, medium. One chat, this piece only; stop and report when it's done.

**State:** M6 pieces 1 to 9, 8a and 8b are built and pushed. 7a (keeps plugin settings from being lost) isn't built: say so in the report, don't build it here. All M6 decisions and ADRs 0009 to 0015, 0017 and 0018 (our own Rust engine, piece by piece, from M6b on) are accepted; don't reopen them.

**First:** look at the last finished CI and nightly on main. Red comes first. Still running: start, and look again before you push.

**Read**
```gw
section docs/milestones/M6.md 10.
section docs/notes.md song
section docs/notes.md automation
section docs/notes.md bridge
section docs/notes.md screen
```
Before writing tests, the subjects `c++`, `waiting`, `random` and `speed` of `docs/notes.md`.

**Where it starts**
- Nothing in the model knows sections yet. What lies on the timeline: clips (with fades, crossfades, layers, loops, gain points), notes, takes and comps, lanes (tracks and master), the tempo and meter map, the cycle and punch.
- `range.*` commands and `clip.cut` already cut every track at a place without it being heard; `bl_model::parts` says what's heard of a track. Look there before writing a mover.
- `bounce.rs` is the newest example of one undo step over many tracks, with a refusal that says why.

**Watch out for**
- Hidden tracks still sound: a section moves what's on them too, though a selection leaves them alone unless they're named.
- A frozen track goes stale when its clips move. Moving a section must not quietly drop a freeze.
- Clips store places in samples or beats, depending on whether they follow the tempo; a moved ramp changes both.
- New controls follow BL-TCH-01: also by a plain tap.

**Open, not part of this:** touch in the whole desktop window (plan 2v, end); sound under WSLg is about 4 dB too quiet; small jumps at a tempo change; pop-out windows (plan 2r); JUCE assertions from `tracktion_AudioFileCache.cpp:1015` in tests that pass.

**Done when:** the exit test and all tests here pass, it's pushed, CHANGELOG, architecture, M6, testing and notes are true, and this file is written anew for piece 11. The report has measured numbers, what existing work was looked at and why it was used or not, and what AJ can try.
