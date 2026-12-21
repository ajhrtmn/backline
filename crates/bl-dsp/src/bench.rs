//! What one typical strip costs on this machine (plan §2q): a short, fixed
//! benchmark the budget for live playback is worked out from.

use std::time::{Duration, Instant};

/// Seconds a typical strip (utility, compressor and limiter on stereo)
/// takes for one block of `frames` at `rate`: the best of several runs,
/// stopping after `max` of wall time (at least three runs).
pub fn strip_block_seconds(frames: usize, rate: f64, max: Duration) -> f64 {
    let frames = frames.clamp(16, 8192);
    let rate = if rate.is_finite() {
        rate.clamp(crate::RATE_MIN, crate::RATE_MAX)
    } else {
        48_000.0
    };
    let mut chain: Vec<Box<dyn crate::Processor>> = ["utility", "compressor", "limiter"]
        .iter()
        .filter_map(|k| crate::make(k, rate))
        .collect();
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    let mut seed = 0x1234_5678u32;
    let start = Instant::now();
    let mut best = f64::MAX;
    let mut runs = 0;
    while runs < 3 || (start.elapsed() < max && runs < 4000) {
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *a = (seed as f32 / u32::MAX as f32 - 0.5) * 0.5;
            *b = -*a;
        }
        let t = Instant::now();
        for p in chain.iter_mut() {
            p.process(&mut [&mut l, &mut r]);
        }
        best = best.min(t.elapsed().as_secs_f64());
        runs += 1;
    }
    best.max(1e-9)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_strip_costs_something_and_the_bench_stays_short() {
        let t = std::time::Instant::now();
        let s = super::strip_block_seconds(256, 48_000.0, std::time::Duration::from_millis(5));
        assert!(s > 0.0 && s < 256.0 / 48_000.0, "{s}");
        assert!(t.elapsed().as_millis() < 500);
        // Hostile sizes and rates are clamped, not obeyed.
        for (f, r) in [(0, 0.0), (usize::MAX, f64::NAN), (1 << 30, 1e12)] {
            let s = super::strip_block_seconds(f, r, std::time::Duration::ZERO);
            assert!(s.is_finite() && s > 0.0);
        }
    }
}
