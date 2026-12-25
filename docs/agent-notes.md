# Agent notes (live, shared between chats)

Short-lived notes between Claude chats working on Backline at the same time.
Read this at the start of a task. Add a section for your task while it runs;
when it ends, move anything lasting into the proper doc (`plan.md`,
`architecture.md`, `testing.md`, the milestone report) and delete your
section. Nothing here is a source of truth: the code and the docs are.

Format: `## <task> (<date>, chat: <short name>)`, then bullets: files you're
changing (so others stay out), traps found, results others can use.

## Who's working where

- Nobody. M6 pieces 1 to 8 and 8a are built (Dec 25, 2026; reports in
  `docs/milestones/M6.md`). Next is 8b, blend, sends and quick cuts (ADR-0014; plan §2v).
  Still open: 7a, a small fix that keeps plugin settings from being lost. One piece per chat, in order; read M6.md's piece and
  its ADR first.
  Still waiting for AJ: the Logic loops licence, and fonts for Chinese and
  Arabic names.

## Finishing M1–M4 (Dec 21, 2026, chat: m4-lead; AJ: "finish all unfinished M4 and previous unfinished work")

In this order; tick each off here as it lands (move lasting notes out at the end):
1. ✓ Installed plugins' state and windows: ADR-0006, built (2467d5f).
2. ✓ MIDI FX in front of installed instruments (4d87db0).
3. ✓ M4 leftovers: clip mute and track on/off (§2m), folded stacks drawing their children's clips (§2p); plus AJ's clip colours (BL-MON-02 amended).
4. ✓ M3 leftovers, engine: sidechain (02467cf), freeze of tracks (f8d497e; stacks left), low-latency mode (9534071), render-ahead ADR-0007 (accepted, built later), gain reduction for master inserts and a new song starting with the master preset (1012050), preset effect sends (1e6151b). Also: plugins reorder everywhere (1012050).
5. ✓ M3 leftovers, stock plugins: Airwindows (`TRACKTION_AIR_WINDOWS`, MIT): 186 effects in the catalogue, insert menu and Plugins tab. Building it the first time needs `--parallel 2` on an 8 GB WSL (its three big sources ran WSL out of memory at 6).
6. ✓ M3 leftovers, editing and meters: clip normalize (5efbb6a), pre/post-fader metering (6dd35d4), later-clip-wins with 10 ms join crossfades, drawn in the edit window, with an engine null test. Left from §2p: crossfade handle drags, linked/unlinked ends, ghost outline while dragging, batch crossfades, crossfades on butting clips (needs media lengths), the 10 ms preference (M5). Clip gain lines now reach the engine (ClipGainPlugin).
7. ✓ (part) M3 leftovers, hardware and settings: the Settings window's audio page (7110f37), soft limits from a machine benchmark (bdd860e). Left for AJ's interface: the hardware insert with Ping, sends to hardware, the hardware page with channel names (§2n): they need spare ins and outs to verify.
8. ✓ M3 leftovers, teaching: modulators (ADR-0008) on the plugins Backline runs itself, and the "what is this doing?" explainers. Left: modulating Tracktion's effects, Airwindows and installed plugins (with automation, M8), macros, micro strips.
9. ✓ M1 gaps: metronome level -60..+6 dB (scaled click sounds), RF64 read in bl-project, the classic window's undo/redo/Versions through commands.
Needs AJ's hardware, not code: M1's device exit tests (an hour at 64 samples, a take in another DAW, a timed crash), real ASIO, real MIDI devices, M4 UX fix 9 (wheel). CLAP hosting waits on JUCE/Tracktion (or a wrapper; ask AJ).

## Performance comes first (AJ, Dec 22, 2026)

- The bar is Logic and Ableton: latency for recording and playback on par,
  also while editing, mixing and working with audio, MIDI and plugins. It
  must be usable as a professional tool, so a missed budget is a failure.
- Be careful with memory and processor time in the GUI, the audio engine, and
  between a move in the GUI and the sound.
- Refactoring code and data structures for this is wanted. So are async work
  and threads where they help; the audio thread never waits for another.
- Update only what changed (the rule is in `CLAUDE.md`, Design): change events,
  shared data, no checking again every frame. Put it in every handoff prompt.
- Before building anything, look for what exists: this repo first, then what
  we already depend on (Tracktion, JUCE, crates), then other open source
  tools that would get there better or faster. Say in the report what was
  looked at and why it was used or not. The licence must fit `deny.toml` or
  GPLv3, and go in `THIRD_PARTY.md`. (AJ, Dec 22, 2026.)
