//! Automation lanes on their way from the song to what plays them
//! (ADR-0014): which of a row's lanes play, made ready once and shared from
//! song to song, and the handles through which the audio thread reads them.

use crate::ffi::{BridgeInsert, BridgeLine};
use crate::publish::Published;
use crate::EngineSong;
use bl_dsp::automation::{Curve, LaneReader, LaneSet, Travel};
use bl_dsp::{GainStage, StripGains, BLEND};
use bl_edit::lanes;
use bl_model::{Insert, Lane, LanePoint, LaneTarget, TempoMap};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// How close Tracktion's straight lines come to a lane, of the travel.
const NEAR: f64 = 1.0 / 1024.0;

/// What a lane moves, in a row as the engine has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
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
pub(crate) struct Played {
    pub(crate) place: Place,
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
pub(crate) struct RowLanes(Vec<(Played, Arc<Curve>)>);

/// Where the engine has a setting, on a strip with these plugins (as the
/// song has them; `live` ones run) and sends, and how it travels.
pub(crate) fn place_of<'a>(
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
    let own = |i: &Insert| Some(crate::spec_of(&i.kind)?.param(param)?.0);
    if let Some((slot, i)) = inserts.iter().enumerate().find(|(_, i)| i.uid == *uid) {
        let travel = lanes::plugin_travel(&i.kind, param)?;
        let place = match crate::host_of(&i.kind) {
            0 if param == BLEND.id => Place::Insert(slot, crate::catalogue_settings(&i.kind)),
            1 | 2 if param == BLEND.id => Place::Blend(slot),
            0 => Place::Insert(slot, own(i)?),
            1 if bl_dsp::is_airwindows(&i.kind) => Place::Hosted(slot, format!("#{}", own(i)?)),
            1 => Place::Hosted(slot, bl_dsp::engine_setting(&i.kind, param)?.into()),
            2 => Place::Hosted(slot, param.clone()),
            _ => return None,
        };
        return Some((place, travel));
    }
    if param == BLEND.id {
        return None; // nothing goes in
    }
    if let Some(i) = instrument.filter(|i| i.uid == *uid) {
        let travel = lanes::plugin_travel(&i.kind, param)?;
        let place = match crate::host_of(&i.kind) {
            0 => Place::Instrument(own(i)?),
            2 => Place::HostedInstrument(param.clone()),
            _ => return None,
        };
        return Some((place, travel));
    }
    let (n, i) = midi_fx.enumerate().find(|(_, i)| i.uid == *uid)?;
    let travel = lanes::plugin_travel(&i.kind, param)?;
    Some((Place::MidiFx(n, own(i)?), travel))
}

/// Which lanes play, on such a strip.
pub(crate) fn played<'a>(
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
    pub(crate) const NONE: RowLanes = RowLanes(Vec::new());

    /// Worked out by `map`; those `last` had by the same map are shared.
    pub(crate) fn new(list: Vec<Played>, map: &TempoMap, last: Option<&RowLanes>) -> RowLanes {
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
    pub(crate) fn at(&self, place: &Place) -> Option<&Arc<Curve>> {
        self.0.iter().find(|(p, _)| p.place == *place).map(|l| &l.1)
    }

    fn some<T>(&self, pick: impl Fn(&Place) -> Option<T>) -> Vec<(T, Arc<Curve>)> {
        let all = self.0.iter();
        all.filter_map(|(p, c)| Some((pick(&p.place)?, c.clone())))
            .collect()
    }

    pub(crate) fn strip(&self) -> [Option<&Arc<Curve>>; 3] {
        [Place::Fader, Place::Pan, Place::Mute].map(|p| self.at(&p))
    }

    pub(crate) fn insert(&self, slot: usize) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| match p {
            Place::Insert(s, i) if *s == slot => Some(*i),
            _ => None,
        })
    }

    /// Of the blend Backline does around a plugin it doesn't run, as the
    /// first and only setting of what does it.
    pub(crate) fn blend(&self, slot: usize) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| (*p == Place::Blend(slot)).then_some(0))
    }

    pub(crate) fn hosted(&self, slot: Option<usize>) -> Vec<(String, Arc<Curve>)> {
        self.some(|p| match (p, slot) {
            (Place::Hosted(s, name), Some(slot)) if *s == slot => Some(name.clone()),
            (Place::HostedInstrument(name), None) => Some(name.clone()),
            _ => None,
        })
    }

    pub(crate) fn instrument(&self) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| match p {
            Place::Instrument(i) => Some(*i),
            _ => None,
        })
    }

    pub(crate) fn midi_fx(&self) -> Vec<(usize, Arc<Curve>)> {
        self.some(|p| match p {
            Place::MidiFx(n, i) => Some(fx_setting(*n, *i)),
            _ => None,
        })
    }

    /// Whether what's in one slot follows the same lanes as what's in
    /// another of `o`.
    pub(crate) fn same_insert(&self, slot: usize, o: &RowLanes, at: usize) -> bool {
        same(&self.insert(slot), &o.insert(at))
            && same(&self.hosted(Some(slot)), &o.hosted(Some(at)))
            && same(&self.blend(slot), &o.blend(at))
    }

    pub(crate) fn same_instrument(&self, o: &RowLanes) -> bool {
        same(&self.instrument(), &o.instrument())
            && same(&self.midi_fx(), &o.midi_fx())
            && same(&self.hosted(None), &o.hosted(None))
    }
}

