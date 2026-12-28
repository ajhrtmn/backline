//! Gate, compressor and true-peak limiter (plan §2k), stereo-linked.

use crate::{clamp_rate, clamped, coef, db_to_gain, faded, Processor};
use bl_meters::truepeak::{interpolator, PHASES, TAPS};

fn clean(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

fn to_db(g: f32) -> f32 {
    20.0 * g.max(1e-9).log10()
}

/// The loudest of this frame's samples across channels (non-finite: 0).
fn frame_peak(channels: &[&mut [f32]], i: usize) -> f32 {
    channels
        .iter()
        .fold(0.0f32, |m, c| m.max(clean(c[i]).abs()))
}

// ---------------------------------------------------------------------------

pub struct Gate {
    rate: f32,
    open_at: f32,
    close_at: f32,
    floor: f32,
    attack: f32,
    release: f32,
    hold_samples: u32,
    hpf_r: f32,
    hpf: [(f32, f32); 2],
    env: f32,
    env_fall: f32,
    held: u32,
    gain: f32,
    open: bool,
}

impl Gate {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        let mut g = Gate {
            rate,
            open_at: 0.0,
            close_at: 0.0,
            floor: 0.0,
            attack: 0.0,
            release: 0.0,
            hold_samples: 0,
            hpf_r: 1.0,
            hpf: [(0.0, 0.0); 2],
            env: 0.0,
            env_fall: coef(5.0, rate),
            held: 0,
            gain: 0.0,
            open: false,
        };
        let spec = crate::spec("gate").unwrap();
        for (i, p) in spec.params.iter().enumerate() {
            g.set(i, p.default);
        }
        g.gain = g.floor;
        g
    }
}

impl Gate {
    /// The gate, opened by `key` when there is one (a sidechain), else by
    /// its own input.
    fn run(&mut self, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        let mut n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        if !key.is_empty() {
            n = n.min(key.iter().map(|c| c.len()).min().unwrap_or(0));
        }
        for i in 0..n {
            // Detector: high-passed, so low end doesn't hold it open.
            let mut level = 0.0f32;
            let mut listen = |x: f32, s: &mut (f32, f32)| {
                let x = clean(x);
                let y = x - s.0 + self.hpf_r * s.1;
                *s = (x, y);
                level = level.max(y.abs());
            };
            if key.is_empty() {
                for (c, s) in channels.iter().zip(self.hpf.iter_mut()) {
                    listen(c[i], s);
                }
            } else {
                for (c, s) in key.iter().zip(self.hpf.iter_mut()) {
                    listen(c[i], s);
                }
            }
            self.env = level.max(self.env * self.env_fall);
            if self.env >= self.open_at {
                self.open = true;
                self.held = self.hold_samples;
            } else if self.env < self.close_at {
                if self.held > 0 {
                    self.held -= 1;
                } else {
                    self.open = false;
                }
            }
            let (target, c) = if self.open {
                (1.0, self.attack)
            } else {
                (self.floor, self.release)
            };
            self.gain = target + (self.gain - target) * c;
            for ch in channels.iter_mut() {
                ch[i] = clean(ch[i]) * self.gain;
            }
        }
        self.env = faded(self.env);
        self.hpf = self.hpf.map(|(x, y)| (faded(x), faded(y)));
    }
}

impl Processor for Gate {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "gate");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => {
                self.open_at = db_to_gain(v);
                // 4 dB of hysteresis so a signal at the threshold doesn't chatter.
                self.close_at = db_to_gain(v - 4.0);
            }
            1 => self.floor = db_to_gain(v),
            2 => self.attack = coef(v, self.rate),
            3 => self.hold_samples = (v * 0.001 * self.rate) as u32,
            4 => self.release = coef(v, self.rate),
            5 => self.hpf_r = 1.0 - std::f32::consts::TAU * v / self.rate,
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        self.run(channels, &[]);
    }

    fn process_keyed(&mut self, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        self.run(channels, key);
    }

    fn keyed(&self) -> bool {
        true
    }

    fn reduction_db(&self) -> f32 {
        to_db(self.gain)
    }

    fn reset(&mut self) {
        self.env = 0.0;
        self.hpf = [(0.0, 0.0); 2];
        self.held = 0;
        self.open = false;
        self.gain = self.floor;
    }
}

// ---------------------------------------------------------------------------

pub struct Compressor {
    rate: f32,
    threshold: f32,
    ratio: f32,
    knee: f32,
    attack: f32,
    release: f32,
    makeup: f32,
    auto: bool,
    /// Peak detector: jumps up, falls at the release rate.
    level: f32,
    fall: f32,
    gr: f32,
}

