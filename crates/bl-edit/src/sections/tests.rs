//! M6's exit test for sections, and what they do at their edges.

use super::*;
use bl_model::{
    on_timeline, Clip, Fade, FadeShape, GainPoint, LanePoint, LaneTarget, LineShape, Meter,
    NewTake, NodeKind, Note, Recordings, Repeat, SongRange, TakePart, GRAINS_PER_QUARTER,
    TICKS_PER_QUARTER,
};

const BAR: i64 = 4 * TICKS_PER_QUARTER;

fn wave(q: f64, long: f64, p: &Project) -> Clip {
    let map = p.tempo_map();
    let start = map.sample(q);
    Clip {
        asset: "a".into(),
        start,
        length: map.sample(q + long) - start,
        offset: 4_000,
        ..Default::default()
    }
}

/// Every kind of thing a timeline can hold, with things across every edge of
/// the sections: an intro of 2 bars, a verse of 4 and a chorus of 4.
fn full_song() -> (Project, [SectionId; 3]) {
    let mut p = Project::new(Some(1)).unwrap();
    let gtr = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    let keys = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    let old = p.add_node(None, NodeKind::AudioTrack, "Old").unwrap();
    let bus = p.add_node(None, NodeKind::SummingStack, "Bus").unwrap();
    p.add_tempo(3 * BAR, 90.0, true).unwrap();
    p.add_tempo(8 * BAR, 140.0, false).unwrap();
    p.add_meter(8, Meter::new(3, 4).unwrap()).unwrap();

    let mut fades = wave(6.0, 5.0, &p);
    fades.fade_in = Fade::new(fades.length * 2 / 3, FadeShape::SCurve);
    fades.gain_points = (0..5)
        .map(|i| GainPoint {
            at: i * fades.length / 4,
            db: -2.0 * i as f64,
        })
        .collect();
    let mut cross = wave(10.0, 10.0, &p);
    cross.fade_in = Fade::new(5_000, FadeShape::Convex);
    let mut own = wave(20.5, 9.0, &p);
    own.own_time = Some(118.0);
    let mut looped = wave(25.0, 11.0, &p);
    looped.offset = 0;
    looped.repeat = Repeat {
        from: 0,
        length: looped.length / 5,
    };
    for c in [&fades, &cross, &own, &looped] {
        p.add_clip(gtr, c).unwrap();
    }
    p.add_clip(old, &wave(4.0, 30.0, &p)).unwrap();
    let mut notes = wave(5.0, 26.0, &p);
    notes.asset = String::new();
    notes.offset = 0;
    notes.notes = (0..40)
        .map(|i| Note::new(40 + i, i64::from(i) * 600, 1_500, 90))
        .collect::<Vec<_>>()
        .into();
    p.add_clip(keys, &notes).unwrap();
    let take = |q: f64| NewTake {
        name: "Take".into(),
        pass: 1,
        parts: vec![TakePart {
            clip: wave(q, 7.0, &p),
            lead: 0,
        }],
    };
    let new = Recordings {
        takes: vec![take(22.0), take(5.0)],
        ..Default::default()
    };
    p.add_recordings(gtr, &new).unwrap();
    p.add_insert(gtr, None, "utility", &[]).unwrap();
    let line = |vs: &[f64]| -> Vec<LanePoint> {
        let one = |(i, v): (usize, &f64)| LanePoint {
            shape: LineShape::ALL[i % 6],
            steps: if i % 6 == 5 { 7 } else { 0 },
            ..LanePoint::new((3 + 6 * i as i64) * GRAINS_PER_QUARTER, *v)
        };
        vs.iter().enumerate().map(one).collect()
    };
    let uid = p.snapshot().find(gtr).unwrap().inserts[0].uid.clone();
    let levels = line(&[-20.0, -3.0, -9.0, 0.0, -40.0, -6.0, 2.0, -1.0]);
    for (strip, target) in [
        (Strip::Node(gtr), LaneTarget::Fader),
        (Strip::Node(gtr), LaneTarget::plugin(&uid, "gain")),
        // Of a plugin that isn't there now.
        (Strip::Node(gtr), LaneTarget::plugin("9@9", "x")),
        (Strip::Node(old), LaneTarget::Fader),
        (Strip::Node(bus), LaneTarget::Fader),
        (Strip::Master, LaneTarget::Fader),
    ] {
        p.add_lane_points(strip, &target, &levels).unwrap();
    }
    let mutes = line(&[0.0, 1.0, 0.0, 1.0, 1.0, 0.0]);
    p.add_lane_points(keys, &LaneTarget::Mute, &mutes).unwrap();
    p.set_hidden(old, true).unwrap();
    p.set_frozen(old, Some(("frozen", 9_000_000))).unwrap();
    let range = |a: i64, b: i64| SongRange {
        from: a * GRAINS_PER_QUARTER,
        to: b * GRAINS_PER_QUARTER,
        on: true,
    };
    p.set_cycle(Some(range(8, 24))).unwrap();
    let ids = [("Intro", 0, 2), ("Verse", 2, 6), ("Chorus", 6, 10)].map(|(name, a, b)| {
        let map = p.tempo_map();
        let tick = |bar: i64| (map.bar_quarter(bar + 1) * TICKS_PER_QUARTER as f64).round() as i64;
        p.add_section(tick(a), tick(b), name, 1).unwrap()
    });
    (p, ids)
}

