# bl-bridge — agent notes

- **A panic here aborts the app.** Every function that can fail returns
  `Result` (C++ gets a `rust::Error` exception). No `unwrap`, `expect` or
  indexing on anything that came from C++ or disk.
- **`rt_*` functions are the only ones the audio thread may call.** They must
  not allocate, lock, log or do I/O. Add one only with a matching `bl-metrics`
  `rt_*` function.
- Keep types flat (`BridgeClip`, `BridgeVersion`, `NodeRow`): plain fields,
  no lifetimes, no Rust enums across the boundary.
- New actions are `bl-commands` commands, reached through `run_command`; the bridge
  doesn't grow one function per action any more.
- Every new function gets a Rust test here and a call in `tests/cpp`.
