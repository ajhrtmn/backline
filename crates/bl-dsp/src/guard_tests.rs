use super::*;
use proptest::prelude::*;

const RATE: f64 = 48_000.0;
/// 10 ms.
const SOON: usize = 480;

fn sine(n: usize, hz: f64, gain: f32) -> Vec<f32> {
    let w = std::f64::consts::TAU * hz / RATE;
    (0..n).map(|i| (i as f64 * w).sin() as f32 * gain).collect()
}

fn noise(n: usize, gain: f32) -> Vec<f32> {
    let mut x = 0x9E37_79B9u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * gain
        })
        .collect()
}

/// Both sides through a guard, in blocks of these lengths over and over, and
/// how often it shut.
fn through(l: &[f32], r: &[f32], blocks: &[usize]) -> ([Vec<f32>; 2], usize) {
    let mut g = Guard::new(RATE, DEVICE_CEILING);
    let mut out = [l.to_vec(), r.to_vec()];
    let (mut at, mut shut) = (0, 0);
    for b in blocks.iter().cycle() {
        if at >= l.len() {
            break;
        }
        let end = (at + b).min(l.len());
        let [l, r] = &mut out;
        shut += usize::from(g.process(&mut [&mut l[at..end], &mut r[at..end]]));
        at = end;
    }
    (out, shut)
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn largest(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| {
        assert!(v.is_finite());
        m.max(v.abs())
    })
}

#[test]
fn a_scream_nan_or_a_jump_of_60_db_is_gone_within_10_ms_at_any_block_size() {
    let at = 10_000;
    let music = sine(30_000, 220.0, 0.25);
    let hot = |x: &mut [f32], bad: &[f32]| x.copy_from_slice(&bad[..x.len()]);
    let screams: [(&str, Vec<f32>); 7] = [
        ("noise at +40 dB", noise(30_000, 100.0)),
        ("a tone at +30 dB", sine(30_000, 3_000.0, 31.6)),
        ("a jump of 60 dB", sine(30_000, 220.0, 250.0)),
        ("a low one", sine(30_000, 30.0, 100.0)),
        ("nan", vec![f32::NAN; 30_000]),
        ("infinity", vec![f32::NEG_INFINITY; 30_000]),
        ("the largest there is", vec![f32::MAX; 30_000]),
    ];
    for (what, bad) in &screams {
        for block in [1, 7, 16, 64, 128, 256, 1_024, 8_192] {
            // On one side only: both go, as one sound.
            let mut l = music.clone();
            hot(&mut l[at..], bad);
            let (out, shut) = through(&l, &music, &[block]);
            assert_eq!(shut, 1, "{what} in blocks of {block}");
            assert_eq!(bits(&out[0][..at]), bits(&music[..at]));
            for side in &out {
                assert!(largest(&side[at..]) <= DEVICE_CEILING, "{what}");
                assert_eq!(largest(&side[at + SOON..]), 0.0, "{what}, {block}");
            }
        }
    }
}

#[test]
fn what_is_heard_of_a_scream_is_no_louder_than_a_device_can_be_and_has_no_click() {
    let mut l = sine(20_000, 220.0, 0.8);
    l[9_000..].copy_from_slice(&noise(11_000, 500.0));
    // The first of it past the ceiling is the last there is.
    let first = (9_000..).find(|&i| l[i].abs() > DEVICE_CEILING).unwrap();
    let (out, _) = through(&l, &l, &[128]);
    let tail = &out[0][first..];
    assert!(largest(tail) <= 1.0);
    let step = tail.windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(step.fold(0.0, f32::max) <= 1.0 / 100.0);
}

#[test]
fn it_is_heard_again_once_it_is_fine_and_then_to_the_bit() {
    let music = sine(60_000, 220.0, 0.5);
    let mut l = music.clone();
    l[5_000..9_000].fill(f32::NAN);
    let (out, shut) = through(&l, &music, &[200]);
    assert_eq!(shut, 1);
    let back = 9_000 + ((WAIT_S + BACK_S) * RATE) as usize + 2;
    assert_eq!(largest(&out[1][5_200..13_700]), 0.0);
    assert_eq!(bits(&out[0][back..]), bits(&music[back..]));
    assert_eq!(bits(&out[1][back..]), bits(&music[back..]));
    // Without a click: no steeper than the tone and its way in are.
    let step = out[1][9_000..].windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(step.fold(0.0, f32::max) < 0.5 * 0.03 + 0.001);
}

