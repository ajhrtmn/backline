//! The `cxx` bridge between Backline's Rust core and the C++ app.
//! Rust owns logic; C++ owns engine integration and GUI.
//! Functions named `rt_*` are the only ones the audio thread may call.

use std::path::Path;
use std::sync::Arc;

// `&Vec` is what C++ hands a rust::Vec over as.
#[allow(clippy::ptr_arg)]
#[cxx::bridge(namespace = "bl")]
mod ffi {
    /// One track or stack, depth-first. `parent` is the index of the parent
    /// in the same list, or -1 at the top level.
    #[derive(Debug, Clone)]
    struct BridgeNode {
        id: String,
        kind: String,
        name: String,
        depth: u32,
        parent: i32,
        fader_db: f64,
        pan: f64,
        mute: bool,
        solo: bool,
        /// Silent for another's sake: something else is soloed
        /// (bl_model::silenced), or the folder it's in is muted.
        silenced: bool,
        armed: bool,
        /// Summed to mono after its inserts.
        mono: bool,
        /// Its meter reads before the fader.
        meter_pre: bool,
        /// On: off nodes (or ones in a stack that's off) get nothing built,
        /// and their clips aren't listed (§2m).
        active: bool,
        /// Index in `nodes()` of the bus it outputs to, or -1 for Main.
        output: i32,
        sends: Vec<BridgeSend>,
        /// Plugins before the fader, in order.
        inserts: Vec<BridgeInsert>,
        /// An instrument track's instrument: none or one.
        instrument: Vec<BridgeInsert>,
        /// An instrument track's MIDI FX, in order, before its instrument.
        midi_fx: Vec<BridgeInsert>,
    }

    /// A note in a MIDI clip, in beats from the clip's content origin
    /// (its start less its offset).
    #[derive(Debug, Clone, Copy)]
    struct BridgeNote {
        pitch: u8,
        velocity: u8,
        start_beats: f64,
        length_beats: f64,
    }

    /// One note event in an audio block, for an instrument (velocity 0 is
    /// a note-off). `frame` counts from the block's first sample.
    #[derive(Debug, Clone, Copy)]
    struct BridgeNoteEvent {
        frame: u32,
        pitch: u8,
        velocity: u8,
    }

    /// An insert: a built-in kind (bl-dsp) and its values in the
    /// catalogue's parameter order (empty for kinds Backline doesn't know).
    #[derive(Debug, Clone)]
    struct BridgeInsert {
        kind: String,
        bypass: bool,
        values: Vec<f32>,
        /// 0 Backline's own (bl-dsp), 1 an engine effect, 2 an installed
        /// plugin, 3 unknown (kept, passes sound through).
        host: u8,
        /// The engine effect's type name, or the installed plugin's name.
        host_name: String,
        /// Setting ids, matching `values`.
        ids: Vec<String>,
        gain_match: bool,
        delta: bool,
        /// How much of it is heard beside what goes in, in percent.
        mix: f32,
        /// An installed plugin's kept state: its hash, or empty (ADR-0006).
        state: String,
        /// The node id a compressor or gate is keyed from, or empty.
        sidechain: String,
        /// Which insert this is, kept as it moves ("" in old songs).
        uid: String,
        /// The modulators that play on it (host 0 only).
        modulators: Vec<BridgeModulator>,
    }

    /// A modulator: its kind, its own settings in catalogue order, and the
    /// plugin's settings it moves (indexes) with their depths (-1..=1).
    #[derive(Debug, Clone)]
    struct BridgeModulator {
        kind: String,
        values: Vec<f32>,
        targets: Vec<u32>,
        depths: Vec<f32>,
    }

    /// A send: `to` is the bus's index in `nodes()`.
    #[derive(Debug, Clone)]
    struct BridgeSend {
        to: i32,
        level_db: f64,
        pre: bool,
        /// Off, it stays where it is and passes nothing.
        on: bool,
    }

    /// A lane Tracktion plays (ADR-0014): the parameter, by its name or
    /// (`index` 0 or more) its number, and its value at times in seconds,
    /// with straight lines between.
    #[derive(Debug, Clone)]
    struct BridgeLine {
        param: String,
        index: i32,
        times: Vec<f64>,
        values: Vec<f32>,
    }

    /// A setting Tracktion moves itself, held by a hand: the row (-1 the
    /// master) and slot of its plugin (-1 the instrument), or of its send;
    /// the parameter as in a `BridgeLine`; and where the hand has it.
    struct BridgeHeld {
        row: i32,
        slot: i32,
        is_send: bool,
        param: String,
        index: i32,
        value: f32,
    }

    /// A song's mix by our own engine (`Project::mix_by_ours`).
    struct BridgeMix {
        left: Vec<f32>,
        right: Vec<f32>,
        /// Frames of sound that weren't there when they were due.
        late: u64,
        /// Sounds whose file isn't there.
        missing: u32,
        /// Seconds it took to get the song ready, and to play it.
        readying: f64,
        playing: f64,
    }

    /// A tempo from `beat` on. A beat is one of the meter's units, as
    /// Tracktion counts; `bpm` is in quarter notes a minute, as shown.
    struct BridgeTempo {
        beat: f64,
        bpm: f64,
        /// Held to the next one as it is (steps.rs says why).
        hold: bool,
    }

    /// A meter from `beat` (one of Tracktion's) on.
    struct BridgeMeter {
        beat: f64,
        beats: u32,
        unit: u32,
    }

    /// Song-wide settings the engine follows (bl-model song.rs).
    #[derive(Debug, Clone)]
    struct BridgeSettings {
        /// "" when no key is set, else e.g. "F# minor".
        key: String,
        /// 0 = off, 1 = while recording, 2 = always.
        click: u32,
        click_level_db: f64,
        count_in_bars: u32,
        master_mono: bool,
        master_fader_db: f64,
        /// The master's inserts, before its fader.
        master_inserts: Vec<BridgeInsert>,
        /// What the song cycles over, in samples (both 0: it doesn't).
        cycle_from: i64,
        cycle_to: i64,
    }

