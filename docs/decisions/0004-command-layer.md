# ADR-0004: Every action is a command; the GUI is one client

- Status: accepted
- Date: 2026-12-19

## Context

AJ: "kinda like rhino3d on the mac, everything should almost be able to be done
in a cli ... all GUI interactions are just functionally changing numbers."

Backline is mostly shaped this way already: the song lives in the Rust core
(`bl-model`, `bl-project`) and the C++ GUI calls bridge functions such as
`add_node`, `set_fader_db`, `import_audio` and `restore_version`. But those are
ad hoc: no names a person can type, no shared argument parsing, no log, and
anything the GUI does still has to be tested through the GUI.

Rhino shows the payoff: every button runs a named command, the command line
accepts the same commands, and macros and scripts are just command lists.

## Decision

Add a **command layer** in a new crate, `bl-commands`, between every client and
the model:

- Each user-visible action is a named command with typed arguments, e.g.
  `track.add audio "Vox" --in Drums`, `fader.set Vox -3.5`,
  `clip.move a-1f3c 96000`, `version.save "rough mix"`,
  `version.restore "rough mix"`, `transport.play`.
- Commands parse from text and from structs, validate (using `bl_model::limits`),
  run as **one undo step**, and return a result or a readable error. They never
  panic.
- Tracks and clips can be named by id or by name (ambiguous names are an error
  that lists the matches).
- The registry describes itself (`help`, argument types, ranges), which feeds
  the CLI's help, the command palette and the docs.
- Every client goes through it: the GUI (buttons, keys, menus and the future
  command palette), a `backline` CLI, scripts and macros, tests and the fuzzer.
- A session can keep a **command log**. Replaying it on the same starting song
  gives the same song. That covers bug reports ("attach the log"), teaching
  (play back how a mix was built step by step), and regression tests.

Engine-only actions (play, record, meters) are commands too, so the CLI can
drive a headless engine for render and performance tests.

The `backline` CLI (a Rust binary, no GUI) starts with:

- `backline run <project> <command...>` and `backline script <project> <file>`
- `backline doctor <project>`: check the asset list, re-hash files, find unsafe
  paths or links, report a stale lock, and clear or rebuild the cache
- `backline info <project>`: tracks, clips, Versions, sample rate
- `cargo xtask fuzz --cases N` and `cargo xtask perf` for the hardening suite

## Consequences

- Anything the GUI can do can be tested and fuzzed headlessly: random command
  sequences, then check invariants (snapshot is sane, save/load round-trips,
  undo returns the exact earlier state).
- The GUI gets thinner: a fader drag sends `fader.set` (coalesced into one undo
  step while the mouse is down).
- Every new feature now also needs a command name, argument types and help
  text. That is the price, and it's also what keeps features testable
  (see the hardening checklist in CLAUDE.md).
- Real-time paths stay out of it: the audio thread never parses commands.
  Parameter automation and meters keep their lock-free paths.
- Command names are a public surface for scripts. Renames need an alias.
