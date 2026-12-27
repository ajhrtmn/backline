# Next: M6 piece 14, History lane and Bring over

**What it's for:** you can see and hear what's different between two Versions; now you take the parts you want. A lane above the ruler shows the whole life of the song, with a row for each Alternate and a mark for each Version, bounce and export. Scrub it to see and hear the song as it was, and bring over a chorus, a track or a stack. After it: building a song from its best sections (15).

**Model and effort:** Opus 5.6, high. One chat, this piece only.

**State:** M6 pieces 1 to 13, 7a, 8a and 8b are built and pushed.

**First:** the last finished CI and nightly on main. The nightly stays red for `zbus` (RUSTSEC-2026-0724) until accesskit_unix takes zbus 6; ignoring it in `deny.toml` is AJ's to decide.

**Read**
```gw
section docs/milestones/M6.md 14.
section docs/decisions/0015-alternates-and-compare.md decision
section docs/notes.md playing
```
"Compare" and "Compare by ear" in `docs/architecture.md`, under Project folder, when you come to them.

**Where it starts**
- `bl_model::compare`: a `Change` has both sides whole, and a test applies such a list to a song: the way to bring part of one over.
- `bl_model::arrange` and `OnTimeline` know everything in a stretch of the song, also what's cut at its edges.
- `ProjectBundle::in_alternate` reads and writes one that isn't open. `App::heard_pair` and `Project::hear` play any two snapshots.
- Takes (piece 6) are where a clip changed on both sides goes.

**Watch out for**
- One undo step, and nothing on the receiving side is ever lost.
- What only the other side has: its tracks, busses, plugins and their kept settings, another tempo map, routes that would loop.
- A restored Version keeps ids; a copy brought in twice must not have the same one twice.
- Scrubbing: work for the Version you stopped at, not for each one passed. `snapshot_at` isn't free.
- Everything by a plain tap, too (BL-TCH-01).

**Open, not part of this:** renders for listening are untried beside real playback on Windows and a Mac; exports and bounces still use Tracktion's urgent helper threads (`docs/notes.md`, export). 7a and 11 are untried with a real plugin.

**Done when:** the exit test and all tests pass, it's pushed, the docs are true, and this file is written anew for piece 15. The report has numbers, what existing work was looked at and why it was used or not, and what AJ can try.
