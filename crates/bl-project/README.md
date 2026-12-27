# bl-project — a song on disk

`ProjectBundle` pairs the document (`bl-model`) with the folder (`bl-assets`)
and is what the app opens.

- **Save/open**: atomic writes of `Project/song.loro` and `assets.json`.
- **Session lock**: an OS file lock on `Project/.session.lock`. A second copy
  of Backline is refused; a crash is detected next time (`OpenReport`).
- **Autosave** every two minutes into `Project/Autosave/`, pruned to the
  newest few; recovery merges an autosave in losslessly.
- **Alternates** (`alternates.rs`, ADR-0015): other documents beside the song's
  own in `Project/Alternates/`, one open at a time, each with its autosaves and
  its undo. Damaged, swapped or foreign files are refused, never overwritten.
- **Media** (`media.rs`): import audio (WAV for now), the per-rate conversion
  cache in `Project/Cache/` (ADR-0003), and recorded takes (named
  "Track take 01", BWF-stamped, placed in one undo step).

- **Mixes** (`mixes.rs`): renders of a song kept in `Project/Cache/Compare/`
  under a fingerprint of what can be heard, readable while they're written, with
  their loudness. For Compare by ear.
- **Patches** (`patched.rs`): draws and smooths clicks out of a clip into small
  files of their own, and reads a recording as a clip with them plays it.
- **Joins** (`join.rs`): writes what's heard of some clips into a new file and
  puts one clip in their place. The old files stay.

Tests: unit tests, `tests/hostile.rs` (damaged files, failure injection),
`tests/alternates.rs` (nothing crosses; stopped at every write; hostile files),
`tests/perf.rs` (budgets; run with `--release -- --ignored`).