fn names(p: &Project) -> String {
    let all = p.sections();
    let bar = |t: i64| p.tempo_map().bar_beat(bl_model::quarters(t)).bar;
    let one = |s: &Section| format!("{} {}-{}", s.name, bar(s.from), bar(s.to));
    all.iter().map(one).collect::<Vec<_>>().join(", ")
}

#[test]
fn a_song_with_everything_on_its_timeline_is_the_same_after_a_section_goes_and_comes_back() {
    let (mut p, [intro, verse, chorus]) = full_song();
    let was = p.snapshot();
    assert_eq!(
        on_timeline(&was),
        OnTimeline::ALL,
        "this song has to have every kind there is"
    );
    let end = p.sections()[2].to;
    // Each to somewhere, and back to where it was.
    for (id, to, back) in [
        (&intro, 2, 0),
        (&verse, 2, 1),
        (&chorus, 0, 2),
        (&intro, 1, 0),
    ] {
        let all = p.sections();
        let place = |n: usize, all: &[Section]| all.get(n).map_or(end, |s| s.from);
        let done = move_section(&mut p, id, if to == 2 { end } else { place(to, &all) });
        let done = done.unwrap();
        if done.still {
            continue;
        }
        assert_ne!(p.snapshot(), was);
        assert_eq!(done.thawed.len(), 1, "the frozen track no longer fits");
        let all = p.sections();
        let now = all.iter().position(|s| s.id == *id).unwrap();
        // In front of what follows it when all's in order.
        let next = if now > back { back } else { back + 1 };
        move_section(&mut p, id, place(next, &all)).unwrap();
        assert_eq!(names(&p), "Intro 1-3, Verse 3-7, Chorus 7-11");
        assert_eq!(p.snapshot(), was, "moving {id} and back");
        let s = p.snapshot();
        let (_, old) = s.walk().into_iter().find(|n| n.1.hidden).unwrap();
        assert!(is_fresh(&s, old), "its freeze fits again");
    }
}

#[test]
fn moving_a_section_is_one_undo_step() {
    let (mut p, [intro, _, chorus]) = full_song();
    let was = p.snapshot();
    move_section(&mut p, &chorus, 0).unwrap();
    assert_eq!(names(&p), "Chorus 1-5, Intro 5-7, Verse 7-11");
    let now = p.snapshot();
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
    p.redo().unwrap();
    assert_eq!(p.snapshot(), now);
    p.undo().unwrap();
    duplicate_section(&mut p, &intro).unwrap();
    assert_eq!(names(&p), "Intro 1-3, Intro 3-5, Verse 5-9, Chorus 9-13");
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
    delete_section(&mut p, &intro).unwrap();
    assert_eq!(names(&p), "Verse 1-5, Chorus 5-9");
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
    let new = insert_section(&mut p, 2 * BAR, BAR, "Break").unwrap();
    assert_eq!(names(&p), "Intro 1-3, Break 3-4, Verse 4-8, Chorus 8-12");
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
    p.redo().unwrap();
    delete_section(&mut p, &new.section.unwrap()).unwrap();
    assert_eq!(p.snapshot(), was, "empty time put in and taken out again");
}

#[test]
fn a_section_doesnt_go_into_another_or_out_of_the_song() {
    let (mut p, [intro, verse, _]) = full_song();
    let was = p.snapshot();
    let why = move_section(&mut p, &intro, 3 * BAR)
        .unwrap_err()
        .to_string();
    assert!(why.contains("in the middle of \"Verse\""), "{why}");
    assert!(insert_section(&mut p, 3 * BAR, BAR, "x").is_err());
    assert!(insert_section(&mut p, 0, 0, "x").is_err());
    assert!(insert_section(&mut p, 0, i64::MAX, "x").is_err());
    assert!(insert_section(&mut p, -1, BAR, "x").is_err());
    for to in [-1, i64::MIN, i64::MAX] {
        assert!(move_section(&mut p, &verse, to).is_err());
    }
    let gone = SectionId("none".into());
    assert!(move_section(&mut p, &gone, 0).is_err());
    assert!(delete_section(&mut p, &gone).is_err());
    // Where it is already nothing happens, and there's nothing to undo.
    for to in [2 * BAR, 2 * BAR + 7] {
        assert!(move_section(&mut p, &verse, to).unwrap().still);
    }
    assert_eq!(p.snapshot(), was);
}

