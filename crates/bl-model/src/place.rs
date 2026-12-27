//! Where a clip is in musical time (ADR-0011). A clip that follows the song
//! keeps its bars: its place is stored in quarter notes, and its samples are
//! worked out through the tempo map when the song is read. A clip that keeps
//! its own time stays at its samples, as every clip did before tempo maps.
//!
//! Edits still arrive in samples (a drag, a typed time). They are turned
//! into musical time once, here, and only for the edge that was moved, so
//! nothing creeps however often a clip or the tempo is changed.
//!
//! A following clip is musical all through: its offset, loop, fades and gain
//! line too. So whatever is done to a clip in samples is done to a following
//! one in grains, by the same code, on its *lane*: the clip counted in
//! grains. An audio clip's sound is stretched to go with it (`course.rs`).

use crate::clips::GainPoint;
use crate::recorded::Recorded;
use crate::tempo::{grain_quarters, to_grain};
use crate::{limits, Clip, Edge, Fade, Note, Repeat, TempoMap, GRAINS_PER_TICK, TICKS_PER_QUARTER};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A following clip's place, in grains (see [`crate::GRAINS_PER_TICK`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub at: i64,
    pub length: i64,
    /// From its content's start to its own.
    pub offset: i64,
    /// The stretch of its content that repeats.
    pub repeat: Repeat,
}

/// A following clip's fades and gain line, in grains from its start (the
/// fade-out's from its end). Only kept for a clip that has any.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    fade_in: i64,
    fade_out: i64,
    points: Vec<GainPoint>,
}

impl Place {
    pub fn end(&self) -> i64 {
        self.at.saturating_add(self.length)
    }
}

/// A fade with everything but its length.
fn unsized_fade(f: &Fade) -> Fade {
    Fade { length: 0, ..*f }
}

const NOTHING_LEFT: &str = "that trim would leave nothing of the clip";

impl Clip {
    /// Holds notes rather than a file.
    pub fn is_midi(&self) -> bool {
        self.asset.is_empty()
    }

    /// The clip counted in grains, if it follows the song.
    pub(crate) fn lane(&self) -> Option<Clip> {
        let mut l = self.place?.lane();
        (l.fade_in, l.fade_out) = (unsized_fade(&self.fade_in), unsized_fade(&self.fade_out));
        if let Some(s) = &self.shape {
            (l.fade_in.length, l.fade_out.length) = (s.fade_in, s.fade_out);
            l.gain_points.clone_from(&s.points);
        }
        Some(l)
    }

    /// Follow the song at this lane, and be at the samples that gives.
    pub(crate) fn set_lane(&mut self, l: &Clip, map: &TempoMap) {
        self.place = Some(Place::of_lane(l));
        self.shape = Shape::of_lane(l);
        (self.fade_in, self.fade_out) = (l.fade_in, l.fade_out);
        self.sit(map);
    }

    /// The lane its samples say.
    pub(crate) fn lane_from_samples(&self, map: &TempoMap) -> Clip {
        let at = map.grain_at(self.start);
        let end = map.grain_at(self.end());
        let origin = self.start.saturating_sub(self.offset);
        let grain = |s: i64| map.grain_at(origin.saturating_add(s));
        let from = grain(0);
        let mut l = Clip {
            start: at,
            length: (end - at).max(1),
            offset: (at - from).max(0),
            fade_in: self.fade_in,
            fade_out: self.fade_out,
            ..Clip::default()
        };
        if self.is_looped() {
            l.repeat.from = (grain(self.repeat.from) - from).max(0);
            l.repeat.length = (grain(self.repeat.end()) - from - l.repeat.from).max(1);
        }
        let fade_ends = self.start.saturating_add(self.fade_in.length);
        l.fade_in.length = (map.grain_at(fade_ends) - at).max(0);
        l.fade_out.length = self.fade_out_grains(end, map);
        let point = |p: &GainPoint| GainPoint {
            at: map.grain_at(self.start.saturating_add(p.at)) - at,
            db: p.db,
        };
        l.gain_points = self.gain_points.iter().map(point).collect();
        l.mend();
        l
    }

