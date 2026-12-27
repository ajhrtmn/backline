//! What an edit changes in the engine (ADR-0010). [`EngineSong`] is the song
//! as the engine plays it; [`plan`] compares the one the engine has with the
//! one it should have and lists the steps between them; C++
//! (engine/src/EditBinder) only carries the steps out. Nothing here touches
//! an engine, so all of it is tested without one.
//!
//! Every comparison takes its struct apart field by field: a new field in the
//! bridge doesn't compile until someone has decided what it changes.

use super::dress::{self, dress, hand_over, offset_in_sound};
use super::ffi::{
    BridgeClip, BridgeClipChange, BridgeInsert, BridgeMeter, BridgeModulator, BridgeNode,
    BridgeNote, BridgePlan, BridgeSend, BridgeSettings, BridgeStep, BridgeTempo, StepKind,
};
use super::lanes::{same_curve, Place, Played, RowLanes};
use super::patching::or_recording;
use bl_dsp::automation::{Curve, LaneSet};
use bl_dsp::hands::{Key, Table};
use bl_dsp::StripGains;
use bl_model::{LaneTarget, Strip, TempoMap};
use bl_project::copies::{asset_of, is_quick, patch_of, Copies, Have, Want};
use std::collections::HashMap;
use std::sync::Arc;

/// Tracktion numbers its aux busses 0 to 31; busses past that get no sends.
const MAX_BUSSES: usize = 32;

/// The master, where a step names a row.
const MASTER: i32 = -1;

/// Where a row's engine clips came from. The same source gives the same
/// clips, so an edit elsewhere in the song doesn't work them out again.
#[derive(Clone, Debug)]
pub(super) struct ClipSource {
    pub(super) clips: Arc<[bl_model::Clip]>,
    pub(super) on: bool,
    /// A fresh freeze plays instead: its file and length.
    pub(super) frozen: Option<(String, i64)>,
}

impl ClipSource {
    /// Whether what it plays depends on the song's tempo: all MIDI does, also
    /// a clip with no notes yet.
    fn follows(&self) -> bool {
        let follows = |c: &bl_model::Clip| c.place.is_some() || c.is_midi();
        self.on && self.frozen.is_none() && self.clips.iter().any(follows)
    }

    fn same(&self, o: &ClipSource) -> bool {
        self.on == o.on
            && self.frozen == o.frozen
            && (!self.on || self.frozen.is_some() || Arc::ptr_eq(&self.clips, &o.clips))
    }
}

#[derive(Clone, Debug)]
struct RowClips {
    source: Option<ClipSource>,
    /// Its clips as they should be, each reading its good copy.
    whole: Arc<[BridgeClip]>,
    /// The stretched copies that takes.
    wants: Arc<[Want]>,
    /// Some of its clips play a patch.
    patched: bool,
    /// Its clips with the copies there are (dress.rs).
    clips: Arc<[BridgeClip]>,
    /// While quick copies hand over to good ones: the song sample from
    /// which only the good ones are heard.
    over: Option<i64>,
}

impl RowClips {
    fn new(source: Option<ClipSource>, (whole, wants): (Vec<BridgeClip>, Vec<Want>)) -> RowClips {
        let whole: Arc<[BridgeClip]> = whole.into();
        RowClips {
            source,
            clips: whole.clone(),
            patched: whole.iter().any(|c| patch_of(&c.asset).is_some()),
            whole,
            wants: wants.into(),
            over: None,
        }
    }
}

/// The song as the engine plays it. Rows are `Project::nodes()`'.
#[derive(Clone, Debug)]
pub struct EngineSong {
    /// Nothing has been built from it yet.
    blank: bool,
    rate: u32,
    settings: BridgeSettings,
    tempo: Arc<TempoMap>,
    nodes: Vec<BridgeNode>,
    clips: Vec<RowClips>,
    /// The automation that plays, row by row, and the master's.
    lanes: Vec<RowLanes>,
    master_lanes: RowLanes,
    /// Each row's place in the engine: the row of the track it sits in (-1
    /// the top), and all rows with parents first and siblings in song order.
    parents: Vec<i32>,
    order: Vec<usize>,
    /// The aux bus each row returns (-1 none), and each of its sends' bus
    /// (-1: past the last bus, so it isn't made).
    returns: Vec<i32>,
    busses: Vec<Vec<i32>>,
    by_id: HashMap<String, usize>,
    /// Where stretched copies come from, and which version of them `clips`
    /// was made with.
    copies: Option<(Copies, u64)>,
    /// Where its controls look for a hand on them; none for a file.
    pub(super) hands: Table,
    pub(super) stamping: Option<Arc<super::hands::Stamping>>,
    /// The Alternate it's of ("" for the song itself).
    alternate: String,
}

pub(super) fn engine_song_blank() -> Box<EngineSong> {
    let tempo = Arc::new(TempoMap::steady(120.0, Default::default(), 48_000));
    let none = (Vec::new(), RowLanes::default());
    let mut s = EngineSong::build(blank_settings(), 0, tempo, Vec::new(), Vec::new(), none);
    s.blank = true;
    Box::new(s)
}

fn blank_settings() -> BridgeSettings {
    BridgeSettings {
        key: String::new(),
        click: 0,
        click_level_db: 0.0,
        count_in_bars: 0,
        master_mono: false,
        master_fader_db: 0.0,
        master_inserts: Vec::new(),
        // No song's: the one before may have left its cycle in the engine.
        cycle_from: -1,
        cycle_to: -1,
    }
}

/// How much later Tracktion has every beat, in seconds, once the tempo has
/// changed; with one tempo, how much for each second into the song.
///
/// It looks for clicks and notes a block at a time. For a beat exactly
/// where a block starts, the last digit of its sums decides which block has
/// it, and whether it's the first beat of a bar: the click was then the
/// wrong one, and a note a sample early. This much later, less than a
/// thousandth of a sample, every beat is plainly inside its block.
const LATE_BY: f64 = 1e-9;
const LATE: f64 = 1e-11;

impl EngineSong {
    /// The song from its nodes and where their clips come from. What `last`
    /// already worked out is shared, not made again.
    pub(super) fn new(
        settings: BridgeSettings,
        tempo: Arc<TempoMap>,
        nodes: Vec<BridgeNode>,
        sources: Vec<ClipSource>,
        (played, master): (Vec<Vec<Played>>, Vec<Played>),
        last: &EngineSong,
    ) -> EngineSong {
        let rate = tempo.rate();
        let same_time = last.tempo == tempo;
        let by_then = |l| (same_time && last.rate == rate).then_some(l);
        let lanes = nodes
            .iter()
            .zip(played)
            .map(|(n, list)| {
                let old = last.by_id.get(&n.id).and_then(|&k| last.lanes.get(k));
                RowLanes::new(list, &tempo, old.and_then(by_then))
            })
            .collect();
        let master = RowLanes::new(master, &tempo, by_then(&last.master_lanes));
        let clips = nodes
            .iter()
            .zip(sources)
            .map(|(n, source)| {
                let old = last.by_id.get(&n.id).map(|&k| &last.clips[k]);
                match old {
                    // Only notes and clips that follow the song depend on
                    // the tempo by themselves.
                    Some(o)
                        if last.rate == rate
                            && (same_time || !source.follows())
                            && o.source.as_ref().is_some_and(|s| s.same(&source)) =>
                    {
                        o.clone()
                    }
                    _ => {
                        let made = super::source_clips(0, &source, &tempo);
                        RowClips::new(Some(source), made)
                    }
                }
            })
            .collect();
        Self::build(settings, rate, tempo, nodes, clips, (lanes, master))
    }

