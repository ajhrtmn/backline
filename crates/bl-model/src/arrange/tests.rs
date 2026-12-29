//! Stretches of a song moved, copied, left out and put in.

use super::*;
use crate::{
    Clip, Fade, FadeShape, GainPoint, NewTake, NodeId, NodeKind, Note, Recordings, Repeat,
    SectionEdit, TakePart,
};
use proptest::prelude::*;

const BAR: i64 = 3_840;

fn old(from: i64, to: i64) -> Block {
    Block::Old { from, to }
}

/// `[a, b)` before what's at `d` now.
fn moved(a: i64, b: i64, d: i64) -> Vec<Block> {
    if d >= b {
        vec![old(0, a), old(b, d), old(a, b), old(d, Block::END)]
    } else {
        vec![old(0, d), old(a, b), old(d, a), old(b, Block::END)]
    }
}

/// The move that undoes that one.
fn back(a: i64, b: i64, d: i64) -> Vec<Block> {
    if d >= b {
        moved(d - (b - a), d, a)
    } else {
        moved(d, d + (b - a), b)
    }
}

/// All of it but lanes, which need someone who knows their settings.
fn put(p: &mut Project, blocks: &[Block]) -> Result<Arrangement> {
    let a = p.arrangement(blocks)?;
    p.arrange(&a, |p| {
        for kind in OnTimeline::ALL {
            match kind {
                OnTimeline::Clips => {
                    p.arrange_clips(&a)?;
                }
                OnTimeline::Takes => {
                    p.arrange_takes(&a)?;
                }
                OnTimeline::Tempo => p.arrange_tempo(&a)?,
                OnTimeline::Meters => p.arrange_meters(&a)?,
                OnTimeline::Sections => p.arrange_sections(&a)?,
                OnTimeline::Lanes | OnTimeline::Ranges | OnTimeline::Freezes => {}
            }
        }
        Ok(())
    })?;
    Ok(a)
}

fn song() -> (Project, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
    (p, t)
}

fn audio(start: i64, length: i64) -> Clip {
    Clip {
        asset: "a".into(),
        start,
        length,
        offset: 1_000,
        ..Default::default()
    }
}

fn places(p: &Project) -> String {
    let s = p.snapshot();
    let one = |c: &Clip| format!("{}+{}@{}", c.start, c.length, c.offset);
    let mut all: Vec<&Clip> = s.roots[0].clips.iter().collect();
    all.sort_by_key(|c| c.start);
    all.into_iter().map(one).collect::<Vec<_>>().join(" ")
}

/// A bar at 120 in samples.
const B: i64 = 96_000;

#[test]
fn a_stretch_moves_with_its_clips_and_the_rest_closes_up() {
    let (mut p, t) = song();
    for bar in 0..4 {
        p.add_clip(t, &audio(bar * B + 10, 500 + bar)).unwrap();
    }
    let was = p.snapshot();
    // Bar 2 goes to before bar 4.
    put(&mut p, &moved(BAR, 2 * BAR, 3 * BAR)).unwrap();
    let now = format!(
        "10+500@1000 {}+502@1000 {}+501@1000 {}+503@1000",
        B + 10,
        2 * B + 10,
        3 * B + 10
    );
    assert_eq!(places(&p), now);
    put(&mut p, &back(BAR, 2 * BAR, 3 * BAR)).unwrap();
    assert_eq!(p.snapshot(), was);
    p.undo().unwrap();
    assert_eq!(places(&p), now, "each is one undo step");
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
}

