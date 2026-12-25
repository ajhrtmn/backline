use super::*;
use crate::{Insert, GRAINS_PER_QUARTER};
use proptest::prelude::*;

const Q: i64 = GRAINS_PER_QUARTER;

fn song() -> (Project, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    (p, t)
}

fn lane(p: &Project, t: NodeId, target: &LaneTarget) -> Lane {
    let s = p.snapshot();
    find_lane(&s.find(t).unwrap().lanes, target)
        .unwrap()
        .clone()
}

fn places(l: &Lane) -> Vec<(i64, f64)> {
    l.points.iter().map(|p| (p.at / Q, p.value)).collect()
}

fn at(quarter: i64, value: f64) -> LanePoint {
    LanePoint::new(quarter * Q, value)
}

#[test]
fn points_are_drawn_moved_and_deleted_each_as_one_undo_step() {
    let (mut p, t) = song();
    let f = LaneTarget::Fader;
    let ids = p
        .add_lane_points(t, &f, &[at(8, -12.0), at(0, 0.0), at(4, -6.0)])
        .unwrap();
    assert_eq!(places(&lane(&p, t, &f)), [(0, 0.0), (4, -6.0), (8, -12.0)]);
    // One on a place that has one takes it over.
    p.add_lane_points(t, &f, &[at(4, -3.0)]).unwrap();
    assert_eq!(places(&lane(&p, t, &f)), [(0, 0.0), (4, -3.0), (8, -12.0)]);
    // Moved onto another, too.
    let moved = LanePoint {
        id: ids[0].clone(),
        shape: LineShape::Hold,
        ..at(4, -20.0)
    };
    p.edit_lane_points(t, &f, &[moved]).unwrap();
    assert_eq!(places(&lane(&p, t, &f)), [(0, 0.0), (4, -20.0)]);
    assert_eq!(lane(&p, t, &f).points[1].shape, LineShape::Hold);
    // Drawn over: only what's inside goes.
    p.draw_lane(t, &f, (Q, 6 * Q), &[at(2, 1.0), at(6, 2.0)])
        .unwrap();
    assert_eq!(places(&lane(&p, t, &f)), [(0, 0.0), (2, 1.0), (6, 2.0)]);
    let first = lane(&p, t, &f).points[0].id.clone();
    assert_eq!(p.remove_lane_points(t, &f, &[first]).unwrap(), 1);
    assert_eq!(places(&lane(&p, t, &f)), [(2, 1.0), (6, 2.0)]);
    p.remove_lane(t, &f).unwrap();
    assert!(p.snapshot().find(t).unwrap().lanes.is_empty());
    for want in [
        vec![(2, 1.0), (6, 2.0)],
        vec![(0, 0.0), (2, 1.0), (6, 2.0)],
        vec![(0, 0.0), (4, -20.0)],
        vec![(0, 0.0), (4, -3.0), (8, -12.0)],
        vec![(0, 0.0), (4, -6.0), (8, -12.0)],
    ] {
        assert!(p.undo().unwrap());
        assert_eq!(places(&lane(&p, t, &f)), want);
    }
    p.undo().unwrap();
    assert!(p.snapshot().find(t).unwrap().lanes.is_empty());
}

#[test]
fn a_lane_is_saved_and_a_song_without_any_reads_as_before() {
    let (mut p, t) = song();
    let before = p.snapshot();
    assert!(before.find(t).unwrap().lanes.is_empty() && before.master_lanes.is_empty());
    let targets = [
        LaneTarget::Pan,
        LaneTarget::Mute,
        LaneTarget::Send(t),
        LaneTarget::plugin("7@1", "odd/param id"),
    ];
    for x in &targets {
        assert_eq!(LaneTarget::parse(&x.to_string()).as_ref(), Some(x));
        p.add_lane_points(t, x, &[at(1, 1.0)]).unwrap();
    }
    p.add_lane_points(Strip::Master, &LaneTarget::Fader, &[at(3, -9.0)])
        .unwrap();
    assert!(p.add_lane(t, &LaneTarget::Fader).unwrap());
    assert!(!p.add_lane(t, &LaneTarget::Fader).unwrap(), "there already");
    p.set_lane_off(t, &LaneTarget::Pan, true).unwrap();
    let s = p.snapshot();
    let again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    assert_eq!(again.snapshot(), s);
    assert_eq!(s.master_lanes[0].points[0].value, -9.0);
    let n = s.find(t).unwrap();
    assert_eq!(n.lanes.len(), 5);
    assert_eq!(*n.lanes, *p.lanes_of(t).unwrap());
    let plays: Vec<bool> = n.lanes.iter().map(Lane::plays).collect();
    // Fader has no points, pan is off.
    assert_eq!(plays, [false, false, true, true, true]);
}