    fn build(
        settings: BridgeSettings,
        rate: u32,
        tempo: Arc<TempoMap>,
        nodes: Vec<BridgeNode>,
        clips: Vec<RowClips>,
        (lanes, master_lanes): (Vec<RowLanes>, RowLanes),
    ) -> EngineSong {
        let parents = engine_parents(&nodes);
        let order = parents_first(&parents);
        let (returns, busses) = number_busses(&nodes);
        let by_id = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        EngineSong {
            blank: false,
            rate,
            tempo,
            settings,
            nodes,
            clips,
            lanes,
            master_lanes,
            parents,
            order,
            returns,
            busses,
            by_id,
            copies: None,
            hands: Table::default(),
            stamping: None,
            alternate: String::new(),
        }
    }

    /// The stretched copies it takes, a list for each row that needs any.
    pub(super) fn wants(&self) -> Vec<Arc<[Want]>> {
        let lists = self.clips.iter().map(|c| &c.wants);
        lists.filter(|w| !w.is_empty()).cloned().collect()
    }

    /// Give the stretched clips what `copies` has of their sounds. Rows
    /// that are as they were in `last` are shared with it. While `playing`,
    /// a good copy takes over from quick ones with a crossfade.
    pub(super) fn dress(&mut self, copies: &Copies, last: &EngineSong, playing: bool) {
        let version = copies.version();
        let at = copies.playhead_at();
        let as_then = last.copies.as_ref().is_some_and(|c| c.1 == version);
        for (n, row) in self.nodes.iter().zip(&mut self.clips) {
            if row.wants.is_empty() && !row.patched {
                continue;
            }
            let old = last.by_id.get(&n.id).map(|&k| &last.clips[k]);
            let old = old.filter(|o| Arc::ptr_eq(&o.whole, &row.whole));
            if let Some(o) = old.filter(|o| as_then && o.over.is_none()) {
                row.clips = o.clips.clone();
                continue;
            }
            row.over = None;
            let mut clips = Vec::with_capacity(row.whole.len());
            for c in row.whole.iter() {
                if let Some(c) = or_recording(c, copies) {
                    clips.push(c);
                    continue;
                }
                let have = copies.have(&c.asset);
                if let Some(o) = old.filter(|_| playing && have == Have::Whole) {
                    // Another clip may play the same sound elsewhere.
                    let mine = |x: &&BridgeClip| {
                        asset_of(&x.asset) == asset_of(&c.asset)
                            && x.asset.starts_with(&c.asset)
                            && x.start >= c.start
                            && x.start + x.length <= c.start + c.length
                            && offset_in_sound(x, self.rate) - x.start == c.offset - c.start
                    };
                    let now: Vec<&BridgeClip> = o.clips.iter().filter(mine).collect();
                    if now.iter().any(|x| x.asset != c.asset) {
                        if let Some(done) = hand_over(c, &now, at, self.rate, &mut clips) {
                            row.over = row.over.max(Some(done));
                            continue;
                        }
                    }
                }
                dress(c, &have, self.rate, &mut clips);
            }
            row.clips = clips.into();
        }
        self.copies = Some((copies.clone(), version));
    }

    /// Whether a stretched clip at the playhead has nothing to play yet.
    pub(super) fn waits_for_copies(&self) -> bool {
        let ids = self.clips.iter().flat_map(|r| r.wants.iter());
        self.copies
            .as_ref()
            .is_some_and(|c| c.0.waits(ids.map(|w| w.id.as_str())))
    }

    /// The playhead on this song's time; none if nothing keeps track.
    pub(super) fn playhead_here(&self) -> Option<i64> {
        self.copies.as_ref().map(|c| c.0.playhead_at())
    }

    /// The song sample from which no quick copy is heard any more, though
    /// some still stand there; none if there's nothing to clear away.
    pub(super) fn over(&self) -> Option<i64> {
        self.clips.iter().filter_map(|r| r.over).max()
    }

    /// Whether a row plays anything but good copies of its sounds.
    pub(super) fn is_rough(&self, row: usize) -> bool {
        self.clips.get(row).is_some_and(|r| {
            r.clips.len() != r.whole.len() || r.clips.iter().any(|c| is_quick(&c.asset))
        })
    }

    pub(super) fn hurry_copies(&self, row: usize) -> Result<usize, String> {
        let (Some(r), Some((copies, _))) = (self.clips.get(row), &self.copies) else {
            return Ok(0);
        };
        let ids: Vec<&str> = r.wants.iter().map(|w| w.id.as_str()).collect();
        copies.hurry(&ids)
    }

