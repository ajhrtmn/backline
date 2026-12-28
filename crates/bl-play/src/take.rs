//! What may change in the engine while a take is being recorded.

use crate::song::{EngineSong, RowClips};
use crate::steps::{keep_inserts, keep_instrument, same_strip, MASTER};
use crate::types::{EngineNode, EnginePlugin, EngineSend};
use bl_model::NodeId;

/// The part of `wanted` that can go into the engine while `recording` (node
/// ids) are being recorded; the rest waits for the take to end. Values, and
/// clips on tracks that aren't recording. Whatever makes, moves or takes away
/// a track or a plugin, or changes a route, waits: Tracktion must not lose
/// the track a take is going into, and new delay in the graph would move the
/// sound the player plays to.
pub fn during_take(old: &EngineSong, wanted: &EngineSong, recording: &[NodeId]) -> EngineSong {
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
fn same_places(old: &[EnginePlugin], new: &[EnginePlugin]) -> bool {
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
fn same_sends(old: &EngineSong, a: &EngineNode, new: &EngineSong, b: &EngineNode) -> bool {
    let to = |s: &'_ EngineSong, x: &EngineSend| {
        let node = usize::try_from(x.to).ok().and_then(|n| s.nodes.get(n));
        node.map(|n| n.id)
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
fn values_from(list: &mut [EnginePlugin], new: &[EnginePlugin], paired: impl Fn(usize) -> bool) {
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
