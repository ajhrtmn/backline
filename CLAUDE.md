# Backline — rules for Claude Code

Backline is a free, open-source DAW: Logic's flow, Pro Tools' edit window, Ableton's performance. It is built on Tracktion Engine and JUCE (C++), with the core logic in Rust bridged through `cxx`.

## Sources of truth
- `docs/plan.md` — the merged product plan and milestones M0–M9 (Beta). Read it first.
- `docs/architecture.md` — module boundaries, threads, data flow. Keep it current.
- `docs/decisions/` — ADRs. Record every non-obvious choice with `0000-template.md`.
- `docs/milestones/Mx.md` — what works, what doesn't, and performance numbers per milestone.
- `design/tokens.json`, `design/screens/`, `docs/design/` — the Stripline design system Backline uses. No literal design values in GUI code: use `bl/Tokens.h`, which is generated from the JSON.

## Hard rules
- **Licenses:** our code is GPL-3.0-or-later; the app binary is AGPLv3 because of JUCE 8 (ADR-0001). Check every new dependency's license, add it to `THIRD_PARTY.md`, and keep `cargo deny check` green.
- **Stripline** is a separate product with a different license. It is only loaded as a plugin, never compiled in. Say "Stripline" for the plugin and "Backline" for the DAW.
- **Audio thread:** no allocation, locks, logging, I/O or panics. From C++, only `rt_*` bridge functions. Debug builds trap allocations inside `bl::rt::ScopedNoAlloc`.
- **The CRDT document is the source of truth.** Never edit the Tracktion Edit directly for project state; change the document and let `EditBinder` mirror it.
- **No generative AI in anything musical.** Use rules, hand-authored libraries and seeded deterministic transforms. `deny.toml` bans ML inference crates.
- **Original designs only:** no copied layouts, faceplates, names or trade dress from other products.
- Keep main building on all four CI targets. Small commits, clear messages.

## How to work
- Follow the milestones in order. Each one ends with: CI green on all four targets, the app launches (`--smoke-test`), tests pass, CHANGELOG updated, `docs/milestones/Mx.md` written.
- Stop and report at the end of each milestone.
- Windows dev note: Smart App Control on AJ's PC blocks unsigned build outputs (JUCE's `juceaide`, our app), so the C++ side is built and run in CI. Rust builds and tests run locally.

## Build
- Rust: `cargo test --workspace`
- App: `cmake -S . -B build` then `cmake --build build --config Debug` (Windows: `--config RelWithDebInfo`, since JUCE's Debug CRT does not match the Rust library's; the real-time guard is on in both)
- Tests: `build/tests/cpp/[Debug/]BacklineTests`; to refresh goldens, add `--update-golden`
- Smoke: run the app with `--smoke-test`
- Dev loop: leave Backline running while you rebuild; when the build finishes a bar offers "Restart into new build" and you come back to the same song, playhead and view (Ctrl/Cmd+Alt+R does it any time). On AJ's Windows PC local builds are blocked, so this works on the Mac until CI-signed builds exist.
