use super::super::tests::{at, draw, moving, shaped, steady, value};
use super::*;
use crate::lanes::{FADER, SEND};
use bl_model::GRAINS_PER_QUARTER;
use proptest::prelude::*;

const Q: i64 = GRAINS_PER_QUARTER;

/// How far apart two values are, as heard: dB on a level, else hundredths of
/// the travel. Both under -100 dB are silence.
fn apart(travel: Travel, a: f64, b: f64) -> f64 {
    if let Travel::Level { .. } = travel {
        let (a, b) = (a.max(-100.0), b.max(-100.0));
        // Down there a grain of travel is many dB: count travel instead.
        let far = (travel.to_pos(a) - travel.to_pos(b)).abs();
        return (a - b).abs().min(far * 4_000.0);
    }
    (travel.to_pos(a) - travel.to_pos(b)).abs() * 100.0
}

fn whole<'a>(p: &'a [LanePoint], t: Travel, map: &'a TempoMap) -> Laid<'a> {
    Laid::new(p, t, t.from_pos(0.4), map)
}

fn patch<'a>(from: f64, to: f64, of: Option<(&'a Laid<'a>, f64, f64)>) -> Patch<'a> {
    let g = |q: f64| (q * Q as f64) as i64;
    Patch {
        from: g(from),
        to: g(to),
        of: of.map(|(l, a, b)| (l, g(a), g(b))),
        by_time: false,
    }
}

#[test]
fn a_split_adds_a_point_where_the_line_is_and_a_curve_stays_a_curve() {
    let map = steady();
    let lane = [
        at(0.0, -20.0),
        shaped(4.0, -6.0, LineShape::SCurve),
        shaped(8.0, 0.0, LineShape::Hold),
        at(12.0, -9.0),
    ];
    let l = whole(&lane, FADER, &map);
    let split_at = |q: f64| draw(&lane, &split(&l, &[(q * Q as f64) as i64]));
    // One on a straight line, a held one and past the end: one point more.
    for q in [1.0, 9.5, 20.0] {
        assert_eq!(split_at(q).len(), 5, "at {q}");
    }
    // Two parts of the same curve.
    let new = split_at(6.0);
    let parts: Vec<_> = new.iter().map(|p| (p.shape, p.part)).collect();
    assert_eq!(new.len(), 5);
    assert_eq!(parts[1], (LineShape::SCurve, Some([0.0, 0.5])));
    assert_eq!(parts[2], (LineShape::SCurve, Some([0.5, 1.0])));
    // And again: a part of a part.
    let l = whole(&new, FADER, &map);
    let again = draw(&new, &split(&l, &[7 * Q]));
    assert_eq!(again.len(), 6);
    assert_eq!(again[3].part, Some([0.75, 1.0]));
    // Where there's a point already nothing comes.
    assert!(split(&l, &[4 * Q, 0]).is_empty());
}

#[test]
fn a_stretch_taken_out_leaves_a_straight_line_and_one_laid_in_comes_back_after() {
    let map = steady();
    let lane = [at(0.0, -20.0), at(4.0, 0.0), at(8.0, -20.0)];
    let l = whole(&lane, FADER, &map);
    let v = |p: &[LanePoint], q: f64| value(p, FADER, &map, q * 24_000.0);
    let cut = draw(&lane, &patched(&l, &[patch(2.0, 6.0, None)]));
    assert_eq!(cut.len(), 4);
    assert!((v(&cut, 4.0) - v(&lane, 2.0)).abs() < 0.01);
    // The same stretch, on a setting that has no lane.
    let none = Laid::new(&[], FADER, -3.0, &map);
    let new = draw(
        &[],
        &patched(&none, &[patch(12.0, 16.0, Some((&l, 2.0, 6.0)))]),
    );
    for (q, want) in [(0.0, -3.0), (11.9, -3.0), (16.1, -3.0), (14.0, 0.0)] {
        assert!((v(&new, q) - want).abs() < 0.01, "{q}: {}", v(&new, q));
    }
    assert!((v(&new, 13.0) - v(&lane, 3.0)).abs() < 0.01);
    // Taken out of a lane that's straight there: nothing to do.
    assert!(patched(&l, &[patch(0.5, 3.0, None)]).is_empty());
    assert!(patched(&none, &[patch(0.5, 3.0, None)]).is_empty());
    assert!(patched(&l, &[patch(2.0, 6.0, Some((&l, 2.0, 6.0)))])
        .iter()
        .all(|s| s.points.len() <= 5));
}

