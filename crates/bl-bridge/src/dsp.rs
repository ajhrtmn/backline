//! Backline's built-in plugins (bl-dsp) for the engine. The engine makes
//! one `Dsp` per insert, sets values from the message thread, and runs it
//! on the audio thread; neither side ever waits for the other.

use crate::clock::SongClock;
use crate::ffi::BridgeModulator;
use crate::lanes::{Follower, SettingLanes};
use crate::modulation::Modulation;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

pub struct Dsp {
    /// Touched only by the audio thread (rt_process), after creation.
    proc: UnsafeCell<Box<dyn bl_dsp::Processor>>,
    values: Box<[AtomicU32]>,
    dirty: AtomicBool,
    reset: AtomicBool,
    reduction: AtomicU32,
    latency: u32,
    /// Gain-match state; audio thread only, like `proc`.
    matcher: UnsafeCell<bl_dsp::GainMatch>,
    gain_match: AtomicBool,
    delta: AtomicBool,
    trim: AtomicU32,
    /// Bypassed, a plugin that delays passes the dry sound just as late, so
    /// its track stays in time with the rest. Audio thread only, like `proc`.
    dry: UnsafeCell<Dry>,
    bypass: AtomicBool,
    /// The processor listens to a sidechain key.
    keyed: bool,
    /// What moves its settings by itself.
    modulation: Modulation,
    /// The lanes that hold settings; audio thread only once it plays.
    follower: UnsafeCell<Follower>,
    /// Where the block starts, and whether the song moves on with it.
    /// Audio thread.
    at: AtomicI64,
    rolls: AtomicBool,
}

// SAFETY: `proc` is only used from rt_process / rt_reset (the audio thread,
// one at a time, as the engine guarantees for a plugin); everything the
// other threads touch is atomic.
unsafe impl Sync for Dsp {}
unsafe impl Send for Dsp {}

/// The dry sound, as late as the processor makes the wet one.
struct Dry {
    ring: Box<[[f32; 2]]>,
    at: usize,
    now: Box<[[f32; 2]]>,
    /// 0 = all wet, 1 = all dry; it moves over a few ms, so switching is
    /// never a click. `None` until the first block.
    mix: Option<f32>,
    step: f32,
}

impl Dry {
    fn new(latency: usize, rate: f64) -> Self {
        let block = if latency == 0 { 0 } else { BLOCK };
        Self {
            ring: vec![[0.0; 2]; latency].into_boxed_slice(),
            at: 0,
            now: vec![[0.0; 2]; block].into_boxed_slice(),
            mix: None,
            step: (1.0 / (0.005 * rate.max(1.0))) as f32,
        }
    }

    fn before(&mut self, ch: &[&mut [f32]]) {
        if self.ring.is_empty() {
            return;
        }
        let len = ch.iter().map(|c| c.len()).min().unwrap_or(0);
        for (i, out) in self.now.iter_mut().enumerate().take(len) {
            let mut x = [0.0; 2];
            for (x, c) in x.iter_mut().zip(ch) {
                *x = c[i];
            }
            *out = std::mem::replace(&mut self.ring[self.at], x);
            self.at = (self.at + 1) % self.ring.len();
        }
    }

    fn after(&mut self, ch: &mut [&mut [f32]], bypass: bool) {
        let to = if bypass { 1.0 } else { 0.0 };
        let mut mix = self.mix.unwrap_or(to);
        if self.ring.is_empty() || (mix == 0.0 && !bypass) {
            self.mix = Some(to);
            return;
        }
        let len = ch.iter().map(|c| c.len()).min().unwrap_or(0);
        for (i, dry) in self.now.iter().enumerate().take(len) {
            mix = if bypass {
                (mix + self.step).min(1.0)
            } else {
                (mix - self.step).max(0.0)
            };
            for (c, d) in ch.iter_mut().zip(dry) {
                // Exactly the dry sound once it's all dry.
                c[i] = if mix >= 1.0 {
                    *d
                } else {
                    c[i] + (d - c[i]) * mix
                };
            }
        }
        self.mix = Some(mix);
    }

