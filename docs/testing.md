# Testing Backline

Every feature passes the hardening checklist in [CLAUDE.md](../CLAUDE.md)
before it's done. This page says how to run each layer and what it covers.

## Run it

| What | Command | When CI runs it |
|---|---|---|
| Everything in Rust (unit, property, hostile input) | `cargo test --workspace` | every push, Linux, Windows, both Macs |
| Performance budgets | `cargo test --release -p bl-model -p bl-project -p bl-record -p bl-edit -p bl-library -p bl-dsp -p bl-canvas -p bl-stretch -p bl-play -p bl-engine -p bl-web --test perf -- --ignored --nocapture --test-threads=1` | every push, every OS |
| What's held in memory | `cargo test -p bl-project --test memory -- --nocapture` | every push, with everything in Rust |
| Random brings between Alternates | `PROPTEST_CASES=2000 cargo test -p bl-commands --test sequences random_brings` | 64 every push, 20,000 nightly |
| Deep fuzz | `PROPTEST_CASES=20000 cargo test --release --workspace --no-fail-fast` | nightly, three OSes (Windows in two jobs: `bl-project`, and everything else) |
| The hunt: hands that run, press, click and drag anything in the window | `BL_SEED=1 BL_HANDS=100 cargo test -p bl-webui --lib hand_finds`; it prints how to play a fall again, and `BL_TELL=1` says each step | 12 hands every push, 3,000 new ones nightly |
| Memory never given back | `scripts/leaks.sh` (`rust`: bytes counted in the window; `cpp`: every C++ test under the compiler's leak finder) | nightly, Linux |
| Two threads at the same memory, memory that isn't ours, waiting on the audio thread | `scripts/sanitize.sh` (or one of `realtime`, `thread`, `address`), over the recorder, the meters and the engine; needs the nightly toolchain | nightly, Linux |
| Why CI is red, in one screen | `scripts/ci-red.sh` | — |
| Code nothing uses | `scripts/dead-code.py` (a second); what's meant to be there goes in `scripts/dead-code.allow`, with why | nightly |
| Lint and format | `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` | every push |
| Licenses, bans, sources | `cargo deny check licenses bans sources` | every push |
| Security advisories | `cargo deny check advisories` | nightly |
| C++ tests (engine, bridge, binding golden, RT guard) | `ctest` in the build folder | every push, four platforms |
| Some C++ tests, by name | `build/tests/cpp/BacklineTests --only modulators` | — |
| Engine budgets (a fader and a clip move on 64 tracks) | `BL_BUDGET=1 build/tests/cpp/BacklineTests --only budget` (optimised build; `BL_PERF_SLACK=10` in Debug) | every push, four platforms |
| Deep engine fuzz | `BL_FUZZ_CASES=400 build/tests/cpp/BacklineTests --only "any run of edits"`; `BL_FUZZ_SEED` picks the first run | nightly, Linux |
| Bounce and freeze fuzz | `BL_SONGS=40 BL_SEED=1000 build-release/tests/cpp/BacklineTests --only "after any bounce"` (six at once, each with its own `HOME`); a wrong one is printed in as few lines as show it, and `BL_SONG="…; …"` plays that again | 12 songs every push |
| Compare by ear, with real renders | `build/tests/cpp/BacklineTests --only` with a name from `tests/cpp/Hearing.cpp`; `BL_FUZZ_HEARING=4000 BL_FUZZ_SEED=7 … --only "sides meanwhile"` for a longer random run | every push, four platforms |
| Our own engine beside Tracktion's | `scripts/any-song.sh "as Tracktion does" 300 2001` (three minutes, seven processes; the same script takes "after any bounce"). `BL_SONG="…; …"` plays a printed one again | 12 songs and 15 odd corners every push, 300 nightly |
| The same in seconds, while working on it | `mkdir target/tmp/kept`, then `BL_KEEP=$PWD/target/tmp/kept` before the line above, once; then `cargo run --release -p bl-project --example nulls target/tmp/kept [seed …]` as often as you like, without C++ or Tracktion | — |
| What an edit costs and what's heard of it | `BL_MEASURE=1 build/tests/cpp/BacklineTests --only measure` (optimised build, two minutes; `--only "measure tempo"` for just the tempo map) | — |
| A real audio interface: takes that line up, playing at 64 samples | `BL_DEVICE="<its name>" BL_DEVICE_OUT=3 BL_DEVICE_IN=5 build/tests/cpp/BacklineTests --only "real device"`: the first of the two outputs it plays on, and the input that hears that one. On an Apollo 3 and 5 are its VIRTUAL channels, so no cable. Very quiet; the interface goes to 48 kHz and back. `BL_DEVICE_SECONDS` plays for longer | never: by hand, on a quiet machine |
| What a newcomer looks for, and Show Actions on Screen | `cargo test -p bl-webui --lib -- newcomer shown` | every push, with everything in Rust |
| App smoke test + screenshots | `Backline --smoke-test` with `BL_SCREENSHOT_DIR` set | every push, four platforms |

On Windows with Smart App Control on, locally built executables may be
blocked. Run the Rust tests together (`-p bl-model -p bl-assets -p
bl-project`) so cargo reuses builds already allowed, and leave the C++ app
to CI.

## What each layer covers

- **Property tests** (`crates/bl-model/tests/properties.rs`): random edits by
  three collaborators in any order converge; undo/redo; random and damaged
  song bytes and garbage collaborator updates never crash and always read
  back within `bl_model::limits`.
- **Hostile input** (`crates/bl-assets/tests/hostile.rs`,
  `crates/bl-project/tests/hostile.rs`): random and mutated WAV/BWF files,
  asset lists that try to reach outside the project, file names (Windows
  reserved names, invisible direction characters, very long names), absurd
  WAV headers, odd-but-legal formats (8 kHz 8-bit to 192 kHz, 6 channels).
- **Failure injection** (same files): audio deleted mid-session, project
  folder deleted while open, files left by a crash mid-write, read-only
  project, the project open twice, a clock running backwards.
- **Damaged songs** (`crates/bl-project/tests/mending.rs`, ADR-0020): songs made
  by seed, then bytes flipped, files cut off, taken away and swapped, one to
  several times over; each is opened, mended and every repair taken back. None
  may crash, lose what could still be read, or differ after Undo. 60 songs at
  every push, 6,000 others every night (1,000 on Windows); one again with
  `BL_SEED=<it> BL_SONGS=1`. A power cut at every write of a repair is in
  `mend/step.rs`; what nobody plans for (a full disk, names of every kind,
  links, a clock that jumps, a cloud's second copy) in `mend/tests.rs`. The
  windows are pressed with a pointer in `bl-webui/src/app/mending_tests.rs`.
- **"Why can't I hear this?" against the ear** (`crates/bl-engine/tests/silence.rs`):
  random songs with mutes, solos, faders, lanes, sends and clips set against
  each other. The referee knows no rules: it plays a second of the song with
  the track and without it. Told reasons must mean it's silent; mending them
  all must make it heard; mending all but one must not. 300 songs at every
  push, 900 new ones every night; one again, step by step, with
  `BL_SEED=<it> BL_SONGS=1 BL_TELL=1`. Instruments and live inputs can't be
  played there: those rules are settled in `bl-commands/tests/why.rs`.
- **Performance budgets** (`crates/bl-project/tests/perf.rs`): a 1,024-track,
  10,240-clip session built, snapshotted, saved and loaded; edits and undo on
  it; importing and converting a 2-minute take; stamping a 5-minute recording;
  opening a big project with stray files in it.
- **Command sequences** (`crates/bl-commands/tests/sequences.rs`): random
  sequences of real and garbled commands on a small band; after every run the
  song is within limits, saves and loads back exactly, and replaying its
  command log rebuilds the same song. Typed sessions in `tests/commands.rs`.
- **CLI** (`crates/backline-cli/tests/cli.rs`): new, run, script (a failing
  script saves nothing), doctor (healthy, missing files, unsafe asset list,
  crash leftovers left untouched, mending by its own lines and back), and refusing a song open in the app.
- **Explainers** (`crates/bl-explain`): the build refuses a page it can't read;
  `tests/coverage.rs` checks that every setting of every plugin, instrument,
  MIDI FX and modulator has one; the parser is fuzzed.
- **Modulators:** the same sound at any buffer size, after jumps and in a
  freeze (`bl-dsp/src/modulate_tests.rs` and the C++ tests); every instrument
  with all its modulators on under a jumble of notes leaves none stuck.
- **Web page** (`web/test/smoke.mjs`): the core runs commands, and the canvas
  GUI starts and draws (`self_test`), which catches what only a browser lacks.
- **Library** (`crates/bl-library/tests`): scanning, moved, changed and
  deleted files, a missing drive, damaged `library.json` and `index.db`,
  starring and removing during a scan; 20,000 files searched in `perf.rs`.
- **Audio formats** (`crates/bl-assets/tests/formats.rs`): the same sounds as
  MP3 and CAF line up; Apple's own encoder on the CI Macs; damaged files of
  every kind never crash the reader or make it ask for more than 64 MB at
  once (the test watches every memory request). FLAC and OGG have only been read as
  damaged files so far, not yet as good ones.
- **Previews** (`bl-dsp/src/preview.rs`, `bl-bridge/src/preview.rs`,
  `bl-bridge/src/canvas.rs`): on the bar, in time for hours, and sample for
  sample what the drop places; a C++ test checks they aren't in renders.
- **Strips, patches and templates** (`bl-templates/tests`,
  `bl-commands/tests/templates.rs`, `bl-library/tests/templates.rs`): saved
  from one song and used in another, hostile and damaged files, names that
  try to leave the folder, replacing keeps the old copy.
- **Start page** (`bl-webui/src/app/saved.rs`, `bl-bridge/src/sounds.rs`, the
  smoke test): keys, search, hostile recent songs, a song made from a
  template plays in the engine, a failed one leaves no folder.
- **Edits while it plays** (`tests/cpp/KeepsPlaying.cpp`,
  `crates/bl-play/src/steps_tests.rs`, and `tests/hostile.rs` there: random
  commands, the song worked out from the last one against one worked out from
  nothing): after any run of random edits, undo,
  redo, Versions and low latency switches the engine is the same as one built
  from nothing; a tone through a compressor, a reverb or a delay is the same
  sample for sample while everything else is edited (and a full rebuild fails
  that test, so it can hear); a take whose input counts up one step a sample
  has none lost or repeated after 32 edits; no allocation on the audio thread
  while edits go in; bypass and low latency mode checked by when a sound is
  first heard; missing files, another song, unknown recording tracks.
- **Golden files** (`tests/golden/`): the demo song builds the same Tracktion
  edit on every platform. `reference_song.txt` holds the tempo map's sample
  positions, worked out in exact fractions by `reference_song.py`, which
  shares no code with Backline. `m5/` holds two songs saved by M5's code and
  what its engine was given for them.
- **Tempo and meter map (M6 piece 3):** the map (`bl-model`), Tracktion's
  own times, the click, clips and notes heard in a real render
  (`tests/cpp/TempoMap.cpp`) all agree with the reference song to the sample.
  Hostile maps, 10,000 changes, two people editing at once
  (`bl-model/src/place/tests.rs`), M5's songs (`bl-bridge/src/m5_tests.rs`).
  Tempo, meter and follow edits are in both edit fuzzers.
- **Stretching (M6 piece 4):** `bl-stretch/tests` (clicks on the grid at 130
  and along a ramp, pitch in cents, exact lengths for random maps and sounds,
  stopped anywhere), `bl-project/src/copies/tests.rs` (order, cancelling, a
  full disk, a cleared cache, the limit, a broken stretcher; random runs of
  all of it), `bl-play/src/dress.rs` (quick pieces add up to the clip) and
  `tests/cpp/Following.cpp`: the same clicks heard from the engine, a new
  tempo while playing (no silence, no step larger than the tone's own), a
  freeze that refuses quick copies. That last file plays in real time and
  makes real copies, so it takes about a minute.

- **Plugins that misbehave (alpha piece 6):** `tests/cpp/Misbehaving.cpp` starts a copy of the test
  program (`--misbehave <how> <moment> <folder>`) in which an installed plugin crashes, aborts or hangs as it
  loads, gets its settings, gets ready, plays, is asked for its settings, opens its window or is closed; then
  the test is the restart. Also: a crash on a thread of its own, in a library of its own
  (`CrashesByItself.c`), so the stack has to say whose; Backline ended by force; lies about delay, tail and
  sound. The hang watch runs ten times faster there. Which plugin is blamed, for every cut and every changed
  byte of a run's file: `crates/bl-library/src/blame_tests.rs`. The windows: `app/src/SmokePlugins.cpp`.
- **Recording troubles (alpha piece 5):** `tests/cpp/Troubles.cpp` causes each one on purpose with
  made-up interfaces (`MadeUp.h`): unplugged in a take and under a playing song, with and without
  word from the system, plugged in again, taken by another program, set to another rate, stuck,
  asleep, silent, too loud, late. After each the next take works and you hear yourself. Below it
  the rules, pure: `bl-record` `watch.rs` and `device.rs` (random devices coming and going), a
  drive pulled out (`tape/tests.rs`). By hand: `docs/milestones/alpha-by-hand.md`.
- **Recording, cycle and punch (M6 piece 5):** `tests/cpp/Taking.cpp` feeds
  the engine's output back into its input, 356 samples late, from a file in
  which every sample says where it belongs; so each take is checked sample
  by sample against the song. Eight passes, a tone and a hit across the
  cycle's end, a punch by hand, the punch range alone and in a cycle, two
  dozen random punches and jumps, a cycle shorter than a block, a tempo
  change inside the cycle and one made meanwhile, a full disk, a folder as a
  crash leaves it, blocks that take too long, a device that stops, and eight
  tracks at 64 samples with every allocation on the audio thread counted.
  Below it: `bl-record` (random songs and punches against a slow, obvious
  version, a slow and a full disk, a journal cut anywhere),
  `bl-model/src/takes/tests.rs`, `bl-project/src/recording/` and
  `bl-commands/tests/sequences.rs`, which records between random commands.
  Several inputs at once, each on its own track; monitor switches at random
  moments of a take (`monitored` in the same file).
- **Waveforms:** `bl-edit/src/overview.rs` (against looking at every sample),
  `bl-project/src/waves.rs` (damaged and forged kept files, a missing sound,
  a cache that can't be written, closing in the middle) and
  `bl-webui/src/waves.rs` (height and place, gain, fades, loops, stretches,
  each sample close in, nothing done twice, 400 random clips and views).
- **Comping:** `tests/cpp/Comping.cpp` compares 50 joins with a perfect
  crossfade worked out from the takes. Its takes come in as the app brings them, so one at
  another rate plays from its copy at the song's: Tracktion's own resampler
  is up to 0.025 off. Below it: `bl-model/src/comp/tests.rs` (random comping,
  tempo changes, undo, two people at once: no take is lost or changed),
  `app/take_tests.rs` and `app/fade_tests.rs` in `bl-webui` (dragged and
  clicked with real events; 200 takes cost only the lanes on screen).
- **Automation (M6 piece 7):** `tests/cpp/Automating.cpp` plays lanes at 32,
  512 and 2,048 samples, from the middle and in a freeze, and compares them
  sample for sample; nulls our fader against Tracktion's; looks for a click
  in a full-range jump; checks that Tracktion's effects, Airwindows and a
  pretend installed plugin follow, and that a lane waits for a missing one.
  `AnyEdit` draws lanes between its other edits. Below it: `bl_dsp`'s curve
  (every shape, strange numbers, blocks of any size, looked at from anywhere),
  `bl-model` (NaN and 20,000 points, undo, two people),
  `bl-commands/tests/sequences.rs`, and
  `app/auto_tests.rs` in `bl-webui`, where a random hand clicks, drags,
  types and undoes in open lanes. Budgets: `bl-dsp` and `bl-canvas`
  `tests/perf.rs`, and "budget: 64 tracks" with `BL_BUDGET=1`.
- **Writing automation (M6 piece 8):** `tests/cpp/Writing.cpp` has a scripted
  hand ride a fader in touch, latch, write and trim in the real engine, and
  compares what plays afterwards with where the *hand* was, step by step (not
  with what was heard then: the fader comes 5 ms after a hand). Then it
  plays on with no hand and checks that the lane has the same points. Also a
  knob in a pretend installed plugin's window, Tracktion's own settings, and
  "whatever is done mid-write": random hands with stops, jumps, cycling, undo
  and deleted tracks, `BL_FUZZ_WRITING` runs from `BL_FUZZ_SEED`, 1.5 s each in
  real time. Below it: `bl_edit`'s `writing`, `writing/cuts`, `writer` and
  `following` (each compares curves at many places, over random lanes, laws
  and tempo changes), `packed` and `written` in `bl-model` (damaged bytes),
  `bl-commands/tests/sequences.rs` and `app/auto_tests.rs`. Budgets:
  `bl-commands/tests/perf.rs`.
- **Getting around (M6 piece 8a):** `app/around_tests.rs` in `bl-webui` clicks
  and drags the zoom controls, tracks, strips and lane edges with real events,
  and compares with the key, the menu item or `track.move`; a random hand then
  does all of it at window sizes from 1 to 10,000 points.
  `app/inspector_tests.rs` scrolls the inspector past every knob and checks
  that a hand lets go when its control leaves the screen. `usage.rs` has the
  bars' own tests. In the engine, `tests/cpp/Usage.cpp`: a plugin that burns a
  known share of each block, one block that's too long, a gigabyte taken and
  let go, and tracks reordered while they play. Budgets: `bl-canvas`
  `tests/perf.rs`.
- **Blend, cuts and joins (M6 piece 8b):** `tests/cpp/Blending.cpp` plays four
  kinds of plugin, two of them late, at 100 % against no knob (the same bits)
  and at 0 % against the bypassed slot; a delay that changes while it plays,
  is wrong or absurd; NaN at 50 %. `tests/cpp/Cutting.cpp` cuts clips at 1,000
  random places, in files at another rate, stretched, looped, faded and
  crossfaded, and nulls joins against their pieces. Below it: `blend.rs`,
  `matcher.rs`, `parts.rs` (a random cut in a pile of clips leaves the same
  list of what's heard), `join.rs` in `bl-model` and `bl-project` (gaps, muted
  clips, two rates, a full disk, and random piles of cut clips compared
  sample by sample). `AnyEdit` and `sequences.rs` blend, cut and
  join between their other edits. The window: `app/cut_tests.rs` and
  `app/slot_tests.rs`, also with a finger, which is nowhere before it lands.
  Budgets: `bl-dsp` and `bl-commands` `tests/perf.rs`, and "budget: a cut
  through" with `BL_BUDGET=1`.
- **Clicks drawn out (M6 piece 16):** `tests/cpp/Patching.cpp` has the exit
  test in real renders: a click drawn in and smoothed out in a plain clip, one
  at another rate, faded with a gain line, cut through the click, looped and
  moved; a hundred random patches over each other among cuts against the same
  worked out by hand; one drawn while it plays; files gone or broken. Below
  it: `patches/tests.rs` in `bl-model` (against the plain way, frame by
  frame), `patched/tests.rs` in `bl-project` (random drawings, limits, damage),
  `patching.rs` in `bl-play`, `tests/patching.rs` in `bl-commands` (random
  runs with cuts, loops and stretches, undone), `mend.rs` in `bl-dsp`, and
  `hostile.rs` (a patch file with anything in it). The window:
  `app/click_tests.rs`, on a real song in a folder. Budgets: `bl-project`
  `tests/perf.rs`, and "a song with 1,000 patches" with `BL_BUDGET=1`.
- **Our own engine (M6b piece 3):** `tests/cpp/OurEngine.cpp` renders random
  songs with Tracktion and with `bl-engine` and compares every sample: stacks,
  routes, sends, keys, mutes and solos, clips cut, moved over each other, faded,
  looped, drawn on, with gain lines, and our seven plugins set, blended,
  matched, keyed and bypassed. Tracktion's own six (EQ, reverb, delay, chorus,
  phaser, pitch) aren't in it until piece 5. Fifteen songs have what chance
  seldom brings: keys from muted tracks and stacks, busses of busses, 36 busses.
  Below it: `bl-engine/tests/hostile.rs` (routes that change at every block and
  end as a fresh engine does, blocks from 1 to 4,096 frames, late and missing
  sound, NaN, circles, 1,024 tracks), with every request for memory on the
  audio path a panic; `bl-dsp` has a test that a change in the last digit of
  what goes into a plugin is never heard.
- **Sections (M6 piece 10):** `bl-edit/src/sections/tests.rs` has the exit
  test, a song with everything on its timeline that's the same after a section
  goes and comes back, and the same with random stretches moved several times.
  Below it: `bl-model/src/arrange/tests.rs` (whatever the order, every stretch
  plays the samples it played; two people moving one lose no clip) and
  `writing/moved/tests.rs` (any lane comes back). `undo_history.rs` marks and
  moves, `sequences.rs` and `AnyEdit` run `section.*` between their other
  edits, and a tone plays on through them. `tests/cpp/Sections.cpp` is how it
  sounds: the moved part nulls with what it was, away from its edges. The
  window: `app/section_tests.rs`, by drags and by plain taps. Budget:
  `bl-commands` `tests/perf.rs`.
- **Alternates (M6 piece 11):** `bl-project/tests/alternates.rs` has the exit
  test, a stop at every write of a switch, a save and a removal, hostile files
  and lists, and random edits over several Alternates compared with songs kept
  apart. What began in one and ends in another (bounces, recordings, hands,
  plugins' settings): `bl-bridge/src/alternate_tests.rs`. The window:
  `bl-webui` `app/alternate_tests.rs`. The engine: `tests/cpp/Alternates.cpp`
  (a tone plays on through switches; the budget), `KeptStates.cpp`, and every
  other run of "any run of edits" is in a folder and switches between them.
- **Compare (M6 piece 12):** `bl-commands/tests/compare.script` runs every command
  that changes a song and says, after each, exactly what Compare must list;
  `tests/compare.rs` plays it and fails when a command in the registry isn't
  there (or in `CHANGES_NO_SONG`, with a reason). After adding a command,
  `BL_SAY=1` prints what Compare says, to read and put in. `tests/common` is
  the other half: it does what the list says to A, by itself, and must get B,
  both ways round (`sequences.rs` for random songs). Songs from M5 are in
  there too. The window: `app/comparing_tests.rs`. Budgets: `bl-commands` and
  `bl-canvas` `tests/perf.rs`.
- **Blocks faster than real ones:** a test that asks for sound as fast as it
  can may outrun the disk, and what Tracktion hasn't read yet is silent.
  `played` in `Stage.h` asks the file cache whether that happened and plays
  it again, out loud.
- **Export:** `tests/cpp/Exporting.cpp` compares the file with what the device
  plays. `render()` in `Harness.h` ignores mutes, so it can't be the measure.
  Its speed budget is for an optimised build: a debug one takes 29 s of the
  20, so set `BL_PERF_SLACK=10` there, as CI does.
- **The C++ tests in parts:** `scripts/cpp-tests.sh` runs four at once (and removes all they wrote but a failure's logs, `target/tmp`), each
  with an empty HOME. `--part 2/4` runs one of them, `--only` some by name.
  A failure is printed as it happens and the other parts stop; `BL_ALL=1` runs
  them all, as CI does.

## When a fuzz test fails

proptest prints the smallest failing input and saves it under
`crates/<crate>/proptest-regressions/`. Commit that file: the case then runs
on every push. Better still, add it as a named regular test next to the fix.
The nightly job uploads those files as an artifact and opens an issue, which
says what fell and how to play it again. Copy the new `cc` lines from the
artifact into the repo's files: until then only the nightly knows them. When
code moves to another crate, its `proptest-regressions` file moves with it.


## Known gaps

- **Moved sections** (M6 piece 10):
  - Two people moving one section at the same moment lose nothing, but each
    clip goes where one of them put it, so the two may mix. For the
    collaboration milestone.
  - A clip that follows the tempo *across a tempo change* is stretched anew
    for its new place. Its beats and loudness are the same, its samples not.
  - A clip that reaches past an edge by a millisecond or less isn't cut. One
    that does so by just that much may come back a sample longer or shorter.
  - A lane's jump that lies just on a 32nd sample may begin 32 samples
    (0.7 ms) later after a move: lanes are read on that grid.
- **Two people at one song** (found Dec 23, 2026; for the collaboration
  milestone, nobody can meet these yet). Both are Loro's (1.21.2), and
  `bl-model/tests/undo_history.rs` allows for them:
  - Undoing an edit inside a track that somebody else has deleted since can
    fail with `OutOfBound`, and goes on failing. The song stays as it is.
  - Tracks two people add to one place at the same moment may change order
    when a Version is restored.
- **Smoke test flakes on Linux under xvfb** (Dec 20, 2026): about 1 run in 8
  hangs while JUCE opens its windows (X "BadAtom" errors; xvfb has no window
  manager), and CI once saw the app killed (exit 137) after the test passed.
  `scripts/smoke.sh` retries a stuck or killed run once, out loud; a failed
  test is never retried. The cause is not found yet.
- `Project::together` takes back a group of edits when one fails, but Loro
  can't clear just the redo stack, so Redo straight after such a failure would
  bring the partial edit back. Callers (`bl-edit`) check a whole plan before
  applying any of it, so this is a last resort, not a path users reach.
- A snapshot after one edit on a 1,024-track, 10,240-clip song takes 1 to
  3 ms (budget 8): clip lists and track settings are kept between snapshots
  and only read again when they change (`bl-model/src/cache.rs`).
- Converting a file to the project's rate holds it in memory; files over
  2 GiB of samples are refused until streaming conversion lands with M2's
  decoders.
- (Closed Dec 21, 2026) RF64/BW64 (WAV over 4 GiB): JUCE writes and reads it; bl-project reads its header and samples itself (`rf64.rs`), as hound can't.
- Links inside a project are tested on macOS and Linux CI only (Windows needs
  Developer Mode to create them).
- (Closed Dec 21, 2026) The metronome plays its whole level, -60 to +6 dB: past the -14..0 dB Tracktion's click volume plays, its own click sounds are written quieter or louder (`EditBinder::setClickSounds`).
- Recording is tested with a device that has no hardware (the smoke test,
  `tests/cpp/Taking.cpp`, and "M6: the transport" in the C++ tests). A real
  interface, its latency and its drivers still need a
  person (M1's device exit tests), with `tests/cpp/Device.cpp`. Playing on an
  Apollo has passed; its recording test hasn't had a real run yet, because
  macOS gave the program that started it no microphone (Dec 27, 2026).
- On runners with no usable OpenGL (`BL_SMOKE_NO_GL=skip`) the smoke test
  skips painting and pictures, out loud; everything else runs, since frames
  are laid out without it.
- WSL's display server crashes when a window with client-drawn borders is
  resized (WSLg 1.0.79). `backline-ui` draws its own frame there instead.
