use super::*;
use crate::lanes::{curve, FADER};
use bl_model::{Meter, MeterChange, TempoChange, TempoId, GRAINS_PER_QUARTER};
use proptest::prelude::*;

const Q: i64 = GRAINS_PER_QUARTER;

pub(super) fn steady() -> TempoMap {
    TempoMap::steady(120.0, Meter::default(), 48_000)
}

/// Slows down, and jumps up again.
pub(super) fn moving() -> TempoMap {
    let change = |id: &str, at, bpm, ramp| TempoChange {
        id: TempoId(id.into()),
        at,
        bpm,
        ramp,
    };
    let tempos = vec![
        change("start", 0, 140.0, true),
        change("a", 960 * 8, 70.0, false),
        change("b", 960 * 14, 171.5, false),
    ];
    let meter = MeterChange {
        bar: 1,
        meter: Meter::default(),
    };
    TempoMap::new(48_000, tempos, vec![meter])
}

/// As `Project::draw_lane` does.
pub(super) fn draw(lane: &[LanePoint], spans: &[Span]) -> Vec<LanePoint> {
    let mut out = lane.to_vec();
    for s in spans {
        assert!(s.from <= s.to, "{s:?}");
        for w in s.points.windows(2) {
            assert!(w[0].at < w[1].at, "{w:?}");
        }
        for p in &s.points {
            assert!(
                (s.from..=s.to).contains(&p.at) && p.value.is_finite(),
                "{p:?} in {} to {}",
                s.from,
                s.to
            );
        }
        out.retain(|p| !(s.from..=s.to).contains(&p.at));
        out.extend(s.points.iter().cloned());
    }
    out.sort_by_key(|p| p.at);
    out
}

pub(super) fn at(quarter: f64, value: f64) -> LanePoint {
    LanePoint::new(to_grain(quarter), value)
}

pub(super) fn shaped(quarter: f64, value: f64, shape: LineShape) -> LanePoint {
    LanePoint {
        shape,
        ..at(quarter, value)
    }
}

pub(super) fn value(lane: &[LanePoint], travel: Travel, map: &TempoMap, frame: f64) -> f64 {
    curve(lane, travel, map).unwrap().value(frame, &mut 0)
}

/// A hand going from one value to another in even blocks.
fn move_from(ride: &mut Ride, run: u32, frames: (f64, f64), db: (f64, f64), map: &TempoMap) {
    let blocks = ((frames.1 - frames.0) / 256.0) as usize;
    for i in 0..=blocks {
        let along = i as f64 / blocks as f64;
        let pos = ride.travel().to_pos(db.0 + (db.1 - db.0) * along);
        ride.seen(run, frames.0 + i as f64 * 256.0, pos, map);
    }
}

#[test]
fn a_ride_is_kept_with_few_points_and_the_lane_goes_on_around_it() {
    let map = steady();
    let lane = [at(0.0, -20.0), at(40.0, -20.0), at(60.0, 0.0)];
    let mut r = Ride::new(FADER, false);
    move_from(&mut r, 1, (96_000.0, 192_000.0), (-20.0, -3.0), &map);
    let new = draw(&lane, &r.spans(&lane, 0.0, true, &map, 20_000));
    assert!(new.len() < 30, "{}", new.len());
    let v = |f: f64| value(&new, FADER, &map, f);
    assert_eq!(v(50_000.0), -20.0);
    assert!((v(144_000.0) + 11.5).abs() < 0.1);
    assert!((v(192_000.0) + 3.0).abs() < 0.1);
    // Back a tenth of a second later.
    assert!((v(196_900.0) + 20.0).abs() < 0.01, "{}", v(196_900.0));
    assert_eq!(new.last(), lane.last());
}

