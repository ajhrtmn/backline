//! Gain-match around a plugin Backline doesn't run itself (M4, plan §2l):
//! a third-party plugin, or one of the engine's own effects. The engine
//! puts a tap just before the plugin (`rt_before`: measure, keep the dry
//! signal for delta listen) and a trim just after it (`rt_after`: measure,
//! trim, or play the delta), both sharing one [`Matcher`]. The same bl-dsp
//! [`GainMatch`] as stock inserts use, so every plugin compares alike.
//!
//! The two halves run one after the other on the audio thread (the
//! plugin's chain is in series), never at once. Delta listen assumes the
//! plugin adds no latency; for one that does, the delta is smeared, and the
//! report says so.

use bl_dsp::{GainMatch, MAX_BLOCK};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub struct Matcher {
    /// Audio thread only (both halves, in series).
    gm: UnsafeCell<GainMatch>,
    /// Whether this block was measured going in, so the way out agrees.
    measuring: UnsafeCell<bool>,
    gain_match: AtomicBool,
    delta: AtomicBool,
    reset: AtomicBool,
    trim: AtomicU32,
}

// SAFETY: `gm` and `measuring` are touched only by rt_before and rt_after,
// which the engine runs in series on the audio thread for one chain; the
// rest is atomic.
unsafe impl Sync for Matcher {}
unsafe impl Send for Matcher {}

pub fn matcher_new(rate: f64) -> Box<Matcher> {
    Box::new(Matcher {
        gm: UnsafeCell::new(GainMatch::new(rate)),
        measuring: UnsafeCell::new(false),
        gain_match: AtomicBool::new(false),
        delta: AtomicBool::new(false),
        reset: AtomicBool::new(false),
        trim: AtomicU32::new(0f32.to_bits()),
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
        if self.reset.swap(false, Ordering::Relaxed) {
            gm.reset();
        }
        let n = frames as usize;
        // Measure only when someone listens to the result, or the trim still
        // has to ease back to unity. A block past MAX_BLOCK (never seen
        // from a real device) passes untouched.
        *measuring = !left.is_null()
            && n > 0
            && n <= MAX_BLOCK
            && (self.gain_match.load(Ordering::Relaxed)
                || self.delta.load(Ordering::Relaxed)
                || gm.trim_db() != 0.0);
        if *measuring {
            // SAFETY: the caller's promise.
            let mut ch = unsafe { channels(left, right, n) };
            gm.before(ch.all());
        }
    }

    /// # Safety
    /// As [`Matcher::rt_before`], after the plugin, on the same block.
    pub unsafe fn rt_after(&self, left: *mut f32, right: *mut f32, frames: u32) {
        // SAFETY: see the type's note.
        let (gm, measuring) = unsafe { (&mut *self.gm.get(), &mut *self.measuring.get()) };
        let n = frames as usize;
        if std::mem::take(measuring) && !left.is_null() && n > 0 && n <= MAX_BLOCK {
            // SAFETY: the caller's promise.
            let mut ch = unsafe { channels(left, right, n) };
            gm.after(
                ch.all(),
                self.gain_match.load(Ordering::Relaxed),
                self.delta.load(Ordering::Relaxed),
            );
        }
        self.trim.store(gm.trim_db().to_bits(), Ordering::Relaxed);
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
        let m = matcher_new(48_000.0);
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
        let m = matcher_new(f64::NAN);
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
}
