//! Listening to loops played by Backline's own instruments, whose tempo and
//! key are known because the test wrote them.

use bl_dsp::{make_instrument, NoteEvent};
use bl_loops::analyse;

const RATE: u32 = 44_100;

/// Render notes (beat, pitch, beats long) on a stock instrument, cut to
/// exactly `beats`.
fn play(kind: &str, notes: &[(f64, u8, f64)], beats: u32, bpm: f64) -> Vec<f32> {
    let beat = 60.0 / bpm * f64::from(RATE);
    let len = (f64::from(beats) * beat).round() as usize;
    let mut events: Vec<(usize, u8, u8)> = Vec::new();
    for (at, pitch, long) in notes {
        let on = (at * beat) as usize;
        events.push((on, *pitch, 100));
        events.push((on + (long * beat) as usize, *pitch, 0));
    }
    events.sort_by_key(|e| (e.0, e.2));
    render(kind, &events, len)
}
include!("common/render.rs");

/// Eight-to-the-bar drums: kick, snare, hats.
fn drums(bpm: f64, bars: u32) -> Vec<f32> {
    let mut n = Vec::new();
    for bar in 0..bars {
        let b = f64::from(bar * 4);
        for k in [0.0, 2.0, 2.5] {
            n.push((b + k, 36, 0.25));
        }
        for s in [1.0, 3.0] {
            n.push((b + s, 38, 0.25));
        }
        for h in 0..8 {
            n.push((b + f64::from(h) * 0.5, 42, 0.2));
        }
    }
    play("drums", &n, bars * 4, bpm)
}

#[test]
fn finds_the_tempo_of_drum_loops() {
    let (mut exact, mut all) = (0, 0);
    for bpm in [82.0, 95.0, 110.0, 120.0, 128.0, 140.0] {
        for bars in [1, 2, 4] {
            let f = analyse::facts(&drums(bpm, bars), RATE);
            let got = f.tempo.unwrap_or(0.0);
            // Half or double time is the same loop to the fitting rule.
            let near = [0.5, 1.0, 2.0].iter().any(|x| (got - bpm * x).abs() < 0.1);
            assert!(near, "{bars} bars at {bpm}: heard {got}");
            let beats = f64::from(f.beats.unwrap());
            assert!((beats * 60.0 / got - f64::from(bars * 4) * 60.0 / bpm).abs() < 1e-3);
            exact += u32::from((got - bpm).abs() < 0.1);
            all += 1;
        }
    }
    assert!(
        exact * 10 >= all * 8,
        "{exact} of {all} at the written tempo"
    );
}

#[test]
fn finds_the_key_of_melodic_loops() {
    // i-VI-III-VII in minor, I-V-vi-IV in major: ordinary songs.
    let minor = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]];
    let major = [[0, 4, 7], [7, 11, 14], [9, 12, 16], [5, 9, 12]];
    let mut right = 0;
    for tonic in 0..12u8 {
        for (chords, is_minor) in [(&minor, true), (&major, false)] {
            let mut n = Vec::new();
            for (i, c) in chords.iter().enumerate() {
                for p in c {
                    n.push((i as f64 * 2.0, 48 + tonic + p, 1.9));
                }
                n.push((i as f64 * 2.0, 36 + tonic + c[0] % 12, 1.9));
            }
            let f = analyse::facts(&play("keys", &n, 8, 100.0), RATE);
            let k = f.key.expect("chords have a key");
            // The relative key is the same notes: right for transposing.
            let same = k.tonic == tonic && k.minor == Some(is_minor);
            let relative = k.minor == Some(!is_minor)
                && k.tonic == (tonic + if is_minor { 3 } else { 9 }) % 12;
            right += u32::from(same || relative);
        }
    }
    assert!(right >= 22, "{right} of 24 keys heard right");
}

#[test]
fn drums_have_no_key_and_a_hit_is_a_one_shot() {
    let hit = play("drums", &[(0.0, 38, 0.2)], 1, 120.0);
    let f = analyse::facts(&hit, RATE);
    assert_eq!((f.one_shot, f.tempo), (Some(true), None));
    let long = play("keys", &[(0.0, 60, 3.5)], 4, 90.0);
    assert_eq!(
        analyse::facts(&long, RATE).one_shot,
        Some(true),
        "one held note"
    );
}

#[test]
fn silence_noise_and_damage_are_calm() {
    assert_eq!(analyse::facts(&[], RATE), Default::default());
    assert_eq!(
        analyse::facts(&vec![0.0; 100_000], RATE),
        Default::default()
    );
    analyse::facts(&vec![f32::NAN; 100_000], RATE);
    analyse::facts(&vec![f32::INFINITY; 100_000], RATE);
    for rate in [0, 1, 4_000, 8_000, 192_000, 768_000, u32::MAX] {
        analyse::facts(&drums(120.0, 1), rate);
    }
    // White noise from a fixed seed: no key, whatever else.
    let mut s = 1u64;
    let noise: Vec<f32> = (0..RATE as usize * 4)
        .map(|_| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 40) as f32 / 8_388_608.0 - 1.0
        })
        .collect();
    assert_eq!(analyse::facts(&noise, RATE).key, None);
}
