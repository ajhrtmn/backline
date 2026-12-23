//! The tempo an audio clip's recording was made at (ADR-0012): what lets it
//! follow the song. Every beat of the recording is at a frame this says, and
//! every beat of the song at a sample the song's map says, so following is
//! nothing more than playing each beat's frame at that beat's sample.
//!
//! Most recordings have one tempo. One made across a ramp keeps the piece of
//! the song's map it was made along, so it plays untouched until that
//! changes, and then goes where the new map says.

use crate::clips::GainPoint;
use crate::tempo::{grain_quarters, nearest, to_grain, MAX_CHANGES};
use crate::{Clip, Meter, Repeat, TempoChange, TempoId, TempoMap, GRAINS_PER_TICK};
use loro::LoroValue;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Where the beats of a recording are, as it was made.
#[derive(Clone, Serialize, Deserialize)]
pub struct Recorded {
    map: Arc<TempoMap>,
    /// Where in `map` the recording starts, in grains.
    origin: i64,
    /// Samples in its file before that: the earlier times round, in a pass
    /// of a cycle recorded where the tempo changes (its beats start with
    /// the pass, not with the file).
    #[serde(default)]
    lead: f64,
}

/// At one tempo, that's all there is to it: `map` may be the song's own,
/// shared, with meters that mean nothing to a recording.
impl PartialEq for Recorded {
    fn eq(&self, o: &Recorded) -> bool {
        if self.lead != o.lead {
            return false;
        }
        if self.map.one_tempo() && o.map.one_tempo() {
            return self.map.start_bpm() == o.map.start_bpm() && self.map.rate() == o.map.rate();
        }
        self.origin == o.origin && self.map == o.map
    }
}

/// A freeze's fingerprint is made from this (see `Clip`'s `Debug`).
impl std::fmt::Debug for Recorded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.map.start_bpm())?;
        if !self.map.one_tempo() {
            write!(f, "@{}{}", self.origin, self.map.changes_text())?;
        }
        if self.lead != 0.0 {
            write!(f, "+{}", self.lead)?;
        }
        Ok(())
    }
}

impl Recorded {
    /// At the one tempo of `map`.
    pub(crate) fn at(map: Arc<TempoMap>) -> Recorded {
        Recorded {
            map,
            origin: 0,
            lead: 0.0,
        }
    }

    /// At one tempo throughout.
    pub fn steady(bpm: f64, rate: u32) -> Recorded {
        Recorded::at(Arc::new(TempoMap::steady(bpm, Meter::default(), rate)))
    }

    /// Along the song, from `from` to `to` (grains): what's recorded there
    /// plays as it was, until the song's tempo changes.
    pub(crate) fn along(map: &Arc<TempoMap>, from: i64, to: i64) -> Recorded {
        if map.one_tempo() {
            return Recorded::at(map.clone());
        }
        let all = map.tempos();
        let grains = |t: &TempoChange| t.at * GRAINS_PER_TICK;
        let first = all.partition_point(|t| grains(t) <= from).max(1) - 1;
        // On to the first change past the end: a ramp needs to know where
        // it's going.
        let last = all.partition_point(|t| grains(t) < to).max(first + 1);
        let last = if all[last - 1].ramp { last + 1 } else { last };
        let part = &all[first..last.min(all.len())];
        if part.len() == 1 {
            return Recorded::steady(part[0].bpm, map.rate());
        }
        let shift = part[0].at;
        Recorded {
            map: Arc::new(on_its_own(
                map.rate(),
                part.iter().map(|t| (t.at - shift, t.bpm, t.ramp)),
            )),
            origin: from - shift * GRAINS_PER_TICK,
            lead: 0.0,
        }
    }

    /// The same, `lead` samples into its file.
    pub(crate) fn after(self, lead: i64) -> Recorded {
        let lead = lead.max(0) as f64;
        Recorded { lead, ..self }
    }

    /// One tempo from start to end.
    pub fn one_tempo(&self) -> Option<f64> {
        self.map.one_tempo().then(|| self.map.start_bpm())
    }

    /// The tempo the recording has at a place in it (grains).
    pub(crate) fn bpm_at(&self, grain: i64) -> f64 {
        self.map.bpm_at(grain_quarters(self.origin + grain))
    }

    /// Where a place in the recording is, in samples from its start as it
    /// was recorded.
    pub(crate) fn frames(&self, grain: f64) -> f64 {
        let q = |g: f64| g / crate::GRAINS_PER_QUARTER as f64;
        let origin = self.origin as f64;
        self.lead + self.map.frame(q(origin + grain)) - self.map.frame(q(origin))
    }

