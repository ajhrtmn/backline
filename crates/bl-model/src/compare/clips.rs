//! What's different about clips: over all tracks at once, since they go from
//! one to another, and in musical time where they follow the song.

use super::{Both, Change, ClipChange, ClipOn, ClipPart, Index, Owner, What};
use crate::{Clip, NodeId, NodeSnapshot, ProjectSnapshot, Take, TempoMap};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// Clips that lie on each other are looked at in pairs: at most so many. A
/// song with more has them in heaps nobody could see through.
const MOST_PAIRS: usize = 2_000_000;

impl Clip {
    /// This clip as it would be if its song went from one tempo map to
    /// another: on its bars if it follows the song, else at its seconds.
    pub fn carried(&self, from: &Arc<TempoMap>, to: &Arc<TempoMap>) -> Clip {
        if self.own_time.is_some() || Arc::ptr_eq(from, to) || from == to {
            return self.clone();
        }
        let mut c = musical(self, from);
        c.sit(to);
        c
    }
}

/// With its musical place, also in a song that has only had one tempo and
/// so keeps none.
fn musical(c: &Clip, map: &Arc<TempoMap>) -> Clip {
    let mut c = c.clone();
    if c.place.is_none() {
        c.settle_in(map, true);
    }
    c
}

/// The two clips' places, lengths, fades and gain lines in one count:
/// samples, or grains where either has a musical place.
fn counted(a: &Clip, b: &Clip, maps: &Both<&Arc<TempoMap>>) -> Both<Clip> {
    match (a.own_time, b.own_time) {
        (Some(_), Some(_)) => Both::new(a.clone(), b.clone()),
        (None, None) if a.place.is_none() && b.place.is_none() => Both::new(a.clone(), b.clone()),
        (None, None) => {
            let lane = |c: &Clip, map| musical(c, map).lane().unwrap_or_default();
            Both::new(lane(a, maps.a), lane(b, maps.b))
        }
        // One of them stopped following: what it would be if the other had.
        (None, Some(_)) => Both::new(on_its_own(a, b, maps.a, maps.b), b.clone()),
        (Some(_), None) => Both::new(a.clone(), on_its_own(b, a, maps.b, maps.a)),
    }
}

/// `c`, which follows the song at `map`, keeping its own time from here on.
/// It's where `other` is if that's where its bar is on either map.
fn on_its_own(c: &Clip, other: &Clip, map: &Arc<TempoMap>, there: &TempoMap) -> Clip {
    let mut own = c.clone();
    own.keep_own_time(map);
    if there.grain_sample(c.grains(map).0) == other.start {
        own.start = other.start;
    }
    own
}

/// What's different between a clip and itself. `None`: its number in the
/// pile and no more, or something that's nothing about it.
pub(crate) fn parts(a: &Clip, b: &Clip, maps: &Both<&Arc<TempoMap>>) -> Vec<ClipPart> {
    let Clip {
        id: _,
        asset,
        start: _, // counted, with all of its shape
        length: _,
        offset: _,
        gain_db,
        fade_in: _,
        fade_out: _,
        gain_points: _,
        notes,
        muted,
        colour,
        layer: _, // `piles`
        stretch,
        repeat: _,
        place: _, // what the count is made from
        shape: _,
        recorded,
        own_time,
        from_take: _, // changes nothing about it
        patches,
    } = a;
    let c = counted(a, b, maps);
    let (x, y) = (&c.a, &c.b);
    let mut out = Vec::new();
    let mut add = |differs: bool, part| {
        if differs {
            out.push(part);
        }
    };
    let end = |c: &Clip| c.start.saturating_add(c.length);
    let (start, ends) = (x.start != y.start, end(x) != end(y));
    let long = x.length != y.length;
    // Grains of two tempos are rounded apart; nobody trims by one.
    add(start && !long, ClipPart::Place);
    add(start && long, ClipPart::Start);
    add(ends && long, ClipPart::End);
    let file = *asset != b.asset;
    add(file, ClipPart::File);
    // A recording that didn't say its tempo and now does is still the same.
    let tempo = matches!((recorded, &b.recorded), (Some(r), Some(s)) if r != s);
    let speed = *stretch != b.stretch || tempo;
    add(speed, ClipPart::Speed);
    add(*patches != b.patches, ClipPart::Patches);
    // Trimmed at the start, it begins as much later in its source.
    let origin = |c: &Clip| c.start.saturating_sub(c.offset);
    let slid = match long && start {
        true => origin(x) != origin(y),
        false => x.offset != y.offset,
    };
    let looped = x.repeat != y.repeat;
    add(slid && !file && !speed && !looped, ClipPart::Slip);
    add(looped && !speed, ClipPart::Loop);
    add(*own_time != b.own_time, ClipPart::OwnTime);
    add(*notes != b.notes, ClipPart::Notes);
    add(*muted != b.muted, ClipPart::Muted);
    add(*gain_db != b.gain_db, ClipPart::Gain);
    // Kept from the clip's start: trimming that moves them all, and
    // stretching spreads them.
    let by = if start && long { y.start - x.start } else { 0 };
    let same_line = x.gain_points.len() == y.gain_points.len()
        && x.gain_points
            .iter()
            .zip(&y.gain_points)
            .all(|(p, q)| p.db == q.db && (speed || p.at == q.at.saturating_add(by)));
    add(!same_line, ClipPart::GainLine);
    let same_fade = |p: &crate::Fade, q: &crate::Fade| {
        p == q
            || (speed
                && (p.shape, p.part) == (q.shape, q.part)
                && (p.length == 0) == (q.length == 0))
    };
    add(!same_fade(&x.fade_in, &y.fade_in), ClipPart::FadeIn);
    add(!same_fade(&x.fade_out, &y.fade_out), ClipPart::FadeOut);
    add(*colour != b.colour, ClipPart::Colour);
    out
}