- Measure before and after, and write down misses too. No claim of being as
  good as another DAW without a measurement.

## Common knowledge (prune when no task needs it)

- A new field in `BridgeNode`, `BridgeInsert`, `BridgeClip` or
  `BridgeSettings` stops `bl-bridge/src/steps.rs` from compiling until you
  decide which step carries it. Add it to `EditBinder::describeAll` and the
  edit to `AnyEdit::next` in `tests/cpp/KeepsPlaying.cpp`, or the fuzz test
  can't see it.
- Tracktion, learnt in piece 2: giving an input to a track queues a check
  that *restarts playback* when it runs; `Recorder::start` has it run first.
  A bypassed plugin keeps its delay in the graph. Takes are shifted by the
  graph's delay. An output is kept as the bus's *number*, and
  a folder's output is its first audio track's: `settleOutputs` after any
  track is added, moved or removed. A new order of tracks needs
  `restartPlayback`.
- Tracktion and tempo, learnt in piece 3: between two different tempos it
  rounds to single precision, unless the curve is under 0.5 and both are
  equal. It looks for clicks and notes by block, so a beat exactly on a
  block's edge can get the wrong click or be a sample early (`LATE_BY` in
  `steps.rs`). A beat is the meter's unit, an eighth in 6/8. `setState` with
  a new list isn't noticed by playback: `restartPlayback`.
- Tracktion's resampler plays every file two samples late, and closes that
  gap over the block a clip starts in, even at the file's own rate. Notes and
  click have no such delay. Measured in `tests/cpp/TempoMap.cpp`. The
  recorder allows for it (`Recorder::lateness`), so a take lies where the
  song's own recordings do.
- A comp is ordinary clips, so the engine knows nothing of takes. Listening
  to one is not in the song: `Project::listening` in `bl-bridge` swaps it in
  as the engine's song is made. Whatever writes a file (export, freeze) must
  use `engine_song_kept` or call `stop_listening` first.
- `SyncPoint` in a test is where a block *ends*; the block's own place is
  `getNodePlayHead()->getPosition()`.
- Tracktion doesn't smooth anything when a playing clip gets another file or
  the playhead moves (`WaveNode`; its own fades only cover a failed read), and
  it opens a new file late, silent until then. `EditBinder::openIfSoon` and
  `SeamPlugin` see to both. A cycle's seam needs nothing more: a tone that
  fits it and a hit on its first beat both come out within -100 dB.
- In a test, the transport's position only moves with the message loop. For
  what's really heard: `edit.getCurrentPlaybackContext()->getPosition()`.
- Copies of stretched clips are made on threads: a test that applies once and
  looks sees whatever was ready, and one that compares two engines can get a
  copy more in the second. Wait as `Followed::finish` does. To find such
  races here: `taskset -c 0` on a few runs at once.
- Tracktion mutes one whole block, and the song waits that long, when the
  last block took over 98% of its time (`setCpuLimitBeforeMuting`), and that
  block of input is gone. The app and `Stage` both turn it off.
- Tracktion's playhead, learnt in piece 5 (`engine/src/Cycle.cpp`): the
  `looping` property and the playhead must agree, or a timer sets the
  playhead from the property; changing `looping` ends a recording; with it on,
  every place is clamped into the loop; `setRollInToLoop` also *moves* the
  playhead, and a block first looks whether the loop has begun, then goes to
  a place posted before it.
- `transport.isRecording()` is Tracktion's and true for a count-in; ours is
  `Recorder::isRecording()`. A punch by hand never sets Tracktion's.
- `InputDeviceInstance::addConsumer` is how to get at the input: every block,
  after its gain, playing or not. It dies with the playback context
  (`playbackContextChanged`).
- `scripts/cpp-tests.sh` runs the C++ tests in four parts at once, each with
  an empty HOME. After changing them, build first: it runs what's there.
- `tests/cpp/Taking.cpp` sends the engine's output back into its input, with
  a file that says where each sample belongs. Use it (`Loop`) for anything
  that records.
- `TempoMap` takes no rate under 8,000 Hz. Tests with a tiny rate need 8,000.
- Never take a BPM as a parameter: take the `TempoMap` and a place.
- A C++ test that plays: Tracktion's first look for MIDI devices, seconds in,
  stops the transport. `Stage` in `KeepsPlaying.cpp` gets it over with. Check
  that something is still heard at the end: silence equals silence.

