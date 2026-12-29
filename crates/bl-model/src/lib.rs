//! Backline's project model.
//!
//! The whole project lives in one Loro CRDT document (ADR-0002). Tracks and
//! stacks form a movable tree of **scopes**: a summing stack or folder stack can
//! hold tracks and more stacks, to any depth. Audio never goes in the document;
//! clips point at assets by id (see `bl-assets`).
//!
//! Layout of the document:
//! - `scopes` (tree): one node per track or stack; the node's metadata map holds
//!   its properties, and tracks hold a `clips` list of clip maps and their
//!   takes (`takes.rs`).
//! - `versions` (map): version id → { name, frontiers, created_ms, author }.
//! - `song` (map): tempo, sample rate, title, the settings in `song.rs`
//!   (meter, key, metronome, count-in), and the tempo and meter changes
//!   (`changes.rs`), and its sections (`sections.rs`).

use loro::{
    ExportMode, Frontiers, LoroDoc, LoroList, LoroMap, LoroTree, LoroValue, TreeID, TreeParentId,
    ValueOrContainer,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod arrange;
mod automation;
mod bounce;
mod bring;
mod cache;
mod changes;
mod clips;
mod comp;
pub mod compare;
mod crossfade;
pub mod freeze;
mod inserts;
mod instrument;
mod join;
mod layout;
mod midifx;
mod modulators;
mod parts;
mod patches;
mod plugin_state;
pub use freeze::Frozen;
pub use plugin_state::{Slot, STATE_ORIGIN};
mod course;
mod notes;
mod place;
mod recorded;
mod repeat;
mod routing;
mod scale;
mod sections;
mod solo;
mod song;
mod sound;
mod steps;
mod takes;
mod tempo;
mod versions;
pub use arrange::{on_timeline, Arrangement, Block, Landing, OnTimeline};
pub use automation::{
    find_lane, spans_from_bytes, spans_to_bytes, Lane, LanePoint, LaneTarget, LineShape, PointId,
    Written, WrittenSpan, MAX_LANES, MAX_LANE_PLACE, MAX_LANE_POINTS, MAX_STAIRS,
};
pub use bounce::{freezes_as, Bounce, Bounced, PrintJob, Printed};
pub use bring::{Aside, Clips, Kept, Kin, Passage, TakeIds};
pub use changes::TempoEdit;
pub use clips::{db_to_gain, ClipId, Edge, Fade, FadeShape, GainPoint, MAX_GAIN_POINTS};
pub use comp::Swapped;
pub use compare::{compare, Comparison};
pub use course::{courses, Along, Course, Sound};
pub use inserts::{is_state_hash, mix_percent, Insert, Strip, ALL_WET, MAX_INSERTS, MAX_PARAMS};
pub use join::Join;
pub use layout::{crossfades, layout, Crossfade, Layout, Piece, JOIN_CROSSFADE_MS};
pub use midifx::MAX_MIDI_FX;
pub use modulators::{Modulator, MAX_MODULATORS, MAX_MOD_TARGETS};
pub use notes::{
    parse_pitch, pitch_name, Note, NoteId, Notes, MAX_NOTES_PER_CLIP, MAX_TICK, TICKS_PER_QUARTER,
};
pub use parts::{parts, GainTable, Part};
pub use patches::{Patch, Patched, Patches, MAX_PATCHES, MAX_PATCH_FRAMES};
pub use place::{Heard, NoteClock, Place, Shape};
pub use recorded::Recorded;
pub use repeat::{Pass, Repeat, MAX_PASSES};
pub use routing::{can_go, is_bus, Input, Output, Send, MAX_SENDS};
pub use scale::{Scale, ScaleLock};
pub use sections::{Section, SectionEdit, SectionId, SectionSource, MAX_SECTIONS};
pub use solo::silenced;
pub use song::{
    ClickMode, Key, Meter, SongRange, SongSettings, LOUDNESS_TARGET_MAX, LOUDNESS_TARGET_MIN,
    ROLL_MAX_BARS,
};
pub use sound::{write_sound, Without};
pub use takes::{AddedTakes, NewTake, Recordings, Take, TakeId, TakePart, MAX_TAKES};
pub use tempo::{
    grain_quarters, quarters, to_grain, BarBeat, MeterChange, TempoChange, TempoId, TempoMap,
    TempoStep, GRAINS_PER_QUARTER, GRAINS_PER_TICK, MAX_CHANGES, MAX_METER_BAR,
};
pub use versions::{Mark, Moment, Past, Version, Walk};

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("crdt: {0}")]
    Crdt(#[from] loro::LoroError),
    #[error("crdt encode: {0}")]
    Encode(#[from] loro::LoroEncodeError),
    #[error("no such node {0}")]
    NoSuchNode(NodeId),
    #[error("{0} is a {1:?}, which cannot hold other tracks")]
    NotAScope(NodeId, NodeKind),
    #[error("{0} is a {1:?}, which cannot hold clips")]
    NotATrack(NodeId, NodeKind),
    #[error("no such version {0}")]
    NoSuchVersion(String),
    #[error("{0}")]
    Invalid(String),
}

pub mod limits;

pub type Result<T> = std::result::Result<T, ModelError>;

/// Stable id of a track or stack: the CRDT tree node id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NodeId {
    pub peer: u64,
    pub counter: i32,
}