    pub(super) fn rows(&self) -> &Vec<BridgeNode> {
        &self.nodes
    }
    pub(super) fn song_settings(&self) -> &BridgeSettings {
        &self.settings
    }
    pub(crate) fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo
    }
    /// The tempo as Tracktion takes it in. Between two changes it rounds a
    /// tempo to single precision, a sample every ten minutes, unless the
    /// next one is the same: so a tempo that wouldn't survive that is said
    /// again (`hold`) where the next one starts.
    pub(super) fn tempo_steps(&self) -> Vec<BridgeTempo> {
        let steps: Vec<_> = self.tempo.steps().collect();
        let at = |q: f64| self.tempo.meter_beats(q);
        let mut out = Vec::with_capacity(steps.len());
        for (i, s) in steps.iter().enumerate() {
            let beat = at(s.at);
            let Some(next) = steps.get(i + 1) else {
                let late = if i == 0 { LATE } else { 0.0 };
                let bpm = s.bpm * (1.0 - late);
                out.push(BridgeTempo {
                    beat,
                    bpm,
                    hold: false,
                });
                break;
            };
            let bpm = if i == 0 {
                let seconds = (next.at - s.at) * 60.0 / s.bpm;
                s.bpm * seconds / (seconds + LATE_BY)
            } else {
                s.bpm
            };
            let hold = f64::from(bpm as f32) != bpm;
            out.push(BridgeTempo { beat, bpm, hold });
            if hold {
                let beat = at(next.at);
                out.push(BridgeTempo { beat, bpm, hold });
            }
        }
        out
    }
    pub(super) fn meter_steps(&self) -> Vec<BridgeMeter> {
        let meters = self.tempo.meters().iter();
        meters
            .map(|m| BridgeMeter {
                beat: self.tempo.meter_beats(self.tempo.bar_quarter(m.bar)),
                beats: m.meter.beats.into(),
                unit: m.meter.unit.into(),
            })
            .collect()
    }
    pub(super) fn rate(&self) -> u32 {
        self.rate
    }
    pub(super) fn alternate(&self) -> &str {
        &self.alternate
    }
    pub(super) fn set_alternate(&mut self, id: &str) {
        self.alternate = id.to_owned();
    }
    /// The settings of a plugin that plays have been kept under this name
    /// (`slot` -1: the instrument). Without it the next song that names the
    /// ones before them looks like no change, and they'd never be loaded.
    pub(super) fn note_state(&mut self, node_id: &str, slot: i32, hash: &str) {
        let row = self.by_id.get(node_id).copied();
        let list = match (row.and_then(|r| self.nodes.get_mut(r)), slot) {
            (Some(n), -1) => &mut n.instrument,
            (Some(n), _) => &mut n.inserts,
            (None, _) if node_id == "master" => &mut self.settings.master_inserts,
            (None, _) => return,
        };
        let at = usize::try_from(slot.max(0)).unwrap_or(0);
        if let Some(i) = list.get_mut(at) {
            i.state = hash.to_owned();
        }
    }
    pub(super) fn is_blank(&self) -> bool {
        self.blank
    }
    pub(super) fn clips_of(&self, row: usize) -> &[BridgeClip] {
        self.clips.get(row).map_or(&[], |c| &c.clips)
    }
    /// A row's lanes, or (-1) the master's.
    pub(super) fn lanes_of(&self, row: i32) -> &RowLanes {
        match usize::try_from(row) {
            Ok(r) => self.lanes.get(r).unwrap_or(&NO_LANES),
            Err(_) => &self.master_lanes,
        }
    }
    pub(super) fn row_of(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }
    /// Whether a row has these plugins in its slots.
    pub(super) fn has_plugins(
        &self,
        row: i32,
        inserts: &[bl_model::Insert],
        instrument: Option<&bl_model::Insert>,
    ) -> bool {
        let none = [];
        let (mine, own) = match usize::try_from(row) {
            Err(_) => (&self.settings.master_inserts[..], &none[..]),
            Ok(r) => match self.nodes.get(r) {
                Some(n) => (&n.inserts[..], &n.instrument[..]),
                None => return false,
            },
        };
        let same = |a: &BridgeInsert, b: &bl_model::Insert| a.kind == b.kind;
        mine.len() == inserts.len()
            && mine.iter().zip(inserts).all(|(a, b)| same(a, b))
            && own.first().map(|a| &a.kind) == instrument.map(|b| &b.kind)
    }
    pub(super) fn is_airwindows(&self, row: i32, slot: Option<usize>) -> bool {
        let inserts = match usize::try_from(row) {
            Ok(r) => self.nodes.get(r).map(|n| &n.inserts),
            Err(_) => Some(&self.settings.master_inserts),
        };
        super::lanes::is_airwindows(slot.and_then(|s| inserts?.get(s)))
    }
    /// What a row's fader does (-1: the master's). An off track is built
    /// empty and silent (§2m).
    pub(super) fn gains(&self, row: i32) -> StripGains {
        let (level_db, pan) = match usize::try_from(row) {
            Err(_) => (self.settings.master_fader_db, 0.0),
            Ok(r) => match self.nodes.get(r).filter(|n| n.active) {
                Some(n) => (n.fader_db, n.pan),
                None => return StripGains::default(),
            },
        };
        let [level, pan_lane, mute] = self.lanes_of(row).strip().map(|c| c.cloned());
        StripGains {
            level_db,
            pan,
            level,
            pan_lane,
            mute,
            rate: f64::from(self.rate),
            hands: self.hands.clone(),
            keys: self.strip_id(row).map_or_else(Default::default, |id| {
                ["fader", "pan", "mute"].map(|t| control_key(id, t))
            }),
        }
    }
    /// The song's time is about to change in the engine: nothing hands do
    /// is noted until it has (`engine_has`).
    pub(super) fn hush_hands(&self) {
        if let Some(h) = &self.hands.0 {
            h.hush(true);
        }
    }
    /// The node a row is; "" for the master.
    fn strip_id(&self, row: i32) -> Option<&str> {
        match usize::try_from(row) {
            Ok(r) => self.nodes.get(r).map(|n| n.id.as_str()),
            Err(_) => Some(""),
        }
    }
    pub(super) fn insert(&self, row: i32, slot: usize) -> impl Iterator<Item = &BridgeInsert> {
        let inserts = match usize::try_from(row) {
            Ok(r) => self.nodes.get(r).map(|n| &n.inserts),
            Err(_) => Some(&self.settings.master_inserts),
        };
        inserts.and_then(|i| i.get(slot)).into_iter()
    }
    pub(super) fn instrument(&self, row: i32) -> impl Iterator<Item = &BridgeInsert> {
        let n = usize::try_from(row).ok().and_then(|r| self.nodes.get(r));
        n.into_iter().flat_map(|n| n.instrument.first())
    }
    pub(super) fn midi_fx(&self, row: i32) -> impl Iterator<Item = &BridgeInsert> {
        let n = usize::try_from(row).ok().and_then(|r| self.nodes.get(r));
        n.into_iter().flat_map(|n| n.midi_fx.iter())
    }
    /// What the settings of these plugins follow, one after the other.
    pub(super) fn lane_set<'a>(
        &self,
        lanes: Vec<(usize, Arc<Curve>)>,
        plugins: impl Iterator<Item = &'a BridgeInsert>,
    ) -> LaneSet {
        let keys = |(n, i): (usize, &BridgeInsert)| {
            // An insert's blend comes after its plugin's own; an instrument
            // or a MIDI FX has a number too few to be asked for it.
            let blend = usize::from(bl_dsp::spec(&i.kind).is_some());
            let many = super::spec_of(&i.kind).map_or(0, |s| s.params.len()) + blend;
            let key = bl_edit::writer::plugin_key(&i.uid);
            (key, super::lanes::fx_setting(n, 0), many)
        };
        LaneSet {
            rate: f64::from(self.rate),
            lanes,
            hands: self.hands.clone(),
            plugins: plugins.enumerate().map(keys).collect(),
        }
    }
    /// What the blend around the plugin in a slot follows, as setting 0.
    pub(crate) fn blend_set(
        &self,
        lanes: Vec<(usize, Arc<Curve>)>,
        row: i32,
        slot: usize,
    ) -> LaneSet {
        let key = |i: &BridgeInsert| (bl_edit::writer::plugin_key(&i.uid), 0, 1);
        LaneSet {
            rate: f64::from(self.rate),
            lanes,
            hands: self.hands.clone(),
            plugins: self.insert(row, slot).map(key).collect(),
        }
    }
    /// Whether the insert in a slot is one Backline doesn't run, with
    /// something to do around it: gain-match, delta listen, a blend.
    pub(super) fn wraps(&self, row: i32, slot: usize) -> bool {
        self.insert(row, slot).any(|i| {
            let blends = i.mix < 100.0 || self.lanes_of(row).at(&Place::Blend(slot)).is_some();
            i.host != 0 && (i.gain_match || i.delta || blends)
        })
    }
    /// Whether lanes have a say in a send: its own, or before the fader the
    /// track's mute.
    pub(super) fn rides(&self, row: usize, send: usize) -> bool {
        let lanes = self.lanes_of(row as i32);
        let s = self.nodes.get(row).and_then(|n| n.sends.get(send));
        s.is_some_and(|s| {
            lanes.at(&Place::Send(send)).is_some() || (s.pre && lanes.at(&Place::Mute).is_some())
        })
    }
    pub(super) fn send_gains(&self, row: usize, send: usize) -> StripGains {
        let Some(s) = self.nodes.get(row).and_then(|n| n.sends.get(send)) else {
            return StripGains::default();
        };
        if !s.on {
            // Not its lane's to say, nor a hand's.
            return StripGains::fixed(f64::NEG_INFINITY, 0.0);
        }
        let lanes = self.lanes_of(row as i32);
        StripGains {
            level: lanes.at(&Place::Send(send)).cloned(),
            mute: lanes.at(&Place::Mute).filter(|_| s.pre).cloned(),
            rate: f64::from(self.rate),
            hands: self.hands.clone(),
            keys: self
                .strip_id(row as i32)
                .map_or_else(Default::default, |id| {
                    let mute = if s.pre {
                        control_key(id, "mute")
                    } else {
                        Key::NONE
                    };
                    let to = usize::try_from(s.to).ok().and_then(|r| self.nodes.get(r));
                    let level =
                        to.map_or(Key::NONE, |to| control_key(id, &format!("send/{}", to.id)));
                    [level, Key::NONE, mute]
                }),
            ..StripGains::fixed(s.level_db, 0.0)
        }
    }
    pub(super) fn return_bus(&self, row: usize) -> i32 {
        self.returns.get(row).copied().unwrap_or(-1)
    }
    pub(super) fn send_busses(&self, row: usize) -> &[i32] {
        self.busses.get(row).map_or(&[], |b| b)
    }

    /// The engine track `row` plays into by routing, or -1 for the track it
    /// sits in (or the main mix).
    pub(super) fn output_row(&self, row: usize) -> i32 {
        let Some(o) = self.nodes.get(row).map(|n| n.output) else {
            return -1;
        };
        match usize::try_from(o).ok().and_then(|k| self.nodes.get(k)) {
            Some(d) if o as usize != row && !is_folder(&d.kind) => o,
            _ => -1,
        }
    }

    /// The row whose sound keys this insert, or -1.
    fn key(&self, row: usize, ins: &BridgeInsert) -> i32 {
        if ins.sidechain.is_empty() || ins.host != 0 {
            return -1;
        }
        match self.by_id.get(&ins.sidechain) {
            Some(&k) if k != row => k as i32,
            _ => -1,
        }
    }
}

