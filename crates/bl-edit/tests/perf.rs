//! M2 exit test: drawing the edit window stays under 4 ms a frame at every
//! zoom, from 64 pixels per sample out to a whole song on one screen.
//! Run in release: `cargo test --release -p bl-edit --test perf -- --ignored`.
//! `BL_PERF_SLACK` multiplies the budget on slow machines (CI).

use bl_edit::{Peaks, Timeline};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

#[test]
#[ignore = "performance budget: run in release"]
fn zoom_frames_stay_under_4_ms() {
    // Ten minutes at 48 kHz of something waveform-like.
    let n = 48_000 * 600;
    let audio: Arc<[f32]> = (0..n)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            (t * 220.0 * std::f32::consts::TAU).sin() * (0.5 + 0.5 * (t * 0.7).sin())
        })
        .collect();
    let t0 = Instant::now();
    let peaks = Peaks::new(audio);
    println!(
        "peaks for 10 min: {:.1} ms",
        t0.elapsed().as_secs_f64() * 1e3
    );

    // A screen: 32 tracks, each showing the same 10-minute clip, 1,920 px wide.
    let (tracks, width) = (32, 1_920usize);
    let budget = Duration::from_secs_f64(0.004 * slack());
    let mut view = Timeline::new(0.0, n as f64 / width as f64);
    let mut out = Vec::with_capacity(width);
    let mut worst = Duration::ZERO;
    let mut frames = 0;
    // Zoom all the way in around the middle, then all the way out.
    for factor in [1.25f64, 0.8] {
        for _ in 0..120 {
            view.zoom_at(width as f64 / 2.0, factor);
            if view.origin == 0.0 && factor > 1.0 {
                view.origin = n as f64 / 2.0 - view.samples_per_px * width as f64 / 2.0;
            }
            // Best of three, so a scheduler hiccup isn't counted as the code's.
            let mut took = Duration::MAX;
            let mut drawn = 0usize;
            for _ in 0..3 {
                let t = Instant::now();
                drawn = 0;
                for _ in 0..tracks {
                    if view.samples_per_px <= 0.25 {
                        // Single samples: one point per sample on screen.
                        let first = view.sample_index_at(0.0);
                        let last = view.sample_index_at(width as f64);
                        drawn += (first..=last)
                            .map(|i| peaks.sample(i))
                            .filter(|v| v.abs() <= 4.0)
                            .count();
                    } else {
                        peaks.columns(view.origin, view.samples_per_px, width, &mut out);
                        drawn += out.iter().flatten().count();
                    }
                }
                took = took.min(t.elapsed());
            }
            assert!(
                drawn > 0,
                "something to draw at {} samples/px",
                view.samples_per_px
            );
            worst = worst.max(took);
            frames += 1;
            assert!(
                took <= budget,
                "a frame at {:.4} samples/px took {took:?} (budget {budget:?})",
                view.samples_per_px
            );
        }
    }
    println!(
        "{frames} frames, worst {:.3} ms (budget {:.1} ms)",
        worst.as_secs_f64() * 1e3,
        budget.as_secs_f64() * 1e3
    );
}