#[test]
fn a_clip_across_an_edge_is_cut_there_and_heals_when_its_put_back() {
    let (mut p, t) = song();
    let mut c = audio(B / 2, 2 * B);
    c.fade_in = Fade::new(B, FadeShape::SCurve);
    c.fade_out = Fade::new(B / 4, FadeShape::Linear);
    c.gain_points = vec![
        GainPoint { at: 5, db: 1.0 },
        GainPoint { at: B, db: -3.0 },
        GainPoint {
            at: B + 9,
            db: -6.0,
        },
    ];
    p.add_clip(t, &c).unwrap();
    let was = p.snapshot();
    put(&mut p, &moved(BAR, 2 * BAR, 4 * BAR)).unwrap();
    assert_eq!(p.snapshot().roots[0].clips.len(), 3);
    assert!(p.snapshot().roots[0]
        .clips
        .iter()
        .any(|x| x.id == was.roots[0].clips[0].id));
    put(&mut p, &back(BAR, 2 * BAR, 4 * BAR)).unwrap();
    assert_eq!(p.snapshot(), was);
}

#[test]
fn a_loop_whose_ends_met_meanwhile_heals_to_the_loop_it_was() {
    let (mut p, t) = song();
    let mut c = audio(296_125, 144_000);
    c.offset = 0;
    c.repeat = Repeat {
        from: 0,
        length: 48_000,
    };
    p.add_clip(t, &c).unwrap();
    let was = p.snapshot();
    let (a, b) = (13 * 960, 17 * 960);
    put(&mut p, &moved(a, b, 0)).unwrap();
    // What came before the section now runs on in what came after it: the
    // same loop, two beats on.
    assert_eq!(p.snapshot().roots[0].clips.len(), 2);
    put(&mut p, &back(a, b, 0)).unwrap();
    assert_eq!(p.snapshot(), was);
}

#[test]
fn a_cut_you_made_yourself_stays_cut() {
    let (mut p, t) = song();
    let c = p.add_clip(t, &audio(0, 2 * B)).unwrap();
    p.split_clip(&c, B).unwrap();
    let was = p.snapshot();
    put(&mut p, &moved(BAR, 2 * BAR, 4 * BAR)).unwrap();
    put(&mut p, &back(BAR, 2 * BAR, 4 * BAR)).unwrap();
    assert_eq!(p.snapshot(), was);
    assert_eq!(was.roots[0].clips.len(), 2);
}

#[test]
fn a_part_that_was_changed_since_doesnt_heal_over_the_change() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, 2 * B)).unwrap();
    put(&mut p, &moved(BAR, 2 * BAR, 4 * BAR)).unwrap();
    let s = p.snapshot();
    let part = s.roots[0].clips.iter().find(|c| c.start > B).unwrap();
    p.set_clip_gain(&part.id, -6.0).unwrap();
    put(&mut p, &back(BAR, 2 * BAR, 4 * BAR)).unwrap();
    assert_eq!(places(&p), format!("0+{B}@1000 {B}+{B}@{}", B + 1_000));
}

#[test]
fn a_clip_that_only_just_reaches_past_an_edge_isnt_cut_to_a_splinter() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, B + 20)).unwrap();
    p.add_clip(t, &audio(2 * B - 20, B)).unwrap();
    put(&mut p, &moved(BAR, 2 * BAR, 4 * BAR)).unwrap();
    assert_eq!(p.snapshot().roots[0].clips.len(), 2);
    assert_eq!(places(&p), format!("0+{}@1000 {}+{B}@1000", B + 20, B - 20));
}

#[test]
fn a_copy_has_everything_and_ids_of_its_own() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(10, B)).unwrap();
    p.add_section(0, BAR, "A", 2).unwrap();
    p.add_tempo(BAR / 2, 90.0, true).unwrap();
    p.add_tempo(BAR, 120.0, false).unwrap();
    put(&mut p, &[old(0, BAR), old(0, BAR), old(BAR, Block::END)]).unwrap();
    let s = p.snapshot();
    assert_eq!(s.sections.len(), 2);
    assert_eq!((s.sections[1].from, s.sections[1].to), (BAR, 2 * BAR));
    assert_eq!(s.sections[1].name, "A");
    let ids = |all: Vec<String>| {
        let one: std::collections::HashSet<_> = all.iter().cloned().collect();
        assert_eq!(one.len(), all.len(), "{all:?}");
    };
    ids(s.sections.iter().map(|x| x.id.0.clone()).collect());
    ids(s.tempo.tempos().iter().map(|x| x.id.0.clone()).collect());
    ids(s.roots[0].clips.iter().map(|x| x.id.0.clone()).collect());
    for tick in [0, BAR / 3, BAR / 2, BAR * 3 / 4, BAR - 2] {
        let at = |t: i64| s.tempo.bpm_at(quarters(t));
        assert!((at(tick) - at(tick + BAR)).abs() < 1e-6, "{tick}");
    }
}

