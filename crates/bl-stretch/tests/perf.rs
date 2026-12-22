//! The good stretcher's budget (ADR-0012), in release builds: at least five
//! times real time on one core, however it's asked. `BL_PERF_SLACK` does not
//! loosen it: the slowest machine is the one that counts. Run alone.

use bl_dsp::stretcher::stretch_all;
use bl_dsp::time_map::TimeMap;
use bl_stretch::RubberBand;
use std::time::Instant;

const RATE: u32 = 48_000;

/// Chords, noise and drum hits: something in every band.
fn busy(seconds: usize) -> Vec<Vec<f32>> {
    let mut seed = 1u32;
    (0..2)
        .map(|c| {
            (0..seconds * RATE as usize)
                .map(|i| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let noise = seed as f32 / u32::MAX as f32 - 0.5;
                    let t = i as f32 / RATE as f32;
                    let hit = (-(t % 0.25) * 30.0).exp();
                    let chord: f32 = [110.0, 277.2, 659.3, 1_318.5 + c as f32]
                        .iter()
                        .map(|hz| (t * hz * std::f32::consts::TAU).sin())
                        .sum();
                    0.1 * chord + 0.5 * hit * noise + 0.02 * noise
                })
                .collect()
        })
        .collect()
}

#[test]
#[ignore = "performance budget: run in release"]
fn it_is_at_least_five_times_as_fast_as_real_time() {
    let x = busy(8);
    let n = x[0].len() as u64;
    let ramp = (0..=100u64)
        .map(|k| (k * n / 100, k * n / 125 + k * k * n / 50_000))
        .collect();
    let mut slow = Vec::new();
    for (name, map) in [
        ("0.80x", TimeMap::even(n, n * 5 / 4)),
        ("1.25x", TimeMap::even(n, n * 4 / 5)),
        ("2.00x", TimeMap::even(n, n / 2)),
        ("ramp", TimeMap::new(ramp)),
    ] {
        let map = map.unwrap();
        let best = (0..3)
            .map(|_| {
                let t = Instant::now();
                stretch_all(&RubberBand, &x, RATE, &map, 0).unwrap();
                t.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min);
        let times = map.frames_out() as f64 / f64::from(RATE) / best;
        println!("{name}: {times:.1} times real time");
        if times < 5.0 {
            slow.push(name);
        }
    }
    assert!(slow.is_empty(), "under five times real time at {slow:?}");
}
