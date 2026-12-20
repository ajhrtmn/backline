//! The meters against the published reference cases: EBU Tech 3341 (loudness),
//! EBU Tech 3342 (range) and ITU-R BS.1770-4 Annex 2 (true peak), with the
//! signals made here instead of read from the EBU's files.

use bl_meters::{to_db, Meter, FLOOR_DB};
use std::f64::consts::PI;

const RATE: f64 = 48_000.0;

/// A stereo sine at `db` dBFS per channel, `secs` long, phase `phase` (rad).
fn sine(hz: f64, db: f64, secs: f64, phase: f64) -> Vec<f32> {
    let a = 10f64.powf(db / 20.0);
    (0..(RATE * secs) as usize)
        .map(|i| (a * (2.0 * PI * hz * i as f64 / RATE + phase).sin()) as f32)
        .collect()
}

/// Feed in blocks of `block` samples (odd sizes on purpose).
fn feed(m: &mut Meter, l: &[f32], r: &[f32], block: usize) {
    for (a, b) in l.chunks(block).zip(r.chunks(block)) {
        m.process(&[a, b]);
    }
}

fn near(got: f64, want: f64, tol: f64, what: &str) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got:.3}, want {want} ± {tol}"
    );
}

#[test]
fn tech_3341_case_1_and_2_stereo_sine_at_minus_23_and_minus_33() {
    for (db, want) in [(-23.0, -23.0), (-33.0, -33.0)] {
        let s = sine(1000.0, db, 20.0, 0.0);
        let mut m = Meter::new(RATE, 2);
        feed(&mut m, &s, &s, 487);
        let r = m.reading();
        near(r.momentary_lufs, want, 0.1, "momentary");
        near(r.short_term_lufs, want, 0.1, "short-term");
        near(r.integrated_lufs, want, 0.1, "integrated");
    }
}

#[test]
fn tech_3341_case_3_and_4_gating_ignores_quiet_parts() {
    // Case 3: -36, -23, -36 dBFS (10 s, 60 s, 10 s): integrated -23.
    // Case 4: -72, -36, -23, -36, -72 (10, 10, 60, 10, 10 s): integrated -23.
    for parts in [
        vec![(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)],
        vec![
            (-72.0, 10.0),
            (-36.0, 10.0),
            (-23.0, 60.0),
            (-36.0, 10.0),
            (-72.0, 10.0),
        ],
    ] {
        let mut s = Vec::new();
        for (db, secs) in parts {
            s.extend(sine(1000.0, db, secs, 0.0));
        }
        let mut m = Meter::new(RATE, 2);
        feed(&mut m, &s, &s, 1024);
        near(m.reading().integrated_lufs, -23.0, 0.1, "integrated");
    }
}

#[test]
fn tech_3342_range_of_two_levels() {
    // Tech 3342 case 1: -20 then -30 dBFS (20 s each): LRA 10 LU.
    let mut s = sine(1000.0, -20.0, 20.0, 0.0);
    s.extend(sine(1000.0, -30.0, 20.0, 0.0));
    let mut m = Meter::new(RATE, 2);
    feed(&mut m, &s, &s, 960);
    near(m.reading().range_lu, 10.0, 1.0, "range");
}

#[test]
fn k_weighting_follows_the_curve() {
    // The K-curve: about +4 dB at 10 kHz relative to 1 kHz, and down a lot
    // at 20 Hz (BS.1770 figure 1).
    let lufs_at = |hz: f64| {
        let s = sine(hz, -20.0, 5.0, 0.0);
        let mut m = Meter::new(RATE, 2);
        feed(&mut m, &s, &s, 512);
        m.reading().integrated_lufs
    };
    let ref1k = lufs_at(1000.0);
    // The shelf already lifts 1 kHz by about 0.7 dB, so 10 kHz reads about
    // 3.3 dB above it (+4.0 dB absolute).
    near(lufs_at(10_000.0) - ref1k, 3.3, 0.2, "10 kHz shelf");
    assert!(lufs_at(20.0) - ref1k < -10.0, "20 Hz is cut");
}