    /// Where the tempo changes between two places in the recording, in
    /// grains, each inside them.
    pub(crate) fn changes(&self, from: i64, to: i64) -> impl Iterator<Item = i64> + '_ {
        let (a, b) = (self.origin + from, self.origin + to);
        self.map.changes_between(a, b).map(move |g| g - self.origin)
    }

    fn grain(&self, frames: f64) -> i64 {
        let frames = frames - self.lead;
        if self.map.one_tempo() {
            return self.map.grain_at(nearest(frames));
        }
        let from = self.map.frame(grain_quarters(self.origin));
        to_grain(self.map.quarter(from + frames)) - self.origin
    }

    /// The recording itself made `k` times as long, beats and all.
    pub(crate) fn longer(&self, k: f64) -> Recorded {
        let lead = self.lead * k;
        if self.map.one_tempo() {
            return Recorded {
                lead,
                ..self.clone()
            };
        }
        let tempos = self.map.tempos().iter().map(|t| {
            let at = (t.at as f64 * k).round() as i64;
            (at, t.bpm, t.ramp)
        });
        Recorded {
            map: Arc::new(on_its_own(self.map.rate(), tempos)),
            origin: (self.origin as f64 * k).round() as i64,
            lead,
        }
    }

    /// A clip counted in grains, in the samples it has as it was recorded.
    /// Only what's inside it: where it starts is up to the song.
    pub(crate) fn laid_out(&self, lane: &Clip) -> Clip {
        let f = |g: i64| self.frames(g as f64);
        turned(lane, f, nearest)
    }

    /// The other way: a clip's samples, as recorded, counted in grains.
    pub(crate) fn lane(&self, clip: &Clip) -> Clip {
        turned(clip, |s| self.grain(s as f64) as f64, |x| x as i64)
    }

    /// As it's stored: a tempo, or where the recording starts in quarter
    /// notes and the changes from there on, with the samples before it
    /// between them if there are any.
    pub(crate) fn stored(&self) -> LoroValue {
        if let Some(bpm) = self.one_tempo().filter(|_| self.lead == 0.0) {
            return LoroValue::Double(bpm);
        }
        let mut out = vec![LoroValue::Double(grain_quarters(self.origin))];
        out.extend((self.lead != 0.0).then_some(LoroValue::Double(self.lead)));
        out.extend(self.map.tempos().iter().map(|t| {
            LoroValue::List(
                vec![
                    LoroValue::I64(t.at),
                    LoroValue::Double(t.bpm),
                    LoroValue::Bool(t.ramp),
                ]
                .into(),
            )
        }));
        LoroValue::List(out.into())
    }

    /// `None` for what no recording could have.
    pub(crate) fn from_stored(v: &LoroValue, near: &Arc<TempoMap>) -> Option<Recorded> {
        let number = |v: &LoroValue| match v {
            LoroValue::Double(x) if x.is_finite() => Some(*x),
            LoroValue::I64(x) => Some(*x as f64),
            _ => None,
        };
        if let Some(bpm) = number(v) {
            // Shared where it can be: most clips have the song's first tempo.
            return Some(if near.one_tempo() && near.start_bpm() == bpm {
                Recorded::at(near.clone())
            } else {
                Recorded::steady(bpm, near.rate())
            });
        }
        let LoroValue::List(f) = v else { return None };
        let origin = crate::place::grains_from(number(f.first()?)?)?;
        let changes = f.iter().skip(1).take(MAX_CHANGES).filter_map(|c| {
            let LoroValue::List(c) = c else { return None };
            let LoroValue::I64(at) = c.first()? else {
                return None;
            };
            Some((
                *at,
                number(c.get(1)?)?,
                matches!(c.get(2), Some(LoroValue::Bool(true))),
            ))
        });
        let map = on_its_own(near.rate(), changes);
        let lead = f.get(1).and_then(number).unwrap_or(0.0);
        Some(Recorded {
            origin: if map.one_tempo() { 0 } else { origin },
            map: Arc::new(map),
            lead: lead.clamp(0.0, (1i64 << 52) as f64),
        })
    }
}

/// A map of tempos alone. Its ids only have to differ.
fn on_its_own(rate: u32, tempos: impl Iterator<Item = (i64, f64, bool)>) -> TempoMap {
    let tempos = tempos.enumerate().map(|(i, (at, bpm, ramp))| TempoChange {
        id: TempoId(i.to_string()),
        at,
        bpm,
        ramp,
    });
    TempoMap::new(rate, tempos.collect(), Vec::new())
}

/// The inside of a clip in another count: `to` says where a place in its
/// content is in it, `whole` makes that a whole number. Every pass of a loop
/// is as long as the first.
fn turned(c: &Clip, to: impl Fn(i64) -> f64, whole: impl Fn(f64) -> i64) -> Clip {
    let offset = to(c.offset);
    let r = c.repeat;
    let from = to(r.from);
    let round = to(r.end()) - from;
    // From the clip's start, however many times round.
    let after = |x: i64| {
        if !c.is_looped() {
            return to(c.offset.saturating_add(x)) - offset;
        }
        let into = (c.offset - r.from).saturating_add(x);
        let (times, rest) = (into.div_euclid(r.length), into.rem_euclid(r.length));
        times as f64 * round + to(r.from + rest) - offset
    };
    let mut out = c.clone();
    let end = after(c.length);
    out.length = whole(end).max(1);
    out.offset = whole(offset).max(0);
    out.repeat = Repeat::default();
    if c.is_looped() {
        out.repeat.from = whole(from).clamp(0, out.offset);
        out.repeat.length = whole(round).max(out.offset - out.repeat.from + 1);
    }
    out.fade_in.length = whole(after(c.fade_in.length)).max(0);
    out.fade_out.length = whole(end - after(c.length - c.fade_out.length)).max(0);
    let point = |p: &GainPoint| GainPoint {
        at: whole(after(p.at)).max(0),
        db: p.db,
    };
    out.gain_points = c.gain_points.iter().map(point).collect();
    out.mend();
    out
}