    fn reset(&mut self) {
        self.ring.fill([0.0; 2]);
    }
}

/// Longest block taken at once (longer ones are split).
const BLOCK: usize = bl_dsp::MAX_BLOCK;

pub fn dsp_new(kind: &str, rate: f64) -> Result<Box<Dsp>, String> {
    let spec = bl_dsp::spec(kind).ok_or_else(|| format!("no built-in plugin \"{kind}\""))?;
    let proc = bl_dsp::make(kind, rate).ok_or_else(|| format!("couldn't make \"{kind}\""))?;
    let latency = proc.latency().min(u32::MAX as usize) as u32;
    let keyed = proc.keyed();
    Ok(Box::new(Dsp {
        modulation: Modulation::new(spec.params, rate),
        follower: UnsafeCell::new(Follower::new(rate)),
        at: AtomicI64::new(0),
        rolls: AtomicBool::new(false),
        keyed,
        dry: UnsafeCell::new(Dry::new(latency as usize, rate)),
        bypass: AtomicBool::new(false),
        proc: UnsafeCell::new(proc),
        values: spec
            .params
            .iter()
            .map(|p| AtomicU32::new(p.default.to_bits()))
            .collect(),
        dirty: AtomicBool::new(true),
        reset: AtomicBool::new(false),
        reduction: AtomicU32::new(0f32.to_bits()),
        latency,
        matcher: UnsafeCell::new(bl_dsp::GainMatch::new(rate)),
        gain_match: AtomicBool::new(false),
        delta: AtomicBool::new(false),
        trim: AtomicU32::new(0f32.to_bits()),
    }))
}

impl Dsp {
    pub fn param_count(&self) -> u32 {
        self.values.len() as u32
    }