    /// Which channels a track hears: from 0, one or two.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    struct BridgeHears {
        first: u32,
        channels: u32,
    }

    /// How the engine hears, for a recording (bl-project recording.rs).
    #[derive(Debug, Clone, Default)]
    struct BridgeListening {
        rate: u32,
        /// Of the input as the engine hands it over, and which of them each
        /// track hears.
        channels: u32,
        hears: Vec<BridgeHears>,
        /// How late what's played to is heard back, and the part of that
        /// which is the input's own, in samples.
        latency: i64,
        input_latency: i64,
        /// Now ("yyyy-mm-dd", "hh:mm:ss").
        date: String,
        time: String,
    }

    /// Where the engine was when it had played its last block (audio
    /// thread): the device's sample count, the song's sample and its beats
    /// without the cycle, and the cycle if the playhead goes round one.
    #[derive(Debug, Clone, Copy)]
    struct EnginePlace {
        clock: i64,
        position: i64,
        beats: f64,
        cycle_from: i64,
        cycle_to: i64,
    }

    /// What pressing Record at a stop does (bl-commands taking.rs), in song
    /// samples. `to` and `stop` are -1 for never.
    #[derive(Debug, Clone, Copy)]
    struct BridgeRecordPlan {
        start: i64,
        count_in: bool,
        from: i64,
        to: i64,
        stop: i64,
        cycle_from: i64,
        cycle_to: i64,
    }

    /// The tracks a recording goes onto, and how to say it.
    #[derive(Debug, Clone)]
    struct BridgeOnto {
        /// Those that record their audio input.
        nodes: Vec<String>,
        /// Instrument tracks: the window writes down what's played on them.
        notes: Vec<String>,
        said: String,
    }

    /// A clip; `node` is the index of its track in `nodes()`.
    #[derive(Debug, Clone)]
    struct BridgeClip {
        node: u32,
        /// What to ask `playable_path` for: an asset, or a stretched copy of
        /// one (bl-project copies.rs).
        asset: String,
        start: i64,
        length: i64,
        offset: i64,
        /// The stretch of the file that goes round, in samples (a length of
        /// 0: it doesn't); the offset then counts from its start.
        loop_start: i64,
        loop_length: i64,
        gain_db: f64,
        /// Fade lengths (samples) and shapes: linear, convex, concave or s-curve.
        fade_in: i64,
        fade_in_shape: String,
        fade_out: i64,
        fade_out_shape: String,
        /// From where to where of its shape each fade goes, 0 its silent end
        /// and 1 its full one: a clip cut where it fades has a part.
        fade_in_part: [f64; 2],
        fade_out_part: [f64; 2],
        /// A MIDI clip's notes (empty for audio clips).
        notes: Vec<BridgeNote>,
        /// The clip's gain line as linear gains, one every
        /// `gain_line_step` samples from song sample `gain_line_origin`, a
        /// multiple of the step: the parts of a cut clip read the same
        /// places. Empty when the line is flat.
        gain_line: Vec<f32>,
        gain_line_step: i64,
        gain_line_origin: i64,
    }

    /// What the guard has to say, and whether it muted something.
    #[derive(Debug, Clone)]
    struct BridgeBlame {
        said: String,
        muted: bool,
    }

    /// One kind of change in the engine (steps.rs). `row` is the new song's
    /// row, or -1 for the master, except where it says otherwise.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum StepKind {
        /// The tempo and meter map, before anything placed by it.
        Tempo,
        /// Take away the old song's row and everything in it.
        Remove,
        /// Make a track in row `other` (-1 the top) after its sibling
        /// `after` (-1 first), with its name, fader and switches.
        Add,
        /// Put a kept track there.
        Move,
        Name,
        Fader,
        /// Mute and solo.
        Switches,
        /// The plugins on the strip, in order, going on with the ones kept.
        Chain,
        /// Values, matching and state of the insert in `slot`.
        Insert,
        /// Values and state of the instrument and its MIDI FX.
        Instrument,
        /// Bus and level of the send in `slot`.
        Send,
        /// Output into row `other`, or -1 for where it sits.
        Output,
        /// Key the insert in `slot` from row `other`, or -1 for nothing.
        Key,
        Clips,
        Click,
        ClickLevel,
        CountIn,
        /// What the song cycles over.
        Cycle,
        /// Look again at which plugins are on (bypass, low latency mode).
        PluginsOn,
    }

    /// What becomes of one clip in a `Clips` step.
    #[derive(Debug, Clone, PartialEq)]
    struct BridgeClipChange {
        /// The old clip it goes on as, or -1 for a new one.
        from: i32,
        /// Nothing about it changed.
        same: bool,
        /// Where it sits, what it loops or its fades changed.
        placed: bool,
        /// Its gain line changed.
        line: bool,
        /// It plays another file from now on: the same clip goes on in it.
        file: bool,
        /// Its notes: at `notes_at`, `notes_out` old ones go and `notes_in`
        /// of the new clip's come.
        notes_at: u32,
        notes_out: u32,
        notes_in: u32,
    }

    #[derive(Debug, Clone, PartialEq)]
    struct BridgeStep {
        what: StepKind,
        row: i32,
        slot: i32,
        other: i32,
        after: i32,
        /// Chain: the old slot each insert and send goes on from, or -1.
        keep: Vec<i32>,
        keep_sends: Vec<i32>,
        keep_instrument: bool,
        keep_midi_fx: bool,
        /// Insert, Instrument: its automation changed too.
        lanes: bool,
        /// Clips: one for each of the row's new clips.
        clips: Vec<BridgeClipChange>,
    }

    /// The steps from one song to another.
    #[derive(Debug, Clone, PartialEq)]
    struct BridgePlan {
        /// Take everything away first; the steps start from nothing.
        full: bool,
        /// Why it's a full rebuild.
        why: String,
        /// The old row each new row goes on as, or -1.
        from: Vec<i32>,
        steps: Vec<BridgeStep>,
    }

    /// A named point in the song's history.
    #[derive(Debug, Clone)]
    struct BridgeVersion {
        id: String,
        name: String,
        created_ms: i64,
        author_peer: u64,
        /// The song as it was before a bounce.
        bounced: bool,
        /// Backline made it by itself; a list can leave these out.
        automatic: bool,
    }

    /// Something to bounce or freeze: `clips`, or `node`, all of it or from
    /// `from` to `to` (song samples).
    #[derive(Default)]
    struct BridgePrintJob {
        /// The Alternate it's in ("" for the song itself).
        alternate: String,
        freeze: bool,
        node: String,
        clips: Vec<String>,
        range: bool,
        from: i64,
        to: i64,
    }

    /// One input for the canvas GUI, from JUCE (ADR-0005). Positions are in
    /// component coordinates (points). `kind`: 0 move, 1 button (`button` 0
    /// left, 1 right, 2 middle; `down`), 2 wheel (`dx`, `dy` in points),
    /// 3 key (`key` is egui's name for it; `down`), 4 text, 5 pointer left,
    /// 6 focus (`down` = focused), 7 copy, 8 cut, 9 paste (`text`).
    /// `mods` bits: 1 shift, 2 ctrl, 4 alt, 8 command (Cmd on macOS, else Ctrl).
    #[derive(Debug, Clone)]
    struct CanvasEvent {
        kind: u8,
        x: f32,
        y: f32,
        button: u8,
        down: bool,
        dx: f32,
        dy: f32,
        key: String,
        text: String,
        mods: u8,
    }

    /// What the canvas asks of the transport.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TransportAsk {
        Play,
        Stop,
        Record,
        /// Move the playhead to `position` (song samples).
        Goto,
        /// Keep the sound that was just played; it goes to `position` if the
        /// song stood still.
        Capture,
    }

    #[derive(Debug, Clone)]
    struct BridgeTransportRequest {
        what: TransportAsk,
        position: i64,
        /// Record: the track or stack asked for (its id, or empty); Play too,
        /// for a punch by hand.
        on: String,
        /// The tracks selected lately, newest first.
        recent: Vec<String>,
    }

    /// One menu item of the canvas's, for the system's menu bar. An empty
    /// `name` is a dividing line; `why_not` says why it can't be chosen now.
    #[derive(Debug, Clone)]
    struct BridgeMenuItem {
        menu: String,
        name: String,
        key: String,
        lit: bool,
        why_not: String,
    }

    /// What a canvas frame asks of the shell.
    #[derive(Debug, Clone)]
    /// A note played from the keyboard, for a track's instrument now.
    struct BridgeLiveNote {
        node_id: String,
        pitch: u8,
        /// 0 releases.
        velocity: u8,
    }

    struct CanvasFrame {
        /// 0 normal, 1 hidden, 2 hand, 3 text, 4 crosshair, 5 move, 6 grab,
        /// 7 grabbing, 8 resize ↔, 9 resize ↕, 10 wait, 11 not allowed,
        /// 12 resize ↖↘, 13 resize ↗↙.
        cursor: u8,
        /// Put `copied` on the clipboard.
        has_copied: bool,
        copied: String,
        /// Draw again after this long without input; -1 = wait for input.
        repaint_after_ms: i32,
        /// Lay out, tessellate and paint; -1 if the GUI failed this frame.
        cpu_ms: f32,
        triangles: u32,
        /// Tracks and stacks in the canvas's song (for the smoke test).
        song_nodes: u32,
        /// A command this frame changed the project: rebind the engine.
        song_changed: bool,
        /// Notes to play now (musical typing), oldest first.
        live_notes: Vec<BridgeLiveNote>,
        /// Reset every meter (the user Alt-clicked a readout).
        reset_meters: bool,
        /// The instrument track live MIDI input plays now ("" = none).
        listen_node: String,
        /// MIDI inputs to switch on this computer, oldest first.
        midi_requests: Vec<BridgeMidiRequest>,
        /// Installed plugins' windows to open (ADR-0006).
        plugin_windows: Vec<BridgePluginWindow>,
        /// Installed plugins to name the settings of (`set_plugin_settings`).
        plugin_settings: Vec<BridgePluginWindow>,
        /// Installed plugins whose settings didn't load, and what to do.
        lost_settings: Vec<BridgeLostSettings>,
        /// Plugins to switch off on this computer, or to give back.
        plugin_turns: Vec<BridgeTurn>,
        /// Low latency mode should be on in the engine now.
        low_latency: bool,
        /// Give up the bounce or freeze being made, and those waiting; then
        /// make these, oldest first.
        stop_printing: bool,
        /// Songs to compare by ear are about to be rendered: what's been
        /// turned in installed plugins goes into them first.
        hear_begins: bool,
        prints: Vec<BridgePrintJob>,
        /// Audio device changes from the Settings window, oldest first.
        audio_requests: Vec<BridgeAudioRequest>,
        /// Ask for a folder and add it to the sound library.
        choose_folder: bool,
        /// Songs to begin or open, oldest first.
        song_requests: Vec<BridgeSongRequest>,
        /// Play, stop, record and playhead moves, oldest first.
        transport: Vec<BridgeTransportRequest>,
    }

    /// What the start page asks for. `what` is new (`value`: the template,
    /// or empty), open (`value`: the folder, or empty to choose one;
    /// `version`: a Version's id or name, or empty), keep_plugins (read
    /// installed plugins' settings into the song now), export (`value`: the
    /// file, or empty to choose one; `version`: "replace" to write over it),
    /// stop_export, look_open (choose a look's file, for `open_look_file`)
    /// or look_save (`value`: the name to begin with, `version`: what goes in
    /// it, for `save_look_file`).
    #[derive(Debug, Clone)]
    struct BridgeSongRequest {
        what: String,
        value: String,
        version: String,
    }

    /// One audio device change: `what` is driver, input, output, rate,
    /// buffer or tone.
    #[derive(Debug, Clone)]
    struct BridgeAudioRequest {
        what: String,
        value: String,
    }

    /// How Compare by ear is going.
    struct BridgeHeard {
        /// What was asked for is what's heard now.
        lit: bool,
        /// Both sides are rendered around the playhead; from start to end.
        ready: bool,
        done: bool,
        /// Something changed since: it's about to be rendered again.
        again: bool,
        /// How much louder B is than A, in tenths of a dB (0: not known).
        louder_db: i32,
        /// Sounds, then plugins, that weren't found: in A, then in B.
        missing: [u32; 4],
        /// What went wrong, or something to know: a sentence.
        said: String,
    }

    /// Where the song is, for Compare by ear.
    struct BridgeHearAt {
        /// The playhead, in the song's samples, and its rate.
        position: i64,
        song_rate: u32,
        /// Where the cycle goes back to; -1 while it's off.
        cycle: i64,
        playing: bool,
        recording: bool,
    }

    /// What there is around a recording (`Capture::words`).
    #[derive(Debug, Clone, Default)]
    struct BridgeAround {
        /// Bytes free where it goes; -1 if nobody knows.
        free: i64,
        /// The system doesn't let Backline hear the microphone.
        refused: bool,
        /// The input device's name.
        device: String,
    }

    /// Something to say while recording: what, what to do about it, and a
    /// button with its command, or "".
    #[derive(Debug, Clone, Default, PartialEq)]
    struct BridgeWord {
        says: String,
        tells: String,
        label: String,
        line: String,
    }

    /// An audio device, as its driver names it; all "" for none.
    #[derive(Debug, Clone, Default)]
    struct BridgeDevice {
        driver: String,
        input: String,
        output: String,
        rate: u32,
    }

    /// What there is when a [`Keeper`] looks: the open one, and the devices
    /// of the chosen one's driver.
    #[derive(Debug, Clone, Default)]
    struct BridgeSeen {
        open: BridgeDevice,
        inputs: Vec<String>,
        outputs: Vec<String>,
        /// The song plays or records: nothing is changed under it.
        busy: bool,
    }

    /// What to do: open the chosen device again, and what to say, or "".
    #[derive(Debug, Clone, Default)]
    struct BridgeAct {
        opens: bool,
        says: String,
    }

    /// The audio device as the shell sees it, for the Settings window.
    #[derive(Debug, Clone, Default)]
    struct BridgeAudioSetup {
        drivers: Vec<String>,
        driver: String,
        inputs: Vec<String>,
        outputs: Vec<String>,
        input: String,
        output: String,
        rates: Vec<u32>,
        rate: u32,
        buffers: Vec<u32>,
        buffer: u32,
        input_channels: Vec<String>,
        output_channels: Vec<String>,
        latency_ms: f32,
        output_ms: f32,
        held_ms: f32,
        held_by: String,
        error: String,
    }

    /// What [`Instr::rt_midi`] wrote: `count` notes; release every note
    /// before them / after them.
    #[derive(Debug, Clone, Copy, Default)]
    struct BridgeMidiOut {
        count: u32,
        release_first: bool,
        release_after: bool,
    }

    /// An installed plugin's window to open: a track's id or "master", and
    /// the insert slot (0-based) or -1 for the instrument.
    #[derive(Debug, Clone)]
    struct BridgePluginWindow {
        node_id: String,
        slot: i32,
    }

    /// An installed plugin whose settings didn't load (named as a window
    /// is): look for them again, or `keep` it as it is.
    #[derive(Debug, Clone)]
    struct BridgeLostSettings {
        node_id: String,
        slot: i32,
        keep: bool,
    }

    /// A plugin to switch off on this computer, or to give back.
    #[derive(Debug, Clone)]
    struct BridgeTurn {
        host: String,
        on: bool,
    }

    /// A plugin that's off, as songs name it ("VST3:Big Pad"), and why.
    #[derive(Debug, Clone)]
    struct BridgeOff {
        host: String,
        says: String,
    }

    /// A call into a plugin that hasn't come back (`PluginCalls.h`).
    #[derive(Debug, Clone)]
    struct BridgeCall {
        host: String,
        doing: u32,
        ms: u64,
        /// On the window's thread.
        window: bool,
    }

    /// What the watch on plugins found: one that's stuck (`host` is "" if
    /// none is), and one that has a question of its own open (or "").
    #[derive(Debug, Clone, Default)]
    struct BridgeStuck {
        host: String,
        doing: u32,
        title: String,
        says: String,
        asking: String,
    }

    /// Switch a MIDI input: `device` is 1-based, 0 = all of them.
    #[derive(Debug, Clone, Copy)]
    struct BridgeMidiRequest {
        device: u16,
        on: bool,
    }

    /// One meter's latest values (bl-meters), dB / LUFS / LU. `live` is false
    /// until the meter has measured something.
    #[derive(Debug, Clone, Copy)]
    struct MeterReading {
        live: bool,
        peak_db: f64,
        peak_hold_db: f64,
        rms_db: f64,
        true_peak_db: f64,
        true_peak_max_db: f64,
        momentary_lufs: f64,
        short_term_lufs: f64,
        integrated_lufs: f64,
        range_lu: f64,
    }

    #[derive(Debug, Clone)]
    struct MetricsSnapshot {
        xruns: u64,
        dropped_events: u64,
        audio_load: f32,
        audio_load_peak: f32,
        ui_frame_ms: f32,
        /// Times the engine's song was built from nothing (ADR-0010).
        full_rebuilds: u64,
        last_rebuild: String,
    }

    extern "Rust" {
        type Project;

        fn project_new() -> Result<Box<Project>>;
        fn project_demo() -> Result<Box<Project>>;
        fn project_load(bytes: &[u8]) -> Result<Box<Project>>;
        fn save(self: &Project) -> Result<Vec<u8>>;
        fn title(self: &Project) -> String;
        fn sample_rate(self: &Project) -> u32;
        /// Where the bars start, in seconds, up to `seconds` (or 10,000 bars).
        fn bar_starts(self: &Project, seconds: f64) -> Vec<f64>;
        fn nodes(self: &Project) -> Vec<BridgeNode>;
        fn clips(self: &Project) -> Vec<BridgeClip>;
        fn snapshot_json(self: &Project) -> String;
        fn settings(self: &Project) -> BridgeSettings;

        /// The song as the engine plays it (ADR-0010; steps.rs).
        type EngineSong;
        /// The song before anything is built.
        fn engine_song_blank() -> Box<EngineSong>;
        /// Where the tempo and the meter change, for Tracktion's sequence:
        /// ramps as steps, places in its beats.
        fn tempo_steps(self: &EngineSong) -> Vec<BridgeTempo>;
        fn meter_steps(self: &EngineSong) -> Vec<BridgeMeter>;
        /// This song now; what `last` already worked out is shared.
        fn engine_song(self: &Project, last: &EngineSong) -> Box<EngineSong>;
        /// The same with nothing listened to: what's on the tracks, for a
        /// file.
        fn engine_song_kept(self: &Project, last: &EngineSong) -> Box<EngineSong>;
        /// Hear a take (its id, name or `#n`) in place of a track's
        /// playlist; "" goes back to the playlist.
        fn listen(self: &mut Project, node_id: &str, take: &str) -> Result<()>;
        /// Back to the playlists; whether anything was listened to.
        fn stop_listening(self: &mut Project) -> bool;
        fn nodes(self: &EngineSong) -> &Vec<BridgeNode>;
        /// One of them: all of them take a while to say in a big song.
        fn node(self: &EngineSong, row: usize) -> Result<BridgeNode>;
        /// What it is: its `BridgeNode::kind`, "" for a row that isn't there.
        fn kind(self: &EngineSong, row: usize) -> &str;
        fn settings(self: &EngineSong) -> &BridgeSettings;
        fn sample_rate(self: &EngineSong) -> u32;
        fn is_blank(self: &EngineSong) -> bool;
        /// The Alternate it's of ("" for the song itself).
        fn alternate(self: &EngineSong) -> &str;
        /// A playing plugin's settings were just kept, under this name.
        fn note_state(self: &mut EngineSong, node_id: &str, slot: i32, hash: &str);
        fn clips(self: &EngineSong, row: usize) -> Vec<BridgeClip>;
        /// The aux bus row `row` returns (-1 none), and its sends' busses.
        fn return_bus(self: &EngineSong, row: usize) -> i32;
        fn send_busses(self: &EngineSong, row: usize) -> &[i32];
        /// The bus row `row` outputs into, or -1 for where it sits.
        fn output_row(self: &EngineSong, row: usize) -> i32;
        /// Whether automation rides this send, so its level is ours to put
        /// on (`Gains`) and not the engine's.
        fn rides(self: &EngineSong, row: usize, send: usize) -> bool;
        /// Whether what's in a slot of `row` (-1 the master) needs a tap before
        /// it and a trim after it (matcher.rs).
        fn wraps(self: &EngineSong, row: i32, slot: usize) -> bool;
        /// What Tracktion is to automate on the plugin in `slot` (-1 the
        /// instrument) of `row` (-1 the master).
        fn lines(self: &EngineSong, row: i32, slot: i32) -> Vec<BridgeLine>;
        /// The steps from the song the engine has to the one it should have.
        fn engine_plan(old: &EngineSong, new_song: &EngineSong) -> BridgePlan;
        /// The part of `wanted` that may go in while these nodes record.
        fn engine_song_during_take(
            old: &EngineSong,
            wanted: &EngineSong,
            recording: &[String],
        ) -> Box<EngineSong>;
        /// Whether a stretched clip at the playhead has nothing to play
        /// yet, but will in a moment.
        fn waits(self: &EngineSong) -> bool;
        /// Whether row `row` plays quick copies, or nothing, where good ones
        /// are being made. Nothing rendered may.
        fn rough(self: &EngineSong, row: usize) -> bool;
        /// Row `row` is waited for: make its good copies first. Gives how
        /// many are missing; an error says why one can't be made.
        fn hurry(self: &EngineSong, row: usize) -> Result<u32>;
        /// The playhead as this song counts samples: at a new tempo, where
        /// the beat it's on will be. -1 if nothing keeps track of it.
        fn playhead(self: &EngineSong) -> i64;
        /// Quick copies are handing over to good ones: from this song sample
        /// on only the good ones are heard, and looking at the song again
        /// clears the others away. -1 if none are.
        fn hands_over(self: &EngineSong) -> i64;
        /// The engine plays `song` now, and nothing from before it.
        fn engine_has(self: &Project, song: &EngineSong);
        /// Moves on when there are other copies to play than before.
        fn copies_version(self: &Project) -> u64;
        /// How many good copies are still to be made.
        fn copies_left(self: &Project) -> usize;
        /// The song sample being played, or where playing would start.
        fn copies_playhead(self: &Project, sample: i64, playing: bool);
        /// What went wrong making copies since this was last asked.
        fn copies_problems(self: &Project) -> Vec<String>;
        /// Count a full rebuild, and why, for Diagnostics.
        fn note_full_rebuild(why: &str);
        fn set_fader_db(self: &mut Project, node_id: &str, db: f64) -> Result<()>;
        fn undo(self: &mut Project) -> Result<bool>;
        fn redo(self: &mut Project) -> Result<bool>;
        /// One the app makes by itself: marked as automatic.
        fn save_version(self: &mut Project, name: &str, now_ms: i64) -> Result<String>;
        fn version_names(self: &Project) -> Vec<String>;
        /// All Versions, oldest first.
        fn versions(self: &Project) -> Vec<BridgeVersion>;
        /// Bring the song back to a Version (saves "Before restoring …" first;
        /// one Undo reverses it). Returns the safety Version's id.
        fn restore_version(self: &mut Project, version_id: &str, now_ms: i64) -> Result<String>;
        /// Add a track or stack. `parent_id` empty = top level. Returns the new id.
        fn add_node(self: &mut Project, parent_id: &str, kind: &str, name: &str) -> Result<String>;

        // Projects on disk (a `My Song.backline` folder). Message thread only.
        /// Create a new project folder at `path` (must not already hold a song).
        fn project_create_at(path: &str, title: &str) -> Result<Box<Project>>;
        /// Open a project folder. Check `previous_session_unclean` and
        /// `newer_autosave` afterwards to offer recovery.
        fn project_open_at(path: &str) -> Result<Box<Project>>;
        fn is_on_disk(self: &Project) -> bool;
        /// The Alternate that's open ("" for the song itself).
        fn alternate(self: &Project) -> &str;
        /// The same by name, or "" for a song that has none.
        fn alternate_name(self: &Project) -> String;
        /// Whether another one was opened since this was last asked.
        fn take_switched(self: &mut Project) -> bool;
        /// Whether files the engine plays were put back, or changed, since
        /// this was last asked: then it's to read all of them again.
        fn take_remade(self: &mut Project) -> bool;
        /// What was wrong with the Alternate that was open last, so the song
        /// itself is open instead; "" if nothing.
        fn open_trouble(self: &Project) -> String;
        /// The project folder, or empty for an in-memory project.
        fn root_path(self: &Project) -> String;
        /// Save the document and manifest (crash-safe).
        fn save_to_disk(self: &Project) -> Result<()>;
        /// Write a rolling autosave; returns its path.
        fn autosave(self: &Project, now_ms: i64) -> Result<String>;
        /// The last session on this folder didn't close cleanly.
        fn previous_session_unclean(self: &Project) -> bool;
        /// An autosave newer than the saved song, or empty.
        fn newer_autosave(self: &Project) -> String;
        /// Merge an autosave into the project (lossless) and save.
        fn recover_autosave(self: &mut Project, path: &str) -> Result<()>;
        /// Save, release the folder's lock and keep the project in memory.
        fn close_session(self: &mut Project) -> Result<()>;
        /// Let go of the folder the way a crash would (lock file left behind),
        /// without saving; the project stays in memory. For crash tests.
        fn abandon_session(self: &mut Project) -> Result<()>;
        /// Save an in-memory project into a new folder at `path`, keeping its
        /// contents and history. From then on it is a project on disk.
        fn save_as(self: &mut Project, path: &str) -> Result<()>;

        // Audio (projects on disk only). Message thread only.
        /// Copy a WAV file into Audio Files (or reuse an identical one) and
        /// place it on the track `track_id` at `start` (project samples).
        /// Returns the clip as placed.
        fn import_audio(
            self: &mut Project,
            track_id: &str,
            path: &str,
            start: i64,
        ) -> Result<BridgeClip>;
        /// The file the engine should play for an asset: the original, or a
        /// converted copy when its sample rate differs from the project's
        /// (built now if missing, so this can take a moment).
        fn playable_path(self: &Project, asset_id: &str) -> Result<String>;

        /// The song's mix by our own engine (bl-engine), `block` frames at a
        /// time (0: as many as it likes): for the tests that compare it with Tracktion's (ADR-0018).
        fn mix_by_ours(self: &Project, block: u32) -> Result<BridgeMix>;

        // The mix to a WAV (export.rs, engine/src/SongExport.h).
        type Export;
        /// What the file is called unless you say otherwise: "Song.wav".
        fn export_name(self: &Project) -> String;
        /// Begin the file. A `path` that isn't whole is beside the song's
        /// folder. `date` and `time` go in it ("yyyy-mm-dd", "hh:mm:ss").
        fn start_export(
            self: &Project,
            path: &str,
            replace: bool,
            date: &str,
            time: &str,
        ) -> Result<Box<Export>>;
        /// The next samples, left and right.
        fn add(self: &mut Export, left: &[f32], right: &[f32]) -> Result<()>;
        /// Frames of silence since the last sound.
        fn quiet_for(self: &Export) -> u64;
        /// Put it where it goes, without the silence after `song_end`
        /// (frames). `silent` sounds weren't found. Gives what to say.
        fn finish_export(e: Box<Export>, song_end: u64, silent: u32) -> Result<String>;
        /// The file is there: mark the song as it was when the export began,
        /// for its history. Not a step for Undo.
        fn exported(self: &mut Project, now_ms: i64) -> Result<()>;

        // A bounce or a freeze (printing.rs, engine/src/SongPrint.h).
        type Printing;
        /// Begin one. Nothing in the song changes until it's finished.
        fn start_printing(self: &mut Project, job: &BridgePrintJob) -> Result<Box<Printing>>;
        /// Whether every stretched sound in it is there. They're made
        /// first: ask again once `copies_version` has moved.
        fn print_ready(self: &Project, p: &mut Printing) -> Result<bool>;
        /// How many songs it's rendered from: a file each.
        fn songs(self: &Printing) -> usize;
        fn song(self: &Printing, i: usize) -> Result<Box<EngineSong>>;
        /// The next samples of the song being rendered, left and right.
        fn add(self: &mut Printing, left: &[f32], right: &[f32]) -> Result<()>;
        /// Frames of silence since the last sound.
        fn quiet_for(self: &Printing) -> u64;
        /// That song is over; what's added now is the next one's.
        fn end_song(self: &mut Printing) -> Result<()>;
        fn is_freeze(self: &Printing) -> bool;
        /// Ends what `end_song` is in the middle of, from another thread.
        type PrintStop;
        fn stopper(self: &Printing) -> Box<PrintStop>;
        fn stop(self: &PrintStop);
        /// Put it in the song, as one undo step. An error says why it isn't
        /// (it was changed meanwhile). Gives what to say.
        fn finish_printing(self: &mut Project, p: Box<Printing>, now_ms: i64) -> Result<String>;

        // Compare by ear (hearing.rs, engine/src/SongHearing.h).
        type Hearing;
        fn hearing_new() -> Box<Hearing>;
        /// Another handle on the same deck.
        fn share(self: &Hearing) -> Box<Hearing>;
        /// What the canvas asks goes to this deck.
        fn use_hearing(self: &mut Canvas, deck: &Hearing);
        /// The rate the engine is about to play at.
        fn play_at(self: &Hearing, rate: f64);
        /// Go on with it, now and then. Gives whether the window has
        /// something new to show.
        fn follow_hearing(self: &Project, deck: &Hearing, at: &BridgeHearAt) -> bool;
        /// Whether something is to be rendered, and that.
        fn has_job(self: &Hearing) -> bool;
        fn take_job(self: &Hearing) -> Result<Box<HearJob>>;
        /// It can't be: why, as the end of a sentence.
        fn give_up(self: &Hearing, why: &str);
        /// Nothing is compared any more.
        fn stop_hearing(self: &Hearing);
        /// The window's commands for it, without a window: `compare "Mix 1"`,
        /// `ab b`, `compare.match off`, `compare.without Bass 1`.
        fn hear(self: &mut Project, deck: &Hearing, line: &str) -> Result<()>;
        fn how_heard(self: &Hearing) -> BridgeHeard;
        /// What the meters call this sound, in LUFS.
        fn loudness_of(left: &[f32], right: &[f32], rate: u32) -> f64;
        /// Audio thread: put what's asked for in place of the song in this
        /// block. `song` is the song's position in frames: below 0 while its
        /// first sound is still on its way through late plugins.
        unsafe fn rt_hear(
            self: &Hearing,
            left: *mut f32,
            right: *mut f32,
            frames: u32,
            song: i64,
            playing: bool,
        );
        /// One render, on its way to its file.
        type HearJob;
        fn song(self: &HearJob) -> Box<EngineSong>;
        /// The frame it starts at, how many it plays (0: all), and the rate.
        fn start(self: &HearJob) -> i64;
        fn most(self: &HearJob) -> i64;
        fn rate(self: &HearJob) -> f64;
        /// Whether anybody still wants it, and whether others go first.
        fn wanted(self: &HearJob) -> bool;
        fn waits(self: &HearJob) -> bool;
        fn add(self: &mut HearJob, left: &[f32], right: &[f32]) -> Result<()>;
        fn quiet_for(self: &HearJob) -> u64;
        /// Before the first of it: how many sounds and plugins weren't found.
        fn lacks(self: &mut HearJob, sounds: u32, plugins: u32);
        /// That was all, or (`cut`) all that was asked for.
        fn over(self: &mut HearJob, cut: bool) -> Result<()>;
        fn failed(self: &HearJob, why: &str);

        // What this run does with plugins, and which are off here (runs.rs).
        type Run;
        /// `after` is the process this one takes over from, or 0.
        fn run_start(dir: &str, after: u32) -> Box<Run>;
        /// There's a song you can work on.
        fn up(self: &mut Run);
        /// Closed the usual way.
        fn end(self: &Run);
        fn offers_safe(self: &Run) -> bool;
        fn go_safe(self: &mut Run);
        fn safe(self: &Run) -> bool;
        fn is_off(self: &Run, host: &str) -> bool;
        fn off(self: &Run) -> Vec<BridgeOff>;
        /// How many were switched off because of how the last run ended.
        fn blamed(self: &Run) -> usize;
        fn turn(self: &mut Run, host: &str, on: bool) -> bool;
        fn notes(self: &Run) -> Box<Notes>;
        /// Written from any thread, also one that has just crashed.
        type Notes;
        fn enter(self: &Notes, host: &str, doing: u32);
        fn out(self: &Notes);
        fn loaded(self: &Notes, host: &str, module: &str);
        fn crashed(self: &Notes, host: &str, doing: u32);
        fn stack(self: &Notes, text: &str);
        fn hung(self: &Notes, host: &str, doing: u32);
        type HangWatch;
        fn hang_watch() -> Box<HangWatch>;
        fn look(
            self: &mut HangWatch,
            now_ms: u64,
            still_ms: u64,
            calls: &Vec<BridgeCall>,
            windows: &Vec<String>,
        ) -> BridgeStuck;
        /// Somebody chose to wait: ask again later.
        fn wait(self: &mut HangWatch);

        // Which device is used, and what's said in time (watching.rs).
        type Keeper;
        fn keeper_new() -> Box<Keeper>;
        /// Somebody chose this one, or it's what was in use at the start.
        fn choose(self: &mut Keeper, device: &BridgeDevice);
        /// Whether to look again soon, though nothing says it changed.
        fn waits(self: &Keeper) -> bool;
        fn look(self: &mut Keeper, now_ms: i64, seen: &BridgeSeen) -> BridgeAct;
        /// "Room for 3 h 20 min of recording", or "" if nobody knows.
        fn recording_room(free: i64, rate: u32, channels: u32) -> String;
        /// Whether the computer slept while so much time went by.
        fn has_slept(wall_ms: f64, heard_ms: f64) -> bool;

        // What was just played, though nobody recorded it (kept.rs).
        type KeptSound;
        /// Listens to so many inputs of the device; keeps none until `keep`.
        fn keep_sound(rate: u32, channels: u32) -> Result<Box<KeptSound>>;
        /// From now on: the inputs that are armed (from 0; what others had is
        /// gone), the delay as in `BridgeListening`, and the most to hold.
        fn keep(self: &mut KeptSound, armed: &[u32], latency: i64, seconds: u32, most: u64);
        /// It heard nothing for a while, up to now.
        fn cut(self: &KeptSound);
        fn seconds(self: &KeptSound) -> f64;
        fn bytes(self: &KeptSound) -> u64;
        /// Whether something was played along with the song that nobody recorded.
        fn has_played_along(self: &KeptSound, armed: &[u32]) -> bool;
        /// Audio thread: a pointer for each of the device's inputs, null
        /// where nothing is armed; and where the engine was before the block.
        unsafe fn rt_keep(
            self: &KeptSound,
            input: *const *const f32,
            channels: u32,
            frames: u32,
            was: EnginePlace,
        );
        /// The audio tracks that are armed and have an input.
        fn armed_for_sound(self: &Project) -> Vec<String>;
        /// The last thing played into these that isn't in the song yet, on
        /// its way there: bring it in once it `is_done`. `at`: where to, if
        /// the song stood still, in the device's samples. `how.hears` are the
        /// device's inputs. An error says that there's nothing.
        fn capture_kept(
            self: &Project,
            k: &KeptSound,
            tracks: &Vec<String>,
            at: i64,
            how: BridgeListening,
        ) -> Result<Box<Capture>>;

        // Recording (ADR-0013; capture.rs).
        type Capture;
        /// What pressing Record does with the playhead here; `block` is the
        /// most the engine plays at a time.
        fn plan_recording(self: &Project, playhead: i64, block: i64) -> Result<BridgeRecordPlan>;
        /// Where a punch by hand may record: from, and to (-1: no end).
        fn punch_window(self: &Project) -> [i64; 2];
        /// Which tracks Record records: see [`BridgeTransportRequest`].
        fn record_onto(self: &Project, on: &str, recent: &Vec<String>) -> Result<BridgeOnto>;
        /// The audio device's channels each of these tracks listens to. An
        /// error names one that has no input.
        fn inputs_of(self: &Project, nodes: &Vec<String>) -> Result<Vec<BridgeHears>>;
        /// Whether each of these tracks is heard while it records.
        fn monitored(self: &Project, nodes: &Vec<String>) -> Vec<bool>;
        /// Listen for these tracks. Makes the files; nothing in it is wanted
        /// until it records or punches in.
        fn start_capture(
            self: &Project,
            tracks: &Vec<String>,
            how: BridgeListening,
        ) -> Result<Box<Capture>>;
        /// Bring what it recorded into the song: one undo step. Gives what
        /// to say. Waits for the disk unless `is_done`.
        fn add_capture(self: &mut Project, c: Box<Capture>) -> Result<String>;
        /// What a crash cut short in this song, in words; "" if nothing.
        fn unfinished_recordings(self: &Project) -> String;
        /// Start putting them right, on a thread of their own.
        fn recover_recordings(self: &Project) -> Result<Box<Capture>>;
        /// Delete them. Gives how many.
        fn discard_recordings(self: &Project) -> Result<usize>;
        fn nodes(self: &Capture) -> Vec<String>;
        /// Record from its first frame on, between two places in the song.
        fn record(self: &Capture, from: i64, to: i64);
        fn punch_in(self: &Capture, from: i64, to: i64);
        fn punch_out(self: &Capture);
        /// Why it can't go on, or "".
        fn problem(self: &Capture) -> String;
        /// What to say about it now, the most urgent first.
        fn words(self: &Capture, around: &BridgeAround) -> Vec<BridgeWord>;
        /// The device or the computer was late a moment ago.
        fn dropout(self: &Capture);
        fn stop(self: &Capture);
        /// Everything is on the disk.
        fn is_done(self: &Capture) -> bool;
        /// Audio thread: a block of input, and where the engine was before it.
        unsafe fn rt_capture(
            self: &Capture,
            input: *const *const f32,
            channels: u32,
            frames: u32,
            was: EnginePlace,
        );

        /// Run a command line (ADR-0004), e.g. `fader.set "Lead Vox" -3`.
        /// Returns its message; a mistake throws with a readable message.
        /// `now_ms` is wall-clock time, for Version timestamps.
        fn run_command(self: &mut Project, line: &str, now_ms: i64) -> Result<String>;
        /// Keep an installed plugin's state (ADR-0006): `node_id` is a
        /// track's id or "master"; `slot` is the insert (0-based) or -1 for
        /// the instrument. Returns the state's hash. Not an undo step.
        /// Needs the project in a folder.
        fn save_plugin_state(
            self: &mut Project,
            node_id: &str,
            slot: i32,
            bytes: &[u8],
        ) -> Result<String>;
        /// A kept plugin state's bytes, checked against its hash.
        fn plugin_state(self: &Project, hash: &str) -> Result<Vec<u8>>;
        /// This session's commands that changed the song, as replayable text.
        fn command_log(self: &Project) -> String;
        /// `help` for one command, or the list when `name` is empty.
        fn command_help(name: &str) -> String;
        /// Whether installed plugins' settings are to be in the song before
        /// this is run.
        fn needs_plugins(line: &str) -> bool;

        fn core_version() -> String;

        // The sound library and the browser's preview (ADR-0009).
        type Sounds;
        /// Open the library kept in `dir` (the app's own folder). `home` is
        /// where to look for Apple's loops on a Mac.
        fn library_open(dir: &str, home: &str) -> Result<Box<Sounds>>;
        /// This project's commands can use the library from now on.
        fn use_library(self: &mut Project, sounds: &Sounds);
        /// Put this song at the top of the start page's recent songs.
        fn note_recent(self: &Project, now_ms: i64);
        /// A new song at `path` from a template, yours or stock.
        fn project_create_from(
            path: &str,
            title: &str,
            from_template: &str,
            sounds: &Sounds,
        ) -> Result<Box<Project>>;
        /// The song's tempo map, shared with everything that keeps time
        /// with it on the audio thread.
        type SongClock;
        fn song_clock_new() -> Box<SongClock>;
        fn share(self: &SongClock) -> Box<SongClock>;
        fn follow(self: &SongClock, song: &EngineSong);
        fn describe(self: &SongClock) -> String;

        /// Notes what hands do to controls as the song plays.
        type HandStamper;
        fn hand_stamper_new() -> Box<HandStamper>;
        fn follow(self: &HandStamper, song: &EngineSong);
        /// Audio thread, once a block after everything has played: where in
        /// the song the block starts (seconds, under 0 while it stands) and
        /// how long it is.
        fn rt_stamp(self: &HandStamper, start: f64, length: f64);
        /// The song's time is about to change in the engine.
        fn hush_hands(self: &EngineSong);
        /// As often as the window looks: whether the song plays, the frame
        /// it's at, and whether the engine has the song as it is. True when
        /// automation was written, so the engine is to follow.
        fn follow_hands(
            self: &mut Project,
            playing: bool,
            frame: i64,
            settled: bool,
            now_ms: i64,
        ) -> bool;
        fn is_writing(self: &Project) -> bool;
        /// What hands hold now that Tracktion moves itself, in `song`.
        fn held_apart(self: &Project, song: &EngineSong) -> Vec<BridgeHeld>;
        /// Hands the engine knows of now.
        fn hands_on(self: &Project) -> usize;
        /// A hand on a control, as the window tells it: `what` is "fader",
        /// "send:Room", "2.threshold". Gives the name that stays right
        /// whatever moves, or nothing if it can't be heard there.
        fn hold_control(
            self: &mut Project,
            node_id: &str,
            what: &str,
            value: f64,
            stood: f64,
        ) -> String;
        /// True when what it did is, or will be, written.
        fn let_go_control(
            self: &mut Project,
            node_id: &str,
            what: &str,
            now_ms: i64,
        ) -> Result<bool>;
        /// "read", "touch", "latch", "write" or "trim". True when something
        /// was written.
        fn set_write_mode(
            self: &mut Project,
            node_id: &str,
            mode: &str,
            now_ms: i64,
        ) -> Result<bool>;
        /// A hand is on a setting in an installed plugin's own window, which
        /// stood at `stood` when it came; `slot` -1 is the instrument.
        fn touch_setting(
            self: &mut Project,
            node_id: &str,
            slot: i32,
            setting: &str,
            value: f64,
            stood: f64,
        );
        /// It let go. True when automation was written, so the engine is to
        /// follow.
        fn let_go_setting(
            self: &mut Project,
            node_id: &str,
            slot: i32,
            setting: &str,
            now_ms: i64,
        ) -> Result<bool>;
        /// Write what there is now and take every hand off.
        fn finish_writing(self: &mut Project, now_ms: i64) -> bool;

        type Preview;
        /// `clock` is the song's, for its bars.
        fn preview_new(clock: &SongClock) -> Box<Preview>;
        /// The canvas plays its previews on this deck.
        fn use_preview(self: &mut Canvas, deck: &Preview);
        /// The rate the engine is about to play at.
        fn prepare(self: &Preview, rate: f64);
        /// Audio thread: add the preview to this block. `song` is the
        /// song's position in frames, or -1 while it's stopped.
        unsafe fn rt_preview(
            self: &Preview,
            left: *mut f32,
            right: *mut f32,
            frames: u32,
            song: i64,
        );

        // The canvas GUI (ADR-0005). `Canvas`: the message thread, where the
        // project lives. `CanvasPainter`: the OpenGL thread.
        type Canvas;
        type CanvasPainter;
        /// The canvas GUI over the app's open project.
        fn canvas_new(project: &Project) -> Box<Canvas>;
        /// The painter for this canvas, to use on the GL thread.
        fn painter(self: &Canvas) -> Box<CanvasPainter>;
        /// The project changed outside the canvas, or another one opened.
        fn refresh(self: &mut Canvas, project: &Project);
        fn push_events(self: &mut Canvas, events: &[CanvasEvent]);
        /// Lay out one frame of `project` on a `width_px` × `height_px`
        /// surface and hand it to the painter. Commands from the GUI run on
        /// `project`; `song_changed` says to rebind the engine.
        fn run_frame(
            self: &mut Canvas,
            project: &mut Project,
            width_px: u32,
            height_px: u32,
            scale: f32,
            now_ms: i64,
        ) -> CanvasFrame;
        /// Start painting with OpenGL on the context current now. `gl_loader`
        /// is the address of a C function `void* (const char* name)` that
        /// finds GL functions for that context.
        unsafe fn attach_gl(self: &mut CanvasPainter, gl_loader: usize) -> Result<()>;
        /// Free GL resources; call with the context still current.
        fn detach_gl(self: &mut CanvasPainter);
        /// The processor does the painting (GL thread, context current).
        fn is_software(self: &CanvasPainter) -> bool;
        /// Paint the newest frame: milliseconds taken, or -1 if none.
        fn paint(self: &mut CanvasPainter) -> f32;
        /// Paint the last frame again, all of it rather than what changed.
        fn paint_whole(self: &mut CanvasPainter) -> f32;
        /// How much of the window the last frame painted, 0 to 1.
        fn painted_share(self: &CanvasPainter) -> f32;
        /// Meter readings for the next frame, by node id; the master's
        /// (`live` false hides it); forget them all.
        fn set_meter(self: &mut Canvas, node_id: &str, reading: &MeterReading);
        fn set_master_meter(self: &mut Canvas, reading: &MeterReading);
        /// What low latency mode changed: latency before and after (ms)
        /// and the plugins bypassed.
        fn set_low_latency_report(
            self: &mut Canvas,
            before_ms: f32,
            after_ms: f32,
            changed: &[String],
        );
        /// The engine's measured load (0..1) and whether it's playing,
        /// for the machine budget's notice (§2q).
        fn set_live_load(self: &mut Canvas, load: f32, playing: bool);
        /// The bars for the processor and the memory (§2q): the audio load,
        /// its hardest block, the dropouts so far; Backline's memory, the
        /// computer's, and whether that's running short. True when the bars
        /// would look different, so a frame is worth drawing.
        fn set_usage_load(
            self: &mut Canvas,
            load: f32,
            worst: f32,
            dropouts: u64,
            playing: bool,
        ) -> bool;
        fn set_usage_memory(self: &mut Canvas, used: u64, total: u64, is_short: bool) -> bool;
        /// The bars are switched off (View menu): nothing need be read.
        fn usage_hidden(self: &Canvas) -> bool;
        /// What's said over the song while it records. True when a frame is
        /// worth drawing.
        fn set_recording_words(self: &mut Canvas, words: &Vec<BridgeWord>) -> bool;
        /// How much fits on the disk, for the Record button.
        fn set_recording_room(self: &mut Canvas, room: &str);
        /// The audio device, for the Settings window (§2s).
        fn set_audio_setup(self: &mut Canvas, setup: &BridgeAudioSetup);
        /// Another song is open: if something's wrong with its files, a
        /// window says so.
        fn look_over(self: &mut Canvas, project: &Project, now_ms: i64);
        /// A song couldn't be opened: a window says what's wrong, and mends it.
        fn cant_open(self: &mut Canvas, path: &str, why: &str);
        /// How many things that window shows (0 when it's closed).
        fn mending_shows(self: &Canvas) -> usize;
        /// The folder a "look_in" request asked for.
        fn look_in(self: &mut Canvas, folder: &str);
        /// The start page open or closed.
        fn show_start(self: &mut Canvas, on: bool);
        fn clear_meters(self: &mut Canvas);
        /// The playhead and what the engine is doing, before each frame.
        /// `by_hand`: recording was punched in while playing.
        fn set_transport(
            self: &mut Canvas,
            position: i64,
            playing: bool,
            recording: bool,
            by_hand: bool,
        );
        /// After it: the stretch being recorded (`to` is -1 for no end),
        /// and whether it's still being counted in.
        fn set_recorded(self: &mut Canvas, from: i64, to: i64, counting_in: bool);
        /// Before a recording's first `set_recorded`: the tracks whose notes
        /// it takes; and whether it's taking notes.
        fn will_record_notes(self: &mut Canvas, onto: Vec<String>);
        fn is_recording_notes(self: &Canvas) -> bool;
        /// After `set_recorded`: a key of a MIDI keyboard went down, or up
        /// (velocity 0), so many seconds ago, on the track that hears it. It
        /// sounds already; the window writes it down.
        fn heard_key(self: &mut Canvas, node: &str, pitch: u8, velocity: u8, ago: f64);
        /// Draw this recording as far as it is; and stop drawing it.
        fn show_capture(self: &mut Canvas, c: &Capture);
        /// How much sound of the armed tracks is held (`KeptSound`), and how
        /// many minutes there should be, 0 for none.
        fn set_kept(self: &mut Canvas, seconds: f64, bytes: u64);
        fn kept_minutes(self: &Canvas) -> u32;
        fn hide_capture(self: &mut Canvas);
        /// The canvas's menus, in order, and choosing one by its place in
        /// that list (true when it was Close).
        fn menu_items(self: &Canvas, mac: bool) -> Vec<BridgeMenuItem>;
        fn choose_item(self: &mut Canvas, index: usize) -> bool;
        /// Show the look in this file, to keep or put back.
        fn open_look_file(self: &mut Canvas, path: &str);
        /// Write a look where a person chose, over what's there if they said so.
        fn save_look_file(self: &mut Canvas, path: &str, text: &str);
        /// Audio files or a look let go over the canvas, at a point of it.
        fn drop_files(self: &mut Canvas, files: &[String], x: f32, y: f32);
        /// How much of the export is done, in percent; -1 when there's none.
        fn set_exporting(self: &mut Canvas, percent: i32);
        /// The bounce or freeze being made: how much of it is done, in
        /// percent (-1 while it waits), and how many more come after it.
        fn set_printing(self: &mut Canvas, freeze: bool, percent: i32, waiting: u32);
        fn clear_printing(self: &mut Canvas);
        /// Say something in the window; `refused` shows it as a problem.
        fn say(self: &mut Canvas, text: &str, refused: bool);
        /// Something the shell did, for View > Show Actions on Screen.
        fn show_action(self: &mut Canvas, what: &str, key: &str);
        /// What the last command or `say` said ("" when nothing yet).
        fn last_said(self: &Canvas) -> String;
        /// The window's preferences and its place in the song, as text to
        /// keep; `apply_prefs` takes them back (damage is skipped).
        fn prefs(self: &Canvas) -> String;
        fn apply_prefs(self: &mut Canvas, text: &str);
        /// The same, but not where the window was in the song.
        fn apply_prefs_elsewhere(self: &mut Canvas, text: &str);
        /// The listening level goes to the device's end from now on.
        fn use_ears(self: &mut Canvas, ears: &Ears);
        fn hears_on_speakers(self: &Canvas) -> bool;
        /// This computer's MIDI inputs (names) and which are on.
        fn set_midi_inputs(self: &mut Canvas, names: &[String], on: &[bool]);
        /// Plugins the scan found on this computer.
        fn set_installed_plugins(
            self: &mut Canvas,
            names: &[String],
            formats: &[String],
            instrument: &[bool],
        );
        /// The settings of an installed plugin that lanes can move: ids and
        /// names, in the plugin's order (none when it isn't here).
        fn set_plugin_settings(
            self: &mut Canvas,
            node_id: &str,
            slot: i32,
            ids: &[String],
            names: &[String],
        );
        /// The installed plugins whose settings couldn't be loaded, all of
        /// them, when that changed: ids and slots as for a window.
        fn set_lost_settings(self: &mut Canvas, node_ids: &[String], slots: &[i32]);
        /// Plugins that are off on this computer, all of them, newest first;
        /// `safe`: none play at all; `shows`: open the list, it's news.
        fn set_plugins_off(self: &mut Canvas, off: &[BridgeOff], safe: bool, shows: bool);
        /// Someone moved this setting in the plugin's own window.
        fn note_touched(self: &mut Canvas, node_id: &str, slot: i32, setting: &str, value: f64);
        /// Gain reduction of a node's insert (0-based slot), dB.
        fn set_reduction(self: &mut Canvas, node_id: &str, slot: u32, db: f32);
        /// Where a plugin's settings stand as its modulators move them, by
        /// setting (0..=1 of the travel, -1 not moved). `slot` is the
        /// insert (0-based) or -1 for the instrument.
        fn set_modulation(self: &mut Canvas, node_id: &str, slot: i32, positions: &[f32]);

        // Built-in plugins (bl-dsp): one per insert.
        // Instruments (bl-dsp): one per instrument track's slot.
        type Instr;
        fn instrument_new(kind: &str, rate: f64) -> Result<Box<Instr>>;
        /// Any thread; the audio thread applies it at its next block.
        fn set_param(self: &Instr, index: u32, value: f32);
        /// Its modulators, before it plays (these allocate).
        fn add_modulator(self: &mut Instr, modulator: &BridgeModulator) -> Result<()>;
        fn set_clock(self: &mut Instr, clock: &SongClock);
        fn set_lanes(self: &mut Instr, lanes: &SettingLanes);
        /// Audio thread, before rt_render: the song position of the
        /// block's first frame, and whether the song plays.
        fn rt_place(self: &Instr, sample: i64, playing: bool);
        /// Where a moved setting stands (0..=1 of its travel), or -1.
        fn modulated(self: &Instr, index: u32) -> f32;
        /// Any thread: release every note / stop every voice, next block.
        fn all_notes_off_soon(self: &Instr);
        fn silence_soon(self: &Instr);
        fn held(self: &Instr) -> u32;
        fn dropped_events(self: &Instr) -> u32;
        /// Not the audio thread: play (velocity > 0) or release a note at
        /// the next block. False if the queue was full.
        fn play_live(self: &Instr, pitch: u8, velocity: u8) -> bool;
        /// MIDI FX alone, in front of an installed instrument.
        fn midi_fx_new(rate: f64) -> Box<Instr>;
        /// Audio thread: the block's notes through the MIDI FX into `out`.
        unsafe fn rt_midi(
            self: &Instr,
            events: &[BridgeNoteEvent],
            out: &mut [BridgeNoteEvent],
            frames: u32,
        ) -> BridgeMidiOut;
        /// Before it plays: add a MIDI FX (settings in catalogue order).
        fn add_midi_fx(self: &mut Instr, kind: &str, values: &[f32]) -> Result<()>;
        /// Any thread: a MIDI FX setting, next block.
        fn set_fx_param(self: &Instr, slot: u32, index: u32, value: f32);
        /// Audio thread: render a block, playing `events` (in frame order).
        /// `right` may be null (mono).
        unsafe fn rt_render(
            self: &Instr,
            events: &[BridgeNoteEvent],
            left: *mut f32,
            right: *mut f32,
            frames: u32,
        );

        // Gain-match around a plugin Backline doesn't run (third-party or an
        // engine effect): a tap before it and a trim after it share one.
        type Matcher;
        fn matcher_new(rate: f64, late: u32, block: u32) -> Box<Matcher>;
        fn set_matching(self: &Matcher, gain_match: bool, delta: bool);
        fn set_mix(self: &Matcher, percent: f32);
        fn set_bypass(self: &Matcher, bypass: bool);
        /// Not the audio thread: how late the plugin is, in frames.
        fn set_late(self: &Matcher, frames: u32);
        /// It joins a plugin that's playing: the blend starts at the plugin
        /// alone, and moves once the dry side is there.
        fn joins(self: &Matcher);
        /// Before it plays: the lane its blend follows.
        fn set_lanes(self: &mut Matcher, lanes: &SettingLanes);
        fn rt_place(self: &Matcher, sample: i64, playing: bool);
        fn reset_soon(self: &Matcher);
        fn match_trim_db(self: &Matcher) -> f32;
        /// Audio thread, in series: before the plugin, then after it.
        unsafe fn rt_before(self: &Matcher, left: *mut f32, right: *mut f32, frames: u32);
        unsafe fn rt_after(self: &Matcher, left: *mut f32, right: *mut f32, frames: u32);

        /// How many settings a plugin has in the catalogue (tests).
        fn catalogue_settings(kind: &str) -> usize;

        // Automation lanes where the audio thread reads them (ADR-0014).
        type SettingLanes;
        fn setting_lanes_new() -> Box<SettingLanes>;
        fn share(self: &SettingLanes) -> Box<SettingLanes>;
        fn follow_insert(self: &SettingLanes, song: &EngineSong, row: i32, slot: u32);
        fn follow_blend(self: &SettingLanes, song: &EngineSong, row: i32, slot: u32);
        fn follow_instrument(self: &SettingLanes, song: &EngineSong, row: i32);
        fn describe(self: &SettingLanes) -> String;

        // Our fader, pan and mute, and a send's level.
        type Gains;
        fn gains_new() -> Box<Gains>;
        fn follow_strip(self: &Gains, song: &EngineSong, row: i32);
        fn follow_send(self: &Gains, song: &EngineSong, row: u32, send: u32);
        fn level_db(self: &Gains) -> f64;
        fn pan(self: &Gains) -> f64;
        fn describe(self: &Gains) -> String;
        type Fader;
        fn fader_new(gains: &Gains, rate: f64) -> Box<Fader>;
        fn reset_soon(self: &Fader);
        /// Audio thread: put the gain on a block that starts at `sample` of
        /// the song. `right` may be null (mono).
        unsafe fn rt_fade(
            self: &Fader,
            left: *mut f32,
            right: *mut f32,
            frames: u32,
            sample: i64,
            rolls: bool,
        );

        type Dsp;
        fn dsp_new(kind: &str, rate: f64) -> Result<Box<Dsp>>;
        /// Any thread; the audio thread applies it at its next block.
        fn set_param(self: &Dsp, index: u32, value: f32);
        /// Its modulators, before it plays (these allocate).
        fn add_modulator(self: &mut Dsp, modulator: &BridgeModulator) -> Result<()>;
        fn set_clock(self: &mut Dsp, clock: &SongClock);
        /// The lanes it follows, before it plays.
        fn set_lanes(self: &mut Dsp, lanes: &SettingLanes);
        /// Audio thread, before rt_process: the song position of the
        /// block's first frame, or where it stands.
        fn rt_place(self: &Dsp, sample: i64, playing: bool);
        /// Where a moved setting stands (0..=1 of its travel), or -1.
        fn modulated(self: &Dsp, index: u32) -> f32;
        fn latency_samples(self: &Dsp) -> u32;
        fn reduction_db(self: &Dsp) -> f32;
        fn reset_soon(self: &Dsp);
        fn set_matching(self: &Dsp, gain_match: bool, delta: bool);
        /// How much of it is heard beside what goes in, in percent.
        fn set_mix(self: &Dsp, percent: f32);
        /// Pass the dry sound, exactly as late as the processed one.
        fn set_bypass(self: &Dsp, bypass: bool);
        /// Audio thread: process in place. `right` may be null (mono).
        unsafe fn rt_process(self: &Dsp, left: *mut f32, right: *mut f32, frames: u32);
        /// As rt_process, with a sidechain key (`key_left` null for none;
        /// `key_right` null for a mono key).
        unsafe fn rt_process_keyed(
            self: &Dsp,
            left: *mut f32,
            right: *mut f32,
            key_left: *const f32,
            key_right: *const f32,
            frames: u32,
        );
        /// Whether this plugin listens to a sidechain.
        fn keyed(self: &Dsp) -> bool;

        // The guard for ears and speakers, and the listening level (guard.rs).
        type Ears;
        fn ears_new() -> Box<Ears>;
        fn share(self: &Ears) -> Box<Ears>;
        /// The listening level as a linear gain, 0 to 1.
        fn set_level(self: &Ears, gain: f32);
        fn level(self: &Ears) -> f32;
        fn play_tone(self: &Ears);
        fn is_shut(self: &Ears) -> bool;
        /// Something was shut out, and it's time to ask `who_was_it`.
        fn wants_a_look(self: &Ears, now_ms: i64, sick: bool) -> bool;
        /// The device's audio thread, last of all: the addresses of its
        /// channels (0 for one that's off).
        unsafe fn rt_hear(self: &Ears, channels: &[usize], frames: u32, rate: f64);
        /// A guard for one strip, before its sends.
        type StripGuard;
        fn strip(self: &Ears) -> Box<StripGuard>;
        fn is_shut(self: &StripGuard) -> bool;
        /// Audio thread. `right` may be null (mono).
        unsafe fn rt_check(
            self: &StripGuard,
            left: *mut f32,
            right: *mut f32,
            frames: u32,
            rate: f64,
        );
        /// Which tracks did it; they're muted. By row: how loud each was
        /// (dB), and whether its guard is shut (the master's is last).
        fn who_was_it(
            self: &mut Project,
            ears: &Ears,
            song: &EngineSong,
            peaks: &[f64],
            shut: &[bool],
            now_ms: i64,
        ) -> BridgeBlame;
        /// Whether an open microphone would howl through these speakers.
        fn would_howl(output: &str, input: &str) -> bool;

        // Smart meters: one slot per track and one for the master.
        type MeterBank;
        fn meter_bank_new(slots: u32) -> Box<MeterBank>;
        /// Set a slot up (allocates): when the audio for it is prepared.
        fn prepare_slot(self: &MeterBank, slot: u32, rate: f64, channels: u32, true_peak: bool);
        /// Audio thread: measure one block. `right` may be null (mono).
        unsafe fn rt_meter(
            self: &MeterBank,
            slot: u32,
            left: *const f32,
            right: *const f32,
            frames: u32,
        );
        fn reading(self: &MeterBank, slot: u32) -> MeterReading;
        /// Forget peaks, holds and integrated loudness (at the next block).
        fn reset_all(self: &MeterBank);

        // Logging and metrics (any thread except audio).
        fn init_logging(dir: &str) -> Result<()>;
        fn log_info(msg: &str);
        fn log_warn(msg: &str);
        fn log_error(msg: &str);
        fn ui_frame_ms(ms: f32);
        fn metrics_snapshot() -> MetricsSnapshot;
        fn metrics_reset_peak();
        fn recent_events(max: u32) -> Vec<String>;

        // Stream-safe mode (plan §2i): hide paths, names and emails on screen.
        fn set_stream_safe(on: bool);
        fn stream_safe() -> bool;
        /// A name or path as one word of a command line. Never build one by
        /// hand: juce::String::quoted leaves the end open after a quote.
        fn quoted_word(word: &str) -> String;
        /// Turn stream-safe mode on if BACKLINE_STREAM_SAFE=1.
        fn stream_safe_from_env();
        /// Text for the screen: unchanged unless stream-safe mode is on.
        fn redact_text(text: &str) -> String;
        fn metrics_warm_up();

        // Audio thread only: never allocate, lock or block.
        fn rt_xrun(at_sample: u64);
        fn rt_audio_load(load: f32);
    }
}