impl Compressor {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        let mut c = Compressor {
            rate,
            threshold: -18.0,
            ratio: 4.0,
            knee: 6.0,
            attack: 0.0,
            release: 0.0,
            makeup: 0.0,
            auto: true,
            level: 0.0,
            fall: 0.0,
            gr: 0.0,
        };
        for (i, p) in crate::spec("compressor").unwrap().params.iter().enumerate() {
            c.set(i, p.default);
        }
        c
    }

    /// The static curve: gain change in dB (≤ 0) for an input level in dB.
    pub fn curve(&self, x: f32) -> f32 {
        let (t, r, w) = (self.threshold, self.ratio, self.knee);
        let over = x - t;
        let y = if 2.0 * over < -w {
            x
        } else if w > 0.0 && 2.0 * over.abs() <= w {
            x + (1.0 / r - 1.0) * (over + w / 2.0).powi(2) / (2.0 * w)
        } else {
            t + over / r
        };
        (y - x).min(0.0)
    }

    fn makeup_db(&self) -> f32 {
        // Auto: half the reduction a full-scale signal would get, a common
        // and gentle choice that keeps bypass comparisons fair-ish (gain
        // match does the exact job, plan §2l).
        self.makeup
            + if self.auto {
                -self.curve(0.0) * 0.5
            } else {
                0.0
            }
    }
}

impl Processor for Compressor {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "compressor");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.threshold = v,
            1 => self.ratio = v,
            2 => self.knee = v,
            3 => self.attack = coef(v, self.rate),
            4 => {
                self.release = coef(v, self.rate);
                self.fall = self.release;
            }
            5 => self.makeup = v,
            6 => self.auto = v >= 0.5,
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        self.run(channels, &[]);
    }

    fn process_keyed(&mut self, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        self.run(channels, key);
    }

    fn keyed(&self) -> bool {
        true
    }

    fn reduction_db(&self) -> f32 {
        self.gr
    }

    fn reset(&mut self) {
        self.gr = 0.0;
        self.level = 0.0;
    }
}

impl Compressor {
    /// Compress, listening to `key` when there is one (a sidechain).
    fn run(&mut self, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        let mut n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        if !key.is_empty() {
            n = n.min(key.iter().map(|c| c.len()).min().unwrap_or(0));
        }
        let makeup = self.makeup_db();
        for i in 0..n {
            let peak = if key.is_empty() {
                frame_peak(channels, i)
            } else {
                key.iter().fold(0.0f32, |m, c| m.max(clean(c[i]).abs()))
            };
            self.level = peak.max(self.level * self.fall);
            let x = to_db(self.level);
            let target = self.curve(x);
            let c = if target < self.gr {
                self.attack
            } else {
                self.release
            };
            self.gr = target + (self.gr - target) * c;
            let g = db_to_gain(self.gr + makeup);
            for ch in channels.iter_mut() {
                ch[i] = clean(ch[i]) * g;
            }
        }
        self.level = faded(self.level);
        self.gr = faded(self.gr);
    }
}

// ---------------------------------------------------------------------------

/// Look-ahead time: long enough to catch a peak smoothly, short enough to
/// play live.
const LOOKAHEAD_MS: f32 = 1.5;
/// Headroom below the ceiling for the small error of estimating true peak
/// before the gain is applied.
const MARGIN_DB: f32 = 0.1;

pub struct Limiter {
    rate: f32,
    ceiling: f32,
    drive_target: f32,
    drive: f32,
    glide: f32,
    release: f32,
    /// Look-ahead length in samples.
    len: usize,
    /// Required gain per sample over the look-ahead window.
    req: Vec<f32>,
    /// The released envelope over the window, and its running sum.
    env_ring: Vec<f32>,
    env_sum: f64,
    env: f32,
    /// Audio delay lines (per channel), `delay` samples long.
    delay: usize,
    lines: [Vec<f32>; 2],
    /// Detector history for the 4× interpolator (per channel).
    hist: [[f32; TAPS]; 2],
    coef: [[f32; TAPS]; PHASES],
    pos: usize,
    dpos: usize,
    hpos: usize,
    gain_now: f32,
}

impl Limiter {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        let len = ((LOOKAHEAD_MS * 0.001 * rate).ceil() as usize).max(2);
        // The interpolator reports a sample's neighbourhood TAPS/2 late.
        let delay = len - 1 + TAPS / 2;
        let mut l = Limiter {
            rate,
            ceiling: db_to_gain(-1.0 - MARGIN_DB),
            drive_target: 1.0,
            drive: 1.0,
            glide: coef(20.0, rate),
            release: 0.0,
            len,
            req: vec![1.0; len],
            env_ring: vec![1.0; len],
            env_sum: len as f64,
            env: 1.0,
            delay,
            lines: [vec![0.0; delay], vec![0.0; delay]],
            hist: [[0.0; TAPS]; 2],
            coef: interpolator(),
            pos: 0,
            dpos: 0,
            hpos: 0,
            gain_now: 1.0,
        };
        for (i, p) in crate::spec("limiter").unwrap().params.iter().enumerate() {
            l.set(i, p.default);
        }
        l
    }

    /// The true peak around the newest sample of channel `c`: the 4×
    /// interpolated points of the history window.
    fn tp(&self, c: usize) -> f32 {
        let h = &self.hist[c];
        let mut peak = 0.0f32;
        for phase in &self.coef {
            let mut acc = 0.0f32;
            for (t, k) in phase.iter().enumerate() {
                acc += k * h[(self.hpos + t) % TAPS];
            }
            peak = peak.max(acc.abs());
        }
        peak
    }
}

