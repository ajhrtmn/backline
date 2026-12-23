//! The tempo map (ADR-0011): where every beat and bar of the song is, in
//! samples, and back. The one place that turns musical time into samples:
//! the grid, ruler, notes, clips, modulators, delays, arp, previews, click
//! and engine all ask it.
//!
//! A ramp is cut into small steps of constant tempo, sixteen to a quarter
//! note, and the engine is given those same steps. Only + - x and / are
//! used (each of which every computer rounds the same way), so the same map
//! gives the same sample everywhere. The map is worked out once, when it's
//! built; looking something up is a binary search and one multiply.

use crate::{limits, Meter, TICKS_PER_QUARTER};
use serde::{Deserialize, Serialize};

/// Most tempo changes, and most meter changes, one song may hold.
pub const MAX_CHANGES: usize = 10_000;
/// The latest bar a meter can change at.
pub const MAX_METER_BAR: i64 = 1_000_000;
/// A ramp's steps to a quarter note.
const STEPS_PER_QUARTER: i64 = 16;
/// Most steps all the ramps of a song are cut into: a thousand quarter
/// notes of ramps at full detail. Past that they share these out by length,
/// so no song, however hostile, makes the engine crawl.
const MAX_RAMP_STEPS: i64 = 16_384;

/// Fine musical time: so many to a tick that a sample is never lost in one,
/// and whole numbers, so clips that touch still touch after any edit.
pub const GRAINS_PER_TICK: i64 = 65_536;
pub const GRAINS_PER_QUARTER: i64 = GRAINS_PER_TICK * TICKS_PER_QUARTER;
/// The furthest a grain goes; f64 holds every whole number up to here.
const MAX_GRAIN: f64 = (1u64 << 52) as f64;

/// A sample this close under a half counts as the half, so two ways of
/// adding up the same place can't round apart.
const NEARLY: f64 = 1e-6;

/// Names one tempo change; [`TempoId::START`] is the tempo the song starts in.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TempoId(pub String);

impl TempoId {
    pub const START: &'static str = "start";

    pub fn start() -> Self {
        TempoId(Self::START.into())
    }

    pub fn is_start(&self) -> bool {
        self.0 == Self::START
    }
}

impl std::fmt::Display for TempoId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// From `at` on the song plays at `bpm`: held, or ramping to the next one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempoChange {
    pub id: TempoId,
    /// Ticks from the song's start.
    pub at: i64,
    /// Quarter notes a minute.
    pub bpm: f64,
    /// Ramps to the next change (the last one always holds).
    pub ramp: bool,
}

/// From bar `bar` (the first is 1) on, bars are in `meter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterChange {
    pub bar: i64,
    pub meter: Meter,
}

/// A place counted in bars, from bar 1, beat 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarBeat {
    pub bar: i64,
    pub beat: i64,
    /// How far into the beat, 0 to under 1.
    pub part: f64,
}

/// A stretch of constant tempo, as the engine is given it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoStep {
    /// In quarter notes.
    pub at: f64,
    pub bpm: f64,
}

