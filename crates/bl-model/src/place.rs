//! Where a clip is in musical time (ADR-0011). A clip that follows the song
//! keeps its bars: its place is stored in quarter notes, and its samples are
//! worked out through the tempo map when the song is read. A clip that keeps
//! its own time stays at its samples, as every clip did before tempo maps.
//!
//! Edits still arrive in samples (a drag, a typed time). They are turned
//! into musical time once, here, and only for the edge that was moved, so
//! nothing creeps however often a clip or the tempo is changed.
//!
//! A MIDI clip is musical all through: its offset and loop too. An audio
//! clip's offset, loop, fades and gain line stay in samples: its sound plays
//! at its recorded speed until M6 piece 4 stretches it.

use crate::tempo::{grain_quarters, to_grain};
use crate::{Clip, Edge, Note, Repeat, TempoMap, GRAINS_PER_TICK, MAX_PASSES, TICKS_PER_QUARTER};
use serde::{Deserialize, Serialize};

/// A following clip's place, in grains (see [`crate::GRAINS_PER_TICK`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub at: i64,
    pub length: i64,
    /// MIDI only: from its content's start to its own.
    pub offset: i64,
    /// MIDI only: the stretch of its content that repeats.
    pub repeat: Repeat,
}

impl Place {
    pub fn end(&self) -> i64 {
        self.at.saturating_add(self.length)
    }
}

impl Clip {
    /// Holds notes rather than a file.
    pub fn is_midi(&self) -> bool {
        self.asset.is_empty()
    }

    /// Its place in musical time, worked out from its samples.
    pub(crate) fn place_from_samples(&self, map: &TempoMap) -> Place {
        let at = map.grain_at(self.start);
        let mut p = Place {
            at,
            length: (map.grain_at(self.end()) - at).max(1),
            ..Place::default()
        };
        if self.is_midi() {
            let origin = self.start.saturating_sub(self.offset);
            let grain = |s: i64| map.grain_at(origin.saturating_add(s));
            let from = grain(0);
            p.offset = (at - from).max(0);
            if self.is_looped() {
                p.repeat.from = (grain(self.repeat.from) - from).max(0);
                p.repeat.length = (grain(self.repeat.end()) - from - p.repeat.from).max(1);
            }
            p.mend();
        }
        p
    }

    /// Work its samples out again from its musical place, if it has one.
    pub(crate) fn sit(&mut self, map: &TempoMap) {
        let Some(p) = self.place else { return };
        self.start = map.grain_sample(p.at).max(0);
        self.length = (map.grain_sample(p.end()) - self.start).max(1);
        if self.is_midi() {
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
        } else if self.is_looped() {
            // Slower, its bars hold more passes; never more than a clip has.
            let into = self.offset - self.repeat.from;
            let most = self.repeat.length.saturating_mul(MAX_PASSES) - into;
            self.length = self.length.min(most.max(1));
        }
    }

    /// A clip on its way into the song: give it a musical place (`follows`),
    /// or none. One copied from another place, with only its start changed
    /// since, keeps its bars; otherwise its samples say where it is.
    pub(crate) fn settle_in(&mut self, map: &TempoMap, follows: bool) {
        if !follows || self.own_time.is_some() {
            self.place = None;
            return;
        }
        let place = match self.place {
            Some(p) => {
                let mut there = self.clone();
                there.sit(map);
                let same = (there.length, there.offset, there.repeat)
                    == (self.length, self.offset, self.repeat);
                match same {
                    true if there.start == self.start => p,
                    true => Place {
                        at: map.grain_at(self.start),
                        ..p
                    },
                    false => self.place_from_samples(map),
                }
            }
            None => self.place_from_samples(map),
        };
        self.place = Some(place);
        self.sit(map);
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
        let Some(p) = self.place else {
            return self.trim(edge, at);
        };
        if self.is_midi() {
            // Refused as before, on the sample: a grain is finer than one.
            if (edge == Edge::Start && at >= self.end()) || (edge == Edge::End && at <= self.start)
            {
                return Err("that trim would leave nothing of the clip");
            }
            let mut lane = p.lane();
            lane.trim(edge, map.grain_at(at))?;
            self.place = Some(Place::of_lane(&lane));
        } else {
            self.trim(edge, at)?;
            let grain = map.grain_at(at);
            self.place = Some(match edge {
                Edge::Start => Place {
                    at: grain,
                    length: (p.end() - grain).max(1),
                    ..p
                },
                Edge::End => Place {
                    length: (grain - p.at).max(1),
                    ..p
                },
            });
        }
        self.sit(map);
        Ok(())
    }