#[test]
fn a_level_lane_laid_into_itself_gets_no_points_that_say_nothing() {
    let map = steady();
    for shape in [LineShape::Linear, LineShape::Fast, LineShape::Hold] {
        // Level to the end of the song: nothing comes after its last point.
        let lane = [shaped(0.0, -51.1, shape)];
        let l = whole(&lane, FADER, &map);
        let spans = patched(&l, &[patch(9.0, 12.0, Some((&l, 9.0, 12.0)))]);
        assert_eq!(spans, vec![], "{shape:?}");
    }
}

#[test]
fn a_ramp_on_a_switch_or_a_choice_turns_where_it_crosses_over() {
    let map = steady();
    let lane = [at(0.0, f64::NEG_INFINITY.max(-144.0)), at(8.0, 12.0)];
    let l = Laid::new(&lane, FADER, 0.0, &map);
    let mute = Laid::new(&[], Travel::Switch, 0.0, &map);
    let new = draw(
        &[],
        &patched(&mute, &[patch(0.0, 8.0, Some((&l, 0.0, 8.0)))]),
    );
    let crosses = (0..8_000)
        .map(|k| f64::from(k) / 1_000.0)
        .find(|q| FADER.to_pos(value(&lane, FADER, &map, q * 24_000.0)) >= 0.5)
        .unwrap();
    let on = new.iter().find(|p| p.value >= 0.5).unwrap();
    assert!((on.at as f64 / Q as f64 - crosses).abs() < 0.002);
}

/// Found by 80,000 random cuts (Dec 25, 2026).
#[test]
fn a_cut_that_takes_a_held_point_leaves_the_line_after_it_level() {
    let map = steady();
    let t = Travel::Share;
    let place = |at, y, shape| LanePoint {
        shape,
        ..LanePoint::new(at, y)
    };
    let lane = [
        place(377_487_360, 0.7, LineShape::Hold),
        place(817_889_280, 0.7, LineShape::Linear),
        place(817_889_281, 0.0, LineShape::Linear),
    ];
    let l = whole(&lane, t, &map);
    let one = Patch {
        from: 629_235_554,
        to: 629_235_555,
        of: Some((&l, 817_889_280, 817_889_281)),
        by_time: false,
    };
    let cut = Patch {
        from: 125_085_998,
        to: 377_487_361,
        of: None,
        by_time: false,
    };
    for patches in [&[one, cut][..], &[one], &[cut]] {
        let spans = patched(&l, patches);
        let new = draw(&lane, &spans);
        let n = whole(&new, t, &map);
        for at in [
            379_453_517,
            500_000_000,
            629_000_000,
            700_000_000,
            817_889_279,
        ] {
            let now = plays(&n, at);
            assert!(
                (now - 0.7).abs() < 1e-4,
                "{now} at {at}: {spans:#?} {new:#?}"
            );
        }
    }
}

fn laws() -> impl Strategy<Value = Travel> {
    let choice = bl_dsp::spec("compressor").and_then(|s| s.param("ratio"));
    prop_oneof![
        3 => Just(FADER),
        1 => Just(SEND),
        1 => Just(Travel::Pan),
        1 => Just(Travel::Switch),
        1 => Just(Travel::Share),
        1 => Just(choice.map_or(Travel::Share, |p| Travel::Setting(p.1))),
    ]
}

/// A lane: its places in 1/16 notes and grains, along the travel.
fn points() -> impl Strategy<Value = Vec<(i64, f64, usize, f64, u8)>> {
    let place = (0i64..160, prop_oneof![Just(0i64), Just(1), 0..Q / 4]);
    let bend = prop_oneof![Just(0.0), -1.0..1.0f64];
    let pos = prop_oneof![4 => 0.0..=1.0f64, 1 => Just(0.0), 1 => Just(0.7)];
    let one = (place, pos, 0usize..6, bend, 0u8..9)
        .prop_map(|((s, g), y, shape, bend, n)| (s * Q / 4 + g, y, shape, bend, n));
    proptest::collection::vec(one, 0..14)
}

fn made(points: &[(i64, f64, usize, f64, u8)], t: Travel) -> Vec<LanePoint> {
    let mut out: Vec<LanePoint> = points
        .iter()
        .map(|&(at, y, shape, bend, steps)| LanePoint {
            shape: LineShape::ALL[shape],
            bend,
            steps,
            ..LanePoint::new(at, f64::from(stored(t, y) as f32))
        })
        .collect();
    out.sort_by_key(|p| p.at);
    out.dedup_by_key(|p| p.at);
    out
}

/// What it plays at a place, as heard.
fn plays(l: &Laid, at: i64) -> f64 {
    l.0.travel.from_pos(l.0.pos(at))
}

