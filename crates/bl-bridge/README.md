# bl-bridge — the door between Rust and C++

The [`cxx`](https://cxx.rs) bridge. C++ sees one opaque `Project` (in memory
or on disk) plus free functions for metrics and logging. Rust owns the logic;
C++ owns the engine and GUI. What's played is worked out in `bl-play`;
`src/song.rs` puts it in C++'s words, a row or its clips when C++ asks.

See [`CLAUDE.md`](CLAUDE.md) for the rules every bridge function follows.
Tests: `cargo test -p bl-bridge` here, and the C++ round-trip tests in
`../../tests/cpp`.
