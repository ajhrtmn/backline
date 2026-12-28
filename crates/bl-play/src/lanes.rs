//! Which of a row's automation lanes play, and what each moves there
//! (ADR-0014): made ready once and shared from song to song.

use crate::plugins::{catalogue_settings, run_by, spec_of};
use crate::song::EngineSong;
use crate::types::{EnginePlugin, LaneLine, RunBy};
use bl_dsp::automation::{Curve, Travel};
use bl_dsp::BLEND;
use bl_edit::lanes;
use bl_model::{Insert, Lane, LanePoint, LaneTarget, TempoMap};
use std::sync::Arc;

/// How close Tracktion's straight lines come to a lane, of the travel.
const NEAR: f64 = 1.0 / 1024.0;

/// What a lane moves, in a row as the engine has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Fader,
    Pan,
    Mute,
    /// The nth of the row's sends.
    Send(usize),
    /// Of the insert in a slot: a setting of one of Backline's, by number
    /// (its blend comes after its own).
    Insert(usize, usize),
    /// How much is heard of one it doesn't run.
    Blend(usize),
    /// A parameter of one it doesn't run itself: its name there, or
    /// (Airwindows) its number.
    Hosted(usize, String),
    Instrument(usize),
    HostedInstrument(String),
    /// Of the nth MIDI FX that plays: a setting.
    MidiFx(usize, usize),
}

/// A lane that plays, before it's worked out.
#[derive(Clone, Debug)]
pub struct Played {
    pub place: Place,
    travel: Travel,
    points: Arc<[LanePoint]>,
}

#[cfg(test)]
impl Played {
    /// One of a few lanes, for the tests of the steps.
    pub(crate) fn of(place: Place, which: u8) -> Played {
        let point = |k: u8| LanePoint::new(i64::from(k) * 480_000, f64::from(k ^ which) * 0.25);
        Played {
            place,
            travel: Travel::Share,
            points: (0..=which).map(point).collect(),
        }
    }
}

/// The lanes of one row, or the master, made ready.
#[derive(Clone, Debug, Default)]
pub struct RowLanes(Vec<(Played, Arc<Curve>)>);

/// Where the engine has a setting, on a strip with these plugins (as the
/// song has them; `live` ones run) and sends, and how it travels.
pub fn place_of<'a>(
    t: &LaneTarget,
    inserts: &[Insert],
    instrument: Option<&Insert>,
    midi_fx: impl Iterator<Item = &'a Insert> + Clone,
    sends: &[bl_model::NodeId],
) -> Option<(Place, Travel)> {
    let simple = |p: Place| Some((p, lanes::travel(t, std::iter::empty())?));
    let LaneTarget::Plugin { uid, param } = t else {
        return simple(match t {
            LaneTarget::Fader => Place::Fader,
            LaneTarget::Pan => Place::Pan,
            LaneTarget::Mute => Place::Mute,
            LaneTarget::Send(to) => Place::Send(sends.iter().position(|s| s == to)?),
            LaneTarget::Plugin { .. } => return None,
        });
    };
    let own = |i: &Insert| Some(spec_of(&i.kind)?.param(param)?.0);
    if let Some((slot, i)) = inserts.iter().enumerate().find(|(_, i)| i.uid == *uid) {
        let travel = lanes::plugin_travel(&i.kind, param)?;
        let place = match run_by(&i.kind) {
            RunBy::Backline if param == BLEND.id => {
                Place::Insert(slot, catalogue_settings(&i.kind))
            }
            RunBy::Engine | RunBy::Installed if param == BLEND.id => Place::Blend(slot),
            RunBy::Backline => Place::Insert(slot, own(i)?),
            RunBy::Engine if bl_dsp::is_airwindows(&i.kind) => {
                Place::Hosted(slot, format!("#{}", own(i)?))
            }
            RunBy::Engine => Place::Hosted(slot, bl_dsp::engine_setting(&i.kind, param)?.into()),
            RunBy::Installed => Place::Hosted(slot, param.clone()),
            _ => return None,
        };
        return Some((place, travel));
    }
    if param == BLEND.id {
        return None; // nothing goes in
    }
    if let Some(i) = instrument.filter(|i| i.uid == *uid) {
        let travel = lanes::plugin_travel(&i.kind, param)?;
        let place = match run_by(&i.kind) {
            RunBy::Backline => Place::Instrument(own(i)?),
            RunBy::Installed => Place::HostedInstrument(param.clone()),
            _ => return None,
        };
        return Some((place, travel));
    }
    let (n, i) = midi_fx.enumerate().find(|(_, i)| i.uid == *uid)?;
    let travel = lanes::plugin_travel(&i.kind, param)?;
    Some((Place::MidiFx(n, own(i)?), travel))
}

/// Which lanes play, on such a strip.
pub fn played<'a>(
    list: &[Lane],
    inserts: &[Insert],
    instrument: Option<&Insert>,
    midi_fx: impl Iterator<Item = &'a Insert> + Clone,
    sends: &[bl_model::NodeId],
) -> Vec<Played> {
    let place = |t: &LaneTarget| place_of(t, inserts, instrument, midi_fx.clone(), sends);
    let playing = list.iter().filter(|l| l.plays());
    playing
        .filter_map(|l| {
            let (place, travel) = place(&l.target)?;
            Some(Played {
                place,
                travel,
                points: l.points.clone(),
            })
        })
        .collect()
}

impl RowLanes {
    pub const NONE: RowLanes = RowLanes(Vec::new());

