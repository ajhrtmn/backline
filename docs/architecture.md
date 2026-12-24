# Backline architecture

Kept current with each milestone. Decisions are recorded in `docs/decisions/`. The product plan is in `docs/plan.md`.

## Module boundaries

```
 ┌───────────────────────── app/ (C++, JUCE GUI) ─────────────────────────┐
 │ MainWindow · ArrangeView · DiagnosticsPanel · LookAndFeel (tokens)     │
 └──────────────┬───────────────────────────────────────┬─────────────────┘
                │                                       │
 ┌──────────────▼──────────── engine/ (C++) ─────────────▼─────────────────┐
 │ EditBinder (CRDT → Tracktion Edit) · CrashReporter · RealtimeGuard     │
 │ Tracktion Engine (edit model, playback, plugins) · JUCE (I/O, GUI)     │
 └──────────────┬─────────────────────────────────────────────────────────┘
                │ cxx bridge (bl-bridge: bl/bridge.h)
 ┌──────────────▼──────────── crates/ (Rust) ──────────────────────────────┐
 │ bl-model   CRDT project document (Loro): scopes, clips, Versions, undo  │
 │ bl-assets  content-addressed manifest, readable project folder          │
 │ bl-record  recordings and exports to disk: files, passes, crash journal │
 │ bl-loops   what a loop is (tempo, key, tags) and how it follows a song  │
 │ bl-library the library folder: sounds (SQLite index), saved strips,     │
 │            patches and templates, recent songs                          │
 │ bl-templates  the saved-setup file format, and putting one on a song    │
 │ bl-metrics lock-free audio-thread metrics + event ring, log files       │
 │ bl-bridge  the only crate C++ sees                                      │
 └─────────────────────────────────────────────────────────────────────────┘
```

**Rust owns logic; C++ owns engine integration and GUI.** The crates below `bl-bridge` don't depend on JUCE, Tracktion or `cxx`, so they also build for WASM (the web companion, M8b).

## Data flow

1. **Every edit goes into the CRDT document** (`bl-model::Project`), whether it comes from the UI, an undo, or a collaborator's update arriving over sync.
2. **The document is the single source of truth.** `EditBinder` mirrors it one way into Tracktion's `Edit`, which plays it. Only what changed is applied (ADR-0010), so everything else plays on.
3. **Tracktion's own undo is off** (`numUndoLevelsToStore = 0`). Undo is per-user and lives in the CRDT (Loro `UndoManager`), so it only undoes *my* changes. `bl-model/src/steps.rs` owns it: restoring a Version is two steps underneath (deleted tracks back as they were, then the rest) that are undone as one, and an undo that fails leaves the song as it was.
4. **Audio never enters the document.** Clips hold an asset id; `bl-assets` maps ids to files by BLAKE3 hash in `Project/assets.json`.

## Notes and instruments (M4)

