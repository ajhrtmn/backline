//! Loudness in LUFS (ITU-R BS.1770-4, EBU R128, EBU Tech 3341/3342).
//!
//! Signal path: K-weighting (a high shelf, then a high-pass) per channel; mean
//! square per 100 ms step; momentary = last 400 ms, short-term = last 3 s;
//! integrated = all 400 ms blocks (75% overlap), gated at −70 LUFS and then
//! 10 LU below their own mean. Loudness range (LRA) gates 3 s blocks at −70
//! LUFS and −20 LU, and spans their 10th to 95th percentiles.
//!
//! Storage is fixed at creation: integrated loudness and range keep a
//! histogram in 0.01 LU steps (−70 to +5 LUFS), so a meter that runs for days
//! never grows.

use crate::{clamp_setup, FLOOR_DB};

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The two K-weighting stages for any sample rate (the 48 kHz coefficients
/// of BS.1770 come out of these formulas exactly).
fn k_weighting(rate: f64) -> [Biquad; 2] {
    let pi = std::f64::consts::PI;
    // Stage 1: high shelf, +4 dB above ~1.7 kHz.
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (pi * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    // Stage 2: high-pass at ~38 Hz.
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (pi * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    [shelf, hp]
}

/// Channel weights: L, R, C at 1.0; the surrounds (channels 5 and 6 in a
/// 5.1 layout) at 1.41. The LFE (channel 4) isn't counted.
fn weight(channel: usize, channels: usize) -> f64 {
    match (channels, channel) {
        (6.., 3) => 0.0,
        (6.., 4 | 5) => 1.41,
        _ => 1.0,
    }
}

fn lufs(mean_square: f64) -> f64 {
    if mean_square > 0.0 && mean_square.is_finite() {
        (-0.691 + 10.0 * mean_square.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

const STEPS_MOMENTARY: usize = 4; // 400 ms
const STEPS_SHORT: usize = 30; // 3 s
const HIST_MIN: f64 = -70.0;
const HIST_STEP: f64 = 0.01;
const HIST_BINS: usize = 7501; // -70 .. +5 LUFS

pub struct Loudness {
    rate: f64,
    channels: usize,
    filters: Vec<[Biquad; 2]>,
    step_len: usize,
    step_fill: usize,
    step_sum: f64,
    /// Weighted mean squares of the last 30 steps (100 ms each), a ring.
    steps: [f64; STEPS_SHORT],
    step_pos: usize,
    steps_seen: usize,
    /// Histograms of gated block loudness, with exact energy sums per bin so
    /// the gating stays exact.
    blocks: Vec<u32>,
    block_energy: Vec<f64>,
    short_blocks: Vec<u32>,
}

impl Loudness {
    pub fn new(rate: f64, channels: usize) -> Self {
        let (rate, channels) = clamp_setup(rate, channels);
        Loudness {
            rate,
            channels,
            filters: vec![k_weighting(rate); channels],
            step_len: (rate / 10.0).round() as usize,
            step_fill: 0,
            step_sum: 0.0,
            steps: [0.0; STEPS_SHORT],
            step_pos: 0,
            steps_seen: 0,
            blocks: vec![0; HIST_BINS],
            block_energy: vec![0.0; HIST_BINS],
            short_blocks: vec![0; HIST_BINS],
        }
    }

    pub fn process(&mut self, channels: &[&[f32]]) {
        let chans = channels.len().min(self.channels);
        let n = channels[..chans].iter().map(|c| c.len()).min().unwrap_or(0);
        // Channel by channel over runs that end at a 100 ms step boundary:
        // each filter stays in registers for the whole run.
        let mut i = 0;
        while i < n {
            let run = (self.step_len - self.step_fill).min(n - i);
            let mut sum = 0.0;
            // Two channels at a time: their filters are independent, so the
            // processor runs both chains side by side.
            let mut ch = 0;
            while ch < chans {
                let (wa, wb) = (
                    weight(ch, self.channels),
                    if ch + 1 < chans {
                        weight(ch + 1, self.channels)
                    } else {
                        0.0
                    },
                );
                let a = &channels[ch][i..i + run];
                let b = if ch + 1 < chans {
                    &channels[ch + 1][i..i + run]
                } else {
                    a
                };
                let [mut sa, mut ha] = self.filters[ch];
                let [mut sb, mut hb] = self.filters[(ch + 1).min(chans - 1)];
                let (mut acc_a, mut acc_b) = (0.0, 0.0);
                for (&x, &y) in a.iter().zip(b) {
                    let x = if x.is_finite() { x as f64 } else { 0.0 };
                    let y = if y.is_finite() { y as f64 } else { 0.0 };
                    let (p, q) = (ha.run(sa.run(x)), hb.run(sb.run(y)));
                    acc_a += p * p;
                    acc_b += q * q;
                }
                self.filters[ch] = [sa, ha];
                if ch + 1 < chans {
                    self.filters[ch + 1] = [sb, hb];
                }
                sum += wa * acc_a + wb * acc_b;
                ch += 2;
            }
            self.step_sum += sum;
            self.step_fill += run;
            if self.step_fill >= self.step_len {
                self.end_step();
            }
            i += run;
        }
        // What's left once the sound has gone would never quite end, and
        // takes a processor many times as long.
        for z in self.filters.iter_mut().flatten().flat_map(|f| &mut f.z) {
            if z.abs() < 1e-30 {
                *z = 0.0;
            }
        }
    }

    fn end_step(&mut self) {
        self.steps[self.step_pos] = self.step_sum / self.step_len as f64;
        self.step_pos = (self.step_pos + 1) % STEPS_SHORT;
        self.steps_seen += 1;
        self.step_sum = 0.0;
        self.step_fill = 0;
        // Each new step completes a 400 ms block (75% overlap).
        if self.steps_seen >= STEPS_MOMENTARY {
            let ms = self.mean_of_last(STEPS_MOMENTARY);
            Self::add(&mut self.blocks, Some(&mut self.block_energy), ms);
        }
        // Short-term blocks for the range, every 1 s once 3 s have passed.
        if self.steps_seen >= STEPS_SHORT && self.steps_seen.is_multiple_of(10) {
            let ms = self.mean_of_last(STEPS_SHORT);
            Self::add(&mut self.short_blocks, None, ms);
        }
    }

    fn add(hist: &mut [u32], energy: Option<&mut Vec<f64>>, ms: f64) {
        let l = lufs(ms);
        if l < HIST_MIN {
            return; // absolute gate
        }
        let bin = (((l - HIST_MIN) / HIST_STEP).round() as usize).min(HIST_BINS - 1);
        hist[bin] = hist[bin].saturating_add(1);
        if let Some(e) = energy {
            e[bin] += ms;
        }
    }

    fn mean_of_last(&self, count: usize) -> f64 {
        let count = count.min(self.steps_seen).min(STEPS_SHORT);
        if count == 0 {
            return 0.0;
        }
        (1..=count)
            .map(|k| self.steps[(self.step_pos + STEPS_SHORT - k) % STEPS_SHORT])
            .sum::<f64>()
            / count as f64
    }

    /// The last 400 ms, in LUFS.
    pub fn momentary(&self) -> f64 {
        if self.steps_seen < STEPS_MOMENTARY {
            return FLOOR_DB;
        }
        lufs(self.mean_of_last(STEPS_MOMENTARY))
    }

    /// The last 3 s, in LUFS.
    pub fn short_term(&self) -> f64 {
        if self.steps_seen < STEPS_SHORT {
            return FLOOR_DB;
        }
        lufs(self.mean_of_last(STEPS_SHORT))
    }

    /// Since the last reset, gated, in LUFS.
    pub fn integrated(&self) -> f64 {
        let (count, energy): (u64, f64) = self
            .blocks
            .iter()
            .zip(&self.block_energy)
            .fold((0, 0.0), |(n, e), (&c, &x)| (n + c as u64, e + x));
        if count == 0 {
            return FLOOR_DB;
        }
        let gate = lufs(energy / count as f64) - 10.0;
        let from = (((gate - HIST_MIN) / HIST_STEP).ceil().max(0.0) as usize).min(HIST_BINS);
        let (n, e) = self.blocks[from..]
            .iter()
            .zip(&self.block_energy[from..])
            .fold((0u64, 0.0), |(n, s), (&c, &x)| (n + c as u64, s + x));
        if n == 0 {
            FLOOR_DB
        } else {
            lufs(e / n as f64)
        }
    }

    /// Loudness range in LU (0 until there's enough to measure).
    pub fn range(&self) -> f64 {
        let total: u64 = self.short_blocks.iter().map(|&c| c as u64).sum();
        if total == 0 {
            return 0.0;
        }
        // Relative gate: −20 LU below the power mean of the short-term blocks.
        let mut energy = 0.0;
        for (bin, &c) in self.short_blocks.iter().enumerate() {
            let l = HIST_MIN + bin as f64 * HIST_STEP;
            energy += c as f64 * 10f64.powf((l + 0.691) / 10.0);
        }
        let gate = lufs(energy / total as f64) - 20.0;
        let from = (((gate - HIST_MIN) / HIST_STEP).ceil().max(0.0) as usize).min(HIST_BINS);
        let kept: u64 = self.short_blocks[from..].iter().map(|&c| c as u64).sum();
        if kept == 0 {
            return 0.0;
        }
        let at = |p: f64| {
            let want = ((kept as f64 - 1.0) * p).round() as u64;
            let mut seen = 0u64;
            for (i, &c) in self.short_blocks[from..].iter().enumerate() {
                seen += c as u64;
                if seen > want {
                    return HIST_MIN + (from + i) as f64 * HIST_STEP;
                }
            }
            HIST_MIN + (HIST_BINS - 1) as f64 * HIST_STEP
        };
        (at(0.95) - at(0.10)).max(0.0)
    }

    /// Back to nothing heard, in place: the audio thread does this.
    pub fn reset(&mut self) {
        self.filters.fill(k_weighting(self.rate));
        self.step_fill = 0;
        self.step_sum = 0.0;
        self.steps = [0.0; STEPS_SHORT];
        self.step_pos = 0;
        self.steps_seen = 0;
        self.blocks.fill(0);
        self.block_energy.fill(0.0);
        self.short_blocks.fill(0);
    }
}
