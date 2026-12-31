# Notes, by subject

Traps found on the way, one or two lines each. Read the subject you're working on
and no more: `gw outline docs/notes.md`, then `gw section docs/notes.md random`
(without `gw`, read from its heading to the next). Add what you learn under its
subject. Better still, make it a test or a check. Delete what's no longer true.

## Song and undo

- **Never change what's inside a track in the same undo step that deletes it or brings it back.** Loro keeps only the net change of a step, and leaves out what's inside something that ends up deleted, so Undo loses it. `restore_version` brings tracks back first and changes them after, as two steps that are undone as one (`bl-model/src/steps.rs`, `start_joined`). `tests/undo_history.rs` undoes and redoes whole random histories and compares every stage: a new kind of edit belongs in its `Do`.
- In a command, read a flag that has no value with `a.has("...")`, not
  `a.flag("...")`.
- A command that makes several model edits wraps them in
  `Project::together`, or each is its own undo.
- **Edits that come to nothing still leave an undo step,** and Loro's Undo passes over it to the one before. `Project::together` counts steps to take back a failure (`Steps::take_back`); never call `undo` to roll something back.
- **Don't go back in the open document** (`fork_at`, `checkout`): it holds on to megabytes, and takes longer the more was done since. Use `Project::past` or `ProjectBundle::song_at`.
- Never remember something by an address (`as_ptr`): after an undo a new
  list can lie where the old one was. Keep the `Arc` and compare with
  `ptr_eq`, as `bl_dsp::automation::Which` does.
- Never take a BPM as a parameter: take the `TempoMap` and a place.
- **The tempo from a grain on is `bpm_from(grain)`,** not `bpm_at(grain_quarters(grain))`: a step's place is rounded to the nearest grain, which may be a hair before the step, where the old tempo still holds.
- `TempoMap` takes no rate under 8,000 Hz. Tests with a tiny rate need 8,000.
- A comp is ordinary clips, so the engine knows nothing of takes. Listening
  to one is not in the song: `Project::listening` in `bl-bridge` swaps it in
  as the engine's song is made. Whatever writes a file (export, freeze) must
  use `engine_song_kept` or call `stop_listening` first.
- Numbers from outside are checked before any sum with them, all of a thing's
  fields and not only its value: a pasted point's curve part that wasn't a
  number closed the app (`LanePoint::is_finite`).

- What's heard of a track's clips is `bl-model/src/parts.rs`: ask it, don't
  work it out again from the clips. Pieces of one clip count as one there.
- A cut may leave a gain point outside its clip, and half a fade
  (`Fade.part`). Both are right: that's how the halves play as the whole.

- **A new thing on the timeline belongs in `OnTimeline`** (`bl-model/src/arrange.rs`), or a moved section leaves it behind. The compiler asks for it.
- A loop of many small writes takes ids for all of them first and commits
  once: a commit for each of 1,024 lanes took 40 ms of a move's 100.

- **Work that ends later than it began** (a render, a recording, a file dialog) notes which Alternate it's for (`Project::alternate`) and finishes with `in_alternate`. The one that's open may be another by then.
- A list beside the documents can be wrong as easily as they can. Ask the document whose it is (`began_as`), and never let the list keep a good song shut.
- **A list of what changed is tested by doing it.** Compare's own test applies the list to A and asks for B; it found what reading didn't: ids that `section.duplicate` changed behind the copy, two swapped plugins told differently from each side, a damaged song with one id twice.

- **Going through many Versions:** `Project::walk_versions` steps back in one copy of the song. `snapshot_at` for each saves and loads the whole song every time (100 Versions: 1.5 s instead of 0.4).

## Automation and lanes

- Automation, learnt in piece 8: the fader comes 5 ms after a hand, so compare
  what's played back with the hand and not with what was heard live. After a
  move (`auto.move`) the old place is a straight line, not the lane's old
  value. A point under a clip moves by seconds or by beats, whichever the clip
  does (`Carried::by_time`). A setting a hand holds must be let go when it
  leaves the screen, or its strip stays in write. The writer is told of a
  jump by the place it's given, so give it every frame's.
- Tidying one changed stretch of a lane must look at the other changed
  stretches, not only at the old lane.
- Takes and automation lanes share one rule: they open under the track, takes
  first, then automation, and a folded track shows a count.
- Heights, learnt in piece 8a: `EditState` keeps heights as they were before
  the zoom and multiplies by `tall` when drawing (`heights.rs`), so zooming in
  and back returns exactly. Ask `height_of` and `lane_height`; don't read the
  maps.

## Screen

- egui knows a widget by its place unless you give it an id, and a drag goes
  on after its widget is gone. Whatever is dragged needs an id that says whose
  it is (`ui.interact(rect, id, …)`), or the hand goes on to what stands there
  next.
- The wheel belongs to a knob only after `knob::take_wheel` gave it. Anything
  new that takes the wheel inside a scrolled pane should ask the same way.
- `.explains()` also shows a hint on hover. For something large the pointer
  rests on, use `.explains_when_asked()`, which only answers the ? key.
