# Backline — rules for Claude Code

Backline is a free, open-source DAW: Logic's flow, Pro Tools' edit window, Ableton's performance. It is built on Tracktion Engine and JUCE (C++), with the core logic in Rust bridged through `cxx`.

Keep this file under 1,500 tokens. Long documents are read by section: `gw outline <file>`, `gw section <file> <words>` (or from one heading to the next).

## Where things are
- `docs/next.md`: what the next chat does. `docs/notes.md`: traps by subject; read yours before you start.
- `docs/plan.md`: the product plan and milestones. `docs/milestones/alpha.md`: the milestone we're in; `Mx.md`: the others, with results. `docs/decisions/`: every non-obvious choice.
- `docs/architecture.md`: boundaries, threads, data flow. `docs/testing.md`: how each thing is tested.
- `docs/ways-of-building.md`: design, conventions and the hardening checklist in full.
- `design/tokens.json`, `design/themes.json` (the other themes), `design/screens/`, `docs/design/`: the look. No design values in GUI code: use `bl/Tokens.h`, generated from the JSON. `accent` is fuchsia (AJ; to be toned down, alpha 8s).

## Hard rules
- **Safety, security and privacy first** (plan §0). Nothing goes online without the user saying so, sharing sends the least that does the job, nothing from outside is trusted, no home-made cryptography.
- **Licences:** our code is GPL-3.0-or-later; the app binary is AGPLv3 because of JUCE 8 (ADR-0001). A new dependency: check its licence, add it to `THIRD_PARTY.md`, keep `cargo deny check` green.
- **Stripline** is another product with another licence: loaded as a plugin, never compiled in.
- **Audio thread:** no allocation, locks, logging, I/O or panics. From C++, only `rt_*` bridge functions. Debug builds trap allocations in `bl::rt::ScopedNoAlloc`.
- **The Loro document is the source of truth.** Change it and let `EditBinder` mirror it; never edit the Tracktion Edit directly.
- **No generative AI in anything musical:** rules, hand-made libraries, seeded chance. `deny.toml` bans ML inference crates.
- **Original designs only:** no copied layouts, faceplates, names or trade dress.
- No panic crosses the bridge: return `Result`, no `unwrap`, `expect` or indexing on data from outside.
- `main` keeps building on all four CI targets. Songs from every earlier version open and keep their positions.

## Where code goes
Song rules → `bl-model`, `bl-edit`; what is played of a song → `bl-play`; user actions → commands in `bl-commands` (ADR-0004), never a one-off bridge function; files and formats → `bl-assets`; the project folder over time → `bl-project`; C++ access → `bl-bridge`; sound → `engine/`; pixels and gestures → `bl-webui`, `app/`. Dependencies point inward: adapters → commands → model. JUCE and Tracktion types stay in `engine/` and `app/`.

## Conventions
Same words in code and on screen: Version, stack, scope, take, clip, asset. Tests are sentences (`a_project_cannot_be_open_twice`); fuzz and failures in `tests/hostile.rs`, budgets in `tests/perf.rs`. Errors say what a musician can do about it. A header comment says what each file holds. A folder's README changes with its code.

## Hardening checklist (every feature, every time)
Hostile input, random runs, edges, failures, no panics across the bridge, a speed budget, and the report says what was covered. In full: `docs/ways-of-building.md`.

## How to work
- One piece at a time, in order; stop and report at its end. The next one in a new chat, unless it builds on this one and the history is still short. A look at the screens before and after each milestone (`Mx-ux.md`). Every feature is easy on the first day and has no ceiling for a professional (plan §2a's table).
- A piece ends with: its exit test and every test here green, pushed, CHANGELOG and docs true, `docs/next.md` written for the next. Run each suite once on the final code, not in parts and whole.
- Don't wait for CI or start the nightly: they run on their own, and the report says "CI still running". Red there is the next chat's first job.
- Everything happens in WSL, `~/backline` (`C:\Sites\Backline-DAW` is an old copy). Never change Windows' security settings; Windows is tested on CI.
- `scripts/wsl-check.sh`: `changed` while working, `fast` or `app` before a commit; also `full`, `web`, `watch`, `ui`, `test <args>`. C++ by hand: `--parallel 2`. App alone: `scripts/smoke.sh <app>`. New `unsafe`, threads or `rt_*`: `scripts/sanitize.sh`. CI red: `scripts/ci-red.sh`.
- A kind of mistake that got past us twice gets a tool, a test or a check, not a reminder (the list: `docs/ways-of-building.md`, "The tools of the trade").
