//! Parts of one Alternate or Version brought into another (ADR-0015, point
//! 6): what the document needs for it. `bl_edit::bring` puts it together.
//!
//! Nothing is merged: what comes over is written as ordinary edits. Where a
//! clip here isn't what comes over, it's taken out of the way and given back
//! as [`Aside`], to be kept as a take (a recording) or muted (notes), so both
//! can be heard. What's the same on both sides stays as it is, and so does
//! everything outside the part.

use crate::changes::SongTime;
use crate::clips::{check, container_clip_id, read_clip, write_clip, write_new_clip};
use crate::compare::{clip_parts, Both};
use crate::layout::JOIN_CROSSFADE_MS;
use crate::takes::take_maps;
use crate::{
    notes, Clip, ClipId, Fade, FadeShape, ModelError, NodeId, NodeKind, NodeSnapshot, Project,
    ProjectSnapshot, Result, Section, SectionId, Take, TakeId, TempoMap, Version, MAX_TAKES,
};
use loro::{LoroList, LoroMap, ValueOrContainer};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Which track of the song a track was brought from, in the other one.
pub(crate) const ORIGIN: &str = "origin";

/// Which track here is which there. Tracks keep their ids on both sides of a
/// fork; one that was brought over has a new one, and knows what it was.
#[derive(Debug, Clone, Default)]
pub struct Kin(HashMap<NodeId, NodeId>);

/// The id a track had where it was made.
fn root(n: &NodeSnapshot) -> NodeId {
    n.origin.unwrap_or(n.id)
}

fn one_kind(a: NodeKind, b: NodeKind) -> bool {
    a == b || (a.is_scope() && b.is_scope())
}

impl Kin {
    /// Every track of `there` that `here` has too.
    pub fn of(here: &ProjectSnapshot, there: &ProjectSnapshot) -> Kin {
        let ours = here.walk();
        let by_id: HashMap<NodeId, &NodeSnapshot> = ours.iter().map(|(_, n)| (n.id, *n)).collect();
        let mut by_root: HashMap<NodeId, &NodeSnapshot> = HashMap::new();
        for (_, n) in &ours {
            by_root.entry(root(n)).or_insert(n);
        }
        let theirs = there.walk();
        let mut kin = HashMap::with_capacity(theirs.len());
        let mut taken: HashSet<NodeId> = HashSet::new();
        // The same id first: only what's left goes by where it's from.
        for (_, n) in &theirs {
            if by_id.get(&n.id).is_some_and(|o| one_kind(o.kind, n.kind)) && taken.insert(n.id) {
                kin.insert(n.id, n.id);
            }
        }
        for (_, n) in &theirs {
            if kin.contains_key(&n.id) {
                continue;
            }
            let own = by_root.get(&root(n)).filter(|o| one_kind(o.kind, n.kind));
            if let Some(o) = own.filter(|o| taken.insert(o.id)) {
                kin.insert(n.id, o.id);
            }
        }
        Kin(kin)
    }

    /// The track here that is that one there.
    pub fn here(&self, there: NodeId) -> Option<NodeId> {
        self.0.get(&there).copied()
    }

    pub fn add(&mut self, there: NodeId, here: NodeId) {
        self.0.insert(there, here);
    }
}

/// A stretch of the other song, in grains, and where it goes here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Passage {
    pub from: i64,
    pub to: i64,
    pub at: i64,
    /// As far as this song is cleared for it: the same length, or more.
    pub until: i64,
}

impl Passage {
    /// The same stretch in both.
    pub fn same(from: i64, to: i64) -> Passage {
        Passage {
            from,
            to,
            at: from,
            until: to,
        }
    }
}

/// What was here and isn't what came over.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Aside(Vec<Clip>);

impl Aside {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// How what was set aside is kept.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kept {
    pub take: Option<TakeId>,
    /// Clips that are on the track still, muted.
    pub muted: usize,
}

/// Takes that came over: which each of them is here.
pub type TakeIds = HashMap<TakeId, TakeId>;

