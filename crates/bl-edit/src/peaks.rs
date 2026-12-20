//! A waveform's overview: min/max pairs in a pyramid of levels (16 samples per
//! pair, then 32, 64, ...), so drawing a column costs the same at any zoom,
//! from a whole song across one screen down to single samples.

use std::sync::Arc;

/// Samples per pair at the finest level.
pub const BASE: usize = 16;

#[derive(Debug, Clone)]
pub struct Peaks {
    samples: Arc<[f32]>,
    /// `levels[k]` holds one (min, max) per `BASE << k` samples.
    levels: Vec<Vec<(f32, f32)>>,
}

fn clean(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-4.0, 4.0)
    } else {
        0.0
    }
}

impl Peaks {
    /// Build from one channel's samples. Non-finite samples count as silence.
    pub fn new(samples: Arc<[f32]>) -> Self {
        let mut levels = Vec::new();
        let first: Vec<(f32, f32)> = samples
            .chunks(BASE)
            .map(|c| {
                c.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| {
                    let v = clean(v);
                    (lo.min(v), hi.max(v))
                })
            })
            .collect();
        if !first.is_empty() {
            levels.push(first);
            while levels.last().is_some_and(|l| l.len() > 1) {
                let prev = levels.last().unwrap();
                let next: Vec<(f32, f32)> = prev
                    .chunks(2)
                    .map(|p| {
                        p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &(a, b)| {
                            (lo.min(a), hi.max(b))
                        })
                    })
                    .collect();
                levels.push(next);
            }
        }
        Peaks { samples, levels }
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// One sample (0 outside the audio), for drawing single samples.
    pub fn sample(&self, i: i64) -> f32 {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.samples.get(i))
            .map_or(0.0, |&v| clean(v))
    }

    /// Min and max over `start..end` (sample indices into the audio).
    /// Exact below `BASE` samples per pair, else to the nearest pair.
    pub fn range(&self, start: f64, end: f64) -> Option<(f32, f32)> {
        let n = self.samples.len() as f64;
        if !(start.is_finite() && end.is_finite()) {
            return None;
        }
        let (s, e) = (start.max(0.0), end.min(n));
        if e <= s {
            return None;
        }
        let span = e - s;
        if span < BASE as f64 * 2.0 {
            let (a, b) = (
                s.floor() as usize,
                (e.ceil() as usize).min(self.samples.len()),
            );
            return self.samples[a..b.max(a + 1).min(self.samples.len())]
                .iter()
                .fold(None, |acc: Option<(f32, f32)>, &v| {
                    let v = clean(v);
                    Some(acc.map_or((v, v), |(lo, hi)| (lo.min(v), hi.max(v))))
                });
        }
        // The coarsest level whose pairs are no wider than half the span:
        // at most about four pairs to read.
        let k = (((span / 2.0) / BASE as f64).log2().floor().max(0.0) as usize)
            .min(self.levels.len() - 1);
        let width = (BASE << k) as f64;
        let level = &self.levels[k];
        let (a, b) = (
            (s / width).floor() as usize,
            ((e / width).ceil() as usize).min(level.len()),
        );
        level[a.min(level.len() - 1)..b.max(a + 1).min(level.len())]
            .iter()
            .fold(None, |acc: Option<(f32, f32)>, &(lo, hi)| {
                Some(acc.map_or((lo, hi), |(l, h)| (l.min(lo), h.max(hi))))
            })
    }

    /// Fill `out` with one (min, max) per pixel column: column `i` covers
    /// `first + i*spp .. first + (i+1)*spp` (indices into the audio).
    /// Columns outside the audio are `None`.
    pub fn columns(&self, first: f64, spp: f64, width: usize, out: &mut Vec<Option<(f32, f32)>>) {
        out.clear();
        if !(spp.is_finite() && spp > 0.0 && first.is_finite()) {
            out.resize(width, None);
            return;
        }
        let span = spp.max(1.0);
        if span < BASE as f64 * 2.0 || self.levels.is_empty() {
            out.extend((0..width).map(|i| {
                let a = first + i as f64 * spp;
                self.range(a, a + span)
            }));
            return;
        }
        // Zoomed out: one level for the whole frame, read straight through.
        let k = (((span / 2.0) / BASE as f64).log2().floor().max(0.0) as usize)
            .min(self.levels.len() - 1);
        let level = &self.levels[k];
        let width_k = (BASE << k) as f64;
        let n = self.samples.len() as f64;
        out.extend((0..width).map(|i| {
            let s = (first + i as f64 * spp).max(0.0);
            let e = (first + i as f64 * spp + span).min(n);
            if e <= s {
                return None;
            }
            let a = ((s / width_k) as usize).min(level.len() - 1);
            let b = ((e / width_k).ceil() as usize).clamp(a + 1, level.len());
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            for &(l, h) in &level[a..b] {
                lo = lo.min(l);
                hi = hi.max(h);
            }
            Some((lo, hi))
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(x: &[f32], a: usize, b: usize) -> (f32, f32) {
        x[a..b]
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)))
    }

    #[test]
    fn ranges_cover_the_true_peaks() {
        let x: Vec<f32> = (0..100_003)
            .map(|i| ((i as f32) * 0.013).sin() * ((i % 977) as f32 / 977.0))
            .collect();
        let p = Peaks::new(x.clone().into());
        for &(a, b) in &[
            (0usize, 5usize),
            (10, 40),
            (1000, 1999),
            (0, 100_003),
            (65_536, 99_000),
            (99_990, 100_003),
        ] {
            let (lo, hi) = p.range(a as f64, b as f64).unwrap();
            let (tl, th) = exact(&x, a, b);
            // Whole pairs at the edges may only widen the range, never miss a peak.
            assert!(lo <= tl && hi >= th, "{a}..{b}");
            if b - a < BASE * 2 {
                assert_eq!((lo, hi), (tl, th), "exact when zoomed in");
            }
        }
        assert_eq!(p.range(200_000.0, 300_000.0), None);
        assert_eq!(p.range(f64::NAN, 3.0), None);
        // Columns agree with ranges at every zoom.
        let mut cols = Vec::new();
        for spp in [0.5, 3.0, 40.0, 333.0, 5_000.0, 60_000.0] {
            p.columns(123.0, spp, 50, &mut cols);
            for (i, c) in cols.iter().enumerate() {
                let a = 123.0 + i as f64 * spp;
                assert_eq!(*c, p.range(a, a + spp.max(1.0)), "spp {spp} column {i}");
            }
        }
    }

    #[test]
    fn damaged_audio_draws_as_silence_or_clipped() {
        let p = Peaks::new(vec![f32::NAN, f32::INFINITY, -1e30, 0.5].into());
        let (lo, hi) = p.range(0.0, 4.0).unwrap();
        assert!(lo >= -4.0 && hi <= 4.0);
        assert_eq!(p.sample(0), 0.0);
        assert_eq!(p.sample(-1), 0.0);
        assert_eq!(p.sample(99), 0.0);
        let empty = Peaks::new(Vec::<f32>::new().into());
        let mut out = Vec::new();
        empty.columns(0.0, 10.0, 8, &mut out);
        assert!(out.iter().all(Option::is_none));
    }
}
