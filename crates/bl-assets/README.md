# bl-assets — files you can see

A project is an ordinary folder (`Audio Files/`, `MIDI Files/`, `Samples/`,
`Bounces/`, `Lyrics & Notes/`, `Project/`). This crate keeps its asset list
(`Project/assets.json`): a stable id → content hash (BLAKE3) and path, so the
same audio imported twice is stored once and files can be renamed without
breaking clips.

- `ProjectFolder`: create/open, import (dedupes), rename, verify (missing or
  changed files), `resolve` (refuses links).
- The asset list is untrusted: every entry must be a plain relative path
  inside its folder, or the project is refused (`BadManifest`).
- `safe_file_name`: turns any text into a name every OS accepts.
- `write_atomic`: temp file, flush, rename: a crash leaves old or new, never torn.
- `kept`: small files named by their content (plugin states, drawn-out clicks),
  checked when they're read.
- `bwf`: read and write the Broadcast WAV `bext` chunk (timeline position) by
  streaming, so other DAWs place our files correctly.

Tests: unit tests in each file, `tests/hostile.rs` for fuzzing.