static NO_LANES: RowLanes = RowLanes::NONE;

/// The key of a strip's own control: the node's id ("" the master's) and the
/// lane's target as stored. A plugin's settings go by its `uid` instead.
fn control_key(node: &str, target: &str) -> Key {
    let strip = match node.parse() {
        Ok(id) => Strip::Node(id),
        Err(_) => Strip::Master,
    };
    LaneTarget::parse(target).map_or(Key::NONE, |t| bl_edit::writer::control_key(strip, &t))
}

fn same_strip(a: &RowLanes, b: &RowLanes) -> bool {
    a.strip()
        .into_iter()
        .zip(b.strip())
        .all(|(a, b)| same_curve(a, b))
}

fn is_folder(kind: &str) -> bool {
    matches!(kind, "summing_stack" | "folder_stack" | "vca_track")
}

/// Where each node sits in the engine. Tracktion plays a track inside a
/// submix folder into that folder only, and lets only top-level tracks
/// output into another audio track. So the engine tree follows the sound,
/// not the screen: a node routed to a summing stack goes inside that folder;
/// a node routed to an aux bus goes to the top level and outputs into it.
/// In a summing stack a plain folder is passed over: it adds nothing to the
/// sound, and Tracktion would lose the stacks and folders inside it. (One
/// with sends of its own sums, for Tracktion; its inserts aren't played.)
fn engine_parents(nodes: &[BridgeNode]) -> Vec<i32> {
    let at = |i: i32| usize::try_from(i).ok().filter(|&k| k < nodes.len());
    let mut parents: Vec<i32> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| match at(n.output).filter(|&o| o != i) {
            Some(o) if nodes[o].kind == "summing_stack" => o as i32,
            Some(_) => -1,
            // A frozen stack is a track, and nothing sits inside one.
            None => at(n.parent)
                .filter(|&p| p != i && is_folder(&nodes[p].kind))
                .map_or(-1, |p| p as i32),
        })
        .collect();
    // The model refuses routes that loop. If one ever arrives, it's cut
    // here: a track inside itself can't be built.
    for i in 0..parents.len() {
        let (mut k, mut hops) = (parents[i], 0);
        while k >= 0 && k as usize != i && hops <= nodes.len() {
            k = parents[k as usize];
            hops += 1;
        }
        if k >= 0 {
            parents[i] = -1;
        }
    }
    let up = |p: i32| usize::try_from(p).ok();
    let sums = |n: &BridgeNode| n.kind == "summing_stack" || sends_of(n).iter().any(|s| s.to >= 0);
    let straight = |&p: &i32| {
        let mut above = std::iter::successors(up(p), |&k| up(parents[k]));
        let stack = above.find(|&k| sums(&nodes[k]));
        stack.map_or(p, |k| k as i32)
    };
    parents.iter().map(straight).collect()
}

/// Stacks that nothing sits in are busses: Tracktion leaves out one without
/// tracks, and with it what's sent there.
pub(super) fn empty_stacks_are_busses(nodes: &mut [BridgeNode]) {
    let parents = engine_parents(nodes);
    let mut holds = vec![false; nodes.len()];
    for &i in parents_first(&parents).iter().rev() {
        // A folder with nothing in it is nothing either.
        let counts = holds[i] || !is_folder(&nodes[i].kind) || nodes[i].kind == "summing_stack";
        if let Some(p) = usize::try_from(parents[i]).ok().filter(|_| counts) {
            holds[p] = true;
        }
    }
    for (n, holds) in nodes.iter_mut().zip(holds) {
        if !holds && n.kind == "summing_stack" {
            n.kind = "aux_track".into();
        }
    }
}

/// Silence every track that sits in a plain folder that's muted: the engine
/// may not have it in there (`engine_parents`).
pub(super) fn mute_with_folders(nodes: &mut [BridgeNode]) {
    let plain = |n: &BridgeNode| matches!(n.kind.as_str(), "folder_stack" | "vca_track");
    // A parent comes before what's in it, so it knows already.
    let mut muted = vec![false; nodes.len()];
    for i in 0..nodes.len() {
        let above = usize::try_from(nodes[i].parent).ok().filter(|&p| p < i);
        let above = above.filter(|&p| nodes[i].output < 0 && plain(&nodes[p]) && muted[p]);
        nodes[i].silenced |= above.is_some();
        muted[i] = nodes[i].mute || above.is_some();
    }
}

fn parents_first(parents: &[i32]) -> Vec<usize> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); parents.len()];
    let mut roots = Vec::new();
    for (i, &p) in parents.iter().enumerate() {
        match usize::try_from(p) {
            Ok(p) => children[p].push(i),
            Err(_) => roots.push(i),
        }
    }
    let mut out = Vec::with_capacity(parents.len());
    let mut todo: Vec<usize> = roots.into_iter().rev().collect();
    while let Some(i) = todo.pop() {
        out.push(i);
        todo.extend(children[i].iter().rev());
    }
    out
}

/// Aux busses are numbered in the order the song first sends to them.
fn number_busses(nodes: &[BridgeNode]) -> (Vec<i32>, Vec<Vec<i32>>) {
    let mut returns = vec![-1; nodes.len()];
    let mut next = 0;
    let busses = nodes
        .iter()
        .map(|n| {
            n.sends
                .iter()
                .map(|s| {
                    let Some(r) = usize::try_from(s.to).ok().and_then(|k| returns.get_mut(k))
                    else {
                        return -1;
                    };
                    if *r < 0 && (next as usize) < MAX_BUSSES {
                        *r = next;
                        next += 1;
                    }
                    *r
                })
                .collect()
        })
        .collect();
    (returns, busses)
}

// ---- what is the same --------------------------------------------------------

/// Whether the plugin playing `a` can go on as `b`: the same plugin, moved
/// by the same modulators. Anything else that differs is a value on it.
fn same_plugin(a: &BridgeInsert, b: &BridgeInsert) -> bool {
    let BridgeInsert {
        kind,
        bypass: _,
        values,
        host,
        host_name,
        ids,
        gain_match: _,
        delta: _,
        mix: _,
        state: _,
        sidechain: _,
        uid: _, // matched before this is asked
        modulators,
    } = b;
    a.kind == *kind
        && a.host == *host
        && a.host_name == *host_name
        && a.ids == *ids
        && a.values.len() == values.len()
        && same_modulators(&a.modulators, modulators)
}

fn same_modulators(a: &[BridgeModulator], b: &[BridgeModulator]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            let BridgeModulator {
                kind,
                values,
                targets,
                depths,
            } = b;
            a.kind == *kind && a.values == *values && a.targets == *targets && a.depths == *depths
        })
}

/// Whether anything set on the plugin differs (its sidechain is a step of
/// its own; `bypass` too, since low latency mode has a say in it).
fn same_values(a: &BridgeInsert, b: &BridgeInsert) -> bool {
    a.values == b.values
        && a.gain_match == b.gain_match
        && a.delta == b.delta
        && a.mix == b.mix
        && a.state == b.state
}

/// Whether a kept insert needs a pair around it that it didn't need before.
/// One that's no longer needed stays, doing nothing, until the chain changes
/// for another reason: taking it out would interrupt the sound.
fn makes_a_pair(old: &EngineSong, o: i32, new: &EngineSong, n: i32, keep: &[i32]) -> bool {
    let kept = keep.iter().enumerate();
    let mut kept = kept.filter_map(|(s, &k)| Some((s, usize::try_from(k).ok()?)));
    kept.any(|(s, k)| new.wraps(n, s) && !old.wraps(o, k))
}