- **Notes live in the document**, in a MIDI clip's `notes` map (note id → `[pitch, start, length, velocity]`), times in ticks (960 a quarter note) from the clip's content origin (`start − offset`). Trims and splits move the clip's window over the notes and never rewrite them; clip edits never touch the `notes` map, so a note edit and a clip move by two people merge. Note ids come from this peer's operation counter (`n<counter>@<peer>`), so they are unique without a lookup. `bl-model/src/notes.rs`.
- **The instrument slot** is an insert-shaped map (`instrument`) on instrument tracks only (`bl-model/src/instrument.rs`); commands `instrument.*` in `bl-commands`. A new instrument track starts with the stock synth.
- **Instruments are a second bl-dsp trait**, `Instrument` (notes in, sound out), beside `Processor`. Rules every instrument keeps: a note-on at frame *n* sounds from frame *n*; a note-off releases every voice on that pitch; all-notes-off and silence never leave a voice. The stock `Synth` is two band-limited oscillators, a state-variable low-pass and two envelopes, 16 voices with reuse-then-steal-oldest.
- **Engine path:** `EditBinder` places MIDI clips (Tracktion `MidiClip`, notes in beats) and puts an `InstrumentPlugin` first on the track. On the audio thread it copies the block's MIDI into a fixed array of `BridgeNoteEvent`s and calls `Instr::rt_render` (`bl-bridge/src/instrument.rs`), which caps events at `bl_dsp::MAX_EVENTS` (extra note-ons dropped and counted; lost note-offs release everything) and splits long blocks. Settings and all-notes-off/silence cross threads as atomics.
- **Transport (M6 piece 1):** `transport.*` are window commands: `bl-webui/src/transport.rs` turns them into requests, the frame carries them out (`CanvasFrame.transport`), and `engine/src/Transport.{h,cpp}` runs them or says why not. The app polls it 60 times a second and hands the state back (`set_transport`); a frame is asked for only when that state changed, so a stopped song draws nothing. Meters are fed at 30 Hz. No state means no engine (the web page).
- **Device changes:** when its list of devices changes, Tracktion clears every playback context: playing stops (its own timer sees the playhead still) and a take is *deleted* (`EditPlaybackContext::clearNodes`). `Transport` guards both: it plays on when a stop comes within 300 ms of a device change, and while recording it holds the MIDI rescan and watches the audio device, ending the recording itself first. Anything new that changes devices must not run during a take.
- **Edits while it plays (ADR-0010):** `Project::engine_song` reads the song for the engine (clips shared with the last one, so an edit doesn't copy them). `engine_plan(old, new)` (`bl-bridge/src/steps.rs`, pure Rust) returns `BridgeStep`s; `EditBinder::apply` carries them out and works nothing out itself. Tracktion's objects that go on are kept, and its new graph takes their state over. Every field is destructured in `steps.rs`, so a new one doesn't compile until someone decides which step it needs. A changed sample rate still builds everything again (`EditBinder::rebuild`); Diagnostics counts those and says why. Opening another song always rebuilds. Rows (`meterForNode (i)`) are those of `EditBinder::getSong()`, not the project's: during a take it can be behind.
- **Tempo and meter map (M6 piece 3, ADR-0011):** `TempoMap` (`bl-model/src/tempo.rs`) is the only place that turns musical time into samples and back. It's worked out once when the song's tempo or meter changes and shared as an `Arc` (`ProjectSnapshot::tempo`), so "did it change?" is a pointer comparison. Everything that counts beats takes the map, never a BPM. A lookup is a binary search and one multiply. A ramp is sixteen steps of constant tempo to a quarter note, at most 16,384 in a song, and Tracktion gets those same steps, never its own ramps.
- **Where a clip is (`bl-model/src/place.rs`):** once a song has had a tempo edit, a following clip also stores its place in musical time (`at`, in 1/65,536 tick), and its samples are worked out from the map. Until then a song is stored as in M5. `clip.follow off` keeps a clip at its samples. A MIDI clip's notes go through its `NoteClock` everywhere: engine, drawing, step input.
- **Tempo in the engine:** `StepKind::Tempo` hands Tracktion the whole list in one go (`EditBinder::setTempo`); playing goes on from the same beat. It waits during a take. `EngineSong::tempo_steps` says two things Tracktion needs: a tempo single precision can't hold is said twice (`hold`), and every beat is a billionth of a second late, so none falls on the edge of a block. Our own plugins share one `SongClock` (`bl-bridge/src/clock.rs`) and ask it at the playhead's place.
- **Recording and edits:** `rebind` passes the nodes being recorded (`Recorder::getRecordingNodes`). `engine_song_during_take` lets in values (faders, switches, plugin settings, send levels, names) and clips and notes on tracks that aren't recording. Whatever makes, moves or removes a track, plugin or route, or changes the delay in the graph, waits for the end of the take (`rebindWanted`): the track being recorded must stay, and new delay would move the sound the player plays to. When the take ends `Recorder::releaseInputs` lets go of the track. `closeCurrentSession` stops and calls `Recorder::flush` first, so a take always lands in its own song.
- **Recording (M6 piece 5, ADR-0013):**
  - *Who does what:* `Transport` decides, `Recorder` (`engine/src/Recorder.cpp`) puts an ear on the audio input, `bl-record` writes the files and works out the passes, `bl_project::recording` names them and `bl_model::takes` puts them in the song, in one undo step. Tracktion records nothing; its record mode only counts in and clicks. An input is heard through a track only while it's recorded.
  - *What lines up:* each block arrives with the engine's sync point (its sample count, the song's place, beats played, the cycle). From those the recorder knows where the song started, went round and jumped. A take is shifted by the device's delays, the graph's, and the two samples Tracktion's file reader is late.
  - *By hand:* while a song with something to record plays, the recorder listens to a file. R marks the frame, so nothing before or after the key is missing; a file nobody punched into is deleted.
  - *One file:* per track, from start to stop, however many passes. `Clip.from_take` says which take a playlist clip came from. Takes never reach the engine.
  - *Crashes:* the WAV's sizes are brought up to date every second and a journal beside it says what the file is. `unfinished_recordings` finds those at the next start; the app offers to keep them.