#[test]
fn two_people_drawing_in_one_lane_keep_all_their_points() {
    let (mut a, t) = song();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    let f = LaneTarget::Fader;
    // Each makes the lane before hearing of the other's.
    a.add_lane_points(t, &f, &[at(0, 0.0), at(4, -4.0)])
        .unwrap();
    b.add_lane_points(t, &f, &[at(2, -2.0), at(4, -5.0)])
        .unwrap();
    b.set_lane_off(t, &f, true).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    b.import(&a.export_updates().unwrap()).unwrap();
    assert_eq!(a.snapshot(), b.snapshot());
    let l = lane(&a, t, &f);
    assert_eq!(l.points.len(), 4);
    assert!(!l.off, "one of them wants it on");
    assert_eq!(a.snapshot().find(t).unwrap().lanes.len(), 1);
    // It's one lane to edit: either's points, off, and gone.
    let last = l.points[3].clone();
    let moved = LanePoint { at: 9 * Q, ..last };
    a.edit_lane_points(t, &f, &[moved]).unwrap();
    assert_eq!(lane(&a, t, &f).points[3].at, 9 * Q);
    a.set_lane_off(t, &f, true).unwrap();
    assert!(lane(&a, t, &f).off);
    a.add_lane_points(t, &f, &[at(4, 1.0)]).unwrap();
    assert_eq!(lane(&a, t, &f).points.len(), 4);
    a.remove_lane(t, &f).unwrap();
    assert!(a.snapshot().find(t).unwrap().lanes.is_empty());
}

#[test]
fn what_makes_no_sense_is_refused_and_changes_nothing() {
    let (mut p, t) = song();
    let folder = p.add_node(None, NodeKind::FolderStack, "All").unwrap();
    let f = LaneTarget::Fader;
    p.add_lane_points(t, &f, &[at(0, 0.0)]).unwrap();
    let was = p.snapshot();
    let mut bend = at(1, 0.0);
    bend.bend = f64::NAN;
    for bad in [at(1, f64::NAN), at(1, f64::INFINITY), at(-1, 0.0), bend] {
        assert!(p.add_lane_points(t, &f, &[at(2, 0.0), bad]).is_err());
    }
    let late = LanePoint::new(MAX_LANE_PLACE + 1, 0.0);
    assert!(p.add_lane_points(t, &f, &[late]).is_err());
    assert!(p.add_lane_points(t, &f, &[at(1, 0.0), at(1, 1.0)]).is_err());
    assert!(p.edit_lane_points(t, &f, &[at(1, 0.0)]).is_err());
    assert!(p.add_lane(folder, &f).is_err(), "no sound of its own");
    assert!(p.add_lane(Strip::Master, &LaneTarget::Pan).is_err());
    assert!(p.remove_lane(t, &LaneTarget::Pan).is_err());
    assert!(p.set_lane_off(t, &LaneTarget::Pan, true).is_err());
    assert_eq!(p.snapshot(), was);
    // Too much of a value is as much as there can be.
    p.add_lane_points(t, &f, &[at(1, 99.0), at(2, -1e300)])
        .unwrap();
    let l = lane(&p, t, &f);
    assert_eq!((l.points[1].value, l.points[2].value), (12.0, -144.0));
    p.add_lane_points(t, &LaneTarget::Mute, &[at(1, 0.7)])
        .unwrap();
    assert_eq!(lane(&p, t, &LaneTarget::Mute).points[0].value, 1.0);
}