/// A clip less than this past an edge isn't cut there. About a millisecond.
fn sliver(map: &TempoMap) -> i64 {
    i64::from(map.rate() / 1_000).max(1)
}

fn join(map: &TempoMap) -> i64 {
    ((f64::from(map.rate()) * JOIN_CROSSFADE_MS / 1000.0).round() as i64).max(1)
}

fn joined(map: &TempoMap) -> Fade {
    Fade::new(join(map), FadeShape::Convex)
}

/// Cut at a grain of the song that's heard at the sample `at`.
fn cut(c: &Clip, grain: i64, at: i64, map: &TempoMap) -> (Clip, Clip) {
    let at = at.clamp(c.start + 1, (c.end() - 1).max(c.start + 1));
    match c.place {
        Some(p) => c.split_at_grain(grain.clamp(p.at + 1, (p.end() - 1).max(p.at + 1)), at, map),
        None => c.split_at(at, map),
    }
}

/// A clip that isn't where it was, on its way in.
struct Coming {
    /// As it is in the other song, brought to its place here: whole.
    whole: Clip,
    /// The part of it that comes over.
    part: Clip,
}

/// From one song's time to another's.
struct Way<'a> {
    theirs: &'a Arc<TempoMap>,
    ours: &'a Arc<TempoMap>,
    /// Clips here have a musical place.
    musical: bool,
    from: i64,
    at: i64,
}

impl Way<'_> {
    /// Can come out before the song's start: not a clip then, but still to be
    /// compared with one.
    fn carry(&self, c: &Clip) -> Clip {
        let mut c = c.clone();
        if !self.musical || c.own_time.is_some() {
            let by = self.ours.grain_sample(self.at) - self.theirs.grain_sample(self.from);
            c.start = c.start.saturating_add(by);
            return c;
        }
        if c.place.is_none() {
            c.settle_in(self.theirs, true);
        }
        if let Some(p) = &mut c.place {
            p.at = p.at.saturating_add(self.at - self.from);
        }
        c.sit(self.ours);
        c
    }
}

fn alike(a: &Clip, b: &Clip, map: &Arc<TempoMap>) -> bool {
    let maps = Both::new(map, map);
    a.start == b.start && a.length == b.length && clip_parts(a, b, &maps).is_empty()
}

/// Which of `new` are here already and can stay: one that's put in goes on
/// top, so nothing that stays may belong over it.
fn stay(new: &[Coming], have: &[(usize, Clip)], map: &Arc<TempoMap>) -> HashMap<usize, usize> {
    let mut at: HashMap<i64, Vec<usize>> = HashMap::with_capacity(have.len());
    for (k, (_, c)) in have.iter().enumerate() {
        at.entry(c.start).or_default().push(k);
    }
    let mut used = vec![false; have.len()];
    let mut same: Vec<Option<usize>> = Vec::with_capacity(new.len());
    for n in new {
        let near = |c: &Clip| at.get(&c.start).map_or(&[][..], |l| l);
        let is = |c: &Clip| {
            let mut there = near(c).iter().copied();
            there.find(|&k| !used[k] && alike(&have[k].1, c, map))
        };
        let k = is(&n.whole).or_else(|| is(&n.part));
        if let Some(k) = k {
            used[k] = true;
        }
        same.push(k);
    }
    let mut order: Vec<usize> = (0..new.len()).collect();
    order.sort_by_key(|&i| new[i].part.start);
    let mut out = HashMap::new();
    let mut pile: Vec<usize> = Vec::new();
    let mut end = i64::MIN;
    let mut settle = |pile: &mut Vec<usize>| {
        // Bottom to top as they are there; `new` is in that order. What's
        // here stays as far up as it's the same: the rest goes on top of it.
        pile.sort_unstable();
        let on_top = |k: usize| (have[k].1.layer, have[k].1.start);
        let mut below = None;
        for &i in pile.iter() {
            let Some(k) = same[i].filter(|&k| below.is_none_or(|b| b <= on_top(k))) else {
                break;
            };
            below = Some(on_top(k));
            out.insert(i, k);
        }
        pile.clear();
    };
    for i in order {
        if new[i].part.start >= end {
            settle(&mut pile);
        }
        end = end.max(new[i].part.end());
        pile.push(i);
    }
    settle(&mut pile);
    out
}