#[test]
fn true_peak_sees_between_samples() {
    // A sine at a quarter of the rate, 45° off: every sample lands at ±0.707
    // of the real peak, so the sample peak reads -3 dB and the true peak 0.
    let s = sine(RATE / 4.0, 0.0, 1.0, PI / 4.0);
    let mut m = Meter::new(RATE, 2);
    feed(&mut m, &s, &s, 333);
    let r = m.reading();
    near(r.peak_hold_db, -3.01, 0.05, "sample peak");
    near(r.true_peak_max_db, 0.0, 0.3, "true peak");
    // BS.1770 asks for true-peak error within +0.2 / -0.5 dB across the band:
    // sweep a few tones with awkward phases.
    for hz in [997.0, 5_000.0, 10_007.0, 15_000.0, 19_000.0] {
        for phase in [0.0, 0.3, 1.1] {
            // Faded in over 10 ms: an abrupt start is a real overshoot.
            let mut s = sine(hz, -6.0, 0.5, phase);
            for (i, x) in s.iter_mut().take(480).enumerate() {
                *x *= (0.5 - 0.5 * (PI * i as f64 / 480.0).cos()) as f32;
            }
            let mut m = Meter::new(RATE, 2);
            feed(&mut m, &s, &s, 480);
            let tp = m.reading().true_peak_max_db;
            assert!(
                (-6.5..=-5.8).contains(&tp),
                "{hz} Hz phase {phase}: {tp:.2} dBTP"
            );
        }
    }
}

#[test]
fn rms_and_peak_agree_on_a_sine() {
    let s = sine(1000.0, -12.0, 2.0, 0.0);
    let mut m = Meter::new(RATE, 2);
    feed(&mut m, &s, &s, 256);
    let r = m.reading();
    near(r.rms_db, -12.0, 0.05, "rms (sine-referenced)");
    near(r.peak_db, -12.0, 0.05, "peak");
}

#[test]
fn peak_hold_holds_then_falls() {
    let mut m = Meter::new(RATE, 1);
    let loud = vec![0.5f32; 480];
    let quiet = vec![0.0f32; 480];
    m.process(&[&loud]);
    for _ in 0..100 {
        m.process(&[&quiet]); // 1 s
    }
    near(m.reading().peak_hold_db, to_db(0.5), 1e-9, "held for 1.5 s");
    for _ in 0..200 {
        m.process(&[&quiet]); // 2 more seconds: 1.5 s falling at 20 dB/s
    }
    assert!(m.reading().peak_hold_db < to_db(0.5) - 20.0);
    m.reset();
    assert_eq!(m.reading().peak_hold_db, FLOOR_DB);
}

#[test]
fn hostile_input_never_breaks_a_meter() {
    for (rate, ch) in [(f64::NAN, 0), (1.0, 99), (1e12, 2), (44_100.0, 6)] {
        let mut m = Meter::new(rate, ch);
        let junk = [
            f32::NAN,
            f32::INFINITY,
            -f32::INFINITY,
            f32::MAX,
            -0.0,
            1e-45,
        ];
        let empty: [f32; 0] = [];
        m.process(&[&junk, &junk[..3], &empty]);
        m.process(&[]);
        for _ in 0..50 {
            m.process(&[
                &junk, &junk, &junk, &junk, &junk, &junk, &junk, &junk, &junk,
            ]);
        }
        let r = m.reading();
        for v in [
            r.peak_db,
            r.peak_hold_db,
            r.rms_db,
            r.true_peak_db,
            r.true_peak_max_db,
            r.momentary_lufs,
            r.short_term_lufs,
            r.integrated_lufs,
            r.range_lu,
        ] {
            assert!(v.is_finite(), "{r:?}");
        }
    }
}

#[test]
fn silence_reads_the_floor() {
    let mut m = Meter::new(RATE, 2);
    let z = vec![0.0f32; 48_000 * 4];
    feed(&mut m, &z, &z, 1000);
    let r = m.reading();
    assert_eq!(r.integrated_lufs, FLOOR_DB);
    assert_eq!(r.momentary_lufs, FLOOR_DB);
    assert_eq!(r.peak_db, FLOOR_DB);
    assert_eq!(r.range_lu, 0.0);
}

#[test]
fn other_rates_read_the_same() {
    for rate in [44_100.0, 96_000.0, 192_000.0] {
        let a = 10f64.powf(-23.0 / 20.0);
        let s: Vec<f32> = (0..(rate * 10.0) as usize)
            .map(|i| (a * (2.0 * PI * 1000.0 * i as f64 / rate).sin()) as f32)
            .collect();
        let mut m = Meter::new(rate, 2);
        for c in s.chunks(1000) {
            m.process(&[c, c]);
        }
        near(
            m.reading().integrated_lufs,
            -23.0,
            0.1,
            &format!("{rate} Hz"),
        );
    }
}
