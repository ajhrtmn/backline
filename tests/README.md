# tests/ — whole-app tests

Rust tests live next to their code in `crates/`. This folder holds the tests
that need the C++ side.

- `cpp/TestMain.cpp`: the bridge round trip, disk sessions (save, crash,
  recover, Save As), the binder golden, session state, dev notes, the
  real-time guard, crash reports and metrics. Run `BacklineTests` from the
  build folder; `--update-golden` rewrites goldens.
- `golden/`: reference outputs that must not drift (`demo_edit.txt` is the
  Tracktion edit the demo song builds).

How to run every layer: [`../docs/testing.md`](../docs/testing.md).