/// What the song says; the rest of the map is worked out from it.
#[derive(Serialize, Deserialize)]
struct Written {
    rate: u32,
    tempos: Vec<TempoChange>,
    meters: Vec<MeterChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct TempoMap {
    rate: u32,
    /// Sorted, one to a place; the first is at 0.
    tempos: Vec<TempoChange>,
    /// Sorted, one to a bar; the first is at bar 1.
    meters: Vec<MeterChange>,
    /// The steps of constant tempo: where each starts, in quarter notes and
    /// in samples, and its samples to a quarter note.
    from: Vec<f64>,
    frames: Vec<f64>,
    per_quarter: Vec<f64>,
    bpm: Vec<f64>,
    /// Where each meter starts, in quarter notes and in its own beats added
    /// up from the song's start.
    meter_from: Vec<f64>,
    meter_beats: Vec<i64>,
}

impl From<Written> for TempoMap {
    fn from(w: Written) -> Self {
        TempoMap::new(w.rate, w.tempos, w.meters)
    }
}

impl From<TempoMap> for Written {
    fn from(m: TempoMap) -> Self {
        Written {
            rate: m.rate,
            tempos: m.tempos,
            meters: m.meters,
        }
    }
}

/// Two maps are the same when the song says the same.
impl PartialEq for TempoMap {
    fn eq(&self, o: &Self) -> bool {
        self.rate == o.rate && self.tempos == o.tempos && self.meters == o.meters
    }
}

impl Default for TempoMap {
    fn default() -> Self {
        TempoMap::steady(120.0, Meter::default(), 48_000)
    }
}

/// Ticks as quarter notes.
pub fn quarters(ticks: i64) -> f64 {
    ticks as f64 / TICKS_PER_QUARTER as f64
}

/// Grains as quarter notes.
pub fn grain_quarters(grains: i64) -> f64 {
    grains as f64 / GRAINS_PER_QUARTER as f64
}

/// Quarter notes as the nearest grain.
pub fn to_grain(quarters: f64) -> i64 {
    if quarters.is_nan() {
        return 0;
    }
    (quarters * GRAINS_PER_QUARTER as f64)
        .clamp(-MAX_GRAIN, MAX_GRAIN)
        .round() as i64
}

/// The nearest whole sample, halves up.
pub(crate) fn nearest(frames: f64) -> i64 {
    const FAR: f64 = (i64::MAX / 4) as f64;
    (frames + 0.5 + NEARLY).floor().clamp(-FAR, FAR) as i64
}

impl TempoMap {
    /// One tempo and one meter from start to end.
    pub fn steady(bpm: f64, meter: Meter, rate: u32) -> Self {
        let start = TempoChange {
            id: TempoId::start(),
            at: 0,
            bpm,
            ramp: false,
        };
        TempoMap::new(rate, vec![start], vec![MeterChange { bar: 1, meter }])
    }

    /// The map of a song with these changes, in any order. Nonsense is put
    /// right the same way everywhere: tempos and meters are kept in range,
    /// changes before the song or past [`MAX_CHANGES`] are left out, and of
    /// two at one place the one whose id sorts last counts.
    pub fn new(rate: u32, mut tempos: Vec<TempoChange>, mut meters: Vec<MeterChange>) -> Self {
        let rate = limits::sample_rate(f64::from(rate));
        tempos.retain(|t| (0..=crate::MAX_TICK).contains(&t.at));
        for t in &mut tempos {
            t.bpm = limits::tempo(t.bpm);
        }
        tempos.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        tempos.dedup_by(|later, kept| {
            let same = later.at == kept.at;
            if same {
                std::mem::swap(later, kept);
            }
            same
        });
        if tempos.first().is_none_or(|t| t.at != 0) {
            let first = TempoChange {
                id: TempoId::start(),
                at: 0,
                bpm: 120.0,
                ramp: false,
            };
            tempos.insert(0, first);
        }
        tempos.truncate(MAX_CHANGES);

        meters.retain(|m| (1..=MAX_METER_BAR).contains(&m.bar));
        for m in &mut meters {
            m.meter = m.meter.checked();
        }
        meters.sort_by_key(|m| (m.bar, m.meter.beats, m.meter.unit));
        meters.dedup_by(|later, kept| {
            let same = later.bar == kept.bar;
            if same {
                *kept = *later;
            }
            same
        });
        if meters.first().is_none_or(|m| m.bar != 1) {
            let meter = Meter::default();
            meters.insert(0, MeterChange { bar: 1, meter });
        }
        meters.truncate(MAX_CHANGES);

        let mut map = TempoMap {
            rate,
            tempos,
            meters,
            from: Vec::new(),
            frames: Vec::new(),
            per_quarter: Vec::new(),
            bpm: Vec::new(),
            meter_from: Vec::new(),
            meter_beats: Vec::new(),
        };
        map.work_out_steps();
        map.work_out_bars();
        map
    }