    /// Worked out by `map`; those `last` had by the same map are shared.
    pub fn new(list: Vec<Played>, map: &TempoMap, last: Option<&RowLanes>) -> RowLanes {
        let had = |p: &Played| {
            let all = last.into_iter().flat_map(|l| &l.0);
            all.filter(|(q, c)| Arc::ptr_eq(&q.points, &p.points) && *c.travel() == p.travel)
                .map(|(_, c)| c.clone())
                .next()
        };
        let ready = list.into_iter().filter_map(|p| {
            let c = match had(&p) {
                Some(c) => c,
                None => Arc::new(lanes::curve(&p.points, p.travel, map)?),
            };
            Some((p, c))
        });
        RowLanes(ready.collect())
    }

    /// The curve at a place, if a lane holds it.
    pub fn at(&self, place: &Place) -> Option<&Arc<Curve>> {
        self.0.iter().find(|(p, _)| p.place == *place).map(|l| &l.1)
    }

    fn some<T>(&self, pick: impl Fn(&Place) -> Option<T>) -> Vec<(T, Arc<Curve>)> {
        let all = self.0.iter();
        all.filter_map(|(p, c)| Some((pick(&p.place)?, c.clone())))
            .collect()
    }

    pub fn strip(&self) -> [Option<&Arc<Curve>>; 3] {
        [Place::Fader, Place::Pan, Place::Mute].map(|p| self.at(&p))
    }

    pub fn insert(&self, slot: usize) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| match p {
            Place::Insert(s, i) if *s == slot => Some(*i),
            _ => None,
        })
    }

    /// Of the blend Backline does around a plugin it doesn't run, as the
    /// first and only setting of what does it.
    pub fn blend(&self, slot: usize) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| (*p == Place::Blend(slot)).then_some(0))
    }

    pub fn hosted(&self, slot: Option<usize>) -> Vec<(String, Arc<Curve>)> {
        self.some(|p| match (p, slot) {
            (Place::Hosted(s, name), Some(slot)) if *s == slot => Some(name.clone()),
            (Place::HostedInstrument(name), None) => Some(name.clone()),
            _ => None,
        })
    }

    pub fn instrument(&self) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| match p {
            Place::Instrument(i) => Some(*i),
            _ => None,
        })
    }

    pub fn midi_fx(&self) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| match p {
            Place::MidiFx(n, i) => Some(fx_setting(*n, *i)),
            _ => None,
        })
    }

    /// Whether what's in one slot follows the same lanes as what's in
    /// another of `o`.
    pub fn same_insert(&self, slot: usize, o: &RowLanes, at: usize) -> bool {
        same_lanes(&self.insert(slot), &o.insert(at))
            && same_lanes(&self.hosted(Some(slot)), &o.hosted(Some(at)))
            && same_lanes(&self.blend(slot), &o.blend(at))
    }

    pub fn same_instrument(&self, o: &RowLanes) -> bool {
        same_lanes(&self.instrument(), &o.instrument())
            && same_lanes(&self.midi_fx(), &o.midi_fx())
            && same_lanes(&self.hosted(None), &o.hosted(None))
    }
}

pub fn same_curve(a: Option<&Arc<Curve>>, b: Option<&Arc<Curve>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
        _ => false,
    }
}

/// Whether two lists of lanes hold the same settings the same way.
pub fn same_lanes<T: PartialEq>(a: &[(T, Arc<Curve>)], b: &[(T, Arc<Curve>)]) -> bool {
    let mut both = a.iter().zip(b);
    a.len() == b.len() && both.all(|(a, b)| a.0 == b.0 && same_curve(Some(&a.1), Some(&b.1)))
}

/// A MIDI FX's setting as one number.
pub fn fx_setting(fx: usize, setting: usize) -> usize {
    fx << 16 | setting
}
pub fn fx_and_setting(n: usize) -> (usize, usize) {
    (n >> 16, n & 0xffff)
}

/// The lanes of a plugin Tracktion automates, as the straight lines it
/// knows, in seconds.
pub fn lines(song: &EngineSong, row: i32, slot: Option<usize>) -> Vec<LaneLine> {
    let rate = f64::from(song.rate().max(1));
    let list = song.lanes_of(row).hosted(slot);
    list.into_iter()
        .map(|(param, c)| {
            let (index, param) = named(song, row, slot, param);
            // Nothing in a song is before its start.
            let at = |f: f64| (f / rate).max(0.0);
            let all = c.lines(NEAR).into_iter();
            let (mut times, mut values): (Vec<f64>, Vec<f32>) =
                all.map(|(f, v)| (at(f), v as f32)).unzip();
            // Tracktion takes a line of one point for none.
            if let ([t], [v]) = (&times[..], &values[..]) {
                (times, values) = (vec![*t, t + 1.0], vec![*v, *v]);
            }
            LaneLine {
                param,
                index,
                times,
                values,
            }
        })
        .collect()
}

/// A parameter as Tracktion finds it: by number (Airwindows) or by name.
pub fn named(song: &EngineSong, row: i32, slot: Option<usize>, param: String) -> (i32, String) {
    match param.strip_prefix('#').and_then(|n| n.parse().ok()) {
        Some(n) if song.is_airwindows(row, slot) => (n, String::new()),
        _ => (-1, param),
    }
}

pub(crate) fn is_airwindows(i: Option<&EnginePlugin>) -> bool {
    i.is_some_and(|i| bl_dsp::is_airwindows(&i.kind))
}