impl std::fmt::Display for NodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}", self.counter, self.peer)
    }
}

impl std::str::FromStr for NodeId {
    type Err = ();
    /// Parses the `counter@peer` form that `Display` writes.
    fn from_str(s: &str) -> std::result::Result<Self, ()> {
        let (c, p) = s.split_once('@').ok_or(())?;
        Ok(NodeId {
            counter: c.parse().map_err(|_| ())?,
            peer: p.parse().map_err(|_| ())?,
        })
    }
}

impl From<TreeID> for NodeId {
    fn from(t: TreeID) -> Self {
        NodeId {
            peer: t.peer,
            counter: t.counter,
        }
    }
}

impl From<NodeId> for TreeID {
    fn from(n: NodeId) -> Self {
        TreeID::new(n.peer, n.counter)
    }
}

/// What a node in the scope tree is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// Children mix into the stack's own strip, which acts as a bus.
    SummingStack,
    /// Grouping only; children keep their own outputs.
    FolderStack,
    AudioTrack,
    InstrumentTrack,
    AuxTrack,
    VcaTrack,
}

impl NodeKind {
    pub fn is_scope(self) -> bool {
        matches!(self, NodeKind::SummingStack | NodeKind::FolderStack)
    }
    pub fn holds_clips(self) -> bool {
        matches!(self, NodeKind::AudioTrack | NodeKind::InstrumentTrack)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::SummingStack => "summing_stack",
            NodeKind::FolderStack => "folder_stack",
            NodeKind::AudioTrack => "audio_track",
            NodeKind::InstrumentTrack => "instrument_track",
            NodeKind::AuxTrack => "aux_track",
            NodeKind::VcaTrack => "vca_track",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "summing_stack" => NodeKind::SummingStack,
            "folder_stack" => NodeKind::FolderStack,
            "audio_track" => NodeKind::AudioTrack,
            "instrument_track" => NodeKind::InstrumentTrack,
            "aux_track" => NodeKind::AuxTrack,
            "vca_track" => NodeKind::VcaTrack,
            _ => return None,
        })
    }
}

/// A clip on the timeline. Positions are in samples at the project rate.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// Stable id (empty when passed to `add_clip`, which assigns one).
    pub id: ClipId,
    /// Asset id from the manifest (`bl-assets`).
    pub asset: String,
    pub start: i64,
    pub length: i64,
    /// Offset into the source file.
    pub offset: i64,
    pub gain_db: f64,
    pub fade_in: Fade,
    pub fade_out: Fade,
    /// The clip gain line (empty = flat at `gain_db`).
    pub gain_points: Vec<GainPoint>,
    /// A MIDI clip's notes, sorted by start (empty for audio clips).
    #[serde(default)]
    pub notes: Notes,
    /// Muted: kept and editable, drawn hollow, not played (§2m).
    #[serde(default)]
    pub muted: bool,
    /// Its colour: 0 follows the track, 1–6 one of the band colours.
    #[serde(default)]
    pub colour: u8,
    /// Where it sits in its track's pile (§2p): placing or moving a clip
    /// puts it on top (one more than the highest there), and where clips
    /// overlap the top one plays. 0 for clips from before this; equal
    /// layers fall back to the later start.
    #[serde(default)]
    pub layer: i64,
    /// Faster, slower, higher or lower than its file (§2g): a loop dropped
    /// in follows the song this way. Positions, lengths and offsets count
    /// the sound as it plays, after the stretch.
    #[serde(default)]
    pub stretch: Stretch,
    /// The stretch of its source that repeats, when it's looped (§2m).
    #[serde(default)]
    pub repeat: Repeat,
    /// Its place in musical time, in a song whose tempo has been changed:
    /// what `start` and `length` were worked out from. `None` in a song
    /// that has only ever had one tempo, where samples say the same thing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// Its fades and gain line there, if it has any: what `fade_in`,
    /// `fade_out` and `gain_points` were worked out from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Arc<Shape>>,
    /// The tempo an audio clip's recording was made at, in a song whose
    /// tempo has been changed: its sound is stretched from that to the
    /// song's, on top of `stretch`. `None` plays at `stretch` alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<Recorded>,
    /// It keeps its own time: it stays at its seconds when the tempo
    /// changes, and its notes go at this tempo. `None` follows the song.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_time: Option<f64>,
    /// The take it's a copy of a part of, if it is (ADR-0013). Changes
    /// nothing about how it plays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_take: Option<TakeId>,
    /// Short stretches of its recording it plays from files of their own:
    /// clicks drawn out (M6 piece 16).
    #[serde(default, skip_serializing_if = "Patches::is_empty")]
    pub patches: Patches,
}