/// Whether an installed plugin has to be made anew for another Alternate:
/// that one names no settings for it, and those it has now are this one's.
fn starts_fresh(old: &BridgeInsert, new: &BridgeInsert, crossed: bool) -> bool {
    crossed && new.state.is_empty() && (new.host == 2 || !old.state.is_empty())
}

/// Which old insert each new one goes on as (-1: a new plugin). An insert
/// keeps its id as it moves; in songs from before ids, its kind and which of
/// that kind it is stand in.
/// `crossed`: the new ones are another Alternate's (see [`starts_fresh`]).
fn keep_inserts(old: &[BridgeInsert], new: &[BridgeInsert], crossed: bool) -> Vec<i32> {
    let keys = |list: &[BridgeInsert]| {
        let mut seen: HashMap<(bool, String), usize> = HashMap::new();
        list.iter()
            .map(|i| {
                let name = if i.uid.is_empty() { &i.kind } else { &i.uid };
                let id = (i.uid.is_empty(), name.clone());
                let nth = seen.entry(id.clone()).or_insert(0);
                *nth += 1;
                (id, *nth)
            })
            .collect::<Vec<_>>()
    };
    let at: HashMap<_, usize> = keys(old).into_iter().zip(0..).collect();
    keys(new)
        .iter()
        .zip(new)
        .map(|(k, n)| match at.get(k) {
            Some(&o) if same_plugin(&old[o], n) && !starts_fresh(&old[o], n, crossed) => o as i32,
            _ => -1,
        })
        .collect()
}

/// The MIDI FX that play: bypassed ones are left out.
fn playing_fx(n: &BridgeNode) -> Vec<&BridgeInsert> {
    n.midi_fx.iter().filter(|f| !f.bypass).collect()
}

fn same_fx_kinds(a: &BridgeNode, b: &BridgeNode) -> bool {
    let (a, b) = (playing_fx(a), playing_fx(b));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(a, b)| a.kind == b.kind && a.values.len() == b.values.len())
}

fn instrument_of(n: &BridgeNode) -> Option<&BridgeInsert> {
    (n.active && n.kind == "instrument_track")
        .then(|| n.instrument.first())
        .flatten()
}

/// Whether the instrument goes on, and the MIDI FX before it (which play
/// inside a stock instrument, and as a plugin of their own before others).
fn keep_instrument(old: &BridgeNode, new: &BridgeNode, crossed: bool) -> (bool, bool) {
    match (instrument_of(old), instrument_of(new)) {
        (None, None) => (true, true),
        (Some(a), Some(b)) => {
            let fx = same_fx_kinds(old, new);
            let same = same_plugin(a, b) && !starts_fresh(a, b, crossed);
            (same && (fx || b.host != 0), fx)
        }
        _ => (false, false),
    }
}

/// The inserts the engine makes: none on a track that's off, none on a
/// plain folder, which carries no audio.
fn inserts_of(n: &BridgeNode) -> &[BridgeInsert] {
    if n.active && !matches!(n.kind.as_str(), "folder_stack" | "vca_track") {
        &n.inserts
    } else {
        &[]
    }
}

fn sends_of(n: &BridgeNode) -> &[BridgeSend] {
    if n.active {
        &n.sends
    } else {
        &[]
    }
}

pub(super) fn same_note(a: &BridgeNote, b: &BridgeNote) -> bool {
    let BridgeNote {
        pitch,
        velocity,
        start_beats,
        length_beats,
    } = *b;
    a.pitch == pitch
        && a.velocity == velocity
        && a.start_beats == start_beats
        && a.length_beats == length_beats
}

/// What differs between two clips, whatever row they're on: where one sits
/// (with its loop and fades), its gain line, and anything at all.
fn clip_changes(a: &BridgeClip, b: &BridgeClip) -> (bool, bool, bool) {
    let BridgeClip {
        node: _,
        asset,
        start,
        length,
        offset,
        loop_start,
        loop_length,
        gain_db,
        fade_in,
        fade_in_shape,
        fade_out,
        fade_out_shape,
        fade_in_part,
        fade_out_part,
        notes,
        gain_line,
        gain_line_step,
        gain_line_origin,
    } = b;
    let placed = a.start != *start
        || a.length != *length
        || a.offset != *offset
        || a.loop_start != *loop_start
        || a.loop_length != *loop_length
        || a.fade_in != *fade_in
        || a.fade_in_shape != *fade_in_shape
        || a.fade_out != *fade_out
        || a.fade_out_shape != *fade_out_shape
        || a.fade_in_part != *fade_in_part
        || a.fade_out_part != *fade_out_part;
    let line = a.gain_line != *gain_line
        // Where a line starts matters only when there is one.
        || (!gain_line.is_empty()
            && (a.gain_line_step != *gain_line_step || a.gain_line_origin != *gain_line_origin))
        // What plays the line plays a part of a fade too.
        || (placed && (has_part(a) || has_part(b)));
    let any = placed
        || line
        || a.asset != *asset
        || a.gain_db != *gain_db
        || a.notes.len() != notes.len()
        || !a.notes.iter().zip(notes).all(|(a, b)| same_note(a, b));
    (placed, line, any)
}

/// It fades with a part of a shape.
fn has_part(c: &BridgeClip) -> bool {
    (c.fade_in > 0 && c.fade_in_part != dress::WHOLE)
        || (c.fade_out > 0 && c.fade_out_part != dress::WHOLE)
}

fn same_clip(a: &BridgeClip, b: &BridgeClip) -> bool {
    !clip_changes(a, b).2
}

/// Each new clip: the old one it goes on as, and what of it changed. A clip
/// that didn't change is always recognised, wherever it is in the list, so
/// what's playing on an edited track plays on.
///
/// A clip heard at the playhead whose sound was made anew (at
/// another tempo, or well where a quick copy stood in) goes on in the new
/// file, which Tracktion blends into; a new clip would start with a click.
fn change_clips(old: &[BridgeClip], new: &[BridgeClip], playhead: i64) -> Vec<BridgeClipChange> {
    let mut out: Vec<BridgeClipChange> = new
        .iter()
        .map(|n| BridgeClipChange {
            from: -1,
            same: false,
            placed: true,
            line: true,
            file: true,
            notes_at: 0,
            notes_out: 0,
            notes_in: n.notes.len() as u32,
        })
        .collect();
    let mut free: Vec<bool> = vec![true; old.len()];
    let take = |out: &mut BridgeClipChange, o: usize, n: &BridgeClip, same: bool| {
        let (a, b) = (&old[o].notes, &n.notes);
        let head = a.iter().zip(b).take_while(|(a, b)| same_note(a, b)).count();
        let most = a.len().min(b.len()) - head;
        let tail = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take(most)
            .take_while(|(a, b)| same_note(a, b))
            .count();
        *out = BridgeClipChange {
            from: o as i32,
            same,
            placed: !same && clip_changes(&old[o], n).0,
            line: !same && clip_changes(&old[o], n).1,
            file: old[o].asset != n.asset,
            notes_at: head as u32,
            notes_out: (a.len() - head - tail) as u32,
            notes_in: (b.len() - head - tail) as u32,
        };
    };
    // Unchanged clips first, by where they are.
    let mut at: HashMap<(&str, i64, i64), Vec<usize>> = HashMap::new();
    for (k, c) in old.iter().enumerate().rev() {
        at.entry((&c.asset, c.start, c.offset)).or_default().push(k);
    }
    for (c, n) in out.iter_mut().zip(new) {
        if let Some(l) = at.get_mut(&(n.asset.as_str(), n.start, n.offset)) {
            if let Some(p) = l.iter().rposition(|&o| same_clip(&old[o], n)) {
                let o = l.remove(p);
                free[o] = false;
                take(c, o, n, true);
            }
        }
    }
    // Then the rest: the same sound, in the order they come.
    let mut left: HashMap<(&str, bool), Vec<usize>> = HashMap::new();
    for (k, c) in old.iter().enumerate().rev().filter(|&(k, _)| free[k]) {
        left.entry((&c.asset, c.notes.is_empty()))
            .or_default()
            .push(k);
    }
    for (c, n) in out.iter_mut().zip(new).filter(|(c, _)| c.from < 0) {
        if let Some(o) = left
            .get_mut(&(n.asset.as_str(), n.notes.is_empty()))
            .and_then(Vec::pop)
        {
            free[o] = false;
            take(c, o, n, false);
        }
    }
    // Then the recording, in another copy: the one heard now first.
    let here = |c: &BridgeClip| c.start <= playhead && playhead < c.start.saturating_add(c.length);
    for now in [true, false] {
        let mut left: HashMap<&str, Vec<usize>> = HashMap::new();
        for (k, c) in old.iter().enumerate().rev() {
            if free[k] && c.notes.is_empty() && !c.asset.is_empty() && (!now || here(c)) {
                left.entry(asset_of(&c.asset)).or_default().push(k);
            }
        }
        for (c, n) in out.iter_mut().zip(new).filter(|(c, _)| c.from < 0) {
            if n.asset.is_empty() || !n.notes.is_empty() || (now && !here(n)) {
                continue;
            }
            if let Some(o) = left.get_mut(asset_of(&n.asset)).and_then(Vec::pop) {
                free[o] = false;
                take(c, o, n, false);
            }
        }
    }
    out
}

