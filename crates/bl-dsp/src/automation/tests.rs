use super::*;

fn knot(frame: f64, pos: f64, shape: Shape) -> Knot {
    Knot {
        frame,
        pos,
        shape,
        bend: 0.0,
        part: None,
    }
}

fn curve(travel: Travel, k: &[Knot]) -> Curve {
    Curve::new(travel, k.iter().copied()).unwrap()
}

const SHAPES: [Shape; 8] = [
    Shape::Linear,
    Shape::Fast,
    Shape::Slow,
    Shape::SCurve,
    Shape::Hold,
    Shape::Stairs(0),
    Shape::Stairs(4),
    Shape::Stairs(255),
];

#[test]
fn every_shape_goes_from_one_point_to_the_next_without_turning_back() {
    for s in SHAPES {
        for bend in [-1.0, -0.3, 0.0, 0.5, 1.0, f64::NAN, 1e300] {
            assert_eq!(s.at(0.0, bend), 0.0, "{s:?}");
            assert_eq!(s.at(1.0, bend), 1.0, "{s:?}");
            let mut last = 0.0;
            for i in 0..=1000 {
                let v = s.at(f64::from(i) / 1000.0, bend);
                assert!(
                    (last - 1e-12..=1.0).contains(&v),
                    "{s:?} {bend} at {i}: {v}"
                );
                last = v;
            }
        }
        assert!(matches!(s, Shape::Hold | Shape::Stairs(0)) || s.at(0.6, 1.0) > s.at(0.6, -1.0));
    }
    assert!(Shape::Fast.at(0.3, 0.0) > 0.3 && Shape::Slow.at(0.3, 0.0) < 0.3);
    // Four stairs: a quarter of the way each, a quarter of the time each.
    let got: Vec<f64> = [0.1, 0.24, 0.26, 0.6, 0.9]
        .map(|a| Shape::Stairs(4).at(a, 0.0))
        .into();
    assert_eq!(got, [0.0, 0.0, 0.25, 0.5, 0.75]);
}

#[test]
fn a_line_is_straight_along_the_faders_travel() {
    let t = Travel::Level { top: 12.0 };
    let c = curve(
        t,
        &[
            knot(0.0, t.to_pos(0.0), Shape::Linear),
            knot(1000.0, t.to_pos(-60.0), Shape::Linear),
        ],
    );
    let mut h = 0;
    assert_eq!(c.value(0.0, &mut h), 0.0);
    let mid = c.value(500.0, &mut h);
    assert!((mid - pos_to_db((0.75 + 0.03) / 2.0)).abs() < 1e-9, "{mid}");
    assert!((c.value(5000.0, &mut h) + 60.0).abs() < 1e-9);
    assert_eq!(c.value(-5.0, &mut h), 0.0, "before the first: as the first");
}

#[test]
fn two_points_on_one_place_are_a_jump() {
    let c = curve(
        Travel::Share,
        &[
            knot(0.0, 0.0, Shape::Linear),
            knot(100.0, 0.5, Shape::Linear),
            knot(100.0, 1.0, Shape::Linear),
            knot(200.0, 0.0, Shape::Linear),
        ],
    );
    let mut h = 0;
    assert!((c.pos(99.0, &mut h) - 0.495).abs() < 1e-9);
    assert_eq!(c.pos(100.0, &mut h), 1.0);
    assert_eq!(c.pos(150.0, &mut h), 0.5);
}