/// As derived, with the stretch and the loop only when there is one, and
/// without its musical place (its samples follow from it) or the take it's
/// from: a freeze's
/// fingerprint is made from this text, so a track frozen before clips could
/// be stretched must still read the same.
impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("Clip");
        s.field("id", &self.id)
            .field("asset", &self.asset)
            .field("start", &self.start)
            .field("length", &self.length)
            .field("offset", &self.offset)
            .field("gain_db", &self.gain_db)
            .field("fade_in", &self.fade_in)
            .field("fade_out", &self.fade_out)
            .field("gain_points", &self.gain_points)
            .field("notes", &self.notes)
            .field("muted", &self.muted)
            .field("colour", &self.colour)
            .field("layer", &self.layer);
        if !self.stretch.is_none() {
            s.field("stretch", &self.stretch);
        }
        if self.is_looped() {
            s.field("repeat", &self.repeat);
        }
        if let Some(r) = &self.recorded {
            s.field("recorded", r);
        }
        if let Some(bpm) = self.own_time {
            s.field("own_time", &bpm);
        }
        if !self.patches.is_empty() {
            s.field("patches", &self.patches.all());
        }
        s.finish()
    }
}

/// How a clip plays its file: `speed` 1 is as recorded, 2 twice as fast at
/// the same pitch; `transpose` moves the pitch at the same speed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stretch {
    pub speed: f64,
    /// Semitones.
    pub transpose: i8,
}

impl Stretch {
    pub const NONE: Stretch = Stretch {
        speed: 1.0,
        transpose: 0,
    };

    /// Kept inside what Backline plays; nonsense becomes "as recorded".
    pub fn new(speed: f64, transpose: i8) -> Stretch {
        Stretch {
            speed: limits::clip_speed(speed),
            transpose: limits::clip_transpose(f64::from(transpose)),
        }
    }

    pub fn is_none(&self) -> bool {
        *self == Stretch::NONE
    }

    /// How many samples `frames` samples of the file last as played.
    pub fn frames(&self, frames: u64) -> u64 {
        (frames as f64 / limits::clip_speed(self.speed)).round() as u64
    }
}

impl Default for Stretch {
    fn default() -> Self {
        Stretch::NONE
    }
}

impl std::fmt::Display for Stretch {
    /// "+2 st · 104 %", without a part that changes nothing.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let percent = (self.speed * 100.0).round();
        match (self.transpose, percent == 100.0) {
            (0, true) => write!(f, "as recorded"),
            (0, false) => write!(f, "{percent} %"),
            (t, true) => write!(f, "{t:+} st"),
            (t, false) => write!(f, "{t:+} st · {percent} %"),
        }
    }
}

/// The band colours a clip can take (1–6), by name.
pub const CLIP_COLOURS: [&str; 6] = ["amber", "blue", "yellow", "green", "violet", "red"];

/// A plain, read-only copy of a node and everything under it.
/// This is what the engine binding and the UI read; it never touches the CRDT.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeSnapshot {
    pub id: NodeId,
    pub kind: NodeKind,
    pub name: String,
    pub fader_db: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    /// Summed to mono after its inserts (stereo when false).
    pub mono: bool,
    /// On (the default) or off: an off track keeps everything in the song
    /// but the engine builds nothing for it (§2m). Its own switch; a
    /// stack that's off turns off its whole scope (see [`NodeSnapshot::on`]).
    #[serde(default = "yes")]
    pub active: bool,
    /// Its meter reads before the fader (true) or after it (the default).
    /// A way of looking, not a change to the sound: not an undo step.
    #[serde(default)]
    pub meter_pre: bool,
    /// Not shown in the window, nor is anything in it. It sounds the same.
    #[serde(default)]
    pub hidden: bool,
    /// Armed to record (tracks only).
    pub armed: bool,
    /// Heard while it records (the default). A stack's switch is for every
    /// track in it: see [`ProjectSnapshot::monitored`].
    #[serde(default = "yes")]
    pub monitor: bool,
    /// Where it listens (tracks), where it goes, and its sends.
    pub input: Input,
    pub output: Output,
    pub sends: Vec<Send>,
    /// Plugins before the fader, in order.
    #[serde(default)]
    pub inserts: Vec<Insert>,
    /// An instrument track's instrument (its slot before the inserts).
    #[serde(default)]
    pub instrument: Option<Insert>,
    /// An instrument track's MIDI FX, in order, before its instrument.
    #[serde(default)]
    pub midi_fx: Vec<Insert>,
    /// Shared, not copied: a track's clips are the same list in every
    /// snapshot until one of them changes.
    pub clips: Arc<[Clip]>,
    /// Its takes, oldest first: what was recorded or set aside, beside the
    /// playlist (`clips`, what plays). Shared the same way.
    #[serde(default)]
    pub takes: Arc<[Take]>,
    /// Its automation lanes, one for each setting that has one. Shared the
    /// same way.
    #[serde(default)]
    pub lanes: Arc<[Lane]>,
    pub children: Vec<NodeSnapshot>,
    /// Its freeze, if it has one (fresh or out of date; see [`freeze`]).
    #[serde(default)]
    pub frozen: Option<Frozen>,
    /// The track it was brought over from, in another Alternate or Version
    /// ([`Kin`]). Says nothing about how it sounds or looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<NodeId>,
}