- An egui click test after a layout change: set the state in full (`arm Vox
  on`); a bare `arm Vox` toggles.
- The web page borrows missing symbols from the browser; the desktop app has
  only our fonts. New symbol: `scripts/gen_symbols.py` (a test says when).
- The page keeps its song per address. To try things without touching AJ's
  song at localhost:8080, serve `dist/web` on another port.
- The browser pane's own drag and wheel don't reach the canvas. A drag sent
  from script does, if each step is both a `PointerEvent` and a `MouseEvent`
  on the canvas (`pointermove` and `mousemove`, and so on); with `altKey` for
  an Alt-drag. Leave out the release to picture it halfway. Tests still drag
  with egui events in Rust, as roll.rs does.
- **What moves in an installed plugin's window** comes through `EditBinder::onTouched`. It only counts while that window is open, since loading a song moves everything.

- A finger is nowhere before it lands and after it lifts: no hover to aim
  with. A test for it sends press, move, release and `PointerGone`
  (`app/cut_tests.rs`). The desktop window gets touch as mouse events, and has
  no long press yet, so a menu needs a plain click somewhere.
- One response can have a menu on click or on right-click, not both: egui
  gives them the same id. Open one yourself for either (`app/sends.rs`).
- In a narrow window the bar's controls are under "More", inside a menu.
  `MenuButton` closes that menu instead of opening its own: use
  `ui.menu_button`, or `SubMenuButton` when `is_in_menu`. A menu with a value
  to click and type needs `CloseOnClickOutside`, and closes itself when
  something in it is chosen. Test with `tap_narrow` (`app/more_tests.rs`).
- **A thousand of anything over the lanes is one `egui::Mesh`,** not a shape each: marks as strokes and texts took 3.3 ms a frame, as one mesh about 1.
- **Taller rows cost more:** over a certain height a stereo waveform is drawn as two. 1,000 of them take 4.2 ms a frame (3 in short rows). The budget test has short rows, so measure what a feature makes of the rows as well (plan §2q has what to do about it).
- **Only what changed is painted** (`bl-canvas/src/changed.rs`): the picture is kept in a buffer of its own, two frames are compared triangle by triangle, and the areas that differ are painted again (about 5% of the window while a song plays). The smoke test compares it, playing, with all of it painted afresh. The app logs frames, times and the share painted when it's closed.
- **AJ's WSL has no graphics card for Linux apps:** Mesa paints with the processor (`llvmpipe`), as on any Linux machine without a driver. Playing took 4.2 cores in a 1592 x 1023 window; now about 1.1. Most of what's left is copying the whole picture to the window: 1.5 cores at 60 frames a second, so what only follows the song is drawn 30 times there. Copying less needs GLX's buffer age, which none of the drivers here has. `GALLIUM_DRIVER=d3d12` uses the graphics card, to compare.
- **The desktop window on the real screen, without a hand:** run the app with another `HOME` and a copy of the song, silenced (`master.fader -inf`, and the points of the master's own lane: a lane wins from a fader). `session.json` in that `HOME` has the playhead every 2 s; `XSendEvent` presses its buttons.

- **What reads many files goes on a thread first** (`app/mending.rs`): the window works the answer out ahead, hands it to the song (`expect_mend`, `expect_clean`), and then runs the same command line anybody could type. The command goes by it only if the song is still the same.

## Bridge

- A new field in `EngineNode`, `EnginePlugin`, `EngineClip` or
  `EngineSettings` (`bl-play/src/types.rs`) stops `steps.rs` there from
  compiling until you decide which step carries it, and `song.rs` in the
  bridge until C++ hears of it. Add it to `EditBinder::describeAll` and the
  edit to `AnyEdit::next` in `tests/cpp/KeepsPlaying.cpp`, or the fuzz test
  can't see it.
- What would change the plugin chain waits during a take: `during_take` in
  `bl-play/src/take.rs`.
- `EngineSong::clips` and `node` give C++ a copy: keep it (`const auto`),
  never a reference into it (`const auto& c = song->clips (row)[k]`), and
  don't ask again for every clip.
- `cmake --build` alone can leave C++ compiled against an old bridge header
  after a change to `bl-bridge/src/lib.rs` (crash: "stack smashing").
  `wsl-check.sh app` builds `cargo-build_bl_bridge` first; do the same by hand.

- After an installed plugin's settings are kept, the engine's song must hear their new name (`note_state`), or going back to the ones before them looks like no change.
- `rust::Str` and `rust::String` both go through `toJuce`.

## Tracktion: playing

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
  `bl-play/src/song.rs`). A beat is the meter's unit, an eighth in 6/8. `setState` with
  a new list isn't noticed by playback: `restartPlayback`.
- Tracktion's `WaveNode` played every file two samples late and caught up in
  the block a clip starts in. `cmake/TracktionFixes.cmake` mends it: each
  block says exactly where in the file it is, and at the file's own rate it's
  a plain copy. Nothing allows for those two samples any more.
