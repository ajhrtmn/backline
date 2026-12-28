//! Sample peak with hold, and RMS over a sliding 300 ms window.
//!
//! RMS is sine-referenced: a full-scale sine reads 0 dB (the plain RMS of a
//! sine is −3.01 dB), the convention most strip meters use, so peak and RMS
//! agree on a sine.

use crate::{clamp_setup, to_db, FLOOR_DB};

/// How long a peak stays up before it starts to fall.
pub const HOLD_SECONDS: f64 = 1.5;
/// How fast a held peak falls afterwards.
pub const FALL_DB_PER_SECOND: f64 = 20.0;
/// The RMS window.
pub const RMS_SECONDS: f64 = 0.3;

/// Peak and sum of squares in eight independent lanes, which the compiler
/// turns into vector instructions (one running sum can't be reordered).
fn lanes(x: &[f32]) -> (f32, f32) {
    let (mut p, mut s) = ([0.0f32; 8], [0.0f32; 8]);
    let (chunks, rest) = x.as_chunks::<8>();
    for c in chunks {
        for k in 0..8 {
            let v = c[k];
            let a = v.abs();
            p[k] = if a > p[k] { a } else { p[k] };
            s[k] += v * v;
        }
    }
    let mut peak = p.iter().fold(0.0f32, |m, &v| if v > m { v } else { m });
    let mut sum: f32 = s.iter().sum();
    for &v in rest {
        let a = v.abs();
        peak = if a > peak { a } else { peak };
        sum += v * v;
    }
    // A NaN never wins a `>` comparison, so flag it through the sum.
    if x.iter().any(|v| v.is_nan()) {
        sum = f32::NAN;
    }
    (peak, sum)
}

pub struct Level {
    rate: f64,
    channels: usize,
    peak: f64,
    hold: f64,
    hold_left: f64,
    /// Squares summed over the window, kept as a ring of per-block slots so
    /// it never drifts.
    ring: Vec<f64>,
    ring_samples: Vec<u32>,
    slot: usize,
    slot_fill: u32,
    slot_len: u32,
}

const SLOTS: usize = 30; // 10 ms each

impl Level {
    pub fn new(rate: f64, channels: usize) -> Self {
        let (rate, channels) = clamp_setup(rate, channels);
        Level {
            rate,
            channels,
            peak: 0.0,
            hold: 0.0,
            hold_left: 0.0,
            ring: vec![0.0; SLOTS],
            ring_samples: vec![0; SLOTS],
            slot: 0,
            slot_fill: 0,
            slot_len: ((rate * RMS_SECONDS) / SLOTS as f64).round().max(1.0) as u32,
        }
    }

    pub fn process(&mut self, channels: &[&[f32]]) {
        let chans = &channels[..channels.len().min(self.channels)];
        let n = chans.iter().map(|c| c.len()).min().unwrap_or(0);
        let per = 1.0 / chans.len().max(1) as f64;
        let mut block_peak = 0.0f32;
        // Whole runs up to each 10 ms slot boundary, so the inner loops are
        // plain sums the compiler vectorizes.
        let mut i = 0;
        while i < n {
            let run = ((self.slot_len - self.slot_fill) as usize).min(n - i);
            let mut sq = 0.0f64;
            for c in chans {
                let run = &c[i..i + run];
                // Fast path: plain sums the compiler vectorizes. A damaged
                // sample (NaN or infinite) makes the sum non-finite; then the
                // run is summed again, counting damaged samples as silence.
                let (mut peak, mut acc) = lanes(run);
                if !acc.is_finite() || !peak.is_finite() {
                    (peak, acc) = (0.0, 0.0);
                    for &x in run.iter().filter(|x| x.is_finite()) {
                        peak = peak.max(x.abs());
                        acc += x * x;
                    }
                }
                block_peak = block_peak.max(peak);
                sq += acc as f64;
            }
            self.ring[self.slot] += sq * per;
            self.ring_samples[self.slot] += run as u32;
            self.slot_fill += run as u32;
            if self.slot_fill >= self.slot_len {
                self.slot = (self.slot + 1) % SLOTS;
                self.ring[self.slot] = 0.0;
                self.ring_samples[self.slot] = 0;
                self.slot_fill = 0;
            }
            i += run;
        }
        let block_peak = block_peak as f64;
        // Peak with hold, then a steady fall.
        let secs = n as f64 / self.rate;
        self.peak = block_peak;
        if block_peak >= self.hold {
            self.hold = block_peak;
            self.hold_left = HOLD_SECONDS;
        } else if self.hold_left > 0.0 {
            self.hold_left -= secs;
        } else {
            self.hold *= 10f64.powf(-FALL_DB_PER_SECOND * secs / 20.0);
        }
    }

    pub fn peak_db(&self) -> f64 {
        to_db(self.peak)
    }

    pub fn hold_db(&self) -> f64 {
        to_db(self.hold)
    }

    pub fn rms_db(&self) -> f64 {
        let n: u32 = self.ring_samples.iter().sum();
        if n == 0 {
            return FLOOR_DB;
        }
        let ms = self.ring.iter().sum::<f64>() / n as f64;
        // +3.01 dB: sine-referenced.
        to_db((2.0 * ms).sqrt())
    }

    /// Back to nothing heard, in place: the audio thread does this.
    pub fn reset(&mut self) {
        self.peak = 0.0;
        self.hold = 0.0;
        self.hold_left = 0.0;
        self.ring.fill(0.0);
        self.ring_samples.fill(0);
        self.slot = 0;
        self.slot_fill = 0;
    }
}