#[test]
fn a_full_lane_takes_no_more_but_can_be_changed() {
    let (mut p, t) = song();
    let f = LaneTarget::Pan;
    let many: Vec<LanePoint> = (0..MAX_LANE_POINTS as i64)
        .map(|i| LanePoint::new(i * 1000, 0.5))
        .collect();
    let ids = p.add_lane_points(t, &f, &many).unwrap();
    assert_eq!(lane(&p, t, &f).points.len(), MAX_LANE_POINTS);
    assert!(p.add_lane_points(t, &f, &[LanePoint::new(1, 0.0)]).is_err());
    p.add_lane_points(t, &f, &[LanePoint::new(1000, 0.0)])
        .unwrap();
    p.remove_lane_points(t, &f, &ids[..10]).unwrap();
    p.add_lane_points(t, &f, &[LanePoint::new(1, 0.0)]).unwrap();
    assert!(p.undo().unwrap() && p.undo().unwrap() && p.undo().unwrap());
    assert_eq!(lane(&p, t, &f).points.len(), MAX_LANE_POINTS);
}

#[test]
fn stairs_remember_how_many_steps_they_have_and_nothing_else_does() {
    let (mut p, t) = song();
    let f = LaneTarget::Fader;
    let point = |q, shape, steps| LanePoint {
        shape,
        steps,
        ..at(q, 0.0)
    };
    let stairs = LineShape::Stairs;
    let new = [
        point(0, stairs, 0),
        point(1, stairs, 1),
        point(2, stairs, 7),
        point(3, stairs, 255),
        point(4, LineShape::Fast, 7),
    ];
    p.add_lane_points(t, &f, &new).unwrap();
    let steps =
        |p: &Project| -> Vec<u8> { lane(p, t, &f).points.iter().map(|p| p.steps).collect() };
    assert_eq!(steps(&p), [4, 2, 7, MAX_STAIRS, 0]);
    let again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    assert_eq!(steps(&again), steps(&p));
    for s in LineShape::ALL {
        assert_eq!(LineShape::parse(s.as_str()), Some(s));
    }
}

#[test]
fn a_lane_waits_for_its_plugin() {
    let (mut p, t) = song();
    p.add_insert(t, None, "utility", &[]).unwrap();
    let uid = |p: &Project| {
        let s = p.snapshot();
        let ins: Vec<Insert> = s.find(t).unwrap().inserts.clone();
        ins.first().map(|i| i.uid.clone())
    };
    let target = LaneTarget::plugin(&uid(&p).unwrap(), "gain");
    p.add_lane_points(t, &target, &[at(0, -3.0)]).unwrap();
    p.remove_insert(t, 0).unwrap();
    assert_eq!(lane(&p, t, &target).points.len(), 1, "kept");
    p.undo().unwrap();
    assert_eq!(LaneTarget::plugin(&uid(&p).unwrap(), "gain"), target);
}

/// Whatever a damaged or hostile song has in a lane.
#[test]
fn damaged_lanes_read_as_something_sane() {
    let (p, t) = song();
    let m = p.meta(t).unwrap();
    let put = |key: &str, target: &str| {
        let l = m.insert_container(key, LoroMap::new()).unwrap();
        l.insert("target", target).unwrap();
        l.insert_container("points", LoroMap::new()).unwrap()
    };
    let points = put("auto/a", "fader");
    let list = |v: Vec<LoroValue>| LoroValue::List(v.into());
    let (i, d) = (LoroValue::I64, LoroValue::Double);
    for (k, v) in [
        ("nan", list(vec![i(1), d(f64::NAN)])),
        ("inf", list(vec![d(f64::INFINITY), d(0.0)])),
        ("short", list(vec![i(1)])),
        ("empty", list(vec![])),
        ("word", LoroValue::String("x".into())),
        ("odd", list(vec![d(2.5), i(99), i(77), d(-9.0)])),
        ("early", list(vec![i(i64::MIN), d(-1e300), i(-4)])),
        ("late", list(vec![i(i64::MAX), i(0), i(4), i(1)])),
        ("", list(vec![i(1), d(0.0)])),
    ] {
        points.insert(k, v).unwrap();
    }
    points
        .insert(&"x".repeat(65), list(vec![i(1), i(1)]))
        .unwrap();
    for (k, target) in [
        ("b", "send/nowhere"),
        ("c", "plugin//x"),
        ("d", "plugin/x"),
        ("e", ""),
    ] {
        put(&format!("auto/{k}"), target);
    }
    m.insert("auto/f", 3).unwrap();
    m.insert_container("auto/g", LoroMap::new()).unwrap();
    let s = p.snapshot();
    let lanes = &s.find(t).unwrap().lanes;
    assert_eq!(lanes.len(), 1);
    let got: Vec<(i64, f64, f64)> = lanes[0]
        .points
        .iter()
        .map(|p| (p.at, p.value, p.bend))
        .collect();
    assert_eq!(
        got,
        [
            (0, -144.0, 0.0),
            (2, 12.0, -1.0),
            (MAX_LANE_PLACE, 0.0, 1.0)
        ]
    );
}