- Offline renders leave bypassed plugins out, with the delay they report. To
  compare with a bypassed slot, play it through a device (`played`).
- `SyncPoint` in a test is where a block *ends*; the block's own place is
  `getNodePlayHead()->getPosition()`.
- Tracktion doesn't smooth anything when a playing clip gets another file or
  the playhead moves (`WaveNode`; its own fades only cover a failed read), and
  it opens a new file late, silent until then. `EditBinder::openIfSoon` and
  `SeamPlugin` see to both. A cycle's seam needs nothing more: a tone that
  fits it and a hit on its first beat both come out within -100 dB.
- In a test, the transport's position only moves with the message loop. For
  what's really heard: `edit.getCurrentPlaybackContext()->getPosition()`.
- Tracktion mutes one whole block, and the song waits that long, when the
  last block took over 98% of its time (`setCpuLimitBeforeMuting`), and that
  block of input is gone. The app and `Stage` both turn it off.
- Tracktion's playhead, learnt in piece 5 (`engine/src/Cycle.cpp`): the
  `looping` property and the playhead must agree, or a timer sets the
  playhead from the property; changing `looping` ends a recording; with it on,
  every place is clamped into the loop; `setRollInToLoop` also *moves* the
  playhead, and a block first looks whether the loop has begun, then goes to
  a place posted before it.
- Tracktion gives plugins MIDI timestamps in **seconds from the block
  start** (its 4OSC treats them as samples; don't copy that). Offline
  renders in the C++ tests run at 44.1 kHz: use `lastRenderRate`.
- Tracktion's punch uses the loop range, so cycle and punch can't both be on
  there (ADR-0013).
- **What Tracktion loses,** found by the random songs of piece 9 and worked
  round in `bl-play/src/tree.rs`: stacks and folders in a plain folder in a
  submix, and what's sent to a submix with no tracks. Its solo doesn't know
  submixes routed to a track (`bl_model::silenced` does it), and a muted
  track's sends are silent too. A folder with any plugin is a submix to it:
  ours has one only for its sends.
- **"*** Cache miss" in a test's output** is Tracktion reading a file too late (3 ms at most on the audio thread). That block is silent and the next is faded in over 40 samples, also where Play starts. A recording of it is right to have the fade. To see it at home: six copies of the test under `taskset -c 0,1`.
- **Play fades in over 40 samples from zero,** except when it starts on a cycle's very first block, which a device block at the wrong moment can prevent. Never line a test up by the first sample that isn't zero.
- **A clip starting within a block** is a little late until the block ends, by the block's length. To compare two renders sample for sample, start clips at multiples of 512 (`even` in `tests/cpp/Exporting.cpp`).
- **The block before a stop's fade can be smoothed over 40 samples:** Tracktion tells the play head twice (`setUserDragging (false)`, then `stop`). It's inaudible, but any number of blocks can pass between the two (three, on an Intel Mac on CI, Dec 28, 2026). So a test that compares what's heard judges what came before Stop was asked for (`Loop::kept`), and waits for the device to be at rest first (`Loop::rest`).
- **A song compared at two buffer sizes** shouldn't have anything at its very start: with a latency plugin on a track, Tracktion's first 512 samples or so differ.
- **Tracktion's pitch shifter keeps something of what it played before,** also after a reset: the same setting differs by up to 1% after another history. Give renders you compare the same one.
- **Small jumps in a recording aren't smoothed:** `SeamPlugin` leaves a step alone up to 0.004 plus twice the sound's own largest. Comparing with the line the sound was on would catch nearly all of them (0.07% over 0.04 instead of 3.8%, simulated), but let one whole jump through as tried. Worth doing with care if a tempo change is ever heard to tick.
- **An installed plugin that's listed but can't be loaded** leaves a shell in its slot (`ExternalPlugin::isMissing`). `tryMissingPlugins` counts it as missing, and tries again when the list grew or its window was closed (`lookForPluginsAgain`).
- **Something in Tracktion has to change?** It's a submodule we don't edit. `cmake/TracktionFixes.cmake` compiles a changed copy of one file and stops the build if Tracktion's text is no longer what it expects. When Tracktion is updated, look there first.

- **Before a render's first sample Tracktion plays 47 blocks of nothing** (at 48 kHz), 24 standing still and 23 rolling, sleeping through each: half a second per render, whatever the song. A tone or a noise has run that long by then. And it resets a plugin once when it's set up, so its settings don't glide in from their defaults. `bl_engine::Render` does the same.
- **Which mute silences what** in Tracktion is in `bl-play/src/ways.rs`: a muted track that keys a plugin goes on sending, a stack that plays into a muted bus too.

## Plugins that misbehave

- **Every call into an installed plugin is marked** (`PluginCalls`, one record per thread, no lock). A new
  kind of call needs its mark, or a crash in it is laid at nobody's door: blame is never guessed.
- **A crashing or hanging test runs in a process of its own:** `BacklineTests --misbehave <how> <moment>`,
  started by `Misbehaving.cpp`, which then opens the song again as the next start would.
- **`Runs/run-*.txt` is locked while its program lives;** that lock, not the process id, says a run ended
  badly. "Up" is written ten seconds after there's a song: a program killed sooner counts as a failed start.

## Recording

- `transport.isRecording()` is Tracktion's and true for a count-in; ours is
  `Recorder::isRecording()`. A punch by hand never sets Tracktion's.
- `InputDeviceInstance::addConsumer` is how to get at the input: every block,
  after its gain, playing or not. It dies with the playback context
  (`playbackContextChanged`).
- `tests/cpp/Taking.cpp` sends the engine's output back into its input, with
  a file that says where each sample belongs. Use it (`Loop`) for anything
  that records.
- **Monitoring:** taking an input off one of its tracks changes the graph by itself only if that was its last track; else call `edit.restartPlayback()`. A track with no clips and no input leaves the graph, and its plugins' delay with it, which shifts the whole song: `EditBinder::keepRecorded`.
- **A take in hand is no leftover:** `bl_record::Held` lives in the writer, then in the `Recording`; `left_behind` skips those. Dropping a `Tape` doesn't wait for its thread, so a test asks until it's there.
- **Causing trouble with a device:** `tests/cpp/MadeUp.h` has interfaces that can be unplugged, taken,
  stuck, late or set to another rate, and `Studio` in `Troubles.cpp` wires them as the app does.
- **A device that's closed and opened again stops Tracktion a moment later,** without news of a
  change, which looks like somebody pressing Stop. `Transport::carryOn` goes by `restartedAt`.
- **JUCE falls back by itself** when the open device leaves the list (`audioDeviceListChanged`), but
  never goes back; that's `DeviceKeeper`. On Linux nothing is announced: a device that's gone only
  stops answering.
- **JUCE's clocks stand still while a Mac or Linux sleeps;** `Transport::clock` doesn't.
- **What's kept for Capture** (`Kept`, `Memory` in `Recorder.cpp`) and what's recorded come off the input the
  same way (`Inlet`). The engine can play one more block at the old place before it gets to where it starts:
  a jump in the first 0.1 s of a stretch is ignored (`settled`), or one take becomes two.
- **A MIDI keyboard sounds through Tracktion** (`MidiInputs::route`) and is written down by the window
  (`MidiInputs::takeKeys` → `Live::heard`), less the output's delay. No machine here has one: tried with
  made-up messages only.
- **Typing is lent for a take:** `Live::will_record` turns it on if it was off, and off again after.

## Export, freeze and bounce

- **Tracktion's convenience `Renderer::renderToFile (edit, file, useThread)`** unmutes and solo-isolates every track it renders. `SongRender` builds `Renderer::Parameters` itself. The C++ tests' `render()` uses the convenience call; `mixOf` in `tests/cpp/Rendering.h` is the whole mix as you'd hear it.
- **A render's first block is out of place in Tracktion** when plugins report a delay (`NodeRenderContext::writeAudioBlock` forgets the view's offset). `SongRender::addBlock` puts it right; a test in `Exporting.cpp` fails once they've mended it, and then ours has to go.
- **A bounce is refused as "changed meanwhile"** if anything it's made of changes while it's rendered, also a knob in an installed plugin's window. Tracks beside it may change.
- **Beginning a print holds the window for 25 to 50 ms** (building the second song), once for each song it's made from.
- **A render's helper threads are as urgent as the audio** (Tracktion's thread
  pool raises itself, in a render too). For one made while you listen,
  `SongRender::Stretch::giveWay`. Exports, bounces and freezes still use half the
  cores that way: measure before changing it.