mod canvas;
mod capture;
mod clock;
mod kept;

mod apart;
mod dsp;
mod export;
mod guard;
mod hands;
mod hearing;
mod instrument;
mod lanes;
mod looks;
mod matcher;
mod meters;
mod modulation;
mod ours;
mod preview;
mod printing;
mod publish;
mod runs;
mod song;
mod sounds;
#[cfg(test)]
mod stuck_notes;
mod watching;

use bl_play::catalogue_settings;
use bl_project::copies::Want;
use canvas::{canvas_new, Canvas, CanvasPainter};
use capture::Capture;
use clock::{song_clock_new, SongClock};
use dsp::{dsp_new, Dsp};
use export::{finish_export, Export};
use ffi::{BridgeClip, BridgeNode, BridgeSettings, BridgeVersion, MetricsSnapshot};
use guard::{ears_new, would_howl, Ears, StripGuard};
use hands::{hand_stamper_new, HandStamper};
use hearing::{hearing_new, loudness_of, HearJob, Hearing};
use instrument::{instrument_new, midi_fx_new, Instr};
use kept::{keep_sound, KeptSound};
use lanes::{fader_new, gains_new, setting_lanes_new, Fader, Gains, SettingLanes};
use matcher::{matcher_new, Matcher};
use meters::{meter_bank_new, MeterBank};
use preview::{preview_new, Preview};
use printing::{PrintStop, Printing};
use runs::{hang_watch, run_start, HangWatch, Notes, Run};
use song::{engine_plan, engine_song_blank, engine_song_during_take, EngineSong};
use sounds::{library_open, project_create_from, Sounds};
use watching::{has_slept, keeper_new, recording_room, Keeper};