pub(crate) fn same_curve(a: Option<&Arc<Curve>>, b: Option<&Arc<Curve>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
        _ => false,
    }
}

fn same<T: PartialEq>(a: &[(T, Arc<Curve>)], b: &[(T, Arc<Curve>)]) -> bool {
    let mut both = a.iter().zip(b);
    a.len() == b.len() && both.all(|(a, b)| a.0 == b.0 && same_curve(Some(&a.1), Some(&b.1)))
}

/// A MIDI FX's setting as one number.
pub(crate) fn fx_setting(fx: usize, setting: usize) -> usize {
    fx << 16 | setting
}
pub(crate) fn fx_and_setting(n: usize) -> (usize, usize) {
    (n >> 16, n & 0xffff)
}

// ---- a plugin's settings ------------------------------------------------------

/// The lanes of one plugin Backline runs, where it can read them as it
/// plays: `own` its settings, `fx` those of the MIDI FX before it.
pub struct SettingLanes {
    pub(crate) own: Arc<Published<LaneSet>>,
    pub(crate) fx: Arc<Published<LaneSet>>,
}

pub fn setting_lanes_new() -> Box<SettingLanes> {
    let none = || Arc::new(Published::new(Arc::new(LaneSet::default())));
    Box::new(SettingLanes {
        own: none(),
        fx: none(),
    })
}

fn put(to: &Published<LaneSet>, new: LaneSet) {
    let as_it_was = |now: &LaneSet| {
        now.rate == new.rate
            && same(&now.lanes, &new.lanes)
            && now.hands == new.hands
            && now.plugins == new.plugins
    };
    if !to.rt_read(|now, _| as_it_was(now)) {
        to.set(Arc::new(new));
    }
}

impl SettingLanes {
    /// Another handle on the same lanes.
    pub fn share(&self) -> Box<SettingLanes> {
        Box::new(SettingLanes {
            own: self.own.clone(),
            fx: self.fx.clone(),
        })
    }

    /// Not the audio thread: from here on, the lanes `song` has for the
    /// insert in `slot` of `row` (-1 the master).
    pub fn follow_insert(&self, song: &EngineSong, row: i32, slot: u32) {
        let lanes = song.lanes_of(row).insert(slot as usize);
        put(
            &self.own,
            song.lane_set(lanes, song.insert(row, slot as usize)),
        );
    }

    /// The lane of the blend around a plugin Backline doesn't run.
    pub fn follow_blend(&self, song: &EngineSong, row: i32, slot: u32) {
        let slot = slot as usize;
        let lanes = song.lanes_of(row).blend(slot);
        put(&self.own, song.blend_set(lanes, row, slot));
    }

    /// The same for the instrument of `row` and its MIDI FX.
    pub fn follow_instrument(&self, song: &EngineSong, row: i32) {
        let l = song.lanes_of(row);
        put(
            &self.own,
            song.lane_set(l.instrument(), song.instrument(row)),
        );
        put(&self.fx, song.lane_set(l.midi_fx(), song.midi_fx(row)));
    }

    /// In words, for comparing what the engine holds.
    pub fn describe(&self) -> String {
        let text = |p: &Published<LaneSet>| p.rt_read(|s, _| described(&s.lanes));
        text(&self.own) + &text(&self.fx)
    }
}

fn described(lanes: &[(usize, Arc<Curve>)]) -> String {
    let one = |(i, c): &(usize, Arc<Curve>)| format!(" lane {i}: {}", said(c));
    lanes.iter().map(one).collect()
}

fn said(c: &Curve) -> String {
    let k = c.knots();
    let sum: f64 = (1..)
        .zip(k)
        .map(|(i, k)| f64::from(i % 97) * (k.frame * 1e-4 + k.pos + k.bend * 0.1 + k.come(0.3)))
        .sum();
    format!("{} points {sum:.3}", k.len())
}

