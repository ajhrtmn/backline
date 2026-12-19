# Backline

[![CI](https://github.com/ajhrtmn/backline/actions/workflows/ci.yml/badge.svg)](https://github.com/ajhrtmn/backline/actions/workflows/ci.yml)
[![Nightly deep tests](https://github.com/ajhrtmn/backline/actions/workflows/nightly.yml/badge.svg)](https://github.com/ajhrtmn/backline/actions/workflows/nightly.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

A free, open-source DAW for making whole songs: Logic's flow, Pro Tools' edit
window, Ableton's performance, with collaboration and git-style Versions built
in. It's local-first: every project is an ordinary folder you can open without
Backline.

![The arrange view with an imported clip and the diagnostics panel](docs/images/arrange.png)

**Status:** M1 in progress (projects on disk, audio import, Versions, warm
restart, recording groundwork). Not usable for music yet. See the
[plan](docs/plan.md) and [milestones](docs/milestones).

## What's different

- **Versions**: name a point in your song ("rough mix for the band"), go back
  to it, never lose the others. Restoring is one undo step.
- **Readable projects**: audio stays as normal files in `Audio Files/`,
  stamped with their timeline position so any DAW places them correctly.
- **Collaboration without conflicts**: the song is a CRDT document, so edits
  made offline merge cleanly.
- **Built to teach with**: plain words throughout, with a teaching mode on the
  roadmap.
- **Hardened**: damaged or hostile project files, odd audio formats and
  crashes mid-save are tested on every push. See [testing](docs/testing.md).

## Find your way around

```text
app/          the JUCE desktop app: windows, views, menus      → app/README.md
engine/       Tracktion Engine integration, RT guard, crashes  → engine/README.md
crates/       the Rust core, commands and the `backline` CLI   → crates/README.md
tests/        C++ tests and golden files                       → tests/README.md
docs/         plan, architecture, decisions, testing           → docs/README.md
design/       tokens, fonts and screens from the design system
third_party/  Tracktion Engine (with JUCE) and Corrosion, as submodules
```

How the pieces talk: the song lives in Rust (`bl-model`); the C++ app reads
and edits it only through `bl-bridge`; `EditBinder` mirrors it into a
Tracktion edit for playback. More in [architecture](docs/architecture.md).

## Build

You need Rust (stable), CMake 3.24+, a C++20 compiler (Xcode, Visual Studio
2022 or GCC/Clang), and on Linux the JUCE packages listed in
`.github/workflows/ci.yml`.

```
git submodule update --init --recursive   # Tracktion Engine + JUCE, Corrosion
cmake -S . -B build
cmake --build build --config Debug          # Windows: --config RelWithDebInfo
```

Tracktion's JUCE submodule uses an SSH URL. Without SSH set up for GitHub, run
this first:

```
git config --global url."https://github.com/".insteadOf "git@github.com:"
```

## Use it from a terminal

Everything the app does to a song is a named command, and the `backline`
command line runs them on a project folder (see
[crates/backline-cli](crates/backline-cli)):

```
cargo build --release -p backline-cli
backline new "Night Drive.backline"
backline run "Night Drive.backline" track.add audio "Lead Vox"
backline run "Night Drive.backline" fader.set "Lead Vox" -3.5
backline doctor "Night Drive.backline"
backline help
```

## Try it in a browser

The [web version](web) runs the same core and commands with no install: a
Use view to try things and a Dev view that sketches the whole desktop layout.
CI builds it on every push (download `backline-web` from a run), or build it
yourself with `scripts/build-web.sh`.

## Test

```
cargo test --workspace                                        # Rust: unit, property, hostile input
cargo test --release -p bl-project --test perf -- --ignored   # performance budgets
build/tests/cpp/BacklineTests                                 # C++ (Windows: build/tests/cpp/RelWithDebInfo/)
```

CI runs all of it on Windows, Linux and both kinds of Mac, takes screenshots
of the app, and runs a deep fuzz every night. Details in
[docs/testing.md](docs/testing.md).

## Contributing

Read [CLAUDE.md](CLAUDE.md) first: it holds the rules for people and coding
agents alike (audio-thread rules, licensing, the hardening checklist and code
conventions). Record non-obvious choices as an ADR in `docs/decisions/`.

## Code signing

Windows release builds are signed. Free code signing provided by
[SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/). See
[CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).

## License

Backline's source code is GPL-3.0-or-later ([LICENSE](LICENSE)). The desktop
app includes JUCE 8, so the app as distributed is under the AGPLv3
([licenses/AGPL-3.0.txt](licenses/AGPL-3.0.txt)). Third-party components are
listed in [THIRD_PARTY.md](THIRD_PARTY.md).