    fn fade_out_grains(&self, end: i64, map: &TempoMap) -> i64 {
        let from = self.end().saturating_sub(self.fade_out.length);
        (end - map.grain_at(from)).max(0)
    }

    /// Work its samples out again from its musical place, if it has one.
    pub(crate) fn sit(&mut self, map: &TempoMap) {
        let Some(p) = self.place else { return };
        self.start = map.grain_sample(p.at).max(0);
        self.length = (map.grain_sample(p.end()) - self.start).max(1);
        let from = p.at - p.offset;
        let origin = map.grain_sample(from);
        self.offset = (self.start - origin).max(0);
        self.repeat = Repeat::default();
        if p.repeat.length > 0 {
            let sample = |g: i64| map.grain_sample(from + g) - origin;
            let r = &mut self.repeat;
            r.from = sample(p.repeat.from).clamp(0, self.offset);
            r.length = (sample(p.repeat.end()) - r.from).max(self.offset - r.from + 1);
        }
        self.sit_shape(p, map);
    }

    fn sit_shape(&mut self, p: Place, map: &TempoMap) {
        (self.fade_in.length, self.fade_out.length) = (0, 0);
        self.gain_points.clear();
        let Some(s) = &self.shape else { return };
        let (start, end) = (self.start, self.end());
        let after = |g: i64| (map.grain_sample(p.at.saturating_add(g)) - start).max(0);
        let point = |q: &GainPoint| GainPoint {
            at: map.grain_sample(p.at.saturating_add(q.at)) - start,
            db: q.db,
        };
        self.fade_in.length = after(s.fade_in);
        self.gain_points = s.points.iter().map(point).collect();
        let out = map.grain_sample(p.end().saturating_sub(s.fade_out));
        self.fade_out.length = (end - out).max(0);
    }

    /// Its fades or gain line were set in samples: what's new goes where
    /// those samples are, and what wasn't touched stays exactly where it was.
    pub(crate) fn keep_shape(&mut self, map: &TempoMap) {
        let (Some(p), Some(mut l)) = (self.place, self.lane()) else {
            return;
        };
        let mut was = self.clone();
        was.sit_shape(p, map);
        let fades = |c: &Clip| (c.fade_in.length, c.fade_out.length);
        if fades(&was) == fades(self) && was.gain_points == self.gain_points {
            return;
        }
        let after = |s: i64| (map.grain_at(self.start.saturating_add(s)) - p.at).max(0);
        if was.fade_in.length != self.fade_in.length {
            l.fade_in.length = after(self.fade_in.length);
        }
        if was.fade_out.length != self.fade_out.length {
            l.fade_out.length = self.fade_out_grains(p.end(), map);
        }
        let point = |q: &GainPoint| {
            let old = was.gain_points.binary_search_by_key(&q.at, |o| o.at);
            GainPoint {
                at: old.map_or_else(
                    |_| map.grain_at(self.start.saturating_add(q.at)) - p.at,
                    |i| l.gain_points[i].at,
                ),
                db: q.db,
            }
        };
        l.gain_points = self.gain_points.iter().map(point).collect();
        l.gain_points.sort_by_key(|q| q.at);
        self.shape = Shape::of_lane(&l);
        self.sit_shape(p, map);
    }

