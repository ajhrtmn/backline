//! The tempo map against the reference song (worked out apart from it, see
//! `tests/golden/reference_song.py`), and against nonsense.

use super::*;
use proptest::prelude::*;

fn change(id: &str, at: i64, bpm: f64, ramp: bool) -> TempoChange {
    TempoChange {
        id: TempoId(id.into()),
        at,
        bpm,
        ramp,
    }
}

fn meter(bar: i64, beats: u8, unit: u8) -> MeterChange {
    let meter = Meter { beats, unit };
    MeterChange { bar, meter }
}

fn reference(rate: u32) -> TempoMap {
    let q = TICKS_PER_QUARTER;
    TempoMap::new(
        rate,
        vec![
            change("start", 0, 120.0, false),
            change("a", 16 * q, 90.0, false),
            change("b", 23 * q, 140.0, true),
            change("c", 36 * q, 72.5, false),
            change("d", 81 * q / 2, 200.0, false),
        ],
        vec![meter(1, 4, 4), meter(5, 7, 8), meter(9, 3, 4)],
    )
}

#[test]
fn every_place_in_the_reference_song_is_on_its_written_out_sample() {
    let text = include_str!("../../../../tests/golden/reference_song.txt");
    let maps = [reference(48_000), reference(44_100)];
    let mut seen = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split(" | ").collect();
        let ticks: i64 = f[1].parse().unwrap();
        for (map, want) in maps.iter().zip(&f[2..]) {
            let want: i64 = want.parse().unwrap();
            assert_eq!(map.sample(quarters(ticks)), want, "{line}");
            assert_eq!(map.grain_at(want), ticks * GRAINS_PER_TICK, "{line}");
            if let Some(beat) = f[0].strip_prefix("beat ") {
                let b = map.bar_beat(quarters(ticks));
                assert_eq!(format!("{}.{}", b.bar, b.beat), beat);
                assert!(b.part < 1e-6);
            }
            seen += 1;
        }
    }
    assert!(seen > 900, "the whole file was read");
}

#[test]
fn a_ramp_is_sixteen_steps_a_quarter_note_and_ends_where_the_next_tempo_starts() {
    let map = reference(48_000);
    let steps: Vec<TempoStep> = map.steps().collect();
    assert_eq!(steps.len(), 2 + 13 * 16 + 2);
    let ramp = &steps[2..2 + 13 * 16];
    assert!(ramp.windows(2).all(|w| w[1].bpm < w[0].bpm));
    assert_eq!(ramp[1].at - ramp[0].at, 1.0 / 16.0);
    assert!(ramp[0].bpm < 140.0 && ramp[207].bpm > 72.5);
    assert_eq!(steps[210].at, 36.0);
}

#[test]
fn a_song_with_one_tempo_counts_as_it_always_did() {
    for (bpm, rate) in [(120.0, 48_000), (133.0, 44_100), (97.3, 96_000)] {
        let map = TempoMap::steady(bpm, Meter::default(), rate);
        let quarter = f64::from(rate) * 60.0 / bpm;
        for k in 0..5_000 {
            assert_eq!(map.frame(f64::from(k)), f64::from(k) * quarter);
        }
        assert!(map.is_steady());
        assert_eq!(map.changes_text(), "");
    }
}

#[test]
fn beats_are_counted_in_the_meters_own_unit_as_the_engine_does() {
    let map = reference(48_000);
    assert_eq!(map.meter_beats(16.0), 16.0);
    assert_eq!(map.meter_beats(16.5), 17.0);
    assert_eq!(map.meter_beats(30.0), 16.0 + 28.0);
    assert_eq!(map.meter_beats(31.0), 45.0);
    assert_eq!(map.bar_quarter(9), 30.0);
    assert_eq!(map.meter_of_bar(8).to_string(), "7/8");
    assert_eq!(map.meter_at(29.99).to_string(), "7/8");
    assert_eq!(map.meter_at(30.0).to_string(), "3/4");
}

