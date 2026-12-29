//! What an edit changes in the engine (ADR-0010): [`plan`] compares the song
//! the engine has with the one it should have and lists the steps between
//! them; the engine's side only carries them out.
//!
//! Every comparison takes its struct apart field by field: a new field
//! doesn't compile until someone has decided what it changes.

use crate::copies::asset_of;
use crate::dress;
use crate::lanes::{same_curve, Place, RowLanes};
use crate::song::EngineSong;
use crate::tree::is_plain_folder;
use crate::types::{
    ClipChange, EngineClip, EngineModulator, EngineNode, EngineNote, EnginePlugin, EngineSend,
    EngineSettings, Plan, RunBy, Step, StepKind,
};
use bl_model::NodeKind;
use std::collections::HashMap;
use std::sync::Arc;

/// The master, where a step names a row.
pub(crate) const MASTER: i32 = -1;

pub(crate) fn same_strip(a: &RowLanes, b: &RowLanes) -> bool {
    a.strip()
        .into_iter()
        .zip(b.strip())
        .all(|(a, b)| same_curve(a, b))
}

// ---- what is the same --------------------------------------------------------

/// Whether the plugin playing `a` can go on as `b`: the same plugin, moved
/// by the same modulators. Anything else that differs is a value on it.
fn same_plugin(a: &EnginePlugin, b: &EnginePlugin) -> bool {
    let EnginePlugin {
        kind,
        bypass: _,
        values,
        run_by,
        gain_match: _,
        delta: _,
        mix: _,
        state: _,
        sidechain: _,
        uid: _, // matched before this is asked
        modulators,
    } = b;
    a.kind == *kind
        && a.run_by == *run_by
        && a.values.len() == values.len()
        && same_modulators(&a.modulators, modulators)
}