/// What comes after a copy moves on; it's not a copy itself.
#[test]
fn what_comes_after_a_copy_keeps_its_ids() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(10, B)).unwrap();
    let after = p.add_clip(t, &audio(3 * B, 100)).unwrap();
    p.add_section(0, BAR, "A", 2).unwrap();
    let next = p.add_section(BAR, 2 * BAR, "B", 2).unwrap();
    let tempo = p.add_tempo(5 * BAR, 90.0, false).unwrap();
    put(&mut p, &[old(0, BAR), old(0, BAR), old(BAR, Block::END)]).unwrap();
    let s = p.snapshot();
    let b = s.sections.iter().find(|x| x.id == next);
    assert_eq!(b.map(|b| (b.from, b.to)), Some((2 * BAR, 3 * BAR)));
    let c = s.roots[0].clips.iter().find(|c| c.id == after);
    assert_eq!(c.map(|c| c.start), Some(4 * B));
    let t = s.tempo.tempos().iter().find(|t| t.id == tempo);
    assert_eq!(t.map(|t| t.at), Some(6 * BAR));
}

#[test]
fn empty_time_goes_in_at_the_tempo_before_it() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, 2 * B)).unwrap();
    p.add_tempo(BAR, 60.0, false).unwrap();
    let was = p.snapshot();
    let blocks = [
        old(0, BAR),
        Block::Empty { length: BAR },
        old(BAR, Block::END),
    ];
    put(&mut p, &blocks).unwrap();
    let s = p.snapshot();
    assert_eq!(s.tempo.sample(quarters(2 * BAR)), 2 * B);
    assert_eq!(s.tempo.bpm_at(quarters(2 * BAR)), 60.0);
    assert_eq!(s.roots[0].clips.len(), 2);
    // Taken out again, it was never there.
    put(&mut p, &[old(0, BAR), old(2 * BAR, Block::END)]).unwrap();
    assert_eq!(p.snapshot(), was);
}

#[test]
fn a_stretch_left_out_takes_all_of_it_along_and_undo_brings_it_back() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, 3 * B)).unwrap();
    p.add_clip(t, &audio(B + 5, 100)).unwrap();
    p.add_section(BAR, 2 * BAR, "Gone", 1).unwrap();
    let was = p.snapshot();
    put(&mut p, &[old(0, BAR), old(2 * BAR, Block::END)]).unwrap();
    assert_eq!(places(&p), format!("0+{B}@1000 {B}+{B}@{}", 2 * B + 1_000));
    assert!(p.snapshot().sections.is_empty());
    let after = p.snapshot();
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
    p.redo().unwrap();
    assert_eq!(p.snapshot(), after);
}

#[test]
fn a_song_with_two_meters_is_only_cut_where_a_bar_starts() {
    let (mut p, _) = song();
    p.add_meter(2, Meter::new(3, 4).unwrap()).unwrap();
    let was = p.snapshot();
    let why = put(&mut p, &moved(BAR, BAR + 960, 3 * BAR))
        .unwrap_err()
        .to_string();
    assert!(why.contains("where a bar starts"), "{why}");
    assert_eq!(p.snapshot(), was);
    // The 4/4 bar goes after two of three.
    let d = BAR + 2 * 2_880;
    put(&mut p, &moved(0, BAR, d)).unwrap();
    let all: Vec<String> = p
        .snapshot()
        .tempo
        .meters()
        .iter()
        .map(|m| format!("{}:{}", m.bar, m.meter))
        .collect();
    assert_eq!(all.join(" "), "1:3/4 3:4/4 4:3/4");
    put(&mut p, &back(0, BAR, d)).unwrap();
    assert_eq!(p.snapshot(), was);
}

