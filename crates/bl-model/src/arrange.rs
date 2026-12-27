//! The song put in another order (M6 piece 10): stretches of it moved,
//! copied or left out, and empty time put in, with everything on the
//! timeline.
//!
//! An [`Arrangement`] says which stretches of the song as it is now come
//! after each other, in ticks. Everything in a stretch keeps its place in it.
//! What reaches across an edge is cut there, as a split does, and the cut is
//! remembered: when both sides lie beside each other again it heals, so a
//! section moved and moved back leaves the song as it was. Only what an
//! arrangement cut itself is healed, never a cut you made.
//!
//! [`OnTimeline`] is the list of what has a place in the song, and
//! [`on_timeline`] goes through every field of a song to say which it is: a
//! new field doesn't compile until it's decided. `bl_edit::sections` goes
//! through that list to move it all, since a lane can only be cut by someone
//! who knows its setting's law.

use crate::changes::SongTime;
use crate::{
    quarters, Meter, MeterChange, ModelError, NodeSnapshot, Project, ProjectSnapshot, Result,
    Section, SongSettings, Take, TempoChange, TempoId, TempoMap, GRAINS_PER_TICK, MAX_CHANGES,
    MAX_METER_BAR, MAX_TICK, TICKS_PER_QUARTER,
};
use std::collections::HashSet;
use std::sync::Arc;

mod clips;

/// The longest a song may get, in seconds: 24 hours.
const LONGEST_S: f64 = 24.0 * 3600.0;

/// Everything that has a place in the song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OnTimeline {
    /// With their fades, gain lines, loops and notes.
    Clips,
    Takes,
    /// Of tracks, buses and the master.
    Lanes,
    Tempo,
    Meters,
    Sections,
    /// The cycle and the punch. They're where you work, not part of the
    /// music: they stay where they are, as they do when you undo.
    Ranges,
    /// A freeze is one file from the song's start. It can't be cut; it knows
    /// by itself that it no longer fits, and fits again when all is back.
    Freezes,
}

impl OnTimeline {
    /// In the order they're moved: the clips while the old tempo is there.
    pub const ALL: [OnTimeline; 8] = [
        OnTimeline::Clips,
        OnTimeline::Takes,
        OnTimeline::Lanes,
        OnTimeline::Tempo,
        OnTimeline::Meters,
        OnTimeline::Sections,
        OnTimeline::Ranges,
        OnTimeline::Freezes,
    ];
}

/// Which kinds of timeline data a song has. Every field is named here: a new
/// one stops this from compiling until somebody has said whether it has a
/// place in the song, and so has to move with a section.
pub fn on_timeline(s: &ProjectSnapshot) -> Vec<OnTimeline> {
    let mut out = Vec::new();
    let mut has = |kind, any: bool| {
        if any && !out.contains(&kind) {
            out.push(kind);
        }
    };
    let ProjectSnapshot {
        title: _,
        sample_rate: _,
        tempo,
        settings,
        master_lanes,
        master_inserts: _,
        sections,
        roots: _, // below, with what's in them
    } = s;
    has(OnTimeline::Tempo, !tempo.one_tempo());
    has(OnTimeline::Meters, tempo.meters().len() > 1);
    has(OnTimeline::Lanes, !master_lanes.is_empty());
    has(OnTimeline::Sections, !sections.is_empty());
    let SongSettings {
        meter: _, // the tempo map has it
        key: _,
        click: _,
        click_level_db: _,
        count_in_bars: _,
        master_mono: _,
        master_fader_db: _,
        loudness_target: _,
        scale_lock: _,
        cycle,
        punch,
        pre_roll_bars: _,
        post_roll_bars: _,
    } = settings;
    has(OnTimeline::Ranges, cycle.is_some() || punch.is_some());
    for (_, n) in s.walk() {
        let NodeSnapshot {
            id: _,
            kind: _,
            name: _,
            fader_db: _,
            pan: _,
            mute: _,
            solo: _,
            mono: _,
            active: _,
            meter_pre: _,
            hidden: _,
            armed: _,
            monitor: _,
            input: _,
            output: _,
            sends: _,
            inserts: _,
            instrument: _,
            midi_fx: _,
            clips,
            takes,
            lanes,
            children: _,
            frozen,
            origin: _,
        } = n;
        has(OnTimeline::Clips, !clips.is_empty());
        has(OnTimeline::Lanes, !lanes.is_empty());
        has(OnTimeline::Freezes, frozen.is_some());
        for t in takes.iter() {
            let Take {
                id: _,
                name: _,
                pass: _,
                colour: _,
                number: _,
                aside: _,
                clips,
            } = t;
            has(OnTimeline::Takes, !clips.is_empty());
        }
    }
    out.sort();
    out
}

