use super::super::tests::{at, shaped, steady, value};
use super::*;
use crate::lanes::FADER;
use proptest::prelude::*;

const TICKS: f64 = 960.0;

fn t(q: f64) -> i64 {
    (q * TICKS).round() as i64
}

/// Stretches in quarters after each other, the last open.
fn order(parts: &[(f64, f64)]) -> Vec<Landing> {
    let mut at = 0;
    let mut out: Vec<Landing> = Vec::new();
    for &(a, b) in parts {
        let (a, b) = (t(a), if b.is_infinite() { Block::END } else { t(b) });
        let copy = out
            .iter()
            .any(|l| l.of.is_some_and(|(x, y)| x < b && a < y));
        if a < b {
            out.push(Landing {
                of: Some((a, b)),
                at,
                copy,
            });
            at = at.saturating_add(b - a);
        }
    }
    out
}

const END: f64 = f64::INFINITY;

fn named(mut lane: Vec<LanePoint>) -> Vec<LanePoint> {
    for (n, p) in lane.iter_mut().enumerate() {
        p.id = PointId(format!("p{n}"));
        *p = p.clone().settled();
    }
    lane
}

fn put(lane: &[LanePoint], travel: Travel, parts: &[(f64, f64)]) -> Vec<LanePoint> {
    let map = steady();
    arranged(lane, Some(travel), &map, &map, &order(parts))
}

#[test]
fn a_stretch_that_goes_and_comes_back_leaves_the_lane_as_it_was() {
    let lane = named(vec![
        at(1.0, -20.0),
        shaped(5.0, -6.0, LineShape::SCurve),
        shaped(9.0, 0.0, LineShape::Stairs),
        shaped(13.0, -9.0, LineShape::Hold),
        at(17.0, -3.0),
    ]);
    for (a, b, d) in [(4.0, 7.0, 10.0), (2.0, 3.0, 20.0), (6.0, 8.0, 14.5)] {
        let there = put(&lane, FADER, &[(0.0, a), (b, d), (a, b), (d, END)]);
        assert_ne!(there, lane);
        let e = a + d - b;
        let back = put(&there, FADER, &[(0.0, a), (e, d), (a, e), (d, END)]);
        assert_eq!(back, lane, "{a}-{b} to {d}");
    }
}

#[test]
fn a_cut_curve_is_two_parts_of_that_curve() {
    let lane = named(vec![shaped(0.0, -20.0, LineShape::Fast), at(8.0, 0.0)]);
    let now = put(&lane, FADER, &[(2.0, 4.0), (0.0, 2.0), (4.0, END)]);
    let parts: Vec<_> = now.iter().filter_map(|p| p.part).collect();
    assert_eq!(parts, [[0.25, 0.5], [0.0, 0.25], [0.5, 1.0]]);
}

#[test]
fn a_lane_that_waits_for_its_plugin_only_moves_its_points() {
    let lane = named(vec![at(1.0, 0.2), at(5.0, 0.7), at(9.0, 0.1)]);
    let map = steady();
    let go = |parts: &[(f64, f64)]| arranged(&lane, None, &map, &map, &order(parts));
    let now = go(&[(4.0, 8.0), (0.0, 4.0), (8.0, END)]);
    let places: Vec<_> = now.iter().map(|p| (p.at, p.value)).collect();
    let g = |q: f64| t(q) * GRAINS_PER_TICK;
    assert_eq!(places, [(g(1.0), 0.7), (g(5.0), 0.2), (g(9.0), 0.1)]);
    assert_eq!(go(&[(0.0, 4.0), (8.0, END)]).len(), 2);
}

#[test]
fn a_point_of_yours_stays_even_if_it_says_nothing() {
    let lane = named(vec![at(1.0, -6.0), at(5.0, -6.0), at(9.0, -6.0)]);
    let now = put(&lane, FADER, &[(4.0, 8.0), (0.0, 4.0), (8.0, END)]);
    assert_eq!(now.iter().filter(|p| !p.id.is_seam()).count(), 3);
    assert_eq!(now.len(), 3, "and nothing's put in where nothing changes");
}