#[test]
fn a_setting_without_a_lane_goes_back_or_stays() {
    let map = steady();
    let mut r = Ride::new(FADER, false);
    move_from(&mut r, 1, (96_000.0, 144_000.0), (-6.0, -12.0), &map);
    for (back, end) in [(true, -6.0), (false, -12.0)] {
        let new = draw(&[], &r.spans(&[], -6.0, back, &map, 20_000));
        let v = |f: f64| value(&new, FADER, &map, f);
        assert!((v(0.0) + 6.0).abs() < 1e-5, "{}", v(0.0));
        assert!(
            (v(300_000.0) - end).abs() < 0.08,
            "{back}: {}",
            v(300_000.0)
        );
    }
    assert!(Ride::new(FADER, false)
        .spans(&[], 0.0, true, &map, 9)
        .is_empty());
}

#[test]
fn going_over_it_again_writes_over_it() {
    let map = steady();
    let mut r = Ride::new(FADER, false);
    // Twice round a cycle, then a bit of it once more.
    move_from(&mut r, 1, (96_000.0, 192_000.0), (-20.0, -20.0), &map);
    move_from(&mut r, 2, (96_000.0, 192_000.0), (-10.0, -10.0), &map);
    move_from(&mut r, 3, (120_064.0, 144_128.0), (-3.0, -3.0), &map);
    let new = draw(&[], &r.spans(&[], 0.0, false, &map, 20_000));
    let v = |f: f64| value(&new, FADER, &map, f);
    for (f, want) in [
        (110_000.0, -10.0),
        (130_000.0, -3.0),
        (150_000.0, -10.0),
        (190_000.0, -10.0),
    ] {
        assert!((v(f) - want).abs() < 0.08, "{f}: {}", v(f));
    }
    assert!(new.len() <= 12, "{}", new.len());
}

#[test]
fn a_trim_keeps_the_lanes_shapes() {
    let map = steady();
    let lane = [
        shaped(0.0, -20.0, LineShape::SCurve),
        shaped(4.0, -6.0, LineShape::Stairs),
        shaped(8.0, -30.0, LineShape::Hold),
        at(12.0, -10.0),
    ];
    // Pushed by the same all the way: every point stays what it is.
    let mut r = Ride::new(FADER, true);
    for f in 0..1200 {
        r.seen(1, f64::from(f) * 256.0, 0.05, &map);
    }
    let new = draw(&lane, &r.spans(&lane, 0.0, true, &map, 20_000));
    let shapes: Vec<_> = new.iter().map(|p| p.shape).collect();
    assert_eq!(
        shapes[..3],
        [LineShape::SCurve, LineShape::Stairs, LineShape::Hold]
    );
    assert!(new.len() <= 6, "{new:?}");
    let old = curve(&lane, FADER, &map).unwrap();
    let now = curve(&new, FADER, &map).unwrap();
    for f in [1e3, 5e4, 9e4, 1.1e5, 1.3e5, 2.1e5, 3e5] {
        let by = now.pos(f, &mut 0) - old.pos(f, &mut 0);
        assert!((by - 0.05).abs() < 1e-5, "{f}: {by}");
    }
}

#[test]
fn a_switch_keeps_only_its_changes() {
    let map = steady();
    let mut r = Ride::new(Travel::Switch, true);
    assert!(!r.is_trim(), "there's no pushing a switch");
    for f in 0..1000 {
        let on = (300..600).contains(&f);
        r.seen(1, f64::from(f) * 64.0, f64::from(u8::from(on)), &map);
    }
    let spans = r.spans(&[], 0.0, true, &map, 20_000);
    let new = draw(&[], &spans);
    let got: Vec<_> = new
        .iter()
        .map(|p| (map.grain_sample(p.at), p.value))
        .collect();
    assert_eq!(
        got,
        [(0, 0.0), (300 * 64, 1.0), (600 * 64, 0.0), (999 * 64, 0.0)]
    );
}

#[test]
fn a_full_lane_takes_a_ride_with_fewer_points() {
    let map = steady();
    let lane: Vec<_> = (0..1_000).map(|i| at(f64::from(i), -6.0)).collect();
    let mut r = Ride::new(FADER, false);
    let mut x = 7u32;
    for i in 0..200_000 {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        r.seen(
            1,
            f64::from(i) * 128.0,
            f64::from(x >> 8) / f64::from(1 << 24),
            &map,
        );
    }
    assert!(r.len() > 100_000);
    let new = draw(&lane, &r.spans(&lane, 0.0, true, &map, 1_000));
    assert!(new.len() <= 1_000 && new.len() > 200, "{}", new.len());
}

