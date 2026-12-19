# Changelog

## M0 — Foundation (unreleased)

- Repo layout, licenses (GPLv3 sources, AGPLv3 binary because of JUCE 8), ADR template, ADR-0001 (license and stack), ADR-0002 (Loro chosen over Automerge after a spike).
- Rust workspace:
  - `bl-model`: CRDT project with nested scopes, clips, mixer state, per-user undo, Versions and Alternates.
  - `bl-assets`: content-addressed manifest and the readable project folder.
  - `bl-metrics`: real-time-safe metrics, event ring and rotating logs.
  - `bl-bridge`: the `cxx` bridge.
- C++:
  - `backline_engine` (Tracktion Engine + JUCE + bridge).
  - `EditBinder`: one-way CRDT → Tracktion Edit binding with a golden test.
  - Real-time allocation guard and crash reporter.
- App: main window in the Stripline design system (generated token header, embedded fonts), an arrange view of the nested scope tree, the diagnostics panel and `--smoke-test`.
- CI: Rust fmt, clippy, tests and cargo-deny, plus app build, C++ tests and the smoke test on macOS arm64, macOS x86_64, Windows x64 and Linux x64.

## M1 — Engine up (in progress)

- `bl-model` property tests: random multi-peer edit histories always converge to the same well-formed project; the loader never panics on random or damaged bytes.
- `bl-assets::bwf`: read and write the Broadcast WAV `bext` time reference, so files land at the right timeline position in other DAWs (64-bit positions; audio bytes untouched; atomic writes).
- `bl-assets::write_atomic`: crash-safe file writes (temp file, flush, rename), now used by the manifest.
- `bl-project`: the project bundle (CRDT document + readable folder) with create, open, save, rolling autosave (20 kept), a session lock that detects unclean shutdowns, and crash recovery that merges the autosave losslessly.
- ADR-0003: one sample rate per project; files keep their native rate, with converted copies cached in the background.
