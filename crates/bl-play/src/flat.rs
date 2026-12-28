//! The song, laid flat: every node with its plugins, routes and lanes, and
//! where its clips come from.

use crate::clips::engine_clips;
use crate::copies::Want;
use crate::plugins::engine_plugin;
use crate::song::{ClipSource, EngineSong};
use crate::types::{EngineClip, EngineNode, EngineNote, EngineSend, EngineSettings};
use crate::{lanes, tree};
use bl_model::{Clip, Insert, NodeId, NodeKind, NodeSnapshot, ProjectSnapshot, TakeId, TempoMap};
use std::collections::HashMap;

/// Takes heard in place of their tracks' playlists.
pub type Listening = HashMap<NodeId, TakeId>;

/// Every node, where its clips come from, and which of its lanes play.
pub type Flat = (Vec<EngineNode>, Vec<ClipSource>, Vec<Vec<lanes::Played>>);

/// Whether a take of it, or of anything in it, is listened to.
fn hears_a_take(listening: &Listening, n: &NodeSnapshot) -> bool {
    let inside = |c| hears_a_take(listening, c);
    !listening.is_empty() && (listening.contains_key(&n.id) || n.children.iter().any(inside))
}

/// Every node as the engine needs it, depth first, and where its clips
/// come from.
pub fn flatten(s: &ProjectSnapshot, listening: &Listening) -> Flat {
    #[allow(clippy::too_many_arguments)] // it calls itself, and nothing else does
    fn go(
        listening: &Listening,
        snap: &ProjectSnapshot,
        n: &NodeSnapshot,
        depth: u32,
        parent: i32,
        parents_on: bool,
        nodes: &mut Vec<EngineNode>,
        sources: &mut Vec<ClipSource>,
    ) {
        let me = nodes.len() as u32;
        let on = n.on(parents_on);
        // A fresh freeze plays its file instead of its clips and
        // plugins (all baked in); an out-of-date one plays live.
        let take = listening.get(&n.id);
        let take = take.and_then(|id| n.takes.iter().find(|t| t.id == *id));
        let frozen = n
            .frozen
            .as_ref()
            .filter(|_| !hears_a_take(listening, n) && bl_model::freeze::is_fresh(snap, n));
        let live = frozen.is_none();
        nodes.push(EngineNode {
            id: n.id,
            // A frozen stack is one track, and what's in it is off.
            kind: if live { n.kind } else { NodeKind::AudioTrack },
            name: n.name.clone(),
            depth,
            parent,
            fader_db: n.fader_db,
            pan: n.pan,
            mute: n.mute,
            solo: n.solo,
            silenced: false, // once they're all here
            armed: n.armed,
            mono: n.mono && live,
            meter_pre: n.meter_pre,
            active: on,
            output: -1,
            sends: Vec::new(),
            inserts: n
                .inserts
                .iter()
                .filter(|_| live)
                .map(engine_plugin)
                .collect(),
            instrument: n
                .instrument
                .iter()
                .filter(|_| live)
                .map(engine_plugin)
                .collect(),
            midi_fx: n
                .midi_fx
                .iter()
                .filter(|_| live)
                .map(engine_plugin)
                .collect(),
        });
        sources.push(ClipSource {
            clips: take.map_or(&n.clips, |t| &t.clips).clone(),
            on,
            frozen: frozen.map(|f| (f.asset.clone(), f.length)),
        });
        for ch in &n.children {
            go(
                listening,
                snap,
                ch,
                depth + 1,
                me as i32,
                on && live,
                nodes,
                sources,
            );
        }
    }
    let (mut nodes, mut sources) = (Vec::new(), Vec::new());
    for r in &s.roots {
        go(listening, s, r, 0, -1, true, &mut nodes, &mut sources);
    }
    for (n, silenced) in nodes.iter_mut().zip(bl_model::silenced(s)) {
        n.silenced = silenced;
    }
    // Routing by index; a route to a bus that no longer exists is dropped.
    let index: HashMap<NodeId, i32> = (0..).zip(&nodes).map(|(i, n)| (n.id, i)).collect();
    let by_id: HashMap<NodeId, &NodeSnapshot> =
        s.walk().into_iter().map(|(_, n)| (n.id, n)).collect();
    let mut played = Vec::with_capacity(nodes.len());
    for (n, source) in nodes.iter_mut().zip(&sources) {
        played.push(Vec::new());
        let Some(m) = by_id.get(&n.id) else {
            continue;
        };
        if let bl_model::Output::Bus(b) = m.output {
            let there = by_id.get(&b).filter(|x| bl_model::can_go(m.kind, x.kind));
            n.output = there.map_or(-1, |_| index.get(&b).copied().unwrap_or(-1));
        }
        n.sends = m
            .sends
            .iter()
            .filter_map(|x| {
                Some(EngineSend {
                    to: *index.get(&x.to)?,
                    level_db: x.level_db,
                    pre: x.pre,
                    on: x.on,
                })
            })
            .collect();
        if m.lanes.is_empty() {
            continue;
        }
        // What a freeze has baked in doesn't move again.
        let live = source.frozen.is_none();
        let there = m.sends.iter().map(|x| x.to);
        let list = lanes::played(
            &m.lanes,
            if live { &m.inserts } else { &[] },
            m.instrument.as_ref().filter(|_| live),
            m.midi_fx.iter().filter(|f| live && !f.bypass),
            &there
                .filter(|to| index.contains_key(to))
                .collect::<Vec<_>>(),
        );
        // A lane that says when it's muted has the switch's place.
        n.mute &= !list.iter().any(|l| l.place == lanes::Place::Mute);
        if let Some(p) = played.last_mut() {
            *p = list;
        }
    }
    tree::mute_with_folders(&mut nodes);
    tree::empty_stacks_are_busses(&mut nodes);
    (nodes, sources, played)
}