- **Late blocks in WSL prove nothing by themselves:** two threads that only count
  make as many. Compare with those (`Hearing.cpp`, "plays on without a gap").
- **Tracktion tells a plugin the time of the sound it gets,** the delay before it
  taken off already, so it's below 0 at the start of a song with late plugins.
- `render()` in `tests/cpp/Harness.h` ignores mutes. To check what is heard,
  compare with the hosted device, as `Exporting.cpp` does. The `played` helper
  plays again when a file was read too late.

## C++ tests

- **Nothing heavy beside the C++ tests** (clippy, the Rust tests): a render for Compare runs only when the
  processor is idle (`letOthersFirst`), and after 15 s without a turn it says "something in it can't be
  read". The same words would be wrong to a user whose computer is that busy; not mended yet.
- **A closed song's sounds stay open for 2 to 4 s:** Tracktion's cache drops them on a thread of its
  own, and until then Windows won't move or rename their folder. Try again, don't expect it at once.
- **A part of the C++ tests that ends without its "checks" line** died. `scripts/cpp-tests.sh` says how since Dec 27, 2026 (exit 134 is an abort, 139 a bad address). Before that, part 2 once ended silently in "the engine makes its graph again a thousand times": no crash in the kernel's log, and not again in 12 runs of it alone and one of all parts. If it comes back, the exit code is the first thing to look at.
- **A Mac without microphone access records silence,** and says nothing: the
  permission belongs to whatever started the program (Terminal, an editor),
  not to the test. `Device.cpp` says so when a whole take is silent.