    fn work_out_steps(&mut self) {
        let steps_of = |w: &[TempoChange]| {
            if !w[0].ramp || w[0].bpm == w[1].bpm {
                return 0;
            }
            let ticks = (w[1].at - w[0].at) * STEPS_PER_QUARTER;
            (ticks + TICKS_PER_QUARTER - 1) / TICKS_PER_QUARTER
        };
        let wanted: i64 = self.tempos.windows(2).map(steps_of).sum();
        let mut steps: Vec<TempoStep> = Vec::with_capacity(self.tempos.len());
        for (i, t) in self.tempos.iter().enumerate() {
            let n = self.tempos.get(i..i + 2).map_or(0, steps_of);
            if n == 0 {
                steps.push(TempoStep {
                    at: quarters(t.at),
                    bpm: t.bpm,
                });
                continue;
            }
            let n = if wanted > MAX_RAMP_STEPS {
                (n * MAX_RAMP_STEPS / wanted).max(1)
            } else {
                n
            };
            let next = &self.tempos[i + 1];
            for k in 0..n {
                // Whole numbers until the one division.
                let at = (t.at * n + (next.at - t.at) * k) as f64;
                let bpm = t.bpm + (next.bpm - t.bpm) * (2 * k + 1) as f64 / (2 * n) as f64;
                steps.push(TempoStep {
                    at: at / (n * TICKS_PER_QUARTER) as f64,
                    // To single precision, which the engine keeps exactly.
                    bpm: f64::from(bpm as f32),
                });
            }
        }
        let mut frame = 0.0;
        for (i, s) in steps.iter().enumerate() {
            if let Some(before) = i.checked_sub(1) {
                frame += (s.at - self.from[before]) * self.per_quarter[before];
            }
            self.from.push(s.at);
            self.frames.push(frame);
            self.per_quarter.push(f64::from(self.rate) * 60.0 / s.bpm);
            self.bpm.push(s.bpm);
        }
    }

    fn work_out_bars(&mut self) {
        let (mut from, mut beats) = (0.0, 0i64);
        for (i, m) in self.meters.iter().enumerate() {
            if let Some(before) = i.checked_sub(1) {
                let was = self.meters[before];
                let bars = m.bar - was.bar;
                from += bars as f64 * was.meter.quarters();
                beats += bars * i64::from(was.meter.beats);
            }
            self.meter_from.push(from);
            self.meter_beats.push(beats);
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Every tempo change, in order; the first is the tempo at the start.
    pub fn tempos(&self) -> &[TempoChange] {
        &self.tempos
    }

    /// Every meter change, in order; the first is the meter at bar 1.
    pub fn meters(&self) -> &[MeterChange] {
        &self.meters
    }

    /// The tempo the song starts in.
    pub fn start_bpm(&self) -> f64 {
        self.tempos[0].bpm
    }

    pub fn start_meter(&self) -> Meter {
        self.meters[0].meter
    }

    /// One tempo from start to end.
    pub fn one_tempo(&self) -> bool {
        self.tempos.len() == 1
    }

    /// Neither the tempo nor the meter ever changes.
    pub fn is_steady(&self) -> bool {
        self.one_tempo() && self.meters.len() == 1
    }

    /// The steps of constant tempo the engine plays.
    pub fn steps(&self) -> impl ExactSizeIterator<Item = TempoStep> + '_ {
        let both = self.from.iter().zip(&self.bpm);
        both.map(|(&at, &bpm)| TempoStep { at, bpm })
    }

    /// Which step of constant tempo `quarter` is in. Before the song's start
    /// is the first one.
    fn step_at(&self, quarter: f64) -> usize {
        self.from.partition_point(|&f| f <= quarter).max(1) - 1
    }

    fn step_at_frame(&self, frame: f64) -> usize {
        self.frames.partition_point(|&f| f <= frame).max(1) - 1
    }

    /// Where a place in quarter notes is, in samples and parts of one.
    pub fn frame(&self, quarter: f64) -> f64 {
        let i = self.step_at(quarter);
        self.frames[i] + (quarter - self.from[i]) * self.per_quarter[i]
    }

    /// The sample nearest a place in quarter notes.
    pub fn sample(&self, quarter: f64) -> i64 {
        nearest(self.frame(quarter))
    }

    /// Where a place in samples is, in quarter notes.
    pub fn quarter(&self, frame: f64) -> f64 {
        let i = self.step_at_frame(frame);
        self.from[i] + (frame - self.frames[i]) / self.per_quarter[i]
    }

    pub fn grain_sample(&self, grain: i64) -> i64 {
        self.sample(grain_quarters(grain))
    }

    /// The musical place of a sample: the nearest tick if that tick is this
    /// very sample, so what was put on the grid stays on it at any tempo;
    /// otherwise the nearest grain. Always the same sample when read back.
    pub fn grain_at(&self, sample: i64) -> i64 {
        let q = self.quarter(sample as f64);
        let tick = to_grain((q * TICKS_PER_QUARTER as f64).round() / TICKS_PER_QUARTER as f64);
        if self.grain_sample(tick) == sample {
            tick
        } else {
            to_grain(q)
        }
    }

    /// Where its steps of constant tempo meet between two places, each
    /// strictly inside them, in grains.
    pub(crate) fn changes_between(&self, from: i64, to: i64) -> impl Iterator<Item = i64> + '_ {
        let first = self.step_at(grain_quarters(from)) + 1;
        let steps = self.from[first.min(self.from.len())..].iter();
        steps
            .map(|&q| to_grain(q))
            .skip_while(move |g| *g <= from)
            .take_while(move |g| *g < to)
    }