/// How far `now` is, on a setting with the law `t`, from what a lane plays
/// at a place or within a step (32 frames) of it.
fn off(l: &Laid, at: i64, t: Travel, now: f64) -> f64 {
    let step = Q / 700;
    let all = (-8..=8).map(|k| t.from_pos(l.0.pos((at + k * step / 8).max(0))));
    let (low, high) = all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    if (low..=high).contains(&now) {
        return 0.0;
    }
    apart(t, low, now).min(apart(t, high, now))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(256)
    ))]

    #[test]
    fn a_split_changes_nothing_heard(
        p in points(), t in laws(), slows in any::<bool>(),
        places in proptest::collection::vec(0..45 * Q, 1..5),
    ) {
        let map = if slows { moving() } else { steady() };
        let lane = made(&p, t);
        let l = whole(&lane, t, &map);
        let spans = split(&l, &places);
        let new = draw(&lane, &spans);
        let n = whole(&new, t, &map);
        for x in &places {
            prop_assert!(new.iter().any(|p| p.at == *x), "none at {}", x);
        }
        for x in (0..46 * 64).map(|k| k * Q / 64 + 77).chain(places.iter().map(|x| x + 1)) {
            let far = off(&l, x, t, plays(&n, x));
            prop_assert!(far < 0.0101, "{} at {}: {} is {}", far, x, plays(&l, x), plays(&n, x));
        }
        prop_assert!(new.len() <= lane.len() + 9 * places.len(), "{} points", new.len());
    }

    #[test]
    fn what_is_laid_in_plays_what_it_did_and_the_rest_stays(
        p in points(), q in points(), t in laws(), u in laws(), slows in any::<bool>(),
        all in proptest::collection::vec(
            (0..40 * Q, 1..12 * Q, proptest::option::weighted(0.7, (0..40 * Q, any::<bool>(), 0..3u8))), 1..6),
    ) {
        let map = if slows { moving() } else { steady() };
        let (lane, other) = (made(&p, t), made(&q, u));
        let (l, o) = (whole(&lane, t, &map), whole(&other, u, &map));
        let patches: Vec<Patch> = all.iter().map(|&(a, long, of)| Patch {
            from: a,
            to: a + long,
            by_time: false,
            of: of.map(|(x, own, how)| {
                // As long, or a bit longer or shorter.
                let far = match how { 0 => long + long / 3, _ => long };
                (if own { &l } else { &o }, x, x + far)
            }),
        }).collect();
        let spans = patched(&l, &patches);
        for w in spans.windows(2) {
            prop_assert!(w[0].to < w[1].from, "{:?} and {:?}", w[0], w[1]);
        }
        let new = draw(&lane, &spans);
        let n = whole(&new, t, &map);
        let gaps_only = lane.is_empty() && patches.iter().all(|p| p.of.is_none());
        for x in (0..46 * 32).map(|k| k * Q / 32 + 77) {
            let now = plays(&n, x);
            let on = patches.iter().rev().find(|p| (p.from..p.to).contains(&x));
            if patches.iter().any(|p| (p.from - x).abs() < Q / 700 || (p.to - x).abs() < Q / 700) {
                continue;
            }
            match on {
                None => {
                    let far = off(&l, x, t, now);
                    prop_assert!(far < 0.0101, "outside at {}: {} is {}", x, plays(&l, x), now);
                }
                Some(Patch { of: None, .. }) => prop_assert!(gaps_only || (0.0..=1.0).contains(&t.to_pos(now))),
                Some(Patch { from, to, of: Some((s, a, b)), .. }) => {
                    // In another tempo a line between the same points runs a
                    // bit otherwise, and stretched its places are rounded.
                    if slows || b - a != to - from {
                        continue;
                    }
                    let far = off(s, x - from + a, t, now);
                    // As near on its own setting can be more on another.
                    let most = if t == u { 0.0101 } else { 0.1 };
                    prop_assert!(far < most, "inside at {}: {} is {}", x, plays(s, x - from + a), now);
                }
            }
        }
    }

    #[test]
    fn a_stretch_by_itself_plays_the_same(p in points(), t in laws(), a in 0..40 * Q, long in 1..12 * Q) {
        let map = steady();
        let lane = made(&p, t);
        let l = whole(&lane, t, &map);
        let cut = taken(&l, (a, a + long), &t);
        prop_assert!(!cut.is_empty() && cut[0].at == 0 && cut.last().unwrap().at < long);
        let c = whole(&cut, t, &map);
        let new = [Patch { from: a, to: a + long, of: Some((&c, 0, long)), by_time: false }];
        let new = draw(&lane, &patched(&l, &new));
        let n = whole(&new, t, &map);
        for x in (0..46 * 32).map(|k| k * Q / 32 + 77) {
            if (a - x).abs() < Q / 700 || (a + long - x).abs() < Q / 700 {
                continue;
            }
            let far = off(&l, x, t, plays(&n, x));
            prop_assert!(far < 0.0151, "at {}: {} is {}", x, plays(&l, x), plays(&n, x));
        }
    }
}
