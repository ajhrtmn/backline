//! What's played (bl-play), in C++'s words. Nothing is decided here.
//!
//! C++ asks for little of a song: the rows its steps are about. So a row or
//! its clips are put in words when they're asked for, and what an edit
//! leaves alone costs nothing.

use crate::ffi::{
    BridgeClip, BridgeClipChange, BridgeInsert, BridgeLine, BridgeMeter, BridgeModulator,
    BridgeNode, BridgeNote, BridgePlan, BridgeSend, BridgeSettings, BridgeStep, BridgeTempo,
    StepKind,
};
use crate::hands::Stamping;
use bl_model::{ClickMode, Strip};
use bl_play::{EngineClip, EngineNode, EnginePlugin, EngineSettings, RunBy, Step};
use std::sync::{Arc, OnceLock};

/// A song as the engine plays it, for C++.
#[derive(Clone, Debug)]
pub struct EngineSong {
    pub(crate) core: bl_play::EngineSong,
    /// Where the hands on its controls are noted; none for a file.
    pub(crate) stamping: Option<Arc<Stamping>>,
    /// All its rows, once something has asked for them together.
    nodes: OnceLock<Vec<BridgeNode>>,
    settings: OnceLock<BridgeSettings>,
}

impl From<bl_play::EngineSong> for EngineSong {
    fn from(core: bl_play::EngineSong) -> EngineSong {
        EngineSong {
            core,
            stamping: None,
            nodes: OnceLock::new(),
            settings: OnceLock::new(),
        }
    }
}

pub(crate) fn engine_song_blank() -> Box<EngineSong> {
    Box::new(bl_play::EngineSong::blank().into())
}

pub(crate) fn engine_plan(old: &EngineSong, new_song: &EngineSong) -> BridgePlan {
    let p = bl_play::plan(&old.core, &new_song.core);
    BridgePlan {
        full: p.full,
        why: p.why,
        from: p.from,
        steps: p.steps.into_iter().map(step).collect(),
    }
}

pub(crate) fn engine_song_during_take(
    old: &EngineSong,
    wanted: &EngineSong,
    recording: &[String],
) -> Box<EngineSong> {
    // A track the song doesn't know isn't being recorded.
    let ids: Vec<_> = recording.iter().filter_map(|r| r.parse().ok()).collect();
    let core = bl_play::during_take(&old.core, &wanted.core, &ids);
    // They come and go with the table of the hands themselves.
    let hands = core.hands.0.is_some();
    let stamping = old.stamping.clone().filter(|_| hands);
    Box::new(EngineSong {
        stamping,
        ..core.into()
    })
}

