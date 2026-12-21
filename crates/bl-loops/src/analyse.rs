//! Loop facts by listening, for files that say nothing: tempo, key, and
//! whether it's a single hit. Signal processing, no learned models.
//!
//! Tempo leans on what makes a loop a loop: it was cut to a whole number of
//! beats, so only tempos that divide its length evenly are in the running,
//! and the onsets pick between them. Key matches the loop's pitch classes
//! against the major and minor profiles (Krumhansl and Kessler's).

use crate::{Facts, LoopKey, Source};
use rustfft::{num_complex::Complex, FftPlanner};

/// Longest stretch listened to.
const MAX_SECONDS: f64 = 60.0;
/// Shorter than this is a hit, not a loop.
const SHORTEST_LOOP: f64 = 0.9;

/// Listen to one channel of `samples` at `rate`.
pub fn facts(samples: &[f32], rate: u32) -> Facts {
    let mut f = Facts::default();
    if !(4_000..=768_000).contains(&rate) || samples.is_empty() {
        return f;
    }
    let whole = samples.len() as f64 / f64::from(rate);
    let n = samples.len().min((MAX_SECONDS * f64::from(rate)) as usize);
    let x: Vec<f32> = samples[..n]
        .iter()
        .map(|v| {
            if v.is_finite() {
                v.clamp(-8.0, 8.0)
            } else {
                0.0
            }
        })
        .collect();
    let peak = x.iter().fold(0f32, |a, v| a.max(v.abs()));
    if peak < 1e-4 {
        return f; // silence says nothing
    }
    if whole < SHORTEST_LOOP {
        f.one_shot = Some(true);
    } else {
        let onsets = Onsets::of(&x, rate);
        if onsets.count() <= 1 {
            f.one_shot = Some(true);
        } else if let Some((tempo, beats)) = tempo(&onsets, whole) {
            f.tempo = Some(tempo);
            f.tempo_from = Some(Source::Analysis);
            f.beats = beats;
            f.one_shot = Some(false);
        }
    }
    if let Some(k) = key(&x, rate) {
        f.key = Some(k);
        f.key_from = Some(Source::Analysis);
    }
    f
}

/// How strongly something new starts, over time.
struct Onsets {
    strength: Vec<f32>,
    /// Frames of `strength` per second.
    per_second: f64,
}

impl Onsets {
    fn of(x: &[f32], rate: u32) -> Onsets {
        // About 6 ms a step at any rate.
        let hop = ((f64::from(rate) * 0.006) as usize).max(16);
        let size = (hop * 4).next_power_of_two();
        let mut mags = Spectra::new(size);
        let mut last = vec![0f32; size / 2];
        let mut strength = Vec::with_capacity(x.len() / hop + 1);
        // The first frame ends on the first sample, so a hit right at the
        // start (most loops have one) is an onset too.
        let mut at = hop as isize - size as isize;
        while at < x.len() as isize {
            let m = mags.at(x, at);
            let mut rise = 0f32;
            for (now, was) in m.iter().zip(last.iter_mut()) {
                let level = (1.0 + 100.0 * now).ln();
                rise += (level - *was).max(0.0);
                *was = level;
            }
            strength.push(rise);
            at += hop as isize;
        }
        // Against its own surroundings, so a loud passage isn't all onset.
        let around = 16usize;
        let mut sums = vec![0f64; strength.len() + 1];
        for (i, s) in strength.iter().enumerate() {
            sums[i + 1] = sums[i] + f64::from(*s);
        }
        let flat: Vec<f32> = (0..strength.len())
            .map(|i| {
                let (a, b) = (
                    i.saturating_sub(around),
                    (i + around + 1).min(strength.len()),
                );
                let mean = ((sums[b] - sums[a]) / (b - a) as f64) as f32;
                (strength[i] - mean).max(0.0)
            })
            .collect();
        Onsets {
            strength: flat,
            per_second: f64::from(rate) / hop as f64,
        }
    }

    /// How many separate onsets stand out.
    fn count(&self) -> usize {
        let top = self.strength.iter().fold(0f32, |a, v| a.max(*v));
        if top <= 0.0 {
            return 0;
        }
        let gap = (self.per_second * 0.05) as usize;
        let (mut n, mut free) = (0, 0usize);
        for (i, s) in self.strength.iter().enumerate() {
            if *s > top * 0.25 && i >= free {
                n += 1;
                free = i + gap.max(1);
            }
        }
        n
    }

    /// How alike the onsets are to themselves `seconds` later, 0 to 1.
    /// Takes the best of the neighbouring steps, since beats rarely fall on
    /// whole steps.
    fn repeat(&self, seconds: f64) -> f64 {
        let lag = seconds * self.per_second;
        let s = &self.strength;
        let own: f64 = s.iter().map(|v| f64::from(*v).powi(2)).sum();
        if own <= 0.0 {
            return 0.0;
        }
        let one = |l: usize| -> f64 {
            if l == 0 || l >= s.len() {
                return 0.0;
            }
            let hit: f64 = s[l..]
                .iter()
                .zip(s)
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
                .sum();
            // Fewer pairs overlap at a longer lag: make up for it.
            hit / own * s.len() as f64 / (s.len() - l) as f64
        };
        let l = lag.round().max(1.0) as usize;
        [l.saturating_sub(1), l, l + 1]
            .into_iter()
            .map(one)
            .fold(0.0, f64::max)
            .min(1.0)
    }
}