fn yes() -> bool {
    true
}

impl NodeSnapshot {
    /// Whether the engine builds this node: its own switch and every
    /// stack above it on. `parents_on` is that of its parent.
    pub fn on(&self, parents_on: bool) -> bool {
        parents_on && self.active
    }

    /// Its clips, those of its takes too: every file it needs kept.
    pub fn every_clip(&self) -> impl Iterator<Item = &Clip> {
        let takes = self.takes.iter().flat_map(|t| t.clips.iter());
        self.clips.iter().chain(takes)
    }
}

/// The project at one point in time, as plain data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSnapshot {
    pub title: String,
    pub sample_rate: u32,
    /// Its tempo and meter, from start to end: what turns beats into
    /// samples. Shared: the same map until a tempo or meter changes.
    pub tempo: Arc<TempoMap>,
    pub settings: SongSettings,
    /// The master's automation lanes.
    #[serde(default)]
    pub master_lanes: Arc<[Lane]>,
    /// The master's inserts, in order.
    #[serde(default)]
    pub master_inserts: Arc<[Insert]>,
    /// Its sections, in order; they never overlap.
    #[serde(default)]
    pub sections: Arc<[Section]>,
    pub roots: Vec<NodeSnapshot>,
}

impl ProjectSnapshot {
    /// Depth-first walk: (depth, node).
    /// The node with this id, anywhere in the tree.
    pub fn find(&self, id: NodeId) -> Option<&NodeSnapshot> {
        self.walk().into_iter().map(|(_, n)| n).find(|n| n.id == id)
    }

    pub fn walk(&self) -> Vec<(usize, &NodeSnapshot)> {
        fn go<'a>(n: &'a NodeSnapshot, d: usize, out: &mut Vec<(usize, &'a NodeSnapshot)>) {
            out.push((d, n));
            for c in &n.children {
                go(c, d + 1, out);
            }
        }
        let mut out = Vec::new();
        for r in &self.roots {
            go(r, 0, &mut out);
        }
        out
    }

    /// Hold what's the same as in `other` once: a song as it was, looked at
    /// beside the one it became, then costs only what changed.
    pub fn share_with(&mut self, other: &ProjectSnapshot) {
        fn one<T: ?Sized + PartialEq>(own: &mut Arc<T>, there: &Arc<T>) {
            if !Arc::ptr_eq(own, there) && **own == **there {
                *own = there.clone();
            }
        }
        fn go(n: &mut NodeSnapshot, there: &std::collections::HashMap<NodeId, &NodeSnapshot>) {
            if let Some(o) = there.get(&n.id) {
                one(&mut n.clips, &o.clips);
                one(&mut n.takes, &o.takes);
                one(&mut n.lanes, &o.lanes);
            }
            n.children.iter_mut().for_each(|c| go(c, there));
        }
        let there = other.walk().into_iter().map(|(_, n)| (n.id, n)).collect();
        one(&mut self.tempo, &other.tempo);
        one(&mut self.sections, &other.sections);
        one(&mut self.master_lanes, &other.master_lanes);
        one(&mut self.master_inserts, &other.master_inserts);
        self.roots.iter_mut().for_each(|n| go(n, &there));
    }

    /// Whether each of these is heard while it records: its own switch and
    /// that of every stack it's in are on. One that's gone isn't.
    pub fn monitored(&self, ids: &[NodeId]) -> Vec<bool> {
        fn go(n: &NodeSnapshot, above: bool, ids: &[NodeId], out: &mut [bool]) {
            let on = above && n.monitor;
            for (id, heard) in ids.iter().zip(out.iter_mut()) {
                *heard |= on && *id == n.id;
            }
            n.children.iter().for_each(|c| go(c, on, ids, out));
        }
        let mut out = vec![false; ids.len()];
        self.roots.iter().for_each(|r| go(r, true, ids, &mut out));
        out
    }
}

/// A Backline project document.
pub struct Project {
    doc: LoroDoc,
    undo: steps::Steps,
    cache: cache::SnapshotCache,
}

impl Project {
    /// A new empty project. `peer` must be unique per user session; pass `None`
    /// for a random one.
    pub fn new(peer: Option<u64>) -> Result<Self> {
        let doc = LoroDoc::new();
        if let Some(p) = peer {
            doc.set_peer_id(p)?;
        }
        doc.get_tree("scopes").enable_fractional_index(0);
        let song = doc.get_map("song");
        song.insert("title", "Untitled")?;
        song.insert("sample_rate", 48_000i64)?;
        song.insert("tempo_bpm", 120.0)?;
        doc.commit();
        Ok(Self::wrap(doc))
    }

    fn wrap(doc: LoroDoc) -> Self {
        let undo = steps::Steps::new(&doc);
        let cache = cache::SnapshotCache::new(&doc);
        Project { doc, undo, cache }
    }

    /// Everything up to now is how the song starts: Undo stops here.
    pub fn forget_undo(&mut self) {
        self.doc.commit();
        self.undo = steps::Steps::new(&self.doc);
    }

