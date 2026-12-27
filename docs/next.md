# Next: M6 piece 15, Song comping

**What it's for:** you can take a chorus from another Alternate. Now build the whole song that way: with the sections as the grid, swipe across the History lane and choose for each one which Alternate it comes from, the way you comp takes. It becomes a new Alternate, and any choice can be changed later. After it: drawing out clicks (16).

**Model and effort:** Opus 5.6, high. One chat, this piece only.

**State:** M6 pieces 1 to 14, 7a, 8a and 8b are built and pushed; README and look book are of piece 14.

**First:** the last finished CI and nightly on main. The nightly stays red for `zbus` (RUSTSEC-2026-0724) until accesskit_unix takes zbus 6; ignoring it in `deny.toml` is AJ's to decide.

**Read**
```gw
section docs/milestones/M6.md 15.
section docs/decisions/0015-alternates-and-compare.md decision
```
"History and Bring over" in `docs/architecture.md`, under Project folder, when you come to it.

**Where it starts**
- `bl_edit::bring` with `Part::Section` is one choice: it finds the section here by id or name, makes room or takes bars out, and is one undo step.
- `app/history.rs` has the lane, its rows and columns, and `Spot`, a mark of any Alternate.
- `ProjectBundle::song_at` reads any moment without opening it; `look_at` an Alternate that's closed.

**Watch out for**
- Remember for each section where it came from, so a choice can be changed: in the song, so that Undo and an Alternate's copy know it too.
- Bringing the same section again after another choice: what the last one brought isn't yours, so it needn't become a take each time. Decide it, and say so in ADR-0015.
- Joins between sections from two Alternates: a brought recording goes on past its edge for a join's crossfade, but where bars were taken out there's a plain cut.
- Everything by a plain tap, too (BL-TCH-01): a swipe is the quick way, not the only one.

**Open, not part of this:** one silent end of the C++ tests' part 2 is unexplained (`docs/notes.md`, C++ tests). Compare lists a track brought from elsewhere as another track, though `Kin` knows it. The lane, Compare by ear, 7a and 11 are untried with a real plugin.

**Done when:** the exit test and all tests pass, it's pushed, the docs are true, and this file is written anew for piece 16. The report has numbers, what existing work was looked at and why it was used or not, and what AJ can try.