#[test]
fn what_goes_wrong_again_and_again_is_heard_ever_less() {
    // Fine for 150 ms, then a burst, for twenty seconds.
    let mut l = sine(960_000, 220.0, 0.5);
    for burst in l.chunks_mut(7_200) {
        burst[..50].fill(1.0e9);
    }
    let (out, shut) = through(&l, &l, &[256]);
    assert!(shut < 10, "{shut} times");
    assert_eq!(largest(&out[0][480_000..]), 0.0);
}

#[test]
fn loud_music_never_sets_it_off() {
    // A master pressed against full scale, and a mix far over it.
    let pressed: Vec<f32> = noise(96_000, 4.0)
        .iter()
        .zip(sine(96_000, 55.0, 3.0))
        .map(|(a, b)| (a + b).clamp(-1.0, 1.0))
        .collect();
    let over: Vec<f32> = pressed.iter().map(|x| x * 7.9).collect();
    for x in [pressed, over] {
        let (out, shut) = through(&x, &x, &[64, 1, 333]);
        assert_eq!(shut, 0);
        assert!(bits(&out[0]) == bits(&x) && bits(&out[1]) == bits(&x));
    }
}

#[test]
fn nothing_at_all_and_many_channels_are_fine() {
    let mut g = Guard::new(f64::NAN, DEVICE_CEILING);
    assert!(!g.process(&mut []));
    assert!(!g.process(&mut [&mut [], &mut [f32::NAN]]));
    let mut many = vec![vec![0.5f32; 64]; CHANNELS + 9];
    many[CHANNELS + 3][10] = f32::NAN;
    let mut refs: Vec<&mut [f32]> = many.iter_mut().map(|c| &mut c[..]).collect();
    assert!(g.process(&mut refs) && g.is_shut());
    assert!(many.iter().flatten().all(|x| x.is_finite() && *x <= 0.5));
    assert_eq!(many[CHANNELS + 3][10..], [0.0; 54]);
}

proptest! {
    /// Whatever comes: numbers no louder than the ceiling go out, the same at
    /// any block size, and it's never a bit off while nothing is wrong.
    #[test]
    fn anything_at_all_comes_out_safe_and_the_same_at_any_block_size(
        bits_in in proptest::collection::vec(any::<u32>(), 1..3_000),
        wild in 0u32..100,
        a in 1usize..700,
        b in 1usize..700,
    ) {
        let x: Vec<f32> = bits_in.iter().map(|&u| {
            if u % 100 < wild { f32::from_bits(u) } else { (u % 1_000) as f32 / 1_000.0 }
        }).collect();
        let (one, _) = through(&x, &x, &[a, b]);
        let (other, _) = through(&x, &x, &[64]);
        prop_assert_eq!(bits(&one[0]), bits(&other[0]));
        prop_assert!(one.iter().flatten().all(|v| v.abs() <= DEVICE_CEILING));
        let until = x.iter().position(|v| v.is_nan() || v.abs() > DEVICE_CEILING).unwrap_or(x.len());
        prop_assert_eq!(bits(&one[0][..until]), bits(&x[..until]));
    }
}

#[test]
fn between_two_listening_levels_there_is_no_click() {
    let levels = [1.0, 0.316, 0.1, 0.0, 1.0, 0.0, 0.1];
    for block in [1, 64, 700] {
        let mut l = Listening::new(RATE, 1.0);
        let mut out = vec![1.0f32; 48_000];
        for (k, b) in out.chunks_mut(block).enumerate() {
            // Also while it's still on its way to the last one.
            if k * block % 700 < block {
                l.set(levels[k * block / 700 % levels.len()]);
            }
            l.process(&mut [b]);
        }
        let step = out.windows(2).map(|w| (w[1] - w[0]).abs());
        let most = step.fold(0.0, f32::max);
        assert!(most <= 1.0 / 900.0, "{most}");
    }
}

#[test]
fn a_listening_level_is_there_after_20_ms_and_0_db_is_the_sound_itself() {
    let x = noise(4_000, 1.0);
    let mut l = Listening::new(RATE, 0.1);
    l.set(1.0);
    let mut y = x.clone();
    l.process(&mut [&mut y]);
    assert_eq!(bits(&y[960..]), bits(&x[960..]));
    l.set(0.0);
    let mut y = x.clone();
    l.process(&mut [&mut y]);
    assert_eq!(largest(&y[960..]), 0.0);
    // It never turns up, and not a number is silence.
    for (asked, is) in [(9.0, 1.0), (-1.0, 0.0), (f32::NAN, 0.0)] {
        let mut one = [1.0];
        Listening::new(RATE, asked).process(&mut [&mut one]);
        assert_eq!(one, [is]);
    }
}
