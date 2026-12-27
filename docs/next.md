# Next: M6 piece 12, Compare: the list and the picture

**Model and effort:** Opus 5.6, high. One chat, this piece only; stop and report when it's done.

**State:** M6 pieces 1 to 11, 7a, 8a and 8b are built and pushed. All M6 decisions and ADRs 0009 to 0018 are accepted; don't reopen them.

**First:** look at the last finished CI and nightly on main. Red comes first. Piece 11 put new random tests that write files in the nightly's 1,000-case step: did they fit in its time on Windows?

**Read**
```gw
section docs/milestones/M6.md 12.
section docs/decisions/0015-alternates-and-compare.md decision
section docs/notes.md song
section docs/notes.md screen
section docs/notes.md random
```
What goes on screen: items 6 and 7 of `docs/milestones/M6-ux.md`. Before the speed tests, the subject `speed` of `docs/notes.md`.

**Where it starts**
- Two `ProjectSnapshot`s in, a list out. `Project::snapshot_at` gives a Version's; an Alternate that isn't open is read with `ProjectBundle::in_alternate`.
- `on_timeline` in `bl-model/src/arrange.rs` takes a snapshot apart field by field, so a new field doesn't compile until it's handled: do the same here.
- The menu on the song's name (`bl-webui/src/app/alternates.rs`) lists Alternates and Versions: Compare begins there.

**Watch out for**
- Ids are the same on both sides of a fork, and after a restore. Clips cut by a moved section get ids by a rule, so a cut one is found again.
- Automatic Versions are marked (`Version.automatic`); a summary belongs to each, also in older songs that have none.
- It has to work in the web page: nothing of it in the C++ or in `bl-project`.
- What a comparison shows is of one moment; an edit, an undo or a switch makes it another.
- New controls follow BL-TCH-01: also by a plain tap.

**Open, not part of this:** touch in the whole desktop window (plan 2v, end); sound under WSLg is about 4 dB too quiet; small jumps at a tempo change; pop-out windows (plan 2r); JUCE assertions from `tracktion_AudioFileCache.cpp:1015` in tests that pass; "Moved sections" in `docs/testing.md`; 7a and 11 not yet tried with a real installed plugin.

**Done when:** the exit test and all tests here pass, it's pushed, CHANGELOG, architecture, M6, testing and notes are true, and this file is written anew for piece 13. The report has measured numbers, what existing work was looked at and why it was used or not, and what AJ can try.