// ---- the steps ---------------------------------------------------------------

fn step(what: StepKind, row: i32) -> BridgeStep {
    BridgeStep {
        what,
        row,
        slot: -1,
        other: -1,
        after: -1,
        keep: Vec::new(),
        keep_sends: Vec::new(),
        keep_instrument: false,
        keep_midi_fx: false,
        lanes: false,
        clips: Vec::new(),
    }
}

/// Why the engine's song has to be built again from nothing, or "".
fn why_full(old: &EngineSong, new: &EngineSong) -> &'static str {
    if old.blank {
        "nothing was built yet"
    } else if old.rate != new.rate {
        "the song's sample rate changed"
    } else {
        ""
    }
}

/// The steps from the song the engine has to the one it should have.
/// `full`: take everything away first; the steps then start from nothing.
pub(super) fn plan(old: &EngineSong, new: &EngineSong) -> BridgePlan {
    let why = why_full(old, new);
    if why.is_empty() {
        return compare(old, new);
    }
    BridgePlan {
        full: true,
        why: why.into(),
        ..compare(&engine_song_blank(), new)
    }
}

fn compare(old: &EngineSong, new: &EngineSong) -> BridgePlan {
    let count = new.nodes.len();
    // The old row each new one goes on as. A track goes on while it's the
    // same kind in the same (kept) place; Tracktion can't move one into
    // another folder without making it again.
    let mut from = vec![-1i32; count];
    for &i in &new.order {
        let n = &new.nodes[i];
        if let Some(&o) = old.by_id.get(&n.id) {
            let (p, q) = (old.parents[o], new.parents[i]);
            let same_place = if q < 0 {
                p < 0
            } else {
                p >= 0 && from[q as usize] == p
            };
            if same_place && old.nodes[o].kind == n.kind {
                from[i] = o as i32;
            }
        }
    }
    let mut to = vec![-1i32; old.nodes.len()];
    for (i, &o) in from.iter().enumerate() {
        if o >= 0 {
            to[o as usize] = i as i32;
        }
    }

    let mut steps = Vec::new();
    // Gone, or made again somewhere else: only the outermost, since a
    // folder takes what's in it along.
    for &o in &old.order {
        let p = old.parents[o];
        if to[o] < 0 && (p < 0 || to[p as usize] >= 0) {
            steps.push(step(StepKind::Remove, o as i32));
        }
    }
    // The time first: clips and plugins are placed by it.
    if old.blank || old.tempo != new.tempo {
        steps.push(step(StepKind::Tempo, MASTER));
    }
    place(old, new, &from, &mut steps);
    let mut plugins_changed = false;
    for (i, &o) in from.iter().enumerate().take(count) {
        let o = usize::try_from(o).ok();
        plugins_changed |= strip_steps(old, new, o, i, &mut steps);
    }
    // Routes last: every track they name is there by now. Where an old
    // route leads now: -1 if it led nowhere, -2 if to a track that's gone.
    let now_at = |r: i32| match usize::try_from(r) {
        Ok(r) if to[r] < 0 => -2,
        Ok(r) => to[r],
        Err(_) => -1,
    };
    let crossed = old.alternate != new.alternate;
    for i in 0..count {
        let was = usize::try_from(from[i]).ok();
        let out = new.output_row(i);
        let old_out = was.map_or(-1, |o| now_at(old.output_row(o)));
        if out != old_out {
            steps.push(BridgeStep {
                other: out,
                ..step(StepKind::Output, i as i32)
            });
        }
        let ins = inserts_of(&new.nodes[i]);
        let keep = was.map_or_else(
            || vec![-1; ins.len()],
            |o| keep_inserts(inserts_of(&old.nodes[o]), ins, crossed),
        );
        for (s, n) in ins.iter().enumerate() {
            let key = new.key(i, n);
            let old_key = match (was, usize::try_from(keep[s])) {
                (Some(o), Ok(k)) => now_at(old.key(o, &inserts_of(&old.nodes[o])[k])),
                _ => -1,
            };
            if key != old_key {
                steps.push(BridgeStep {
                    slot: s as i32,
                    other: key,
                    ..step(StepKind::Key, i as i32)
                });
            }
        }
    }
    plugins_changed |= master_steps(old, new, &mut steps);
    plugins_changed |= steps
        .iter()
        .any(|s| matches!(s.what, StepKind::Add | StepKind::Remove));
    if plugins_changed {
        steps.push(step(StepKind::PluginsOn, MASTER));
    }
    BridgePlan {
        full: false,
        why: String::new(),
        from,
        steps,
    }
}

/// Make the new tracks and put the kept ones in order, moving as few as
/// possible. In engine order: a track's parent and the sibling before it are
/// in place when its step comes.
fn place(old: &EngineSong, new: &EngineSong, from: &[i32], steps: &mut Vec<BridgeStep>) {
    let mut rank = vec![0usize; old.nodes.len()];
    for (r, &o) in old.order.iter().enumerate() {
        rank[o] = r;
    }
    let mut siblings: HashMap<i32, Vec<usize>> = HashMap::new();
    for &i in &new.order {
        siblings.entry(new.parents[i]).or_default().push(i);
    }
    let mut stays = vec![false; new.nodes.len()];
    for list in siblings.values() {
        let kept: Vec<(usize, usize)> = list
            .iter()
            .filter(|&&i| from[i] >= 0)
            .map(|&i| (i, rank[from[i] as usize]))
            .collect();
        for k in longest_rising(&kept.iter().map(|k| k.1).collect::<Vec<_>>()) {
            stays[kept[k].0] = true;
        }
    }
    let mut last: HashMap<i32, i32> = HashMap::new();
    for &i in &new.order {
        let parent = new.parents[i];
        let after = last.insert(parent, i as i32).unwrap_or(-1);
        if !stays[i] {
            let what = if from[i] < 0 {
                StepKind::Add
            } else {
                StepKind::Move
            };
            steps.push(BridgeStep {
                other: parent,
                after,
                ..step(what, i as i32)
            });
        }
    }
}

/// Indexes of a longest rising run of `v` (all different), in order.
fn longest_rising(v: &[usize]) -> Vec<usize> {
    let mut ends: Vec<usize> = Vec::new(); // the best run of each length ends here
    let mut before = vec![usize::MAX; v.len()];
    for (i, x) in v.iter().enumerate() {
        let at = ends.partition_point(|&e| v[e] < *x);
        if at > 0 {
            before[i] = ends[at - 1];
        }
        if at == ends.len() {
            ends.push(i);
        } else {
            ends[at] = i;
        }
    }
    let mut out = Vec::new();
    let mut k = ends.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        out.push(k);
        k = before[k];
    }
    out.reverse();
    out
}