/// What the audio thread keeps to follow a plugin's lanes.
pub(crate) struct Follower {
    pub(crate) lanes: Arc<Published<LaneSet>>,
    pub(crate) reader: LaneReader,
    seen: u64,
}

impl Follower {
    pub(crate) fn new(rate: f64) -> Follower {
        Follower {
            lanes: setting_lanes_new().own,
            reader: LaneReader::new(rate),
            seen: 0,
        }
    }

    /// Audio thread, first in a block: whether other lanes play now. Then
    /// every setting is said again, those a lane let go of too.
    pub(crate) fn changed(&mut self, version: u64) -> bool {
        let changed = std::mem::replace(&mut self.seen, version) != version;
        if changed {
            self.reader.forget();
        }
        changed
    }
}

// ---- faders and sends ----------------------------------------------------------

/// What a fader or a send does now, where the audio thread can read it.
pub struct Gains(Arc<Published<StripGains>>);

pub fn gains_new() -> Box<Gains> {
    Box::new(Gains(Arc::new(Published::new(Arc::new(
        StripGains::default(),
    )))))
}

impl Gains {
    fn put(&self, g: StripGains) {
        if !self.0.rt_read(|now, _| *now == g) {
            self.0.set(Arc::new(g));
        }
    }

    /// Not the audio thread: be the fader, pan and mute of `row` (-1 the
    /// master).
    pub fn follow_strip(&self, song: &EngineSong, row: i32) {
        self.put(song.gains(row));
    }

    /// Be the level of one of its sends; before the fader, a mute lane
    /// counts too (after it, the fader has seen to that).
    pub fn follow_send(&self, song: &EngineSong, row: u32, send: u32) {
        self.put(song.send_gains(row as usize, send as usize));
    }

    /// Change nothing (a freeze is made before the fader).
    pub fn unity(&self) {
        self.put(StripGains::default());
    }

    /// The fader and the pan as set by hand (dB, -1 to 1).
    pub fn level_db(&self) -> f64 {
        self.0.rt_read(|g, _| g.level_db)
    }
    pub fn pan(&self) -> f64 {
        self.0.rt_read(|g, _| g.pan)
    }

    /// The lanes, in words.
    pub fn describe(&self) -> String {
        self.0.rt_read(|g, _| {
            let mut out = String::new();
            let lanes = [("fader", &g.level), ("pan", &g.pan_lane), ("mute", &g.mute)];
            for (name, c) in lanes {
                if let Some(c) = c {
                    out += &format!(" {name} lane {}", said(c));
                }
            }
            out
        })
    }
}

/// A gain stage as the engine runs it.
pub struct Fader {
    gains: Arc<Published<StripGains>>,
    /// Touched only by the audio thread, after creation.
    stage: UnsafeCell<(GainStage, u64)>,
    reset: AtomicBool,
}

// SAFETY: `stage` is only used from rt_fade (the audio thread, one call at a
// time, as the engine guarantees for a plugin); the rest is atomic.
unsafe impl Sync for Fader {}
unsafe impl Send for Fader {}

pub fn fader_new(gains: &Gains, rate: f64) -> Box<Fader> {
    Box::new(Fader {
        gains: gains.0.clone(),
        stage: UnsafeCell::new((GainStage::new(rate), 0)),
        reset: AtomicBool::new(false),
    })
}

impl Fader {
    /// Any thread: have the right gain from the next block's first frame.
    pub fn reset_soon(&self) {
        self.reset.store(true, Ordering::Relaxed);
    }

    /// Put the gain on a block that starts at `sample` of the song and, if
    /// it `rolls`, moves on with it.
    ///
    /// # Safety
    /// Audio thread only, never two at once. `left` (and `right` unless
    /// null) point at `frames` writable samples for the call.
    pub unsafe fn rt_fade(
        &self,
        left: *mut f32,
        right: *mut f32,
        frames: u32,
        sample: i64,
        rolls: bool,
    ) {
        if left.is_null() || frames == 0 {
            return;
        }
        // SAFETY: only the audio thread gets here (see the type's note).
        let (stage, seen) = unsafe { &mut *self.stage.get() };
        if self.reset.swap(false, Ordering::Relaxed) {
            stage.reset();
        }
        self.gains.rt_read(|g, version| {
            let changed = std::mem::replace(seen, version) != version;
            // SAFETY: the caller promises `frames` samples behind each.
            unsafe {
                let l = std::slice::from_raw_parts_mut(left, frames as usize);
                if right.is_null() || right == left {
                    stage.process(g, sample, rolls, changed, &mut [l]);
                } else {
                    let r = std::slice::from_raw_parts_mut(right, frames as usize);
                    stage.process(g, sample, rolls, changed, &mut [l, r]);
                }
            }
        });
    }
}