    /// Load from bytes saved by [`Project::save`].
    pub fn load(bytes: &[u8], peer: Option<u64>) -> Result<Self> {
        let doc = LoroDoc::from_snapshot(bytes)?;
        if let Some(p) = peer {
            doc.set_peer_id(p)?;
        }
        Ok(Self::wrap(doc))
    }

    /// Full snapshot with history (needed for Versions).
    pub fn save(&self) -> Result<Vec<u8>> {
        self.doc.commit();
        Ok(self.doc.export(ExportMode::Snapshot)?)
    }

    /// Updates since `since` (empty = everything), for sync and merging alternates.
    pub fn export_updates(&self) -> Result<Vec<u8>> {
        self.doc.commit();
        Ok(self.doc.export(ExportMode::all_updates())?)
    }

    /// Merge updates from another peer or alternate. CRDT merges never conflict.
    pub fn import(&mut self, bytes: &[u8]) -> Result<()> {
        self.doc.import(bytes)?;
        Ok(())
    }

    pub fn peer_id(&self) -> u64 {
        self.doc.peer_id()
    }

    fn tree(&self) -> LoroTree {
        self.doc.get_tree("scopes")
    }

    pub(crate) fn meta(&self, id: NodeId) -> Result<LoroMap> {
        let tree = self.tree();
        let tid: TreeID = id.into();
        if !tree.contains(tid) || tree.is_node_deleted(&tid).unwrap_or(true) {
            return Err(ModelError::NoSuchNode(id));
        }
        Ok(tree.get_meta(tid)?)
    }

    pub fn kind(&self, id: NodeId) -> Result<NodeKind> {
        let m = self.meta(id)?;
        get_str(&m, "kind")
            .and_then(|s| NodeKind::parse(&s))
            .ok_or(ModelError::NoSuchNode(id))
    }

    /// How deep a node sits (top level = 0). Iterative, so a damaged tree
    /// can't overflow the stack; stops counting past MAX_DEPTH.
    fn depth_of(&self, id: NodeId) -> usize {
        let tree = self.tree();
        let mut depth = 0;
        let mut at: TreeID = id.into();
        while let Some(TreeParentId::Node(p)) = tree.parent(at) {
            depth += 1;
            if depth > limits::MAX_DEPTH {
                break;
            }
            at = p;
        }
        depth
    }

    /// Levels in a node's subtree (a leaf = 1). Iterative and capped.
    fn height_of(&self, id: NodeId) -> usize {
        let tree = self.tree();
        let mut level: Vec<TreeID> = vec![id.into()];
        let mut height = 0;
        while !level.is_empty() && height <= limits::MAX_DEPTH {
            height += 1;
            level = level
                .iter()
                .flat_map(|n| tree.children(TreeParentId::Node(*n)).unwrap_or_default())
                .collect();
        }
        height
    }

    fn parent_ref(&self, parent: Option<NodeId>) -> Result<TreeParentId> {
        match parent {
            None => Ok(TreeParentId::Root),
            Some(p) => {
                let k = self.kind(p)?;
                if !k.is_scope() {
                    return Err(ModelError::NotAScope(p, k));
                }
                Ok(TreeParentId::Node(p.into()))
            }
        }
    }

    /// Add a track or stack under `parent` (`None` = top level), at the end.
    pub fn add_node(
        &mut self,
        parent: Option<NodeId>,
        kind: NodeKind,
        name: &str,
    ) -> Result<NodeId> {
        if let Some(parent) = parent {
            if self.depth_of(parent) + 1 >= limits::MAX_DEPTH {
                return Err(ModelError::Invalid(format!(
                    "stacks can be nested at most {} deep",
                    limits::MAX_DEPTH
                )));
            }
        }
        let p = self.parent_ref(parent)?;
        let tree = self.tree();
        if tree.get_nodes(false).len() >= limits::MAX_NODES {
            return Err(ModelError::Invalid(format!(
                "a song holds at most {} tracks and stacks",
                limits::MAX_NODES
            )));
        }
        let id = tree.create(p)?;
        let m = tree.get_meta(id)?;
        m.insert("kind", kind.as_str())?;
        m.insert("name", limits::name(name).as_str())?;
        m.insert("fader_db", 0.0)?;
        m.insert("pan", 0.0)?;
        m.insert("mute", false)?;
        m.insert("solo", false)?;
        if kind.holds_clips() {
            m.insert_container("clips", LoroList::new())?;
        }
        self.doc.commit();
        Ok(id.into())
    }

    /// Move a node into another scope (or the top level) at `index`
    /// (`None` = end). Concurrent moves can never create a cycle.
    pub fn move_node(
        &mut self,
        id: NodeId,
        parent: Option<NodeId>,
        index: Option<usize>,
    ) -> Result<()> {
        self.meta(id)?;
        let below = parent.map_or(0, |p| self.depth_of(p) + 1);
        if below + self.height_of(id) > limits::MAX_DEPTH {
            return Err(ModelError::Invalid(format!(
                "that would nest stacks more than {} deep",
                limits::MAX_DEPTH
            )));
        }
        let p = self.parent_ref(parent)?;
        if let Some(into) = parent.filter(|p| *p != id) {
            if routing::move_loops(&self.snapshot(), id, into) {
                return Err(ModelError::Invalid(
                    "that would feed the bus back into itself: what it would sit in sends to it"
                        .into(),
                ));
            }
        }
        let tree = self.tree();
        match index {
            Some(i) => tree.mov_to(id.into(), p, i)?,
            None => tree.mov(id.into(), p)?,
        }
        self.doc.commit();
        Ok(())
    }