/// Errors crossing the bridge become C++ exceptions (`rust::Error`) carrying this text.
type BridgeResult<T> = Result<T, Box<dyn std::error::Error>>;

/// A project as the app sees it: in memory (the demo, a new untitled song)
/// or backed by a project folder on disk.
pub struct Project {
    session: Session,
    report: bl_project::OpenReport,
    /// Every command that changed the song this session (ADR-0004).
    log: bl_commands::CommandLog,
    /// The app's sound library, once the shell has handed it over.
    /// The library's folder, once the shell has handed it over.
    kept: Option<sounds::Kept>,
    /// The stretched copies last asked for.
    wanted: std::cell::RefCell<Vec<Arc<[Want]>>>,
    /// Those that songs rendered beside it play.
    apart: apart::AllKept,
    /// Where the engine's playhead is, and, while a new tempo is on its way
    /// there, the tempo it still has and the one to come: playing goes on
    /// from the same beat, which is then at another sample.
    playhead: std::cell::Cell<i64>,
    playing: std::cell::Cell<bool>,
    ahead: std::cell::RefCell<Option<(Arc<bl_model::TempoMap>, Arc<bl_model::TempoMap>)>>,
    /// Takes heard in place of their tracks' playlists. Not in the song:
    /// nothing saves, exports or freezes it.
    listening: Listening,
    /// The hands on its controls, and what's written of them.
    desk: hands::Desk,
    /// The recording under way, for as long as it isn't in the song.
    recording: std::cell::RefCell<std::sync::Weak<capture::Under>>,
    /// Another Alternate was opened, and the shell hasn't heard yet.
    switched: bool,
    /// Files that are played were changed by a repair.
    remade: bool,
    /// The export under way: which Alternate it's of, how far that was, and
    /// the file's name.
    exporting: std::cell::RefCell<Option<(String, bl_model::Mark, String)>>,
}

