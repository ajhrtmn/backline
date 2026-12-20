//! True peak: the peak of the signal between samples, as a DAC or an encoder
//! would see it. ITU-R BS.1770-4 Annex 2: oversample 4×, take the peak.
//!
//! The 4× interpolator is a 48-tap windowed-sinc low-pass split into four
//! 12-tap phases, made once when the meter is made.

use crate::{clamp_setup, to_db};

/// Oversampling factor and taps per phase of the true-peak interpolator.
pub const PHASES: usize = 4;
pub const TAPS: usize = 12; // per phase

/// Samples handled per pass; longer blocks are split.
const CHUNK: usize = 1024;

/// The BS.1770 4× interpolator: `PHASES` phases of `TAPS` coefficients,
/// oldest-sample tap first. Shared with anything that must agree with this
/// meter about true peak (the limiter).
pub fn interpolator() -> [[f32; TAPS]; PHASES] {
    let n = PHASES * TAPS;
    let mut proto = [0.0f64; PHASES * TAPS];
    let centre = (n as f64 - 1.0) / 2.0;
    for (k, c) in proto.iter_mut().enumerate() {
        let t = (k as f64 - centre) / PHASES as f64;
        let sinc = if t.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t)
        };
        // Kaiser-like window (Blackman-Harris), for a clean stopband.
        let w = {
            let x = 2.0 * std::f64::consts::PI * k as f64 / (n as f64 - 1.0);
            0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()
        };
        *c = sinc * w;
    }
    let mut coef = [[0.0f32; TAPS]; PHASES];
    for (p, phase) in coef.iter_mut().enumerate() {
        // Each phase passes DC at unity.
        let sum: f64 = (0..TAPS).map(|t| proto[t * PHASES + p]).sum();
        let sum = if sum.abs() > 1e-12 { sum } else { 1.0 };
        for (t, c) in phase.iter_mut().enumerate() {
            *c = (proto[t * PHASES + p] / sum) as f32;
        }
        // Oldest sample first, to match the history window.
        phase.reverse();
    }
    coef
}

pub struct TruePeak {
    channels: usize,
    /// `PHASES` × `TAPS` coefficients, oldest-sample tap first.
    coef: [[f32; TAPS]; PHASES],
    /// Per channel: the last `TAPS - 1` samples, then room for a chunk.
    work: Vec<Vec<f32>>,
    /// One phase's output for a chunk.
    out: Vec<f32>,
    recent: f64,
    max: f64,
}

impl TruePeak {
    pub fn new(channels: usize) -> Self {
        let (_, channels) = clamp_setup(48_000.0, channels);
        let coef = interpolator();
        TruePeak {
            channels,
            coef,
            work: vec![vec![0.0; TAPS - 1 + CHUNK]; channels],
            out: vec![0.0; CHUNK],
            recent: 0.0,
            max: 0.0,
        }
    }

    pub fn process(&mut self, channels: &[&[f32]]) {
        let chans = &channels[..channels.len().min(self.channels)];
        let n = chans.iter().map(|c| c.len()).min().unwrap_or(0);
        let mut peak = 0.0f32;
        for (ci, c) in chans.iter().enumerate() {
            let work = &mut self.work[ci];
            for chunk in c[..n].chunks(CHUNK) {
                let len = chunk.len();
                // History, then the new samples (damaged ones as silence).
                for (w, &x) in work[TAPS - 1..TAPS - 1 + len].iter_mut().zip(chunk) {
                    *w = if x.is_finite() { x } else { 0.0 };
                }
                // Each phase as a block convolution: the inner loop runs
                // across samples, which the compiler vectorizes.
                let out = &mut self.out[..len];
                for phase in &self.coef {
                    out.fill(0.0);
                    for (t, &k) in phase.iter().enumerate() {
                        for (o, &x) in out.iter_mut().zip(&work[t..t + len]) {
                            *o += k * x;
                        }
                    }
                    peak = out.iter().fold(peak, |m, &y| m.max(y.abs()));
                }
                // Keep the last TAPS - 1 samples as the next history.
                work.copy_within(len..len + TAPS - 1, 0);
            }
        }
        self.recent = peak as f64;
        self.max = self.max.max(self.recent);
    }

    /// The true peak of the last block, in dBTP.
    pub fn recent_db(&self) -> f64 {
        to_db(self.recent)
    }

    /// The highest true peak since the last reset, in dBTP.
    pub fn max_db(&self) -> f64 {
        to_db(self.max)
    }

    pub fn reset(&mut self) {
        self.work.iter_mut().for_each(|w| w.fill(0.0));
        self.recent = 0.0;
        self.max = 0.0;
    }
}