    /// Repeat it up to `end` (a song position). See `loop_to`.
    pub fn loop_at(&mut self, end: i64, map: &TempoMap) -> Result<(), &'static str> {
        let Some(p) = self.place else {
            return self.loop_to(end);
        };
        if self.is_midi() {
            let mut lane = p.lane();
            lane.loop_to(map.grain_at(end))?;
            self.place = Some(Place::of_lane(&lane));
        } else {
            self.loop_to(end)?;
            if self.end() != map.grain_sample(p.end()) {
                self.place = Some(Place {
                    length: (map.grain_at(self.end()) - p.at).max(1),
                    ..p
                });
            }
        }
        self.sit(map);
        Ok(())
    }

    /// Where it ends if it plays `times` times in all (a song sample).
    pub fn end_after(&self, times: i64, map: &TempoMap) -> Option<i64> {
        let end = |c: &Clip| {
            let more = times.checked_sub(1)?.checked_mul(c.loop_length())?;
            c.start.checked_add(more.checked_add(c.first_pass())?)
        };
        match self.place {
            Some(p) if self.is_midi() => end(&p.lane()).map(|g| map.grain_sample(g)),
            _ => end(self),
        }
    }

    /// How many times it plays, in full passes, if it ends at `end`.
    pub fn times_to(&self, end: i64, map: &TempoMap) -> f64 {
        let times = |c: &Clip, end: i64| {
            let past = end.saturating_sub(c.start.saturating_add(c.first_pass()));
            1.0 + past as f64 / c.loop_length().max(1) as f64
        };
        match self.place {
            Some(p) if self.is_midi() => times(&p.lane(), map.grain_at(end)),
            _ => times(self, end),
        }
    }

    /// Where it starts and ends in musical time, in grains.
    pub fn grains(&self, map: &TempoMap) -> (i64, i64) {
        match self.place {
            Some(p) => (p.at, p.end()),
            None => (map.grain_at(self.start), map.grain_at(self.end())),
        }
    }

    /// The musical places of its two parts when it's split at `at`.
    pub(crate) fn split_places(&self, at: i64, map: &TempoMap) -> Option<(Place, Place)> {
        let p = self.place?;
        let cut = map
            .grain_at(at)
            .clamp(p.at + 1, (p.end() - 1).max(p.at + 1));
        let mut left = p.lane();
        left.length = cut - p.at;
        let mut right = p.lane();
        right.start = cut;
        right.length = (p.end() - cut).max(1);
        right.offset = left.source_at(cut - p.at);
        if !self.is_midi() {
            right.offset = 0;
        }
        left.settle();
        right.settle();
        Some((Place::of_lane(&left), Place::of_lane(&right)))
    }

    /// Stop following the song: it stays at the seconds it's at now, and
    /// notes keep the tempo they have at its start.
    pub(crate) fn keep_own_time(&mut self, map: &TempoMap) {
        if self.own_time.is_some() {
            return;
        }
        let bpm = map.bpm_at(map.quarter(self.start as f64));
        if let (true, Some(p)) = (self.is_midi(), self.place) {
            let own = TempoMap::steady(bpm, map.start_meter(), map.rate());
            let long = |g: i64| own.grain_sample(g);
            self.length = long(p.length).max(1);
            self.offset = long(p.offset).max(0);
            self.repeat = Repeat {
                from: long(p.repeat.from).clamp(0, self.offset),
                length: long(p.repeat.length),
            };
            if p.repeat.length > 0 {
                let r = &mut self.repeat;
                r.length = r.length.max(self.offset - r.from + 1);
            }
            if !self.loop_ok() {
                self.repeat = Repeat::default();
            }
        }
        self.place = None;
        self.own_time = Some(bpm);
    }

    /// Follow the song again, from where it is now. A MIDI clip keeps its
    /// length in beats.
    pub(crate) fn follow_song(&mut self, map: &TempoMap, musical: bool) {
        let Some(bpm) = self.own_time.take() else {
            return;
        };
        let mut place = self.place_from_samples(map);
        if self.is_midi() {
            let own = TempoMap::steady(bpm, map.start_meter(), map.rate());
            let long = |s: i64| own.grain_at(s);
            place.length = long(self.length).max(1);
            place.offset = long(self.offset).max(0);
            place.repeat = Repeat {
                from: long(self.repeat.from),
                length: long(self.repeat.length),
            };
            place.mend();
        }
        self.place = Some(place);
        self.sit(map);
        if !musical {
            self.place = None;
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

    /// A loop that makes no sense (rounding at the very edge, or a damaged
    /// song): the clip plays once.
    pub(crate) fn mend(&mut self) {
        if self.repeat.length > 0 {
            // The clip starts inside the stretch that repeats.
            self.repeat.from = self.repeat.from.min(self.offset);
        }
        if !self.lane().loop_ok() {
            self.repeat = Repeat::default();
        }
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