/// The clips of a list that can be read, with where each is.
fn read(list: &LoroList, time: &SongTime) -> Vec<(usize, Clip)> {
    let one = |i: usize| match list.get(i) {
        Some(ValueOrContainer::Container(loro::Container::Map(m))) => {
            Some((i, read_clip(&m, time)?))
        }
        _ => None,
    };
    (0..list.len()).filter_map(one).collect()
}

fn new_map(list: &LoroList, at: usize, c: &Clip, id: Option<&ClipId>) -> Result<()> {
    check(c)?;
    let m = list.insert_container(at, LoroMap::new())?;
    let id = id.cloned().unwrap_or_else(|| container_clip_id(&m));
    m.insert("id", id.0.as_str())?;
    write_new_clip(&m, c)?;
    notes::write_all_notes(&m, &c.notes)
}

impl Project {
    /// Keep the song as it is as a Version by itself, before something that
    /// takes a lot of it away. It's no step of its own for Undo.
    pub fn keep_before(&mut self, name: &str, now_ms: i64) -> Result<Version> {
        self.keep_version_as(name, now_ms, true, true)
    }

    /// Take such a Version away again: nothing came of it.
    pub fn drop_kept(&mut self, id: &str) -> Result<()> {
        let versions = self.doc().get_map("versions");
        if versions.get(id).is_some() {
            versions.delete(id)?;
        }
        self.next_edit_is_setup();
        self.doc().commit();
        Ok(())
    }

    /// Run `f`, which brings something from `theirs`, as one undo step. If it
    /// fails the song is as it was.
    pub fn bringing<T>(
        &mut self,
        theirs: &ProjectSnapshot,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let time = self.song_time();
        if theirs.tempo.rate() != time.map.rate() {
            return Err(ModelError::Invalid(format!(
                "that song is at {} Hz and this one at {} Hz: nothing can be brought from one to the other",
                theirs.tempo.rate(),
                time.map.rate()
            )));
        }
        let placed = |n: &NodeSnapshot| n.every_clip().any(|c| c.place.is_some());
        let plain = time.before.is_none()
            && theirs.tempo.tempos() == time.map.tempos()
            && !theirs.walk().iter().any(|(_, n)| placed(n));
        if plain || time.recorded {
            return self.together(f);
        }
        // As for an arrangement: the clips learn their bars first, a step of
        // its own that's undone with the other.
        self.undo.start_joined();
        let ready = self.together(|p| p.remember_clips());
        let learnt = ready.is_ok();
        let out = ready.and_then(|()| self.together(f));
        self.undo.end_joined();
        if out.is_err() && learnt {
            self.undo()?;
        }
        out
    }

    /// Make a track of the other song here: its kind and name, and which it
    /// was. `at` is its place among its neighbours.
    pub fn bring_node(
        &mut self,
        n: &NodeSnapshot,
        parent: Option<NodeId>,
        at: usize,
    ) -> Result<NodeId> {
        let id = self.add_node(parent, n.kind, &n.name)?;
        self.meta(id)?
            .insert(ORIGIN, root(n).to_string().as_str())?;
        self.move_node(id, parent, Some(at))?;
        Ok(id)
    }

