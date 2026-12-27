# Next: M6 piece 11, Alternates and Sketch

**Model and effort:** Opus 5.6, high. One chat, this piece only; stop and report when it's done.

**State:** M6 pieces 1 to 10, 8a and 8b are built and pushed. 7a (keeps plugin settings from being lost) isn't built: say so in the report, don't build it here. All M6 decisions and ADRs 0009 to 0018 are accepted; don't reopen them.

**First:** look at the last finished CI and nightly on main. Red comes first. Still running: start, and look again before you push. Piece 10 mended a test that was red on Windows (`tests/cpp/Bouncing.cpp`): is it green now?

**Read**
```gw
section docs/milestones/M6.md 11.
section docs/decisions/0015-alternates-and-compare.md decision
section docs/notes.md song
section docs/notes.md bridge
section docs/notes.md screen
```
What goes on screen: item 6 of `docs/milestones/M6-ux.md`. Before writing tests, the subjects `c++`, `waiting`, `random` and `speed` of `docs/notes.md`.

**Where it starts**
- `fork_alternate`, `snapshot_at` and `import` are in `bl-model/src/versions.rs`; only tests use them.
- `bl-project/src/lib.rs` opens, saves, autosaves, locks and recovers one document, and its header says why recovery is a merge. Each Alternate needs all of that.
- The engine takes a new song as a change (ADR-0010), so a switch while playing is an edit that changes much.

**Watch out for**
- An asset used only in another Alternate is still in use: whatever clears files or caches must ask all of them.
- What the window remembers by a track's or clip's id is right in every Alternate; what it remembers of undo and snapshots is not.
- A bounce, a freeze or a take under way belongs to the Alternate it began in.
- New controls follow BL-TCH-01: also by a plain tap.

**Open, not part of this:** touch in the whole desktop window (plan 2v, end); sound under WSLg is about 4 dB too quiet; small jumps at a tempo change; pop-out windows (plan 2r); JUCE assertions from `tracktion_AudioFileCache.cpp:1015` in tests that pass; "Moved sections" in `docs/testing.md`.

**Done when:** the exit test and all tests here pass, it's pushed, CHANGELOG, architecture, M6, testing and notes are true, and this file is written anew for piece 12. The report has measured numbers, what existing work was looked at and why it was used or not, and what AJ can try.
