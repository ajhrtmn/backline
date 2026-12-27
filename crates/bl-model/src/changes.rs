//! Tempo and meter changes in the song (ADR-0011): how they're stored, read
//! and edited.
//!
//! They live in the `song` map, one entry each, so two people changing
//! different ones both keep theirs, and a song without any saves exactly as
//! it did before there were any:
//! - `tempo_map/<id>`: `[quarter note, bpm, ramps to the next]`
//! - `meter_map/<bar>`: `[beats, unit]`
//! - `tempo_bpm`, `meter_beats`, `meter_unit`: what the song starts in, as
//!   ever; `tempo_ramp`: whether the start tempo ramps to the first change.
//! - `clips_tempo`: the one tempo the song had until it was first changed.
//!   Clips without a musical place of their own are read through it, and
//!   so is the tempo of recordings that don't say theirs.
//! - `clips_recorded`: that's so. Songs whose tempo was changed before
//!   clips could be stretched don't have it until it's changed again.

use crate::tempo::{quarters, MAX_CHANGES, MAX_METER_BAR};
use crate::{
    get_bool, get_f64, limits, ClipId, Meter, MeterChange, ModelError, Project, Result,
    TempoChange, TempoId, TempoMap, MAX_TICK, TICKS_PER_QUARTER,
};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use std::sync::Arc;

const TEMPO: &str = "tempo_map/";
const METER: &str = "meter_map/";
/// The change an arrangement has the song start with: its id, for when it's
/// moved away from there again.
const STARTS_WITH: &str = "tempo_start_was";
/// The same for the first bar's meter, which has no id.
const METER_STARTS: &str = "meter_start_was";

/// What clips are placed with: the map, and for clips without a musical
/// place, the single tempo they were placed at.
#[derive(Debug, Clone)]
pub(crate) struct SongTime {
    pub map: Arc<TempoMap>,
    /// `None` while the song has only ever had one tempo: its clips are
    /// where their samples say, and no musical place is kept.
    pub before: Option<Arc<TempoMap>>,
    /// Every recording's tempo is known: its own, or `before`'s.
    pub recorded: bool,
}

fn number(v: &LoroValue) -> Option<f64> {
    match v {
        LoroValue::Double(x) => Some(*x),
        LoroValue::I64(x) => Some(*x as f64),
        _ => None,
    }
}

fn tempo_from(id: &str, v: &LoroValue) -> Option<TempoChange> {
    let LoroValue::List(f) = v else { return None };
    let at = number(f.first()?).filter(|q| q.is_finite() && q.abs() < 1e9)?;
    let at = (at * TICKS_PER_QUARTER as f64).round() as i64;
    // The start tempo is the song's own; nothing else sits there.
    (at > 0 && !id.is_empty() && id.len() <= 64 && id != TempoId::START).then(|| TempoChange {
        id: TempoId(id.into()),
        at,
        bpm: number(f.get(1).unwrap_or(&LoroValue::Null)).unwrap_or(f64::NAN),
        ramp: matches!(f.get(2), Some(LoroValue::Bool(true))),
    })
}

fn meter_from(bar: &str, v: &LoroValue) -> Option<MeterChange> {
    let LoroValue::List(f) = v else { return None };
    // Only as we write it: "05" isn't a second bar 5.
    let n: i64 = bar.parse().ok().filter(|n: &i64| n.to_string() == bar)?;
    let part = |i: usize| f.get(i).and_then(number).filter(|x| x.is_finite());
    let meter = Meter {
        beats: part(0)?.clamp(0.0, 255.0) as u8,
        unit: part(1)?.clamp(0.0, 255.0) as u8,
    };
    (n > 1).then_some(MeterChange { bar: n, meter })
}