/// Whether nothing about two takes is different.
pub(super) fn same_take(songs: &Both<&ProjectSnapshot>, a: &Take, b: &Take) -> bool {
    let Take {
        id: _,
        name,
        pass,
        colour,
        number,
        aside,
        clips,
    } = a;
    let maps = Both::new(&songs.a.tempo, &songs.b.tempo);
    let same = |(x, y): (&Clip, &Clip)| {
        x == y || (x.id == y.id && x.layer == y.layer && parts(x, y, &maps).is_empty())
    };
    *name == b.name
        && (*pass, *colour, *number, *aside) == (b.pass, b.colour, b.number, b.aside)
        && clips.len() == b.clips.len()
        && (Arc::ptr_eq(clips, &b.clips) || clips.iter().zip(b.clips.iter()).all(same))
}

/// A track without its children, nor the clips that are in the other song
/// too: those went from one track to another.
pub(super) fn without_travellers(n: &NodeSnapshot, elsewhere: &Index) -> NodeSnapshot {
    let stays = |c: &&Clip| !elsewhere.clips.contains(&*c.id.0);
    let clips = if n.clips.iter().all(|c| stays(&c)) {
        n.clips.clone()
    } else {
        n.clips.iter().filter(stays).cloned().collect()
    };
    NodeSnapshot {
        clips,
        children: Vec::new(),
        ..bare(n)
    }
}

/// A copy without its children, which aren't copied first either.
fn bare(n: &NodeSnapshot) -> NodeSnapshot {
    NodeSnapshot {
        id: n.id,
        kind: n.kind,
        name: n.name.clone(),
        fader_db: n.fader_db,
        pan: n.pan,
        mute: n.mute,
        solo: n.solo,
        mono: n.mono,
        active: n.active,
        meter_pre: n.meter_pre,
        hidden: n.hidden,
        armed: n.armed,
        monitor: n.monitor,
        input: n.input,
        output: n.output,
        sends: n.sends.clone(),
        inserts: n.inserts.clone(),
        instrument: n.instrument.clone(),
        midi_fx: n.midi_fx.clone(),
        clips: Arc::default(),
        takes: n.takes.clone(),
        lanes: n.lanes.clone(),
        children: Vec::new(),
        frozen: n.frozen.clone(),
        origin: n.origin,
    }
}

type On<'a> = (NodeId, &'a Clip);

/// The clips of the tracks whose clips may be different.
fn listed<'a>(of: &Index<'a>, other: &Index<'a>) -> Vec<On<'a>> {
    let mut out = Vec::new();
    for id in &of.order {
        let Some(n) = of.at.get(id).map(|s| s.node) else {
            continue;
        };
        let there = other.at.get(id).map(|s| s.node);
        if there.is_some_and(|o| Arc::ptr_eq(&o.clips, &n.clips)) {
            continue;
        }
        out.extend(n.clips.iter().map(|c| (*id, c)));
    }
    out
}

