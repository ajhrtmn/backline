# Next: M6 piece 16, Drawing out clicks

**What it's for:** a recording has a click in it: a lip, a bad cable, a cut in the wrong place. Zoom in until the wave is a line, draw over the click with the Pencil, or have it smoothed for you, and it's gone. The recording itself is never touched, and it can be taken back any time. After it: closing M6 (17).

**Model and effort:** Opus 5.6, high. One chat, this piece only.

**State:** M6 pieces 1 to 15, 7a, 8a and 8b are built and pushed.

**First:** the last finished CI and nightly on main. The nightly stays red for `zbus` (RUSTSEC-2026-0724) until accesskit_unix takes zbus 6; ignoring it in `deny.toml` is AJ's to decide.

**Read**
```gw
section docs/milestones/M6.md 16.
section docs/notes.md export
```

**Where it starts**
- `bl-webui/src/waves.rs` and `bl_edit::peaks` draw the wave down to single samples; the Pencil (`edit.rs`) draws gain lines and notes so far.
- `bl_project::copies` makes other sounds of a file and has the engine play them in its place: the likely way for a patched one.
- `Clip::source_at` says which sample of the file is heard.

**Watch out for**
- Where a patch lives: on the clip or the file. A split, a loop, a take and a brought section have to keep it. A new field in `Clip` doesn't compile until Compare, `write_sound` and the rest know it.
- Loro keeps every edit for good: drawn samples belong in a file beside the song, named by its content, as plugin states are.
- A stretched or converted copy is made of the patched sound, and a freeze or a kept render has to know it changed.
- By a plain tap, too (BL-TCH-01), and with a finger at sample zoom.

**Open, not part of this:** v0.1's groundwork waits on the local branch `release-0.1` (development first, says AJ); its fix for Windows builds without Microsoft's runtime files is worth having sooner. One silent end of the C++ tests is unexplained (`docs/notes.md`). The lane, Bring over, comping and Compare by ear are untried with a real plugin.

**Done when:** the exit test and all tests pass, it's pushed, the docs are true, and this file is written anew for piece 17. The report has numbers, what existing work was looked at and why it was used or not, and what AJ can try.