- **The cycle** (`engine/src/Cycle.cpp`, the only place that sets Tracktion's loop): the playhead loops only while it really is in the cycle, or on its way in. From past its end it plays straight on. To record round one shorter than two seconds Tracktion is started with a longer one, and the audio thread puts the right one back before the first block plays (`rt_hold`).
- **Overload:** Backline turns off Tracktion's habit of playing a silent block after one that took too long. That block's input was lost and the song waited; now a late block can click, and the take has every sample.
- **The app's window:** `app/src/CanvasWindow.h`; `BacklineApplication.h` is the shell (files, session, engine, menus). `mainComponent` is null unless `--classic`. The canvas gets every key except the shell's own (`shellKey`). Its view and place are kept in `SessionState::canvasState`.
- **Time selection:** `EditState.range` (from, to, first and last track). A `range.*` line without `--from` gets the selection filled in (`App::fill_range`) before it runs, so the command log always holds the whole command.
- **Bars that fold:** `bl-webui/src/fold.rs` picks what fits from measured widths and priorities; `app/bar.rs` lists the groups. Add a group there, not a second row.
- **Musical typing** (`keys.musical`, a window command: `bl-commands/src/window.rs`, never logged or undone). Key map and never-stick rules in `bl-edit/src/musical.rs`; the window's key events become `LiveNote`s in `bl-webui/src/live.rs`, which lets go of every held note when a release could be missed (typing off, selection moves, the command line takes the keyboard, focus lost). Each canvas frame hands them to the shell, which calls `EditBinder::playLive` → `InstrumentPlugin::playLive` → `Instr::play_live`: a 256-slot `rtrb` queue drained at the start of the next block, before that block's MIDI and after any silence. Key-to-sound is one block plus the device's own latency; the synth adds none.
- **Note tools:** quantize/swing/humanize rules in `bl-edit/src/timing.rs` (humanize is a splitmix hash of seed and note id: deterministic, no system randomness). Scale lock is song data (`bl-model/src/scale.rs`, `SongSettings::scale_lock`) so every peer and tool snaps alike; musical typing remembers the pitch it sent for each key, so a lock change while a key is held can't strand a note.
- **MIDI FX** (`bl-dsp/src/midifx.rs`): a chain of up to four (`MidiChain`, kept on instrument tracks as `midi_fx`, insert-shaped; commands `midifx.*`) runs on the audio thread between the block's sorted events and the instrument, ping-ponging two fixed `Events` buffers. Each FX remembers what it sent for every input pitch (`NoteMap`), so a setting changed while a key is held still releases the notes it started; an off that doesn't fit releases everything. Stock: transpose, chord, velocity, arp (tempo from the song's first tempo).
- **Chord pads** (`pads`, a window command): eight diatonic chords of the scale lock (else the song key, else C major), rules in `bl-edit/src/pads.rs`; pressed pads go out as live notes, or into step input while stepping.
- **Live MIDI inputs:** a song only says an instrument track listens to `MIDI in` (`Input::Midi`); which devices are on is per computer (`midi.inputs`, `midi.input <n|all> on|off`), kept by Tracktion. `engine/src/MidiInputs` points every enabled physical input at the selected listening track and nowhere else.
- **Clip mute, clip colour and track on/off (§2m):** `Clip.muted` and `Clip.colour` (0 follows the track, 1–6 a band colour) live in the clip map; `clip.mute` / `clip.colour` take comma lists as one undo step. A muted clip is left out of the engine's clip list (and of crossfade planning). `NodeSnapshot.active` is the node's own switch (stored as `off`); `on(parents_on)` folds in the stacks above. The bridge marks a node `active` only when it and its stacks are on; the binder builds such a track empty and muted (no inserts, instrument, MIDI FX, sends or meter) and lists none of its clips, so it costs no CPU.
- **Sidechain:** `Insert.sidechain` (a node id) keys a compressor or gate from another track. The model refuses loops (`routing::reaches`), the track itself and the master. In the engine, `DspPlugin` reports two extra inputs for keyable kinds; the binder sets Tracktion's sidechain source and wires, and Tracktion delivers the source track's sound (taken before its mute) on channels 3-4, which `applyToBuffer` passes to `rt_process_keyed` and then clears.
- **Low latency mode:** an app state, not a song edit (`lowlatency`, Alt+L, `--auto` while armed). The canvas frame carries `low_latency`; the shell calls `EditBinder::setLowLatency` and rebinds. `settlePlugins` then bypasses plugins that add delay on armed tracks, their stacks and the master (all tracks if none is armed) and takes them out of the playback graph (`EngineBehaviour::bypassedLeaveGraph`, `DspPlugin::setLeftOut`), since Tracktion otherwise keeps a bypassed plugin's delay. The badge shows the delay all plugins together add, before and after: every track waits for the slowest, so a plugin left on elsewhere counts. It changes the graph, so during a take it waits.
- **Bypass keeps time:** a bypassed plugin of ours that adds delay passes the dry sound just as late (`Dsp::set_bypass`), so its track stays in time and switching makes no gap. On the master, where there's nothing to stay in time with, it leaves the graph instead. That matters for takes: Tracktion shifts them by the graph's reported delay.
- **Clip gain lines:** the bridge sends each clip's line as a gain table (one entry per 64 samples from the clip's start); `ClipGainPlugin` on the clip's own plugin list applies it.
- **Machine budget (§2q):** `bl_dsp::bench` times a typical strip; `bl-webui/budget.rs` turns that into units and a song's cost; the shell feeds the engine's live load; the transport bar warns, never refuses.
- **Settings (§2s):** the canvas draws the Settings window; the shell feeds `BridgeAudioSetup` and applies `audio` requests through JUCE's device manager.
- **Click level:** Tracktion's click volume covers -14..0 dB; `EditBinder::setClickSounds` writes its click sounds scaled by the rest (temp folder, by level) and points the engine at them.
- **RF64:** `bl-project/src/rf64.rs` reads RF64/BW64 headers and samples; hound stays for RIFF.
- **Overlapping clips (§2p):** `Clip.layer` (placing or moving puts a clip on top; the track meta keeps a `clip_layer` counter). `bl_model::layout(clips, rate)` gives the pieces that play (top clip wins) and a crossfade per join (`JOIN_CROSSFADE_MS`, or the top clip's own fade at that edge), on the top clip's side where the hidden clip has audio. bl-bridge `xfade::engine_clips` turns pieces into engine clips that reach into the hidden audio for their crossfades; the view carries `crossfades` per node and `layer` per clip for drawing.
- **Comping (ADR-0013):** `bl-model/src/comp.rs`. `promote` lays a part of a take on top of the playlist, half a join's crossfade past each end, so no other clip changes; beside a part of the same take it becomes one clip with it. `swap`, `keep` and `new` trade the playlist with takes. The lanes are `bl-webui/src/take_lanes.rs`: which are open and which take is heard are the window's (`take.lanes`, `take.listen`), never the song's.
- **Crossfades by hand:** `bl-model/src/crossfade.rs` opens a join both ways, as far as each clip's sound goes. `bl-webui/src/fades.rs` draws fades and crossfades and is the only place that does.
- **Looped clips (§2m):** `Clip.repeat` (`bl-model/src/repeat.rs`) is the stretch of the source that goes round; `length` covers every repeat and `offset` is where in the stretch the clip starts, so trims and splits keep every repeat in step. `Clip::passes` is the one place that says what plays when; drawing, the engine and the tests all use it. bl-bridge `loops.rs` hands the engine one clip whose Tracktion reader goes round the loop inside it (at most 1,000 times); files are at the song's rate, so it is exact and never drifts. Not one engine clip per pass: a clip that starts at the top of its file begins with three empty samples (Tracktion's resampler filling), a click at each join. A MIDI clip has its notes written out (at most 200,000). A clip cut to one pass is an ordinary clip again, and an unlooped clip saves and fingerprints exactly as before.
- **Airwindows:** `bl_dsp::AIRWINDOWS`, generated by `scripts/gen_airwindows.py` (rerun it when the Tracktion submodule moves). Host is `Engine(kind)`; the binder sets their settings by position through `AirWindowsPlugin::parameters` (Dry/Wet is left out on both sides), since Tracktion restores them from a chunk, not named properties. `registerBuiltInPlugins` calls `initialiseAirWindows`.
- **Freeze:** `NodeSnapshot.frozen` = {asset, length, fingerprint} (bl-model `freeze`). The bridge plays a fresh freeze as one clip and sends no inserts, instrument, MIDI FX or mono for it; a stale one (fingerprint differs) plays live. `track.freeze` is a window command: the canvas queues node ids in the frame, the shell calls `EditBinder::renderFreeze` (fader and pan at unity, output to the main mix, solo-isolated, render job run in place) and `Project::freeze_track` (imports the file, records the freeze), then rebinds. Stacks don't freeze yet.
- **Folded stacks (§2p):** a folded stack's lane draws its tracks' clips in thin rows; each is a hit carrying the ids of the stack's other clips in its range, and a drag emits `clip.move a,b,c <start>` (the first lands, the rest keep their distance; one step). `Project::together` nests: an inner group joins the outer undo step.
- **Installed plugins** are kept by a readable id, `ext:<format>:<name>` (`bl_dsp::hosted_id`), the same on every computer (scan ids carry file hashes). `EditBinder` finds them in Tracktion's known-plugin list by format and name; missing ones keep their slot and pass sound (an instrument plays nothing). Their own state is kept across every rebuild in memory and in the song by hash, and `insert.open` / `instrument.open` open their windows (ADR-0006; inserts carry a lasting `uid` for this). Live notes reach an installed instrument through `AudioTrack::injectLiveMidiMessage`; its MIDI FX run in an `InstrumentPlugin` in MIDI-only mode just in front of it (`Instr::rt_midi`: notes through the chain into a reserved array, controllers passed untouched, offs sent for whatever it holds on a stop or a lost off). The Plugins tab lists the scan, capped at 2,000 and cleaned.
- **Modulators (ADR-0008):** LFO, envelope and follower on any plugin Backline runs itself, stored in the plugin's own entry (`bl-model/src/modulators.rs`, commands `mod.*`), up to 4 per plugin and 8 settings each. `bl_dsp::ModRack` runs them beside the plugin's DSP in 32-frame steps lined up with the song position, which `rt_place` passes in when playing or rendering; so the result is the same at any buffer size, after a jump and in a freeze. No locks or messages on the audio thread. Where each knob stands goes back as atomics (`EditBinder::modulationFor` → `CanvasUi::set_modulation`) and is drawn as a ring on the knob.
- **Automation (ADR-0014, M6 piece 7).** Each step is one place:
  - *The song:* `bl-model/src/automation.rs` (`Lane`, `LanePoint`, `LaneTarget`, `LineShape`), on a track or the master, at most 20,000 points. Values are in the setting's units, places in grains. `auto.*` is `bl-commands/src/automation.rs`; it knows each setting's name, range and law.
  - *The curve:* `bl_dsp::Curve` takes points as frames and shares of a control's travel, and is the only thing that says what's between them, for drawing, playing and tests. `bl-bridge/src/lanes.rs` makes one per lane from the `TempoMap`, shares it (`Arc`), and keeps the old one when nothing in it changed.
  - *What Backline runs:* `GainPlugin` (fader, pan, mute, sends) and `ModRack` (our plugins) read the curve themselves in 32-frame steps lined up with the song; modulators add to it. Old curves are freed off the audio thread.
  - *Everything else* (Tracktion's effects, Airwindows, installed plugins): the curve is thinned into Tracktion's own for that parameter (`EditBinder::followLines`), read every 128 frames at 44.1 and 48 kHz. A lane for a plugin that isn't there waits: it's in the song, and nothing plays it. The first edit after a scan finds the plugin, or after the plugin list's window is closed, tries it again.
  - *Changes:* a `BridgeStep` per strip, only when its lanes changed. Never a rebuild.
  - *The window:* `bl-web/src/lanes.rs` (`LaneView`, its curve made when first needed), `bl-webui/src/auto_lanes.rs` (drawing, gestures, menus) and `app/automation.rs` (what moved last). Which lanes are open is the window's, not the song's. A lane's line is worked out again only when the lane, the view or the tempo map changes.
  - *Installed plugins' settings:* the window asks for a plugin's names once, when a menu or lane needs them (`CanvasFrame.plugin_settings`), and the shell answers with `set_plugin_settings`. `EditBinder::onTouched` tells which was moved in the plugin's window, by Tracktion's `ParameterChangeHandler`.
- **"What is this doing?":** `content/explainers/*.md` (format in its README) are checked and embedded by `bl-explain`, a pure crate: `card(topic)`, `search`, `pages`. A control names its topic with `.explains("mixer.fader")` (`bl-webui/src/explain.rs`): the first sentence becomes its tooltip and `?` over it opens the card. `explain <words>` opens the same card, or prints it on the command line. `bl-explain/tests/coverage.rs` fails when a plugin setting has no explainer. Installed plugins get their category's page.
- **Gain-match around plugins Backline doesn't run** (Tracktion's effects, installed plugins): `EditBinder` puts a `MatchPlugin` tap before the plugin and a trim after it, sharing one Rust `Matcher` (`bl-bridge/src/matcher.rs`, `bl_dsp::GainMatch`); bypassing the plugin bypasses both.
- **Loops (M5, ADR-0009):** `bl-loops` is pure: `Facts` (tempo, key, beats, tags, each with its source) from chunks, names or analysis, and `fit(facts, song, follow) -> Stretch`. Everything that follows the song calls `fit`, so the list, the preview and the drop agree.
- **Reading audio:** `bl_assets::decode` wraps Symphonia (panics caught, sizes capped, encoder delay trimmed); `bl_assets::loops` gives a file's `Look` by a `glance` (chunks and name) or a `listen` (analysis too).
- **Stretched clips** (ADR-0012, M6 piece 4). The engine only ever plays plain files. Each step is one place:
  - *What a clip plays:* `bl-bridge/src/steps.rs` turns a clip's stretch and the song's `TempoMap` into a `Sound` (a time map, a transpose), so a clip that follows gets one copy that bends along every tempo change under it. Positions, lengths and offsets count the sound as it plays; loops, trims, fades and the gain line stay with the music.
  - *Making copies:* `bl_project::copies` (one service per open song, its own low-priority threads). Its order: quick pieces round the playhead (the light stretcher, `bl_dsp::stretch`), then the good copy (`bl-stretch`, Rubber Band) of what is heard soonest, then the rest. The key is the recording, rate, map, transpose and the stretcher's name, so a new stretcher never plays an old copy. The cache keeps to 10 GB (`CACHE_LIMIT`) and loses what has been unused longest; what the song plays now is never cleared.
  - *Dressing:* `bl-bridge/src/dress.rs` gives the engine a clip's good copy, or its quick pieces joined by short crossfades, or nothing yet. When a good copy arrives while its clip is playing, it takes over a quarter of a second ahead with a 10 ms crossfade (`hand_over`).
  - *Who asks:* the app looks when `copies_version` has moved, not every frame. After a tempo change the engine keeps playing the old state until something is ready for the new one, a second at most. Freeze refuses a row that still plays quick pieces (`EngineSong::rough`), so a render never holds one; bounce (piece 9) must ask the same.
  - *Jumps:* `SeamPlugin`, first on each audio track, takes the size of a jump out over 5 ms when the engine moves the playhead or swaps a file. Tracktion does neither smoothly.
- **Sound library:** `bl_commands::library::SoundLibrary` is the port, `bl-library` the adapter: `library.json` (your folders and favourites, never thrown away) and `index.db` (a cache). One thread scans and listens; searches run on the GUI thread. The shell opens it once and hands it to each project (`Project::use_library`); commands reach it through `Workspace::library`. The web page has a pretend one (`bl-web/src/sounds.rs`), so rusqlite stays out of WebAssembly.
- **Previews:** `bl_dsp::preview::Player` decides when and where a sound plays (real-time safe). `bl-bridge/src/preview.rs` is the deck: its thread conforms the file with the same code a drop uses, a lock-free queue hands it over, and finished sounds come back to be freed. `engine/src/PreviewPlugin` adds the deck to the master after its meter and does nothing in a render. The browser asks through the canvas frame (`PreviewAsk`), and the bridge answers without C++.
- **Strips, patches and templates (M5):** one readable JSON format (`bl-templates`, pure): a strip is inserts, a patch is one track or stack, a template is a song's tracks and settings; never clips or audio. `capture` reads one from a song and `apply` puts one on, with new ids; sends and outputs to tracks outside it are kept by name and joined up again if the song has them. `TemplateStore` is the port; `bl_library::Templates` the adapter (`Strips/`, `Patches/`, `Templates/`, replaced files in `Old Copies/`, installed plugins' settings by hash in `Plugin States/`). Stock song templates are short command scripts in `bl-commands/src/templates.rs`.
- **Start page:** `bl-webui/src/app/saved.rs` draws it. Templates and recent songs come through the `Song` trait (`with_templates`, `recent_songs`), so they are read only when something changed. What only the shell can do (`song.new`, `song.open`) leaves the frame as `song_requests`; `Main.cpp` acts after the frame, since that replaces the project being drawn. `project_create_from` builds the whole song before the open one is let go, and removes its folder if the template fails. `recent.json` keeps a card per song (tempo, key, length, Versions), so the page never opens songs to draw itself.
- **Saving a setup with installed plugins:** their settings live in the plugin until asked. The canvas holds the save for one frame and asks the shell to read them first (`keep_plugins`).
- **Engine limits:** every engine is made with `bl::EngineBehaviour` (`engine/src/BuiltInPlugins.h`). Tracktion's defaults (4 master plugins, 400 tracks) drop what goes over without an error.
- **Stuck-note fuzz** (`bl-bridge/src/stuck_notes.rs`): every stock instrument behind four MIDI FX chains, through the same `rt_render` and `play_live` calls the engine makes, for an hour of simulated time from a seed; a short run of the same stream in CI.