    /// The takes this track doesn't have, from the other song. Gives which
    /// each of them is here, and how many there was no room for.
    pub fn bring_takes(
        &mut self,
        track: NodeId,
        theirs: &ProjectSnapshot,
        takes: &[Take],
    ) -> Result<(TakeIds, usize)> {
        self.doc().commit();
        let time = self.song_time();
        let meta = self.meta(track)?;
        let have = take_maps(&meta);
        let mut room = MAX_TAKES.saturating_sub(have.len());
        let way = Way {
            theirs: &theirs.tempo,
            ours: &time.map,
            musical: time.before.is_some(),
            from: 0,
            at: 0,
        };
        let known: HashMap<&TakeId, Take> = have
            .iter()
            .filter_map(|(id, m)| Some((id, crate::takes::read_take(id.clone(), m, &time)?)))
            .collect();
        let sound = |a: &[Clip], b: &[Clip]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| alike(x, y, &time.map))
        };
        let (mut ids, mut left) = (TakeIds::new(), 0);
        for t in takes {
            let clips: Vec<Clip> = t.clips.iter().map(|c| way.carry(c)).collect();
            let same = known.get(&t.id).filter(|k| sound(&k.clips, &clips));
            // One that came over before, under another id.
            let again = || {
                known
                    .values()
                    .find(|k| k.name == t.name && sound(&k.clips, &clips))
            };
            if let Some(k) = same.or_else(again) {
                ids.insert(t.id.clone(), k.id.clone());
                continue;
            }
            if room == 0 {
                left += 1;
                continue;
            }
            room -= 1;
            clips.iter().try_for_each(check)?;
            let own = (!known.contains_key(&t.id) && !self.has_take(&t.id)).then(|| t.id.clone());
            let take = Take {
                clips: clips.into(),
                ..t.clone()
            };
            let id = self.write_take_as(&meta, &take, own)?;
            ids.insert(t.id.clone(), id);
        }
        self.doc().commit();
        Ok((ids, left))
    }

    fn has_take(&self, id: &TakeId) -> bool {
        let snapshot = self.snapshot();
        let any = |(_, n): &(usize, &NodeSnapshot)| n.takes.iter().any(|t| t.id == *id);
        snapshot.walk().iter().any(any)
    }

    /// Every clip's id on every track.
    pub fn clip_ids(&self) -> HashSet<ClipId> {
        let song = self.snapshot();
        let nodes = song.walk().into_iter();
        nodes
            .flat_map(|(_, n)| n.clips.iter().map(|c| c.id.clone()))
            .collect()
    }

    /// Make this track play what `clips` of the other song play in a stretch
    /// of it, or from start to end. Gives how many clips were put in, and
    /// what was here instead ([`Self::keep_aside`] keeps that). `used` is
    /// every clip's id in the song ([`Self::clip_ids`]), read once for all the
    /// tracks. Nothing is committed: that's for whoever has brought them all.
    pub fn bring_clips(
        &mut self,
        track: NodeId,
        theirs: &ProjectSnapshot,
        clips: &[Clip],
        part: Option<Passage>,
        takes: &TakeIds,
        used: &mut HashSet<ClipId>,
    ) -> Result<(usize, Aside)> {
        let kind = self.kind(track)?;
        let time = self.song_time();
        let map = &time.map;
        let list = self.clip_list(track, true)?;
        let way = Way {
            theirs: &theirs.tempo,
            ours: map,
            musical: time.before.is_some(),
            from: part.map_or(0, |p| p.from),
            at: part.map_or(0, |p| p.at),
        };

        let mut order: Vec<&Clip> = clips.iter().collect();
        order.sort_by_key(|c| (c.layer, c.start));
        let new: Vec<Coming> = order
            .into_iter()
            .filter_map(|c| coming(c, &way, part))
            .collect();
        let edges = part.map(|p| (map.grain_sample(p.at), map.grain_sample(p.until)));
        let inside = |c: &Clip| edges.is_none_or(|e| is_in(c, e, sliver(map)));
        let have: Vec<(usize, Clip)> = read(&list, &time)
            .into_iter()
            .filter(|(_, c)| inside(c))
            .collect();
        let same = stay(&new, &have, map);
        let stays: HashSet<usize> = same.values().copied().collect();
        let known_takes: HashSet<TakeId> = take_maps(&self.meta(track)?)
            .into_iter()
            .map(|(id, _)| id)
            .collect();

        // What isn't theirs makes room: the last in the list first.
        let mut aside = Vec::new();
        let covers = |at: i64| {
            let on = |n: &Coming| n.part.start < at && at < n.part.end() && !n.part.muted;
            new.iter().any(on)
        };
        for (k, (index, c)) in have.iter().enumerate().rev() {
            // One that's muted is in nobody's way.
            if stays.contains(&k) || c.muted {
                continue;
            }
            let (left, inner, right) = match (part, edges) {
                (Some(p), Some(e)) => apart(c, (p.at, p.until), e, map),
                _ => (None, c.clone(), None),
            };
            let quiet = |mut c: Clip, end: bool, edge: i64| {
                let own = if end { c.fade_out } else { c.fade_in };
                if !c.is_midi() && own.length == 0 && c.length > join(map) && !covers(edge) {
                    match end {
                        true => c.fade_out = joined(map),
                        false => c.fade_in = joined(map),
                    }
                    c.keep_shape(map);
                }
                c
            };
            let e = edges.unwrap_or_default();
            let left = left.map(|c| quiet(c, true, e.0));
            let right = right.map(|c| quiet(c, false, e.1));
            if let (Some(_), Some(r)) = (&left, &right) {
                new_map(&list, index + 1, r, None)?;
            }
            match left.or(right) {
                Some(rest) => {
                    if let Some(ValueOrContainer::Container(loro::Container::Map(m))) =
                        list.get(*index)
                    {
                        write_clip(&m, &rest)?;
                    }
                }
                None => {
                    list.delete(*index, 1)?;
                    used.remove(&c.id);
                }
            }
            if !new.iter().any(|n| alike(&n.part, &inner, map)) {
                aside.push(inner);
            }
        }
        aside.reverse();

        let mut put = 0;
        for (i, n) in new.iter().enumerate() {
            if same.contains_key(&i) {
                continue;
            }
            let mut c = n.part.clone();
            if kind == NodeKind::AudioTrack && c.asset.is_empty() {
                continue; // it can't play there either
            }
            c.layer = self.next_layer(track)?;
            c.from_take = c.from_take.and_then(|t| match takes.get(&t) {
                Some(here) => Some(here.clone()),
                None => known_takes.contains(&t).then_some(t),
            });
            let free = !c.id.0.is_empty() && used.insert(c.id.clone());
            new_map(&list, list.len(), &c, free.then_some(&c.id))?;
            put += 1;
        }
        Ok((put, Aside(aside)))
    }

    /// Keep what made way for something that came over: recordings as one
    /// take, `name`, beside the track's others; notes, and recordings there
    /// is no room for among the takes, muted where they were.
    pub fn keep_aside(&mut self, track: NodeId, aside: &Aside, name: &str) -> Result<Kept> {
        let mut out = Kept::default();
        if aside.is_empty() {
            return Ok(out);
        }
        let time = self.song_time();
        let map = &time.map;
        let meta = self.meta(track)?;
        let have: Vec<Take> = take_maps(&meta)
            .into_iter()
            .filter_map(|(id, m)| crate::takes::read_take(id, &m, &time))
            .collect();
        // The take it's an untouched copy of has it.
        let in_take = |c: &Clip| {
            let t = have.iter().find(|t| Some(&t.id) == c.from_take.as_ref());
            t.is_some_and(|t| t.clips.iter().any(|s| alike(s, c, map)))
        };
        let takes = self.kind(track)? == NodeKind::AudioTrack;
        let (audio, notes): (Vec<Clip>, Vec<Clip>) =
            aside.0.iter().cloned().partition(|c| takes && !c.is_midi());
        let audio: Vec<Clip> = audio.into_iter().filter(|c| !in_take(c)).collect();
        let room = have.len() < MAX_TAKES;
        if room && !audio.is_empty() {
            let number = have.iter().map(|t| t.number).max().unwrap_or(0) + 1;
            let take = Take {
                name: name.into(),
                number,
                clips: audio.as_slice().into(),
                ..Default::default()
            };
            out.take = Some(self.write_take(&meta, &take)?);
        }
        let list = self.clip_list(track, true)?;
        let rest = if room { &[][..] } else { &audio[..] };
        for c in rest.iter().chain(&notes) {
            let c = Clip {
                muted: true,
                ..c.clone()
            };
            new_map(&list, list.len(), &c, None)?;
            out.muted += 1;
        }
        Ok(out)
    }

    /// Mark a section that came over. It keeps its id if there's none with it
    /// here, and takes the place of the one that has it.
    pub fn bring_section(&mut self, s: &Section, from: i64, to: i64) -> Result<SectionId> {
        self.doc().commit();
        let mut all = self.sections();
        let new = Section {
            from,
            to,
            ..s.clone()
        };
        if all.contains(&new) {
            return Ok(new.id);
        }
        let known = all.iter().any(|x| x.id == s.id);
        all.retain(|x| x.id != s.id);
        if all.iter().any(|x| x.from < to && from < x.to) {
            return Err(ModelError::Invalid(
                "there's another section at that place".into(),
            ));
        }
        if !known && all.len() >= crate::MAX_SECTIONS {
            return Err(ModelError::Invalid(format!(
                "a song holds at most {} sections",
                crate::MAX_SECTIONS
            )));
        }
        self.write_section(&new)?;
        self.doc().commit();
        Ok(new.id)
    }
}