/// Only what changed is read again: a fader leaves the lanes alone, a point
/// the other lanes, the takes and the clips.
#[test]
fn an_edit_shares_what_it_didnt_touch() {
    let (mut p, t) = song();
    let (f, pan) = (LaneTarget::Fader, LaneTarget::Pan);
    p.add_lane_points(t, &f, &[at(0, 0.0)]).unwrap();
    p.add_lane_points(t, &pan, &[at(0, 0.0)]).unwrap();
    let a = p.snapshot();
    p.set_fader_db(t, -3.0).unwrap();
    let b = p.snapshot();
    let (a, b) = (a.find(t).unwrap(), b.find(t).unwrap());
    assert!(Arc::ptr_eq(&a.lanes, &b.lanes));
    p.add_lane_points(t, &f, &[at(1, 0.0)]).unwrap();
    let c = p.snapshot();
    let c = c.find(t).unwrap();
    assert_eq!(c.lanes[0].points.len(), 2);
    assert!(Arc::ptr_eq(&b.lanes[1].points, &c.lanes[1].points));
    assert!(Arc::ptr_eq(&b.takes, &c.takes) || c.takes.is_empty());
}

#[derive(Debug, Clone)]
enum Do {
    Add(u8, Vec<(i64, f64)>),
    Draw(u8, i64, i64, Vec<(i64, f64)>),
    Move(u8, usize, i64, f64),
    Remove(u8, usize),
    /// Two lanes at once, this many points and more: kept packed.
    Write(u8, i64, usize),
    Gone(u8),
    Off(u8, bool),
    Fader(f64),
    Undo,
    Redo,
    Swap,
}