    /// A clip on its way into the song: give it a musical place (`follows`),
    /// or none. One copied from another place, with only its start changed
    /// since, keeps its bars; otherwise its samples say where it is. A
    /// recording that doesn't know its tempo was made at the song's, here.
    pub(crate) fn settle_in(&mut self, map: &Arc<TempoMap>, follows: bool) {
        if !follows || self.own_time.is_some() {
            (self.place, self.shape) = (None, None);
            if self.own_time.is_none() {
                self.recorded = None;
            }
            return;
        }
        let mut lane = match (self.place, &self.recorded) {
            (Some(_), _) => {
                let mut there = self.clone();
                there.sit(map);
                let same = (there.length, there.offset, there.repeat)
                    == (self.length, self.offset, self.repeat);
                if same {
                    let moved = there.start != self.start;
                    there.fade_in = self.fade_in;
                    there.fade_out = self.fade_out;
                    there.gain_points.clone_from(&self.gain_points);
                    there.keep_shape(map);
                    let mut l = there.lane().unwrap_or_default();
                    if moved {
                        l.start = map.grain_at(self.start);
                    }
                    l
                } else {
                    self.lane_from_samples(map)
                }
            }
            (None, Some(r)) => Clip {
                start: map.grain_at(self.start),
                ..r.lane(self)
            },
            (None, None) => self.lane_from_samples(map),
        };
        lane.mend();
        self.know_tempo(&lane, map);
        self.set_lane(&lane, map);
    }

    /// As [`Clip::settle_in`], for a part of a recording just made here
    /// whose file has `lead` samples from before this part began: other
    /// passes of the cycle.
    pub(crate) fn settle_recorded(&mut self, lead: i64, map: &Arc<TempoMap>, follows: bool) {
        let lead = lead.clamp(0, self.offset);
        if !follows || map.one_tempo() || lead == 0 {
            return self.settle_in(map, follows);
        }
        self.offset -= lead;
        let lane = self.lane_from_samples(map);
        let made = Recorded::along(map, lane.start - lane.offset, lane.end());
        self.recorded = Some(made.after(lead));
        self.set_lane(&lane, map);
    }

    /// A recording that doesn't know its tempo was made where it lies.
    pub(crate) fn know_tempo(&mut self, lane: &Clip, map: &Arc<TempoMap>) {
        if self.is_midi() || self.recorded.is_some() {
            return;
        }
        let from = lane.start - lane.offset;
        let to = if lane.is_looped() {
            from.saturating_add(lane.repeat.end())
        } else {
            lane.end()
        };
        self.recorded = Some(Recorded::along(map, from, to));
    }

    /// Move it to start at `start` (samples). A clip that follows the song
    /// keeps its bars, so its length in samples may change with the tempo.
    pub fn move_to(&mut self, start: i64, map: &TempoMap) {
        self.start = start;
        if let Some(p) = &mut self.place {
            p.at = map.grain_at(start);
            self.sit(map);
        }
    }