use bl_play::Listening;

#[allow(clippy::large_enum_variant)] // there is only ever one
enum Session {
    Memory(bl_model::Project),
    Disk(bl_project::ProjectBundle),
}

/// A folder's copies, as what's played asks for them.
fn port(copies: &bl_project::copies::Copies) -> Arc<dyn bl_play::copies::Copies> {
    Arc::new(copies.clone())
}

/// A folder's song: its stretched copies are Rubber Band's (ADR-0012).
fn on_disk(mut b: bl_project::ProjectBundle) -> Session {
    b.stretch_with(bl_project::copies::Settings {
        stretcher: Arc::new(bl_stretch::RubberBand),
        ..Default::default()
    });
    Session::Disk(b)
}

impl Project {
    fn over(session: Session, report: bl_project::OpenReport) -> Box<Project> {
        let map = match &session {
            Session::Memory(p) => p.tempo_map(),
            Session::Disk(b) => b.project().tempo_map(),
        };
        Box::new(Project {
            session,
            report,
            log: Default::default(),
            kept: None,
            wanted: Default::default(),
            apart: Default::default(),
            playhead: Default::default(),
            playing: Default::default(),
            ahead: Default::default(),
            listening: Default::default(),
            desk: hands::Desk::new(map),
            recording: Default::default(),
            switched: false,
            remade: false,
            exporting: Default::default(),
        })
    }