#[test]
fn values_and_travel_agree_for_every_setting_there_is() {
    let mut all = vec![
        Travel::Level { top: 12.0 },
        Travel::Level { top: 6.0 },
        Travel::Pan,
        Travel::Switch,
        Travel::Share,
    ];
    let specs = crate::CATALOG.iter().chain(crate::INSTRUMENTS);
    let specs = specs.chain(crate::MIDI_FX);
    all.extend(specs.flat_map(|s| s.params).map(Travel::Setting));
    for t in all {
        for i in 0..=200 {
            let p = f64::from(i) / 200.0;
            let v = t.from_pos(p);
            if t.is_stepped() {
                assert_eq!(t.from_pos(t.to_pos(v)), v, "{t:?} {p}");
            } else {
                assert!((t.to_pos(v) - p).abs() < 5e-3, "{t:?} {p} {v}");
            }
        }
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
            assert!((0.0..=1.0).contains(&t.to_pos(v)));
            assert!(!t.from_pos(v).is_nan());
        }
    }
    assert_eq!(pos_to_pan(0.5), 0.0);
    assert_eq!((pos_to_pan(0.0), pos_to_pan(1.0)), (-1.0, 1.0));
    assert!((pos_to_pan(pan_to_pos(0.3)) - 0.3).abs() < 1e-12);
    assert!(pos_to_pan(0.55) < 0.04, "more room near the centre");
}

#[test]
fn values_are_read_and_typed_the_way_people_say_them() {
    let level = Travel::Level { top: 12.0 };
    assert_eq!(
        (level.text(-6.0), level.text(-144.0)),
        ("-6.0 dB".into(), "-inf dB".into())
    );
    assert_eq!(
        (level.parse("-inf"), level.parse("99")),
        (Some(-144.0), Some(12.0))
    );
    assert_eq!(
        (Travel::Pan.parse("L30"), Travel::Pan.parse("c")),
        (Some(-0.3), Some(0.0))
    );
    assert_eq!(
        (Travel::Switch.parse("ON"), Travel::Switch.text(1.0)),
        (Some(1.0), "on".into())
    );
    assert_eq!(
        (Travel::Share.parse("40%"), Travel::Share.text(0.4)),
        (Some(0.4), "40.0%".into())
    );
    let noise = crate::spec("noise").unwrap().param("colour").unwrap().1;
    let noise = Travel::Setting(noise);
    assert_eq!(
        (noise.parse("pink"), noise.text(1.0)),
        (Some(1.0), "Pink".into())
    );
    for t in [level, Travel::Pan, Travel::Switch, Travel::Share, noise] {
        for bad in ["", "nan", "inf", "x", "Lx", "é", "1e999", "%", "cc"] {
            assert_eq!(t.parse(bad), None, "{t:?} {bad}");
        }
        let _ = t.text(f64::NAN);
    }
}

fn moving() -> LaneSet {
    let knot = |frame: f64, pos: f64, shape| Knot {
        frame,
        pos,
        shape,
        bend: 0.3,
        part: None,
    };
    let lane = |ks: Vec<Knot>| Arc::new(Curve::new(Travel::Share, ks).unwrap());
    LaneSet {
        rate: 48_000.0,
        hands: Default::default(),
        plugins: Vec::new(),
        lanes: vec![
            (
                3,
                lane(vec![
                    knot(100.0, 0.0, Shape::Stairs(7)),
                    knot(5_003.0, 1.0, Shape::Hold),
                    knot(9_000.0, 0.2, Shape::Linear),
                ]),
            ),
            (
                1,
                lane(vec![
                    knot(12_000.5, 0.4, Shape::Slow),
                    knot(13_000.0, 0.9, Shape::Hold),
                    knot(20_000.0, 0.1, Shape::Hold),
                ]),
            ),
        ],
    }
}

#[test]
fn a_plugins_lanes_say_the_same_in_blocks_of_any_size() {
    for rate in [48_000.0, 44_100.0, 96_000.0] {
        let set = moving();
        // What each setting is at every frame.
        let play = |block: usize, from: i64| {
            let mut r = LaneReader::new(rate);
            let mut now = [f32::NAN; 4];
            let mut out = Vec::new();
            let mut at = from;
            while at < 50_000 {
                let mut left = block.min((50_000 - at) as usize);
                while left > 0 {
                    r.step(&set, at, |i, v| now[i] = v);
                    let n = r.run(&set, at, left);
                    assert!((1..=left).contains(&n));
                    out.extend(std::iter::repeat_n((now[1], now[3]), n));
                    at += n as i64;
                    left -= n;
                }
            }
            out
        };
        // Said at every line, whether it moves or not.
        let mut slow = Vec::new();
        let mut r = LaneReader::new(rate);
        let mut now = [f32::NAN; 4];
        for at in 0..50_000 {
            if at % 32 == 0 {
                r.step(&set, at, |i, v| now[i] = v);
            }
            slow.push((now[1], now[3]));
        }
        for block in [1, 7, 32, 512, 2_048, 50_000] {
            assert_eq!(play(block, 0), slow, "{block} at {rate}");
        }
        assert_eq!(play(512, 12_345), slow[12_345..], "after a jump");
        assert_eq!(r.value(&set, 3), Some(0.2));
        assert_eq!(r.value(&set, 0), None);
        // Where nothing moves, whole blocks are played.
        assert_eq!(r.run(&set, 45_000, 4_096), 4_096);
    }
}

