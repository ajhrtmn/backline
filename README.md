# Backline

A free, open-source DAW for making whole songs: Logic's flow, Pro Tools' edit window, Ableton's performance, with collaboration and in-app version control. It works local-first: every project is an ordinary folder you can open without Backline.

**Status:** M0 (foundation). Not usable for music yet. See `docs/plan.md` for the roadmap and `docs/milestones/` for progress.

## Build

You need:
- Rust (stable)
- CMake 3.24+
- a C++20 compiler (Xcode, Visual Studio 2022 or GCC/Clang)
- on Linux, the JUCE dependencies listed in `.github/workflows/ci.yml`

```
git submodule update --init --recursive   # Tracktion Engine + JUCE, Corrosion
cmake -S . -B build
cmake --build build --config Debug          # Windows: --config RelWithDebInfo
```

Tracktion's JUCE submodule uses an SSH URL. If you don't use SSH with GitHub, run this before the submodule update:

```
git config --global url."https://github.com/".insteadOf "git@github.com:"
```

## License

Backline's source code is GPL-3.0-or-later (`LICENSE`). The desktop app includes JUCE 8, so the app as distributed is under the AGPLv3 (`licenses/AGPL-3.0.txt`). Third-party components are listed in `THIRD_PARTY.md`.
