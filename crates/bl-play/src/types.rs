//! The words for what is played: plain data, the same for every engine.
//! Rows are numbered as [`crate::flatten`] lists them, depth first; -1 is
//! none, or (where a step names a row) the master.

use bl_model::{ClickMode, FadeShape, Key, NodeId, NodeKind};

/// One track or stack. `parent` is the row it sits in.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineNode {
    pub id: NodeId,
    pub kind: NodeKind,
    pub name: String,
    pub depth: u32,
    pub parent: i32,
    pub fader_db: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    /// Silent for another's sake: something else is soloed
    /// (`bl_model::silenced`), or the folder it's in is muted.
    pub silenced: bool,
    pub armed: bool,
    /// Summed to mono after its inserts.
    pub mono: bool,
    /// Its meter reads before the fader.
    pub meter_pre: bool,
    /// On: off nodes (or ones in a stack that's off) get nothing built, and
    /// their clips aren't listed (§2m).
    pub active: bool,
    /// The row of the bus it outputs to, or -1 for Main.
    pub output: i32,
    pub sends: Vec<EngineSend>,
    /// Plugins before the fader, in order.
    pub inserts: Vec<EnginePlugin>,
    /// An instrument track's instrument: none or one.
    pub instrument: Vec<EnginePlugin>,
    /// An instrument track's MIDI FX, in order, before its instrument.
    pub midi_fx: Vec<EnginePlugin>,
}

/// Who runs a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunBy {
    Backline,
    /// The desktop's engine has it built in.
    Engine,
    /// It's installed on this computer, or not.
    Installed,
    /// Nobody knows it.
    Nobody,
}

/// A plugin as it plays: an insert, an instrument or a MIDI FX.
#[derive(Debug, Clone, PartialEq)]
pub struct EnginePlugin {
    pub kind: String,
    pub bypass: bool,
    /// Its settings in catalogue order, within their ranges; none for one
    /// that keeps them itself.
    pub values: Vec<f32>,
    pub run_by: RunBy,
    pub gain_match: bool,
    pub delta: bool,
    /// How much of it is heard, 0 to 100.
    pub mix: f32,
    /// The settings an installed one keeps, by their name; "" for none.
    pub state: String,
    /// The track whose sound keys it.
    pub sidechain: Option<NodeId>,
    /// Its own id, "" in songs from before there were any.
    pub uid: String,
    pub modulators: Vec<EngineModulator>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EngineModulator {
    pub kind: String,
    pub values: Vec<f32>,
    /// The settings it moves, by number, and how far each.
    pub targets: Vec<u32>,
    pub depths: Vec<f32>,
}

/// A send to the row `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineSend {
    pub to: i32,
    pub level_db: f64,
    pub pre: bool,
    pub on: bool,
}

/// What is the whole song's.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineSettings {
    pub key: Option<Key>,
    pub click: ClickMode,
    pub click_level_db: f64,
    pub count_in_bars: u32,
    pub master_mono: bool,
    pub master_fader_db: f64,
    pub master_inserts: Vec<EnginePlugin>,
    /// In song samples; the same when it doesn't cycle.
    pub cycle_from: i64,
    pub cycle_to: i64,
}

/// A stretch of one sound, or a MIDI clip, in song samples.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineClip {
    /// What it reads: a recording, or a copy of one (`copies.rs`); "" for a
    /// MIDI clip.
    pub asset: String,
    pub start: i64,
    pub length: i64,
    /// Where in its sound it starts; in the loop, when it has one.
    pub offset: i64,
    /// It goes round this much of its sound; 0 long: it plays once.
    pub loop_start: i64,
    pub loop_length: i64,
    pub gain_db: f64,
    pub fade_in: i64,
    pub fade_in_shape: FadeShape,
    pub fade_out: i64,
    pub fade_out_shape: FadeShape,
    /// The part of the shape it fades with: all of it is 0 to 1.
    pub fade_in_part: [f64; 2],
    pub fade_out_part: [f64; 2],
    pub notes: Vec<EngineNote>,
    /// Its gain line: a gain every `gain_line_step` samples from
    /// `gain_line_origin` on, straight in between. Empty: none.
    pub gain_line: Vec<f32>,
    pub gain_line_step: i64,
    pub gain_line_origin: i64,
}

/// A note in a MIDI clip, in beats from the clip's content origin (its
/// start less its offset).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineNote {
    pub pitch: u8,
    pub velocity: u8,
    pub start_beats: f64,
    pub length_beats: f64,
}

/// The song's tempo from a beat on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoStep {
    pub beat: f64,
    pub bpm: f64,
    /// Said again only to keep the number whole until here.
    pub hold: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterStep {
    pub beat: f64,
    pub beats: u32,
    pub unit: u32,
}

/// A lane as straight lines, for an engine that knows no other: the
/// parameter by name, or by number (`index`, or -1); times in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct LaneLine {
    pub param: String,
    pub index: i32,
    pub times: Vec<f64>,
    pub values: Vec<f32>,
}

/// What a step does. Those about the whole song come with the master's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipChange {
    /// The old clip it goes on as, or -1 for a new one.
    pub from: i32,
    /// Nothing about it changed.
    pub same: bool,
    /// Where it sits, what it loops or its fades changed.
    pub placed: bool,
    /// Its gain line changed.
    pub line: bool,
    /// It plays another file from now on: the same clip goes on in it.
    pub file: bool,
    /// Its notes: at `notes_at`, `notes_out` old ones go and `notes_in`
    /// of the new clip's come.
    pub notes_at: u32,
    pub notes_out: u32,
    pub notes_in: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub what: StepKind,
    pub row: i32,
    pub slot: i32,
    pub other: i32,
    pub after: i32,
    /// Chain: the old slot each insert and send goes on from, or -1.
    pub keep: Vec<i32>,
    pub keep_sends: Vec<i32>,
    pub keep_instrument: bool,
    pub keep_midi_fx: bool,
    /// Insert, Instrument: its automation changed too.
    pub lanes: bool,
    /// Clips: one for each of the row's new clips.
    pub clips: Vec<ClipChange>,
}

/// The steps from one song to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Take everything away first; the steps start from nothing.
    pub full: bool,
    /// Why it's a full rebuild.
    pub why: String,
    /// The old row each new row goes on as, or -1.
    pub from: Vec<i32>,
    pub steps: Vec<Step>,
}
