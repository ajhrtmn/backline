# Changelog

## M0 — Foundation (unreleased)

- Repo layout, licenses (GPLv3 sources, AGPLv3 binary because of JUCE 8), ADR template, ADR-0001 (license and stack), ADR-0002 (Loro chosen over Automerge after a spike).
- Rust workspace:
  - `bl-model`: CRDT project with nested scopes, clips, mixer state, per-user undo, Versions and Alternates.
  - `bl-assets`: content-addressed manifest and the readable project folder.
  - `bl-metrics`: real-time-safe metrics, event ring and rotating logs.
  - `bl-bridge`: the `cxx` bridge.
- C++:
  - `backline_engine` (Tracktion Engine + JUCE + bridge).
  - `EditBinder`: one-way CRDT → Tracktion Edit binding with a golden test.
  - Real-time allocation guard and crash reporter.
- App: main window in the Stripline design system (generated token header, embedded fonts), an arrange view of the nested scope tree, the diagnostics panel and `--smoke-test`.
- CI: Rust fmt, clippy, tests and cargo-deny, plus app build, C++ tests and the smoke test on macOS arm64, macOS x86_64, Windows x64 and Linux x64.

## M1 — Engine up (in progress)

- `bl-model` property tests: random multi-peer edit histories always converge to the same well-formed project; the loader never panics on random or damaged bytes.
- `bl-assets::bwf`: read and write the Broadcast WAV `bext` time reference, so files land at the right timeline position in other DAWs (64-bit positions; audio bytes untouched; atomic writes).
- `bl-assets::write_atomic`: crash-safe file writes (temp file, flush, rename), now used by the manifest.
- `bl-project`: the project bundle (CRDT document + readable folder) with create, open, save, rolling autosave (20 kept), a session lock that detects unclean shutdowns, and crash recovery that merges the autosave losslessly.
- ADR-0003: one sample rate per project; files keep their native rate, with converted copies cached in the background.
- Projects on disk in the app: File ▸ New Project, Open Project, Save (Cmd/Ctrl+N, O, S), Reveal Project Folder; untitled projects Save As into a new folder keeping their history; autosave every 2 minutes; on open, a crash-recovery prompt that merges the newer autosave; the project is saved and unlocked on quit; a project folder passed on the command line opens at launch.
- Bridge: `project_create_at`, `project_open_at`, `save_to_disk`, `save_as`, `autosave`, `recover_autosave`, `close_session`, `add_node`; Rust errors reach C++ as exceptions.
- Tests: bridge disk-session tests in Rust and C++; the smoke test now round-trips a project through a folder and into the UI.
- Audio import: drop WAV/BWF files on an audio track's lane to copy them into `Audio Files` (identical files are reused) and place clips end to end from the drop point. Clip lengths are in project samples.
- Sample-rate cache (ADR-0003): a file at another rate plays from a converted copy in `Project/Cache` (rubato FFT resampler, sizes chosen so there is no sub-sample delay; level and phase checked within 0.002 at six rate pairs). The cache can be deleted at any time.
- Engine binding places clips as Tracktion wave clips; the golden description lists them.
- Undo and redo in the app (Cmd/Ctrl+Z, Shift+Cmd/Ctrl+Z or Ctrl+Y, Edit menu).
- Smoke test: imports a 44.1 kHz file into a 48 kHz project, checks the cache and the engine clip, then undoes and redoes it.
- Plan: inspiration map (§2d); ADR-0003 follow-on for a capture rate.
- Warm restart (plan §2e, layer 1): Backline remembers the open project, playhead, zoom, scroll, collapsed stacks, diagnostics panel and window position in `session.json` (app data), saved within 2 s of any change, and puts them back at launch (`--fresh` skips this). View ▸ Restart Backline (Ctrl/Cmd+Alt+R) saves the song, marks a Version "Before restart (hh:mm)", releases the folder and relaunches into the current build. When the app's own executable is rebuilt underneath it, a bar offers "Restart into new build".
- Collapsed stacks now survive undo, import and recovery.
- Ctrl/Cmd + mouse wheel zooms the arrange view.
- Repository is public (GPLv3). Release workflow builds Windows release binaries and signs them through SignPath once the project is approved; code signing policy added.
- Golden file for the demo project's Tracktion edit committed (reviewed from CI on all four targets).
- Plan §2f: Backline Web (browser), tablet and phone companion; M8b now includes Backline Web foundations.
- Transport: Space plays and stops, Enter or Home returns to the start, click the ruler to move the playhead; a playhead line and a time readout follow playback.
- Audio Settings dialog (File menu): choose the audio device, sample rate, buffer size, inputs and outputs, MIDI devices.
- Versions window (File ▸ Versions…, Ctrl/Cmd+Shift+V): save a named Version, see them all newest first, restore one. Restoring saves "Before restoring …" first, keeps every later Version, syncs like any edit, and one Undo takes it back.
- Fix: the golden description printed "-0.0 dB" on Apple silicon (float round trip); values are now rounded with no negative zero.
- Note for Dev (View menu, Ctrl/Cmd+Alt+N): type what you noticed and keep working. Saved to `Lyrics & Notes/Dev notes/<time> <words>/` (or app data for an unsaved song) with note.md (build, project, playhead), the recent log and a screenshot, and marked as a Version.
- Session build workflow: nightly (only when main has changed) or on demand, Windows Release with Ninja and sccache, all tests and the smoke test, signed via SignPath when set up, published as a `session-…` pre-release listing the changes since the previous one.
- Fix: Versions window didn't compile (rust::Vec has no reverse iterators).
- CI saves screenshots of the real app on every platform (demo song, after an audio import, the Versions window, after a restore) and uploads them as `screenshots-<platform>` artifacts. The smoke test now runs whenever the build succeeds, even if a C++ test failed.
- Recording groundwork (Rust): a finished take is named "<track> take NN", stamped with its timeline position in the BWF `bext` chunk (at the file's own rate, so other DAWs place it correctly), moved into `Audio Files`, and placed as a clip in one undo step (`add_recorded_take`, also on the bridge).
- ADR-0004: every action becomes a named command (`bl-commands`), shared by the GUI, a `backline` CLI (`run`, `script`, `doctor`, `info`), scripts and tests; command log and replay. Added to M1 and the test plan.
- Hardening: hostile-input and fuzz tests for songs, collaborator updates, WAV/BWF, asset lists and file names; failure-injection tests; performance budgets run in release on every push and OS; nightly deep fuzz (20,000 cases, three OSes) plus dependency advisories, opening an issue on failure. Fixes found along the way: unsafe asset paths and links, a real OS session lock, nesting and value limits, absurd WAV headers, streaming BWF stamping, file-name cut/reserved/invisible-character cases, autosaves and a backwards clock. See docs/testing.md.
- Self-describing repo: README for every area (app, engine, crates and each crate, tests, docs, spikes), a new top-level README with badges and screenshots, AGENTS.md, per-area agent notes (app, engine, bl-bridge), code conventions and planned structure cleanups in CLAUDE.md; `bl_model::limits` moved to its own file.
- Fixed: closing a project no longer drops the song from memory if the final save fails. Added `abandon_session` (crash simulation) to the bridge; the C++ crash test now also checks a second copy is refused. CI performance budgets take a stated slack factor for shared runners (`BL_PERF_SLACK`); Windows CI keeps logs from failed runs.
- Command layer (ADR-0004): `bl-commands` turns every action into a named command (song, tracks, mixer, Versions, audio import, asset check) with help, readable errors, lookup by name/path/id, a replayable command log, and a fuzzer of random command sequences. The app reaches it through `run_command` on the bridge.
- `backline` CLI: `new`, `run`, `script`, `info`, `doctor`, `help`. Refuses songs open in the app or holding unrecovered crash work; a failing script saves nothing; `doctor` changes nothing.
- Plan: §2g sound library (Logic's loops where installed, any folders, preview following key/tempo/bar), §2h video after v1 (audio-first, classic Final Cut Pro-style editing, commands and CLI), §2i live-stream friendly (stream-safe mode, action overlay, stream bus, presenter view).
- Stream-safe mode (plan §2i): `bl-privacy` shows home as `~`, and with the mode on cuts paths to their last two parts and hides the user's name, computer name and emails. In the app: View ▸ Stream-Safe Mode (Ctrl/Cmd+Alt+S), a STREAM SAFE badge, a filtered Diagnostics log and filtered dialogs; on the CLI: `--stream-safe` or `BACKLINE_STREAM_SAFE=1`.
- Command bar (Ctrl/Cmd+K): type any command the CLI takes; Up/Down for history.
- View ▸ Show Actions on Screen: each command and shortcut appears in a fading corner strip, for streams and lessons.
- Recorded takes are moved into the project instead of copied (one fewer full read and write).
- Fixed: CLI flags meant for a song command (`--in`) were taken as CLI options; `--title` was ignored; unknown options are now errors.
- Web first (plan §2j): `bl-web` compiles the song and command layer to WebAssembly; `web/` is a page with a Use view (tracks, mute/solo, faders, Versions, undo, command bar, log, stream-safe, action overlay; every control runs a command) and a Dev view that sketches the desktop layout, built and planned. CI builds it, runs a Node test through the compiled core, and uploads `backline-web`.
- Song settings: meter, key, metronome (off / while recording / always, with a level) and count-in (0–2 bars), as commands (`song.meter`, `song.key`, `click`, `click.level`, `countin`) and applied to the Tracktion Edit. Tracks can be record-armed (`arm`). `Recorder` (engine) records armed tracks; wiring it into the app is next.
- Accent: Backline's own orchid (`#E879F9`, 7.6:1 on the background) in four shades; design rules for it and for showing every state more than one way: docs/design/backline-rules.md.
- Canvas GUI (`bl-webui`): the web page is now one canvas drawn with egui from Rust: transport bar, Tracks and Mixer views, long-throw faders (one command per move), R/M/S buttons and the command bar. The same code opens as a native window (`backline-ui`; under WSL via WSLg). The DOM page stays as `classic.html`.
- `scripts/wsl-check.sh`: `app` builds and tests the C++ app in Ubuntu; `watch` rebuilds the page and the native window on every save, and the page reloads itself; `ui` opens the window.
- Plugins: File ▸ Plugins… scans VST3 (and AU on macOS) in a separate process, so a plugin that crashes while being scanned is skipped instead of taking Backline down; the list is kept between runs. CLAP isn't scanned yet: JUCE 8 and Tracktion 3.2 can't host it.
- ASIO on Windows: Steinberg's ASIO SDK 2.3.5 under its GPLv3 option (sources in `third_party/asiosdk`); ASIO drivers show up in File ▸ Audio Settings. The smoke test checks ASIO is offered on Windows.

- Closing the known gaps (Dec 21, 2026): the metronome plays its whole −60 to +6 dB, RF64/BW64 recordings import, convert and normalize, the classic window's undo, redo and Versions run commands, and Tracktion's own messages go to the log instead of bubble windows.

## M2 — Edit window (in progress)

- Clips (`bl-model`): stable ids, fades with four shapes (linear, convex, concave, S-curve, matching Tracktion), clip gain and a gain line (Catmull-Rom, never overshoots), crossfades from overlaps (flat within 0.1 dB with the right shape), and move, trim, split, delete, fade and gain as one undo step each. Audio clips stay on audio tracks, MIDI on instrument tracks.
- Faster snapshots: each track's clips read in one pass, and a cache that only rereads what changed (snapshot after one edit: about 5 ms on a large song).
- `bl-edit` (new): timeline and zoom down to single samples, a waveform peak pyramid, grid divisions with triplets, nudge, smart-tool zones (fade, trim, loop, gain, select, move) tested at every width from 1 to 100,000 px, edit modes (slip, grid, shuffle, spot) as checked plans, and three keymaps (Backline, Pro Tools-style, Logic-style) with single-key mode and a cheat sheet. Zoom draws 32 tracks in 3 ms per frame.
- Commands: `clip.add`, `clip.list`, `clip.move`, `clip.trim`, `clip.split`, `clip.delete` (all with `--mode` and `--grid`), `clip.nudge`, `clip.duplicate`, `clip.fade`, `clip.gain`, `clip.line`, `mono`, `master.mono`. All in the fuzzer.
- Edit window in the canvas GUI: clips with fades and gain lines, drags that run commands, pointer shapes per zone, Ctrl+wheel zoom, keys from the chosen keymap, the edit cursor. Per-track heights (drag a header's edge; snaps to standard heights), Alt+F fits tracks to the window, Alt+Shift+F keeps them fitted, Alt+0 resets.
- Layout (BL-MON-01..04): monochrome with colour only for meaning; inspector (inserts, sends, channel) and plugin browser on the left, loops and lyrics on the right, the master pinned under the tracks. Every pane and section folds; narrow windows fold the side panes and wrap the transport; pane choices are kept.
- One knob for every rotary setting (BL-KNB-01..03), with balance, stereo, dual and binaural pan drawings.
- Mono/stereo switch on every track and on the master.
- Routing, Logic-style: input, output and sends are one click each in the inspector (`track.input`, `track.output`, `send.set` with `--pre`, `send.remove`); "New bus" makes an aux track and routes to it; loops are refused. Audio follows with the M3 mixer.
- Stacks fold in the edit window like Logic's (Alt-click folds or opens all; kept between sessions); summing stacks are marked as busses.
- Engine: clip fades (length and shape) reach Tracktion with clip gain, checked by a C++ test on a real Edit (69 checks).
- CI: the Intel Mac's perf slack is 10×; ASIO SDK typedef fix for JUCE 8 on Windows.
- Ubuntu (WSL) leads: builds, tests and perf run there; `wsl-check.sh test` runs any cargo test.
- Plan: §2l (smart meters, gain-match, presets and templates, plugin management, start browser) and §2m (tempo-following clips, stretch, looping, normalize, freeze, bounce in place, pre/post-fader meters, mono, knob, busses in the track view, track heights, view engine, drawing out clicks) and §2n (routing, hardware inserts, sends to hardware, reamping, printed vs monitor-only input effects, external instruments).

## M3 — Mixer (in progress; report in docs/milestones/M3.md)

- Engine routing: outputs, sends (pre/post), busses, summing and folder stacks, mono on tracks and the master, the track ceiling. Exit tests pass: a phase-aligned null across mixed-latency paths, and a summing stack nulls against bus routing.
- Smart meters on every track and the master (peak, true peak, RMS, LUFS M/S/I, LRA), beside every fader; the master's loudness panel shows the loudness target (`master.target`) and the distance from it.
- The canvas GUI runs inside the desktop app and edits its project (ADR-0005 spike); mixer strips with the master pinned, sections that fold on short windows.
- Inserts (cap 12): slots with a bypass dot, a plugin picker, drag to reorder, settings in the inspector with knobs on control laws, a gain-reduction readout, a hint past 8.
- Backline's own plugins (`bl-dsp`): tone, noise, utility, gate, compressor, true-peak limiter, multiband upward/downward compressor. Tracktion's EQ, reverb, delay, chorus, phaser and pitch shift as inserts. A Stripline slot (passes sound through until plugin scanning lands).
- Auto gain-match and delta listen on Backline's own plugins (`insert.match`, `insert.delta`, `strip.match`).
- The master has its own inserts before its fader (`insert.* master`).
- Strip presets (`strips`, `strip.apply`) and default strips per track kind (`strip.default`).
- Crossfades reach the engine; a null test checks an equal-gain crossfade against the whole file (−89 dB).
- Perf budgets: every built-in under 10 ms per second of stereo (worst 2.7 ms); crossfade mapping of 2,000 clips under 50 ms.
- Launcher (`wsl-check.sh ui`, the Start menu shortcut): numbered steps and cargo's progress bar.
- CI: on the runners with no usable OpenGL (Windows, Intel Mac), the smoke test's canvas step says SKIPPED instead of failing (`BL_SMOKE_NO_GL=skip`, set only there).
- UI copy: no other products' names in the sound library.
- Plan: §2k flavours shelf and free plugin browser, §2m track on/off and clip mute, §2r windows, macros and extensions, §2s Settings.
- Key presets renamed Editor-first and Arranger-first (sessions saved with the old names still load).
- Closing pass (Dec 21, 2026): freeze (`track.freeze`), Airwindows (186 effects, MIT), clip normalize (`clip.normalize`), pre/post-fader meters (`track.meter`), overlapping clips (the later-placed one wins, 10 ms join crossfades, drawn in the edit window; a splice nulls at −138 dB), clip gain lines heard in the engine, the machine budget with a calm notice (`budget`), and the Settings window's audio page (`settings`, `audio`, Ctrl/Cmd+,).
- Modulators (`mod.*`, ADR-0008): LFO, envelope and follower on every plugin Backline runs itself, instruments included; timed by the song, so the same at any buffer size and in a freeze; a violet ring shows the movement on the knob.
- "What is this doing?" (`explain`, `?` over a control): plain words, a drawing and something to try for every built-in setting, mixer control and edit tool; the texts are Markdown in `content/explainers`.
- Fixed: the web page stopped at the start (the machine benchmark needs a clock browsers don't have). The web smoke test now starts and draws the GUI.
- Fixed: freeze rendered while still attached to the audio device.
- Build: the JUCE/Tracktion/Airwindows code is a static library of its own and the engine and tests use precompiled headers (an edited engine file rebuilds in about half the time).

## M4 — Instruments and MIDI (report in docs/milestones/M4.md)

- Opening UX pass: `docs/milestones/M4-ux.md`.
- MIDI clips hold notes in the song document (`bl-model` notes: ids, ticks from the clip's content origin, caps, clamped reading of damaged notes; edits by two people to different notes both kept).
- Commands: `clip.new` (an empty MIDI clip), `note.add`, `note.edit`, `note.remove`, `note.list` (pitches as numbers or names, C4 = middle C; times in beats or ticks; notes by id or `#n`).
- The instrument slot on instrument tracks (`instrument.set`, `.param`, `.bypass`, `.remove`, `instruments`); new instrument tracks start with the stock synth.
- `bl-dsp`: the `Instrument` trait and the stock **Synth** (two band-limited oscillators, resonant low-pass with its own envelope, amp envelope, 16 voices).
- Engine: MIDI clips and an instrument plugin on instrument tracks; notes sound from their own sample.
- Musical typing (`keys.musical [on|off]`): the computer keyboard plays the selected instrument track (A to ; white keys from C, W to P black keys, Z/X octave, C/V velocity); held notes are let go whenever a release could be missed. Live notes reach the synth through a lock-free queue at the start of the next block.
- `note.quantize` (grid, strength, swing 50–75 %, optional ends, `--notes`) and `note.humanize` (seeded nudges to start and velocity; the same seed always gives the same notes, and each note's nudge depends only on its own id).
- Scale lock in the song (`scale.lock` with the song key's scale, a named one such as `D dorian` or `A blues`, or `off`): `note.add`, `note.edit` and musical typing snap to it (nearest tone, down on a tie); `note.toscale` moves notes already written. Twelve scales.
- CI: the smoke test script runs on macOS runners without `timeout(1)` (bash 3.2 empty-array fix).
- Step input (`step.input`, `note.step`): write notes one at a time at the cursor with a chosen length, rests, ties and chords, from the typing keys or the pads.
- Capture (`capture`, `clip.capture`): the last minute played on an instrument track is kept without recording and becomes a clip on request.
- The piano roll (`roll`): in its own window, and in place on instrument tracks 112 pt or taller; draw, move, stretch and delete notes, with velocity bars.
- MIDI FX on instrument tracks (`midifx.add`, `.param`, `.bypass`, `.remove`, `.list`; up to four): transpose, chord, velocity and arp, played on the audio thread before the instrument; a setting changed while a key is held never strands a note.
- Chord pads (`pads`): eight chords of the song's scale, played by mouse or the number keys, with sevenths, inversions and octave; they also write chords in step input.
- Live MIDI input: instrument tracks listen to `MIDI in`; the selected one plays from every MIDI device that is on (`midi.inputs`, `midi.input <n|all> on|off`, per computer).
- Installed plugins by a readable id (`ext:VST3:Name`) as inserts (`insert.add`) and as instruments (`instrument.set`); a song opened where one is missing keeps its slot. The Plugins tab lists instruments, MIDI FX, stock effects and what the scan found, searchable; a click adds one to the selected track.
- Gain-match and delta listen now work on Tracktion's effects and installed plugins too.
- Instrument tracks show INST and their instrument under the name; the inspector shows their MIDI FX, instrument and MIDI input.
- Mixer strips of instrument tracks show their instrument and MIDI FX count; clicking a track's name selects it (the name used to take the click).
- Two more stock instruments: **Keys** (an FM electric piano) and **Drums** (a synthesized kit on the usual drum notes).
- Exit test: an hour of hostile MIDI through every stock instrument and MIDI FX chain leaves no note stuck (`bl-bridge/src/stuck_notes.rs`; a short run in CI).

## M5 — Browser and library (report in docs/milestones/M5.md)

- Opening UX pass: `docs/milestones/M5-ux.md`. ADR-0009: the library's index, and Backline's own loop analysis in place of aubio.
- `bl-loops`: a loop's tempo, key, beats and tags from its own chunks (Apple Loops, ACID), its name, or analysis; and the one rule for how it follows a song, used by the list, the preview and the drop.
- Audio files of every usual kind import: WAV, AIFF, CAF, MP3, M4A (AAC and ALAC), FLAC, OGG. Encoder delay is trimmed, so MP3s start in time.
- Clips can play faster, slower, higher or lower than their file (`audio.import --fit`, `--speed`, `--transpose`). The original goes into the project untouched; the stretched copy is a cache. `track.import` makes a new track for a file, in one undo step.
- The sound library (`library`, `library.add`, `.remove`, `.scan`, `.search`, `.favourite`): your folders, plus Apple's loops where a Mac has them, indexed in place. 20,000 files search in under 20 ms.
- The Loops tab is a browser: search, loops or one-shots, what fits the song, favourites, folders. Click a sound to hear it, use the arrow keys to walk the list, drag it to a track or to empty space.
- Previews (`loop.play`, `.stop`, `.level`, `.follow`) play in the song's key and tempo and start on the next bar. They are heard after the master, and are never metered or exported. What you drop is sample for sample what you heard.
- KEY and TEMPO at the top can be changed there. The right pane resizes, and in a narrow window the side pane you opened last is the one that shows. Long track names are cut short instead of running under the buttons.
- Strips, patches and templates: save a track's inserts (`strip.save`), a whole track or stack (`patch.save`) or a song's setup (`template.save`), and use them in any song. They are plain files in your library folder; saving over one asks first and keeps the old copy. A saved strip can be the default for new tracks. Patch and Strip menus are in the inspector.
- Looping, Logic-style: drag the top of a clip's right edge and it repeats, notched at each time round, landing on whole repeats when close; drag back to play it once. `clip.loop <clip> 4`, `--to <position>`, `off`, and Repeat in the clip's menu. Audio and MIDI; trims, splits, moves and fades work on looped clips.
- The smart tool's edges are easier to grab. The right edge loops above and trims below, the left edge trims, and fades have handles of their own just inside the top corners, where each fade ends. Point at a clip and its handles show and name themselves, on the shortest tracks too. MIDI clips no longer show fades (they never had any effect), and the strip above an open piano roll moves the clip.
- A start page (`start`): new songs from templates (Songwriter, Band, Beat, Voices and yours), recent songs with their tempo, key, length and Versions, and one search across all of it. A Version opens directly; the song as it was is kept.
- Opening or starting another song asks first when the open one isn't in a folder yet.
- Adding a track with its default strip is one undo step.
- Fixed: the engine silently dropped plugins past the fourth on the master, and tracks past 400.
- Fixed: arrows, dots, stars and the pane buttons showed as empty boxes in the desktop app. They come from a small symbol font of Backline's own (`scripts/gen_symbols.py`).
- Fixed: a damaged audio file could make the reader ask for gigabytes and take the app down.
- Fixed: the master row's volume label was cut off, and KEY folded into a column in a narrow window.
- Fixed: a new preview waited for the one before it to finish loading.
- Fixed: `library.search --folder` found nothing when the folder was typed through a link or in another spelling. The browser was never affected.
- Synth, Keys and Drums use less processor time, most of all on Windows. They sound the same.
- Security: SQLite 3.54.1 (rusqlite 0.41) for the library's index. In the older one, a tampered `index.db` with a mismatched `-wal` beside it could return leftover memory (RUSTSEC-2026-0459).

## M6 — Arranging, takes and Compare (in progress; plan in docs/milestones/M6.md)

- **The canvas is the app's window.** The classic one opens with `--classic` until M6 closes. The menu bar is the canvas's own menus (`menu_items`) with the shell's items added, so an item, its key and its button always do the same thing.
- **Play, stop, record and return to start** in the canvas: buttons, Space, R and Enter, the Transport menu, and `transport.play`, `.stop`, `.toggle`, `.record`, `.start`, `.goto`, `.follow`. A bar and a time readout; a playhead the view follows, or doesn't. Refusals say why and what to do. The web page still has no audio and says so.
- Plugging in a MIDI keyboard, or any change to the list of devices, no longer stops the song: it carries on from the same place. It could also stop the first play on a new computer.
- A take can't be lost to a device change any more. The engine deleted the take being recorded whenever its devices changed; now the look for new MIDI devices waits until recording ends, and an audio device that restarts ends the take and keeps it.
- An audio device that disappears while playing stops the transport and says so; a take being recorded is kept. Stopping during the count-in keeps no take. Edits made while recording reach the engine when it stops. Opening another song in the middle of a take keeps the take in the song it belongs to.
- **Time selection** across tracks: drag with the Select tool, or `select.range`, `select.clear`. `range.split`, `range.delete` and `range.duplicate` act on it, or take `--from`, `--to` and `--tracks`; each is one undo step.
- METER opens like KEY and TEMPO. Mixer strips have two rows of switches, so R is whole.
- **Any window size:** what doesn't fit the top bar folds into More, the toolbar's tools and modes into menus, and side panes over the song. Checked from 40 x 40 to 3000 x 2000.
- The plain window (`backline-ui`) has the same menus, and under WSL its own title bar: resizing a window with the toolkit's borders crashed WSL's display server.
- Audio files dropped on the canvas import where they land.
- A frame while playing takes a third less time: a clip is drawn with fewer shapes, and its notes are no longer copied every frame.
- Speed tests: a frame while playing with 1,000 clips in view stays under 4 ms, and a stopped, idle canvas draws nothing. The library search test lets one stalled search go but still fails a slow one.
- **The sound keeps going while you edit** (ADR-0010). Only what changed goes into the engine, so everything else plays on, sample for sample. Until now every edit, a fader move included, built the whole song again: over 100 ms on 64 tracks, and a reverb's tail was cut for over a second. Now a fader or clip move takes under 1 ms.
- Edits during a take go in at once when they can't harm it: faders, plugin settings, sends, clips on other tracks. The rest still waits until recording stops.
- A changed sample rate still builds the song again. Diagnostics counts those and says why.
- **Low latency mode really takes the delay away.** It switched plugins off but their delay stayed. The badge now shows what's left too: a delaying plugin on a track you aren't monitoring still holds everything back.
- Fixed: a recording could stop by itself a moment after it began, while Backline went on showing it.
- Fixed: a bypassed built-in plugin that adds delay (the limiter) made its track play early, by 1.6 ms.
- Fixed: takes in a new song were placed 1.6 ms early, for the bypassed limiter on its master.
- Fixed: the settings file grew by two lines for every track ever made, each song and edit included, and slowed everything that used it. The old lines go at the next start.
- Hosted plugins on the master gain-match and delta-listen like anywhere else.
- Meters no longer read the whole song 30 times a second.
- **Tempo and meter can change during a song** (ADR-0011): steps, ramps and new meters, in `tempo.add`, `.move`, `.remove`, `.ramp`, `.list`, `meter.add` and `.remove`. A row above the bar numbers appears with the first change: drag a change, double-click to add one, right-click for the rest. Right-clicking the ruler works too.
- **Clips stay on their bars** when the tempo changes; `clip.follow off` (or the clip's menu) keeps one at its own time, and the clip says so.
- Grid, click, notes, delays, modulators, arp and previews all follow the tempo where they are.
- A new tempo or meter while playing no longer builds the whole song again.
- Fixed: in 6/8, 7/8 and other eighth meters, notes in clips played at twice their speed.
- **Recordings follow the tempo** (ADR-0012), at the same pitch, through steps and along ramps. After a tempo change a quick copy plays within a second, clips under the playhead first; the better one (Rubber Band) takes over when it's ready, without a gap or a click. The top bar counts the clips still being stretched.
- **Stretch a clip:** hold Alt (Option on a Mac) and pull its edge; the number beside it says how many times as long it gets. Also `clip.stretch <clip> start|end <place>`, `clip.stretch <clip> 1.5x` and `clip.stretch <clip> off`. It snaps, shuffles and undoes like a trim.
- A freeze waits for the better copies, so a quick one never ends up in a file.
- Stretched copies are kept in the song's cache, up to 10 GB; the longest unused go first. Deleting the cache is safe.
- Stretched clips from earlier versions keep their places and sound better: they are made again with the new stretcher.
- Fixed: a clip that started or changed under the playhead could be silent for a moment, and a recording clicked when the tempo changed where you were playing.
- **Cycle, punch and takes** (ADR-0013). Drag in the top of the ruler for a cycle, or press C; the punch range is under it. Every time round is a take of its own, and all of it is one file and one undo step. The last whole pass plays; `takes <track>` lists them. Pre-roll and post-roll in bars, in the ruler's menu.
- **Punch in while it plays:** R punches in, R again punches out, and the song plays on. Nothing you played at either end is missing, and the rest of the pass is kept, so a late punch can be pulled open.
- **R on a stack** records the armed tracks in it, or the one you selected last in it, and says which.
- Takes line up with the song to the sample, also through delays in the device and the plugins.
- **A recording survives a crash.** The next start offers it, up to the last second.
- A full disk stops the recording, says so, and keeps what was written.
- A moment of overload no longer puts a hole in a take: the engine used to skip the next block, input included.
- Recordings over 4 GB come in as takes.
- Fixed: a new track, a send or the start of a recording could cost a tiny piece of sound while playing.
- Fixed: on a slow computer the music could go silent for a moment, a second or two after a tempo change.
- **Each armed track records its own input**, or a stereo pair. The list shows what your interface has, by the names it gives its channels. A track with no input, or one your interface lacks, says so before anything starts.
- **Monitor on or off** for each audio track and each stack (the headphones; `monitor <track>`): whether you hear it through Backline while it records. A stack's switch is for every track in it. It works in the middle of a take, and the recording is the same either way.
- **Clips show their waveforms**, solid and in the clip's colour, sharp from the whole song down to single samples. Gain, fades, loops and stretches shape them as you hear them; a stereo file has two lanes.
- **Export the song as a WAV** (File menu, or `song.export`): 24-bit stereo, just as you hear it, without the click and with the last echo. You can go on working while it's made.
- Fixed: a mono file could play on the left only, and 32 inputs took half a gigabyte of memory.
- Fixed: a freeze waited for ever for a sound file that can't be read.
- **Take lanes and comping** (ADR-0013). Click "5 takes" under a track's name, or press Shift+T, and its takes open under it. Drag over the part you like and press U, or the Use button; Alt-drag uses it at once. What plays is lit, the rest is dim. The joins are crossfades, and a take never changes.
- **Pick with the keys:** select a stretch on the track, go through its takes with Up and Down, press U.
- **Listen to one take alone** (its headphones, or L): the comp is untouched, and exports and freezes never have it.
- **Playlists:** `comp.keep` sets the comp aside as a take, `comp.new` starts an empty one, `comp.swap` (the arrow on a lane) trades it for another. Takes can be renamed and coloured.
- **Fades you can see and pull.** Pull a clip's top corner for a fade, and a join's handles for a crossfade: the length shows while you pull, and nothing is split or made. Click a handle for its shape. Also `clip.crossfade`, and Fade and Crossfade in the clip's menu.
- Fixed: very rarely, a song started 5 ms late and lost its first notes' attack, in a recording too.
- Fixed: a short piece of a loop could drift by up to half a millisecond where the tempo changed once inside it.
- Fixed: after restoring a Version, undoing further back could bring a deleted track back without its clips, and then Undo stopped working.
- Fixed: clearing the cache stopped at the first file that was in use.
- Fixed: closing a song right after recording, on a disk that needed more than two seconds, left the takes out of the song.