pub(crate) fn read_time(song: &LoroMap) -> SongTime {
    let rate = limits::sample_rate(get_f64(song, "sample_rate").unwrap_or(48_000.0));
    let start = limits::tempo(get_f64(song, "tempo_bpm").unwrap_or(120.0));
    let meter = crate::song::read(song).meter;
    let mut tempos = vec![TempoChange {
        id: TempoId::start(),
        at: 0,
        bpm: start,
        ramp: get_bool(song, "tempo_ramp").unwrap_or(false),
    }];
    let mut meters = vec![MeterChange { bar: 1, meter }];
    song.for_each(|k, v| {
        let ValueOrContainer::Value(v) = v else {
            return;
        };
        if let Some(id) = k.strip_prefix(TEMPO) {
            tempos.extend(tempo_from(id, &v));
        } else if let Some(bar) = k.strip_prefix(METER) {
            meters.extend(meter_from(bar, &v));
        }
    });
    let map = Arc::new(TempoMap::new(rate, tempos, meters));
    let before = get_f64(song, "clips_tempo")
        .or((!map.one_tempo()).then_some(start))
        .map(|bpm| Arc::new(TempoMap::steady(limits::tempo(bpm), Meter::default(), rate)));
    SongTime {
        map,
        before,
        recorded: get_bool(song, "clips_recorded").unwrap_or(false),
    }
}

fn finite(bpm: f64) -> Result<f64> {
    if bpm.is_finite() {
        Ok(limits::tempo(bpm))
    } else {
        Err(ModelError::Invalid(format!("tempo {bpm} is not a number")))
    }
}

fn check_place(at: i64) -> Result<i64> {
    if (0..=MAX_TICK).contains(&at) {
        Ok(at)
    } else {
        Err(ModelError::Invalid(
            "a tempo change goes between the song's start and its 400,000th quarter note".into(),
        ))
    }
}

/// What to change about one tempo change; `None` leaves it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TempoEdit {
    /// In ticks from the song's start.
    pub at: Option<i64>,
    pub bpm: Option<f64>,
    pub ramp: Option<bool>,
}

impl Project {
    fn song(&self) -> LoroMap {
        self.doc().get_map("song")
    }

    /// The song's tempo and meter, from start to end.
    pub fn tempo_map(&self) -> Arc<TempoMap> {
        self.song_time().map
    }

    /// The tempo the song starts in, clamped to the model's limits. Clips
    /// that follow the song keep their bars.
    pub fn set_tempo(&mut self, bpm: f64) -> Result<()> {
        let edit = TempoEdit {
            bpm: Some(bpm),
            ..TempoEdit::default()
        };
        self.edit_tempo(&TempoId::start(), edit)
    }

    /// Change the tempo at `at` (ticks from the song's start). Where there
    /// is a change already, that one is changed. Returns its id.
    pub fn add_tempo(&mut self, at: i64, bpm: f64, ramp: bool) -> Result<TempoId> {
        let (at, bpm) = (check_place(at)?, finite(bpm)?);
        let map = self.tempo_map();
        let there = map.tempos().iter().find(|t| t.at == at);
        if let Some(t) = there {
            let edit = TempoEdit {
                at: None,
                bpm: Some(bpm),
                ramp: Some(ramp),
            };
            self.edit_tempo(&t.id, edit)?;
            return Ok(t.id.clone());
        }
        if map.tempos().len() >= MAX_CHANGES {
            return Err(ModelError::Invalid(format!(
                "a song holds at most {MAX_CHANGES} tempo changes"
            )));
        }
        self.together(|p| {
            p.remember_clips()?;
            let id = TempoId(p.fresh_id("t"));
            p.write_tempo(&TempoChange {
                id: id.clone(),
                at,
                bpm,
                ramp,
            })?;
            p.doc().commit();
            Ok(id)
        })
    }

    /// Move a tempo change, or change its tempo or whether it ramps to the
    /// next one. One undo step; nothing at all if nothing changes.
    pub fn edit_tempo(&mut self, id: &TempoId, edit: TempoEdit) -> Result<()> {
        let map = self.tempo_map();
        let was = find(&map, id)?;
        let mut now = was.clone();
        if let Some(bpm) = edit.bpm {
            now.bpm = finite(bpm)?;
        }
        if let Some(ramp) = edit.ramp {
            now.ramp = ramp;
        }
        if let Some(at) = edit.at {
            now.at = check_place(at)?;
            if now.at != was.at {
                if id.is_start() {
                    return Err(ModelError::Invalid(
                        "the start tempo stays at the song's start".into(),
                    ));
                }
                if map.tempos().iter().any(|t| t.at == now.at) {
                    return Err(ModelError::Invalid(
                        "there's a tempo change at that place already".into(),
                    ));
                }
            }
        }
        if now == *was {
            return Ok(());
        }
        self.together(|p| {
            p.remember_clips()?;
            p.write_tempo(&now)?;
            p.doc().commit();
            Ok(())
        })
    }