/// One track's own steps. `was`: its old row, None for a new track. True
/// when which plugins should be on has to be looked at again.
fn strip_steps(
    old: &EngineSong,
    new: &EngineSong,
    was: Option<usize>,
    i: usize,
    steps: &mut Vec<BridgeStep>,
) -> bool {
    let row = i as i32;
    let at = new.copies.as_ref().map_or(0, |c| c.0.playhead_at());
    let n = &new.nodes[i];
    let Some(o) = was else {
        // Add made the track with its name, fader and switches.
        steps.push(BridgeStep {
            keep: vec![-1; inserts_of(n).len()],
            keep_sends: vec![-1; sends_of(n).len()],
            ..step(StepKind::Chain, row)
        });
        if !new.clips_of(i).is_empty() {
            steps.push(BridgeStep {
                clips: change_clips(&[], new.clips_of(i), at),
                ..step(StepKind::Clips, row)
            });
        }
        return true;
    };
    let a = &old.nodes[o];
    let (was_lanes, lanes) = (old.lanes_of(o as i32), new.lanes_of(row));
    let BridgeNode {
        id: _,     // how they were matched
        kind: _,   // a kept row's is the same
        depth: _,  // the screen's
        parent,    // the engine's own is compared already; low latency mode asks for this one
        output: _, // with the routes
        name,
        fader_db,
        pan,
        mute,
        solo: _, // `silenced` says what comes of them all
        silenced,
        armed,
        mono,
        meter_pre,
        active,
        sends: _,
        inserts: _,
        instrument: _,
        midi_fx: _,
    } = n;
    let switched = a.active != *active;
    if a.name != *name {
        steps.push(step(StepKind::Name, row));
    }
    let same_gains = a.fader_db == *fader_db && a.pan == *pan && same_strip(was_lanes, lanes);
    if switched || (*active && !same_gains) {
        steps.push(step(StepKind::Fader, row));
    }
    if switched || a.mute != *mute || a.silenced != *silenced {
        steps.push(step(StepKind::Switches, row));
    }

    let (was_ins, ins) = (inserts_of(a), inserts_of(n));
    let (was_sends, sends) = (sends_of(a), sends_of(n));
    let crossed = old.alternate != new.alternate;
    let keep = keep_inserts(was_ins, ins, crossed);
    let keep_sends = keep_sends((was_sends, old.send_busses(o)), (sends, new.send_busses(i)));
    let (keep_instrument, keep_midi_fx) = keep_instrument(a, n, crossed);
    let in_place = |keep: &[i32], was: usize| {
        keep.len() == was && keep.iter().enumerate().all(|(k, &o)| o == k as i32)
    };
    let chain = switched
        || a.mono != *mono
        || a.meter_pre != *meter_pre
        || old.return_bus(o) != new.return_bus(i)
        || !in_place(&keep, was_ins.len())
        || !in_place(&keep_sends, was_sends.len())
        || (0..sends.len()).any(|s| old.rides(o, s) != new.rides(i, s))
        || !keep_instrument
        || !keep_midi_fx
        || makes_a_pair(old, o as i32, new, i as i32, &keep);
    let id_at = |s: &EngineSong, r: i32| {
        let r = usize::try_from(r).ok()?;
        s.nodes.get(r).map(|n| n.id.clone())
    };
    // Low latency mode looks at what's armed and the stacks above it, and
    // reports by name.
    let mut plugins = chain
        || a.armed != *armed
        || a.name != *name
        || id_at(old, a.parent) != id_at(new, *parent);
    for (s, &k) in keep.iter().enumerate() {
        if let Ok(k) = usize::try_from(k) {
            plugins |= was_ins[k].bypass != ins[s].bypass;
        }
    }
    if chain {
        steps.push(BridgeStep {
            keep: keep.clone(),
            keep_sends: keep_sends.clone(),
            keep_instrument,
            keep_midi_fx,
            ..step(StepKind::Chain, row)
        });
    }
    for (s, &k) in keep.iter().enumerate() {
        let Ok(k) = usize::try_from(k) else { continue };
        let moved = !lanes.same_insert(s, was_lanes, k);
        if moved || !same_values(&was_ins[k], &ins[s]) {
            steps.push(BridgeStep {
                slot: s as i32,
                lanes: moved,
                ..step(StepKind::Insert, row)
            });
        }
    }
    for (s, &k) in keep_sends.iter().enumerate() {
        if let Ok(k) = usize::try_from(k) {
            let rode =
                |l: &RowLanes, s| [l.at(&Place::Send(s)), l.at(&Place::Mute)].map(|c| c.cloned());
            let (x, y) = (rode(was_lanes, k), rode(lanes, s));
            let same = x
                .iter()
                .zip(&y)
                .all(|(a, b)| same_curve(a.as_ref(), b.as_ref()));
            if was_sends[k].level_db != sends[s].level_db
                || was_sends[k].on != sends[s].on
                || (new.rides(i, s) && !same)
                || old.send_busses(o)[k] != new.send_busses(i)[s]
            {
                steps.push(BridgeStep {
                    slot: s as i32,
                    ..step(StepKind::Send, row)
                });
            }
        }
    }
    if let (Some(x), Some(y)) = (instrument_of(a), instrument_of(n)) {
        let fx = playing_fx(a)
            .iter()
            .zip(playing_fx(n))
            .any(|(a, b)| a.values != b.values);
        let moved = !lanes.same_instrument(was_lanes);
        if (keep_instrument && (moved || !same_values(x, y))) || (keep_midi_fx && (fx || moved)) {
            steps.push(BridgeStep {
                lanes: moved,
                ..step(StepKind::Instrument, row)
            });
        }
        plugins |= x.bypass != y.bypass;
    }
    let same = Arc::ptr_eq(&old.clips[o].clips, &new.clips[i].clips)
        || (old.clips_of(o).len() == new.clips_of(i).len()
            && old
                .clips_of(o)
                .iter()
                .zip(new.clips_of(i))
                .all(|(a, b)| same_clip(a, b)));
    if !same {
        steps.push(BridgeStep {
            clips: change_clips(old.clips_of(o), new.clips_of(i), at),
            ..step(StepKind::Clips, row)
        });
    }
    plugins
}

/// A send goes on as the next old one on the same side of the fader; its bus
/// and level are values. One past the last bus isn't made, so it can't.
fn keep_sends(old: (&[BridgeSend], &[i32]), new: (&[BridgeSend], &[i32])) -> Vec<i32> {
    let mut next = 0;
    new.0
        .iter()
        .zip(new.1)
        .map(|(n, bus)| {
            let BridgeSend {
                to: _,
                level_db: _,
                pre,
                on: _,
            } = n;
            match old.0.get(next) {
                Some(o) if o.pre == *pre && (old.1[next] < 0) == (*bus < 0) => {
                    next += 1;
                    next as i32 - 1
                }
                _ => -1,
            }
        })
        .collect()
}