#[test]
fn what_isnt_a_song_is_refused_and_nothing_changes() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, B)).unwrap();
    let was = p.snapshot();
    let end = Block::END;
    let long = Block::Empty { length: MAX_TICK };
    for blocks in [
        vec![],
        vec![old(0, BAR)],
        vec![old(0, end), old(0, end)],
        vec![old(-1, end)],
        vec![old(5, 3), old(0, end)],
        vec![old(0, BAR), Block::Empty { length: -1 }, old(BAR, end)],
        vec![
            old(0, BAR),
            Block::Empty { length: i64::MAX },
            old(BAR, end),
        ],
        vec![old(0, BAR), long, old(BAR, end)],
        vec![long, long, old(0, end)],
        vec![old(0, MAX_TICK), old(0, MAX_TICK), old(0, end)],
    ] {
        assert!(put(&mut p, &blocks).is_err(), "{blocks:?}");
        assert_eq!(p.snapshot(), was);
    }
}

#[test]
fn the_same_order_again_writes_nothing() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, B)).unwrap();
    let was = p.doc().oplog_vv();
    put(
        &mut p,
        &[
            old(0, 5),
            old(5, 5),
            Block::Empty { length: 0 },
            old(5, Block::END),
        ],
    )
    .unwrap();
    assert_eq!(p.doc().oplog_vv(), was);
}

#[test]
fn a_clip_undone_after_healing_has_everything_it_had() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, 2 * B)).unwrap();
    put(&mut p, &moved(BAR, 2 * BAR, 4 * BAR)).unwrap();
    let cut = p.snapshot();
    put(&mut p, &back(BAR, 2 * BAR, 4 * BAR)).unwrap();
    p.undo().unwrap();
    assert_eq!(p.snapshot(), cut);
}

#[test]
fn a_recording_from_before_clips_knew_their_tempo_moves_in_one_undo() {
    let (mut p, t) = song();
    p.add_clip(t, &audio(0, 2 * B)).unwrap();
    p.set_tempo(100.0).unwrap();
    let was = p.snapshot();
    put(&mut p, &moved(BAR, 2 * BAR, 4 * BAR)).unwrap();
    put(&mut p, &back(BAR, 2 * BAR, 4 * BAR)).unwrap();
    assert_eq!(p.snapshot(), was);
    p.undo().unwrap();
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
}

#[test]
fn a_clip_a_hair_before_an_edge_isnt_lost_at_the_songs_start() {
    for own_time in [None, Some(120.0)] {
        let (mut p, t) = song();
        p.set_tempo(120.0).unwrap();
        let c = Clip {
            own_time,
            ..audio(2 * B - 1, B / 2)
        };
        p.add_clip(t, &c).unwrap();
        let was = p.snapshot();
        put(&mut p, &moved(2 * BAR, 3 * BAR, 0)).unwrap();
        let now = p.snapshot();
        let clips = now.find(t).unwrap().clips.clone();
        let long: i64 = clips.iter().map(|c| c.length).sum();
        assert_eq!(long, B / 2, "all of it is there: {clips:?}");
        put(&mut p, &back(2 * BAR, 3 * BAR, 0)).unwrap();
        assert_eq!(p.snapshot(), was);
    }
}