    fn memory(p: bl_model::Project) -> Box<Project> {
        Project::over(Session::Memory(p), Default::default())
    }

    fn model(&self) -> &bl_model::Project {
        match &self.session {
            Session::Memory(p) => p,
            Session::Disk(b) => b.project(),
        }
    }

    fn model_mut(&mut self) -> &mut bl_model::Project {
        match &mut self.session {
            Session::Memory(p) => p,
            Session::Disk(b) => b.project_mut(),
        }
    }

    fn bundle(&self) -> BridgeResult<&bl_project::ProjectBundle> {
        match &self.session {
            Session::Disk(b) => Ok(b),
            Session::Memory(_) => Err("this project isn't saved to a folder yet".into()),
        }
    }
}

fn project_new() -> Result<Box<Project>, bl_model::ModelError> {
    let mut p = bl_model::Project::new(None)?;
    bl_commands::start_song(&mut p)?;
    Ok(Project::memory(p))
}

fn project_demo() -> Result<Box<Project>, bl_model::ModelError> {
    Ok(Project::memory(bl_model::demo_project(None)?))
}

fn project_load(bytes: &[u8]) -> Result<Box<Project>, bl_model::ModelError> {
    Ok(Project::memory(bl_model::Project::load(bytes, None)?))
}

fn project_create_at(path: &str, title: &str) -> BridgeResult<Box<Project>> {
    let mut b = bl_project::ProjectBundle::create(path, title, None)?;
    bl_commands::start_song(b.project_mut())?;
    b.save()?;
    tracing::info!("created project at {path}");
    Ok(Project::over(on_disk(b), Default::default()))
}

fn project_open_at(path: &str) -> BridgeResult<Box<Project>> {
    let (b, report) = bl_project::ProjectBundle::open(path, None)?;
    tracing::info!(
        "opened project at {path} (unclean: {}, newer autosave: {})",
        report.previous_session_unclean,
        report.newer_autosave.is_some()
    );
    Ok(Project::over(on_disk(b), report))
}

fn parse_kind(kind: &str) -> Option<bl_model::NodeKind> {
    use bl_model::NodeKind::*;
    Some(match kind {
        "summing_stack" => SummingStack,
        "folder_stack" => FolderStack,
        "audio_track" => AudioTrack,
        "instrument_track" => InstrumentTrack,
        "aux_track" => AuxTrack,
        "vca_track" => VcaTrack,
        _ => return None,
    })
}

fn kind_str(k: bl_model::NodeKind) -> &'static str {
    use bl_model::NodeKind::*;
    match k {
        SummingStack => "summing_stack",
        FolderStack => "folder_stack",
        AudioTrack => "audio_track",
        InstrumentTrack => "instrument_track",
        AuxTrack => "aux_track",
        VcaTrack => "vca_track",
    }
}

/// A song as the engine plays it. What `last` already worked out is shared;
/// stretched clips still need their copies (`bl_play::EngineSong::dress`).
fn song_from(
    s: &bl_model::ProjectSnapshot,
    master_inserts: &[bl_model::Insert],
    listening: &Listening,
    last: &EngineSong,
) -> EngineSong {
    let cycle = bl_commands::playable_cycle(s, 0).unwrap_or_default();
    bl_play::song_from(s, master_inserts, cycle, listening, &last.core).into()
}

fn note_full_rebuild(why: &str) {
    bl_metrics::full_rebuild(why);
}

impl Project {
    fn save(&self) -> Result<Vec<u8>, bl_model::ModelError> {
        self.model().save()
    }
    fn title(&self) -> String {
        self.model().snapshot().title
    }
    fn sample_rate(&self) -> u32 {
        self.model().snapshot().sample_rate
    }
    #[cfg(test)]
    fn tempo_bpm(&self) -> f64 {
        self.model().tempo_map().start_bpm()
    }
    fn bar_starts(&self, seconds: f64) -> Vec<f64> {
        let map = self.model().tempo_map();
        (1..=10_000)
            .map(|bar| map.frame(map.bar_quarter(bar)) / f64::from(map.rate()))
            .take_while(|at| *at <= seconds)
            .collect()
    }

    fn nodes(&self) -> Vec<BridgeNode> {
        let nodes = bl_play::flatten(&self.model().snapshot(), &self.listening).0;
        nodes.iter().map(song::node).collect()
    }
    fn clips(&self) -> Vec<BridgeClip> {
        let tempo = self.model().tempo_map();
        let sources = bl_play::flatten(&self.model().snapshot(), &self.listening).1;
        (0..)
            .zip(&sources)
            .flat_map(|(row, s)| {
                let clips = bl_play::source_clips(s, &tempo).0.into_iter();
                clips.map(move |c| song::clip(row, &c))
            })
            .collect()
    }
    fn engine_song(&self, last: &EngineSong) -> Box<EngineSong> {
        let mut song = self.song_for(last, &self.listening);
        song.core.hands = self.desk.table();
        song.stamping = Some(self.desk.stamping.clone());
        song
    }

    fn engine_song_kept(&self, last: &EngineSong) -> Box<EngineSong> {
        self.song_for(last, &Listening::new())
    }

    /// Hear a take in place of its track's playlist, or (`None`) the
    /// playlist again. A take that goes away stops by itself.
    pub(crate) fn listen_to(&mut self, track: bl_model::NodeId, take: Option<bl_model::TakeId>) {
        match take {
            Some(t) => self.listening.insert(track, t),
            None => self.listening.remove(&track),
        };
    }

    fn listen(&mut self, node_id: &str, take: &str) -> BridgeResult<()> {
        let id = self.find(node_id)?;
        let song = self.model().snapshot();
        let take = match take {
            "" => None,
            what => {
                let n = song.find(id).ok_or("there's no such track")?;
                Some(bl_commands::find_take(&n.name, &n.takes, what)?.id.clone())
            }
        };
        self.listen_to(id, take);
        Ok(())
    }

    fn stop_listening(&mut self) -> bool {
        let any = !self.listening.is_empty();
        self.listening.clear();
        any
    }

    fn song_for(&self, last: &EngineSong, listening: &Listening) -> Box<EngineSong> {
        let (s, inserts) = (self.model().snapshot(), self.model().master_inserts());
        let mut song = song_from(&s, &inserts, listening, last);
        song.core.set_alternate(self.alternate());
        if let Session::Disk(b) = &self.session {
            let new_time = song.core.tempo_map() != last.core.tempo_map();
            *self.ahead.borrow_mut() =
                new_time.then(|| (last.core.tempo_map().clone(), song.core.tempo_map().clone()));
            self.copies_playhead(self.playhead.get(), self.playing.get());
            // What the engine still plays goes on being made until it has
            // the new song (`engine_has`).
            self.want_copies(b, [last, &song]);
            song.core
                .dress(&port(b.copies()), &last.core, self.playing.get());
        }
        Box::new(song)
    }
    fn engine_has(&self, song: &EngineSong) {
        self.desk.engine_has(self.model(), song);
        if let Session::Disk(b) = &self.session {
            self.ahead.take();
            self.want_copies(b, [song, song]);
            // Files still being played stay until they aren't.
            if song.core.over().is_none() {
                b.copies().tidy();
            }
        }
    }
    /// Ask for the stretched copies of these songs, and of a print under
    /// way, unless that's what was asked for last.
    fn want_copies(&self, b: &bl_project::ProjectBundle, songs: [&EngineSong; 2]) {
        self.want(b, songs.into_iter().flat_map(|s| s.core.wants()));
    }
    fn want(&self, b: &bl_project::ProjectBundle, all: impl Iterator<Item = Arc<[Want]>>) {
        let mut wants: Vec<Arc<[Want]>> = Vec::new();
        for w in all.chain(self.apart.wants()) {
            if !wants.iter().any(|x| Arc::ptr_eq(x, &w)) {
                wants.push(w);
            }
        }
        let mut last = self.wanted.borrow_mut();
        let same =
            last.len() == wants.len() && last.iter().zip(&wants).all(|(a, b)| Arc::ptr_eq(a, b));
        if !same {
            b.want_copies(wants.iter().flat_map(|w| w.iter().cloned()).collect());
            *last = wants;
        }
    }
    #[cfg(test)]
    fn wait_for_copies(&self) {
        let most = std::time::Duration::from_secs(60);
        self.bundle().unwrap().copies().wait(most).unwrap();
    }
    fn copies_version(&self) -> u64 {
        self.bundle().map_or(0, |b| b.copies().version())
    }
    fn copies_left(&self) -> usize {
        self.bundle().map_or(0, |b| b.copies().left().0)
    }
    fn copies_playhead(&self, sample: i64, playing: bool) {
        self.playhead.set(sample);
        self.playing.set(playing);
        if let Session::Disk(b) = &self.session {
            let at = match &*self.ahead.borrow() {
                Some((now, next)) => next.grain_sample(now.grain_at(sample.max(0))),
                None => sample,
            };
            b.copies().playhead(at);
        }
    }
    fn copies_problems(&self) -> Vec<String> {
        self.bundle().map_or(Vec::new(), |b| b.copies().problems())
    }
    fn settings(&self) -> BridgeSettings {
        let (s, inserts) = (self.model().snapshot(), self.model().master_inserts());
        let cycle = bl_commands::playable_cycle(&s, 0).unwrap_or_default();
        song::settings(&bl_play::settings_of(&s, &inserts, cycle))
    }