impl EngineSong {
    pub(crate) fn nodes(&self) -> &Vec<BridgeNode> {
        let all = || self.core.rows().iter().map(node).collect();
        self.nodes.get_or_init(all)
    }
    pub(crate) fn node(&self, row: usize) -> Result<BridgeNode, String> {
        let n = self.core.rows().get(row);
        n.map(node)
            .ok_or_else(|| format!("the song has no row {row}"))
    }
    pub(crate) fn kind(&self, row: usize) -> &str {
        let n = self.core.rows().get(row);
        n.map_or("", |n| crate::kind_str(n.kind))
    }
    pub(crate) fn settings(&self) -> &BridgeSettings {
        self.settings.get_or_init(|| settings(self.core.settings()))
    }
    pub(crate) fn clips(&self, row: usize) -> Vec<BridgeClip> {
        let all = self.core.clips_of(row).iter();
        all.map(|c| clip(0, c)).collect()
    }
    pub(crate) fn lines(&self, row: i32, slot: i32) -> Vec<BridgeLine> {
        let all = bl_play::lines(&self.core, row, usize::try_from(slot).ok());
        let line = |l: bl_play::LaneLine| BridgeLine {
            param: l.param,
            index: l.index,
            times: l.times,
            values: l.values,
        };
        all.into_iter().map(line).collect()
    }
    pub(crate) fn tempo_steps(&self) -> Vec<BridgeTempo> {
        let all = self.core.tempo_steps().into_iter();
        all.map(|t| BridgeTempo {
            beat: t.beat,
            bpm: t.bpm,
            hold: t.hold,
        })
        .collect()
    }
    pub(crate) fn meter_steps(&self) -> Vec<BridgeMeter> {
        let all = self.core.meter_steps().into_iter();
        all.map(|m| BridgeMeter {
            beat: m.beat,
            beats: m.beats,
            unit: m.unit,
        })
        .collect()
    }
    pub(crate) fn note_state(&mut self, node_id: &str, slot: i32, hash: &str) {
        let strip = match node_id {
            "master" => Strip::Master,
            id => match id.parse() {
                Ok(id) => Strip::Node(id),
                Err(_) => return,
            },
        };
        self.core.note_state(strip, slot, hash);
        // Said again with the new name.
        self.nodes.take();
        self.settings.take();
    }
    pub(crate) fn sample_rate(&self) -> u32 {
        self.core.rate()
    }
    pub(crate) fn is_blank(&self) -> bool {
        self.core.is_blank()
    }
    pub(crate) fn alternate(&self) -> &str {
        self.core.alternate()
    }
    pub(crate) fn return_bus(&self, row: usize) -> i32 {
        self.core.return_bus(row)
    }
    pub(crate) fn send_busses(&self, row: usize) -> &[i32] {
        self.core.send_busses(row)
    }
    pub(crate) fn output_row(&self, row: usize) -> i32 {
        self.core.output_row(row)
    }
    pub(crate) fn rides(&self, row: usize, send: usize) -> bool {
        self.core.rides(row, send)
    }
    pub(crate) fn wraps(&self, row: i32, slot: usize) -> bool {
        self.core.wraps(row, slot)
    }
    pub(crate) fn hush_hands(&self) {
        self.core.hush_hands();
    }
    pub(crate) fn waits(&self) -> bool {
        self.core.waits_for_copies()
    }
    pub(crate) fn playhead(&self) -> i64 {
        self.core.playhead_here().unwrap_or(-1)
    }
    pub(crate) fn hands_over(&self) -> i64 {
        self.core.over().unwrap_or(-1)
    }
    pub(crate) fn rough(&self, row: usize) -> bool {
        self.core.is_rough(row)
    }
    pub(crate) fn hurry(&self, row: usize) -> Result<u32, String> {
        self.core.hurry_copies(row).map(|n| n as u32)
    }
}

// ---- in C++'s words -----------------------------------------------------------
// Each takes its struct apart, so a new field doesn't compile until it's said.

pub(crate) fn node(n: &EngineNode) -> BridgeNode {
    let EngineNode {
        id,
        kind,
        name,
        depth,
        parent,
        fader_db,
        pan,
        mute,
        solo,
        silenced,
        armed,
        mono,
        meter_pre,
        active,
        output,
        sends,
        inserts,
        instrument,
        midi_fx,
    } = n;
    let send = |s: &bl_play::EngineSend| BridgeSend {
        to: s.to,
        level_db: s.level_db,
        pre: s.pre,
        on: s.on,
    };
    BridgeNode {
        id: id.to_string(),
        kind: crate::kind_str(*kind).into(),
        name: name.clone(),
        depth: *depth,
        parent: *parent,
        fader_db: *fader_db,
        pan: *pan,
        mute: *mute,
        solo: *solo,
        silenced: *silenced,
        armed: *armed,
        mono: *mono,
        meter_pre: *meter_pre,
        active: *active,
        output: *output,
        sends: sends.iter().map(send).collect(),
        inserts: inserts.iter().map(plugin).collect(),
        instrument: instrument.iter().map(plugin).collect(),
        midi_fx: midi_fx.iter().map(plugin).collect(),
    }
}

fn plugin(p: &EnginePlugin) -> BridgeInsert {
    let EnginePlugin {
        kind,
        bypass,
        values,
        run_by,
        gain_match,
        delta,
        mix,
        state,
        sidechain,
        uid,
        modulators,
    } = p;
    // The engine finds an installed one by its format and name.
    let hosted = bl_dsp::hosted_id(kind);
    let spec = match hosted {
        Some(_) => None,
        None => bl_play::spec_of(kind),
    };
    let host_name = match (hosted, spec.map(|s| s.host)) {
        (Some(h), _) => format!("{}:{}", h.format, h.name),
        (_, Some(bl_dsp::Host::Engine(n) | bl_dsp::Host::External(n))) => n.to_owned(),
        _ => String::new(),
    };
    let modulator = |m: &bl_play::EngineModulator| BridgeModulator {
        kind: m.kind.clone(),
        values: m.values.clone(),
        targets: m.targets.clone(),
        depths: m.depths.clone(),
    };
    BridgeInsert {
        kind: kind.clone(),
        bypass: *bypass,
        values: values.clone(),
        host: match run_by {
            RunBy::Backline => 0,
            RunBy::Engine => 1,
            RunBy::Installed => 2,
            RunBy::Nobody => 3,
        },
        host_name,
        ids: spec.map_or_else(Vec::new, |s| {
            s.params.iter().map(|p| p.id.to_owned()).collect()
        }),
        gain_match: *gain_match,
        delta: *delta,
        mix: *mix,
        state: state.clone(),
        sidechain: sidechain.map(|k| k.to_string()).unwrap_or_default(),
        uid: uid.clone(),
        modulators: modulators.iter().map(modulator).collect(),
    }
}

