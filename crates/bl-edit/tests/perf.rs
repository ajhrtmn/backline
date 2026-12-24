//! M2 exit test: drawing the edit window stays under 4 ms a frame at every
//! zoom, from 64 pixels per sample out to a whole song on one screen.
//! Run in release: `cargo test --release -p bl-edit --test perf -- --ignored`.
//! `BL_PERF_SLACK` multiplies the budget on slow machines (CI).

use bl_edit::lanes::FADER;
use bl_edit::writing::Ride;
use bl_edit::{Peaks, Timeline};
use bl_model::{LanePoint, LaneTarget, NodeKind, Project, GRAINS_PER_QUARTER, MAX_LANE_POINTS};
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
                    if view.shows_samples() {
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

/// M6 piece 8: ten minutes of hands that never rest on sixteen faders, in
/// blocks of 64. The points are found as the moves come in; when the song
/// stops they're laid into the lanes and stored, as one undo step.
#[test]
#[ignore = "performance budget: run in release"]
fn ten_minutes_of_moves_on_sixteen_controls_are_written_in_50_ms() {
    const HANDS: usize = 16;
    let mut p = Project::new(Some(1)).unwrap();
    let map = p.snapshot().tempo.clone();
    let tracks: Vec<_> = (0..HANDS)
        .map(|t| {
            let n = p.add_node(None, NodeKind::AudioTrack, &format!("T{t}"));
            let n = n.unwrap();
            // Over what an earlier pass wrote.
            let was: Vec<_> = (0..2_000)
                .map(|i| LanePoint::new(i * GRAINS_PER_QUARTER / 2, -((i % 50) as f64)))
                .collect();
            p.add_lane_points(n, &LaneTarget::Fader, &was).unwrap();
            n
        })
        .collect();
    let blocks = 600 * map.rate() / 64;
    let mut rides = vec![Ride::new(FADER, false); HANDS];
    let t = Instant::now();
    for b in 0..blocks {
        let s = f64::from(b) * 64.0 / f64::from(map.rate());
        for (h, r) in rides.iter_mut().enumerate() {
            // A few sways of different speeds: up to 0.4 of the travel a
            // second.
            let w = 0.7 + h as f64 * 0.05;
            let pos = 0.55 + 0.25 * (s * w).sin() + 0.1 * (s * w * 2.7 + 1.0).sin();
            r.seen(1, f64::from(b) * 64.0, pos, &map);
        }
    }
    let each = t.elapsed().as_secs_f64() * 1e9 / f64::from(blocks) / HANDS as f64;
    let mut took = Vec::new();
    let mut most = 0;
    for _ in 0..9 {
        let t = Instant::now();
        p.together(|p| {
            for (n, r) in tracks.iter().zip(&rides) {
                let lane = p.lanes_of(*n)?;
                let have = &lane[0].points;
                for s in r.spans(have, 0.0, true, &map, MAX_LANE_POINTS) {
                    p.draw_lane(*n, &LaneTarget::Fader, (s.from, s.to), &s.points)?;
                }
            }
            Ok(())
        })
        .unwrap();
        took.push(t.elapsed().as_secs_f64() * 1e3);
        let all = p.snapshot();
        most = tracks
            .iter()
            .map(|n| all.find(*n).unwrap().lanes[0].points.len())
            .max()
            .unwrap();
        p.undo().unwrap();
    }
    took.sort_by(f64::total_cmp);
    println!(
        "{each:.0} ns a move; laid in and stored in {:.1} ms, {:.1} at worst; at most {most} points a lane",
        took[4], took[8]
    );
    assert!(took[4] <= 50.0 * slack(), "{:.1} ms", took[4]);
    assert!(most > 1_000 && most <= MAX_LANE_POINTS);
    assert!(each <= 1_000.0 * slack());
}
