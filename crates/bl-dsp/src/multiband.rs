//! Multiband upward/downward compressor (plan §2k): three bands, each
//! pulled down above one threshold and lifted up below another, for the
//! loud, dense sound people reach for in beat-making. Original design:
//! generic controls, no other product's curve or look.
//!
//! The bands are split with Linkwitz-Riley crossovers (two Butterworth
//! sections each), and the low band runs through the upper crossover's
//! all-pass, so at depth 0 the three bands add back to the input with flat
//! magnitude. Depth scales how far each band's gain moves (0 = none);
//! time scales every attack and release. Stereo-linked per band; real-time
//! safe (no allocation after `new`).
//!
//! The filters and the levels count in double precision: in single, a split
//! at 88 Hz made noise of its own 90 dB under the sound, which the lift then
//! brought up.

use crate::{clamp_rate, clamped, coef, db_to_gain, Processor};

/// Per band (low, mid, high): attack and release at time 1, ms.
const ATTACK_MS: [f32; 3] = [10.0, 4.0, 2.0];
const RELEASE_MS: [f32; 3] = [220.0, 130.0, 80.0];
/// Upward boost fades out between these levels, so silence stays silent.
const LIFT_FADE_DB: (f32, f32) = (-90.0, -70.0);

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    /// A Butterworth low-pass (`high` false) or high-pass section.
    fn butterworth(freq: f32, rate: f32, high: bool) -> Self {
        let f = f64::from(freq.clamp(10.0, rate * 0.45));
        let w = 2.0 * std::f64::consts::PI * f / f64::from(rate);
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high {
            ((1.0 + c) / 2.0, -(1.0 + c))
        } else {
            ((1.0 - c) / 2.0, 1.0 - c)
        };
        Biquad {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b0 / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// New coefficients, state kept (no click when a crossover moves).
    fn retune(&mut self, other: Biquad) {
        let (z1, z2) = (self.z1, self.z2);
        *self = other;
        self.z1 = z1;
        self.z2 = z2;
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if !self.z1.is_finite() || !self.z2.is_finite() {
            self.z1 = 0.0;
            self.z2 = 0.0;
        }
        y
    }

    fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// See [`crate::faded`].
    fn fade(&mut self) {
        if self.z1.abs() < 1e-30 && self.z2.abs() < 1e-30 {
            self.clear();
        }
    }
}

/// A Linkwitz-Riley 4th-order filter: two identical Butterworth sections.
#[derive(Clone, Copy, Default)]
struct Lr4([Biquad; 2]);

impl Lr4 {
    fn new(freq: f32, rate: f32, high: bool) -> Self {
        let b = Biquad::butterworth(freq, rate, high);
        Lr4([b, b])
    }
    fn retune(&mut self, freq: f32, rate: f32, high: bool) {
        let b = Biquad::butterworth(freq, rate, high);
        self.0[0].retune(b);
        self.0[1].retune(b);
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.0[0].run(x);
        self.0[1].run(y)
    }
    fn clear(&mut self) {
        self.0.iter_mut().for_each(Biquad::clear);
    }
    fn fade(&mut self) {
        self.0.iter_mut().for_each(Biquad::fade);
    }
}

/// One channel's crossover network.
#[derive(Clone, Copy, Default)]
struct Split {
    low: Lr4,
    rest: Lr4,
    mid: Lr4,
    high: Lr4,
    /// The upper crossover's all-pass on the low band (its LP + HP).
    ap_lp: Lr4,
    ap_hp: Lr4,
}

impl Split {
    fn new(lo: f32, hi: f32, rate: f32) -> Self {
        Split {
            low: Lr4::new(lo, rate, false),
            rest: Lr4::new(lo, rate, true),
            mid: Lr4::new(hi, rate, false),
            high: Lr4::new(hi, rate, true),
            ap_lp: Lr4::new(hi, rate, false),
            ap_hp: Lr4::new(hi, rate, true),
        }
    }
    fn retune(&mut self, lo: f32, hi: f32, rate: f32) {
        self.low.retune(lo, rate, false);
        self.rest.retune(lo, rate, true);
        self.mid.retune(hi, rate, false);
        self.high.retune(hi, rate, true);
        self.ap_lp.retune(hi, rate, false);
        self.ap_hp.retune(hi, rate, true);
    }
    #[inline]
    fn bands(&mut self, x: f32) -> [f32; 3] {
        let x = f64::from(x);
        let low = self.low.run(x);
        let low = self.ap_lp.run(low) + self.ap_hp.run(low);
        let rest = self.rest.run(x);
        [low, self.mid.run(rest), self.high.run(rest)].map(|b| b as f32)
    }
    fn all(&mut self) -> [&mut Lr4; 6] {
        [
            &mut self.low,
            &mut self.rest,
            &mut self.mid,
            &mut self.high,
            &mut self.ap_lp,
            &mut self.ap_hp,
        ]
    }
    fn clear(&mut self) {
        self.all().into_iter().for_each(Lr4::clear);
    }
    fn fade(&mut self) {
        self.all().into_iter().for_each(Lr4::fade);
    }
}

pub struct Multiband {
    rate: f32,
    depth: f32,
    time: f32,
    down_threshold: f32,
    down_ratio: f32,
    up_threshold: f32,
    up_ratio: f32,
    up_max: f32,
    band_gain: [f32; 3],
    xover: (f32, f32),
    output: f32,
    split: [Split; 2],
    /// Per band: detector level (linear), attack and release coefficients.
    level: [f64; 3],
    attack: [f64; 3],
    release: [f64; 3],
    /// The most any band was pulled down in the last block, dB (≤ 0).
    gr: f32,
}

impl Multiband {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        let mut m = Multiband {
            rate,
            depth: 1.0,
            time: 1.0,
            down_threshold: -30.0,
            down_ratio: 10.0,
            up_threshold: -40.0,
            up_ratio: 3.0,
            up_max: 24.0,
            band_gain: [0.0; 3],
            xover: (88.0, 2_500.0),
            output: 0.0,
            split: [Split::new(88.0, 2_500.0, rate); 2],
            level: [0.0; 3],
            attack: [0.0; 3],
            release: [0.0; 3],
            gr: 0.0,
        };
        m.times();
        m
    }

    fn times(&mut self) {
        for b in 0..3 {
            self.attack[b] = coef(ATTACK_MS[b] * self.time, self.rate).into();
            self.release[b] = coef(RELEASE_MS[b] * self.time, self.rate).into();
        }
    }

    /// The crossovers, kept apart by at least an octave and a half.
    fn crossovers(&mut self) {
        let lo = self.xover.0;
        let hi = self.xover.1.max(lo * 2.8);
        for s in &mut self.split {
            s.retune(lo, hi, self.rate);
        }
    }

    /// How far a band at `x` dB moves, dB (before depth): down above one
    /// threshold, up below the other.
    fn curve(&self, x: f32) -> f32 {
        if x > self.down_threshold {
            return (self.down_threshold - x) * (1.0 - 1.0 / self.down_ratio);
        }
        if x < self.up_threshold {
            let lift = ((self.up_threshold - x) * (1.0 - 1.0 / self.up_ratio)).min(self.up_max);
            let (lo, hi) = LIFT_FADE_DB;
            return lift * ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
        }
        0.0
    }
}