/// A part of the new order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// What's from `from` to just before `to` in the song as it is (ticks);
    /// [`Block::END`] is everything after.
    Old { from: i64, to: i64 },
    /// So many ticks with nothing in them.
    Empty { length: i64 },
}

impl Block {
    pub const END: i64 = i64::MAX;
}

/// Where a part comes to lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landing {
    /// Which stretch of the old song it is, in ticks (the end can be
    /// [`Block::END`]); `None` for empty time.
    pub of: Option<(i64, i64)>,
    /// Where it starts now.
    pub at: i64,
    /// It's there a second time: a copy.
    pub copy: bool,
}

/// A new order for a song, worked out and ready to be put in.
#[derive(Debug, Clone)]
pub struct Arrangement {
    landings: Vec<Landing>,
    /// The song before.
    song: ProjectSnapshot,
    time: SongTime,
    tempos: Vec<TempoChange>,
    /// The change the song will start with, if one was moved there.
    starts_with: Option<TempoId>,
    /// And whether an arrangement put it there.
    meters: Vec<(MeterChange, bool)>,
    /// The tempo map as it will be.
    map: Arc<TempoMap>,
}

fn no(why: impl Into<String>) -> ModelError {
    ModelError::Invalid(why.into())
}

fn no_room() -> ModelError {
    no("there's no room for that: a song is at most 24 hours long")
}

/// Ids of what an arrangement put in where it cut start with this.
const SEAM: &str = "s";

/// The bar that starts at this very tick.
fn bar_at(map: &TempoMap, tick: i64) -> Option<i64> {
    let b = map.bar_beat(quarters(tick));
    (b.beat == 1 && b.part < 1e-6).then_some(b.bar)
}

fn bar_ticks(m: Meter) -> i64 {
    (m.quarters() * TICKS_PER_QUARTER as f64).round() as i64
}

/// Parts that lie beside each other anyway are one, and each is given its
/// place.
fn land(blocks: &[Block]) -> Result<Vec<Landing>> {
    let mut parts: Vec<Block> = Vec::new();
    for b in blocks {
        match (*b, parts.last_mut()) {
            (Block::Old { from, to }, _) if from < 0 || to < from => {
                return Err(no("that isn't a stretch of the song"));
            }
            (Block::Empty { length }, _) if !(0..=MAX_TICK).contains(&length) => {
                return Err(no_room());
            }
            (Block::Old { from, to }, _) if from == to => {}
            (Block::Empty { length: 0 }, _) => {}
            (Block::Old { from, to }, Some(Block::Old { to: end, .. })) if *end == from => {
                *end = to;
            }
            (b, _) => parts.push(b),
        }
    }
    if parts.is_empty() {
        return Err(no("a song goes on to its end, once"));
    }
    let mut out: Vec<Landing> = Vec::with_capacity(parts.len());
    let mut at = 0i64;
    for (n, b) in parts.iter().enumerate() {
        let (of, length) = match *b {
            Block::Empty { length } => (None, length),
            Block::Old { from, to } => (Some((from, to)), to - from),
        };
        let open = matches!(b, Block::Old { to, .. } if *to == Block::END);
        if open != (n + 1 == parts.len()) {
            return Err(no("a song goes on to its end, once"));
        }
        let over = |l: &Landing| match (l.of, of) {
            (Some(a), Some(b)) => a.0 < b.1 && b.0 < a.1,
            _ => false,
        };
        let copy = out.iter().any(over);
        out.push(Landing { of, at, copy });
        at = if open { at } else { at.saturating_add(length) };
        if at > MAX_TICK {
            return Err(no_room());
        }
    }
    Ok(out)
}

