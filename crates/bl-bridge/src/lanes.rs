//! The handles through which the audio thread reads a song's automation
//! lanes and faders (ADR-0014). Which lanes play, and what they move, is
//! `bl_play`'s.

use crate::publish::Published;
use crate::EngineSong;
use bl_dsp::automation::{Curve, LaneReader, LaneSet};
use bl_dsp::{GainStage, StripGains};
use bl_play::same_lanes;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
            && same_lanes(&now.lanes, &new.lanes)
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
        let lanes = song.core.lanes_of(row).insert(slot as usize);
        put(
            &self.own,
            song.core
                .lane_set(lanes, song.core.insert(row, slot as usize)),
        );
    }

    /// The lane of the blend around a plugin Backline doesn't run.
    pub fn follow_blend(&self, song: &EngineSong, row: i32, slot: u32) {
        let slot = slot as usize;
        let lanes = song.core.lanes_of(row).blend(slot);
        put(&self.own, song.core.blend_set(lanes, row, slot));
    }

    /// The same for the instrument of `row` and its MIDI FX.
    pub fn follow_instrument(&self, song: &EngineSong, row: i32) {
        let l = song.core.lanes_of(row);
        put(
            &self.own,
            song.core
                .lane_set(l.instrument(), song.core.instrument(row)),
        );
        put(
            &self.fx,
            song.core.lane_set(l.midi_fx(), song.core.midi_fx(row)),
        );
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
        self.put(song.core.gains(row));
    }

    /// Be the level of one of its sends; before the fader, a mute lane
    /// counts too (after it, the fader has seen to that).
    pub fn follow_send(&self, song: &EngineSong, row: u32, send: u32) {
        self.put(song.core.send_gains(row as usize, send as usize));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_song_blank;
    use crate::ffi::BridgeNoteEvent;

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
        let l = s.core.lanes_of(0);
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