#[test]
fn nonsense_becomes_a_map_that_works() {
    let map = TempoMap::new(
        0,
        vec![
            change("z", -5, 100.0, false),
            change("y", i64::MAX, 100.0, false),
            change("n", 960, f64::NAN, true),
            change("m", 960, 5.0, true),
            change("i", 1920, f64::INFINITY, true),
            change("h", 480, 1e9, true),
        ],
        vec![
            meter(0, 4, 4),
            meter(3, 0, 3),
            meter(-9, 1, 1),
            meter(3, 200, 7),
        ],
    );
    assert_eq!(map.rate(), 48_000);
    assert_eq!(map.start_bpm(), 120.0);
    let at: Vec<(i64, f64)> = map.tempos().iter().map(|t| (t.at, t.bpm)).collect();
    // Of the two at 960 the later id ("n") counts, read as 120.
    assert_eq!(at, [(0, 120.0), (480, 999.0), (960, 120.0), (1920, 120.0)]);
    assert_eq!(map.meters().len(), 2);
    assert_eq!(map.meter_of_bar(3), Meter { beats: 32, unit: 4 });
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e300, 1e300] {
        let _ = (map.sample(bad), map.bar_beat(bad), map.meter_beats(bad));
        let _ = (
            map.grain_at(map.sample(bad)),
            map.quarter(bad),
            map.bpm_at(bad),
        );
    }
    let _ = (
        map.grain_at(i64::MAX),
        map.grain_at(i64::MIN),
        map.bar_quarter(i64::MAX / 2),
    );
}

#[test]
fn ten_thousand_ramps_stay_bounded_and_in_order() {
    let many: Vec<TempoChange> = (0..12_000)
        .map(|k| {
            let bpm = if k % 2 == 0 { 20.0 } else { 999.0 };
            change(&k.to_string(), (k * 7_919) % 12_000 * 1_000, bpm, true)
        })
        .collect();
    let map = TempoMap::new(48_000, many, Vec::new());
    assert_eq!(map.tempos().len(), MAX_CHANGES);
    assert!(map.steps().len() <= MAX_RAMP_STEPS as usize + MAX_CHANGES);
    assert!(map.from.windows(2).all(|w| w[0] < w[1]));
    assert!(map.frames.windows(2).all(|w| w[0] < w[1]));
}

prop_compose! {
    pub(crate) fn any_map()(
        rate in prop::sample::select(vec![44_100u32, 48_000, 96_000]),
        tempos in prop::collection::vec((0i64..400_000, 20.0f64..999.0, any::<bool>()), 0..12),
        meters in prop::collection::vec(
            (1i64..60, 1u8..=32, prop::sample::select(Meter::UNITS.to_vec())), 0..6),
    ) -> TempoMap {
        let tempos = tempos.into_iter().enumerate()
            .map(|(i, (at, bpm, ramp))| change(&format!("{i:02}"), at, bpm, ramp)).collect();
        let meters = meters.into_iter().map(|(b, n, u)| meter(b, n, u)).collect();
        TempoMap::new(rate, tempos, meters)
    }
}

proptest! {
    #[test]
    fn a_sample_turned_into_musical_time_and_back_never_moves(
        map in any_map(), sample in 0i64..500_000_000,
    ) {
        prop_assert_eq!(map.grain_sample(map.grain_at(sample)), sample);
    }

    #[test]
    fn from_the_grain_of_a_change_on_its_the_new_tempo(map in any_map()) {
        let end = to_grain(map.from[map.from.len() - 1]) + 1;
        let changes: Vec<i64> = map.changes_between(0, end).collect();
        prop_assert_eq!(changes.len(), map.bpm.len() - 1);
        for (g, two) in changes.iter().zip(map.bpm.windows(2)) {
            prop_assert_eq!((map.bpm_from(g - 1), map.bpm_from(*g)), (two[0], two[1]));
        }
    }

    #[test]
    fn later_in_the_music_is_never_earlier_in_the_song(
        map in any_map(), a in 0.0f64..500.0, more in 0.0f64..5.0,
    ) {
        prop_assert!(map.frame(a + more) >= map.frame(a));
        prop_assert!((map.quarter(map.frame(a)) - a).abs() < 1e-7);
    }

    #[test]
    fn every_bar_starts_on_its_first_beat(map in any_map(), bar in 1i64..200) {
        let at = map.bar_quarter(bar);
        let b = map.bar_beat(at);
        prop_assert_eq!((b.bar, b.beat), (bar, 1));
        let whole = map.meter_beats(at);
        prop_assert!((whole - whole.round()).abs() < 1e-6);
    }

    #[test]
    fn a_saved_map_reads_back_the_same(map in any_map()) {
        let text = serde_json::to_string(&map).unwrap();
        prop_assert_eq!(serde_json::from_str::<TempoMap>(&text).unwrap(), map);
    }
}