/// The tempo, and the beats when the length is a whole number of them.
fn tempo(o: &Onsets, seconds: f64) -> Option<(f64, Option<u32>)> {
    // Most music sits near 115 BPM; a gentle lean, an octave wide.
    let lean = |bpm: f64| (-0.5 * ((bpm / 115.0).log2() / 0.6).powi(2)).exp();
    let score = |bpm: f64| {
        let beat = 60.0 / bpm;
        lean(bpm)
            * (o.repeat(beat)
                + 0.7 * o.repeat(beat * 2.0)
                + 0.5 * o.repeat(beat * 4.0)
                + 0.3 * o.repeat(beat / 2.0))
    };
    let mut best: Option<(f64, f64, u32)> = None;
    for beats in 1..=512u32 {
        let bpm = f64::from(beats) * 60.0 / seconds;
        if !(60.0..=200.0).contains(&bpm) {
            continue;
        }
        // Loops come in bars: 4, 8, 16 and 32 beats far more than 5 or 7.
        let shape = match beats {
            b if b.is_power_of_two() && b >= 4 => 1.0,
            b if b % 4 == 0 => 0.8,
            b if b % 3 == 0 => 0.6,
            b if b % 2 == 0 => 0.55,
            _ => 0.35,
        };
        let s = shape * score(bpm);
        if best.is_none_or(|b| s > b.0) {
            best = Some((s, bpm, beats));
        }
    }
    let (s, bpm, beats) = best?;
    // Nothing repeats: not a loop anyone could follow.
    (s > 0.35).then_some((bpm, Some(beats)))
}

/// Magnitudes of short windowed stretches.
struct Spectra {
    size: usize,
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex<f32>>,
    mags: Vec<f32>,
}

impl Spectra {
    fn new(size: usize) -> Spectra {
        let window = (0..size)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
            .collect();
        Spectra {
            size,
            fft: FftPlanner::new().plan_fft_forward(size),
            window,
            buf: vec![Complex::default(); size],
            mags: vec![0.0; size / 2],
        }
    }

    /// The stretch starting at `at`; outside the sound is silence.
    fn at(&mut self, x: &[f32], at: isize) -> &[f32] {
        for (i, b) in self.buf.iter_mut().enumerate() {
            let v = usize::try_from(at + i as isize)
                .ok()
                .and_then(|k| x.get(k))
                .copied()
                .unwrap_or(0.0);
            *b = Complex::new(v * self.window[i], 0.0);
        }
        self.fft.process(&mut self.buf);
        let scale = 4.0 / self.size as f32;
        for (m, b) in self.mags.iter_mut().zip(&self.buf) {
            *m = b.norm() * scale;
        }
        &self.mags
    }
}

const MAJOR: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

/// The key, when the sound is tonal enough to have one.
fn key(x: &[f32], rate: u32) -> Option<LoopKey> {
    // Fine enough to tell semitones apart from about 80 Hz up.
    let size = ((f64::from(rate) * 0.18) as usize).next_power_of_two();
    if x.len() < size / 4 {
        return None;
    }
    let mut spectra = Spectra::new(size);
    let bin = f64::from(rate) / size as f64;
    let (lo, hi) = (
        (65.0 / bin) as usize,
        ((2_100.0 / bin) as usize).min(size / 2 - 2),
    );
    let mut chroma = [0f64; 12];
    let (mut tonal, mut all) = (0f64, 0f64);
    let mut at = 0usize;
    while at < x.len() {
        let m = spectra.at(x, at as isize);
        for k in lo.max(2)..hi {
            let (a, b, c) = (f64::from(m[k - 1]), f64::from(m[k]), f64::from(m[k + 1]));
            all += b * b;
            if b <= a || b < c || b < 1e-5 {
                continue;
            }
            // A steady tone is a narrow peak; noise and hits are broad.
            let floor = f64::from(m[k - 2].max(m[(k + 2).min(m.len() - 1)]));
            if floor > b * 0.5 {
                continue;
            }
            tonal += a * a + b * b + c * c;
            // Between bins, by the parabola through the three.
            let d = 0.5 * (a - c) / (a - 2.0 * b + c).min(-1e-12);
            let hz = (k as f64 + d.clamp(-0.5, 0.5)) * bin;
            let pitch = 69.0 + 12.0 * (hz / 440.0).log2();
            let class = pitch.round();
            if (pitch - class).abs() < 0.35 {
                chroma[(class as i64).rem_euclid(12) as usize] += b.sqrt();
            }
        }
        at += size / 2;
    }
    if all <= 0.0 || tonal / all < 0.35 {
        return None;
    }
    let mut best = (f64::MIN, LoopKey::new(0, None));
    for tonic in 0..12u8 {
        for (profile, minor) in [(&MAJOR, false), (&MINOR, true)] {
            let r = alike(&chroma, profile, usize::from(tonic));
            if r > best.0 {
                best = (r, LoopKey::new(tonic, Some(minor)));
            }
        }
    }
    (best.0 > 0.6).then_some(best.1)
}

/// Correlation of the pitch classes with a key's profile, -1 to 1.
fn alike(chroma: &[f64; 12], profile: &[f64; 12], tonic: usize) -> f64 {
    let (mc, mp) = (
        chroma.iter().sum::<f64>() / 12.0,
        profile.iter().sum::<f64>() / 12.0,
    );
    let (mut top, mut cc, mut pp) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let c = chroma[(tonic + i) % 12] - mc;
        let p = profile[i] - mp;
        top += c * p;
        cc += c * c;
        pp += p * p;
    }
    if cc <= 0.0 {
        return -1.0;
    }
    top / (cc * pp).sqrt()
}