#[test]
fn a_stair_cut_twice_between_two_steps_comes_back_whole() {
    let point = |at: i64, value: f64| LanePoint {
        at,
        ..LanePoint::new(0, value)
    };
    let stairs = LanePoint {
        shape: LineShape::Stairs,
        steps: 2,
        ..point(943_915_008, 0.0)
    };
    let lane = named(vec![
        stairs,
        point(1_195_376_640, -1.5),
        point(1_195_376_640, 0.0),
    ]);
    let first = put(
        &lane,
        FADER,
        &[(0.0, 13.0), (16.0, 20.0), (13.0, 16.0), (20.0, END)],
    );
    let second = put(
        &first,
        FADER,
        &[(0.0, 13.0), (14.0, 20.0), (13.0, 14.0), (20.0, END)],
    );
    let once = put(
        &second,
        FADER,
        &[(0.0, 13.0), (19.0, 20.0), (13.0, 19.0), (20.0, END)],
    );
    let back = put(
        &once,
        FADER,
        &[(0.0, 13.0), (17.0, 20.0), (13.0, 17.0), (20.0, END)],
    );
    assert_eq!(back, lane);
}

fn lane() -> impl Strategy<Value = Vec<LanePoint>> {
    let one = (0i64..64, 0u8..20, 0usize..6, 0u8..3, 0i64..40);
    prop::collection::vec(one, 1..10).prop_map(|mut all| {
        all.sort_by_key(|p| p.0 * 480 + p.4 * 3);
        let point = |(q, v, s, bend, off): (i64, u8, usize, u8, i64)| LanePoint {
            shape: LineShape::ALL[s],
            bend: [0.0, 0.5, -0.7][usize::from(bend)],
            at: (q * 480 + off * 3) * GRAINS_PER_TICK,
            steps: if s == 5 { 2 + bend } else { 0 },
            ..LanePoint::new(0, f64::from(v) * -1.5)
        };
        named(all.into_iter().map(point).collect())
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn any_lane_comes_back_as_it_was_and_every_stretch_plays_as_it_did(
        lane in lane(),
        moves in prop::collection::vec((0u8..16, 1u8..8, 0u8..12, any::<bool>()), 1..4),
        which in 0u8..3,
    ) {
        let map = steady();
        let travel = [FADER, Travel::Pan, Travel::Switch][usize::from(which)];
        let lane: Vec<LanePoint> = lane.into_iter().map(|p| {
            let value = match which { 0 => p.value, 1 => p.value / 30.0, _ => f64::from(u8::from(p.value < -9.0)) };
            LanePoint { value, ..p }
        }).collect();
        let mut now = lane.clone();
        let mut then = Vec::new();
        for (a, long, by, later) in moves {
            let (a, long, by) = (f64::from(a), f64::from(long), f64::from(by));
            // To the right of the stretch by `by`, or as far to its left.
            let (a, b, c) = if later { (a, a + long, a + long + by) } else { (a, a + by, a + by + long) };
            let parts = [(0.0, a), (b, c), (a, b), (c, END)];
            let new = put(&now, travel, &parts);
            for l in order(&parts) {
                let (x, y) = l.of.unwrap();
                for k in (3..(y - x).min(t(40.0)) - 3).step_by(97) {
                    let v = |p: &[LanePoint], tick: i64| travel.to_pos(value(p, travel, &map, tick as f64 / TICKS * 24_000.0));
                    let (was, is) = (v(&now, x + k), v(&new, l.at + k));
                    // At a stair's very edge either is right.
                    let near = |by: i64| (v(&now, x + k + by) - is).abs() < 1e-3;
                    prop_assert!(near(0) || near(1) || near(-1), "{} {} at {} + {}\n{:?}\n{:?}", was, is, x, k, now, new);
                }
            }
            now = new;
            then.push((a, a + c - b, c));
        }
        for (a, b, c) in then.into_iter().rev() {
            now = put(&now, travel, &[(0.0, a), (b, c), (a, b), (c, END)]);
        }
        prop_assert_eq!(now, lane);
    }
}