#[test]
fn a_piece_of_one_sample_stays_on_its_side_of_the_edge() {
    let (mut p, t) = song();
    p.add_tempo(10_560, 148.0, false).unwrap();
    p.add_meter(2, Meter::new(5, 4).unwrap()).unwrap();
    let c = Clip {
        own_time: Some(120.0),
        ..audio(322_378, 9_730)
    };
    p.add_clip(t, &c).unwrap();
    let was = p.snapshot();
    let there = [(18_240, 37_440, 0), (32_640, 42_240, 0)];
    for (a, b, d) in there {
        put(&mut p, &moved(a, b, d)).unwrap();
    }
    for (a, b, d) in there.into_iter().rev() {
        put(&mut p, &back(a, b, d)).unwrap();
    }
    assert_eq!(p.snapshot(), was);
}

// ------------------------------------------------------------- at random

/// What's heard of a list of clips at a place: which source, from where.
/// With how long its loop is: at its end the next is its start.
fn heard(clips: &[Clip], tick: i64, map: &TempoMap) -> Vec<(i64, i64, i64)> {
    let sample = map.sample(quarters(tick));
    let grain = tick * GRAINS_PER_TICK;
    let mut out: Vec<_> = clips
        .iter()
        .filter_map(|c| {
            let lane = c.lane();
            let (c, at) = (
                lane.as_ref().unwrap_or(c),
                if lane.is_some() { grain } else { sample },
            );
            let on = (c.start..c.end()).contains(&at);
            let into = at - c.start;
            let db = (c.line_db_at(into) * 1e3) as i64;
            on.then(|| (c.source_at(into), db, c.repeat.length))
        })
        .collect();
    out.sort();
    out
}

#[derive(Debug, Clone)]
struct Thing {
    kind: u8,
    at: i64,
    long: i64,
    more: i64,
    follows: bool,
}

fn thing() -> impl Strategy<Value = Thing> {
    (0u8..9, 0i64..32, 1i64..20, 0i64..960, any::<bool>()).prop_map(
        |(kind, at, long, more, follows)| Thing {
            kind,
            at,
            long,
            more,
            follows,
        },
    )
}

/// A song with all kinds of things at quarters and between them.
fn build(things: &[Thing], tempos: &[(i64, u8, bool)], meter: Option<u8>) -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
    let k = p.add_node(None, NodeKind::InstrumentTrack, "K").unwrap();
    for (at, bpm, ramp) in tempos {
        p.add_tempo(at * 960, f64::from(*bpm), *ramp).unwrap();
    }
    if let Some(b) = meter {
        p.add_meter(3, Meter::new(b, 4).unwrap()).unwrap();
    }
    let map = p.tempo_map();
    for x in things {
        // 300 ticks from a quarter at least, so nothing's a splinter.
        let tick = x.at * 960
            + if x.more % 2 == 0 {
                0
            } else {
                300 + x.more % 300
            };
        // Nor does it end a hair from one: as long as a splinter may be, it's
        // cut or not by how the bars there round.
        let near = |t: i64| (1..60).contains(&(t.rem_euclid(960)).min(960 - t.rem_euclid(960)));
        let long = x.long * 480;
        let long = if near(tick + long) { long + 120 } else { long };
        let start = map.sample(quarters(tick));
        let end = map.sample(quarters(tick + long));
        let mut c = Clip {
            asset: "a".into(),
            start,
            length: end - start,
            offset: 5_000,
            own_time: (!x.follows).then_some(120.0),
            ..Default::default()
        };
        if x.kind % 3 == 1 {
            c.fade_in = Fade::new(c.length / 2, FadeShape::Convex);
            c.fade_out = Fade::new(c.length / 3, FadeShape::SCurve);
            c.gain_points = (0..6)
                .map(|i| GainPoint {
                    at: i * c.length / 5,
                    db: -(i as f64),
                })
                .collect();
        }
        if x.kind % 3 == 2 {
            c.offset = 0;
            c.repeat = Repeat {
                from: 0,
                length: (c.length / 3).max(1),
            };
        }
        if x.kind == 5 {
            c.asset = String::new();
            c.own_time = None;
            c.notes = (0..8)
                .map(|i| Note::new(60 + i, i64::from(i) * 480, 240, 90))
                .collect::<Vec<_>>()
                .into();
            p.add_clip(k, &c).unwrap();
        } else if x.kind == 6 {
            let part = TakePart { clip: c, lead: 0 };
            let take = NewTake {
                name: "Take".into(),
                pass: 1,
                parts: vec![part],
            };
            let new = Recordings {
                takes: vec![take],
                ..Default::default()
            };
            p.add_recordings(t, &new).unwrap();
        } else {
            p.add_clip(t, &c).unwrap();
        }
    }
    p
}

