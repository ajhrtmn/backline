# Backline — rules for Claude Code

Backline is a free, open-source DAW: Logic's flow, Pro Tools' edit window, Ableton's performance. It is built on Tracktion Engine and JUCE (C++), with the core logic in Rust bridged through `cxx`.

## Sources of truth
- `docs/plan.md` — the merged product plan and milestones M0–M9 (Beta). Read it first.
- `docs/architecture.md` — module boundaries, threads, data flow. Keep it current.
- `docs/decisions/` — ADRs. Record every non-obvious choice with `0000-template.md`.
- `docs/milestones/Mx.md` — what works, what doesn't, and performance numbers per milestone.
- `design/tokens.json`, `design/screens/`, `docs/design/` — the Stripline design system Backline uses, plus Backline's own `accent` (fuchsia, chosen by AJ over brass) for the wordmark, focus, selection and pressed controls. No literal design values in GUI code: use `bl/Tokens.h`, which is generated from the JSON.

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
- **A considered UX pass before and after every milestone.** Before: walk the screens the milestone touches (screenshots of the page and the app), and write what to fix or decide first in `docs/milestones/Mx-ux.md`. After: check what was built against `docs/design/backline-rules.md` and fresh screenshots, fix what you can, and put the rest in the milestone report.
- Stop and report at the end of each milestone.
- **Spend tokens carefully** (AJ, Dec 20, 2026). Check commands print a one-line result plus failures, never whole build logs (filter with `grep`/`tail`). Read only the part of a file you need. Run long builds in the background and wait for their notice instead of polling. Keep reports short.
- **All development happens in Ubuntu (WSL).** On AJ's PC the one checkout is `~/backline` in WSL Ubuntu (from Windows: `\\wsl.localhost\Ubuntu\home\ajhrtmn\backline`). Edit it there, and build, test, commit and push from there; `scripts/wsl-check.sh` (`fast`, `full`, `web`, `app`, `watch`, `ui`, `test <cargo test args>`) runs the checks. Pushes use Windows' Git Credential Manager, so no separate GitHub sign-in. `C:\Sites\Backline-DAW` is an old copy: don't edit or build it. Smart App Control blocks unsigned build outputs on Windows (test programs, `juceaide`, the app), and we never change security settings to get around it. WSL is capped at 3 C++ build jobs (`BL_JOBS`) to stay inside its memory.

## Hardening checklist (every feature, every time)
A feature isn't done until it passes all of these. AJ asked for this on every piece of work, not as a one-off pass.
- **Untrusted input.** Anything read from a project folder, an imported file, the network or a collaborator is hostile until checked: paths stay inside the project (no `..`, no absolute paths, no symlinks out), sizes and counts are bounded before allocating, numbers are finite and clamped (`bl_model::limits`), recursion is bounded or iterative.
- **Fuzz it.** Add a property test that throws random and mutated input at the new parser or loader and asserts it never panics, never hangs, and either works or returns an error. Nightly CI runs these with far more cases.
- **Edge cases.** Empty, one, many and huge; zero-length audio; odd sample rates and channel counts; Unicode, reserved and very long names; the same file twice; undo straight after.
- **Failure injection.** Missing or read-only files, a folder moved or deleted mid-session, a crash at the worst moment (between write and rename), the project open twice. Data is never silently lost: we fail loudly and keep the last good state.
- **No panics across the bridge.** A Rust panic in a bridge call aborts the app. Return `Result`; no `unwrap`/`expect`/indexing on data that came from outside.
- **Performance budget.** State one (e.g. "snapshot of 1,000 tracks < 5 ms") and test it in release mode. Nothing on the audio thread allocates, locks or blocks.
- **Say what was covered** in the milestone report, including what couldn't be tested and why.

## Conventions (the code should explain itself)
- **One job per file and type.** A file that needs "and" to describe it should be two. No `utils`, `helpers`, `manager` or `misc`: name things for what they hold or do (`EditBinder`, `SessionLock`, `safe_file_name`).
- **Where code goes:** song rules → `bl-model`; files and formats → `bl-assets`; anything touching the project folder over time (save, lock, import, cache) → `bl-project`; C++ access → `bl-bridge`; sound → `engine/`; pixels and gestures → `app/`, one view or panel per file pair. New user actions are commands in `bl-commands` (ADR-0004), reached from the GUI through `run_command`, never a new one-off bridge function.
- **Names:** Rust `snake_case` functions, `CamelCase` types; C++ `camelCase` functions, `CamelCase` types, in `namespace bl`. Use the same words everywhere, in code and UI: Version, stack, scope, take, clip, asset (as `docs/plan.md` uses them). `docs/design/glossary.md` is Stripline's, for design-system terms only.
- **Tests are sentences** that state the behaviour: `a_project_cannot_be_open_twice`, `"dev notes write a readable bundle"`. Rust unit tests sit in the file or a `tests.rs` beside it; fuzz and failure tests in `tests/hostile.rs`; budgets in `tests/perf.rs`.
- **Errors** are values with a message a musician could act on ("save the project to a folder before importing audio"), never panics.
- **Comments say why**, not what. Every source file starts with a short header comment saying what it holds; public items get doc comments.
- **Docs travel with code:** when a change alters what a folder does, update its README and, if it has one, its CLAUDE.md in the same commit. Big choices get an ADR.

## Structure notes (cleanups to do, in order)
- `app/src/Main.cpp` (~900 lines) holds the application, menus, timers, file actions, Versions wiring and the smoke test. Split into `BacklineApplication`, `AppMenus`, `ProjectActions` and `SmokeTest` before adding more. Needs CI to verify (can't build C++ locally), so do it as its own commit with screenshots compared.
- `crates/bl-bridge/src/lib.rs` (~800 lines): move the bridge tests to `tests.rs` and group functions by area (`project`, `media`, `versions`, `metrics`) once the command layer replaces per-action functions.
- `crates/bl-model/src/lib.rs`: move snapshot reading (`snapshot_of`, `node_snapshot`, `clip_from_value`) to `snapshot.rs`. (`limits` already moved to `limits.rs`.)
- `crates/bl-project/src/media.rs`: split conversion (`probe`, `resample_file`, the cache) from placing audio in the song (`import_audio`, `add_recorded_take`).

## Build
- Rust: `cargo test --workspace`
- App: `cmake -S . -B build` then `cmake --build build --config Debug` (Windows: `--config RelWithDebInfo`, since JUCE's Debug CRT does not match the Rust library's; the real-time guard is on in both)
- Tests: `build/tests/cpp/[Debug/]BacklineTests`; to refresh goldens, add `--update-golden`
- Smoke: run the app with `--smoke-test`
- Dev loop: leave Backline running while you rebuild; when the build finishes a bar offers "Restart into new build" and you come back to the same song, playhead and view (Ctrl/Cmd+Alt+R does it any time). On AJ's Windows PC local builds are blocked, so this works on the Mac until CI-signed builds exist.