fn master_steps(old: &EngineSong, new: &EngineSong, steps: &mut Vec<BridgeStep>) -> bool {
    let BridgeSettings {
        key: _, // the canvas's
        click,
        click_level_db,
        count_in_bars,
        master_mono,
        master_fader_db,
        master_inserts,
        cycle_from,
        cycle_to,
    } = &new.settings;
    let a = &old.settings;
    let fresh = old.blank;
    if fresh || a.click != *click {
        steps.push(step(StepKind::Click, MASTER));
    }
    if fresh || a.click_level_db != *click_level_db {
        steps.push(step(StepKind::ClickLevel, MASTER));
    }
    if fresh || a.count_in_bars != *count_in_bars {
        steps.push(step(StepKind::CountIn, MASTER));
    }
    if (a.cycle_from, a.cycle_to) != (*cycle_from, *cycle_to) {
        steps.push(step(StepKind::Cycle, MASTER));
    }
    let crossed = old.alternate != new.alternate;
    let keep = keep_inserts(&a.master_inserts, master_inserts, crossed);
    let chain = fresh
        || a.master_mono != *master_mono
        || keep.len() != a.master_inserts.len()
        || keep.iter().enumerate().any(|(k, &o)| o != k as i32)
        || makes_a_pair(old, MASTER, new, MASTER, &keep);
    if chain {
        steps.push(BridgeStep {
            keep: keep.clone(),
            ..step(StepKind::Chain, MASTER)
        });
    }
    let (was_lanes, lanes) = (&old.master_lanes, &new.master_lanes);
    if fresh || a.master_fader_db != *master_fader_db || !same_strip(was_lanes, lanes) {
        steps.push(step(StepKind::Fader, MASTER));
    }
    let mut plugins = chain;
    for (s, &k) in keep.iter().enumerate() {
        let Ok(k) = usize::try_from(k) else { continue };
        let (x, y) = (&a.master_inserts[k], &master_inserts[s]);
        plugins |= x.bypass != y.bypass;
        let moved = !lanes.same_insert(s, was_lanes, k);
        if moved || !same_values(x, y) {
            steps.push(BridgeStep {
                slot: s as i32,
                lanes: moved,
                ..step(StepKind::Insert, MASTER)
            });
        }
    }
    plugins
}

// ---- during a take -----------------------------------------------------------

/// The part of `wanted` that can go into the engine while `recording` (node
/// ids) are being recorded; the rest waits for the take to end. Values, and
/// clips on tracks that aren't recording. Whatever makes, moves or takes away
/// a track or a plugin, or changes a route, waits: Tracktion must not lose
/// the track a take is going into, and new delay in the graph would move the
/// sound the player plays to.
pub(super) fn during_take(
    old: &EngineSong,
    wanted: &EngineSong,
    recording: &[String],
) -> EngineSong {
    if old.blank || old.rate != wanted.rate {
        return old.clone();
    }
    // A new tempo waits, and so does every clip it moved.
    let same_time = old.tempo == wanted.tempo;
    let mut clips = old.clips.clone();
    let mut lanes = old.lanes.clone();
    let nodes = old
        .nodes
        .iter()
        .enumerate()
        .map(|(o, a)| {
            let mut n = a.clone();
            let Some(&w) = wanted.by_id.get(&a.id) else {
                return n;
            };
            let b = &wanted.nodes[w];
            n.name.clone_from(&b.name);
            (n.fader_db, n.pan) = (b.fader_db, b.pan);
            (n.solo, n.silenced, n.armed) = (b.solo, b.silenced, b.armed);
            // Lanes go in where all they move stays; a switch a lane has
            // the place of goes in with the lane.
            let lanes_fit = same_time && lanes_fit(old, o, wanted, w);
            if lanes_fit {
                lanes[o] = wanted.lanes[w].clone();
            }
            if lanes_fit || same_strip(&old.lanes[o], &wanted.lanes[w]) {
                n.mute = b.mute;
            }
            if a.active != b.active {
                return n;
            }
            values_from(&mut n.inserts, &b.inserts, |s| {
                paired(old, o as i32, wanted, w as i32, s)
            });
            if keep_instrument(a, b, false) == (true, true) {
                values_from(&mut n.instrument, &b.instrument, |_| true);
                let fx = b.midi_fx.iter().filter(|f| !f.bypass);
                for (x, y) in n.midi_fx.iter_mut().filter(|f| !f.bypass).zip(fx) {
                    x.values.clone_from(&y.values);
                }
            }
            if same_sends(old, a, wanted, b) {
                for (x, y) in n.sends.iter_mut().zip(&b.sends) {
                    (x.level_db, x.on) = (y.level_db, y.on);
                }
            }
            let frozen = |c: &RowClips| c.source.as_ref().is_some_and(|s| s.frozen.is_some());
            if same_time
                && !recording.contains(&a.id)
                && frozen(&old.clips[o]) == frozen(&wanted.clips[w])
            {
                clips[o] = wanted.clips[w].clone();
            }
            n
        })
        .collect();
    let mut settings = old.settings.clone();
    settings.key.clone_from(&wanted.settings.key);
    settings.click = wanted.settings.click;
    settings.count_in_bars = wanted.settings.count_in_bars;
    settings.master_fader_db = wanted.settings.master_fader_db;
    values_from(
        &mut settings.master_inserts,
        &wanted.settings.master_inserts,
        |s| paired(old, MASTER, wanted, MASTER, s),
    );
    let master_slots = 0..wanted.settings.master_inserts.len();
    let master = if same_time
        && { master_slots }.all(|s| paired(old, MASTER, wanted, MASTER, s))
        && same_places(
            &old.settings.master_inserts,
            &wanted.settings.master_inserts,
        ) {
        &wanted.master_lanes
    } else {
        &old.master_lanes
    };
    let lanes = (lanes, master.clone());
    let mut now = EngineSong::build(settings, old.rate, old.tempo.clone(), nodes, clips, lanes);
    now.set_alternate(&old.alternate);
    if let Some((copies, _)) = &wanted.copies {
        now.dress(copies, old, true);
    }
    now
}

/// The same plugins in the same order, so none has to be made.
fn same_places(old: &[BridgeInsert], new: &[BridgeInsert]) -> bool {
    let keep = keep_inserts(old, new, false);
    old.len() == new.len() && keep.iter().enumerate().all(|(k, &o)| o == k as i32)
}

/// Whether row `w`'s lanes can be put on row `o` of the old song with
/// nothing made or taken away.
fn lanes_fit(old: &EngineSong, o: usize, new: &EngineSong, w: usize) -> bool {
    let (a, b) = (&old.nodes[o], &new.nodes[w]);
    a.active == b.active
        && same_places(&a.inserts, &b.inserts)
        && (0..b.inserts.len()).all(|s| paired(old, o as i32, new, w as i32, s))
        && keep_instrument(a, b, false) == (true, true)
        && same_sends(old, a, new, b)
        && (0..a.sends.len()).all(|s| old.rides(o, s) == new.rides(w, s))
}

/// Whether two tracks' sends go to the same places from the same side of the
/// fader; their levels may differ.
fn same_sends(old: &EngineSong, a: &BridgeNode, new: &EngineSong, b: &BridgeNode) -> bool {
    let to = |s: &'_ EngineSong, x: &BridgeSend| {
        let node = usize::try_from(x.to).ok().and_then(|n| s.nodes.get(n));
        node.map(|n| n.id.clone())
    };
    // A send to nowhere has a side too: what rides it depends on it.
    a.sends.len() == b.sends.len()
        && a.sends
            .iter()
            .zip(&b.sends)
            .all(|(x, y)| x.pre == y.pre && to(old, x) == to(new, y))
}

/// Whether what's in a slot of row `w` needs no pair around it, or has one in
/// the same slot of the old song's row `o`.
fn paired(old: &EngineSong, o: i32, new: &EngineSong, w: i32, slot: usize) -> bool {
    !new.wraps(w, slot) || old.wraps(o, slot)
}

/// Take the values of the same plugins in the same order; anything else
/// waits. A kept state waits too: it would be loaded into a playing plugin.
/// So does what a pair would do in a slot that isn't `paired`.
fn values_from(list: &mut [BridgeInsert], new: &[BridgeInsert], paired: impl Fn(usize) -> bool) {
    if !same_places(list, new) {
        return;
    }
    for (s, (a, b)) in list.iter_mut().zip(new).enumerate() {
        a.values.clone_from(&b.values);
        a.bypass = b.bypass;
        if paired(s) {
            (a.gain_match, a.delta, a.mix) = (b.gain_match, b.delta, b.mix);
        }
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