impl Processor for Limiter {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "limiter");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.ceiling = db_to_gain(v - MARGIN_DB),
            1 => self.drive_target = db_to_gain(v),
            2 => self.release = coef(v, self.rate),
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let chans = channels.len().min(2);
        for i in 0..n {
            self.drive = self.drive_target + (self.drive - self.drive_target) * self.glide;
            // Detector: push this frame into the history, find its true peak.
            let mut peak = 0.0f32;
            for c in 0..chans {
                let x = clean(channels[c][i]) * self.drive;
                self.hist[c][self.hpos] = x;
                peak = peak.max(x.abs());
            }
            self.hpos = (self.hpos + 1) % TAPS;
            for c in 0..chans {
                peak = peak.max(self.tp(c));
            }
            let need = if peak > self.ceiling {
                self.ceiling / peak
            } else {
                1.0
            };
            // Hold the smallest gain needed anywhere in the window…
            self.req[self.pos] = need;
            let held = self.req.iter().fold(1.0f32, |m, &v| m.min(v));
            // …release slowly, fall at once…
            self.env = if held < self.env {
                held
            } else {
                held + (self.env - held) * self.release
            };
            // …and average over the window, so the gain is down by the time
            // the peak comes out of the delay, with no step.
            self.env_sum += (self.env - self.env_ring[self.pos]) as f64;
            self.env_ring[self.pos] = self.env;
            self.pos = (self.pos + 1) % self.len;
            let g = ((self.env_sum / self.len as f64) as f32).min(1.0);
            self.gain_now = g;
            for c in 0..chans {
                let x = clean(channels[c][i]) * self.drive;
                let line = &mut self.lines[c];
                let out = line[self.dpos];
                line[self.dpos] = x;
                channels[c][i] = out * g;
            }
            self.dpos = (self.dpos + 1) % self.delay;
        }
        // Keep the running sum honest over long sessions.
        self.env_sum = self.env_ring.iter().map(|&v| v as f64).sum();
    }

    fn latency(&self) -> usize {
        self.delay
    }

    fn reduction_db(&self) -> f32 {
        to_db(self.gain_now)
    }

    fn reset(&mut self) {
        self.req.fill(1.0);
        self.env_ring.fill(1.0);
        self.env_sum = self.len as f64;
        self.env = 1.0;
        for l in &mut self.lines {
            l.fill(0.0);
        }
        self.hist = [[0.0; TAPS]; 2];
        self.gain_now = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(n: usize, f: f32, amp: f32) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (std::f32::consts::TAU * f * i as f32 / 48_000.0).sin())
            .collect()
    }

    fn peak_db(x: &[f32]) -> f32 {
        to_db(x.iter().fold(0.0f32, |m, v| m.max(v.abs())))
    }

    #[test]
    fn the_compressor_follows_its_curve() {
        let mut c = Compressor::new(48_000.0);
        c.set(2, 0.0); // hard knee
        c.set(6, 0.0); // no auto make-up
        let mut x = sine(96_000, 1_000.0, db_to_gain(-6.0));
        c.process(&mut [&mut x]);
        // -6 in, threshold -18, 4:1 → -18 + 12/4 = -15 (peak detector, so
        // the steady sine's peak lands on the curve).
        let out = peak_db(&x[48_000..]);
        assert!((out + 15.0).abs() < 0.3, "{out}");
        assert!((c.curve(-30.0)).abs() < 1e-6, "no change below threshold");
        c.set(2, 12.0);
        assert!(
            c.curve(-18.0) < 0.0 && c.curve(-18.0) > -3.0,
            "the knee eases in"
        );
    }

    #[test]
    fn the_gate_closes_below_threshold_and_opens_above() {
        let mut g = Gate::new(48_000.0);
        g.set(0, -40.0);
        g.set(1, -60.0);
        let mut quiet = sine(48_000, 1_000.0, db_to_gain(-50.0));
        g.process(&mut [&mut quiet]);
        assert!(
            peak_db(&quiet[24_000..]) < -105.0,
            "quiet is gated: {}",
            peak_db(&quiet[24_000..])
        );
        let mut loud = sine(48_000, 1_000.0, db_to_gain(-20.0));
        g.process(&mut [&mut loud]);
        assert!((peak_db(&loud[4_800..]) + 20.0).abs() < 0.1, "loud passes");
        // The sidechain filter: a loud 40 Hz rumble at 300 Hz HPF stays shut.
        let mut g = Gate::new(48_000.0);
        g.set(0, -30.0);
        g.set(5, 300.0);
        let mut rumble = sine(48_000, 40.0, db_to_gain(-24.0));
        g.process(&mut [&mut rumble]);
        assert!(
            peak_db(&rumble[24_000..]) < -60.0,
            "{}",
            peak_db(&rumble[24_000..])
        );
    }

    /// M3 exit-style test: hot, peaky stereo material driven 12 dB into a
    /// -1 dBTP ceiling never measures above -1.0 dBTP on the meter.
    #[test]
    fn the_limiter_holds_its_true_peak_ceiling() {
        let mut l = Limiter::new(48_000.0);
        l.set(0, -1.0);
        l.set(1, 12.0);
        let n = 480_000;
        let mut seed = 7u32;
        let mut left = vec![0.0f32; n];
        let mut right = vec![0.0f32; n];
        for i in 0..n {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let t = i as f32 / 48_000.0;
            // Near-Nyquist content makes the worst inter-sample peaks.
            let x = 0.3 * (std::f32::consts::TAU * 11_997.0 * t).sin()
                + 0.2 * (std::f32::consts::TAU * 60.0 * t).sin()
                + if i % 9_600 < 20 { 0.4 } else { 0.0 };
            left[i] = x;
            right[i] = if seed.is_multiple_of(2) { x } else { -x * 0.8 };
        }
        for (a, b) in left.chunks_mut(512).zip(right.chunks_mut(512)) {
            l.process(&mut [a, b]);
        }
        let mut tp = bl_meters::TruePeak::new(2);
        tp.process(&[&left[4_800..], &right[4_800..]]);
        let max = tp.max_db();
        assert!(
            max <= -1.0,
            "true peak {max:.3} dBTP over a -1 dBTP ceiling"
        );
        assert!(max > -2.5, "and it isn't needlessly quiet: {max:.3}");
    }

    #[test]
    fn the_limiter_reports_its_delay_and_passes_quiet_audio_untouched() {
        let mut l = Limiter::new(48_000.0);
        let d = l.latency();
        assert_eq!(d, 72 - 1 + TAPS / 2);
        let mut x = vec![0.0f32; 512];
        x[0] = 0.25;
        l.process(&mut [&mut x]);
        assert_eq!(
            x[d], 0.25,
            "an impulse under the ceiling comes out {d} samples late, unchanged"
        );
        assert_eq!(x.iter().filter(|v| **v != 0.0).count(), 1);
    }

    #[test]
    fn a_key_drives_the_compressor_and_the_gate() {
        let mut c = Compressor::new(48_000.0);
        c.set(0, -30.0); // threshold
        c.set(1, 10.0); // ratio
        let quiet = vec![0.01f32; 4_800];
        let loud = vec![0.9f32; 4_800];
        let silent = vec![0.0f32; 4_800];
        // Its own quiet input: nothing to do.
        let mut a = quiet.clone();
        c.process(&mut [&mut a]);
        assert!(c.reduction_db() > -1.0);
        // Keyed by a loud track: it ducks the quiet one.
        let mut b = quiet.clone();
        c.process_keyed(&mut [&mut b], &[&loud]);
        assert!(c.reduction_db() < -6.0, "{}", c.reduction_db());
        assert!(b[4_799] < a[4_799] * 0.5, "{} vs {}", b[4_799], a[4_799]);
        // Garbage in the key changes nothing dangerous.
        let mut d = quiet.clone();
        c.process_keyed(
            &mut [&mut d],
            &[&[f32::NAN; 4_800], &[f32::INFINITY; 4_800]],
        );
        assert!(d.iter().all(|x| x.is_finite()));
        // A short key: only as far as the key goes.
        let mut e = quiet.clone();
        c.process_keyed(&mut [&mut e], &[&loud[..10]]);
        let mut g = Gate::new(48_000.0);
        let mut h = quiet.clone();
        g.process_keyed(&mut [&mut h], &[&silent]);
        let closed = h[4_799].abs();
        let mut h2 = quiet.clone();
        // The gate's detector is high-passed: a tone, not a constant.
        let tone: Vec<f32> = (0..4_800).map(|i| 0.9 * (i as f32 * 0.05).sin()).collect();
        g.process_keyed(&mut [&mut h2], &[&tone]);
        assert!(
            h2[4_799].abs() > 0.009 && closed < 0.005,
            "a loud key opens the gate: {} vs {closed}",
            h2[4_799]
        );
        assert!(c.keyed() && g.keyed());
    }
}
