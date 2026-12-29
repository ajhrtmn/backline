//! The guard for the ears lets music be (alpha piece 2's exit test): random
//! songs far louder than a device can play, and a mastered one, come out of
//! it sample for sample.

mod common;

use bl_dsp::guard::{Guard, DEVICE_CEILING, STRIP_CEILING};
use common::*;

const RATE: f64 = 48_000.0;
/// A second and a half of each.
const FRAMES: usize = 72_000;

/// As loud as `top` at its loudest.
fn made_loud(x: &mut [Vec<f32>; 2], top: f32) {
    let gain = top / peak(x);
    x.iter_mut()
        .flatten()
        .for_each(|v| *v = (*v * gain).clamp(-top, top));
}

/// Through a guard in blocks of any size: the same, and never shut.
fn comes_through(x: &[Vec<f32>; 2], ceiling: f32, a: &mut Any, what: &str) {
    let mut out = x.clone();
    let mut guard = Guard::new(RATE, ceiling);
    let mut at = 0;
    while at < FRAMES {
        let n = (1 + a.up_to(1_500)).min(FRAMES - at);
        let [l, r] = &mut out;
        let shut = guard.process(&mut [&mut l[at..at + n], &mut r[at..at + n]]);
        assert!(!shut && !guard.is_shut(), "{what}: shut at {at}");
        at += n;
    }
    let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits());
    assert!(same(&out[0], &x[0]) && same(&out[1], &x[1]), "{what}");
}

/// A third of the 300 songs, so that they're played side by side.
fn songs(from: u64) {
    let mut silent = 0;
    for seed in from..from + 100 {
        let mut a = Any(seed * 0x9E37_79B9 + 1);
        let (p, _) = some_song(&mut a, 14);
        let mut x = Fed::of(&p).play(FRAMES, &[512]);
        if peak(&x) == 0.0 {
            silent += 1;
            continue;
        }
        // As the mix is, or twelve dB over what a device can play.
        let top = [1.0, 2.0, 4.0][a.up_to(3)];
        made_loud(&mut x, top);
        comes_through(&x, DEVICE_CEILING, &mut a, &format!("song {seed} at {top}"));
        comes_through(&x, STRIP_CEILING, &mut a, &format!("song {seed} at {top}"));
    }
    assert!(silent < 20, "{silent} of these songs make no sound");
}

#[test]
fn a_hundred_random_songs_are_the_same_with_the_guard() {
    songs(1);
}

#[test]
fn another_hundred_are_the_same_with_the_guard() {
    songs(101);
}

#[test]
fn a_third_hundred_are_the_same_with_the_guard() {
    songs(201);
}

#[test]
fn a_mastered_song_at_full_level_is_the_same_with_the_guard() {
    let mut a = Any(7);
    let p = song(BAND);
    let mut x = Fed::of(&p).play(FRAMES, &[512]);
    // Flattened as hard as it goes: 24 dB into a clipper, at full scale.
    let gain = 16.0 / peak(&x);
    x.iter_mut()
        .flatten()
        .for_each(|v| *v = (*v * gain).clamp(-1.0, 1.0));
    let full = x[0].iter().filter(|v| v.abs() == 1.0).count();
    assert!(full > FRAMES / 4, "{full} samples at full scale");
    comes_through(&x, DEVICE_CEILING, &mut a, "mastered");
}