- Tracktion gives plugins MIDI timestamps in **seconds from the block
  start** (its 4OSC treats them as samples; don't copy that). Offline
  renders in the C++ tests run at 44.1 kHz: use `lastRenderRate`.
- A command that makes several model edits wraps them in
  `Project::together`, or each is its own undo.
- The browser pane's own drag and wheel don't reach the canvas. A drag sent
  from script does, if each step is both a `PointerEvent` and a `MouseEvent`
  on the canvas (`pointermove` and `mousemove`, and so on); with `altKey` for
  an Alt-drag. Leave out the release to picture it halfway. Tests still drag
  with egui events in Rust, as roll.rs does.
- Automation, learnt in piece 8: the fader comes 5 ms after a hand, so compare
  what's played back with the hand and not with what was heard live. After a
  move (`auto.move`) the old place is a straight line, not the lane's old
  value. A point under a clip moves by seconds or by beats, whichever the clip
  does (`Carried::by_time`). A setting a hand holds must be let go when it
  leaves the screen, or its strip stays in write. The writer is told of a
  jump by the place it's given, so give it every frame's.
- Heights, learnt in piece 8a: `EditState` keeps heights as they were before
  the zoom and multiplies by `tall` when drawing (`heights.rs`), so zooming in
  and back returns exactly. Ask `height_of` and `lane_height`; don't read the
  maps.
- egui knows a widget by its place unless you give it an id, and a drag goes
  on after its widget is gone. Whatever is dragged needs an id that says whose
  it is (`ui.interact(rect, id, …)`), or the hand goes on to what stands there
  next.
- The wheel belongs to a knob only after `knob::take_wheel` gave it. Anything
  new that takes the wheel inside a scrolled pane should ask the same way.
- How busy a CI machine is changes within a second. Don't compare a load with
  one measured before it: measure both on the same blocks (`Burning::rest` in
  `tests/cpp/Usage.cpp`).
- In a tour file, `say` types into the command line: after `prefs command=false`
  the letters are shortcuts (`r` records). Hide it last.
- `.explains()` also shows a hint on hover. For something large the pointer
  rests on, use `.explains_when_asked()`, which only answers the ? key.
- Never remember something by an address (`as_ptr`): after an undo a new
  list can lie where the old one was. Keep the `Arc` and compare with
  `ptr_eq`, as `bl_dsp::automation::Which` does.
- A cargo test program's path as `perf-*` also matches its `.d` file, which
  then counts as a filter: everything "passes" with 0 tests.
- Local `wsl-check.sh app`: the smoke test can hang under xvfb while JUCE
  opens its windows (both tries, 5 min each) after all C++ checks pass;
  that is the documented flake, not a failure of the change.
- Shell: run WSL commands from a script file in the scratchpad
  (`wsl.exe bash -lc "bash /mnt/c/.../x.sh"`); `$(...)` and nested quotes in
  an inline `wsl.exe bash -lc '...'` get expanded by the Windows-side shell
  first and break.
- Read `exit N` in a build log, not the wrapper's own exit code: a script
  that ends in `grep` or `tail` always says it worked.
- `cmake --build` alone can leave C++ compiled against an old bridge header
  after a change to `bl-bridge/src/lib.rs` (crash: "stack smashing").
  `wsl-check.sh app` builds `cargo-build_bl_bridge` first; do the same by hand.
- The page keeps its song per address. To try things without touching AJ's
  song at localhost:8080, serve `dist/web` on another port.
- Tracktion's punch uses the loop range, so cycle and punch can't both be on
  there (ADR-0013). `EditBinder::renderFreeze` ignores mutes and solos on
  purpose; don't copy it for bounce.
- The web page borrows missing symbols from the browser; the desktop app has
  only our fonts. New symbol: `scripts/gen_symbols.py` (a test says when).
- CI status for HEAD: `gh run list --commit "$(git rev-parse HEAD)"` inside
  a script file, then `gh run view <id> --json jobs`. Job logs need
  `gh api --allow-escape-sequences repos/{owner}/{repo}/actions/jobs/<id>/logs`.
- `gh` needs a login shell (`bash -lc`). `cargo deny` isn't installed in WSL:
  licences are checked by CI, security advisories only by the nightly.
- A speed test goes in its crate's `tests/perf.rs`, marked `#[ignore]` and
  multiplied by `BL_PERF_SLACK`, with the crate named in the budget step of
  `ci.yml`, `nightly.yml` and `wsl-check.sh`. Anywhere else it runs beside
  other tests and fails at random. Never time a thing once: the CI machines
  stall now and then. Check that it found or did something too:
  a search that finds nothing is quick.
- A test that wants to see a passing state ("loading") from another thread
  fails on a busy machine; check the result instead.
- A push cancels the CI run before it, and a cancelled run can still hold
  failed jobs: the macOS and Windows app builds were red for a day behind
  "cancelled". After a series of pushes, let one run finish and read its jobs.
- The Windows and Intel Mac CI runners have no usable OpenGL; the smoke test
  skips painting there (`BL_SMOKE_NO_GL=skip`) and runs the rest.
- For tests that need audio to run, Tracktion's hosted device
  (`getHostedAudioDeviceInterface`) works without hardware. Recording waits
  for the device's next block, so feed it from its own thread
  (`SmokeTest::Device`). A new song counts in for a bar: `countin 0` first,
  or the playhead is before the start.
- The C++ tests keep Tracktion's settings between runs
  (`~/.config/BacklineTests`), CI starts with none. A failure that only
  happens on CI, or only once here: run with
  an empty home, `HOME=$(mktemp -d)`. JUCE never reads `XDG_CONFIG_HOME`.
- AJ's Start menu launcher builds from this same folder: keep the tree
  compiling between edits, not only at commits. Since Dec 23, 2026 it opens
  the full app from `build-release/` (`wsl-check.sh ui`); it was the window
  without an engine before (`wsl-check.sh window`).
- Sound under WSLg needs Ubuntu's `libasound2-plugins`: without it the app
  finds no audio device and says so in its log when you press play.
- An `inline` function declared again in another .cpp links in Debug and not
  in an optimised build. Include the header (`app/src/Folders.h`).
- A build started in the background inside WSL dies when WSL goes idle. Run
  it as a background task from Windows.
- `juce::String ("…")` asserts on anything but ASCII: use
  `juce::String::fromUTF8`.

- **For M6 export/bounce:** Tracktion's convenience `Renderer::renderToFile (edit, file, useThread)` unmutes and solo-isolates every track it renders (it's made for freezing). Export and bounce must build `Renderer::Parameters` themselves so mutes and solos count. The C++ tests' `render()` helper uses the convenience call, so tests can't rely on mute there.
- **Left from M3 freeze:** freezing a whole stack (its children would have to be built differently in the engine). Freeze renders on the message thread and takes as long as the song; a progress line and a background render come later.
- **Build layout (Dec 21, 2026):** JUCE, Tracktion and Airwindows build into `bl_thirdparty` with only their own flags, so Backline changes (version, BL_RT_GUARD, any engine file) never recompile them. `backline_engine`, the tests and the app use `engine/src/EnginePch.h` as a precompiled header. Measured in WSL at --parallel 2 with a real code change: test file 11 -> 6 s, engine .cpp 12 -> 6 s, EditBinder.h 30 -> 15 s, Main.cpp 8 -> 6 s. Time builds with code changes, not touch or comments (ccache replays both).
- **Why a test that passes on Linux fails on CI's Windows and Macs (M6 piece 5).** `sleep_for` of a few microseconds can take a millisecond or more there, so never play a long stretch in short sleeps against a time limit: jump. CI's Macs are worse (700 µs became 6 ms), so a fake device keeps to a clock (`SmokeTest`'s) or the time limit follows its blocks (`Loop::until`). And nobody can read a file another handle has locked, so copying an open song's folder fails at `Project/.session.lock` (`copyAsLeft` in `tests/cpp/Taking.cpp`).
- **"*** Cache miss" in a test's output** is Tracktion reading a file too late (3 ms at most on the audio thread). That block is silent and the next is faded in over 40 samples, also where Play starts. A recording of it is right to have the fade. To see it at home: six copies of the test under `taskset -c 0,1`.
- **Speed tests that write files need a real disk:** `tempfile::tempdir()` is in memory on many Linux systems (also AJ's WSL), where a flush is free. Use `tempdir_in(env!("CARGO_TARGET_TMPDIR"))`; `bl_assets::time_writing` tells how long `write_atomic` waited. Check that the PC is on mains first: on battery it's half as fast.
- **Monitoring:** taking an input off one of its tracks changes the graph by itself only if that was its last track; else call `edit.restartPlayback()`. A track with no clips and no input leaves the graph, and its plugins' delay with it, which shifts the whole song: `EditBinder::keepRecorded`.
- **A clip starting within a block** is a little late until the block ends, by the block's length. To compare two renders sample for sample, start clips at multiples of 512 (`even` in `tests/cpp/Exporting.cpp`).
- **An optimised app here:** a Release build links for half an hour in WSL (LTO). `-DCMAKE_BUILD_TYPE=RelWithDebInfo` in a `build-*` folder has none.
- **`/tmp` in WSL is emptied** when WSL goes idle between two commands. Keep nothing there.
- **Something in Tracktion has to change?** It's a submodule we don't edit. `cmake/TracktionFixes.cmake` compiles a changed copy of one file and stops the build if Tracktion's text is no longer what it expects. When Tracktion is updated, look there first.
- **The tempo from a grain on is `bpm_from(grain)`,** not `bpm_at(grain_quarters(grain))`: a step's place is rounded to the nearest grain, which may be a hair before the step, where the old tempo still holds.
- **A new random test: give it more than the nightly's 20,000 cases once.** Six copies of the release test program at once, each with `PROPTEST_CASES=60000`, take 12 s for a test of the model. 300,000 cases found a case that 20,000 had let through. Then ask whose rule is wrong, the code's or the test's: half of them were the test's.
- **CI runs the budgets twice:** by themselves, and with all the C++ tests. Both steps need `BL_PERF_SLACK=10`; a new budget that forgets the slack fails there first.
- **Never wait a fixed time for another thread in a test,** wait for what it does (`killed_after` in `bl-record/src/tape/tests.rs`). To see such a test fail at home: sixteen copies of the test program at once under `taskset -c 0`.
- **Windows says "Access is denied" (5), not "in use" (32), for a file somebody else is deleting at that moment.** Try again for a moment before calling it an error, and do the rest first (`ProjectBundle::clear_cache`). Rust can't be built on AJ's Windows itself (Smart App Control blocks new programs): Windows is tested on CI.
- **Never change what's inside a track in the same undo step that deletes it or brings it back.** Loro keeps only the net change of a step, and leaves out what's inside something that ends up deleted, so Undo loses it. `restore_version` brings tracks back first and changes them after, as two steps that are undone as one (`bl-model/src/steps.rs`, `start_joined`). `tests/undo_history.rs` undoes and redoes whole random histories and compares every stage: a new kind of edit belongs in its `Do`.
- **The block before a stop's fade can be smoothed over 40 samples:** Tracktion tells the play head twice (`setUserDragging (false)`, then `stop`). It's inaudible, but a test that compares what's heard leaves out the last two blocks, and waits for the device to be at rest first (`Loop::rest`).
- **A slow disk at home:** a small `LD_PRELOAD` library whose `fsync` and `fdatasync` sleep first (400 ms) shows what CI's Macs do to anything that waits for the disk with a time limit. Eight recorded files took more than two seconds there.
- **A C++ build runs Rust first, and a broken crate leaves the old test program in place.** Check the build's exit code before believing a test, or you'll chase a fault that's already fixed.
- **`PROPTEST_CASES` beats whatever a test sets for itself,** also a `.min(1_000)`. A random test with slow cases goes in nightly.yml's 1,000-case step, and is skipped in the one before it.
- **Comparing old and new speed:** cargo gives the path of the test program from the folder it ran in, and the same name for both. Check with `md5sum` that they're two programs. And check the PC is on mains: `Win32_Battery`'s BatteryStatus 1 is on battery.
- **A song compared at two buffer sizes** shouldn't have anything at its very start: with a latency plugin on a track, Tracktion's first 512 samples or so differ.
- **What moves in an installed plugin's window** comes through `EditBinder::onTouched`. It only counts while that window is open, since loading a song moves everything.
- **CI runs all C++ tests in one program with one settings folder;** `scripts/cpp-tests.sh` splits them, so a test that trips over what an earlier one left behind passes there. Tracktion keeps its list of installed plugins from one test to the next. Before a push that adds C++ tests, run the whole program once: `HOME=$(mktemp -d) BL_PERF_SLACK=10 build/tests/cpp/BacklineTests`.
- **Tracktion's pitch shifter keeps something of what it played before,** also after a reset: the same setting differs by up to 1% after another history. Give renders you compare the same one.
- **An installed plugin that's listed but can't be loaded** leaves a shell in its slot (`ExternalPlugin::isMissing`). `tryMissingPlugins` counts it as missing, and tries again when the list grew or its window was closed (`lookForPluginsAgain`).
- **Small jumps in a recording aren't smoothed:** `SeamPlugin` leaves a step alone up to 0.004 plus twice the sound's own largest. Comparing with the line the sound was on would catch nearly all of them (0.07% over 0.04 instead of 3.8%, simulated), but let one whole jump through as tried. Worth doing with care if a tempo change is ever heard to tick.
- **Don't run eight C++ tests that play at once here:** each has several threads, and tests with a time limit of their own then fail for want of time. Two to four.
- **A CI budget missed by a little:** compare the step with the last runs first (`gh run view --job <id> --log`). If a test nothing touched, or the ordinary tests, took as much longer, it was the runner. The Intel Macs differ threefold, Windows by two thirds.