/// A plain list of numbers that come out the same every time.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn knots(&mut self, n: usize, odd: bool) -> Vec<Knot> {
        let mut at = 0.0;
        let strange = [f64::NAN, f64::INFINITY, -1e300, 1e300, 0.0];
        (0..n)
            .map(|_| {
                if self.roll() > 0.1 {
                    at += self.roll() * 3000.0;
                }
                let mut k = knot(at, self.roll(), SHAPES[(self.roll() * 8.0) as usize]);
                k.bend = self.roll() * 2.0 - 1.0;
                if self.roll() < 0.3 {
                    k.part = Part::new(k.shape, k.bend, self.roll() - 0.1, self.roll() + 0.1);
                }
                if odd && self.roll() < 0.2 {
                    let x = strange[(self.roll() * 5.0) as usize];
                    match (self.roll() * 3.0) as u8 {
                        0 => k.frame = x,
                        1 => k.pos = x,
                        _ => k.bend = x,
                    }
                }
                k
            })
            .collect()
    }
}

#[test]
fn a_look_finds_the_same_wherever_the_last_one_was() {
    let mut d = Dice(7);
    for round in 0..300 {
        let n = 1 + (d.roll() * 40.0) as usize;
        let Some(c) = Curve::new(Travel::Share, d.knots(n, round % 2 == 0)) else {
            continue;
        };
        let mut hint = (d.roll() * 99.0) as usize;
        for _ in 0..200 {
            let f = d.roll() * 70_000.0 - 1000.0;
            let v = c.pos(f, &mut hint);
            assert!((0.0..=1.0).contains(&v), "{v} at {f} in {c:?}");
            assert_eq!(v, c.pos(f, &mut 0));
            assert_eq!(v, c.pos(f, &mut usize::MAX.clone()));
        }
    }
    assert!(Curve::new(Travel::Share, []).is_none());
}

#[test]
fn lines_for_other_hosts_stay_close_to_the_curve() {
    let mut d = Dice(3);
    let freq = crate::CATALOG
        .iter()
        .flat_map(|s| s.params)
        .find(|p| p.law == Law::Log)
        .unwrap();
    for t in [
        Travel::Share,
        Travel::Setting(freq),
        Travel::Pan,
        Travel::Switch,
    ] {
        for _ in 0..60 {
            let c = Curve::new(t, d.knots(12, false)).unwrap();
            let lines = c.lines(0.002);
            assert!(lines.len() < 12 * 600, "{}", lines.len());
            assert!(lines.windows(2).all(|w| w[0].0 <= w[1].0));
            let mut h = 0;
            for w in lines
                .windows(2)
                .filter(|w| w[1].0 - w[0].0 > 3000.0 / 512.0)
            {
                for x in [0.1, 0.5, 0.9] {
                    let f = w[0].0 + (w[1].0 - w[0].0) * x;
                    let v = w[0].1 + (w[1].1 - w[0].1) * x;
                    let far = (t.to_pos(v) - c.pos(f, &mut h)).abs();
                    assert!(far < 0.02, "{t:?} at {f}: {far}");
                }
            }
        }
    }
    // Straight along a straight law is just the points.
    let c = curve(
        Travel::Share,
        &[knot(0.0, 0.0, Shape::Linear), knot(9.0, 1.0, Shape::Linear)],
    );
    assert_eq!(c.lines(0.001), [(0.0, 0.0), (9.0, 1.0)]);
}