    pub fn delete_node(&mut self, id: NodeId) -> Result<()> {
        self.meta(id)?;
        self.tree().delete(id.into())?;
        self.doc.commit();
        Ok(())
    }

    pub fn rename(&mut self, id: NodeId, name: &str) -> Result<()> {
        self.meta(id)?.insert("name", limits::name(name).as_str())?;
        self.doc.commit();
        Ok(())
    }

    pub fn set_fader_db(&mut self, id: NodeId, db: f64) -> Result<()> {
        if !db.is_finite() {
            return Err(ModelError::Invalid(format!(
                "fader level {db} is not a number"
            )));
        }
        self.meta(id)?.insert("fader_db", limits::fader_db(db))?;
        self.doc.commit();
        Ok(())
    }

    pub fn set_pan(&mut self, id: NodeId, pan: f64) -> Result<()> {
        if !pan.is_finite() {
            return Err(ModelError::Invalid(format!("pan {pan} is not a number")));
        }
        self.meta(id)?.insert("pan", limits::pan(pan))?;
        self.doc.commit();
        Ok(())
    }

    pub fn set_mute(&mut self, id: NodeId, on: bool) -> Result<()> {
        self.meta(id)?.insert("mute", on)?;
        self.doc.commit();
        Ok(())
    }

    /// Sum a track or stack to mono (or back to stereo).
    pub fn set_mono(&mut self, id: NodeId, on: bool) -> Result<()> {
        self.meta(id)?.insert("mono", on)?;
        self.doc.commit();
        Ok(())
    }

    pub fn set_solo(&mut self, id: NodeId, on: bool) -> Result<()> {
        self.meta(id)?.insert("solo", on)?;
        self.doc.commit();
        Ok(())
    }

    /// Turn a track or stack on or off (§2m). One undo step.
    pub fn set_active(&mut self, id: NodeId, on: bool) -> Result<()> {
        let m = self.meta(id)?;
        if on {
            if m.get("off").is_some() {
                m.delete("off")?;
            }
        } else {
            m.insert("off", true)?;
        }
        self.doc.commit();
        Ok(())
    }

    /// Where a track's or stack's meter reads: before the fader or after
    /// it. Changes no sound, so undo passes over it.
    pub fn set_meter_pre(&mut self, id: NodeId, pre: bool) -> Result<()> {
        let m = self.meta(id)?;
        if pre {
            m.insert("meter_pre", true)?;
        } else if m.get("meter_pre").is_some() {
            m.delete("meter_pre")?;
        }
        self.next_edit_is_setup();
        self.doc.commit();
        Ok(())
    }

    /// Arm a track to record. Stacks can't be armed.
    pub fn set_armed(&mut self, id: NodeId, on: bool) -> Result<()> {
        let k = self.kind(id)?;
        if !k.holds_clips() {
            return Err(ModelError::NotATrack(id, k));
        }
        self.meta(id)?.insert("armed", on)?;
        self.doc.commit();
        Ok(())
    }

    /// Whether an audio track is heard while it records, or for a stack
    /// whether any track in it is. The recording is the same either way.
    pub fn set_monitor(&mut self, id: NodeId, on: bool) -> Result<()> {
        let k = self.kind(id)?;
        if k != NodeKind::AudioTrack && !k.is_scope() {
            return Err(ModelError::Invalid(
                "only audio tracks and stacks have a monitor switch".into(),
            ));
        }
        let m = self.meta(id)?;
        if !on {
            m.insert("monitor_off", true)?;
        } else if m.get("monitor_off").is_some() {
            m.delete("monitor_off")?;
        }
        self.doc.commit();
        Ok(())
    }

    pub fn set_title(&mut self, title: &str) -> Result<()> {
        self.doc
            .get_map("song")
            .insert("title", limits::name(title).as_str())?;
        self.doc.commit();
        Ok(())
    }

    /// Undo this user's last change (never other collaborators').
    pub fn undo(&mut self) -> Result<bool> {
        self.undo.undo(&self.doc)
    }

    pub fn redo(&mut self) -> Result<bool> {
        self.undo.redo(&self.doc)
    }