fn same_modulators(a: &[EngineModulator], b: &[EngineModulator]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            let EngineModulator {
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
fn same_values(a: &EnginePlugin, b: &EnginePlugin) -> bool {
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
fn starts_fresh(old: &EnginePlugin, new: &EnginePlugin, crossed: bool) -> bool {
    crossed && new.state.is_empty() && (new.run_by == RunBy::Installed || !old.state.is_empty())
}

/// Which old insert each new one goes on as (-1: a new plugin). An insert
/// keeps its id as it moves; in songs from before ids, its kind and which of
/// that kind it is stand in.
/// `crossed`: the new ones are another Alternate's (see [`starts_fresh`]).
pub(crate) fn keep_inserts(old: &[EnginePlugin], new: &[EnginePlugin], crossed: bool) -> Vec<i32> {
    let keys = |list: &[EnginePlugin]| {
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
pub(crate) fn playing_fx(n: &EngineNode) -> Vec<&EnginePlugin> {
    n.midi_fx.iter().filter(|f| !f.bypass).collect()
}

fn same_fx_kinds(a: &EngineNode, b: &EngineNode) -> bool {
    let (a, b) = (playing_fx(a), playing_fx(b));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(a, b)| a.kind == b.kind && a.values.len() == b.values.len())
}

pub(crate) fn instrument_of(n: &EngineNode) -> Option<&EnginePlugin> {
    (n.active && n.kind == NodeKind::InstrumentTrack)
        .then(|| n.instrument.first())
        .flatten()
}

/// Whether the instrument goes on, and the MIDI FX before it (which play
/// inside a stock instrument, and as a plugin of their own before others).
pub(crate) fn keep_instrument(old: &EngineNode, new: &EngineNode, crossed: bool) -> (bool, bool) {
    match (instrument_of(old), instrument_of(new)) {
        (None, None) => (true, true),
        (Some(a), Some(b)) => {
            let fx = same_fx_kinds(old, new);
            let same = same_plugin(a, b) && !starts_fresh(a, b, crossed);
            (same && (fx || b.run_by != RunBy::Backline), fx)
        }
        _ => (false, false),
    }
}

/// The inserts the engine makes: none on a track that's off, none on a
/// plain folder, which carries no audio.
pub fn inserts_of(n: &EngineNode) -> &[EnginePlugin] {
    if n.active && !is_plain_folder(n.kind) {
        &n.inserts
    } else {
        &[]
    }
}

pub(crate) fn sends_of(n: &EngineNode) -> &[EngineSend] {
    if n.active {
        &n.sends
    } else {
        &[]
    }
}

pub(crate) fn same_note(a: &EngineNote, b: &EngineNote) -> bool {
    let EngineNote {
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
pub(crate) fn clip_changes(a: &EngineClip, b: &EngineClip) -> (bool, bool, bool) {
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
fn has_part(c: &EngineClip) -> bool {
    (c.fade_in > 0 && c.fade_in_part != dress::WHOLE)
        || (c.fade_out > 0 && c.fade_out_part != dress::WHOLE)
}

pub(crate) fn same_clip(a: &EngineClip, b: &EngineClip) -> bool {
    !clip_changes(a, b).2
}

/// Each new clip: the old one it goes on as, and what of it changed. A clip
/// that didn't change is always recognised, wherever it is in the list, so
/// what's playing on an edited track plays on.
///
/// A clip heard at the playhead whose sound was made anew (at
/// another tempo, or well where a quick copy stood in) goes on in the new
/// file, which Tracktion blends into; a new clip would start with a click.
fn change_clips(old: &[EngineClip], new: &[EngineClip], playhead: i64) -> Vec<ClipChange> {
    let mut out: Vec<ClipChange> = new
        .iter()
        .map(|n| ClipChange {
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
    let take = |out: &mut ClipChange, o: usize, n: &EngineClip, same: bool| {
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
        *out = ClipChange {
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
    let here = |c: &EngineClip| c.start <= playhead && playhead < c.start.saturating_add(c.length);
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

fn step(what: StepKind, row: i32) -> Step {
    Step {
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
pub fn plan(old: &EngineSong, new: &EngineSong) -> Plan {
    let why = why_full(old, new);
    if why.is_empty() {
        return compare(old, new);
    }
    Plan {
        full: true,
        why: why.into(),
        ..compare(&EngineSong::blank(), new)
    }
}

fn compare(old: &EngineSong, new: &EngineSong) -> Plan {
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
            steps.push(Step {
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
                steps.push(Step {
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
    Plan {
        full: false,
        why: String::new(),
        from,
        steps,
    }
}

/// Make the new tracks and put the kept ones in order, moving as few as
/// possible. In engine order: a track's parent and the sibling before it are
/// in place when its step comes.
fn place(old: &EngineSong, new: &EngineSong, from: &[i32], steps: &mut Vec<Step>) {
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
            steps.push(Step {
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
    steps: &mut Vec<Step>,
) -> bool {
    let row = i as i32;
    let at = new.copies.as_ref().map_or(0, |c| c.0.playhead_at());
    let n = &new.nodes[i];
    let Some(o) = was else {
        // Add made the track with its name, fader and switches.
        steps.push(Step {
            keep: vec![-1; inserts_of(n).len()],
            keep_sends: vec![-1; sends_of(n).len()],
            ..step(StepKind::Chain, row)
        });
        if !new.clips_of(i).is_empty() {
            steps.push(Step {
                clips: change_clips(&[], new.clips_of(i), at),
                ..step(StepKind::Clips, row)
            });
        }
        return true;
    };
    let a = &old.nodes[o];
    let (was_lanes, lanes) = (old.lanes_of(o as i32), new.lanes_of(row));
    let EngineNode {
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
        s.nodes.get(r).map(|n| n.id)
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
        steps.push(Step {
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
            steps.push(Step {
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
                // Hands are noted for the track it goes to, whatever its bus.
                || id_at(old, was_sends[k].to) != id_at(new, sends[s].to)
            {
                steps.push(Step {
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
            steps.push(Step {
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
        steps.push(Step {
            clips: change_clips(old.clips_of(o), new.clips_of(i), at),
            ..step(StepKind::Clips, row)
        });
    }
    plugins
}

/// A send goes on as the next old one on the same side of the fader; its bus
/// and level are values. One past the last bus isn't made, so it can't.
fn keep_sends(old: (&[EngineSend], &[i32]), new: (&[EngineSend], &[i32])) -> Vec<i32> {
    let mut next = 0;
    new.0
        .iter()
        .zip(new.1)
        .map(|(n, bus)| {
            let EngineSend {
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

fn master_steps(old: &EngineSong, new: &EngineSong, steps: &mut Vec<Step>) -> bool {
    let EngineSettings {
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
        steps.push(Step {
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
            steps.push(Step {
                slot: s as i32,
                lanes: moved,
                ..step(StepKind::Insert, MASTER)
            });
        }
    }
    plugins
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