## Threads

| Thread | Does | Must not |
|---|---|---|
| Audio (device callback, Tracktion graph) | DSP, `rt_*` bridge calls | allocate, lock, log, do I/O, call any non-`rt_` bridge function |
| Message (UI) | GUI, CRDT edits, the binder's steps | block on disk or network |
| Metrics drain (`bl-metrics-drain`) | Moves audio-thread events into the log every 50 ms | — |
| Log writer (tracing-appender) | Writes rotating log files | — |
| Recording's writer (`bl-record::Tape`), export (`Export`), waveforms (`bl-project::Waves`, two) | Files being recorded, the song's mix, outlines and samples to draw | touch the Edit or the document |
| Background workers (from M1) | File writes, BWF stamping, MIDI mirroring, analysis, proxies | touch the Edit off the message thread |

**Enforcement**

- `bl::rt::ScopedNoAlloc` replaces global `operator new` in Debug builds (`BL_RT_GUARD=1`), so any allocation inside the guard is counted. The diagnostics panel and the smoke test fail on any violation.
- The `rt_*` bridge functions only touch atomics and a fixed `rtrb` ring, taken with a try-lock that never waits. When the ring is full or busy, the event is dropped and counted.

## Project folder (plan §4b)

```
My Song.backline/
  Audio Files/  MIDI Files/  Samples/  Bounces/  Lyrics & Notes/
  Project/      song.loro (CRDT snapshot) · assets.json (manifest)
                Autosave/song-<ms>.loro (20 kept) · .session.lock (unclean-shutdown detection)
                Cache/ (converted copies, ADR-0003; Waves/ for waveforms; never synced)
```