/// Every change of a clip, by the track it's on now, or was on; in the
/// order of time. A clip of a track only one song has is in that track.
pub(super) fn between(
    songs: &Both<&ProjectSnapshot>,
    index: &Both<Index>,
    quiet: &mut Vec<Change>,
) -> HashMap<NodeId, Vec<Change>> {
    let maps = Both::new(&songs.a.tempo, &songs.b.tempo);
    let (a, b) = (listed(&index.a, &index.b), listed(&index.b, &index.a));
    let mut left: HashMap<&str, VecDeque<usize>> = HashMap::with_capacity(a.len());
    for (i, (_, c)) in a.iter().enumerate() {
        left.entry(&c.id.0).or_default().push_back(i);
    }
    let mut gone = vec![true; a.len()];
    let mut found: Vec<(Both<Option<On>>, Vec<ClipPart>)> = Vec::new();
    // In both songs, and as they were but perhaps for their number.
    let mut still: HashMap<NodeId, Vec<Both<&Clip>>> = HashMap::new();
    for y in &b {
        let was = left.get_mut(&*y.1.id.0).and_then(|l| l.pop_front());
        let Some(i) = was else {
            // In a new track it's part of that.
            if index.a.at.contains_key(&y.0) || index.a.clips.contains(&*y.1.id.0) {
                found.push((Both::new(None, Some(*y)), Vec::new()));
            }
            continue;
        };
        gone[i] = false;
        let x = a[i];
        let mut how = Vec::new();
        if x.0 != y.0 {
            how.push(ClipPart::Track);
        }
        if x.1 != y.1 {
            how.extend(parts(x.1, y.1, &maps));
        }
        if how.is_empty() {
            still.entry(y.0).or_default().push(Both::new(x.1, y.1));
        } else {
            found.push((Both::new(Some(x), Some(*y)), how));
        }
    }
    for x in a.iter().zip(gone).filter(|x| x.1).map(|x| x.0) {
        if index.b.at.contains_key(&x.0) || index.b.clips.contains(&*x.1.id.0) {
            found.push((Both::new(Some(*x), None), Vec::new()));
        }
    }
    for (track, all) in still {
        let turned = turned_over(&all);
        for (k, c) in all
            .iter()
            .enumerate()
            .filter(|(_, c)| c.a.layer != c.b.layer)
        {
            let both = Both::new(Some((track, c.a)), Some((track, c.b)));
            if turned.contains(&k) {
                found.push((both, vec![ClipPart::Pile]));
            } else {
                quiet.push(change(both, Vec::new()));
            }
        }
        // The same to anyone, and yet not the same.
        for c in all.iter().filter(|c| c.a.layer == c.b.layer && c.a != c.b) {
            let both = Both::new(Some((track, c.a)), Some((track, c.b)));
            quiet.push(change(both, Vec::new()));
        }
    }
    let at = |x: &Both<Option<On>>| {
        let place = |c: Option<On>, map: &TempoMap| c.map(|c| c.1.grains(map).0);
        place(x.b, maps.b).or(place(x.a, maps.a)).unwrap_or(0)
    };
    let mut found: Vec<_> = found.into_iter().map(|f| (at(&f.0), f)).collect();
    found.sort_by_key(|x| x.0);
    let mut out: HashMap<NodeId, Vec<Change>> = HashMap::new();
    for (_, (both, how)) in found {
        if let Some((track, _)) = both.any() {
            out.entry(*track).or_default().push(change(both, how));
        }
    }
    out
}

fn change(both: Both<Option<On>>, how: Vec<ClipPart>) -> Change {
    let on = both.any().map_or(Owner::Song, |c| Owner::Node(c.0));
    let own = |c: Option<On>| {
        c.map(|(track, clip)| ClipOn {
            track,
            clip: clip.clone(),
        })
    };
    let both = Both::new(own(both.a), own(both.b));
    let what = What::Clip(Box::new(ClipChange { both, how }));
    Change { on, what }
}

/// Of clips that stayed where they were, those that have another number and
/// now lie the other way round with one they overlap.
fn turned_over(all: &[Both<&Clip>]) -> HashSet<usize> {
    let mut out = HashSet::new();
    if all.iter().all(|c| c.a.layer == c.b.layer) {
        return out;
    }
    let mut by_start: Vec<usize> = (0..all.len()).collect();
    by_start.sort_by_key(|k| all[*k].b.start);
    // The top one plays; of two as high, the one that starts later.
    let above = |x: &Clip, y: &Clip| (x.layer, x.start) > (y.layer, y.start);
    let mut pairs = 0;
    for (n, &i) in by_start.iter().enumerate() {
        let x = all[i];
        for &j in &by_start[n + 1..] {
            let y = all[j];
            pairs += 1;
            if y.b.start >= x.b.end() || pairs > MOST_PAIRS {
                break;
            }
            if above(x.a, y.a) != above(x.b, y.b) {
                let changed = |k: &usize| all[*k].a.layer != all[*k].b.layer;
                out.extend([i, j].into_iter().filter(changed));
            }
        }
    }
    out
}
