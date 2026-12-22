//! Whatever the map, the sound and the rate: exactly the frames asked for,
//! all finite, no crash, and it stops when told.

use bl_dsp::stretcher::{fill_from, stretch_all, Failed, Job, Stretcher};
use bl_dsp::time_map::TimeMap;
use bl_stretch::RubberBand;
use proptest::prelude::*;
use std::cell::Cell;

/// Nightly asks for many more.
fn cases(few: u32) -> ProptestConfig {
    let n = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|s| s.parse().ok());
    ProptestConfig::with_cases(n.unwrap_or(few).min(few * 40))
}

/// Samples from a seed, some of them nonsense.
fn noise(n: usize, seed: u64, bad: bool) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            match s % 997 {
                0 if bad => f32::NAN,
                1 if bad => f32::INFINITY,
                2 if bad => 1e30,
                _ => (s >> 40) as f32 / (1u64 << 24) as f32 - 0.5,
            }
        })
        .collect()
}

#[test]
fn next_to_nothing_and_very_short_sounds_come_out_the_right_length() {
    for n in [1u64, 2, 100, 4_095, 4_096, 4_097] {
        for m in [1u64, 3, 1_000, 20_000] {
            let map = TimeMap::even(n, m).unwrap();
            let y =
                stretch_all(&RubberBand, &[noise(n as usize, 7, false)], 48_000, &map, 0).unwrap();
            assert_eq!(y[0].len() as u64, m, "{n} into {m}");
            assert!(y[0].iter().all(|v| v.is_finite()));
        }
    }
    let map = TimeMap::even(10, 20).unwrap();
    assert!(stretch_all(&RubberBand, &[], 48_000, &map, 0)
        .unwrap()
        .is_empty());
}

proptest! {
    #![proptest_config(cases(12))]
    #[test]
    fn any_map_and_any_sound_give_the_exact_length(
        steps in prop::collection::vec((1u64..9_000, 1u64..9_000), 1..12),
        seed in any::<u64>(),
        channels in 1usize..4,
        rate in prop_oneof![Just(8_000u32), Just(44_100), Just(48_000), Just(384_000)],
        semitones in -24i32..=24,
    ) {
        let mut points = vec![(0, 0)];
        for (a, b) in steps {
            let p = points[points.len() - 1];
            points.push((p.0 + a, p.1 + b));
        }
        let map = TimeMap::new(points).unwrap();
        let x: Vec<_> = (0..channels as u64)
            .map(|c| noise(map.frames_in() as usize, seed ^ c, true))
            .collect();
        let y = stretch_all(&RubberBand, &x, rate, &map, semitones).unwrap();
        prop_assert_eq!(y.len(), channels);
        for c in &y {
            prop_assert_eq!(c.len() as u64, map.frames_out());
            prop_assert!(c.iter().all(|v| v.is_finite()));
        }
    }
}

#[test]
fn it_can_be_stopped_anywhere_and_a_reader_or_writer_that_fails_stops_it() {
    let x = vec![noise(60_000, 3, false)];
    let map = TimeMap::even(60_000, 75_000).unwrap();
    let job = Job {
        rate: 48_000,
        channels: 1,
        map: &map,
        semitones: 0,
    };
    let run = |most: usize, reads: usize, writes: usize| {
        let (asked, read, wrote) = (Cell::new(0), Cell::new(0), Cell::new(0));
        let next = |c: &Cell<usize>| {
            c.set(c.get() + 1);
            c.get()
        };
        let full = |n: usize, most: usize| {
            if n > most {
                Err(Failed::Because("disk full".into()))
            } else {
                Ok(())
            }
        };
        RubberBand.stretch(
            &job,
            &mut |at, into| {
                fill_from(&x, at, into);
                full(next(&read), reads)
            },
            &mut |_| full(next(&wrote), writes),
            &|| next(&asked) <= most,
        )
    };
    let all = usize::MAX;
    assert_eq!(run(all, all, all), Ok(()));
    for most in [0, 1, 7, 14] {
        assert_eq!(run(most, all, all), Err(Failed::Stopped));
    }
    let full = Err(Failed::Because("disk full".into()));
    assert_eq!(run(all, 3, all), full);
    assert_eq!(run(all, all, 2), full);
}