pub(crate) fn settings(s: &EngineSettings) -> BridgeSettings {
    let EngineSettings {
        key,
        click,
        click_level_db,
        count_in_bars,
        master_mono,
        master_fader_db,
        master_inserts,
        cycle_from,
        cycle_to,
    } = s;
    BridgeSettings {
        key: key.map(|k| k.to_string()).unwrap_or_default(),
        click: match click {
            ClickMode::Off => 0,
            ClickMode::Recording => 1,
            ClickMode::Always => 2,
        },
        click_level_db: *click_level_db,
        count_in_bars: *count_in_bars,
        master_mono: *master_mono,
        master_fader_db: *master_fader_db,
        master_inserts: master_inserts.iter().map(plugin).collect(),
        cycle_from: *cycle_from,
        cycle_to: *cycle_to,
    }
}

/// `node`: the row it's on, where rows' clips are listed together.
pub(crate) fn clip(node: u32, c: &EngineClip) -> BridgeClip {
    let EngineClip {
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
    } = c;
    let note = |n: &bl_play::EngineNote| BridgeNote {
        pitch: n.pitch,
        velocity: n.velocity,
        start_beats: n.start_beats,
        length_beats: n.length_beats,
    };
    BridgeClip {
        node,
        asset: asset.clone(),
        start: *start,
        length: *length,
        offset: *offset,
        loop_start: *loop_start,
        loop_length: *loop_length,
        gain_db: *gain_db,
        fade_in: *fade_in,
        fade_in_shape: fade_in_shape.as_str().into(),
        fade_out: *fade_out,
        fade_out_shape: fade_out_shape.as_str().into(),
        fade_in_part: *fade_in_part,
        fade_out_part: *fade_out_part,
        notes: notes.iter().map(note).collect(),
        gain_line: gain_line.clone(),
        gain_line_step: *gain_line_step,
        gain_line_origin: *gain_line_origin,
    }
}

fn step(s: Step) -> BridgeStep {
    use bl_play::StepKind as Kind;
    let Step {
        what,
        row,
        slot,
        other,
        after,
        keep,
        keep_sends,
        keep_instrument,
        keep_midi_fx,
        lanes,
        clips,
    } = s;
    let change = |c: bl_play::ClipChange| BridgeClipChange {
        from: c.from,
        same: c.same,
        placed: c.placed,
        line: c.line,
        file: c.file,
        notes_at: c.notes_at,
        notes_out: c.notes_out,
        notes_in: c.notes_in,
    };
    BridgeStep {
        what: match what {
            Kind::Tempo => StepKind::Tempo,
            Kind::Remove => StepKind::Remove,
            Kind::Add => StepKind::Add,
            Kind::Move => StepKind::Move,
            Kind::Name => StepKind::Name,
            Kind::Fader => StepKind::Fader,
            Kind::Switches => StepKind::Switches,
            Kind::Chain => StepKind::Chain,
            Kind::Insert => StepKind::Insert,
            Kind::Instrument => StepKind::Instrument,
            Kind::Send => StepKind::Send,
            Kind::Output => StepKind::Output,
            Kind::Key => StepKind::Key,
            Kind::Clips => StepKind::Clips,
            Kind::Click => StepKind::Click,
            Kind::ClickLevel => StepKind::ClickLevel,
            Kind::CountIn => StepKind::CountIn,
            Kind::Cycle => StepKind::Cycle,
            Kind::PluginsOn => StepKind::PluginsOn,
        },
        row,
        slot,
        other,
        after,
        keep,
        keep_sends,
        keep_instrument,
        keep_midi_fx,
        lanes,
        clips: clips.into_iter().map(change).collect(),
    }
}
