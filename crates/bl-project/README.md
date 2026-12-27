# bl-project — a song on disk

`ProjectBundle` pairs the document (`bl-model`) with the folder (`bl-assets`)
and is what the app opens.

- **Save/open**: atomic writes of `Project/song.loro` and `assets.json`.
- **Session lock**: an OS file lock on `Project/.session.lock`. A second copy
  of Backline is refused; a crash is detected next time (`OpenReport`).
- **Autosave** every two minutes into `Project/Autosave/`, pruned to the
  newest few; recovery merges an autosave in losslessly.
- **Media** (`media.rs`): import audio (WAV for now), the per-rate conversion
  cache in `Project/Cache/` (ADR-0003), and recorded takes (named
  "Track take 01", BWF-stamped, placed in one undo step).

- **Joins** (`join.rs`): writes what's heard of some clips into a new file and
  puts one clip in their place. The old files stay.

Tests: unit tests, `tests/hostile.rs` (damaged files, failure injection),
`tests/perf.rs` (budgets; run with `--release -- --ignored`).
