//! What goes around a plugin Backline doesn't run itself, a third-party
//! plugin or one of the engine's own effects: its blend (plan §2v), and
//! gain-match and delta listen (M4, plan §2l). The engine puts a tap just
//! before the plugin (`rt_before`: keep the sound going in, measure it) and
//! a trim just after it (`rt_after`: blend, measure, trim, or play the
//! delta), both sharing one [`Matcher`]. The same bl-dsp [`DryLine`] and
//! [`GainMatch`] as Backline's own inserts use, so every plugin blends and
//! compares alike.
//!
//! The two halves run one after the other on the audio thread (the
//! plugin's chain is in series), never at once. The dry side of a blend is
//! as late as the plugin says it is. Delta listen assumes the plugin adds no
//! latency; for one that does, the delta is smeared, and the report says so.

use crate::lanes::{Follower, SettingLanes};
use crate::publish::Published;
use bl_dsp::{wetness, DryLine, Fade, GainMatch, BLEND, MAX_BLOCK};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::Arc;

pub struct Matcher {
    /// Audio thread only (both halves, in series).
    gm: UnsafeCell<GainMatch>,
    /// Whether this block was measured going in, so the way out agrees.
    measuring: UnsafeCell<bool>,
    gain_match: AtomicBool,
    delta: AtomicBool,
    reset: AtomicBool,
    trim: AtomicU32,
    /// Another takes its place when the plugin turns out to be later than
    /// this one can hold.
    line: Published<Line>,
    late: AtomicU32,
    /// How much of the plugin is heard, in percent, as set by hand.
    mix: AtomicU32,
    bypass: AtomicBool,
    /// Stay all wet until the dry side is whole.
    joins: AtomicBool,
    /// Whether any sound has gone through it.
    played: AtomicBool,
    blend: UnsafeCell<Blend>,
    /// Where the block starts, and whether the song moves on with it.
    at: AtomicI64,
    rolls: AtomicBool,
    rate: f64,
}

struct Line(UnsafeCell<DryLine>);
// SAFETY: only used in rt_before and rt_after, as `Matcher::gm`.
unsafe impl Sync for Line {}
// SAFETY: as above.
unsafe impl Send for Line {}

/// Audio thread only (the trim's half).
struct Blend {
    fade: Fade,
    /// How much is to be wet, in percent: by hand, or by its lane.
    to: f32,
    waits: bool,
    follower: Follower,
}

// SAFETY: every `UnsafeCell` is touched only by rt_before and rt_after,
// which the engine runs in series on the audio thread for one chain; the
// rest is atomic.
unsafe impl Sync for Matcher {}
unsafe impl Send for Matcher {}

/// For a plugin `late` frames late, in blocks of at most `block`.
pub fn matcher_new(rate: f64, late: u32, block: u32) -> Box<Matcher> {
    let line = DryLine::new(late as usize, block as usize, rate);
    Box::new(Matcher {
        gm: UnsafeCell::new(GainMatch::new(rate)),
        measuring: UnsafeCell::new(false),
        gain_match: AtomicBool::new(false),
        delta: AtomicBool::new(false),
        reset: AtomicBool::new(false),
        trim: AtomicU32::new(0f32.to_bits()),
        line: Published::new(Arc::new(Line(UnsafeCell::new(line)))),
        late: AtomicU32::new(late),
        mix: AtomicU32::new(BLEND.default.to_bits()),
        bypass: AtomicBool::new(false),
        joins: AtomicBool::new(false),
        played: AtomicBool::new(false),
        blend: UnsafeCell::new(Blend {
            fade: Fade::new(rate),
            to: BLEND.default,
            waits: false,
            follower: Follower::new(rate),
        }),
        at: AtomicI64::new(0),
        rolls: AtomicBool::new(false),
        rate,
    })
}

/// The block's channels as slices: one, or two distinct ones.
///
/// # Safety
/// `left` (and `right` unless null or equal) point at `frames` samples.
unsafe fn channels<'a>(left: *mut f32, right: *mut f32, frames: usize) -> ChannelSet<'a> {
    // SAFETY: the caller's promise.
    unsafe {
        let l = std::slice::from_raw_parts_mut(left, frames);
        if right.is_null() || right == left {
            ChannelSet::Mono([l])
        } else {
            ChannelSet::Stereo([l, std::slice::from_raw_parts_mut(right, frames)])
        }
    }
}