    pub fn remove_tempo(&mut self, id: &TempoId) -> Result<()> {
        find(&self.tempo_map(), id)?;
        if id.is_start() {
            return Err(ModelError::Invalid(
                "the song has to start in some tempo; change it instead".into(),
            ));
        }
        self.together(|p| {
            p.remember_clips()?;
            p.song().delete(&format!("{TEMPO}{id}"))?;
            p.doc().commit();
            Ok(())
        })
    }

    fn write_tempo(&self, t: &TempoChange) -> Result<()> {
        let song = self.song();
        if t.id.is_start() {
            song.insert("tempo_bpm", t.bpm)?;
            if t.ramp {
                song.insert("tempo_ramp", true)?;
            } else if song.get("tempo_ramp").is_some() {
                song.delete("tempo_ramp")?;
            }
            return Ok(());
        }
        let v = vec![
            LoroValue::Double(quarters(t.at)),
            LoroValue::Double(t.bpm),
            LoroValue::Bool(t.ramp),
        ];
        song.insert(&format!("{TEMPO}{}", t.id), LoroValue::List(v.into()))?;
        Ok(())
    }

    /// Bars are in `meter` from `bar` on (the first bar is 1).
    pub fn add_meter(&mut self, bar: i64, meter: Meter) -> Result<()> {
        let m = Meter::new(meter.beats, meter.unit)?;
        if bar == 1 {
            return self.set_meter(m);
        }
        if !(1..=MAX_METER_BAR).contains(&bar) {
            return Err(ModelError::Invalid(format!(
                "a meter change goes at a bar from 1 to {MAX_METER_BAR}, not {bar}"
            )));
        }
        let map = self.tempo_map();
        let there = map.meters().iter().any(|c| c.bar == bar);
        if !there && map.meters().len() >= MAX_CHANGES {
            return Err(ModelError::Invalid(format!(
                "a song holds at most {MAX_CHANGES} meter changes"
            )));
        }
        let v = vec![
            LoroValue::I64(i64::from(m.beats)),
            LoroValue::I64(i64::from(m.unit)),
        ];
        self.song()
            .insert(&format!("{METER}{bar}"), LoroValue::List(v.into()))?;
        self.doc().commit();
        Ok(())
    }

    /// Take the meter change at `bar` away; the meter before it goes on.
    pub fn remove_meter(&mut self, bar: i64) -> Result<()> {
        if bar == 1 {
            return Err(ModelError::Invalid(
                "the song has to start in some meter; change it instead".into(),
            ));
        }
        if !self.tempo_map().meters().iter().any(|c| c.bar == bar) {
            return Err(ModelError::Invalid(format!(
                "the meter doesn't change at bar {bar}"
            )));
        }
        self.song().delete(&format!("{METER}{bar}"))?;
        self.doc().commit();
        Ok(())
    }

    /// Before the song's tempo changes for the first time: write down the
    /// bar each clip that follows is on. From then on clips are kept in
    /// musical time; the tempo they were all placed at is kept too, for a
    /// clip somebody else adds or moves without having heard of this.
    ///
    /// A song whose tempo was changed before clips could be stretched plays
    /// its recordings as they are at the tempo it has now: that becomes the
    /// tempo they were made at, once.
    pub(crate) fn remember_clips(&mut self) -> Result<()> {
        let song = self.song();
        let time = self.song_time();
        if time.recorded {
            return Ok(());
        }
        song.insert("clips_recorded", true)?;
        if song.get("clips_tempo").is_some() {
            return self.each_clip(|m| crate::clips::write_recorded(m, &time));
        }
        let before = match &time.before {
            Some(b) => b.clone(),
            None => time.map.clone(),
        };
        song.insert("clips_tempo", before.start_bpm())?;
        self.each_clip(|m| crate::clips::write_first_place(m, &before))
    }