fn any_do() -> impl Strategy<Value = Do> {
    let value = prop_oneof![8 => -200.0f64..200.0, 1 => Just(f64::NAN), 1 => Just(f64::MAX)];
    let points = prop::collection::vec((-1i64..20, value.clone()), 0..5);
    let lane = 0u8..4;
    prop_oneof![
        4 => (lane.clone(), points.clone()).prop_map(|(l, p)| Do::Add(l, p)),
        2 => (lane.clone(), -1i64..20, -1i64..20, points).prop_map(|(l, a, b, p)| Do::Draw(l, a, b, p)),
        3 => (lane.clone(), 0usize..9, 0i64..20, value).prop_map(|(l, i, a, v)| Do::Move(l, i, a, v)),
        2 => (lane.clone(), 0usize..9).prop_map(|(l, i)| Do::Remove(l, i)),
        2 => (lane.clone(), 0i64..20, 0usize..200).prop_map(|(l, a, n)| Do::Write(l, a, n)),
        1 => lane.clone().prop_map(Do::Gone),
        1 => (lane, any::<bool>()).prop_map(|(l, o)| Do::Off(l, o)),
        1 => (-60.0f64..6.0).prop_map(Do::Fader),
        2 => Just(Do::Undo),
        1 => Just(Do::Redo),
        1 => Just(Do::Swap),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Random edits by two people who hear from each other now and then:
    /// points stay in order and in range, one person's never share a place,
    /// the kept snapshot is what's stored, and both end with the same song.
    #[test]
    fn lanes_stay_sound_whatever_is_done(steps in prop::collection::vec((any::<bool>(), any_do()), 1..40)) {
        let (mut a, t) = song();
        a.add_insert(t, None, "utility", &[]).unwrap();
        a.forget_undo();
        let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
        let targets = [LaneTarget::Fader, LaneTarget::Pan, LaneTarget::Mute, LaneTarget::plugin("x", "y")];
        let mut met = false;
        let last = steps.len() - 1;
        for (n, (first, d)) in steps.into_iter().enumerate() {
            if matches!(d, Do::Swap) {
                a.import(&b.export_updates().unwrap()).unwrap();
                b.import(&a.export_updates().unwrap()).unwrap();
                met = true;
                prop_assert_eq!(a.snapshot(), b.snapshot());
                continue;
            }
            let p = if first { &mut a } else { &mut b };
            let pts = |v: &[(i64, f64)]| v.iter().map(|(q, v)| at(*q, *v)).collect::<Vec<_>>();
            let nth = |p: &Project, l: u8, i: usize| {
                let s = p.snapshot();
                let lane = find_lane(&s.find(t)?.lanes, &targets[usize::from(l)])?.clone();
                (!lane.points.is_empty()).then(|| lane.points[i % lane.points.len()].clone())
            };
            match d {
                Do::Add(l, v) => { let _ = p.add_lane_points(t, &targets[usize::from(l)], &pts(&v)); }
                Do::Draw(l, x, y, v) => { let _ = p.draw_lane(t, &targets[usize::from(l)], (x * Q, y * Q), &pts(&v)); }
                Do::Write(l, q, n) => {
                    let point = |i: usize| LanePoint {
                        shape: LineShape::ALL[i % 6],
                        bend: (i % 5) as f64 / 5.0,
                        part: i.is_multiple_of(4).then_some([0.1, 0.7]),
                        ..LanePoint::new(q * Q + i as i64 * 77_777, (i % 9) as f64)
                    };
                    let points: Vec<_> = (0..n).map(point).collect();
                    let span = |points| WrittenSpan { from: q * Q, to: (q + 3) * Q, points };
                    let one = |l: u8, points| Written {
                        strip: t.into(),
                        target: targets[usize::from(l)].clone(),
                        spans: vec![span(points)],
                    };
                    let half = points[..n / 2].to_vec();
                    let _ = p.write_lanes(&[one(l, points), one((l + 1) % 4, half)]);
                }
                Do::Move(l, i, q, value) => if let Some(was) = nth(p, l, i) {
                    let _ = p.edit_lane_points(t, &targets[usize::from(l)], &[LanePoint { at: q * Q, value, ..was }]);
                },
                Do::Remove(l, i) => if let Some(was) = nth(p, l, i) {
                    prop_assert_eq!(p.remove_lane_points(t, &targets[usize::from(l)], &[was.id]).unwrap(), 1);
                },
                Do::Gone(l) => { let _ = p.remove_lane(t, &targets[usize::from(l)]); }
                Do::Off(l, off) => { let _ = p.set_lane_off(t, &targets[usize::from(l)], off); }
                Do::Fader(db) => p.set_fader_db(t, db).unwrap(),
                Do::Undo => { let _ = p.undo(); }
                Do::Redo => { let _ = p.redo(); }
                Do::Swap => {}
            }
            let s = p.snapshot();
            // Reading it back is nearly all of the time this takes.
            if n % 8 == 0 || n == last {
                let fresh = Project::load(&p.save().unwrap(), Some(9)).unwrap();
                prop_assert_eq!(&fresh.snapshot(), &s, "what's kept isn't what's stored");
            }
            for l in s.find(t).unwrap().lanes.iter() {
                for w in l.points.windows(2) {
                    prop_assert!(w[0].at < w[1].at || (met && w[0].at == w[1].at));
                }
                prop_assert!(l.points.iter().all(|x| x.value == l.target.in_range(x.value)));
            }
        }
    }
}
