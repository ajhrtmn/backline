# bl-model — the song

The whole song is one [Loro](https://loro.dev) CRDT document (ADR-0002), so
collaborators can edit offline and merge without conflicts, and history is
free.

- **Scopes**: tracks and stacks form a movable tree. Summing and folder
  stacks hold tracks and more stacks, up to `limits::MAX_DEPTH`.
- **Clips** point at assets by id; audio never goes in the document.
  `patches.rs` says which of a recording's frames a clip plays from a small
  file instead (a click drawn out).
- **What's heard of overlapping clips:** `layout.rs` (which clip wins, and the
  crossfades), `parts.rs` (each part with its fades and gain). `join.rs` makes
  one clip of several from it.
- **The song in another order:** `sections.rs` (its named parts), `arrange.rs`
  (stretches of it moved, copied, left out or put in, with everything in
  them, and `OnTimeline`, the list of what that is).
- **Undo** is per user: you undo your own edits, not a collaborator's.
- **Versions** (`versions.rs`) are named points in history you can restore;
  restoring is one undo step and never loses a Version. Those Backline makes
  by itself are marked `automatic`. The same file forks an Alternate off, and
  tells whose a document is.
- **What's different** between two snapshots: `compare.rs`. A new field in the
  song has to be handled there, or it doesn't compile.
- **What can be heard** of a snapshot, as text for a fingerprint: `sound.rs`,
  with the same rule. `Without` there is the song without one plugin or setting.
- **Limits** (`limits`): every value is refused when set if it isn't a
  number, and clamped when read, so a damaged or hostile document only ever
  shows the app sane data.

Read `ProjectSnapshot` for what the GUI sees, `Project` for every edit.
Tests: `src/tests.rs` (rules), `tests/properties.rs` (merges converge; damaged
input is safe).