    /// Run several edits as one undo step (a shuffle edit moves many clips).
    /// If any of them fails, the ones already made are taken back and the
    /// song is as it was.
    pub fn together<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let before = self.undo.count();
        if self.undo.group_start().is_err() {
            // Already inside one (a command made of other grouped edits):
            // the outer group is the undo step and takes back a failure.
            return f(self);
        }
        let out = f(self);
        self.doc.commit();
        self.undo.group_end();
        if out.is_err() {
            self.undo.take_back(before)?;
        }
        out
    }

    /// The current state as plain data.
    pub fn snapshot(&self) -> ProjectSnapshot {
        // Commit first: Loro reports changes on commit, and the cache relies on that.
        self.doc.commit();
        if let Some(same) = self.cache.unchanged() {
            return same;
        }
        self.cache.refresh();
        let snapshot = snapshot_with(&self.doc, &self.cache);
        self.cache.forget_unused();
        self.cache.keep(&snapshot);
        snapshot
    }

    /// The song's tempo map and what its clips are placed with. As of the
    /// last commit: it doesn't commit itself, since an edit asks partway
    /// through, and that would make two undo steps of it.
    pub(crate) fn song_time(&self) -> changes::SongTime {
        self.cache.song_time(&self.doc)
    }

    pub(crate) fn doc(&self) -> &LoroDoc {
        &self.doc
    }
}

fn snapshot_of(doc: &LoroDoc) -> ProjectSnapshot {
    snapshot_with(doc, &Fresh)
}

/// Where a snapshot gets a node's parts: read fresh, or from the cache.
trait NodeSource {
    /// Everything about a node but its clips and children, which are left
    /// empty. `None` if it's damaged beyond reading.
    fn strip(&self, id: TreeID, meta: &LoroMap) -> Option<NodeSnapshot>;
    fn clips(&self, list: &LoroList, time: &changes::SongTime) -> Arc<[Clip]>;
    fn takes(&self, meta: &LoroMap, time: &changes::SongTime) -> Arc<[Take]>;
    /// The automation lanes in a node's map, or the song's.
    fn lanes(&self, strip: &LoroMap) -> Arc<[Lane]>;
    fn time(&self, doc: &LoroDoc) -> changes::SongTime;
    fn sections(&self, song: &LoroMap) -> Arc<[Section]>;
}

/// Reads everything from the document.
struct Fresh;

impl NodeSource for Fresh {
    fn strip(&self, id: TreeID, meta: &LoroMap) -> Option<NodeSnapshot> {
        read_strip(id, meta)
    }

    fn clips(&self, list: &LoroList, time: &changes::SongTime) -> Arc<[Clip]> {
        clips::read_clips(list, time).into()
    }

    fn takes(&self, meta: &LoroMap, time: &changes::SongTime) -> Arc<[Take]> {
        let maps = takes::take_maps(meta).into_iter();
        let read = maps.filter_map(|(id, m)| takes::read_take(id, &m, time));
        takes::in_order(read.collect()).into()
    }

    fn lanes(&self, strip: &LoroMap) -> Arc<[Lane]> {
        let maps = automation::lane_maps(strip);
        automation::settle(maps.iter().filter_map(automation::read_lane).collect()).into()
    }

    fn time(&self, doc: &LoroDoc) -> changes::SongTime {
        changes::read_time(&doc.get_map("song"))
    }

    fn sections(&self, song: &LoroMap) -> Arc<[Section]> {
        sections::read_sections(song).into()
    }
}

fn snapshot_with(doc: &LoroDoc, from: &impl NodeSource) -> ProjectSnapshot {
    let song = doc.get_map("song");
    let tree = doc.get_tree("scopes");
    let time = from.time(doc);
    let roots = tree
        .children(TreeParentId::Root)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| node_snapshot(&tree, id, 0, from, &time))
        .collect();
    ProjectSnapshot {
        title: limits::name(&get_str(&song, "title").unwrap_or_default()),
        sample_rate: time.map.rate(),
        tempo: time.map,
        settings: song::read(&song),
        master_lanes: from.lanes(&song),
        master_inserts: inserts::read_inserts_at(&song, inserts::MASTER_KEY).into(),
        sections: from.sections(&song),
        roots,
    }
}

// Values are clamped and nesting is capped as they're read, so whatever is in
// the file (a damaged or hostile project) the app only ever sees sane data and
// the recursion here and in every consumer stays bounded.
fn node_snapshot(
    tree: &LoroTree,
    id: TreeID,
    depth: usize,
    from: &impl NodeSource,
    time: &changes::SongTime,
) -> Option<NodeSnapshot> {
    if depth >= limits::MAX_DEPTH {
        return None;
    }
    let m = tree.get_meta(id).ok()?;
    let mut node = from.strip(id, &m)?;
    node.lanes = from.lanes(&m);
    if let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get("clips") {
        node.clips = from.clips(&l, time);
        node.takes = from.takes(&m, time);
    }
    // An audio clip without a file can't play; a damaged song may hold one.
    if node.kind == NodeKind::AudioTrack && node.clips.iter().any(|c| c.asset.is_empty()) {
        let playable = |c: &&Clip| !c.asset.is_empty();
        node.clips = node.clips.iter().filter(playable).cloned().collect();
    }
    node.children = tree
        .children(TreeParentId::Node(id))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| node_snapshot(tree, c, depth + 1, from, time))
        .collect();
    Some(node)
}

