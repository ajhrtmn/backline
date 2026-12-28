//! The song as an engine plays it, and what can be asked of it.

use crate::copies::{asset_of, is_quick, patch_of, Copies, Have, Want};
use crate::dress::{dress, hand_over, offset_in_sound};
use crate::flat::source_clips;
use crate::lanes::{fx_setting, is_airwindows, Place, Played, RowLanes};
use crate::patching::or_recording;
use crate::plugins::spec_of;
use crate::tree::{engine_parents, is_folder, number_busses, parents_first};
use crate::types::{
    EngineClip, EngineNode, EnginePlugin, EngineSettings, MeterStep, RunBy, TempoStep,
};
use bl_dsp::automation::{Curve, LaneSet};
use bl_dsp::hands::{Key, Table};
use bl_dsp::StripGains;
use bl_model::{ClickMode, LaneTarget, NodeId, Strip, TempoMap};
use std::collections::HashMap;
use std::sync::Arc;

/// Where a row's engine clips came from. The same source gives the same
/// clips, so an edit elsewhere in the song doesn't work them out again.
#[derive(Clone, Debug)]
pub struct ClipSource {
    pub clips: Arc<[bl_model::Clip]>,
    pub on: bool,
    /// A fresh freeze plays instead: its file and length.
    pub frozen: Option<(String, i64)>,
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
pub(crate) struct RowClips {
    pub(crate) source: Option<ClipSource>,
    /// Its clips as they should be, each reading its good copy.
    pub(crate) whole: Arc<[EngineClip]>,
    /// The stretched copies that takes.
    pub(crate) wants: Arc<[Want]>,
    /// Some of its clips play a patch.
    pub(crate) patched: bool,
    /// Its clips with the copies there are (dress.rs).
    pub(crate) clips: Arc<[EngineClip]>,
    /// While quick copies hand over to good ones: the song sample from
    /// which only the good ones are heard.
    pub(crate) over: Option<i64>,
}

impl RowClips {
    pub(crate) fn new(
        source: Option<ClipSource>,
        (whole, wants): (Vec<EngineClip>, Vec<Want>),
    ) -> RowClips {
        let whole: Arc<[EngineClip]> = whole.into();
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
    pub(crate) blank: bool,
    pub(crate) rate: u32,
    pub(crate) settings: EngineSettings,
    pub(crate) tempo: Arc<TempoMap>,
    pub(crate) nodes: Vec<EngineNode>,
    pub(crate) clips: Vec<RowClips>,
    /// The automation that plays, row by row, and the master's.
    pub(crate) lanes: Vec<RowLanes>,
    pub(crate) master_lanes: RowLanes,
    /// Each row's place in the engine: the row of the track it sits in (-1
    /// the top), and all rows with parents first and siblings in song order.
    pub(crate) parents: Vec<i32>,
    pub(crate) order: Vec<usize>,
    /// The aux bus each row returns (-1 none), and each of its sends' bus
    /// (-1: past the last bus, so it isn't made).
    pub(crate) returns: Vec<i32>,
    pub(crate) busses: Vec<Vec<i32>>,
    pub(crate) by_id: HashMap<NodeId, usize>,
    /// Where stretched copies come from, and which version of them `clips`
    /// was made with.
    pub(crate) copies: Option<(Arc<dyn Copies>, u64)>,
    /// Where its controls look for a hand on them; none for a file.
    pub hands: Table,
    /// The Alternate it's of ("" for the song itself).
    pub(crate) alternate: String,
}

pub(crate) fn blank_settings() -> EngineSettings {
    EngineSettings {
        key: None,
        click: ClickMode::Off,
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
    /// Before there is any song: nothing has been built.
    pub fn blank() -> EngineSong {
        let tempo = Arc::new(TempoMap::steady(120.0, Default::default(), 48_000));
        let none = (Vec::new(), RowLanes::default());
        let mut s = EngineSong::build(blank_settings(), 0, tempo, Vec::new(), Vec::new(), none);
        s.blank = true;
        s
    }

    /// The song from its nodes and where their clips come from. What `last`
    /// already worked out is shared, not made again.
    pub(crate) fn new(
        settings: EngineSettings,
        tempo: Arc<TempoMap>,
        nodes: Vec<EngineNode>,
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
                        let made = source_clips(&source, &tempo);
                        RowClips::new(Some(source), made)
                    }
                }
            })
            .collect();
        Self::build(settings, rate, tempo, nodes, clips, (lanes, master))
    }

    pub(crate) fn build(
        settings: EngineSettings,
        rate: u32,
        tempo: Arc<TempoMap>,
        nodes: Vec<EngineNode>,
        clips: Vec<RowClips>,
        (lanes, master_lanes): (Vec<RowLanes>, RowLanes),
    ) -> EngineSong {
        let parents = engine_parents(&nodes);
        let order = parents_first(&parents);
        let (returns, busses) = number_busses(&nodes);
        let by_id = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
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
            alternate: String::new(),
        }
    }

    /// The stretched copies it takes, a list for each row that needs any.
    pub fn wants(&self) -> Vec<Arc<[Want]>> {
        let lists = self.clips.iter().map(|c| &c.wants);
        lists.filter(|w| !w.is_empty()).cloned().collect()
    }

    /// Give the stretched clips what `copies` has of their sounds. Rows
    /// that are as they were in `last` are shared with it. While `playing`,
    /// a good copy takes over from quick ones with a crossfade.
    pub fn dress(&mut self, copies: &Arc<dyn Copies>, last: &EngineSong, playing: bool) {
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
                if let Some(c) = or_recording(c, &**copies) {
                    clips.push(c);
                    continue;
                }
                let have = copies.have(&c.asset);
                if let Some(o) = old.filter(|_| playing && have == Have::Whole) {
                    // Another clip may play the same sound elsewhere.
                    let mine = |x: &&EngineClip| {
                        asset_of(&x.asset) == asset_of(&c.asset)
                            && x.asset.starts_with(&c.asset)
                            && x.start >= c.start
                            && x.start + x.length <= c.start + c.length
                            && offset_in_sound(x, self.rate) - x.start == c.offset - c.start
                    };
                    let now: Vec<&EngineClip> = o.clips.iter().filter(mine).collect();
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
    pub fn waits_for_copies(&self) -> bool {
        let ids = self.clips.iter().flat_map(|r| r.wants.iter());
        self.copies
            .as_ref()
            .is_some_and(|c| c.0.waits(&mut ids.map(|w| w.id.as_str())))
    }

    /// The playhead on this song's time; none if nothing keeps track.
    pub fn playhead_here(&self) -> Option<i64> {
        self.copies.as_ref().map(|c| c.0.playhead_at())
    }

    /// The song sample from which no quick copy is heard any more, though
    /// some still stand there; none if there's nothing to clear away.
    pub fn over(&self) -> Option<i64> {
        self.clips.iter().filter_map(|r| r.over).max()
    }

    /// Whether a row plays anything but good copies of its sounds.
    pub fn is_rough(&self, row: usize) -> bool {
        self.clips.get(row).is_some_and(|r| {
            r.clips.len() != r.whole.len() || r.clips.iter().any(|c| is_quick(&c.asset))
        })
    }

    pub fn hurry_copies(&self, row: usize) -> Result<usize, String> {
        let (Some(r), Some((copies, _))) = (self.clips.get(row), &self.copies) else {
            return Ok(0);
        };
        let ids: Vec<&str> = r.wants.iter().map(|w| w.id.as_str()).collect();
        copies.hurry(&ids)
    }

    pub fn rows(&self) -> &[EngineNode] {
        &self.nodes
    }
    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }
    pub fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo
    }
    /// The tempo as Tracktion takes it in. Between two changes it rounds a
    /// tempo to single precision, a sample every ten minutes, unless the
    /// next one is the same: so a tempo that wouldn't survive that is said
    /// again (`hold`) where the next one starts.
    pub fn tempo_steps(&self) -> Vec<TempoStep> {
        let steps: Vec<_> = self.tempo.steps().collect();
        let at = |q: f64| self.tempo.meter_beats(q);
        let mut out = Vec::with_capacity(steps.len());
        for (i, s) in steps.iter().enumerate() {
            let beat = at(s.at);
            let Some(next) = steps.get(i + 1) else {
                let late = if i == 0 { LATE } else { 0.0 };
                let bpm = s.bpm * (1.0 - late);
                out.push(TempoStep {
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
            out.push(TempoStep { beat, bpm, hold });
            if hold {
                let beat = at(next.at);
                out.push(TempoStep { beat, bpm, hold });
            }
        }
        out
    }
    pub fn meter_steps(&self) -> Vec<MeterStep> {
        let meters = self.tempo.meters().iter();
        meters
            .map(|m| MeterStep {
                beat: self.tempo.meter_beats(self.tempo.bar_quarter(m.bar)),
                beats: m.meter.beats.into(),
                unit: m.meter.unit.into(),
            })
            .collect()
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn alternate(&self) -> &str {
        &self.alternate
    }
    pub fn set_alternate(&mut self, id: &str) {
        self.alternate = id.to_owned();
    }
    /// The settings of a plugin that plays have been kept under this name
    /// (`slot` -1: the instrument). Without it the next song that names the
    /// ones before them looks like no change, and they'd never be loaded.
    pub fn note_state(&mut self, strip: Strip, slot: i32, hash: &str) {
        let list = match strip {
            Strip::Master => &mut self.settings.master_inserts,
            Strip::Node(id) => {
                let row = self.by_id.get(&id).copied();
                match row.and_then(|r| self.nodes.get_mut(r)) {
                    Some(n) if slot == -1 => &mut n.instrument,
                    Some(n) => &mut n.inserts,
                    None => return,
                }
            }
        };
        let at = usize::try_from(slot.max(0)).unwrap_or(0);
        if let Some(i) = list.get_mut(at) {
            i.state = hash.to_owned();
        }
    }
    pub fn is_blank(&self) -> bool {
        self.blank
    }
    pub fn clips_of(&self, row: usize) -> &[EngineClip] {
        self.clips.get(row).map_or(&[], |c| &c.clips)
    }
    /// The same, to keep: they're the very same ones for as long as nothing
    /// about them changes.
    pub fn shared_clips(&self, row: usize) -> Option<&Arc<[EngineClip]>> {
        self.clips.get(row).map(|c| &c.clips)
    }
    /// A row's lanes, or (-1) the master's.
    pub fn lanes_of(&self, row: i32) -> &RowLanes {
        match usize::try_from(row) {
            Ok(r) => self.lanes.get(r).unwrap_or(&NO_LANES),
            Err(_) => &self.master_lanes,
        }
    }
    pub fn row_of(&self, id: NodeId) -> Option<usize> {
        self.by_id.get(&id).copied()
    }
    /// Whether a row has these plugins in its slots.
    pub fn has_plugins(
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
        let same = |a: &EnginePlugin, b: &bl_model::Insert| a.kind == b.kind;
        mine.len() == inserts.len()
            && mine.iter().zip(inserts).all(|(a, b)| same(a, b))
            && own.first().map(|a| &a.kind) == instrument.map(|b| &b.kind)
    }
    pub(crate) fn is_airwindows(&self, row: i32, slot: Option<usize>) -> bool {
        let inserts = match usize::try_from(row) {
            Ok(r) => self.nodes.get(r).map(|n| &n.inserts),
            Err(_) => Some(&self.settings.master_inserts),
        };
        is_airwindows(slot.and_then(|s| inserts?.get(s)))
    }
    /// What a row's fader does (-1: the master's). An off track is built
    /// empty and silent (§2m).
    pub fn gains(&self, row: i32) -> StripGains {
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
                [LaneTarget::Fader, LaneTarget::Pan, LaneTarget::Mute].map(|t| control_key(id, &t))
            }),
        }
    }
    /// The song's time is about to change in the engine: nothing hands do
    /// is noted until it has (`engine_has`).
    pub fn hush_hands(&self) {
        if let Some(h) = &self.hands.0 {
            h.hush(true);
        }
    }
    fn strip_id(&self, row: i32) -> Option<Strip> {
        match usize::try_from(row) {
            Ok(r) => self.nodes.get(r).map(|n| Strip::Node(n.id)),
            Err(_) => Some(Strip::Master),
        }
    }
    pub fn insert(&self, row: i32, slot: usize) -> impl Iterator<Item = &EnginePlugin> {
        let inserts = match usize::try_from(row) {
            Ok(r) => self.nodes.get(r).map(|n| &n.inserts),
            Err(_) => Some(&self.settings.master_inserts),
        };
        inserts.and_then(|i| i.get(slot)).into_iter()
    }
    pub fn instrument(&self, row: i32) -> impl Iterator<Item = &EnginePlugin> {
        let n = usize::try_from(row).ok().and_then(|r| self.nodes.get(r));
        n.into_iter().flat_map(|n| n.instrument.first())
    }
    pub fn midi_fx(&self, row: i32) -> impl Iterator<Item = &EnginePlugin> {
        let n = usize::try_from(row).ok().and_then(|r| self.nodes.get(r));
        n.into_iter().flat_map(|n| n.midi_fx.iter())
    }
    /// What the settings of these plugins follow, one after the other.
    pub fn lane_set<'a>(
        &self,
        lanes: Vec<(usize, Arc<Curve>)>,
        plugins: impl Iterator<Item = &'a EnginePlugin>,
    ) -> LaneSet {
        let keys = |(n, i): (usize, &EnginePlugin)| {
            // An insert's blend comes after its plugin's own; an instrument
            // or a MIDI FX has a number too few to be asked for it.
            let blend = usize::from(bl_dsp::spec(&i.kind).is_some());
            let many = spec_of(&i.kind).map_or(0, |s| s.params.len()) + blend;
            let key = bl_edit::writer::plugin_key(&i.uid);
            (key, fx_setting(n, 0), many)
        };
        LaneSet {
            rate: f64::from(self.rate),
            lanes,
            hands: self.hands.clone(),
            plugins: plugins.enumerate().map(keys).collect(),
        }
    }
    /// What the blend around the plugin in a slot follows, as setting 0.
    pub fn blend_set(&self, lanes: Vec<(usize, Arc<Curve>)>, row: i32, slot: usize) -> LaneSet {
        let key = |i: &EnginePlugin| (bl_edit::writer::plugin_key(&i.uid), 0, 1);
        LaneSet {
            rate: f64::from(self.rate),
            lanes,
            hands: self.hands.clone(),
            plugins: self.insert(row, slot).map(key).collect(),
        }
    }
    /// Whether the insert in a slot is one Backline doesn't run, with
    /// something to do around it: gain-match, delta listen, a blend.
    pub fn wraps(&self, row: i32, slot: usize) -> bool {
        self.insert(row, slot).any(|i| {
            let blends = i.mix < 100.0 || self.lanes_of(row).at(&Place::Blend(slot)).is_some();
            i.run_by != RunBy::Backline && (i.gain_match || i.delta || blends)
        })
    }
    /// Whether lanes have a say in a send: its own, or before the fader the
    /// track's mute.
    pub fn rides(&self, row: usize, send: usize) -> bool {
        let lanes = self.lanes_of(row as i32);
        let s = self.nodes.get(row).and_then(|n| n.sends.get(send));
        s.is_some_and(|s| {
            lanes.at(&Place::Send(send)).is_some() || (s.pre && lanes.at(&Place::Mute).is_some())
        })
    }
    pub fn send_gains(&self, row: usize, send: usize) -> StripGains {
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
                        control_key(id, &LaneTarget::Mute)
                    } else {
                        Key::NONE
                    };
                    let to = usize::try_from(s.to).ok().and_then(|r| self.nodes.get(r));
                    let level =
                        to.map_or(Key::NONE, |to| control_key(id, &LaneTarget::Send(to.id)));
                    [level, Key::NONE, mute]
                }),
            ..StripGains::fixed(s.level_db, 0.0)
        }
    }
    pub fn return_bus(&self, row: usize) -> i32 {
        self.returns.get(row).copied().unwrap_or(-1)
    }
    pub fn send_busses(&self, row: usize) -> &[i32] {
        self.busses.get(row).map_or(&[], |b| b)
    }

    /// The engine track `row` plays into by routing, or -1 for the track it
    /// sits in (or the main mix).
    pub fn output_row(&self, row: usize) -> i32 {
        let Some(o) = self.nodes.get(row).map(|n| n.output) else {
            return -1;
        };
        match usize::try_from(o).ok().and_then(|k| self.nodes.get(k)) {
            Some(d) if o as usize != row && !is_folder(d.kind) => o,
            _ => -1,
        }
    }

    /// The row whose sound keys this insert, or -1.
    pub(crate) fn key(&self, row: usize, ins: &EnginePlugin) -> i32 {
        let by = ins.sidechain.filter(|_| ins.run_by == RunBy::Backline);
        match by.and_then(|id| self.by_id.get(&id)) {
            Some(&k) if k != row => k as i32,
            _ => -1,
        }
    }
}

static NO_LANES: RowLanes = RowLanes::NONE;

/// The key of a strip's own control. A plugin's settings go by its `uid`
/// instead.
fn control_key(strip: Strip, target: &LaneTarget) -> Key {
    bl_edit::writer::control_key(strip, target)
}