    fn snapshot_json(&self) -> String {
        serde_json_string(&self.model().snapshot())
    }

    fn find(&self, node_id: &str) -> Result<bl_model::NodeId, bl_model::ModelError> {
        self.model()
            .snapshot()
            .walk()
            .into_iter()
            .map(|(_, n)| n.id)
            .find(|id| id.to_string() == node_id)
            .ok_or(bl_model::ModelError::NoSuchVersion(format!(
                "node {node_id}"
            )))
    }

    fn set_fader_db(&mut self, node_id: &str, db: f64) -> Result<(), bl_model::ModelError> {
        let id = self.find(node_id)?;
        self.model_mut().set_fader_db(id, db)
    }
    fn undo(&mut self) -> Result<bool, bl_model::ModelError> {
        self.model_mut().undo()
    }
    fn redo(&mut self) -> Result<bool, bl_model::ModelError> {
        self.model_mut().redo()
    }
    fn save_version(&mut self, name: &str, now_ms: i64) -> Result<String, bl_model::ModelError> {
        Ok(self.model_mut().save_automatic_version(name, now_ms)?.id)
    }
    fn version_names(&self) -> Vec<String> {
        self.model()
            .versions()
            .into_iter()
            .map(|v| v.name)
            .collect()
    }

    fn versions(&self) -> Vec<BridgeVersion> {
        self.model()
            .versions()
            .into_iter()
            .map(|v| BridgeVersion {
                id: v.id,
                name: v.name,
                created_ms: v.created_ms,
                author_peer: v.author_peer,
                bounced: v.bounced.is_some(),
                automatic: v.automatic,
            })
            .collect()
    }

    fn restore_version(
        &mut self,
        version_id: &str,
        now_ms: i64,
    ) -> Result<String, bl_model::ModelError> {
        Ok(self.model_mut().restore_version(version_id, now_ms)?.id)
    }

    fn add_node(&mut self, parent_id: &str, kind: &str, name: &str) -> BridgeResult<String> {
        let kind = parse_kind(kind).ok_or_else(|| format!("unknown track kind {kind:?}"))?;
        let parent = if parent_id.is_empty() {
            None
        } else {
            Some(self.find(parent_id)?)
        };
        Ok(self.model_mut().add_node(parent, kind, name)?.to_string())
    }

    fn is_on_disk(&self) -> bool {
        matches!(self.session, Session::Disk(_))
    }

    fn alternate(&self) -> &str {
        match self.bundle().map(|b| b.open_alternate()) {
            Ok(a) if !a.is_main() => &a.id,
            _ => "",
        }
    }

    fn alternate_name(&self) -> String {
        match self.bundle() {
            Ok(b) if b.alternates().len() > 1 => b.open_alternate().name.clone(),
            _ => String::new(),
        }
    }

    fn take_switched(&mut self) -> bool {
        std::mem::take(&mut self.switched)
    }

    fn take_remade(&mut self) -> bool {
        std::mem::take(&mut self.remade)
    }

    fn open_trouble(&self) -> String {
        self.report.trouble.clone().unwrap_or_default()
    }

    fn save_plugin_state(
        &mut self,
        node_id: &str,
        slot: i32,
        bytes: &[u8],
    ) -> BridgeResult<String> {
        let root = self.bundle()?.root().to_path_buf();
        let strip = if node_id == "master" {
            bl_model::Strip::Master
        } else {
            bl_model::Strip::Node(self.find(node_id)?)
        };
        let slot = match slot {
            -1 => bl_model::Slot::Instrument,
            i if i >= 0 => bl_model::Slot::Insert(i as usize),
            _ => return Err("no such plugin slot".into()),
        };
        let hash = bl_assets::states::write_state(&root, bytes)?;
        self.model_mut()
            .set_plugin_state(strip, slot, Some(&hash))?;
        Ok(hash)
    }

    fn plugin_state(&self, hash: &str) -> BridgeResult<Vec<u8>> {
        let root = self.bundle()?.root().to_path_buf();
        Ok(bl_assets::states::read_state(&root, hash)?)
    }

    fn export_name(&self) -> String {
        let title = match self.alternate_name() {
            a if a.is_empty() => self.title(),
            a => format!("{} - {a}", self.title()),
        };
        export::name(&title)
    }
    fn start_export(
        &self,
        path: &str,
        replace: bool,
        date: &str,
        time: &str,
    ) -> Result<Box<Export>, String> {
        let info = bl_assets::bwf::BextInfo {
            description: self.title(),
            originator: "Backline".into(),
            origination_date: date.into(),
            origination_time: time.into(),
            ..Default::default()
        };
        let root = self.bundle().ok().map(|b| b.root());
        let out = export::start(path, root, replace, self.sample_rate(), info)?;
        let id = self.bundle().map(|b| b.open_alternate().id.clone());
        let file = std::path::Path::new(path).file_name();
        let file = file.map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        *self.exporting.borrow_mut() = Some((id.unwrap_or_default(), self.model().mark(), file));
        Ok(Box::new(out))
    }

    fn exported(&mut self, now_ms: i64) -> BridgeResult<()> {
        let Some((alternate, was, file)) = self.exporting.take() else {
            return Ok(());
        };
        match &mut self.session {
            Session::Disk(b) => Ok(b.mark_exported(&alternate, &file, now_ms, &was)?),
            Session::Memory(p) => Ok(p.mark_exported(&file, now_ms, &was)?),
        }
    }
    fn root_path(&self) -> String {
        match &self.session {
            Session::Disk(b) => b.root().to_string_lossy().into_owned(),
            Session::Memory(_) => String::new(),
        }
    }

    fn save_to_disk(&self) -> BridgeResult<()> {
        Ok(self.bundle()?.save()?)
    }

    fn autosave(&self, now_ms: i64) -> BridgeResult<String> {
        Ok(self
            .bundle()?
            .autosave(now_ms)?
            .to_string_lossy()
            .into_owned())
    }

    fn previous_session_unclean(&self) -> bool {
        self.report.previous_session_unclean
    }

    fn newer_autosave(&self) -> String {
        self.report
            .newer_autosave
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn recover_autosave(&mut self, path: &str) -> BridgeResult<()> {
        match &mut self.session {
            Session::Disk(b) => b.recover(path)?,
            Session::Memory(_) => return Err("this project isn't saved to a folder".into()),
        }
        self.report = Default::default();
        tracing::info!("recovered autosave {path}");
        Ok(())
    }

    fn close_session(&mut self) -> BridgeResult<()> {
        // Save while the bundle is still in place: if it fails (disk full,
        // folder gone) the session is untouched and nothing is lost.
        if let Session::Disk(b) = &self.session {
            b.save()?;
        }
        self.end_session(bl_project::ProjectBundle::release, "closed")
    }

    fn abandon_session(&mut self) -> BridgeResult<()> {
        self.end_session(bl_project::ProjectBundle::abandon, "abandoned")
    }

    fn end_session(
        &mut self,
        end: fn(bl_project::ProjectBundle) -> bl_model::Project,
        what: &str,
    ) -> BridgeResult<()> {
        let placeholder = Session::Memory(bl_model::Project::new(None)?);
        match std::mem::replace(&mut self.session, placeholder) {
            Session::Disk(b) => {
                let root = b.root().to_path_buf();
                self.session = Session::Memory(end(b));
                tracing::info!("{what} project at {}", root.display());
            }
            mem @ Session::Memory(_) => self.session = mem,
        }
        Ok(())
    }

    fn import_audio(&mut self, track_id: &str, path: &str, start: i64) -> BridgeResult<BridgeClip> {
        let track = self.find(track_id)?;
        let index = self
            .nodes()
            .iter()
            .position(|n| n.id == track_id)
            .ok_or("track vanished")? as u32;
        let Session::Disk(b) = &mut self.session else {
            return Err("save the project to a folder before importing audio".into());
        };
        let imported = b.import_audio(path, track, start)?;
        let c = imported.clip;
        Ok(song::clip(index, &bl_play::engine_clip(&c)))
    }

    fn playable_path(&self, asset_id: &str) -> BridgeResult<String> {
        Ok(self
            .bundle()?
            .playable_path(asset_id)?
            .to_string_lossy()
            .into_owned())
    }

    fn save_as(&mut self, path: &str) -> BridgeResult<()> {
        if self.is_on_disk() {
            return Err("Save As for a project already in a folder isn't supported yet".into());
        }
        // Check the target before taking the project out, so a failure leaves it untouched.
        if std::path::Path::new(path)
            .join(bl_assets::PROJECT_DIR)
            .join(bl_project::SONG_FILE)
            .exists()
        {
            return Err(format!("{path} already holds a Backline project").into());
        }
        let placeholder = Session::Memory(bl_model::Project::new(None)?);
        let Session::Memory(model) = std::mem::replace(&mut self.session, placeholder) else {
            unreachable!("checked above")
        };
        // Round-trip through bytes so a failed create can hand the project back.
        let bytes = model.save()?;
        match bl_project::ProjectBundle::create_with(path, model) {
            Ok(b) => {
                self.session = on_disk(b);
                self.wanted.take();
                tracing::info!("saved project to {path}");
                Ok(())
            }
            Err(e) => {
                self.session = Session::Memory(bl_model::Project::load(&bytes, None)?);
                Err(e.into())
            }
        }
    }
}

fn serde_json_string<T: std::fmt::Debug>(v: &T) -> String {
    // The snapshot is plain data; Debug is enough for golden tests and the
    // inspector without pulling serde_json into the bridge's public surface.
    format!("{v:#?}")
}

// ------------------------------------------------------------------ commands (ADR-0004)

impl bl_commands::Workspace for Session {
    fn project(&self) -> &bl_model::Project {
        match self {
            Session::Memory(p) => p,
            Session::Disk(b) => b.project(),
        }
    }
    fn project_mut(&mut self) -> &mut bl_model::Project {
        match self {
            Session::Memory(p) => p,
            Session::Disk(b) => b.project_mut(),
        }
    }
    fn bundle(&self) -> Option<&bl_project::ProjectBundle> {
        match self {
            Session::Disk(b) => Some(b),
            Session::Memory(_) => None,
        }
    }
    fn bundle_mut(&mut self) -> Option<&mut bl_project::ProjectBundle> {
        match self {
            Session::Disk(b) => Some(b),
            Session::Memory(_) => None,
        }
    }
}

impl Project {
    fn run_command(&mut self, line: &str, now_ms: i64) -> BridgeResult<String> {
        if bl_commands::alternates::leaves_song(line) {
            self.can_leave()?;
            // What hands wrote is the one's that's left.
            self.finish_writing(now_ms);
        }
        let was = self.alternate().to_owned();
        let ctx = bl_commands::Context { now_ms };
        let mut log = std::mem::take(&mut self.log);
        let ran = self.with_desk(|desk| log.run(desk, line, &ctx));
        self.log = log;
        if self.alternate() != was {
            self.arrived();
        }
        if ran.is_ok() && bl_commands::mend::line_changes_files(line) {
            self.remade = true;
        }
        match ran {
            Ok(o) => Ok(o.message),
            Err(e) => {
                let why = e.to_string();
                let why = bl_commands::brief(&why);
                tracing::info!("command refused: {}: {why}", bl_commands::brief(line));
                Err(why.into_owned().into())
            }
        }
    }

    /// A recording goes into the Alternate it was begun in, so that one
    /// stays open until it has.
    fn can_leave(&self) -> BridgeResult<()> {
        match self.recording.borrow().upgrade().as_deref() {
            None => Ok(()),
            Some(capture::Under::Way) => Err("Stop recording first".into()),
            Some(capture::Under::Repair) => {
                Err("a recording is still coming into the song: try again in a moment".into())
            }
        }
    }

    /// Another Alternate is open.
    fn arrived(&mut self) {
        self.listening.clear();
        self.switched = true;
        let newer = self.bundle().ok().and_then(|b| b.newer_autosave());
        self.report.newer_autosave = newer.map(std::path::Path::to_path_buf);
        self.report.trouble = None;
    }

    /// The song with the library's folder beside it, as commands need it.
    fn with_desk<T>(&mut self, f: impl FnOnce(&mut dyn bl_commands::Workspace) -> T) -> T {
        let mut templates = self.kept.as_ref().map(|k| k.templates.clone());
        let mut shelf = self.kept.as_ref().map(|k| k.sounds.borrow_mut());
        f(&mut bl_commands::WithLibrary {
            song: &mut self.session,
            library: shelf
                .as_deref_mut()
                .map(|l| l as &mut dyn bl_commands::library::SoundLibrary),
            templates: templates
                .as_mut()
                .map(|t| t as &mut dyn bl_templates::TemplateStore),
        })
    }

