//! What the good stretcher promises (ADR-0012): the exact length, the same
//! pitch, and hits on the beat, at one speed and along a ramp.

use bl_dsp::stretcher::stretch_all;
use bl_dsp::time_map::TimeMap;
use bl_stretch::RubberBand;

const RATE: u32 = 48_000;

fn sine(hz: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * f64::from(RATE)) as usize)
        .map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32)
        .collect()
}

/// Pitch by counting upward zero crossings away from the ends.
fn pitch(x: &[f32]) -> f64 {
    let mid = &x[x.len() / 8..x.len() * 7 / 8];
    let mut at = Vec::new();
    for (i, w) in mid.windows(2).enumerate() {
        if w[0] <= 0.0 && w[1] > 0.0 {
            at.push(i as f64 + f64::from(-w[0] / (w[1] - w[0])));
        }
    }
    f64::from(RATE) * (at.len() - 1) as f64 / (at[at.len() - 1] - at[0])
}

/// A metronome's click: a short burst that starts at once.
fn clicks(at: impl Iterator<Item = usize>, frames: usize) -> Vec<f32> {
    let mut v = vec![0f32; frames];
    for a in at {
        for i in 0..1_200.min(frames - a) {
            let t = i as f32 / 48_000.0;
            v[a + i] = (-t / 0.004).exp() * (t * 1_500.0 * std::f32::consts::TAU).cos() * 0.8;
        }
    }
    v
}

/// The start of the click near `want`: the first moment over a third of its
/// peak.
fn onset(y: &[f32], want: f64) -> f64 {
    let from = (want - 2_400.0).max(0.0) as usize;
    let near = &y[from..(want as usize + 2_400).min(y.len())];
    let peak = near.iter().fold(0f32, |a, v| a.max(v.abs()));
    assert!(peak > 0.2, "no click near {want}");
    (from + near.iter().position(|v| v.abs() > peak / 3.0).unwrap()) as f64
}

fn cents(x: &[f32], hz: f64) -> f64 {
    1200.0 * (pitch(x) / hz).log2()
}

#[test]
fn a_click_recorded_at_60_lands_on_the_grid_at_130() {
    let n = 32 * RATE as usize;
    let x = clicks((0..32).map(|k| k * RATE as usize), n);
    let map = TimeMap::even(n as u64, (n as f64 * 60.0 / 130.0).round() as u64).unwrap();
    let y = &stretch_all(&RubberBand, &[x], RATE, &map, 0).unwrap()[0];
    assert_eq!(y.len() as u64, map.frames_out());
    let level = |at: usize| y[at..at + 480].iter().fold(0f32, |a, v| a.max(v.abs()));
    assert!(
        level(0) > 0.75,
        "the hit on the first frame is {}",
        level(0)
    );
    for k in 0..32 {
        let want = k as f64 * f64::from(RATE) * 60.0 / 130.0;
        let ms = (onset(y, want) - want) / 48.0;
        assert!(ms.abs() < 1.0, "click {k}: {ms:.2} ms off");
    }
}

/// From 60 to 120 BPM over 32 beats, in the tempo map's own steps.
fn ramp() -> (TimeMap, Vec<f64>) {
    let (mut points, mut beats) = (vec![(0, 0)], vec![0.0]);
    let mut out = 0.0;
    for k in 0..32 * 16 {
        let bpm = 60.0 + 60.0 * (k as f64 + 0.5) / (32.0 * 16.0);
        out += 60.0 / bpm * f64::from(RATE) / 16.0;
        points.push(((k + 1) * 3_000, f64::round(out) as u64));
        if (k + 1) % 16 == 0 {
            beats.push(out);
        }
    }
    (TimeMap::new(points).unwrap(), beats)
}

#[test]
fn it_lands_on_the_grid_all_along_a_ramp() {
    let (map, beats) = ramp();
    let n = map.frames_in() as usize;
    let x = clicks((0..32).map(|k| k * RATE as usize), n);
    let y = &stretch_all(&RubberBand, &[x], RATE, &map, 0).unwrap()[0];
    assert_eq!(y.len() as u64, map.frames_out());
    for (k, want) in beats.iter().enumerate().take(32) {
        let ms = (onset(y, *want) - want) / 48.0;
        assert!(ms.abs() < 1.0, "click {k}: {ms:.2} ms off");
    }
}

#[test]
fn the_pitch_stays_or_moves_by_what_was_asked() {
    for speed in [0.5, 0.8, 1.25, 130.0 / 60.0] {
        let x = sine(440.0, 6.0);
        let n = x.len() as u64;
        let map = TimeMap::even(n, (n as f64 / speed).round() as u64).unwrap();
        let y = &stretch_all(&RubberBand, &[x], RATE, &map, 0).unwrap()[0];
        let off = cents(y, 440.0);
        assert!(off.abs() < 3.0, "{off:.2} cents at {speed}");
    }
    let (map, _) = ramp();
    let y = &stretch_all(&RubberBand, &[sine(440.0, 32.0)], RATE, &map, 0).unwrap()[0];
    let off = cents(y, 440.0);
    assert!(off.abs() < 3.0, "{off:.2} cents on the ramp");
    for st in [-12, -3, 1, 7] {
        let x = sine(330.0, 4.0);
        let n = x.len() as u64;
        let map = TimeMap::even(n, n).unwrap();
        let y = &stretch_all(&RubberBand, &[x], RATE, &map, st).unwrap()[0];
        assert_eq!(y.len() as u64, n);
        let off = cents(y, 330.0 * 2f64.powf(f64::from(st) / 12.0));
        assert!(off.abs() < 3.0, "{off:.2} cents at {st} semitones");
    }
}

#[test]
fn left_and_right_stay_together() {
    let l = sine(200.0, 3.0);
    let r: Vec<f32> = l.iter().map(|v| v * 0.25).collect();
    let n = l.len() as u64;
    let map = TimeMap::even(n, n * 4 / 5).unwrap();
    let y = stretch_all(&RubberBand, &[l, r], RATE, &map, 0).unwrap();
    // It works on the middle and the sides, which don't end quite together
    // where the sound is cut off: the last 40 ms are a little looser.
    let end = y[0].len() - 1_920;
    for (i, (a, b)) in y[0].iter().zip(&y[1]).enumerate() {
        let apart = (a * 0.25 - b).abs();
        assert!(apart < if i < end { 2e-4 } else { 5e-3 }, "{apart} at {i}");
    }
}

#[test]
fn a_ramp_and_a_transpose_together_still_land_on_the_grid() {
    let (map, beats) = ramp();
    let n = map.frames_in() as usize;
    let x = clicks((0..32).map(|k| k * RATE as usize), n);
    for st in [-5, 7] {
        let y = &stretch_all(&RubberBand, std::slice::from_ref(&x), RATE, &map, st).unwrap()[0];
        assert_eq!(y.len() as u64, map.frames_out());
        for (k, want) in beats.iter().enumerate().take(32).skip(1) {
            let ms = (onset(y, *want) - want) / 48.0;
            assert!(ms.abs() < 1.0, "click {k} at {st}: {ms:.2} ms off");
        }
    }
}