enum ChannelSet<'a> {
    Mono([&'a mut [f32]; 1]),
    Stereo([&'a mut [f32]; 2]),
}

impl<'a> ChannelSet<'a> {
    fn all(&mut self) -> &mut [&'a mut [f32]] {
        match self {
            ChannelSet::Mono(c) => c,
            ChannelSet::Stereo(c) => c,
        }
    }
}

impl Matcher {
    /// Any thread: gain-match and delta listen from the next block.
    pub fn set_matching(&self, gain_match: bool, delta: bool) {
        self.gain_match.store(gain_match, Ordering::Relaxed);
        self.delta.store(delta, Ordering::Relaxed);
    }

    /// Any thread: how much of the plugin is heard, in percent, where no
    /// lane says otherwise.
    pub fn set_mix(&self, percent: f32) {
        self.mix
            .store(BLEND.clamp(percent).to_bits(), Ordering::Relaxed);
    }

    /// Any thread: the plugin is bypassed. The sound going in is still kept,
    /// so the blend is right the moment it's on again.
    pub fn set_bypass(&self, bypass: bool) {
        self.bypass.store(bypass, Ordering::Relaxed);
    }

    /// Not the audio thread: the plugin is this many frames late from now on.
    pub fn set_late(&self, frames: u32) {
        let late = frames as usize;
        // SAFETY: what is asked never changes once the line is made.
        let (fits, block) = self.line.rt_read(|l, _| unsafe {
            let l = &*l.0.get();
            (l.fits(late, self.rate), l.block())
        });
        if !fits {
            let new = DryLine::new(late, block, self.rate);
            if self.played.load(Ordering::Relaxed) {
                self.joins();
            }
            self.line.set(Arc::new(Line(UnsafeCell::new(new))));
        }
        self.late.store(frames, Ordering::Release);
    }

    /// Before it plays: the plugin was already playing, so what it plays now
    /// went into it before anybody kept it. Stay with the plugin alone until
    /// the dry side is whole.
    pub fn joins(&self) {
        self.joins.store(true, Ordering::Relaxed);
    }

    /// Before it plays: the lane of its blend.
    pub fn set_lanes(&mut self, lanes: &SettingLanes) {
        self.blend.get_mut().follower.lanes = lanes.own.clone();
    }

    /// Audio thread, before the trim's half: where the song is.
    pub fn rt_place(&self, sample: i64, playing: bool) {
        self.at
            .store(sample.clamp(-(1 << 52), 1 << 52), Ordering::Relaxed);
        self.rolls.store(playing, Ordering::Relaxed);
    }

    /// Any thread: forget the measurements at the next block (a jump).
    pub fn reset_soon(&self) {
        self.reset.store(true, Ordering::Relaxed);
    }

    /// The trim now, dB.
    pub fn match_trim_db(&self) -> f32 {
        f32::from_bits(self.trim.load(Ordering::Relaxed))
    }

    /// # Safety
    /// Audio thread, before the plugin; never at once with `rt_after`.
    /// `left` (and `right` unless null) point at `frames` writable samples.
    pub unsafe fn rt_before(&self, left: *mut f32, right: *mut f32, frames: u32) {
        // SAFETY: see the type's note.
        let (gm, measuring) = unsafe { (&mut *self.gm.get(), &mut *self.measuring.get()) };
        let reset = self.reset.swap(false, Ordering::Relaxed);
        if reset {
            gm.reset();
        }
        let n = frames as usize;
        // A block past MAX_BLOCK (never seen from a real device) passes
        // untouched.
        let sound = !left.is_null() && n > 0 && n <= MAX_BLOCK;
        // Measure only when someone listens to the result, or the trim still
        // has to ease back to unity.
        *measuring = sound
            && !self.bypass.load(Ordering::Relaxed)
            && (self.gain_match.load(Ordering::Relaxed)
                || self.delta.load(Ordering::Relaxed)
                || gm.trim_db() != 0.0);
        // SAFETY: the type's note.
        self.line.rt_read(|line, _| unsafe {
            let line = &mut *line.0.get();
            // SAFETY: the type's note.
            let blend = &mut *self.blend.get();
            line.set_late(self.late.load(Ordering::Acquire) as usize);
            if reset {
                line.reset();
                blend.waits = false;
            }
            if self.joins.swap(false, Ordering::Relaxed) {
                blend.waits = true;
                blend.fade.at(1.0);
            }
            if sound {
                self.played.store(true, Ordering::Relaxed);
                // SAFETY: the caller's promise.
                let mut ch = channels(left, right, n);
                line.hear(ch.all());
                if *measuring {
                    gm.before(ch.all());
                }
            }
        });
    }

    /// # Safety
    /// As [`Matcher::rt_before`], after the plugin, on the same block.
    pub unsafe fn rt_after(&self, left: *mut f32, right: *mut f32, frames: u32) {
        // SAFETY: see the type's note.
        let (gm, measuring) = unsafe { (&mut *self.gm.get(), &mut *self.measuring.get()) };
        let measured = std::mem::take(measuring);
        let n = frames as usize;
        if !left.is_null() && n > 0 && n <= MAX_BLOCK {
            // SAFETY: the caller's promise.
            let mut ch = unsafe { channels(left, right, n) };
            self.rt_blend(ch.all(), n);
            if measured {
                gm.after(
                    ch.all(),
                    self.gain_match.load(Ordering::Relaxed),
                    self.delta.load(Ordering::Relaxed),
                );
            }
        }
        self.trim.store(gm.trim_db().to_bits(), Ordering::Relaxed);
    }

    /// The sound that went in, back beside what the plugin made of it.
    fn rt_blend(&self, ch: &mut [&mut [f32]], n: usize) {
        // SAFETY: see the type's note.
        let blend = unsafe { &mut *self.blend.get() };
        let (to, fade, reader) = (&mut blend.to, &mut blend.fade, &mut blend.follower);
        let mut at = self.at.load(Ordering::Relaxed);
        let rolls = self.rolls.load(Ordering::Relaxed);
        let lanes = reader.lanes.clone();
        self.line.rt_read(|line, _| {
            // SAFETY: see the type's note.
            let line = unsafe { &*line.0.get() };
            blend.waits &= !line.is_whole();
            lanes.rt_read(|set, version| {
                reader.changed(version);
                let reader = &mut reader.reader;
                reader.hold(set, at, |_| ());
                let held = reader.follows(set);
                if reader.value(set, 0).is_none() {
                    *to = f32::from_bits(self.mix.load(Ordering::Relaxed));
                }
                let mut done = 0;
                while done < n {
                    let mut len = n - done;
                    if held {
                        reader.step(set, at, |_, v| *to = v);
                        if rolls {
                            len = reader.run(set, at, len);
                        }
                    }
                    let wet = if blend.waits { 1.0 } else { wetness(*to) };
                    let (after, end) = (n - done - len, done + len);
                    match ch {
                        [l] => line.cross(&mut [&mut l[done..end]], after, fade, wet),
                        [l, r, ..] => {
                            let mut part = [&mut l[done..end], &mut r[done..end]];
                            line.cross(&mut part, after, fade, wet);
                        }
                        [] => {}
                    }
                    done = end;
                    if rolls {
                        at += len as i64;
                    }
                }
            });
        });
        // Where the next block is if nobody says.
        self.at.store(at, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One block through tap, a "plugin" that multiplies, and trim.
    fn block(m: &Matcher, gain: f32, n: usize, phase: &mut f32) -> f32 {
        let mut l: Vec<f32> = (0..n)
            .map(|_| {
                *phase += 2.0 * std::f32::consts::PI * 1000.0 / 48_000.0;
                0.25 * phase.sin()
            })
            .collect();
        let mut r = l.clone();
        unsafe { m.rt_before(l.as_mut_ptr(), r.as_mut_ptr(), n as u32) };
        for v in l.iter_mut().chain(r.iter_mut()) {
            *v *= gain;
        }
        unsafe { m.rt_after(l.as_mut_ptr(), r.as_mut_ptr(), n as u32) };
        (l.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt()
    }

    #[test]
    fn a_louder_plugin_is_trimmed_back_to_the_dry_level() {
        let m = matcher_new(48_000.0, 0, 512);
        let mut ph = 0.0;
        let dry = 0.25 / 2f32.sqrt();
        // Off: the plugin's +6 dB passes.
        let out = block(&m, 2.0, 512, &mut ph);
        assert!((out / dry - 2.0).abs() < 0.05, "{out}");
        m.set_matching(true, false);
        let mut out = 0.0;
        for _ in 0..(14 * 48_000 / 512) {
            out = block(&m, 2.0, 512, &mut ph);
        }
        assert!((20.0 * (out / dry).log10()).abs() < 0.5, "matched: {out}");
        assert!((m.match_trim_db() + 6.0).abs() < 0.5);
        // Delta of a pure gain, matched, is (almost) silence.
        m.set_matching(true, true);
        let d = block(&m, 2.0, 512, &mut ph);
        assert!(d < 0.01 * dry, "delta {d}");
    }

    #[test]
    fn odd_blocks_are_safe() {
        let m = matcher_new(f64::NAN, 0, 512);
        m.set_matching(true, true);
        unsafe {
            m.rt_before(std::ptr::null_mut(), std::ptr::null_mut(), 64);
            m.rt_after(std::ptr::null_mut(), std::ptr::null_mut(), 64);
        }
        let mut l = vec![0.5f32; MAX_BLOCK + 1];
        unsafe {
            m.rt_before(l.as_mut_ptr(), std::ptr::null_mut(), l.len() as u32);
            m.rt_after(l.as_mut_ptr(), std::ptr::null_mut(), l.len() as u32);
        }
        assert!(l.iter().all(|v| *v == 0.5), "too long: untouched");
        let mut mono = vec![0.1f32; 300];
        let p = mono.as_mut_ptr();
        unsafe {
            m.rt_before(p, p, 300);
            m.rt_after(p, p, 300);
        }
        assert!(mono.iter().all(|v| v.is_finite()));
        m.reset_soon();
        unsafe { m.rt_before(p, p, 0) };
    }

    // ---- the blend ---------------------------------------------------------------

    fn noise(n: usize) -> Vec<f32> {
        let mut x = 0x2545_f491u32;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 - 0.5
        };
        (0..n).map(|_| next()).collect()
    }

    /// `x` through the pair around a "plugin" that delays by `late` and
    /// turns the sound over; `each` is called before every block.
    fn through(m: &Matcher, x: &[f32], late: usize, mut each: impl FnMut(usize)) -> Vec<f32> {
        let mut out = x.to_vec();
        let (mut at, mut n) = (0, 1);
        while at < x.len() {
            let len = n.min(x.len() - at).min(512);
            each(at);
            let b = &mut out[at..at + len];
            m.rt_place(at as i64, true);
            unsafe { m.rt_before(b.as_mut_ptr(), std::ptr::null_mut(), len as u32) };
            for (i, v) in b.iter_mut().enumerate() {
                *v = (at + i).checked_sub(late).map_or(0.0, |k| -x[k]);
            }
            unsafe { m.rt_after(b.as_mut_ptr(), std::ptr::null_mut(), len as u32) };
            (at, n) = (at + len, n * 2 % 509);
        }
        out
    }

    fn late(x: &[f32], by: usize) -> Vec<f32> {
        let dry = std::iter::repeat_n(0.0, by).chain(x.iter().copied());
        dry.take(x.len()).collect()
    }

    #[test]
    fn all_wet_is_the_plugin_alone_and_all_dry_the_sound_as_late() {
        let x = noise(20_000);
        let m = matcher_new(48_000.0, 700, 512);
        let wet: Vec<f32> = late(&x, 700).iter().map(|v| -v).collect();
        assert_eq!(through(&m, &x, 700, |_| ()), wet);
        let m = matcher_new(48_000.0, 700, 512);
        m.set_mix(0.0);
        assert_eq!(through(&m, &x, 700, |_| ()), late(&x, 700));
        // Half of each, turned over: nothing.
        let m = matcher_new(48_000.0, 700, 512);
        m.set_mix(50.0);
        assert!(through(&m, &x, 700, |_| ()).iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn a_plugin_that_turns_out_later_is_followed() {
        // Known only once it's set up, within what the line can hold or far
        // past it.
        let x = noise(60_000);
        for by in [100, 30_000] {
            let m = matcher_new(48_000.0, 0, 512);
            m.set_mix(0.0);
            m.set_late(by as u32);
            assert_eq!(through(&m, &x, by, |_| ()), late(&x, by));
        }
        // While it plays: the plugin alone until the dry side is whole again.
        let m = matcher_new(48_000.0, 0, 512);
        m.set_mix(0.0);
        let mut told = false;
        let y = through(&m, &x, 9_000, |at| {
            if at > 20_000 && !std::mem::replace(&mut told, true) {
                m.set_late(9_000);
            }
        });
        assert_eq!(&y[..20_000], &x[..20_000]);
        assert_eq!(&y[40_000..], &late(&x, 9_000)[40_000..]);
        // Absurd, or wrong: no more than ten seconds are kept.
        m.set_late(u32::MAX);
        let y = through(&m, &x, 0, |_| ());
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }

    #[test]
    fn a_pair_put_around_a_playing_plugin_waits_for_its_dry_side() {
        let x = noise(20_000);
        let m = matcher_new(48_000.0, 5_000, 512);
        m.joins();
        m.set_mix(0.0);
        let y = through(&m, &x, 5_000, |_| ());
        let wet: Vec<f32> = late(&x, 5_000).iter().map(|v| -v).collect();
        assert_eq!(&y[..5_000], &wet[..5_000]);
        assert_eq!(&y[7_000..], &late(&x, 5_000)[7_000..]);
    }

    #[test]
    fn a_blend_takes_anything() {
        let m = matcher_new(48_000.0, 64, 512);
        for mix in [f32::NAN, f32::INFINITY, -1e9, 50.0] {
            m.set_mix(mix);
            let mut b = noise(512);
            b[7] = f32::NAN;
            unsafe { m.rt_before(b.as_mut_ptr(), std::ptr::null_mut(), 512) };
            b.fill(f32::NAN); // the plugin broke
            unsafe { m.rt_after(b.as_mut_ptr(), std::ptr::null_mut(), 512) };
        }
        // At 50 % only the dry side is left of it, and nothing stays broken.
        let y = through(&m, &noise(4_096), 64, |_| ());
        assert!(y.iter().all(|v| v.is_finite()));
    }
}
