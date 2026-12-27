# bl-commands — every action as a command

ADR-0004: the GUI, the `backline` CLI, scripts, macros and tests all change a
song by running command lines like these:

```text
track.add stack Drums
track.add audio Kick --in Drums
fader.set "Lead Vox" -3.5
pan.set Snare L20
version.save "rough mix for the band"
audio.import Kick "~/Samples/kick 1.wav" --at 1:02.5
```

`help` lists them all; `help <command>` explains one.

| File | What it holds |
|---|---|
| `lib.rs` | `run`, `Workspace` (a song in memory or in a folder), `Context` (the clock), `Outcome`, errors |
| `syntax.rs` | Splitting a line into words; quoting back |
| `args.rs` | Checking words against a command's spec; numbers |
| `registry.rs` | The command list and `help` |
| `lookup.rs` | Finding tracks by name, path (`Drums/Kick`) or id |
| `time.rs` | Positions as people type them: `2.5s`, `1:02.5`, samples |
| `song.rs`, `tracks.rs`, `mixer.rs`, `versions.rs`, `media.rs` | The commands, by family |
| `alternates.rs` | `alt.*` and `sketch*`: other ways the song could go |
| `compare.rs`, `compare/` | `compare`: what differs between two Versions or Alternates, in words; a Version's summary; the song without a plugin or a setting, to hear the difference (`compare/without.rs`) |
| `sections.rs` | `section.*`: the song's parts, marked and moved |
| `log.rs` | `CommandLog`: what changed, as replayable text |

**Adding a command:** add a `CommandSpec` to the family's `SPECS` with a
usage line, a one-sentence summary and the argument counts and flags; make
it one undo step; give errors a musician could act on; add an end-to-end
test in `tests/commands.rs` a generator case in `tests/sequences.rs`,
and a step in `tests/compare.script` that says what it changes.
Command names are a public surface for scripts: rename only with an alias.

Tests: `tests/commands.rs` (typed sessions), `tests/sequences.rs` (random
command sequences: limits, save/load and log replay hold after every run).