- An optimiser may leave out a `new` that's deleted straight away: call
  `::operator new` by name where a test counts allocations.
- `library_open` with no home has none of the computer's own folders in it.
  A Mac with Apple's loops has tens of thousands of files there.

- `scripts/cpp-tests.sh` runs the C++ tests in four parts at once, each with
  an empty HOME. After changing them, build first: it runs what's there.
- `BacklineTests --only` with a name that matches nothing passes with "0
  checks". Look at the count.
- **CI runs all C++ tests in one program with one settings folder;** `scripts/cpp-tests.sh` splits them, so a test that trips over what an earlier one left behind passes there. Tracktion keeps its list of installed plugins from one test to the next. Before a push that adds C++ tests, run the whole program once: `HOME=$(mktemp -d) BL_PERF_SLACK=10 build/tests/cpp/BacklineTests`.
- A C++ test that plays: Tracktion's first look for MIDI devices, seconds in,
  stops the transport. `Stage` in `KeepsPlaying.cpp` gets it over with. Check
  that something is still heard at the end: silence equals silence.
- Copies of stretched clips are made on threads: a test that applies once and
  looks sees whatever was ready, and one that compares two engines can get a
  copy more in the second. Wait as `Followed::finish` does. To find such
  races here: `taskset -c 0` on a few runs at once.
- For tests that need audio to run, Tracktion's hosted device
  (`getHostedAudioDeviceInterface`) works without hardware. Recording waits
  for the device's next block, so feed it from its own thread
  (`SmokeTest::Device`). A new song counts in for a bar: `countin 0` first,
  or the playhead is before the start.
- The C++ tests keep Tracktion's settings between runs
  (`~/.config/BacklineTests`), CI starts with none. A failure that only
  happens on CI, or only once here: run with
  an empty home, `HOME=$(mktemp -d)`. JUCE never reads `XDG_CONFIG_HOME`.
- **Don't run eight C++ tests that play at once here:** each has several threads, and tests with a time limit of their own then fail for want of time. Two to four.
- **A C++ build runs Rust first, and a broken crate leaves the old test program in place.** Check the build's exit code before believing a test, or you'll chase a fault that's already fixed.
- A read-only folder stops nobody from writing into it on Windows. To make a
  write fail everywhere, put a file where the folder should be, or take the
  finished file away.