fn tempos() -> impl Strategy<Value = Vec<(i64, u8, bool)>> {
    let one = (1i64..32, 60u8..200, any::<bool>());
    prop::collection::vec(one, 0..5).prop_map(|mut all| {
        all.sort_by_key(|t| t.0);
        all.dedup_by_key(|t| t.0);
        all
    })
}

fn every_list(s: &ProjectSnapshot) -> Vec<Vec<Clip>> {
    let mut out = Vec::new();
    for (_, n) in s.walk() {
        out.push(n.clips.to_vec());
        out.extend(n.takes.iter().map(|t| t.clips.to_vec()));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn a_stretch_moved_and_moved_back_leaves_the_song_as_it_was(
        things in prop::collection::vec(thing(), 0..8),
        tempos in tempos(),
        (a, long, d) in (0i64..24, 1i64..12, 0i64..40),
    ) {
        let mut p = build(&things, &tempos, None);
        let (a, b, d) = (a * 960, (a + long) * 960, d * 960);
        let d = if d > a && d < b { b + d } else { d };
        // Clips learn their tempo with the first one.
        let was = p.snapshot();
        put(&mut p, &moved(a, b, d)).unwrap();
        if p.snapshot() == was {
            return Ok(());
        }
        put(&mut p, &back(a, b, d)).unwrap();
        prop_assert_eq!(&p.snapshot(), &was);
        p.undo().unwrap();
        p.undo().unwrap();
        prop_assert_eq!(&p.snapshot(), &was);
    }

    #[test]
    fn bars_of_other_meters_moved_and_moved_back_leave_the_song_as_it_was(
        things in prop::collection::vec(thing(), 0..5),
        tempos in tempos(),
        meters in prop::collection::btree_map(1i64..12, 2u8..8, 0..5),
        moves in prop::collection::vec((1i64..12, 1i64..6, 1i64..18), 1..4),
    ) {
        let mut p = build(&things, &tempos, None);
        for (bar, beats) in meters {
            p.add_meter(bar, Meter::new(beats, 4).unwrap()).unwrap();
        }
        let first = p.snapshot();
        let mut then = Vec::new();
        for (a, long, d) in moves {
            let bar = |b| (p.tempo_map().bar_quarter(b) * 960.0).round() as i64;
            let (a, b, d) = (bar(a), bar(a + long), bar(d));
            if d > a && d < b {
                continue;
            }
            put(&mut p, &moved(a, b, d)).unwrap();
            then.push((a, b, d));
        }
        for (a, b, d) in then.into_iter().rev() {
            put(&mut p, &back(a, b, d)).unwrap();
        }
        prop_assert_eq!(&p.snapshot(), &first);
    }

    #[test]
    fn whatever_the_order_each_stretch_plays_what_it_played(
        things in prop::collection::vec(thing(), 0..8),
        tempos in tempos(),
        moves in prop::collection::vec((0u8..5, 0i64..24, 1i64..12, 0i64..40), 1..5),
    ) {
        let mut p = build(&things, &tempos, None);
        for (what, a, long, d) in moves {
            let (a, b, d) = (a * 960, (a + long) * 960, d * 960);
            let blocks = match what {
                0 => vec![old(0, b), old(a, b), old(b, Block::END)],
                1 => vec![old(0, a), old(b, Block::END)],
                2 => vec![old(0, d), Block::Empty { length: b - a }, old(d, Block::END)],
                _ if d > a && d < b => continue,
                _ => moved(a, b, d),
            };
            let was = p.snapshot();
            let done = put(&mut p, &blocks).unwrap();
            let now = p.snapshot();
            prop_assert_eq!(&now.tempo, done.map());
            for l in done.landings() {
                let end = |x: i64, y: i64| (y - x).min(80 * 960);
                let Some((x, y)) = l.of else { continue };
                // Not at an edge itself: a sample may round either way.
                for by in (30..end(x, y) - 30).step_by(251) {
                    let on = |s: &ProjectSnapshot, x: i64| {
                        s.tempo.sample(quarters(x + by)) - s.tempo.sample(quarters(x))
                    };
                    let (one, two) = (on(&was, x), on(&now, l.at));
                    prop_assert!((one - two).abs() <= 3, "{} {} at {}+{}", one, two, x, by);
                }
                for (before, after) in every_list(&was).iter().zip(&every_list(&now)) {
                    for by in (30..end(x, y) - 30).step_by(251) {
                        let sample = was.tempo.sample(quarters(x + by));
                        let near = |e: i64| (e - sample).abs() <= 3;
                        if before.iter().any(|c| near(c.start) || near(c.end())) {
                            continue;
                        }
                        let one = heard(before, x + by, &was.tempo);
                        let mut two = heard(after, l.at + by, &now.tempo);
                        prop_assert_eq!(one.len(), two.len(), "at {} + {}", x, by);
                        for one in &one {
                            let same = two.iter().position(|two| {
                                let far = (one.0 - two.0).abs();
                                let round = one.2 > 0 && (far - one.2).abs() <= 2;
                                (far <= 2 || round) && (one.1 - two.1).abs() <= 2
                            });
                            prop_assert!(same.is_some(), "{:?} isn't in {:?}", one, two);
                            two.remove(same.unwrap());
                        }
                    }
                }
            }
            if now == was {
                continue;
            }
            p.undo().unwrap();
            prop_assert_eq!(&p.snapshot(), &was);
            prop_assert_eq!(p.redo().unwrap(), true);
            prop_assert_eq!(&p.snapshot(), &now);
        }
    }

    #[test]
    fn two_people_moving_the_same_stretch_lose_no_clip(
        things in prop::collection::vec(thing(), 1..6),
        (a, long, d, e) in (0i64..12, 1i64..8, 20i64..40, 20i64..40),
    ) {
        let mut p = build(&things, &[], None);
        let (a, b) = (a * 960, (a + long) * 960);
        let id = p.add_section(a, b, "Both", 1).unwrap();
        let mut q = Project::new(Some(2)).unwrap();
        q.import(&p.export_updates().unwrap()).unwrap();
        let ids = |p: &Project| -> std::collections::BTreeSet<String> {
            every_list(&p.snapshot()).iter().flatten().map(|c| c.id.0.clone()).collect()
        };
        let had = ids(&p);
        put(&mut p, &moved(a, b, d * 960)).unwrap();
        put(&mut q, &moved(a, b, e * 960)).unwrap();
        let (x, y) = (p.export_updates().unwrap(), q.export_updates().unwrap());
        p.import(&y).unwrap();
        q.import(&x).unwrap();
        prop_assert_eq!(&p.snapshot(), &q.snapshot());
        let s = p.snapshot();
        prop_assert!(s.sections.iter().any(|s| s.id == id));
        prop_assert!(s.sections.windows(2).all(|w| w[0].to <= w[1].from));
        prop_assert!(ids(&p).is_superset(&had), "a clip is gone");
        // And it can go on from there.
        put(&mut p, &moved(0, 960, 9_600)).unwrap();
        p.edit_section(&id, &SectionEdit { name: Some("x".into()), ..Default::default() }).unwrap();
    }
}
