<p align="center">
  <img src="docs/lookbook/cover.jpg" alt="Backline, a free and open-source DAW: the arrange window with a full song" width="100%">
</p>

<h1 align="center">Backline: a free, open-source DAW</h1>

<p align="center">
  Record, arrange, edit and mix whole songs on Windows, macOS and Linux.<br>
  Every idea you had on the way is kept, and you can hear it, compare it and bring it back.
</p>

<p align="center">
  <a href="docs/lookbook/Backline-look-book.pdf"><b>Look book (PDF)</b></a> ·
  <a href="https://github.com/ajhrtmn/backline/releases"><b>Test builds</b></a> ·
  <a href="docs/plan.md"><b>Where it's going</b></a> ·
  <a href="#code-signing-policy"><b>Code signing policy</b></a>
</p>

<p align="center">
  <a href="https://github.com/ajhrtmn/backline/actions/workflows/ci.yml"><img src="https://github.com/ajhrtmn/backline/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/ajhrtmn/backline/actions/workflows/nightly.yml"><img src="https://github.com/ajhrtmn/backline/actions/workflows/nightly.yml/badge.svg" alt="Nightly deep tests"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="License: GPL-3.0-or-later"></a>
</p>

Backline is a digital audio workstation (DAW): one program for recording,
MIDI, editing, mixing and exporting music. It costs nothing, has no paid tier,
needs no account and works offline. A song is an ordinary folder with ordinary
WAV files in it.