    /// Move one edge to `at` (a song position), as the song's tempo has it.
    /// Trimming the start keeps the sound where it was in time; a looped
    /// clip can be pulled out either way, and goes on repeating.
    pub fn trim_at(&mut self, edge: Edge, at: i64, map: &TempoMap) -> Result<(), &'static str> {
        let Some(mut lane) = self.lane() else {
            return self.trim(edge, at);
        };
        // Refused as before, on the sample: a grain is finer than one.
        if (edge == Edge::Start && at >= self.end()) || (edge == Edge::End && at <= self.start) {
            return Err(NOTHING_LEFT);
        }
        lane.trim(edge, self.grain_inside(&lane, edge, at, map))?;
        self.set_lane(&lane, map);
        Ok(())
    }

    /// The grain of an edge's new place. The very sample its content starts
    /// at is that start, not the part of a sample before it.
    fn grain_inside(&self, lane: &Clip, edge: Edge, at: i64, map: &TempoMap) -> i64 {
        let grain = map.grain_at(at);
        let origin = lane.start - lane.offset;
        let first = edge == Edge::Start && !lane.is_looped() && at >= self.start - self.offset;
        if first {
            grain.max(origin)
        } else {
            grain
        }
    }

    /// Repeat it up to `end` (a song position). See `loop_to`.
    pub fn loop_at(&mut self, end: i64, map: &TempoMap) -> Result<(), &'static str> {
        let Some(mut lane) = self.lane() else {
            return self.loop_to(end);
        };
        lane.loop_to(map.grain_at(end))?;
        self.set_lane(&lane, map);
        Ok(())
    }

    /// Play once from where it starts, up to `end`: what's after its content
    /// is empty.
    pub(crate) fn once_to(&mut self, end: i64, map: &TempoMap) {
        self.repeat = Repeat::default();
        self.length = (end - self.start).max(1);
        if let Some(mut lane) = self.lane() {
            lane.repeat = Repeat::default();
            lane.length = (map.grain_at(end) - lane.start).max(1);
            self.set_lane(&lane, map);
        }
    }

    /// Pull one edge to `at` (a song position) and stretch its sound to fit:
    /// all of it plays, faster or slower, at the same pitch. The other edge
    /// stays. Gives how many times as long it is now.
    pub fn stretch_at(&mut self, edge: Edge, at: i64, map: &TempoMap) -> Result<f64, String> {
        if (edge == Edge::Start && at >= self.end()) || (edge == Edge::End && at <= self.start) {
            return Err("that would leave nothing of the clip".into());
        }
        if self.is_midi() {
            return Err("only audio stretches this way for now; a MIDI clip's notes can be made longer or shorter in the piano roll".into());
        }
        let lane = self.lane();
        let (mut c, at) = match lane {
            Some(l) => (l, map.grain_at(at)),
            None => (self.clone(), at),
        };
        let long = match edge {
            Edge::Start => c.end() - at,
            Edge::End => at - c.start,
        }
        .max(1);
        let k = long as f64 / c.length as f64;
        let speed = self.stretch.speed / k;
        // A hair past the limit is the limit, so a drag can get there.
        if !(limits::CLIP_SPEED_MIN * 0.999..=limits::CLIP_SPEED_MAX * 1.001).contains(&speed) {
            return Err(format!(
                "a clip plays {} to {} times as fast as it was recorded, not {speed:.2}",
                limits::CLIP_SPEED_MIN,
                limits::CLIP_SPEED_MAX
            ));
        }
        if edge == Edge::Start {
            c.start = at;
        }
        c.longer(k, long);
        self.stretch.speed = limits::clip_speed(speed);
        if self.place.is_some() {
            self.recorded = self.recorded.as_ref().map(|r| r.longer(k));
            self.set_lane(&c, map);
        } else {
            let recorded = self.recorded.as_ref().map(|r| r.longer(k));
            *self = Clip {
                stretch: self.stretch,
                recorded,
                ..c
            };
        }
        Ok(k)
    }

    /// Everything inside it `k` times as far along; `length` is what it
    /// comes to.
    fn longer(&mut self, k: f64, length: i64) {
        let by = |x: &mut i64| *x = (*x as f64 * k).round() as i64;
        self.length = length;
        by(&mut self.offset);
        by(&mut self.fade_in.length);
        by(&mut self.fade_out.length);
        self.gain_points.iter_mut().for_each(|p| by(&mut p.at));
        if self.is_looped() {
            by(&mut self.repeat.from);
            by(&mut self.repeat.length);
            self.repeat.from = self.repeat.from.min(self.offset);
            let least = self.offset - self.repeat.from + 1;
            self.repeat.length = self.repeat.length.max(least);
        }
    }

    /// Where it ends if it plays `times` times in all (a song sample).
    pub fn end_after(&self, times: i64, map: &TempoMap) -> Option<i64> {
        let end = |c: &Clip| {
            let more = times.checked_sub(1)?.checked_mul(c.loop_length())?;
            c.start.checked_add(more.checked_add(c.first_pass())?)
        };
        match self.place {
            Some(p) => end(&p.lane()).map(|g| map.grain_sample(g)),
            None => end(self),
        }
    }

    /// Where it ends if its end is pulled until it's `k` times as long
    /// (a song sample).
    pub fn end_stretched(&self, k: f64, map: &TempoMap) -> i64 {
        let end = |c: &Clip| c.start + ((c.length as f64 * k).round() as i64).max(1);
        match self.place {
            Some(p) => map.grain_sample(end(&p.lane())),
            None => end(self),
        }
    }

    /// The nearest place to `at` its edge can be pulled to without playing
    /// faster or slower than a clip may.
    pub fn stretch_reach(&self, edge: Edge, at: i64, map: &TempoMap) -> i64 {
        let lane = self.lane();
        let (c, grain) = match &lane {
            Some(l) => (l, map.grain_at(at)),
            None => (self, at),
        };
        let long = |speed: f64| c.length as f64 * self.stretch.speed / speed;
        let least = (long(limits::CLIP_SPEED_MAX).ceil() as i64).max(1);
        let most = (long(limits::CLIP_SPEED_MIN).floor() as i64).max(least);
        let to = match edge {
            Edge::Start => c.end() - (c.end() - grain).clamp(least, most),
            Edge::End => c.start + (grain - c.start).clamp(least, most),
        };
        match (to == grain, &lane) {
            (true, _) => at,
            (_, Some(_)) => map.grain_sample(to),
            _ => to,
        }
        .max(0)
    }

    /// How many times it plays, in full passes, if it ends at `end`.
    pub fn times_to(&self, end: i64, map: &TempoMap) -> f64 {
        let times = |c: &Clip, end: i64| {
            let past = end.saturating_sub(c.start.saturating_add(c.first_pass()));
            1.0 + past as f64 / c.loop_length().max(1) as f64
        };
        match self.place {
            Some(p) => times(&p.lane(), map.grain_at(end)),
            None => times(self, end),
        }
    }

    /// Where it starts and ends in musical time, in grains.
    pub fn grains(&self, map: &TempoMap) -> (i64, i64) {
        match self.place {
            Some(p) => (p.at, p.end()),
            None => (map.grain_at(self.start), map.grain_at(self.end())),
        }
    }

    /// Its two parts when it's split at `at` (a song position inside it).
    pub(crate) fn split_at(&self, at: i64, map: &TempoMap) -> (Clip, Clip) {
        match self.place {
            Some(p) => {
                let last = (p.end() - 1).max(p.at + 1);
                self.split_at_grain(map.grain_at(at).clamp(p.at + 1, last), at, map)
            }
            None => self.cut_in_two(at),
        }
    }

    /// One that follows the song, split at a grain inside it, which is heard
    /// at the sample `at`.
    pub(crate) fn split_at_grain(&self, cut: i64, at: i64, map: &TempoMap) -> (Clip, Clip) {
        let Some(lane) = self.lane() else {
            return self.cut_in_two(at);
        };
        let (l, r) = lane.cut_in_two(cut);
        // How much of a fade is on either side is counted as it's heard now.
        let (left, right) = self.cut_in_two(at);
        let on = |lane: &Clip, heard: &Clip| {
            let mut c = self.clone();
            c.set_lane(lane, map);
            c.fade_in.part = heard.fade_in.part;
            c.fade_out.part = heard.fade_out.part;
            c
        };
        (on(&l, &left), on(&r, &right))
    }

    /// The tempo its own time goes at: its recording's, or for notes the
    /// one they had when it stopped following.
    fn own_tempo(&self, bpm: f64, map: &TempoMap) -> Recorded {
        match &self.recorded {
            Some(r) if !self.is_midi() => r.clone(),
            _ => Recorded::steady(bpm, map.rate()),
        }
    }

    /// Take over the inside of `c`, counted in samples.
    fn hold(&mut self, c: &Clip) {
        self.length = c.length;
        self.offset = c.offset;
        self.repeat = c.repeat;
        self.fade_in = c.fade_in;
        self.fade_out = c.fade_out;
        self.gain_points.clone_from(&c.gain_points);
    }

    /// Stop following the song: it stays at the seconds it's at now. Notes
    /// keep the tempo they have at its start; a recording plays as it was
    /// recorded.
    pub(crate) fn keep_own_time(&mut self, map: &TempoMap) {
        if self.own_time.is_some() {
            return;
        }
        let bpm = map.bpm_at(map.quarter(self.start as f64));
        if let Some(lane) = self.lane() {
            let own = self.own_tempo(bpm, map);
            self.hold(&own.laid_out(&lane));
        }
        (self.place, self.shape) = (None, None);
        self.own_time = Some(bpm);
    }

    /// Follow the song again, from where it is now, as long in beats as it
    /// is at its own tempo.
    pub(crate) fn follow_song(&mut self, map: &TempoMap, musical: bool) {
        let Some(bpm) = self.own_time.take() else {
            return;
        };
        if !musical && !self.is_midi() {
            self.recorded = None;
            return; // the song has one tempo, and so has the clip
        }
        let own = self.own_tempo(bpm, map);
        let lane = Clip {
            start: map.grain_at(self.start),
            ..own.lane(self)
        };
        if !self.is_midi() {
            self.recorded = Some(own);
        }
        self.set_lane(&lane, map);
        if !musical {
            (self.place, self.shape) = (None, None);
        }
    }

    /// A loop that makes no sense (rounding at the very edge, or a damaged
    /// song): the clip plays once.
    pub(crate) fn mend(&mut self) {
        if self.repeat.length > 0 {
            // The clip starts inside the stretch that repeats.
            self.repeat.from = self.repeat.from.min(self.offset);
        }
        if !self.loop_ok() {
            self.repeat = Repeat::default();
        }
    }

    /// Where its notes are in the song.
    pub fn note_clock<'a>(&self, map: &'a TempoMap) -> NoteClock<'a> {
        let (lane, ticks_per_unit, bpm) = match (self.place, self.own_time) {
            (Some(p), _) => (p.lane(), 1.0 / GRAINS_PER_TICK as f64, None),
            (None, own) => {
                let bpm = own.unwrap_or(map.start_bpm());
                let lane = Clip {
                    start: self.start,
                    length: self.length,
                    offset: self.offset,
                    repeat: self.repeat,
                    ..Clip::default()
                };
                let per_sample = bpm / 60.0 * TICKS_PER_QUARTER as f64 / f64::from(map.rate());
                (lane, per_sample, Some(bpm))
            }
        };
        NoteClock {
            lane,
            ticks_per_unit,
            own: bpm.is_some(),
            map,
        }
    }
}