    /// Any thread: the audio thread picks it up at its next block.
    pub fn set_param(&self, index: u32, value: f32) {
        if let Some(v) = self.values.get(index as usize) {
            v.store(value.to_bits(), Ordering::Relaxed);
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// Before it plays: add a modulator.
    pub fn add_modulator(&mut self, modulator: &BridgeModulator) -> Result<(), String> {
        self.modulation.add(modulator)
    }

    /// Before it plays: the song's time, for what keeps time with it.
    pub fn set_clock(&mut self, clock: &SongClock) {
        self.modulation.set_clock(clock);
    }

    /// Before it plays: the lanes it follows.
    pub fn set_lanes(&mut self, lanes: &SettingLanes) {
        self.follower.get_mut().lanes = lanes.own.clone();
    }

    /// Audio thread, before a block: where the song is. Stopped, what moves
    /// by itself runs on freely, and lanes hold what they say there.
    pub fn rt_place(&self, sample: i64, playing: bool) {
        self.at
            .store(sample.clamp(-(1 << 52), 1 << 52), Ordering::Relaxed);
        self.rolls.store(playing, Ordering::Relaxed);
        if playing {
            // SAFETY: audio thread, between blocks (see the type's note).
            unsafe { self.modulation.rt_rack() }.place(sample);
        }
    }

    pub fn modulated(&self, index: u32) -> f32 {
        self.modulation.position(index)
    }

    pub fn latency_samples(&self) -> u32 {
        self.latency
    }

    /// Gain reduction now, dB (≤ 0), for a GR meter.
    pub fn reduction_db(&self) -> f32 {
        f32::from_bits(self.reduction.load(Ordering::Relaxed))
    }

    /// Any thread: gain-match and delta listen from the next block.
    pub fn set_matching(&self, gain_match: bool, delta: bool) {
        self.gain_match.store(gain_match, Ordering::Relaxed);
        self.delta.store(delta, Ordering::Relaxed);
    }

    /// Any thread: from the next block, pass the dry sound (as late as the
    /// processed one) instead.
    pub fn set_bypass(&self, bypass: bool) {
        self.bypass.store(bypass, Ordering::Relaxed);
    }

    /// The gain-match trim now, dB.
    pub fn match_trim_db(&self) -> f32 {
        f32::from_bits(self.trim.load(Ordering::Relaxed))
    }

    /// Forget envelopes and delay lines at the next block (a transport jump).
    pub fn reset_soon(&self) {
        self.reset.store(true, Ordering::Relaxed);
    }

    /// # Safety
    /// Audio thread only, never two at once. `left` (and `right` unless
    /// null) point at `frames` writable samples for the call.
    pub unsafe fn rt_process(&self, left: *mut f32, right: *mut f32, frames: u32) {
        // SAFETY: as the caller promised for rt_process; no key.
        unsafe { self.rt_process_keyed(left, right, std::ptr::null(), std::ptr::null(), frames) }
    }

    pub fn keyed(&self) -> bool {
        self.keyed
    }

    /// # Safety
    /// As [`rt_process`](Self::rt_process); a non-null key pointer has
    /// `frames` samples behind it.
    pub unsafe fn rt_process_keyed(
        &self,
        left: *mut f32,
        right: *mut f32,
        key_left: *const f32,
        key_right: *const f32,
        frames: u32,
    ) {
        if left.is_null() || frames == 0 {
            return;
        }
        // SAFETY: only the audio thread gets here (see the type's note).
        let p = unsafe { &mut *self.proc.get() };
        // SAFETY: as `proc`.
        let follower = unsafe { &mut *self.follower.get() };
        let lanes = follower.lanes.clone();
        lanes.rt_read(|set, version| {
            let knob = |i: usize| f32::from_bits(self.values[i].load(Ordering::Relaxed));
            let other_lanes = follower.changed(version);
            if self.dirty.swap(false, Ordering::Acquire) || other_lanes {
                for i in 0..self.values.len() {
                    if follower.reader.value(set, i).is_none() {
                        p.set(i, knob(i));
                    }
                }
            }
            let rolls = self.rolls.load(Ordering::Relaxed);
            let mut at = self.at.load(Ordering::Relaxed);
            follower.reader.hold(set, at, |i| p.set(i, knob(i)));
            let held = follower.reader.follows(set);
            // SAFETY: as `proc`.
            let gm = unsafe { &mut *self.matcher.get() };
            // SAFETY: as `proc`.
            let rack = unsafe { self.modulation.rt_rack() };
            // SAFETY: as `proc`.
            let dry = unsafe { &mut *self.dry.get() };
            let bypass = self.bypass.load(Ordering::Relaxed);
            if self.reset.swap(false, Ordering::Relaxed) {
                p.reset();
                gm.reset();
                rack.reset();
                dry.reset();
            }
            let matching = self.gain_match.load(Ordering::Relaxed);
            let delta = self.delta.load(Ordering::Relaxed);
            // Measure only when someone listens to the result, or the trim still
            // has to ease back to unity.
            let measure = matching || delta || gm.trim_db() != 0.0;
            let n = frames as usize;
            let mut done = 0;
            while done < n {
                let mut len = if rack.is_empty() {
                    (n - done).min(BLOCK)
                } else {
                    rack.step_len(n - done)
                };
                if held {
                    follower.reader.step(set, at, |i, v| {
                        if !rack.moves(i) {
                            p.set(i, v);
                        }
                    });
                    if rolls {
                        len = follower.reader.run(set, at, len);
                    }
                }
                // SAFETY: the caller promises `frames` samples behind each pointer.
                unsafe {
                    let l = std::slice::from_raw_parts_mut(left.add(done), len);
                    let kl: &[f32] = if key_left.is_null() {
                        &[]
                    } else {
                        std::slice::from_raw_parts(key_left.add(done), len)
                    };
                    let kr: &[f32] = if key_right.is_null() || key_left.is_null() {
                        &[]
                    } else {
                        std::slice::from_raw_parts(key_right.add(done), len)
                    };
                    let both = [kl, kr];
                    let key: &[&[f32]] = match (kl.is_empty(), kr.is_empty()) {
                        (true, _) => &[],
                        (false, true) => &both[..1],
                        (false, false) => &both,
                    };
                    // The modulators hear this step's sound, then move the
                    // settings it plays with.
                    let mut modulate = |ch: &[&mut [f32]]| {
                        if !rack.is_empty() {
                            rack.hear(bl_dsp::peak_of(ch), len);
                            let base = |i: usize| {
                                let lane = follower.reader.value(set, i).filter(|_| held);
                                lane.unwrap_or_else(|| knob(i))
                            };
                            rack.step(
                                len,
                                |s| self.modulation.clock.rt_beats(s),
                                base,
                                |i, v| p.set(i, v),
                            );
                        }
                    };
                    if right.is_null() || right == left {
                        let mut ch = [l];
                        modulate(&ch);
                        dry.before(&ch);
                        if measure {
                            gm.before(&ch);
                        }
                        p.process_keyed(&mut ch, key);
                        if measure {
                            gm.after(&mut ch, matching, delta);
                        }
                        dry.after(&mut ch, bypass);
                    } else {
                        let r = std::slice::from_raw_parts_mut(right.add(done), len);
                        let mut ch = [l, r];
                        modulate(&ch);
                        dry.before(&ch);
                        if measure {
                            gm.before(&ch);
                        }
                        p.process_keyed(&mut ch, key);
                        if measure {
                            gm.after(&mut ch, matching, delta);
                        }
                        dry.after(&mut ch, bypass);
                    }
                }
                done += len;
                if rolls {
                    at += len as i64;
                }
            }
            // Where the next block is if nobody says.
            self.at.store(at, Ordering::Relaxed);
            self.modulation.rt_show(rack);
            let reduction = if bypass { 0.0 } else { p.reduction_db() };
            self.reduction.store(reduction.to_bits(), Ordering::Relaxed);
            self.trim.store(gm.trim_db().to_bits(), Ordering::Relaxed);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bypassed_plugin_that_delays_passes_the_sound_just_as_late() {
        let d = dsp_new("limiter", 48_000.0).unwrap();
        let late = d.latency_samples() as usize;
        assert!(late > 0);
        d.set_bypass(true);
        let x: Vec<f32> = (0..20_000).map(|i| (i as f32 * 0.05).sin()).collect();
        let mut y = x.clone();
        // Blocks of every size, longer than one step included.
        let (mut at, mut n) = (0, 1);
        while at < y.len() {
            let len = n.min(y.len() - at);
            // SAFETY: `len` samples behind the pointer.
            unsafe { d.rt_process(y[at..].as_mut_ptr(), std::ptr::null_mut(), len as u32) };
            (at, n) = (at + len, n * 2 % 5_003);
        }
        assert!(y[..late].iter().all(|&v| v == 0.0));
        assert_eq!(&y[late..], &x[..x.len() - late]);
        assert_eq!(d.reduction_db(), 0.0);
        // On again without a jump bigger than the sound's own.
        d.set_bypass(false);
        let mut z: Vec<f32> = (20_000..40_000).map(|i| (i as f32 * 0.05).sin()).collect();
        // SAFETY: as above.
        unsafe { d.rt_process(z.as_mut_ptr(), std::ptr::null_mut(), z.len() as u32) };
        assert!(z
            .windows(2)
            .all(|w| w[0].is_finite() && (w[1] - w[0]).abs() < 0.2));
    }

    #[test]
    fn a_dsp_runs_and_takes_values_from_another_thread() {
        let d = dsp_new("utility", 48_000.0).unwrap();
        assert!(dsp_new("nope", 48_000.0).is_err());
        d.set_param(0, -6.0);
        d.set_param(99, 1.0); // ignored
        let mut l = vec![1.0f32; 48_000];
        let mut r = vec![1.0f32; 48_000];
        unsafe { d.rt_process(l.as_mut_ptr(), r.as_mut_ptr(), 48_000) };
        assert!((l[47_999] - 0.501).abs() < 0.002 && (r[47_999] - 0.501).abs() < 0.002);
        unsafe { d.rt_process(std::ptr::null_mut(), r.as_mut_ptr(), 8) };
        let lim = dsp_new("limiter", 48_000.0).unwrap();
        assert!(lim.latency_samples() > 0);
        let gen = dsp_new("tone", 48_000.0).unwrap();
        let mut m = vec![0.0f32; 4_800];
        unsafe { gen.rt_process(m.as_mut_ptr(), std::ptr::null_mut(), 4_800) };
        assert!(
            m.iter().any(|v| v.abs() > 0.01),
            "a generator on a mono buffer"
        );
    }

    fn lfo(target: u32, depth: f32) -> BridgeModulator {
        BridgeModulator {
            kind: "lfo".into(),
            values: Vec::new(), // its defaults: a sine, one cycle a beat
            targets: vec![target],
            depths: vec![depth],
        }
    }

    #[test]
    fn a_modulated_gain_moves_with_the_song_and_shows_where_it_is() {
        // Utility gain -12 dB, a sine swinging 1/8 of its 72 dB each way:
        // at 120 BPM a beat is 24,000 frames.
        let play = |block: usize| {
            let mut d = dsp_new("utility", 48_000.0).unwrap();
            assert!(d.add_modulator(&lfo(0, 0.125)).is_ok());
            assert!(d
                .add_modulator(&BridgeModulator {
                    kind: "nope".into(),
                    ..lfo(0, 1.0)
                })
                .is_err());
            d.set_param(0, -12.0);
            assert_eq!((d.modulated(0), d.modulated(99)), (-1.0, -1.0));
            let (mut l, mut r) = (vec![1.0f32; 24_000], vec![1.0f32; 24_000]);
            for at in (0..24_000).step_by(block) {
                let n = block.min(24_000 - at);
                d.rt_place(at as i64, true);
                unsafe {
                    d.rt_process(l[at..].as_mut_ptr(), r[at..].as_mut_ptr(), n as u32);
                }
            }
            assert!((0.0..=1.0).contains(&d.modulated(0)));
            assert_eq!(d.modulated(3), -1.0, "width isn't moved");
            assert_eq!(l, r);
            l
        };
        let l = play(480);
        let db = |x: f32| 20.0 * x.log10();
        // Up to -3 and down to -21 dB, a little rounded by the gain's own
        // smoothing.
        let top = db(l[2_000..].iter().copied().fold(0.0, f32::max));
        let bottom = db(l[12_000..].iter().copied().fold(1.0, f32::min));
        assert!((top + 3.0).abs() < 0.5, "{top}");
        assert!((bottom + 21.0).abs() < 0.5, "{bottom}");
        let other = play(512);
        let worst = l.iter().zip(&other).map(|(a, b)| (a - b).abs());
        assert!(worst.fold(0.0, f32::max) < 1e-4, "the buffer size shows");
    }

    #[test]
    fn values_and_audio_cross_threads() {
        let d = std::sync::Arc::new(*dsp_new("compressor", 48_000.0).unwrap());
        let a = {
            let d = d.clone();
            std::thread::spawn(move || {
                let mut x = vec![0.5f32; 256];
                for _ in 0..2000 {
                    unsafe { d.rt_process(x.as_mut_ptr(), std::ptr::null_mut(), 256) };
                }
            })
        };
        for i in 0..2000 {
            d.set_param((i % 7) as u32, i as f32);
            let _ = d.reduction_db();
        }
        a.join().unwrap();
    }
}