/// Whether two tempos are one, but for the last digits.
fn same_bpm(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

fn along(p: &TempoChange, n: &TempoChange, at: i64) -> f64 {
    p.bpm + (n.bpm - p.bpm) * (at - p.at) as f64 / (n.at - p.at) as f64
}

/// Whether the tempo is the same everywhere without `f`. A ramp that goes
/// nowhere does say something: somebody asked for it.
fn says_nothing(p: &TempoChange, f: &TempoChange, n: Option<&TempoChange>) -> bool {
    let Some(n) = n else {
        return !f.ramp && same_bpm(p.bpm, f.bpm);
    };
    let goes_level = same_bpm(n.bpm, f.bpm);
    if f.ramp && goes_level {
        return false;
    }
    if p.ramp {
        let on = f.ramp || goes_level || n.at == f.at + 1;
        on && same_bpm(along(p, n, f.at), f.bpm)
    } else {
        (!f.ramp || goes_level) && same_bpm(p.bpm, f.bpm)
    }
}

fn is_seam(id: &TempoId) -> bool {
    !id.is_start() && id.0.starts_with(SEAM)
}

/// The tempo changes in the new order. An empty id is a new one's, and
/// [`SEAM`] by itself one's that only holds what a cut left.
/// `starts_with` is the one the song starts with, and comes back as the one
/// it will.
fn arrange_tempos(
    map: &TempoMap,
    starts_with: &mut Option<TempoId>,
    landings: &[Landing],
) -> Vec<TempoChange> {
    let mut all = map.tempos().to_vec();
    if all.len() < 2 && starts_with.is_none() {
        return all;
    }
    if let (Some(first), Some(id)) = (all.first_mut(), starts_with.take()) {
        first.id = id;
    }
    let seam = |at: i64, bpm: f64, ramp: bool| TempoChange {
        id: TempoId(SEAM.into()),
        at,
        bpm,
        ramp,
    };
    // The change in force at a place, and what the tempo is there if nothing
    // else changes it.
    let active = |t: i64| all.partition_point(|e| e.at <= t).max(1) - 1;
    let from = |i: usize, t: i64| match all.get(i + 1) {
        Some(n) if all[i].ramp => along(&all[i], n, t),
        _ => all[i].bpm,
    };
    let mut out: Vec<TempoChange> = Vec::with_capacity(all.len() + 2 * landings.len());
    let mut left = all[0].bpm;
    let mut landed: HashSet<&TempoId> = HashSet::new();
    for l in landings {
        let Some((x, y)) = l.of else {
            out.push(seam(l.at, left, false));
            continue;
        };
        let by = l.at - x;
        let first = all.partition_point(|e| e.at < x);
        let last = all.partition_point(|e| e.at < y);
        if all.get(first).is_none_or(|e| e.at != x) {
            let i = active(x);
            let bpm = from(i, x);
            let climbs = all.get(i + 1).is_some_and(|n| !same_bpm(n.bpm, bpm));
            out.push(seam(l.at, bpm, all[i].ramp && climbs));
        }
        for e in &all[first..last] {
            let copy = l.copy && landed.contains(&e.id);
            landed.insert(&e.id);
            let id = match (copy, e.id.is_start() || is_seam(&e.id)) {
                (false, false) => e.id.0.clone(),
                (true, false) => String::new(),
                // One that's there already keeps its name.
                (false, true) if !e.id.is_start() => e.id.0.clone(),
                _ => SEAM.into(),
            };
            out.push(TempoChange {
                id: TempoId(id),
                at: e.at + by,
                ..e.clone()
            });
        }
        if y == Block::END {
            break;
        }
        // A ramp that's cut goes as far as it came, and no further.
        let i = active(y - 1);
        left = from(i, y);
        if all[i].ramp && all[i].at < y - 1 && y > x {
            let end = y - 1 + by;
            if out.last().is_some_and(|e| e.at < end) {
                out.push(seam(end, from(i, y - 1), false));
            }
        }
    }
    if let Some(first) = out.first_mut() {
        let own = !is_seam(&first.id) && !first.id.is_start() && !first.id.0.is_empty();
        *starts_with = own.then(|| first.id.clone());
        first.id = TempoId::start();
    }
    let mut i = 1;
    while i < out.len() {
        if is_seam(&out[i].id) && says_nothing(&out[i - 1], &out[i], out.get(i + 1)) {
            out.remove(i);
            i = (i - 1).max(1);
        } else {
            i += 1;
        }
    }
    out
}

/// The meter changes in the new order, counted in its bars. `seams` are the
/// bars where an arrangement put the ones there are.
fn arrange_meters(
    map: &TempoMap,
    seams: &[i64],
    landings: &[Landing],
) -> Result<Vec<(MeterChange, bool)>> {
    let all = map.meters();
    let on_bars = || {
        let edges = landings.iter().filter_map(|l| l.of);
        edges.into_iter().all(|(x, _)| bar_at(map, x).is_some())
    };
    if all.len() < 2 && (seams.contains(&1) || !on_bars()) {
        return Ok(all.iter().map(|m| (*m, seams.contains(&m.bar))).collect());
    }
    let bar_of = |tick| {
        bar_at(map, tick).ok_or_else(|| {
            no("the meter changes in this song, so it can only be cut where a bar starts: put the section's ends on bars first")
        })
    };
    let mut out: Vec<(MeterChange, bool)> = Vec::new();
    let mut bar = 1i64;
    let mut meter = all[0].meter;
    for l in landings {
        let Some((x, y)) = l.of else {
            let next = landings.iter().find(|n| n.at > l.at).map_or(l.at, |n| n.at);
            let (long, one) = (next - l.at, bar_ticks(meter));
            if one < 1 || long % one != 0 {
                return Err(no(
                    "the meter changes in this song, so empty time has to be whole bars",
                ));
            }
            out.push((MeterChange { bar, meter }, true));
            bar += long / one;
            continue;
        };
        let (a, b) = (
            bar_of(x)?,
            if y == Block::END {
                i64::MAX
            } else {
                bar_of(y)?
            },
        );
        let here = all.iter().filter(|m| (a..b).contains(&m.bar));
        if !all.iter().any(|m| m.bar == a) {
            let meter = map.meter_of_bar(a);
            out.push((MeterChange { bar, meter }, true));
        }
        for m in here {
            let to = bar.saturating_add(m.bar - a);
            let put_in = seams.contains(&m.bar);
            out.push((
                MeterChange {
                    bar: to,
                    meter: m.meter,
                },
                put_in,
            ));
        }
        meter = out.last().map_or(meter, |m| m.0.meter);
        bar = if y == Block::END { bar } else { bar + b - a };
    }
    let mut kept: Vec<(MeterChange, bool)> = Vec::with_capacity(out.len());
    for m in out {
        let same = kept.last().is_some_and(|k| k.0.meter == m.0.meter);
        if !(m.1 && same) {
            kept.push(m);
        }
    }
    Ok(kept)
}

/// The furthest anything in the song reaches, in ticks and in samples.
fn furthest(s: &ProjectSnapshot) -> (i64, i64) {
    let mut sample = 0;
    let mut grain = 0;
    for (_, n) in s.walk() {
        sample = n.every_clip().map(|c| c.end()).fold(sample, i64::max);
        let points = n.lanes.iter().filter_map(|l| l.points.last());
        grain = points.map(|p| p.at).fold(grain, i64::max);
    }
    let points = s.master_lanes.iter().filter_map(|l| l.points.last());
    grain = points.map(|p| p.at).fold(grain, i64::max);
    let tick = [
        s.tempo.grain_at(sample) / GRAINS_PER_TICK,
        grain / GRAINS_PER_TICK,
        s.sections.last().map_or(0, |x| x.to),
        s.tempo.tempos().last().map_or(0, |t| t.at),
    ];
    let tick = tick.into_iter().max().unwrap_or(0);
    (tick, s.tempo.sample(quarters(tick)))
}

impl Arrangement {
    pub fn landings(&self) -> &[Landing] {
        &self.landings
    }

    /// The song as it was.
    pub fn song(&self) -> &ProjectSnapshot {
        &self.song
    }

    /// The tempo map as it will be.
    pub fn map(&self) -> &Arc<TempoMap> {
        &self.map
    }

    fn same_time(&self) -> bool {
        Arc::ptr_eq(&self.map, &self.time.map)
    }
}

impl Project {
    /// What putting the song in this order comes to. An error says why it
    /// can't be, and nothing has changed.
    pub fn arrangement(&self, blocks: &[Block]) -> Result<Arrangement> {
        let landings = land(blocks)?;
        let song = self.snapshot();
        let time = self.song_time();
        let old = &time.map;
        let added = landings.last().and_then(|l| Some(l.at - l.of?.0));
        if let Some(added) = added.filter(|a| *a > 0) {
            let (tick, sample) = furthest(&song);
            let slow = old.steps().map(|s| s.bpm).fold(f64::INFINITY, f64::min);
            let more = quarters(added) * 60.0 / slow;
            let long = sample as f64 / f64::from(song.sample_rate) + more;
            if tick.saturating_add(added) > MAX_TICK || long > LONGEST_S {
                return Err(no_room());
            }
        }
        let mut starts_with = self.starts_with();
        let mut tempos = arrange_tempos(old, &mut starts_with, &landings);
        let meters = arrange_meters(old, &self.meter_seams(), &landings)?;
        if tempos.len() > MAX_CHANGES.max(old.tempos().len())
            || meters.len() > MAX_CHANGES.max(old.meters().len())
        {
            return Err(no(format!(
                "a song holds at most {MAX_CHANGES} tempo or meter changes"
            )));
        }
        if meters.last().is_some_and(|m| m.0.bar > MAX_METER_BAR) {
            return Err(no_room());
        }
        let mut fresh = self.fresh_ids(SEAM, tempos.len());
        let mut copied = self.fresh_ids("t", tempos.len());
        for t in &mut tempos {
            if t.id.0 == SEAM {
                t.id.0 = fresh.next().unwrap_or_default();
            } else if t.id.0.is_empty() {
                t.id.0 = copied.next().unwrap_or_default();
            }
        }
        let new = TempoMap::new(
            old.rate(),
            tempos.clone(),
            meters.iter().map(|m| m.0).collect(),
        );
        let map = if new == **old {
            old.clone()
        } else {
            Arc::new(new)
        };
        Ok(Arrangement {
            landings,
            song,
            time,
            tempos,
            starts_with,
            meters,
            map,
        })
    }

    /// Put an arrangement in, as one undo step: `f` goes through
    /// [`OnTimeline::ALL`].
    pub fn arrange<T>(
        &mut self,
        a: &Arrangement,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        // Clips from before they could be stretched learn their tempo first:
        // a step of its own, undone with the other, since one of them may be
        // healed away.
        if a.time.before.is_none() || a.time.recorded {
            return self.together(f);
        }
        self.undo.start_joined();
        let ready = self.together(|p| p.remember_clips());
        let out = ready.and_then(|()| self.together(f));
        self.undo.end_joined();
        if out.is_err() && self.song_time().recorded {
            self.undo()?;
        }
        out
    }

    /// The tempo changes in the arrangement's order.
    pub fn arrange_tempo(&mut self, a: &Arrangement) -> Result<()> {
        if !a.same_time() {
            self.set_tempos(a.time.map.tempos(), &a.tempos, a.starts_with.as_ref())?;
        }
        Ok(())
    }

    /// The meter changes likewise.
    pub fn arrange_meters(&mut self, a: &Arrangement) -> Result<()> {
        if !a.same_time() {
            self.set_meters(a.time.map.meters(), &a.meters)?;
        }
        Ok(())
    }

    /// The sections likewise.
    pub fn arrange_sections(&mut self, a: &Arrangement) -> Result<()> {
        let was = &a.song.sections;
        let mut now: Vec<Section> = Vec::with_capacity(was.len() + 1);
        for l in &a.landings {
            let Some((x, y)) = l.of else { continue };
            for s in was.iter().filter(|s| s.from < y && x < s.to) {
                let known = now.iter().any(|n| n.id == s.id);
                now.push(Section {
                    id: if known {
                        Default::default()
                    } else {
                        s.id.clone()
                    },
                    from: s.from.max(x) - x + l.at,
                    to: s.to.min(y) - x + l.at,
                    ..s.clone()
                });
            }
        }
        if now.len() > crate::sections::MAX_SECTIONS.max(was.len()) {
            return Err(no(format!(
                "a song holds at most {} sections",
                crate::sections::MAX_SECTIONS
            )));
        }
        self.set_sections(&now)
    }
}

#[cfg(test)]
mod tests;