#[test]
fn a_selection_is_set_to_a_value_and_nothing_outside_moves() {
    let map = steady();
    let q = 65_536 * 960;
    let lane = [
        shaped(0.0, -20.0, LineShape::SCurve),
        at(8.0, 0.0),
        shaped(12.0, -6.0, LineShape::Hold),
        at(16.0, -12.0),
    ];
    let by = Transition {
        shape: LineShape::Fast,
        steps: 0,
        over: q / 2,
    };
    let span = fill(&lane, FADER, 0.0, (4 * q, Some(10 * q)), -3.0, by, &map);
    let new = draw(&lane, &[span]);
    let db = |lane: &[LanePoint], quarter: f64| value(lane, FADER, &map, map.frame(quarter));
    for quarter in [4.5, 5.0, 8.0, 9.5] {
        assert!((db(&new, quarter) + 3.0).abs() < 1e-3, "{quarter}");
    }
    for k in 0..200 {
        let quarter = f64::from(k) * 0.1;
        if !(3.99..=10.0).contains(&quarter) {
            let off = db(&new, quarter) - db(&lane, quarter);
            assert!(off.abs() < 0.1, "{off} at {quarter}");
        }
    }
    let turn = new.iter().find(|p| p.at == 4 * q).unwrap();
    assert_eq!(turn.shape, LineShape::Fast);
}

#[test]
fn without_an_end_it_goes_to_the_next_point_or_stays() {
    let map = steady();
    let q = 65_536 * 960;
    let by = Transition::quick(0, &map);
    let lane = [at(0.0, -20.0), at(8.0, -10.0)];
    let db = |lane: &[LanePoint], quarter: f64| value(lane, FADER, &map, map.frame(quarter));
    let new = draw(
        &lane,
        &[fill(&lane, FADER, 0.0, (4 * q, None), 0.0, by, &map)],
    );
    assert!(db(&new, 7.0).abs() < 1e-3 && (db(&new, 8.0) + 10.0).abs() < 1e-3);
    let new = draw(
        &lane,
        &[fill(&lane, FADER, 0.0, (9 * q, None), 0.0, by, &map)],
    );
    assert!((db(&new, 9.0) + 10.0).abs() < 1e-3 && db(&new, 90.0).abs() < 1e-3);
    // In a lane with none: its own value before, and there from then on.
    let new = draw(&[], &[fill(&[], FADER, -5.0, (9 * q, None), 0.0, by, &map)]);
    assert!((db(&new, 8.0) + 5.0).abs() < 1e-3 && db(&new, 90.0).abs() < 1e-3);
}

#[test]
fn points_are_pushed_scaled_and_tilted_along_the_travel() {
    let map = steady();
    let pan = |v: f64| v * 0.5 + 0.5;
    let mut some = [at(0.0, 0.0), at(4.0, 0.5), at(8.0, 0.0)];
    let ids: Vec<_> = some.iter().map(|p| p.at).collect();
    let go = |r: Reshape, p: &mut [LanePoint]| r.apply(p, Travel::Pan, &map);
    let near = |p: &[LanePoint], want: [f64; 3]| {
        for (p, w) in p.iter().zip(want) {
            assert!((Travel::Pan.to_pos(p.value) - w).abs() < 1e-4, "{p:?} {w}");
        }
    };
    let start = Travel::Pan.to_pos(0.5);
    let r = Reshape {
        offset: 0.1,
        ..Reshape::default()
    };
    go(r, &mut some);
    near(&some, [pan(0.2), start + 0.1, pan(0.2)]);
    let r = Reshape {
        tilt: 0.1,
        offset: -0.1,
        ..Reshape::default()
    };
    go(r, &mut some);
    near(&some, [0.4, start, 0.6]);
    let r = Reshape {
        scale: 0.0,
        around: 0.25,
        ..Reshape::default()
    };
    go(r, &mut some);
    near(&some, [0.25; 3]);
    assert_eq!(ids, some.iter().map(|p| p.at).collect::<Vec<_>>());
    // As far as it goes, and never out of its mind.
    for x in [f64::NAN, f64::INFINITY, -1e300] {
        let r = Reshape {
            scale: x,
            around: x,
            offset: x,
            tilt: x,
        };
        go(r, &mut some);
        assert!(some.iter().all(|p| (-1.0..=1.0).contains(&p.value)));
    }
}