// ---- lanes Tracktion plays ------------------------------------------------------

/// The lanes of a plugin Tracktion automates, as the straight lines it
/// knows, in seconds.
pub(crate) fn lines(song: &EngineSong, row: i32, slot: Option<usize>) -> Vec<BridgeLine> {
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
            BridgeLine {
                param,
                index,
                times,
                values,
            }
        })
        .collect()
}

/// A parameter as Tracktion finds it: by number (Airwindows) or by name.
pub(crate) fn named(
    song: &EngineSong,
    row: i32,
    slot: Option<usize>,
    param: String,
) -> (i32, String) {
    match param.strip_prefix('#').and_then(|n| n.parse().ok()) {
        Some(n) if song.is_airwindows(row, slot) => (n, String::new()),
        _ => (-1, param),
    }
}

pub(crate) fn is_airwindows(i: Option<&BridgeInsert>) -> bool {
    i.is_some_and(|i| bl_dsp::is_airwindows(&i.kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::BridgeNoteEvent;
    use crate::steps::engine_song_blank;

    const LONG: usize = 60_000;

    fn song(lines: &[&str]) -> Box<EngineSong> {
        let mut p = crate::project_new().unwrap();
        for l in lines {
            p.run_command(l, 0).unwrap_or_else(|e| panic!("{l}: {e}"));
        }
        p.engine_song(&engine_song_blank())
    }

    fn noise() -> impl FnMut() -> f32 {
        let mut x = 0x9E37_79B9u32;
        move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 - 0.5
        }
    }

    /// Everything the plugin plays from `from` on, in blocks this long.
    fn blocks(from: usize, block: usize, mut f: impl FnMut(usize, usize)) {
        let mut at = from;
        while at < LONG {
            let n = block.min(LONG - at);
            f(at, n);
            at += n;
        }
    }

    fn worst(a: &[f32], b: &[f32]) -> f32 {
        assert_eq!(a.len(), b.len());
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn an_effects_lane_sounds_the_same_at_any_block_size() {
        let s = song(&[
            "track.add audio A",
            "insert.add A utility",
            "insert.add A compressor",
            "auto.draw A 1.gain 0s=-12,0.4s=6:s-curve,0.9s=-3:stairs,1.2s=0",
            "auto.draw A 2.threshold 0.1s=-50,1s=-10:slow",
        ]);
        for (slot, kind) in [(0, "utility"), (1, "compressor")] {
            let lanes = setting_lanes_new();
            lanes.follow_insert(&s, 0, slot);
            assert!(lanes.describe().contains("points"), "{}", lanes.describe());
            let play = |block: usize| {
                let mut d = crate::dsp::dsp_new(kind, 48_000.0).unwrap();
                d.set_lanes(&lanes);
                let mut next = noise();
                let mut x: Vec<f32> = (0..LONG).map(|_| next()).collect();
                blocks(0, block, |at, n| {
                    d.rt_place(at as i64, true);
                    unsafe { d.rt_process(x[at..].as_mut_ptr(), std::ptr::null_mut(), n as u32) };
                });
                x
            };
            let whole = play(512);
            for block in [32, 33, 2_048] {
                let off = worst(&whole, &play(block));
                assert!(off < 1e-6, "{kind} at {block}: {off}");
            }
        }
    }

    #[test]
    fn a_lane_lets_go_and_the_knob_is_back() {
        let on = song(&[
            "track.add audio A",
            "insert.add A utility",
            "auto.draw A 1.gain 0s=-20",
        ]);
        let off = song(&["track.add audio A", "insert.add A utility"]);
        let lanes = setting_lanes_new();
        lanes.follow_insert(&on, 0, 0);
        let mut d = crate::dsp::dsp_new("utility", 48_000.0).unwrap();
        d.set_lanes(&lanes);
        let gain = bl_dsp::spec("utility").unwrap().param("gain").unwrap().0;
        d.set_param(gain as u32, 0.0);
        let level = |rolls: bool| {
            let mut x = vec![0.5f32; 48_000];
            d.rt_place(0, rolls);
            unsafe { d.rt_process(x.as_mut_ptr(), std::ptr::null_mut(), 48_000) };
            20.0 * (x[47_999] / 0.5).log10()
        };
        assert!((level(true) + 20.0).abs() < 0.01);
        // A hand on the knob doesn't win from the lane, playing or stopped.
        d.set_param(gain as u32, -3.0);
        assert!((level(true) + 20.0).abs() < 0.01);
        assert!((level(false) + 20.0).abs() < 0.01);
        lanes.follow_insert(&off, 0, 0);
        assert!((level(true) + 3.0).abs() < 0.01);
        lanes.follow_insert(&on, 0, 0);
        assert!((level(false) + 20.0).abs() < 0.01);
        // A row or a slot that isn't there holds nothing.
        lanes.follow_insert(&on, 9, 9);
        assert!((level(true) + 3.0).abs() < 0.01);
    }

    #[test]
    fn an_instruments_and_a_midi_fxs_lanes_play_the_same_at_any_block_size() {
        let s = song(&[
            "track.add instrument Keys",
            "instrument.set Keys synth",
            "midifx.add Keys transpose",
            "auto.draw Keys instrument.cutoff 0s=300,1s=8000",
            "auto.draw Keys midi1.semitones 0s=0,0.5s=12:stairs:0,1s=0",
        ]);
        let l = s.lanes_of(0);
        assert_eq!((l.instrument().len(), l.midi_fx().len()), (1, 1));
        let lanes = setting_lanes_new();
        lanes.follow_instrument(&s, 0);
        let play = |block: usize| {
            let mut i = crate::instrument::instrument_new("synth", 48_000.0).unwrap();
            i.add_midi_fx("transpose", &[]).unwrap();
            i.set_lanes(&lanes);
            let mut x = vec![0.0f32; LONG];
            blocks(0, block, |at, n| {
                // A note every 5,000 frames, half as long.
                let notes: Vec<BridgeNoteEvent> = (at..at + n)
                    .filter(|f| f % 2_500 == 700)
                    .map(|f| BridgeNoteEvent {
                        frame: (f - at) as u32,
                        pitch: 48,
                        velocity: if f % 5_000 == 700 { 100 } else { 0 },
                    })
                    .collect();
                i.rt_place(at as i64, true);
                unsafe {
                    i.rt_render(&notes, x[at..].as_mut_ptr(), std::ptr::null_mut(), n as u32)
                };
            });
            assert_eq!(i.held(), 0, "a note whose pitch a lane moved still ends");
            x
        };
        let whole = play(512);
        assert!(whole.iter().any(|v| v.abs() > 0.01));
        for block in [32, 77, 2_048] {
            let off = worst(&whole, &play(block));
            assert!(off < 1e-6, "at {block}: {off}");
        }
    }

    #[test]
    fn faders_follow_new_lanes_while_they_play() {
        let songs: Vec<_> = [
            "auto.draw A fader 0s=-60,1s=6",
            "auto.draw A pan 0s=L100,1s=R100:stairs",
            "auto.draw A mute 0s=off,0.2s=on,0.3s=off",
            "fader.set A -3",
        ]
        .iter()
        .map(|l| song(&["track.add audio A", l]))
        .collect();
        let gains = gains_new();
        gains.follow_strip(&songs[0], 0);
        let said = gains.describe();
        assert!(said.contains("fader lane 2 points"), "{said}");
        let fader = fader_new(&gains, 48_000.0);
        let stop = AtomicBool::new(false);
        std::thread::scope(|t| {
            let (stop, fader, gains, songs) = (&stop, &*fader, &*gains, &songs);
            t.spawn(move || {
                let mut at = 0;
                while !stop.load(Ordering::Relaxed) {
                    let (mut l, mut r) = ([0.5f32; 256], [0.5f32; 256]);
                    unsafe { fader.rt_fade(l.as_mut_ptr(), r.as_mut_ptr(), 256, at, true) };
                    let wrong = l.iter().chain(&r).find(|x| x.is_nan() || x.abs() > 1.01);
                    assert_eq!(wrong, None, "at {at}");
                    at = (at + 256) % 60_000;
                }
            });
            for k in 0..4_000 {
                gains.follow_strip(&songs[k % songs.len()], 0);
            }
            stop.store(true, Ordering::Relaxed);
        });
        gains.follow_strip(&songs[3], 0);
        gains.unity();
        assert_eq!(gains.0.held(), 1, "old ones are let go");
        let mut l = [0.123f32; 4_800];
        fader.reset_soon();
        unsafe { fader.rt_fade(l.as_mut_ptr(), std::ptr::null_mut(), 4_800, 0, false) };
        assert!(l.iter().all(|x| *x == 0.123));
        unsafe { fader.rt_fade(std::ptr::null_mut(), std::ptr::null_mut(), 9, 0, true) };
    }
}