impl Place {
    /// As a clip counted in grains instead of samples, so every edit of a
    /// clip's edges and loop is the same code, and exact.
    fn lane(&self) -> Clip {
        Clip {
            start: self.at,
            length: self.length,
            offset: self.offset,
            repeat: self.repeat,
            ..Clip::default()
        }
    }

    fn of_lane(c: &Clip) -> Place {
        Place {
            at: c.start,
            length: c.length,
            offset: c.offset,
            repeat: c.repeat,
        }
    }
}

impl Shape {
    /// `None` for a clip with no fades and no gain line.
    fn of_lane(c: &Clip) -> Option<Arc<Shape>> {
        let plain = c.fade_in.length == 0 && c.fade_out.length == 0 && c.gain_points.is_empty();
        (!plain).then(|| {
            Arc::new(Shape {
                fade_in: c.fade_in.length,
                fade_out: c.fade_out.length,
                points: c.gain_points.clone(),
            })
        })
    }

    pub(crate) fn fades(&self) -> (i64, i64) {
        (self.fade_in, self.fade_out)
    }

    pub(crate) fn points(&self) -> &[GainPoint] {
        &self.points
    }
}

/// What turns a MIDI clip's ticks into places in the song and back: through
/// the tempo map for a clip that follows, at one tempo for one that doesn't.
///
/// Ticks here count from the clip's content origin, on through its repeats:
/// the second time round a one-bar loop starts at tick 3,840.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteClock<'a> {
    lane: Clip,
    ticks_per_unit: f64,
    own: bool,
    map: &'a TempoMap,
}