/// A song as the engine plays it. What `last` already worked out is shared;
/// stretched clips still need their copies (`EngineSong::dress`).
///
/// `cycle` is the one it can play, in samples; 0 to 0 for none.
pub fn song_from(
    s: &ProjectSnapshot,
    master_inserts: &[Insert],
    cycle: (i64, i64),
    listening: &Listening,
    last: &EngineSong,
) -> EngineSong {
    let (nodes, sources, played) = flatten(s, listening);
    let master = lanes::played(
        &s.master_lanes,
        master_inserts,
        None,
        std::iter::empty(),
        &[],
    );
    EngineSong::new(
        settings_of(s, master_inserts, cycle),
        s.tempo.clone(),
        nodes,
        sources,
        (played, master),
        last,
    )
}

/// What is the whole song's.
pub fn settings_of(
    s: &ProjectSnapshot,
    master_inserts: &[Insert],
    cycle: (i64, i64),
) -> EngineSettings {
    let st = s.settings;
    EngineSettings {
        key: st.key,
        click: st.click,
        click_level_db: st.click_level_db,
        count_in_bars: st.count_in_bars as u32,
        master_inserts: master_inserts.iter().map(engine_plugin).collect(),
        master_mono: st.master_mono,
        master_fader_db: st.master_fader_db,
        cycle_from: cycle.0,
        cycle_to: cycle.1,
    }
}

/// One track's clips as the engine plays them.
pub fn source_clips(s: &ClipSource, map: &TempoMap) -> (Vec<EngineClip>, Vec<Want>) {
    if !s.on {
        return Default::default();
    }
    if let Some((asset, length)) = &s.frozen {
        let c = Clip {
            asset: asset.clone(),
            start: 0,
            length: *length,
            ..Default::default()
        };
        return engine_clips(&[c], map);
    }
    engine_clips(&s.clips, map)
}

/// A model clip as the engine takes it.
pub fn engine_clip(c: &Clip) -> EngineClip {
    let line = c.gain_table();
    EngineClip {
        gain_line: line.gains,
        gain_line_step: line.step,
        gain_line_origin: line.origin,
        asset: c.asset.clone(),
        start: c.start,
        length: c.length,
        offset: c.offset,
        loop_start: 0,
        loop_length: 0,
        gain_db: c.gain_db,
        fade_in: c.fade_in.length,
        fade_in_shape: c.fade_in.shape,
        fade_out: c.fade_out.length,
        fade_out_shape: c.fade_out.shape,
        fade_in_part: c.fade_in.span(),
        fade_out_part: c.fade_out.span(),
        notes: c
            .notes
            .iter()
            .map(|n| EngineNote {
                pitch: n.pitch,
                velocity: n.velocity,
                start_beats: n.start as f64 / bl_model::TICKS_PER_QUARTER as f64,
                length_beats: n.length as f64 / bl_model::TICKS_PER_QUARTER as f64,
            })
            .collect(),
    }
}