/// Whether a clip has more than a splinter in a stretch (samples).
fn is_in(c: &Clip, (from, to): (i64, i64), least: i64) -> bool {
    let both = c.end().min(to) - c.start.max(from);
    both > least || (both > 0 && c.start >= from && c.end() <= to)
}

/// What a clip of the other song is here, if it's in the part at all. Where
/// it's cut, a recording goes on for as long as a join takes, so that it
/// meets what's beside it in a crossfade, and inside it's all theirs.
fn coming(c: &Clip, way: &Way, part: Option<Passage>) -> Option<Coming> {
    let whole = way.carry(c);
    let Some(p) = part else {
        return Some(Coming {
            part: whole.clone(),
            whole,
        });
    };
    let map = way.theirs;
    let (from, to) = (map.grain_sample(p.from), map.grain_sample(p.to));
    let least = sliver(map);
    if !is_in(c, (from, to), least) {
        return None;
    }
    let reach = if c.is_midi() { 0 } else { join(map) };
    let room = way.ours.grain_sample(p.at) >= reach && from >= reach;
    let mut x = c.clone();
    let start = from - if room { reach } else { 0 };
    if x.start < start && start < x.end() {
        let grain = if room && reach > 0 {
            map.grain_at(start)
        } else {
            p.from
        };
        x = cut(&x, grain, start, map).1;
        if room && reach > 0 {
            x.fade_in = joined(map);
            x.keep_shape(map);
        }
    }
    let end = to.saturating_add(reach);
    if x.start < end && end < x.end() {
        let grain = if reach > 0 { map.grain_at(end) } else { p.to };
        x = cut(&x, grain, end, map).0;
        if reach > 0 {
            x.fade_out = joined(map);
            x.keep_shape(map);
        }
    }
    let mut part = way.carry(&x);
    // One that keeps its seconds can reach further here, in a faster song.
    let ends = way.ours.grain_sample(p.until);
    if part.own_time.is_some() && part.end() > ends + reach.max(least) {
        if ends - part.start <= least {
            return None;
        }
        part = part.split_at(ends + reach, way.ours).0;
        if reach > 0 {
            part.fade_out = joined(way.ours);
        }
    }
    (part.start >= 0).then_some(Coming { whole, part })
}

/// A clip here in what's before a stretch, in it and after it.
fn apart(
    c: &Clip,
    grains: (i64, i64),
    (from, to): (i64, i64),
    map: &TempoMap,
) -> (Option<Clip>, Clip, Option<Clip>) {
    let least = sliver(map);
    let (mut left, mut inner, mut right) = (None, c.clone(), None);
    if from - inner.start > least {
        let (l, r) = cut(&inner, grains.0, from, map);
        (left, inner) = (Some(l), r);
    }
    if inner.end() - to > least {
        let (l, r) = cut(&inner, grains.1, to, map);
        (inner, right) = (l, Some(r));
    }
    (left, inner, right)
}

#[cfg(test)]
mod tests;