- A song in a folder only takes clips of files it has: `Stage::inFolder` puts the tone and the silence in it, and lines go on saying `tone` and `quiet`.
- **The smoke test keeps its own settings** (`EngineSettings`' folder), as it does its library. Until Dec 28, 2026 it saved its device without hardware as the player's; `EngineSettings` takes that out again.
- A test that counts allocations sets `setAssertOnViolation (false)` itself: another test in its part may have left it on, and then the engine arming a track ends the run (exit 133).

## Waiting and timing in tests

- **`App::new` measures the computer** (`budget::measure`): on a busy one its budget is the lowest, 16, and a notice takes room in the top bar. A test about what fits sets `app.budget`.

- **Two engines built one after the other from a song in a folder** can differ by a stretched copy that got finished in between. Look at `copies_version` around both, and build again if it changed (`KeepsPlaying.cpp`). Random lines in C++ also come out differently on Windows for the same seed: arguments are worked out in another order there.

- **Never wait a fixed time for another thread in a test,** wait for what it does (`killed_after` in `bl-record/src/tape/tests.rs`). To see such a test fail at home: sixteen copies of the test program at once under `taskset -c 0`.
- A test that wants to see a passing state ("loading") from another thread
  fails on a busy machine; check the result instead.
- **Why a test that passes on Linux fails on CI's Windows and Macs (M6 piece 5).** `sleep_for` of a few microseconds can take a millisecond or more there, so never play a long stretch in short sleeps against a time limit: jump. CI's Macs are worse (700 µs became 6 ms), so a fake device keeps to a clock (`SmokeTest`'s) or the time limit follows its blocks (`Loop::until`). And nobody can read a file another handle has locked, so copying an open song's folder fails at `Project/.session.lock` (`copyAsLeft` in `tests/cpp/Taking.cpp`).
- **A slow disk at home:** a small `LD_PRELOAD` library whose `fsync` and `fdatasync` sleep first (400 ms) shows what CI's Macs do to anything that waits for the disk with a time limit. Eight recorded files took more than two seconds there.
- How busy a CI machine is changes within a second. Don't compare a load with
  one measured before it: measure both on the same blocks (`Burning::rest` in
  `tests/cpp/Usage.cpp`).
- **Windows says "Access is denied" (5), not "in use" (32), for a file somebody else is deleting at that moment.** Try again for a moment before calling it an error, and do the rest first (`ProjectBundle::clear_cache`). Rust can't be built on AJ's Windows itself (Smart App Control blocks new programs): Windows is tested on CI.

## Random tests

- **A new random test: give it more than the nightly's 20,000 cases once.** Six copies of the release test program at once, each with `PROPTEST_CASES=60000`, take 12 s for a test of the model. 300,000 cases found a case that 20,000 had let through. Then ask whose rule is wrong, the code's or the test's: half of them were the test's.
- **`PROPTEST_CASES` beats whatever a test sets for itself,** also a `.min(1_000)`. A random test with slow cases goes in nightly.yml's 1,000-case step, and is skipped in the one before it.
- The nightly must fit in 90 minutes on all three systems; it took 53 after
  piece 8a. It runs by itself every night: new fuzz tests get their many cases
  here (above), and a slow one its place in nightly.yml.
- **Test a shared answer against one made from nothing.** `steps_of` builds both of its sides from the song that shares with the last one, so what's wrong in the sharing is wrong in both. For that, compare with `engine_song(&engine_song_blank())`. And see a new test fail without its fix.
- **Songs broken by seed** (`bl-project/tests/mending.rs`): a big run is quickest from the test
  program itself, six of its eight parts at a time: 6,000 songs in two minutes. What it found was
  never in what was planned: a digit flipped in a list, an Alternate passing for its parent.
- What rounds to a sample goes wrong once in tens of thousands of cases: the
  128 of every push found nothing in `arrange`. Run a new random test once at
  60,000, and again after each fix.
- Compare lists of what's heard by finding each one's match, not in sorted
  order: a rounded sample at a loop's end changes the order.

## Our engine beside Tracktion's

- **Two renders part though the rules are right?** Look first whether it's a plugin that turns the last digit into something bigger (`a_change_in_the_last_digit_is_never_heard` in `bl-dsp`): the multiband did, 100 dB down. Filters under a few hundred Hz count in double precision.
- **Near silence:** what feeds back into itself has to clear itself once a block (`bl_dsp::faded`), or it costs fifty times as much once the sound has gone. Tracktion's threads round such numbers away; a browser can't, and `bl-engine` doesn't.
- **Where Tracktion plays a note** (read in its source, Dec 29; not yet compared): the frame nearest its beat, counted from the block's start, but never past the block's last frame, so a beat between two samples can come a frame early at a block's edge. The end of a note that reaches its clip's end is a frame before that. A note that runs into the next one of its pitch gets no end of its own. One that sounds already where a trimmed clip starts begins 0.1 ms into the *block*, not at the clip: have `heard_notes` (`bl-play/src/loops.rs`) write those out. In a block where the tempo changes, notes lie on a straight line through it: wrong by up to a hundred frames.
- **The click isn't in Tracktion's renders,** so it can't be compared there: test ours by itself.
- **What the audio path runs may not build itself anew in `reset`** (`*self = Self::new(..)` asks for memory). `bl_engine::Trap` finds it: make it a test's `#[global_allocator]`.

## Speed

- A speed test goes in its crate's `tests/perf.rs`, marked `#[ignore]` and
  multiplied by `BL_PERF_SLACK`, with the crate named in the budget step of
  `ci.yml`, `nightly.yml` and `wsl-check.sh`. Anywhere else it runs beside
  other tests and fails at random. Never time a thing once: the CI machines
  stall now and then. Check that it found or did something too:
  a search that finds nothing is quick.
- **Speed tests that write files need a real disk:** `tempfile::tempdir()` is in memory on many Linux systems (also AJ's WSL), where a flush is free. Use `tempdir_in(env!("CARGO_TARGET_TMPDIR"))`; `bl_assets::time_writing` tells how long `write_atomic` waited. Check that the PC is on mains first: on battery it's half as fast.
- **Comparing old and new speed:** cargo gives the path of the test program from the folder it ran in, and the same name for both. Check with `md5sum` that they're two programs. And check the PC is on mains: `Win32_Battery`'s BatteryStatus 1 is on battery.
- **Memory has budgets too:** `bl-project/tests/memory.rs` counts every byte asked for, so it's exact in any build. It's one test in a file of its own: tests beside each other would count each other's.
- **CI runs the budgets twice:** by themselves, and with all the C++ tests. Both steps need `BL_PERF_SLACK=10`; a new budget that forgets the slack fails there first.
- **A CI budget missed by a little:** compare the step with the last runs first (`gh run view --job <id> --log`). If a test nothing touched, or the ordinary tests, took as much longer, it was the runner. The Intel Macs differ threefold, Windows by two thirds.
- A cargo test program's path as `perf-*` also matches its `.d` file, which
  then counts as a filter: everything "passes" with 0 tests.
- **"It's impossibly slow" can be the laptop:** on Dec 28, 2026 Windows had hibernated AJ's for heat an hour before, and the app was started seconds after it woke. Six runs in real time later that was the only thing left. Look first: `Get-WinEvent` in the System log, Kernel-Power, event 88 ("critical thermal event"), and the time it woke.
- **"I only hear it when I let go" is the sound's way out of WSL:** its bridge to Windows (WSLg's `RDPSink`) holds about 220 ms, so 250 to 270 with the device's own, whatever the block size or `PULSE_LATENCY_MSEC`. What its server says it holds (`snd_pcm_delay`) is anything from 233 to 618 ms: don't believe it. Timed with blips played there and Windows' loopback recording, the two clocks compared over an open pipe to a `powershell.exe` (within 0.1 ms; starting a program for each look is 100 ms off). A typed note takes the app 15 to 18 ms (a tour's `time` step). A quick move is over before it's heard. In the app every control is live while held; a tour's `level` step (`app/src/Tour.cpp`) says so in dB: `hold` a control, `level held`, `drop` it. The Windows app has no such bridge. The bar shows it as DELAY (`app/src/SoundDelay.cpp`). Right after Ubuntu starts the sound server refuses for a few seconds.

## Building here

- Old build products: `gw clean ~/backline` says how much could go, `--now`
  removes it; the last build always stays (Dec 30, 2026: 86 of 200 GB went,
  and the next test, lint and release builds compiled nothing). It leaves the
  project alone while cargo, a test or the app runs. `gw spend` says where
  chats' tokens went.
- Looked at for speed on Dec 30, 2026, and already here: mold, ccache, light
  debug info, nextest, checking only what changed. `cargo-machete` found
  nothing `scripts/dead-code.py` hadn't.
- Do the tests catch faults? `cargo mutants -p <crate> -f <file> -j3` plants
  them, in a copy, and lists the ones no test saw. For rules, not the window.
- AJ's Start menu launcher builds from this same folder: keep the tree
  compiling between edits, not only at commits. Since Dec 23, 2026 it opens
  the full app from `build-release/` (`wsl-check.sh ui`); it was the window
  without an engine before (`wsl-check.sh window`).
- Never build in `build-release/` while the shortcut's launcher is building:
  take `build-release/.launcher.lock` with `flock` first.
- Sound under WSLg needs Ubuntu's `libasound2-plugins`: without it the app
  finds no audio device and says so in its log when you press play.
- A build started in the background inside WSL dies when WSL goes idle. Run
  it as a background task from Windows.
- Archiving a chat stops what it was running. M6's closing tests ended that way,
  half done, with its hand-off already written. So write "pushed" in `next.md`
  only once it is, and in a new chat look at `git status` before believing it.
- **`/tmp` in WSL is emptied** when WSL goes idle between two commands. Keep nothing there.
- Shell: run WSL commands from a script file in the scratchpad
  (`wsl.exe bash -lc "bash /mnt/c/.../x.sh"`); `$(...)` and nested quotes in
  an inline `wsl.exe bash -lc '...'` get expanded by the Windows-side shell
  first and break.
- Read `exit N` in a build log, not the wrapper's own exit code: a script
  that ends in `grep` or `tail` always says it worked.
- Local `wsl-check.sh app`: the smoke test can hang under xvfb while JUCE
  opens its windows (both tries, 5 min each) after all C++ checks pass;
  that is the documented flake, not a failure of the change.
- **An optimised app here:** a Release build links for half an hour in WSL (LTO). `-DCMAKE_BUILD_TYPE=RelWithDebInfo` in a `build-*` folder has none.
- **Build layout (Dec 21, 2026):** JUCE, Tracktion and Airwindows build into `bl_thirdparty` with only their own flags, so Backline changes (version, BL_RT_GUARD, any engine file) never recompile them. `backline_engine`, the tests and the app use `engine/src/EnginePch.h` as a precompiled header. Measured in WSL at --parallel 2 with a real code change: test file 11 -> 6 s, engine .cpp 12 -> 6 s, EditBinder.h 30 -> 15 s, Main.cpp 8 -> 6 s. Time builds with code changes, not touch or comments (ccache replays both).
- An `inline` function declared again in another .cpp links in Debug and not
  in an optimised build. Include the header (`app/src/Folders.h`).
- `juce::String ("…")` asserts on anything but ASCII: use
  `juce::String::fromUTF8`.
- **Commands from Windows:** `wsl -d Ubuntu --exec bash -l` with the script on standard input, always. Without `--exec` the text goes through a second shell, which eats `$`, backticks and quotes; and Git Bash turns a `/mnt/c/...` argument into a Windows path.
- **A name in a command line** goes through `bl_commands::quote` (`quoted_word` in C++), never by hand: `juce::String::quoted` leaves the end open after a name that ends in a quote. In quotes a word is a name, also if it looks like an option (`"--in"`). Awkward names are tested through a save (`awkward_names_survive_a_save`, and the session test in C++).

## Pictures of the app

- A tour leaves the pointer where it last was, and a tooltip comes up in the picture: `point` it
  somewhere empty before `picture` (tour-11, Dec 31, 2026).
- Taking the look book's pictures printed `loro_internal::state: Missing in parent's children` many
  times. Not looked into: see whether a song is losing part of its tree.

- `scripts/showcase.sh <folder> [tour file]` takes pictures of the real app
  with a full song. Look at your work with it, in a narrow window too
  (`tour-7.txt` and `tour-8.txt` do both).
- In a tour file, `say` types into the command line: after `prefs command=false`
  the letters are shortcuts (`r` records). Hide it last.

## CI

- CI status for HEAD: `gh run list --commit "$(git rev-parse HEAD)"` inside
  a script file, then `gh run view <id> --json jobs`. Job logs need
  `gh api --allow-escape-sequences repos/{owner}/{repo}/actions/jobs/<id>/logs`.
- `gh` needs a login shell (`bash -lc`). `cargo deny` isn't installed in WSL:
  licences are checked by CI, security advisories only by the nightly.
- A push cancels the CI run before it, and a cancelled run can still hold
  failed jobs: the macOS and Windows app builds were red for a day behind
  "cancelled". After a series of pushes, let one run finish and read its jobs.
- The Windows and Intel Mac CI runners have no usable OpenGL; the smoke test
  skips painting there (`BL_SMOKE_NO_GL=skip`) and runs the rest.
- CI uses the newest stable Rust, which can be newer than the one here. Its
  clippy can fail on lines that are silent locally.
- A push to main cancels the run before it, and the Mac apps finish last. Several
  pushes close together and nobody has built them: commit as you go, push once.
- **The Windows app to try** is in the nightly pre-release (`session-build.yml`: `gh release list`), or for the last push `Backline-Windows` under a green run on main (`gh run download <run> -n Backline-Windows`), for 30 days. Nobody has seen its window on CI: that machine has no OpenGL, so the smoke test skips painting there, the comparison of what's painted too. The Macs and Linux do paint.

## Sound in a page (M6b, ADR-0019; the code is in `spikes/web-audio`)

- A call into WebAssembly may move its memory, and every view of it from
  before is dead. Call first, then make the view: `const at = x.make(); new
  Float32Array(x.memory.buffer, at, n)`. Not in one expression.
- An iPhone starts sound only inside a tap, and each new `AudioContext` needs
  its own. A private tab there has no file store ("UnknownError").
- A message sent just before `suspend()` may only be read after waking.
- Firefox gives 0 for `baseLatency`: it doesn't say how big its buffer is.
- A sound output shifts by a few milliseconds in its first second. That's no
  dropout.
- Serve with `Cache-Control: no-store` while testing (`test/serve.py`), or the
  browser runs the old file. `test/drive.mjs` runs a script in a real Chrome or
  Firefox.
- GitHub Pages lets a browser keep a file for ten minutes, so a phone can run
  old code after an update. `build.sh` gives each build's files their own
  address (`page.js?81c98d82`).
- GitHub Pages addresses mind capitals: `/Backline/` isn't there.

## Headers and heights in the window

- **Tests of what's on the lanes** use `App::low_tracks` (low rows, a narrow header); without it tracks are as high as their headers need and the demo song runs out of the window.
- **`EditState::row_height` follows the headers** while `heads.fits` is on (`fit_heads`, once a frame): to set it, turn that off (`header.fit off`), as a dragged edge and "fit to the window" do by themselves.
- **Trying the page by script:** eframe listens to `mousemove`, not `pointermove`, and to `pointerdown` and `pointerup`. A press, a move and a release within one frame are a click to it, not a drag.
- **An `egui::Area` remembers its size,** so a list that grows in one gets a scroll bar: give its `ScrollArea` a `min_scrolled_height`.

## Themes and looks

- **A new colour** goes through `Palette::faults` (`cargo test -p bl-webui palette`): change it in `design/themes.json` and read what the test says. Two hues that look far apart can be one to colour-blind eyes; change their lightness, not only the hue.
- **Never `Color32::BLACK` or `WHITE` in the window:** a light theme turns them round. `sight::ink_on(colour)` for words on a colour, `t.text` and `t.bg` for the rest.
- **What `prefs()` says is made twice a frame.** Anything long in it is made when it changes (`Looks::own_lines`).
- **Pictures of a theme:** a line `say theme tide` in a tour for `scripts/showcase.sh`.
- **In the page** egui's dropped file is a handle, not bytes: `web_file()`, then read a slice.

## The guard and the listening level

- **Not a number never leaves a Tracktion plugin:** it's made 0 right after each one, so a check further on finds nothing. Which plugin it was is in `blNotANumber` (`cmake/TracktionFixes.cmake`).
- **C++ tests that compare two playings to the bit fail by chance:** the disk isn't ready at the same block. Play once and put that sound through both ways (`musicIsLeftAlone` in `Guarding.cpp`).
- **`listen` is `take.listen`;** the level's commands are `listening*`.

## Naming tracks in commands

- **A command line the window writes calls a track `n.called`,** never `n.path`: the path is for reading, two tracks can have the same one, and stream-safe mode hides parts of it. `bl_commands::lookup::called` makes it: the path when that's sure, else the id.
- **Which track somebody means** is one rule, `lookup::one`; the window asks it through `SongView::find`.

## Hunting leaks

- **egui keeps the name of every id in debug builds** (up to 10,000 of them), which looks like a leak: count bytes in release.
- **BacklineTests refuses an option it doesn't know;** it used to run every test.