/// A note as it's heard: once for each time round the loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    /// Which of the clip's notes.
    pub note: usize,
    /// Ticks, counted on through the repeats.
    pub start: f64,
    pub end: f64,
}

impl NoteClock<'_> {
    /// Where a tick is, in song samples and parts of one.
    pub fn frame(&self, tick: f64) -> f64 {
        let origin = self.lane.start - self.lane.offset;
        if self.own {
            origin as f64 + tick / self.ticks_per_unit
        } else {
            let ticks = grain_quarters(origin) + tick / TICKS_PER_QUARTER as f64;
            self.map.frame(ticks)
        }
    }

    /// The tick at a place in song samples.
    pub fn tick(&self, frame: f64) -> f64 {
        let origin = self.lane.start - self.lane.offset;
        if self.own {
            (frame - origin as f64) * self.ticks_per_unit
        } else {
            (self.map.quarter(frame) - grain_quarters(origin)) * TICKS_PER_QUARTER as f64
        }
    }

    /// The song's tempo changes inside the clip bend its notes' spacing.
    pub fn bends(&self) -> bool {
        !self.own && !self.map.one_tempo()
    }

    /// The first pass, in ticks: what's edited of a looped clip.
    pub fn first_pass(&self) -> (f64, f64) {
        let l = &self.lane;
        let from = l.offset as f64 * self.ticks_per_unit;
        let to = (l.offset + l.first_pass()) as f64 * self.ticks_per_unit;
        (from, to)
    }

    /// The whole clip, in ticks.
    pub fn window(&self) -> (f64, f64) {
        let l = &self.lane;
        let from = l.offset as f64 * self.ticks_per_unit;
        (from, from + l.length as f64 * self.ticks_per_unit)
    }

    /// A tick counted on through the repeats, as the tick of the content
    /// that plays there.
    pub fn source_tick(&self, tick: f64) -> f64 {
        let into = tick / self.ticks_per_unit - self.lane.offset as f64;
        let whole = into.floor();
        (self.lane.source_at(whole as i64) as f64 + (into - whole)) * self.ticks_per_unit
    }

    /// The notes heard between two song samples, in every pass, at most
    /// `most` of them. A note ends where its loop comes round. A looped
    /// clip leaves out notes already sounding when a pass starts; one that
    /// plays once includes them (the engine picks them up partway).
    pub fn heard(&self, notes: &[Note], from: i64, to: i64, most: usize) -> Vec<Heard> {
        let l = &self.lane;
        let per = self.ticks_per_unit;
        let mut out = Vec::new();
        if !l.is_looped() {
            let (a, b) = self.window();
            let shown = (a.max(self.tick(from as f64)), b.min(self.tick(to as f64)));
            for (note, n) in notes.iter().enumerate() {
                let (start, end) = (n.start as f64, n.end() as f64);
                if start >= shown.1 {
                    break; // sorted by start
                }
                if end > shown.0 {
                    if out.len() >= most {
                        break;
                    }
                    out.push(Heard { note, start, end });
                }
            }
            return out;
        }
        let loop_end = l.repeat.end();
        // Within half a unit of the seam counts as on it.
        let at = |ticks: i64| (ticks as f64 / per + 0.5).floor() as i64;
        let inside: Vec<(usize, i64)> = notes
            .iter()
            .enumerate()
            .map(|(k, n)| (k, at(n.start)))
            .filter(|(_, s)| (l.repeat.from..loop_end).contains(s))
            .collect();
        let unit = |frame: i64| {
            let units = self.tick(frame as f64) / per - l.offset as f64;
            units.clamp(-1e15, 1e15) as i64
        };
        // From the start of the pass `from` is in, for its notes still sounding.
        let first = unit(from).max(0);
        let first = first - (l.offset - l.repeat.from + first) % l.repeat.length;
        for p in l.passes(first, unit(to).saturating_add(1)) {
            let shift = (p.at - p.offset + l.offset) as f64 * per;
            for &(note, source) in &inside {
                if source < p.offset || source >= p.offset + p.length {
                    continue;
                }
                if out.len() >= most {
                    return out;
                }
                let n = &notes[note];
                let left = (loop_end as f64 * per - n.start as f64).max(1.0);
                let start = n.start as f64 + shift;
                let end = start + (n.length as f64).min(left);
                out.push(Heard { note, start, end });
            }
        }
        out
    }
}

/// A stored number of quarter notes as grains, if it's one a clip can have.
pub(crate) fn grains_from(quarters: f64) -> Option<i64> {
    (quarters.is_finite() && quarters.abs() < 1e9).then(|| to_grain(quarters))
}

#[cfg(test)]
mod tests;