## Recording, hearing yourself, and what's drawn

- **Inputs.** `Inputs.*` tells the engine that every channel, and every two neighbours, is an input. `Recorder` listens to the ones its tracks use, once each. An input is *heard* through a track only while that's recorded and `ProjectSnapshot::monitored` says so; what's recorded doesn't depend on it.
- **Waveforms.** `bl_edit::overview` is a file's outline: the loudest and quietest of every 256 frames, and coarser ones made from it. `bl-project` makes and keeps it on threads of its own; `bl-webui::waves` asks for what's on screen and lacks a shape, and works a shape out again only when its clip, file or view changed.
- **Export.** `SongExport` builds a second Edit with its own binder, so the one that plays is never touched, and renders it on a thread. The writer (`bl_record::Mixdown`) makes a `.part` file and gives it its name at the end.

## Parameter and id scheme

- **Tracks and stacks** are identified by their CRDT tree node id, `counter@peer` (`bl_model::NodeId`).
- **Assets** are `a-<first 16 hex digits of the BLAKE3 hash>`.
- **Versions** are `v<ms>-<peer>`.

## Debug tooling

- **Diagnostics panel** (Ctrl/Cmd+Alt+D): audio load and peak, xruns, RT violations, dropped events, UI frame time, device rate, buffer and latency, and the live event log.
- **Logs:** `<app data>/Backline/Logs/backline.<date>.log`, kept for 14 days. `BACKLINE_LOG=debug` raises the level.
- **Crash reports:** `<app data>/Backline/Crashes/crash-*.txt`, offered on the next launch and never sent anywhere.
- **Pictures for sharing:** `scripts/showcase.sh <folder>` makes a full song and photographs the app with it, by `scripts/showcase/tour-*.txt` (`BL_TOUR`, `app/src/Tour.cpp`).
- **`--smoke-test`:** opens the demo project headless, checks the views and diagnostics, and exits with 0 or 1.

## Licensing

- Our sources are GPL-3.0-or-later.
- The desktop binary is AGPLv3 because of JUCE 8 (ADR-0001).
- Rust dependencies are checked by `cargo deny` (`deny.toml`). That check also bans ML inference crates.