    fn command_log(&self) -> String {
        self.log.to_text()
    }
}

fn needs_plugins(line: &str) -> bool {
    bl_commands::templates::needs_plugins(line)
}

fn command_help(name: &str) -> String {
    let name = name.trim();
    bl_commands::help_text((!name.is_empty()).then_some(name))
        .unwrap_or_else(|| format!("there's no command called \"{name}\""))
}

fn core_version() -> String {
    format!("backline-core {}", env!("CARGO_PKG_VERSION"))
}

fn init_logging(dir: &str) -> std::io::Result<()> {
    bl_metrics::init_logging(Path::new(dir))
}

fn log_info(msg: &str) {
    tracing::info!(target: "app", "{msg}");
    bl_metrics::remember(format!("info: {msg}"));
}
fn log_warn(msg: &str) {
    tracing::warn!(target: "app", "{msg}");
    bl_metrics::remember(format!("warn: {msg}"));
}
fn log_error(msg: &str) {
    tracing::error!(target: "app", "{msg}");
    bl_metrics::remember(format!("error: {msg}"));
}

fn ui_frame_ms(ms: f32) {
    bl_metrics::ui_frame_ms(ms)
}

fn metrics_snapshot() -> MetricsSnapshot {
    let s = bl_metrics::snapshot();
    MetricsSnapshot {
        xruns: s.xruns,
        dropped_events: s.dropped_events,
        audio_load: s.audio_load,
        audio_load_peak: s.audio_load_peak,
        ui_frame_ms: s.ui_frame_ms,
        full_rebuilds: s.full_rebuilds,
        last_rebuild: bl_metrics::last_rebuild_reason(),
    }
}
fn metrics_reset_peak() {
    bl_metrics::reset_peak()
}
fn recent_events(max: u32) -> Vec<String> {
    bl_metrics::recent(max as usize)
}
fn set_stream_safe(on: bool) {
    bl_privacy::set_stream_safe(on);
    tracing::info!("stream-safe mode {}", if on { "on" } else { "off" });
}
fn quoted_word(word: &str) -> String {
    bl_commands::quote(word)
}

fn stream_safe() -> bool {
    bl_privacy::stream_safe()
}
fn stream_safe_from_env() {
    bl_privacy::init_from_env()
}
fn redact_text(text: &str) -> String {
    bl_privacy::redact(text)
}
fn metrics_warm_up() {
    bl_metrics::warm_up()
}

fn rt_xrun(at_sample: u64) {
    bl_metrics::rt_xrun(at_sample)
}
fn rt_audio_load(load: f32) {
    bl_metrics::rt_audio_load(load)
}

#[cfg(test)]
mod alternate_tests;
#[cfg(test)]
mod follow_tests;
#[cfg(test)]
mod m5_tests;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_flattens_depth_first_with_parents() {
        let p = project_demo().unwrap();
        let n = p.nodes();
        let rows: Vec<_> = n
            .iter()
            .map(|x| (x.depth, x.parent, x.name.as_str()))
            .collect();
        assert_eq!(rows[0], (0, -1, "Drums"));
        assert_eq!(rows[3], (1, 0, "Cymbals"));
        assert_eq!(rows[4], (2, 3, "Hi-Hat"));
        assert_eq!(rows[6], (0, -1, "Guitars"));
        let c = p.clips();
        assert_eq!(c.len(), 2);
        assert_eq!(n[c[0].node as usize].name, "Kick In");
    }

    #[test]
    fn round_trip_through_bytes() {
        let mut p = project_demo().unwrap();
        let id = p.nodes()[1].id.clone();
        p.set_fader_db(&id, -4.5).unwrap();
        p.save_version("mix 1", 10).unwrap();
        let q = project_load(&p.save().unwrap()).unwrap();
        assert_eq!(q.nodes()[1].fader_db, -4.5);
        assert_eq!(q.version_names(), vec!["mix 1".to_string()]);
    }

    #[test]
    fn disk_session_create_save_crash_recover() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Song.backline");
        let root = root.to_str().unwrap();

        let mut p = project_create_at(root, "Song").unwrap();
        assert!(p.is_on_disk());
        let stack = p.add_node("", "summing_stack", "Drums").unwrap();
        p.add_node(&stack, "audio_track", "Kick").unwrap();
        assert!(p.add_node("", "kazoo", "x").is_err());
        p.save_to_disk().unwrap();

        std::thread::sleep(std::time::Duration::from_millis(20));
        p.add_node("", "audio_track", "Late idea").unwrap();
        p.autosave(1).unwrap();
        drop(p); // crash: no close

        let mut q = project_open_at(root).unwrap();
        assert!(q.previous_session_unclean());
        let auto = q.newer_autosave();
        assert!(!auto.is_empty());
        assert_eq!(q.nodes().len(), 2);
        q.recover_autosave(&auto).unwrap();
        assert_eq!(q.nodes().len(), 3);
        assert!(q.newer_autosave().is_empty());
        q.close_session().unwrap();
        assert!(!q.is_on_disk());
        assert_eq!(q.nodes().len(), 3, "still usable in memory after close");

        let r = project_open_at(root).unwrap();
        assert!(!r.previous_session_unclean());
        assert_eq!(r.title(), "Song");
        assert_eq!(r.nodes()[1].depth, 1);
    }

    #[test]
    fn save_as_keeps_contents_and_moves_to_disk() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Demo.backline");
        let root = root.to_str().unwrap();
        let mut p = project_demo().unwrap();
        p.save_version("before save", 5).unwrap();
        p.save_as(root).unwrap();
        assert!(p.is_on_disk());
        assert!(p.save_as(root).is_err());
        p.close_session().unwrap();
        let q = project_open_at(root).unwrap();
        assert_eq!(q.nodes().len(), 11);
        assert_eq!(q.version_names(), vec!["before save".to_string()]);

        // A second untitled project can't overwrite it, and stays intact.
        let mut other = project_demo().unwrap();
        assert!(other.save_as(root).is_err());
        assert_eq!(other.nodes().len(), 11);
        assert!(!other.is_on_disk());
    }

    #[test]
    fn abandoning_a_session_looks_like_a_crash_and_close_keeps_the_song() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("A.backline");
        let path = root.to_str().unwrap();
        let mut p = project_create_at(path, "A").unwrap();
        p.add_node("", "audio_track", "Vox").unwrap();
        assert!(project_open_at(path).is_err(), "a second copy is refused");
        p.abandon_session().unwrap();
        assert!(!p.is_on_disk());
        assert_eq!(p.nodes().len(), 1, "the song stays in memory");
        let mut q = project_open_at(path).unwrap();
        assert!(q.previous_session_unclean());
        q.close_session().unwrap();
        assert!(!q.is_on_disk());
        assert!(!project_open_at(path).unwrap().previous_session_unclean());
    }

    #[test]
    fn settings_and_arming_reach_the_engine_side() {
        let mut p = project_new().unwrap();
        let s = p.settings();
        assert_eq!(
            (
                p.tempo_bpm(),
                p.engine_song(&engine_song_blank()).meter_steps()[0].beats,
                p.engine_song(&engine_song_blank()).meter_steps()[0].unit,
                s.click,
                s.count_in_bars
            ),
            (120.0, 4, 4, 1, 1)
        );
        assert_eq!(s.key, "");
        for line in [
            "track.add audio Vox",
            "song.meter 7/8",
            "song.key Bbm",
            "click always",
            "countin 2",
            "tempo 96",
            "arm Vox",
        ] {
            p.run_command(line, 0).unwrap();
        }
        let s = p.settings();
        assert_eq!(
            (
                p.tempo_bpm(),
                p.engine_song(&engine_song_blank()).meter_steps()[0].beats,
                p.engine_song(&engine_song_blank()).meter_steps()[0].unit,
                s.click,
                s.count_in_bars
            ),
            (96.0, 7, 8, 2, 2)
        );
        assert_eq!(s.key, "Bb minor");
        assert!(p.nodes()[0].armed);
    }

    #[test]
    fn commands_through_the_bridge() {
        let mut p = project_new().unwrap();
        let m = p.run_command("track.add audio \"Lead Vox\"", 0).unwrap();
        assert!(m.contains("Lead Vox"), "{m}");
        p.run_command("fader.set \"Lead Vox\" -4.5", 0).unwrap();
        assert_eq!(p.nodes()[0].fader_db, -4.5);
        p.run_command("tracks", 0).unwrap();
        let e = p
            .run_command("fader.set Nobody 0", 0)
            .unwrap_err()
            .to_string();
        assert!(e.contains("Nobody"), "{e}");
        assert!(p.run_command("audio.import \"Lead Vox\" x.wav", 0).is_err());
        assert_eq!(p.command_log().lines().count(), 3, "header + 2 changes");
        assert!(command_help("").contains("fader.set"));
        assert!(command_help("nope").contains("no command"));
    }

    #[test]
    fn a_recording_through_the_bridge() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("R.backline");
        let mut p = project_create_at(root.to_str().unwrap(), "R").unwrap();
        for l in ["track.add audio Vox", "countin 0", "arm Vox"] {
            p.run_command(l, 0).unwrap();
        }
        let onto = p.record_onto("", &Vec::new()).unwrap();
        assert_eq!(onto.nodes.len(), 1);
        // Ones that are gone, or never were, aren't heard.
        let some = ["7@7".to_string(), onto.nodes[0].clone(), "?".into()];
        assert_eq!(p.monitored(&some), [false, true, false]);
        p.run_command("monitor Vox off", 0).unwrap();
        assert_eq!(p.monitored(&some), [false; 3]);
        p.run_command("monitor Vox on", 0).unwrap();
        let plan = p.plan_recording(1_000, 256).unwrap();
        assert_eq!(
            (plan.start, plan.from, plan.to, plan.stop),
            (1_000, 1_000, -1, -1)
        );
        let how = || ffi::BridgeListening {
            rate: 48_000,
            channels: 1,
            hears: vec![ffi::BridgeHears {
                first: 0,
                channels: 1,
            }],
            date: "2026-12-19".into(),
            time: "21:00:00".into(),
            ..Default::default()
        };
        let feed = |c: &Capture| {
            let sound = [0.1f32; 480];
            let ch = [sound.as_ptr()];
            for i in 0..20i64 {
                let was = ffi::EnginePlace {
                    clock: i * 480,
                    position: 1_000 + i * 480,
                    beats: (1_000 + i * 480) as f64 / 24_000.0,
                    cycle_from: 0,
                    cycle_to: 0,
                };
                // SAFETY: one channel of 480 samples.
                unsafe { c.rt_capture(ch.as_ptr(), 1, 480, was) }
            }
        };
        let c = p.start_capture(&onto.nodes, how()).unwrap();
        assert_eq!(c.nodes(), onto.nodes);
        c.record(plan.from, plan.to);
        feed(&c);
        assert_eq!((c.is_wanted(), c.problem()), (true, String::new()));
        c.stop();
        let said = p.add_capture(c).unwrap();
        assert!(said.contains("Vox"), "{said}");
        let clips = p.clips();
        assert_eq!(clips.len(), 1);
        assert_eq!((clips[0].start, clips[0].length), (1_000, 9_600));
        assert!(root.join("Audio Files").join("Vox take 01.wav").exists());
        assert!(p.undo().unwrap(), "a recording is one undo step");
        assert!(p.clips().is_empty());

        // Listened to, and never punched in: nothing's left of it.
        let c = p.start_capture(&onto.nodes, how()).unwrap();
        feed(&c);
        assert!(!c.is_wanted());
        c.stop();
        assert_eq!(p.add_capture(c).unwrap(), "");
        assert!(p.clips().is_empty() && p.unfinished_recordings().is_empty());
        let c = p.recover_recordings().unwrap();
        assert_eq!(p.add_capture(c).unwrap(), "");
        assert_eq!(p.discard_recordings().unwrap(), 0);

        // Backline went away in the middle of one, and nobody wants it.
        let c = p.start_capture(&onto.nodes, how()).unwrap();
        c.record(plan.from, plan.to);
        feed(&c);
        assert_eq!(
            p.discard_recordings().unwrap(),
            0,
            "not the one that's running"
        );
        drop(c);
        // It's a leftover once its last bytes are on the disk.
        let began = std::time::Instant::now();
        while !p.unfinished_recordings().contains("Vox") {
            assert!(began.elapsed().as_secs() < 20, "nothing is left of it");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(p.discard_recordings().unwrap(), 1);
        assert_eq!(p.unfinished_recordings(), "", "asked about once");
        assert!(root.join("Audio Files").join("Vox take 01.wav").exists());
        // Not in a folder: said.
        assert!(project_new()
            .unwrap()
            .start_capture(&onto.nodes, how())
            .is_err());
    }

    #[test]
    fn import_audio_then_undo_redo() {
        let d = tempfile::tempdir().unwrap();
        let wav = d.path().join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..44_100 {
            w.write_sample(((i % 100) as i16 - 50) * 100).unwrap();
        }
        w.finalize().unwrap();

        let root = d.path().join("I.backline");
        let mut p = project_create_at(root.to_str().unwrap(), "I").unwrap();
        let t = p.add_node("", "audio_track", "Gtr").unwrap();
        let c = p.import_audio(&t, wav.to_str().unwrap(), 480).unwrap();
        assert_eq!((c.node, c.start, c.length), (0, 480, 48_000));
        let playable = p.playable_path(&c.asset).unwrap();
        assert!(playable.contains("Cache"));
        assert!(p.undo().unwrap());
        assert!(p.clips().is_empty());
        assert!(p.redo().unwrap());
        assert_eq!(p.clips().len(), 1);

        let mut m = project_demo().unwrap();
        let id = m.nodes()[1].id.clone();
        assert!(
            m.import_audio(&id, wav.to_str().unwrap(), 0).is_err(),
            "memory projects can't import"
        );
    }

    #[test]
    fn versions_list_and_restore() {
        let mut p = project_demo().unwrap();
        let id = p.nodes()[0].id.clone();
        let v = p.save_version("start", 10).unwrap();
        p.set_fader_db(&id, -12.0).unwrap();
        let vs = p.versions();
        assert_eq!(vs.len(), 1);
        assert_eq!(
            (vs[0].id.as_str(), vs[0].name.as_str(), vs[0].created_ms),
            (v.as_str(), "start", 10)
        );
        let safety = p.restore_version(&v, 20).unwrap();
        assert_eq!(p.nodes()[0].fader_db, 0.0);
        assert_eq!(p.versions().len(), 2);
        assert!(p.versions().iter().any(|x| x.id == safety));
        assert!(p.restore_version("nope", 30).is_err());
    }

    #[test]
    fn memory_projects_refuse_disk_calls() {
        let p = project_new().unwrap();
        assert!(!p.is_on_disk());
        assert!(p.save_to_disk().is_err());
        assert_eq!(p.root_path(), "");
    }
}