#[test]
fn modes_have_names() {
    for m in WriteMode::ALL {
        assert_eq!(WriteMode::parse(&m.as_str().to_uppercase()), Some(m));
    }
    assert_eq!(WriteMode::parse("write "), Some(WriteMode::Write));
    assert_eq!(WriteMode::parse("writ"), None);
}

/// One run of a hand: where it starts, and where it is each block.
fn run() -> impl Strategy<Value = (f64, Vec<f64>)> {
    let steps = prop_oneof![
        // Smooth, jumping about, and still.
        (0.0..1.0f64, prop::collection::vec(-0.03..0.03f64, 1..80)).prop_map(|(p, by)| {
            let go = |p: &mut f64, d: f64| {
                *p = (*p + d).clamp(0.0, 1.0);
                Some(*p)
            };
            by.into_iter().scan(p, go).collect()
        }),
        prop::collection::vec(0.0..=1.0f64, 1..20),
        (0.0..=1.0f64, 1usize..60).prop_map(|(p, n)| vec![p; n]),
    ];
    (0.0..400_000.0f64, steps).prop_map(|(at, s)| (at.floor(), s))
}

fn any_lane() -> impl Strategy<Value = Vec<LanePoint>> {
    let point = (
        0i64..40,
        -144.0..12.0f64,
        0usize..6,
        prop_oneof![Just(0.0), -1.0..1.0f64],
        2u8..9,
    );
    prop::collection::vec(point, 0..8).prop_map(|v| {
        let mut v: Vec<_> = v
            .into_iter()
            .map(|(q, value, s, bend, steps)| LanePoint {
                at: q * Q / 2,
                value,
                shape: LineShape::ALL[s],
                bend,
                steps,
                ..Default::default()
            })
            .collect();
        v.sort_by_key(|p| p.at);
        v.dedup_by_key(|p| p.at);
        v
    })
}

const BLOCK: f64 = 512.0;

fn hand(run: &(f64, Vec<f64>), f: f64) -> Option<f64> {
    let (from, steps) = run;
    let x = (f - from) / BLOCK;
    if x < 0.0 || x > (steps.len() - 1) as f64 {
        return None;
    }
    let i = (x as usize).min(steps.len() - 1);
    let next = steps.get(i + 1).unwrap_or(&steps[i]);
    Some(steps[i] + (next - steps[i]) * (x - i as f64))
}

/// How near it has to be there, or a hair to either side: the fader's law has
/// corners, and what's near enough changes at them.
fn around(travel: Travel, pos: f64, trim: bool) -> f64 {
    let there = [-2e-3, 0.0, 2e-3].map(|d| near(travel, (pos + d).clamp(0.0, 1.0), trim));
    there.into_iter().fold(0.0, f64::max)
}