/// The same for a plugin's settings, and those with no lane at all go back
/// to their own value after.
#[test]
fn a_hand_goes_before_a_plugins_lanes() {
    use crate::hands::{Hands, How, Key, Table};
    let hands = Arc::new(Hands::default());
    let comp = Key::of("7@1");
    let set = LaneSet {
        hands: Table(Some(hands.clone())),
        plugins: vec![(comp, 0, 8)],
        ..moving()
    };
    let mut r = LaneReader::new(48_000.0);
    let now = std::cell::RefCell::new([f32::NAN; 8]);
    let gone = std::cell::RefCell::new(Vec::new());
    let block = |r: &mut LaneReader, at: i64| {
        r.hold(&set, at, |i| gone.borrow_mut().push(i));
        let mut done = 0;
        while done < 512 {
            r.step(&set, at + done, |i, v| now.borrow_mut()[i] = v);
            done += r.run(&set, at + done, (512 - done) as usize) as i64;
        }
        let now = *now.borrow();
        for (i, v) in now.iter().enumerate() {
            assert!(r.value(&set, i).is_none_or(|x| x == *v), "{i}");
        }
        now
    };
    let lanes = block(&mut r, 9_216);
    let how = How::default();
    let a = hands.hold(comp.setting(3), how, (0.9, 0.9)).unwrap();
    let b = hands.hold(comp.setting(5), how, (0.4, 0.4)).unwrap();
    let held = block(&mut r, 9_728);
    assert_eq!((held[3], held[5], held[1]), (0.9, 0.4, lanes[1]));
    hands.move_to(a, (0.8, 0.8));
    assert_eq!(block(&mut r, 10_240)[3], 0.8);
    hands.let_go(a);
    hands.let_go(b);
    assert_eq!(block(&mut r, 10_752)[3], lanes[3], "the lane again");
    assert_eq!(*gone.borrow(), [5], "and the one without is told");
    let trims = How { trims: true, ..how };
    let t = hands.hold(comp.setting(3), trims, (0.25, 0.0)).unwrap();
    let up = block(&mut r, 11_264)[3];
    assert!((up - lanes[3] - 0.25).abs() < 1e-6, "{up}");
    hands.let_go(t);
}

#[test]
fn a_curve_cut_anywhere_is_the_same_curve_in_two_parts() {
    let mut d = Dice(11);
    for _ in 0..3_000 {
        let shape = SHAPES[(d.roll() * 4.0) as usize];
        let bend = if d.roll() < 0.3 {
            0.0
        } else {
            d.roll() * 2.0 - 1.0
        };
        let (y0, y1, cut) = (d.roll(), d.roll(), 1.0 + (d.roll() * 9_998.0).round());
        let k = |frame, pos, part| Knot {
            bend,
            part,
            ..knot(frame, pos, shape)
        };
        let whole = curve(Travel::Share, &[k(0.0, y0, None), k(10_000.0, y1, None)]);
        let at = cut / 10_000.0;
        let two = [
            k(0.0, y0, Part::new(shape, bend, 0.0, at)),
            k(cut, whole.pos(cut, &mut 0), Part::new(shape, bend, at, 1.0)),
            k(10_000.0, y1, None),
        ];
        let two = curve(Travel::Share, &two);
        for i in 0..=100 {
            let x = f64::from(i) * 100.0;
            let (a, b) = (whole.pos(x, &mut 0), two.pos(x, &mut 0));
            assert!(
                (a - b).abs() < 1e-6,
                "{shape:?} {bend} cut at {cut}: {a} is {b} at {x}"
            );
        }
        // What Tracktion gets of it goes the same way.
        let (f, v) = two.lines(1e-3).last().copied().unwrap();
        assert!(f == 10_000.0 && (v - y1).abs() < 1e-9);
    }
    // No part at all, and all of it, are the whole shape.
    for (a, b) in [
        (0.5, 0.5),
        (0.7, 0.2),
        (0.0, 1.0),
        (f64::NAN, 2.0),
        (-1.0, 9.0),
    ] {
        assert_eq!(Part::new(Shape::Fast, 0.0, a, b), None);
    }
}