    /// Make the song's tempo changes these, as part of the edit it's called
    /// in. `was` is what they are.
    pub(crate) fn set_tempos(
        &self,
        was: &[TempoChange],
        now: &[TempoChange],
        starts_with: Option<&TempoId>,
    ) -> Result<()> {
        if self.starts_with().as_ref() != starts_with {
            match starts_with {
                Some(id) => self.song().insert(STARTS_WITH, id.0.as_str())?,
                None => self.song().delete(STARTS_WITH)?,
            }
        }
        for id in self.stored_changes(TEMPO) {
            if !now.iter().any(|t| t.id.0 == id) {
                self.song().delete(&format!("{TEMPO}{id}"))?;
            }
        }
        for t in now.iter().filter(|t| !was.contains(t)) {
            self.write_tempo(t)?;
        }
        Ok(())
    }

    /// The same for its meter changes, each with whether it was put in by an
    /// [`crate::Arrangement`]: that's a third thing in its entry, which
    /// changes nothing about the bars.
    pub(crate) fn set_meters(
        &self,
        was: &[MeterChange],
        now: &[(MeterChange, bool)],
    ) -> Result<()> {
        let song = self.song();
        for bar in self.stored_changes(METER) {
            if !now.iter().any(|(m, _)| m.bar.to_string() == bar) {
                song.delete(&format!("{METER}{bar}"))?;
            }
        }
        let seams = self.meter_seams();
        for (m, seam) in now {
            if was.contains(m) && *seam == seams.contains(&m.bar) {
                continue;
            }
            let (beats, unit) = (i64::from(m.meter.beats), i64::from(m.meter.unit));
            if m.bar == 1 {
                song.insert("meter_beats", beats)?;
                song.insert("meter_unit", unit)?;
                if !seam {
                    song.insert(METER_STARTS, true)?;
                } else if song.get(METER_STARTS).is_some() {
                    song.delete(METER_STARTS)?;
                }
                continue;
            }
            let mut v = vec![LoroValue::I64(beats), LoroValue::I64(unit)];
            v.extend(seam.then_some(LoroValue::Bool(true)));
            song.insert(&format!("{METER}{}", m.bar), LoroValue::List(v.into()))?;
        }
        Ok(())
    }

    /// What's stored under keys that start with this, in order.
    fn stored_changes(&self, prefix: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.song()
            .for_each(|k, _| out.extend(k.strip_prefix(prefix).map(str::to_owned)));
        out.sort();
        out
    }

    /// Which change the song's start has become, if it was moved there.
    pub(crate) fn starts_with(&self) -> Option<TempoId> {
        let id = crate::get_str(&self.song(), STARTS_WITH)?;
        let free = !id.is_empty() && id.len() <= 64 && id != TempoId::START;
        let taken = self.song().get(&format!("{TEMPO}{id}")).is_some();
        (free && !taken).then_some(TempoId(id))
    }

    /// The bars where an arrangement put a meter change, or nobody did.
    pub(crate) fn meter_seams(&self) -> Vec<i64> {
        let mut out = Vec::new();
        if get_bool(&self.song(), METER_STARTS) != Some(true) {
            out.push(1);
        }
        self.song().for_each(|k, v| {
            let bar = k.strip_prefix(METER).and_then(|b| b.parse().ok());
            if let (Some(bar), ValueOrContainer::Value(LoroValue::List(f))) = (bar, v) {
                if matches!(f.get(2), Some(LoroValue::Bool(true))) {
                    out.push(bar);
                }
            }
        });
        out
    }

    /// Clips that follow the song keep their bars when the tempo changes;
    /// the others keep their own time, staying at their seconds. One undo
    /// step for them all.
    pub fn set_clips_follow(&mut self, ids: &[ClipId], follow: bool) -> Result<()> {
        let time = self.song_time();
        self.change_clips(ids, |c| {
            if follow {
                c.follow_song(&time.map, time.before.is_some());
            } else {
                c.keep_own_time(&time.map);
            }
        })
    }
}

fn find<'a>(map: &'a TempoMap, id: &TempoId) -> Result<&'a TempoChange> {
    map.tempos()
        .iter()
        .find(|t| t.id == *id)
        .ok_or_else(|| ModelError::Invalid(format!("there's no tempo change {id}")))
}

#[cfg(test)]
mod tests;