/// A node's own fields. Read only `m` and what's inside it: the cache keeps
/// the result until something in there changes.
fn read_strip(id: TreeID, m: &LoroMap) -> Option<NodeSnapshot> {
    let kind = get_str(m, "kind").and_then(|s| NodeKind::parse(&s))?;
    Some(NodeSnapshot {
        id: id.into(),
        kind,
        name: limits::name(&get_str(m, "name").unwrap_or_default()),
        fader_db: limits::fader_db(get_f64(m, "fader_db").unwrap_or(0.0)),
        pan: limits::pan(get_f64(m, "pan").unwrap_or(0.0)),
        mute: get_bool(m, "mute").unwrap_or(false),
        solo: get_bool(m, "solo").unwrap_or(false),
        mono: get_bool(m, "mono").unwrap_or(false),
        active: !get_bool(m, "off").unwrap_or(false),
        meter_pre: get_bool(m, "meter_pre").unwrap_or(false),
        hidden: get_bool(m, "hidden").unwrap_or(false),
        armed: kind.holds_clips() && get_bool(m, "armed").unwrap_or(false),
        monitor: !get_bool(m, "monitor_off").unwrap_or(false),
        input: routing::read_input(m, kind),
        output: routing::read_output(m),
        sends: routing::read_sends(m),
        inserts: inserts::read_inserts(m),
        instrument: (kind == NodeKind::InstrumentTrack)
            .then(|| instrument::read_instrument(m))
            .flatten(),
        midi_fx: if kind == NodeKind::InstrumentTrack {
            midifx::read_midi_fx(m)
        } else {
            Vec::new()
        },
        clips: Arc::default(),
        takes: Arc::default(),
        lanes: Arc::default(),
        children: Vec::new(),
        frozen: freeze::read_frozen(m),
        origin: get_str(m, bring::ORIGIN).and_then(|s| s.parse().ok()),
    })
}

fn value(m: &LoroMap, k: &str) -> Option<LoroValue> {
    match m.get(k)? {
        ValueOrContainer::Value(v) => Some(v),
        _ => None,
    }
}

fn get_str(m: &LoroMap, k: &str) -> Option<String> {
    match value(m, k)? {
        LoroValue::String(s) => Some(s.to_string()),
        _ => None,
    }
}

fn get_f64(m: &LoroMap, k: &str) -> Option<f64> {
    match value(m, k)? {
        LoroValue::Double(x) => Some(x),
        LoroValue::I64(x) => Some(x as f64),
        _ => None,
    }
}

fn get_bool(m: &LoroMap, k: &str) -> Option<bool> {
    match value(m, k)? {
        LoroValue::Bool(b) => Some(b),
        _ => None,
    }
}

/// Build the demo project used by tests and the empty app: a drum summing
/// stack holding a nested cymbals stack, a guitar folder stack, and a vocal.
pub fn demo_project(peer: Option<u64>) -> Result<Project> {
    let mut p = Project::new(peer)?;
    p.set_title("Demo Song")?;
    let drums = p.add_node(None, NodeKind::SummingStack, "Drums")?;
    let kick = p.add_node(Some(drums), NodeKind::AudioTrack, "Kick In")?;
    p.add_node(Some(drums), NodeKind::AudioTrack, "Snare Top")?;
    let cym = p.add_node(Some(drums), NodeKind::SummingStack, "Cymbals")?;
    p.add_node(Some(cym), NodeKind::AudioTrack, "Hi-Hat")?;
    p.add_node(Some(cym), NodeKind::AudioTrack, "Overheads")?;
    let gtr = p.add_node(None, NodeKind::FolderStack, "Guitars")?;
    p.add_node(Some(gtr), NodeKind::AudioTrack, "Gtr L")?;
    p.add_node(Some(gtr), NodeKind::AudioTrack, "Gtr R")?;
    let bass = p.add_node(None, NodeKind::InstrumentTrack, "Bass Synth")?;
    // As a new instrument track would: the stock synth at its defaults.
    p.set_instrument(bass, Some(&Insert::new("synth", Vec::new())))?;
    let vox = p.add_node(None, NodeKind::AudioTrack, "Vox Lead")?;
    p.add_clip(
        kick,
        &Clip {
            asset: "demo-kick".into(),
            start: 0,
            length: 96_000,
            offset: 0,
            gain_db: 0.0,
            ..Default::default()
        },
    )?;
    p.add_clip(
        vox,
        &Clip {
            asset: "demo-vox".into(),
            start: 192_000,
            length: 384_000,
            offset: 0,
            gain_db: -2.0,
            ..Default::default()
        },
    )?;
    Ok(p)
}

// Keep Frontiers in the public surface tidy for `versions`.
pub(crate) fn frontiers_decode(b: &[u8]) -> Result<Frontiers> {
    Ok(Frontiers::decode(b)?)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod clip_text {
    use super::*;

    #[test]
    fn a_clip_reads_as_before_unless_it_is_stretched() {
        let c = Clip {
            asset: "a".into(),
            length: 10,
            ..Default::default()
        };
        assert!(format!("{c:?}").ends_with("layer: 0 }"));
        let c = Clip {
            stretch: Stretch::new(1.5, 2),
            ..c
        };
        assert!(format!("{c:?}").contains("stretch: Stretch { speed: 1.5, transpose: 2 }"));
    }
}
