//! Tone and noise generators (plan §2k). As an insert they replace the
//! track's sound. Level changes glide over 20 ms, and switching on fades
//! in, so nothing clicks or jumps out louder than it says.

use crate::{clamp_rate, clamped, coef, db_to_gain, Processor};

const GLIDE_MS: f32 = 20.0;

/// A sine at a fixed frequency, or a log sweep 20 Hz → 20 kHz that loops.
pub struct Tone {
    rate: f32,
    on: bool,
    target: f32,
    gain: f32,
    glide: f32,
    freq: f64,
    sweep: bool,
    sweep_s: f64,
    phase: f64,
    /// Seconds into the current sweep.
    t: f64,
}

impl Tone {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        Tone {
            rate,
            on: true,
            target: db_to_gain(crate::GENERATOR_START_DBFS),
            gain: 0.0,
            glide: coef(GLIDE_MS, rate),
            freq: 1_000.0,
            sweep: false,
            sweep_s: 10.0,
            phase: 0.0,
            t: 0.0,
        }
    }
}

impl Processor for Tone {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "tone");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.on = v >= 0.5,
            1 => self.target = db_to_gain(v),
            2 => self.freq = v as f64,
            3 => self.sweep = v >= 0.5,
            4 => self.sweep_s = v as f64,
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let rate = self.rate as f64;
        let target = if self.on { self.target } else { 0.0 };
        // Log sweep: f(t) = 20 · 1000^(t/T).
        let (lo, span) = (20.0f64, (20_000.0f64 / 20.0).ln());
        for i in 0..n {
            self.gain = target + (self.gain - target) * self.glide;
            let f = if self.sweep {
                self.t += 1.0 / rate;
                if self.t >= self.sweep_s {
                    self.t = 0.0;
                }
                lo * (span * self.t / self.sweep_s).exp()
            } else {
                self.freq
            };
            self.phase += f.min(rate * 0.45) / rate;
            self.phase -= self.phase.floor();
            let x = (self.phase * std::f64::consts::TAU).sin() as f32 * self.gain;
            for c in channels.iter_mut() {
                c[i] = x;
            }
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.t = 0.0;
        self.gain = 0.0;
    }
}

/// White or pink noise (pink: Paul Kellet's refined filter, levelled so
/// both colours read about the same RMS at the same setting).
pub struct Noise {
    on: bool,
    target: f32,
    gain: f32,
    glide: f32,
    pink: bool,
    seed: u32,
    b: [f32; 7],
}

impl Noise {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        Noise {
            on: true,
            target: db_to_gain(crate::GENERATOR_START_DBFS),
            gain: 0.0,
            glide: coef(GLIDE_MS, rate),
            pink: true,
            seed: 0x9E37_79B9,
            b: [0.0; 7],
        }
    }

    /// Uniform in [-1, 1) (xorshift32).
    fn white(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

impl Processor for Noise {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "noise");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.on = v >= 0.5,
            1 => self.target = db_to_gain(v),
            2 => self.pink = v >= 0.5,
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let target = if self.on { self.target } else { 0.0 };
        for i in 0..n {
            self.gain = target + (self.gain - target) * self.glide;
            let w = self.white();
            // A uniform [-1, 1) signal has RMS 1/√3; scale so the level is
            // the RMS (white), and pink sits within about 1 dB of it.
            let x = if self.pink {
                let b = &mut self.b;
                b[0] = 0.99886 * b[0] + w * 0.055_517_9;
                b[1] = 0.99332 * b[1] + w * 0.075_075_9;
                b[2] = 0.96900 * b[2] + w * 0.153_852;
                b[3] = 0.86650 * b[3] + w * 0.310_485_6;
                b[4] = 0.55000 * b[4] + w * 0.532_952_2;
                b[5] = -0.7616 * b[5] - w * 0.016_898;
                let y = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
                b[6] = w * 0.115926;
                y * 0.57
            } else {
                w * 3f32.sqrt()
            };
            let x = x * self.gain;
            // Decorrelated stereo would be wrong for calibration: same on both sides.
            for c in channels.iter_mut() {
                c[i] = x;
            }
        }
    }

    fn reset(&mut self) {
        self.b = [0.0; 7];
        self.gain = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms_db(x: &[f32]) -> f32 {
        let s: f64 = x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / x.len() as f64;
        10.0 * (s.log10() as f32)
    }

    #[test]
    fn a_tone_is_the_level_and_pitch_it_says() {
        let mut t = Tone::new(48_000.0);
        t.set(1, -12.0);
        t.set(2, 440.0);
        let mut x = vec![0.0f32; 48_000];
        t.process(&mut [&mut x]);
        let tail = &x[4_800..];
        let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((20.0 * peak.log10() + 12.0).abs() < 0.05, "peak {peak}");
        // Rising zero crossings in the last 0.9 s: 440 Hz → 396.
        let ups = tail
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        assert!((395..=397).contains(&ups), "{ups} crossings");
    }

    #[test]
    fn generators_fade_in_and_off_without_a_jump() {
        for mut g in [
            Box::new(Tone::new(48_000.0)) as Box<dyn Processor>,
            Box::new(Noise::new(48_000.0)),
        ] {
            let mut x = vec![0.0f32; 4800];
            g.process(&mut [&mut x]);
            assert!(x[0].abs() < 0.01, "starts from silence");
            g.set(0, 0.0);
            let mut y = vec![0.0f32; 48_000];
            g.process(&mut [&mut y]);
            assert!(y[47_000..].iter().all(|v| v.abs() < 1e-4), "off is silent");
            // Fading in, the first 100 ms is no louder (RMS) than the start level.
            assert!(
                rms_db(&x) <= crate::GENERATOR_START_DBFS + 0.5,
                "never louder than it starts: {}",
                rms_db(&x)
            );
        }
    }

    #[test]
    fn noise_colours_read_the_level_set() {
        for colour in [0.0, 1.0] {
            let mut n = Noise::new(48_000.0);
            n.set(1, -20.0);
            n.set(2, colour);
            let mut x = vec![0.0f32; 480_000];
            n.process(&mut [&mut x]);
            let db = rms_db(&x[48_000..]);
            assert!((db + 20.0).abs() < 1.5, "colour {colour}: {db} dB RMS");
        }
    }

    #[test]
    fn a_sweep_covers_the_band_and_loops() {
        let mut t = Tone::new(48_000.0);
        t.set(3, 1.0);
        t.set(4, 1.0);
        let mut x = vec![0.0f32; 96_000];
        t.process(&mut [&mut x]);
        let first = x[..2_400]
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        let late = x[45_000..47_400]
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        assert!(first < 5 && late > 500, "low to high: {first} then {late}");
    }
}