impl Processor for Multiband {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "multiband");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.depth = v / 100.0,
            1 => {
                self.time = v;
                self.times();
            }
            2 => self.down_threshold = v,
            3 => self.down_ratio = v,
            4 => self.up_threshold = v,
            5 => self.up_ratio = v,
            6 => self.up_max = v,
            7..=9 => self.band_gain[index - 7] = v,
            10 => {
                self.xover.0 = v;
                self.crossovers();
            }
            11 => {
                self.xover.1 = v;
                self.crossovers();
            }
            12 => self.output = v,
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let chans = channels.len().min(2);
        let out_gain = db_to_gain(self.output);
        let band_gain = self.band_gain.map(db_to_gain);
        let mut most = 0.0f32;
        for i in 0..n {
            let mut bands = [[0.0f32; 3]; 2];
            let mut peak = [0.0f32; 3];
            for c in 0..chans {
                let x = channels[c][i];
                let x = if x.is_finite() { x } else { 0.0 };
                bands[c] = self.split[c].bands(x);
                for b in 0..3 {
                    peak[b] = peak[b].max(bands[c][b].abs());
                }
            }
            let mut gain = [1.0f32; 3];
            for b in 0..3 {
                let peak = f64::from(peak[b]);
                let k = if peak > self.level[b] {
                    self.attack[b]
                } else {
                    self.release[b]
                };
                self.level[b] = peak + (self.level[b] - peak) * k;
                let x = 20.0 * (self.level[b] as f32).max(1e-9).log10();
                let moved = self.curve(x) * self.depth;
                most = most.min(moved);
                gain[b] = db_to_gain(moved) * band_gain[b];
            }
            for c in 0..chans {
                let y = bands[c][0] * gain[0] + bands[c][1] * gain[1] + bands[c][2] * gain[2];
                channels[c][i] = y * out_gain;
            }
        }
        // Channels past two pass untouched (the engine gives one or two).
        self.gr = most;
        self.split.iter_mut().for_each(Split::fade);
        self.level = self.level.map(|l| if l < 1e-30 { 0.0 } else { l });
    }

    fn reduction_db(&self) -> f32 {
        self.gr
    }

    fn reset(&mut self) {
        self.split.iter_mut().for_each(Split::clear);
        self.level = [0.0; 3];
        self.gr = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{make, spec};

    fn rms_db(x: &[f32]) -> f32 {
        let ms = x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32;
        10.0 * ms.max(1e-20).log10()
    }

    /// RMS out minus RMS in for `secs` of a sine, the last half measured.
    fn change(p: &mut dyn Processor, freq: f32, amp: f32, secs: f32) -> f32 {
        let n = (48_000.0 * secs) as usize;
        let input: Vec<f32> = (0..n)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin())
            .collect();
        let mut l = input.clone();
        let mut r = input.clone();
        for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            p.process(&mut [a, b]);
        }
        rms_db(&l[n / 2..]) - rms_db(&input[n / 2..])
    }

    fn set(p: &mut dyn Processor, id: &str, v: f32) {
        let (i, _) = spec("multiband").unwrap().param(id).unwrap();
        p.set(i, v);
    }

    #[test]
    fn at_depth_zero_the_bands_add_back_flat() {
        for f in [40.0, 88.0, 300.0, 1_000.0, 2_500.0, 8_000.0, 15_000.0] {
            let mut p = make("multiband", 48_000.0).unwrap();
            set(&mut *p, "depth", 0.0);
            let d = change(&mut *p, f, 0.25, 1.0);
            assert!(d.abs() < 0.1, "{f} Hz moved {d} dB");
        }
    }

    #[test]
    fn loud_bands_come_down_and_quiet_ones_come_up() {
        let mut p = make("multiband", 48_000.0).unwrap();
        let loud = change(&mut *p, 1_000.0, 0.9, 1.0);
        assert!(loud < -6.0, "loud mid: {loud}");
        assert!(p.reduction_db() < -6.0);
        let mut p = make("multiband", 48_000.0).unwrap();
        let quiet = change(&mut *p, 1_000.0, 0.003, 2.0); // about -53 dB
        assert!(quiet > 6.0, "quiet mid: {quiet}");
        let mut p = make("multiband", 48_000.0).unwrap();
        let silent = change(&mut *p, 1_000.0, 0.0, 0.5);
        assert!(silent <= 0.0, "silence stays silent");
    }

    #[test]
    fn depth_scales_the_effect_and_crossovers_can_cross() {
        let mut full = make("multiband", 48_000.0).unwrap();
        let mut half = make("multiband", 48_000.0).unwrap();
        set(&mut *half, "depth", 50.0);
        let (a, b) = (
            change(&mut *full, 200.0, 0.9, 1.0),
            change(&mut *half, 200.0, 0.9, 1.0),
        );
        assert!(b > a && b < 0.0, "full {a}, half {b}");
        // The high crossover set below the low one is pushed above it.
        let mut p = make("multiband", 48_000.0).unwrap();
        set(&mut *p, "xover_low", 1_000.0);
        set(&mut *p, "xover_high", 1_000.0);
        set(&mut *p, "depth", 0.0);
        assert!(change(&mut *p, 1_500.0, 0.25, 1.0).abs() < 0.2);
    }
}
