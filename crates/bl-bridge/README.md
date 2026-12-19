# bl-bridge — the door between Rust and C++

The [`cxx`](https://cxx.rs) bridge. C++ sees one opaque `Project` (in memory
or on disk) plus free functions for metrics and logging. Rust owns the logic;
C++ owns the engine and GUI.

See [`CLAUDE.md`](CLAUDE.md) for the rules every bridge function follows.
Tests: `cargo test -p bl-bridge` here, and the C++ round-trip tests in
`../../tests/cpp`.