    /// The tempo playing at a place in quarter notes.
    pub fn bpm_at(&self, quarter: f64) -> f64 {
        self.bpm[self.step_at(quarter)]
    }

    /// The tempo from a grain on. A step's own grain, as `changes_between`
    /// has it, may be a hair before the step: that is the new tempo too.
    pub(crate) fn bpm_from(&self, grain: i64) -> f64 {
        let i = self.step_at(grain_quarters(grain));
        let next = self.from.get(i + 1);
        let there = next.is_some_and(|&q| to_grain(q) <= grain);
        self.bpm[i + usize::from(there)]
    }

    /// The fewest samples a quarter note lasts anywhere between two places
    /// in quarter notes.
    pub fn fastest(&self, from: f64, to: f64) -> f64 {
        let (a, b) = (self.step_at(from), self.step_at(to));
        let some = self.per_quarter[a..=b.max(a)].iter();
        some.copied().fold(f64::INFINITY, f64::min)
    }

    /// Samples to a quarter note at a place in quarter notes.
    pub fn frames_per_quarter(&self, quarter: f64) -> f64 {
        self.per_quarter[self.step_at(quarter)]
    }

    fn meter_index(&self, quarter: f64) -> usize {
        self.meter_from.partition_point(|&f| f <= quarter).max(1) - 1
    }

    /// The meter at a place in quarter notes.
    pub fn meter_at(&self, quarter: f64) -> Meter {
        self.meters[self.meter_index(quarter)].meter
    }

    /// The meter of a bar (the first is 1).
    pub fn meter_of_bar(&self, bar: i64) -> Meter {
        self.meters[self.meters.partition_point(|m| m.bar <= bar).max(1) - 1].meter
    }

    /// Where a bar (the first is 1) starts, in quarter notes.
    pub fn bar_quarter(&self, bar: i64) -> f64 {
        let i = self.meters.partition_point(|m| m.bar <= bar).max(1) - 1;
        self.meter_from[i] + (bar - self.meters[i].bar) as f64 * self.meters[i].meter.quarters()
    }

    /// Which bar and beat a place in quarter notes is in. A place that is a
    /// beat, but for the last digits of the arithmetic, is that beat.
    pub fn bar_beat(&self, quarter: f64) -> BarBeat {
        const SLACK: f64 = 1e-9;
        let quarter = if quarter.is_finite() { quarter } else { 0.0 };
        let i = self.meter_index(quarter + SLACK);
        let MeterChange { bar, meter } = self.meters[i];
        let beats = (quarter - self.meter_from[i]) / meter.beat_quarters();
        let whole = (beats + SLACK).floor();
        let per_bar = i64::from(meter.beats);
        let whole_beats = whole as i64;
        BarBeat {
            bar: bar + whole_beats.div_euclid(per_bar),
            beat: whole_beats.rem_euclid(per_bar) + 1,
            part: (beats - whole).clamp(0.0, 1.0 - f64::EPSILON),
        }
    }

    /// How many beats of the meter there are from the song's start to here,
    /// as Tracktion counts them: a beat is the meter's own unit.
    pub fn meter_beats(&self, quarter: f64) -> f64 {
        let i = self.meter_index(quarter);
        let into = (quarter - self.meter_from[i]) / self.meters[i].meter.beat_quarters();
        self.meter_beats[i] as f64 + into
    }

    /// What the map says beyond the start tempo and meter, for a freeze's
    /// fingerprint; nothing for a song that has neither change.
    pub fn changes_text(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        if self.is_steady() {
            return out;
        }
        for t in &self.tempos {
            let _ = write!(out, "|{}:{}{}", t.at, t.bpm, if t.ramp { "/" } else { "" });
        }
        for m in &self.meters {
            let _ = write!(out, "|{}:{}", m.bar, m.meter);
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests;