#[test]
fn an_empty_section_makes_room_and_changes_nothing_else() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
    p.add_clip(t, &wave(0.0, 8.0, &p)).unwrap();
    insert_section(&mut p, 0, BAR, "Intro").unwrap();
    let s = p.snapshot();
    assert_eq!(s.roots[0].clips.len(), 1);
    assert_eq!(s.roots[0].clips[0].start, 96_000);
    assert_eq!(s.sections[0].name, "Intro");
}

#[test]
fn a_new_section_takes_the_colour_of_its_name_or_one_thats_free() {
    let s = |name: &str, colour| Section {
        name: name.into(),
        colour,
        ..Default::default()
    };
    let all = [s("Verse", 1), s("Chorus", 2), s("", 5)];
    assert_eq!(next_colour(&all, "chorus "), 2);
    assert_eq!(next_colour(&all, "Bridge"), 3);
    assert_eq!(next_colour(&all, ""), 3);
    assert_eq!(next_colour(&[], "A"), 1);
    let every: Vec<_> = (1..=6).map(|c| s("x", c)).collect();
    assert_eq!(next_colour(&every, "y"), 1);
}

#[test]
fn a_dragged_section_lands_on_a_bar_or_beside_another_one() {
    let map = TempoMap::new(48_000, vec![], vec![]);
    let one = |id: &str, a: i64, b: i64| Section {
        id: SectionId(id.into()),
        from: a * BAR,
        to: b * BAR,
        ..Default::default()
    };
    let all = [one("a", 0, 4), one("b", 4, 8), one("c", 12, 16)];
    let land = |id: &str, bars: f64| {
        let at = landing(
            &all,
            &SectionId(id.into()),
            (bars * BAR as f64) as i64,
            &map,
        );
        at.map(|t| t / BAR)
    };
    assert_eq!(land("c", 5.0), Some(4), "the nearer end of what's there");
    assert_eq!(land("c", 7.0), Some(8));
    assert_eq!(land("c", 9.6), Some(10), "a bar with nothing on it");
    assert_eq!(land("c", 13.0), None);
    assert_eq!(land("a", 4.9), None, "right after itself is where it is");
    assert_eq!(land("a", 30.2), Some(30));
    assert_eq!(land("gone", 3.0), None);

    let free = |bar: i64| {
        let (a, b) = room(&all, bar * BAR + 7, &map);
        (a / BAR, b / BAR)
    };
    assert_eq!(free(0), (8, 12), "after what's there, up to what's next");
    assert_eq!(free(9), (9, 12));
    assert_eq!(free(20), (20, 28));
    assert_eq!(new_name(&all), "Section 1");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 48, ..Default::default() })]

    /// The song with everything in it, cut up anywhere there's a bar.
    #[test]
    fn whatever_is_moved_and_moved_back_leaves_that_song_as_it_was(
        moves in proptest::collection::vec((0i64..12, 1i64..6, 0i64..16), 1..4),
    ) {
        let (mut p, ids) = full_song();
        for id in &ids {
            p.remove_section(id).unwrap();
        }
        let was = p.snapshot();
        let mut then = Vec::new();
        for (a, long, d) in moves {
            let map = p.tempo_map();
            let bar = |b: i64| (map.bar_quarter(b + 1) * TICKS_PER_QUARTER as f64).round() as i64;
            let (a, b, d) = (bar(a), bar(a + long), bar(d));
            if d >= a && d <= b {
                continue;
            }
            let old = |from, to| Block::Old { from, to };
            let go = |a, b, d| if d > b {
                [old(0, a), old(b, d), old(a, b), old(d, Block::END)]
            } else {
                [old(0, d), old(a, b), old(d, a), old(b, Block::END)]
            };
            arrange(&mut p, &go(a, b, d)).unwrap();
            let long = b - a;
            then.push(if d > b { go(d - long, d, a) } else { go(d, d + long, b) });
        }
        for blocks in then.iter().rev() {
            arrange(&mut p, blocks).unwrap();
        }
        let now = p.snapshot();
        if now != was {
            // Only what's different: the whole song says too much.
            let (a, b) = (format!("{was:#?}"), format!("{now:#?}"));
            let (a, b): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
            let n = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
            let some = |x: &[&str]| x[n.saturating_sub(12)..(n + 12).min(x.len())].join("\n");
            proptest::prop_assert!(false, "it was\n{}\nand is\n{}", some(&a), some(&b));
        }
    }
}