/// Near enough to somewhere the line is within a frame or so: a jump may
/// land a hair to one side. A trim that runs into the end of the travel turns
/// within a step.
fn close(
    got: f64,
    line: impl Fn(f64) -> f64,
    f: f64,
    (reach, corners): (f64, &[f64]),
    near: f64,
) -> bool {
    // The bottom of a fader is silence, all of it (`pos_to_db`).
    let floor = |p: f64| if p <= 0.004 { 0.0 } else { p };
    let near = if got < 0.005 { near.max(0.005) } else { near };
    let around: Vec<f64> = (-64..=64)
        .map(|d| f + reach * f64::from(d) / 64.0)
        .chain(corners.iter().copied().filter(|c| (c - f).abs() <= reach))
        .map(|f| floor(line(f)))
        .collect();
    let low = around.iter().copied().fold(f64::INFINITY, f64::min);
    let high = around.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (low - near..=high + near).contains(&got)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Any runs over any lane: inside them it's what the hand did last (on
    /// top of the lane, for a trim), before and after them it's the lane.
    #[test]
    fn a_ride_is_the_hand_inside_and_the_lane_outside(
        lane in any_lane(),
        runs in prop::collection::vec(run(), 1..6),
        trim: bool,
        comes_back: bool,
        travel in prop_oneof![Just(FADER), Just(Travel::Pan), Just(Travel::Share)],
        tempo: bool,
        look in prop::collection::vec(0.0..500_000.0f64, 40),
    ) {
        let map = if tempo { moving() } else { steady() };
        let fixed = travel.from_pos(0.4);
        let mut r = Ride::new(travel, trim);
        let off = |p: f64| if trim { p - 0.5 } else { p };
        for (n, (from, steps)) in runs.iter().enumerate() {
            for (i, p) in steps.iter().enumerate() {
                r.seen(n as u32, from + i as f64 * BLOCK, off(*p), &map);
            }
        }
        let spans = r.spans(&lane, fixed, comes_back, &map, 20_000);
        for w in spans.windows(2) {
            prop_assert!(w[0].to < w[1].from);
        }
        let new = draw(&lane, &spans);
        let old = curve(&lane, travel, &map);
        let was = |f: f64| old.as_ref().map_or(travel.to_pos(fixed), |c| c.pos(f, &mut 0));
        let now = curve(&new, travel, &map).unwrap();
        let corners: Vec<f64> = lane.iter().map(|p| frame(&map, p.at)).collect();
        // A strong bend starts with most of its way in the first step.
        let steep = if lane.iter().any(|p| p.bend != 0.0) { 32.0 } else { 1.5 };
        // Points the stamps are at, and any others.
        let ends = runs.iter().flat_map(|(f, s)| [f + 3.0, f - 3.0 + (s.len() - 1) as f64 * BLOCK]);
        for f in look.iter().copied().chain(ends).filter(|f| *f >= 0.0) {
            let got = now.pos(f, &mut 0);
            let of = |f: f64| runs.iter().rev().find_map(|r| hand(r, f));
            // Where one run ends inside another the line jumps over a grain.
            let edge = runs.iter().any(|(a, s)| {
                let b = a + (s.len() - 1) as f64 * BLOCK;
                (f - a).abs() < steep + 0.5 || (f - b).abs() < steep + 0.5
            });
            match of(f) {
                Some(_) if edge => {}
                Some(p) => {
                    let ride = runs.iter().rev().find(|r| hand(r, f).is_some()).unwrap();
                    let end = ride.0 + (ride.1.len() - 1) as f64 * BLOCK;
                    let want = |g: f64| {
                        let g = g.clamp(ride.0, end);
                        let p = off(hand(ride, g).unwrap());
                        if trim { (was(g) + p).clamp(0.0, 1.0) } else { p }
                    };
                    // As near as at the stamps on either side: it's a straight
                    // line between them, as the hand's is.
                    let x = ((f - ride.0) / BLOCK) as usize;
                    let stamp = |i: usize| want(ride.0 + (x + i) as f64 * BLOCK);
                    let there = |p: f64| around(travel, p, trim).max(around(travel, p, false));
                    let near = there(stamp(0)).max(there(stamp(1))).max(there(want(f))) * 1.1;
                    let near = if trim { near + 1.6e-4 } else { near };
                    prop_assert!(close(got, want, f, (if trim { 32.0 } else { 1.5 }, &corners), near), "at {f}: {got}, not {} ± {near}", want(f));
                    let db = |p: f64| travel.from_pos(p);
                    if travel == FADER && !trim && db(p) > -50.0 {
                        prop_assert!((db(got) - db(p)).abs() < 0.1, "{} dB, not {}", db(got), db(p));
                    }
                }
                None => {
                    let after = runs.iter().any(|(a, s)| {
                        let b = a + (s.len() - 1) as f64 * BLOCK;
                        f > b - 2.0 && f < b + 48_000.0 * RETURN + 2.0
                    });
                    let stays = lane.is_empty() && !comes_back
                        && runs.iter().any(|(a, _)| f > *a);
                    if !after && !stays && !edge {
                        let near = around(travel, was(f), false) * 1.5 + 1e-6;
                        prop_assert!(close(got, was, f, (steep, &corners), near), "at {f}: {got}, was {}", was(f));
                    }
                }
            }
        }
    }

    /// Anything at all goes in without harm.
    #[test]
    fn any_stamps_do_no_harm(
        stamps in prop::collection::vec((0u32..3, any::<f64>(), any::<f64>(), any::<bool>()), 0..60),
        near_ones in prop::collection::vec((0u32..3, -10.0..9e6f64, -2.0..2.0f64, any::<bool>()), 0..60),
        lane in any_lane(),
        stepped: bool,
        trim: bool,
        most in 0usize..60,
    ) {
        let (a, b) = (steady(), moving());
        let travel = if stepped { Travel::Switch } else { FADER };
        let mut r = Ride::new(travel, trim);
        for (n, (run, at, pos, rest)) in stamps.into_iter().chain(near_ones).enumerate() {
            let map = if n % 2 == 0 { &a } else { &b };
            r.seen(run, at, pos, map);
            if rest {
                r.rest(map);
            }
        }
        let new = draw(&lane, &r.spans(&lane, f64::NAN, trim, &a, most));
        prop_assert!(new.len() <= most.max(lane.len()));
        prop_assert!(new.iter().all(|p| p.value.is_finite() && (0..=MAX_LANE_PLACE).contains(&p.at)));
    }

    /// Whatever the lane and wherever it's set: that value inside, the lane
    /// outside.
    #[test]
    fn a_filled_stretch_is_the_value_inside_and_the_lane_outside(
        lane in any_lane(),
        from in 0i64..2_000_000_000,
        long in proptest::option::of(1i64..2_000_000_000),
        db in -60.0..12.0f64,
        shape in 0usize..6,
        over in 0i64..500_000_000,
        moves in any::<bool>(),
    ) {
        let map = if moves { moving() } else { steady() };
        let by = Transition { shape: LineShape::ALL[shape], steps: 4, over };
        let to = long.map(|l| from + l);
        let span = fill(&lane, FADER, -9.0, (from, to), db, by, &map);
        prop_assert!(span.points.windows(2).all(|w| w[0].at < w[1].at));
        prop_assert!(span.points.iter().all(|p| (span.from..=span.to).contains(&p.at)));
        let new = draw(&lane, &[span]);
        let next = lane.iter().map(|p| p.at).find(|a| *a > from);
        let end = to.or(next);
        let over = if by.shape == LineShape::Hold { 0 } else { over };
        let over = end.map_or(over, |e| over.min((e - from) / 2));
        let was = |g: i64| if lane.is_empty() { -9.0 } else {
            value(&lane, FADER, &map, map.frame(bl_model::grain_quarters(g)))
        };
        let is = |g: i64| value(&new, FADER, &map, map.frame(bl_model::grain_quarters(g)));
        for k in 0..60i64 {
            let g = k * 70_000_001;
            let want = if g >= from + over && end.is_none_or(|e| g < e - over - 1) {
                db
            } else if g < from - 1 || end.is_some_and(|e| g > e) {
                was(g)
            } else {
                continue;
            };
            // The worst of 40,000 lanes was 2% further off than `near`.
            let (got, line) = (FADER.to_pos(is(g)), FADER.to_pos(want));
            let near = around(FADER, line, false) * 1.1;
            prop_assert!(close(got, |_| line, 0.0, (0.0, &[]), near), "{} not {want} at {g}", is(g));
        }
    }
}