> **Where it stands.** Backline is in active development and hasn't had its
> first release. What's described here works and is tested on every push. Test
> builds for Windows come out most days; they aren't signed yet, so Windows
> warns about them. Keep copies of work you care about. macOS and Linux:
> [build it](#build-it).

## What you can do with it

### Never lose an idea

![A song's life: Versions along Main, an Alternate beside it, a sketch that was dropped, and a chorus brought back over](docs/lookbook/life-of-a-song.jpg)

![The History lane: every Version of the song above the tracks](docs/lookbook/shots/33-history.jpg)

- **Versions.** Name a moment ("rough mix") and go back to it whenever you
  like. Going back is one undo step, and nothing after it is lost.
- **Alternates.** Try the short intro and the long one side by side, as whole
  songs that share their recordings. A **sketch** is one you mean to throw away.
- **The History lane.** The song's whole life above the ruler. Drag along it
  and see and hear the song as it was.
- **Compare.** What's different between any two, in words and drawn over the
  tracks. Flip between them by ear from the same spot, matched in loudness, or
  hear only the difference.
- **Bring over.** Take just the chorus, a track or a stack from one into
  another. What it replaces stays as a take.

### Record, and choose later

![Recording and takes](docs/lookbook/shots/9-takes.jpg)

- Cycle, punch, pre-roll, count-in and takes. Select a stretch, pick the take
  that's best there, and the joins are crossfaded for you.
- Recording never deletes anything. A take you covered is still there, whole.
- After a crash or a pulled plug, what was recorded is put back in the song.

### Edit quickly

![Editing clips and fades](docs/lookbook/shots/7-close-up.jpg)

- A smart tool that trims, fades, loops and moves by where you point, and slip,
  grid, shuffle and spot modes.
- Clips that follow the song when its tempo changes, with high-quality
  stretching.
- Sections you can move, copy or delete with everything in them, on every track.
- Keymaps for people coming from an editor or an arranger, and every control
  reachable with a finger.

### Mix

![The mixer, with a blend on every plugin and every send in view](docs/lookbook/shots/20-sends.jpg)

- Nested stacks and buses, up to 12 inserts and 8 sends a track, and automation
  with touch, latch, write and trim.
- Blend, gain match and delta listen on every plugin, so louder doesn't fool
  you.
- Stock effects and instruments, all of Airwindows, and your own VST3 plugins
  (and Audio Units on a Mac).
- LUFS and true-peak metering. Bounce in place and freeze that don't move the
  mix.

### Play

- A synth, an electric piano and drums, a piano roll, step input, chord pads,
  and Capture for what you played a minute ago without recording.
- A loop browser for your own folders, heard in your song's key and tempo.
- **No generative AI.** What helps you write music here is rules, hand-made
  libraries and seeded chance. What you make is yours.

## Made to be relied on

![Backline's own limits and what it measures today](docs/lookbook/built-for.jpg)

| Promise | How it's kept |
|---|---|
| Edits don't interrupt the sound | Only what changed is rebuilt; tests play a song through hundreds of random edits and listen for gaps and clicks |
| The audio thread never waits | No allocation, locks or file access there; debug builds trap any that slip in |
| Fast on small machines | Every feature has a time and memory budget that passes or fails in CI. An old Version of a 64-track song shows in about 50 ms and leaves nothing behind in memory |
| Your disk stays yours | What can be made again is kept ready within limits, and the longest unused goes first. Recordings are never cleaned up for you |
| Damaged files don't take it down | Hostile and broken songs, audio and plugin states are part of the tests, with deep fuzzing every night on three systems |
| Private | It sends nothing anywhere unless you ask it to. No account, no telemetry |

Numbers are from the project's own [tests and budgets](docs/testing.md).

## Get it

**Windows 10 or 11, 64-bit.** Take the newest *Session build* from
[Releases](https://github.com/ajhrtmn/backline/releases), unzip it and open
`Backline.exe`. To remove it, delete that folder; settings are in
`%APPDATA%\Backline`. Your songs are wherever you saved them.

**In a browser.** The [web version](web) runs the same core with no install, to
try the editing. It has no sound engine yet.

### Build it

You need Rust (stable), CMake 3.24+, a C++20 compiler (Xcode, Visual Studio
2022, GCC or Clang), and on Linux the JUCE packages listed in
[`ci.yml`](.github/workflows/ci.yml).

```
git clone https://github.com/ajhrtmn/backline && cd backline
git config --global url."https://github.com/".insteadOf "git@github.com:"   # Tracktion's JUCE uses an SSH address
git submodule update --init --recursive
cmake -S . -B build
cmake --build build --config RelWithDebInfo
```

## Everything is a command

Every button sends a line you could type, so a song can be scripted, tested and
undone the same way it's played:

```
backline new "Night Drive.backline"
backline run "Night Drive.backline" track.add audio "Lead Vox"
backline run "Night Drive.backline" bring "Radio edit" --section Chorus
backline help
```

## How it's built

A pure Rust core holds the song and its rules. [Tracktion Engine][te] and
[JUCE][juce] play it. A song is a CRDT document ([Loro][loro]), so its whole
history is in it and work done apart can be put together.

```text
crates/       the core, commands, files, DSP and the window   → crates/README.md
engine/       Tracktion Engine behind Backline's own port     → engine/README.md
app/          the desktop shell: windows, devices, menus      → app/README.md
content/      the explainers shown in the app
tests/        C++ tests and golden files                      → tests/README.md
docs/         plan, architecture, decisions, testing          → docs/README.md
```

More: [architecture](docs/architecture.md),
[decisions](docs/decisions), [how it's tested](docs/testing.md),
[changelog](CHANGELOG.md).

## Take part

Bug reports and ideas are welcome in
[issues](https://github.com/ajhrtmn/backline/issues). For code, read
[CLAUDE.md](CLAUDE.md) first: the rules there are for people and coding agents
alike. AI helps write this software; none of it is in the music.

## Code signing policy

Builds are **not signed**, so Windows and macOS warn about them, and there's no
plan to sign them unless it becomes necessary. If they are: free code signing provided
by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

Who may change, review and approve, what is signed, and the privacy policy are
in [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md). In short: this program
will not transfer any information to other networked systems unless
specifically requested by the user or the person installing or operating it.

## License

Backline's source is free software under the
[GPL, version 3 or later](LICENSE). The desktop app includes JUCE 8, so the app
as distributed is under the [AGPLv3](licenses/AGPL-3.0.txt). Everything it
includes from others is listed in [THIRD_PARTY.md](THIRD_PARTY.md).

[te]: https://github.com/Tracktion/tracktion_engine
[juce]: https://juce.com
[loro]: https://loro.dev
