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
