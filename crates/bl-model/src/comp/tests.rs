//! What a comp plays, and that no take is ever lost or changed by one.

use super::*;
use crate::{layout, snapshot_of, NewTake, NodeSnapshot, Recordings, TakePart};
use proptest::prelude::*;

const ROUND: i64 = 480_000;
const JOIN: i64 = 480;

/// A track with takes of eight bars at 48 kHz, each a file of its own
/// (`t1`, `t2`…), all at the same place. The last one plays.
fn song(takes: usize) -> (Project, NodeId, Vec<TakeId>) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let take = |i: usize| NewTake {
        name: format!("Take {}", i + 1),
        pass: 0,
        parts: vec![TakePart {
            clip: Clip {
                asset: format!("t{}", i + 1),
                start: ROUND,
                length: ROUND,
                offset: 10_000 * (i as i64 + 1),
                ..Default::default()
            },
            lead: 0,
        }],
    };
    let new = Recordings {
        takes: (0..takes).map(take).collect(),
        play: takes - 1,
        covered_name: "Before".into(),
        made_at: None,
    };
    let got = p.add_recordings(t, &new).unwrap();
    (p, t, got.takes)
}

fn track(p: &Project) -> NodeSnapshot {
    let s = p.snapshot();
    // However it was read, it's what a fresh look says.
    assert_eq!(s.roots[0], snapshot_of(p.doc()).roots[0]);
    s.roots[0].clone()
}

/// The file and the place in it heard at a place in the song.
fn heard(n: &NodeSnapshot, at: i64) -> Option<(String, i64)> {
    let l = layout(&n.clips, 48_000);
    let piece = l.pieces.iter().find(|p| p.start <= at && at < p.end)?;
    let c = n.clips.iter().find(|c| c.id == piece.clip)?;
    Some((c.asset.clone(), c.offset + at - c.start))
}

/// The two files of the crossfade a place is in, and the places in them.
fn crossing(n: &NodeSnapshot, at: i64) -> Vec<(String, i64)> {
    let l = layout(&n.clips, 48_000);
    let file = |id: &ClipId| {
        let c = n.clips.iter().find(|c| c.id == *id).unwrap();
        (c.asset.clone(), c.offset + at - c.start)
    };
    let inside = |k: usize| {
        let x = l.crossfades.get(k)?.as_ref()?;
        (x.start <= at && at <= x.start + x.length)
            .then(|| [file(&l.pieces[k].clip), file(&l.pieces[k + 1].clip)])
    };
    (0..l.pieces.len()).filter_map(inside).flatten().collect()
}

/// The same sound, by a sample or two where the tempo changes. One file can
/// be in a crossfade with another place in itself.
fn alike(a: &(String, i64), b: &(String, i64)) -> bool {
    a.0 == b.0 && a.1.abs_diff(b.1) <= 2
}

/// What plays, as `file from-to`, in samples from the takes' start.
fn plays(n: &NodeSnapshot) -> Vec<(String, i64, i64)> {
    let l = layout(&n.clips, 48_000);
    let file = |id: &ClipId| n.clips.iter().find(|c| c.id == *id).unwrap().asset.clone();
    let piece = |p: &crate::Piece| (file(&p.clip), p.start - ROUND, p.end - ROUND);
    l.pieces.iter().map(piece).collect()
}

/// The track as the window has it: `track` without the second look.
fn at_once(p: &Project) -> NodeSnapshot {
    p.snapshot().roots[0].clone()
}

#[test]
fn a_promoted_range_plays_and_crossfades_centred_on_both_its_ends() {
    let (mut p, t, k) = song(3);
    let before = track(&p);
    let (a, b) = (ROUND + 96_000, ROUND + 192_000);
    let ids = p.promote(t, &k[0], Some((a, b))).unwrap();
    assert_eq!(ids.len(), 1);
    let n = track(&p);
    assert_eq!(heard(&n, a + 5_000), Some(("t1".into(), 10_000 + 101_000)));
    assert_eq!(heard(&n, a - 5_000), Some(("t3".into(), 30_000 + 91_000)));
    let x = crate::crossfades(&n.clips, 48_000);
    let places: Vec<_> = x.iter().map(|x| (x.start, x.length)).collect();
    assert_eq!(places, [(a - JOIN / 2, JOIN), (b - JOIN / 2, JOIN)]);
    assert_eq!(n.takes, before.takes, "a take is never changed");
    let c = n.clips.iter().find(|c| c.id == ids[0]).unwrap();
    assert_eq!(c.from_take.as_ref(), Some(&k[0]));

    // Beside it, another: they meet in the same kind of crossfade.
    p.promote(t, &k[1], Some((b, b + 96_000))).unwrap();
    let x = crate::crossfades(&track(&p).clips, 48_000);
    let places: Vec<_> = x.iter().map(|x| x.start + x.length / 2).collect();
    assert_eq!(places, [a, b, b + 96_000]);
    assert!(x.iter().all(|x| x.length == JOIN));

    // The same again changes nothing.
    let was = track(&p);
    assert!(p
        .promote(t, &k[1], Some((b, b + 96_000)))
        .unwrap()
        .is_empty());
    assert_eq!(track(&p), was);
    p.undo().unwrap();
    p.undo().unwrap();
    assert_eq!(track(&p), before, "each is one step back");
}

#[test]
fn a_part_beside_its_own_take_is_one_clip_with_it() {
    let (mut p, t, k) = song(2);
    let at = |s: i64| ROUND + s;
    // t2 plays. Some of t1, then more of it on each side, then t2 back.
    p.promote(t, &k[0], Some((at(200_000), at(250_000))))
        .unwrap();
    p.promote(t, &k[0], Some((at(250_000), at(300_000))))
        .unwrap();
    p.promote(t, &k[0], Some((at(150_000), at(200_000))))
        .unwrap();
    let n = track(&p);
    assert_eq!(n.clips.len(), 2, "{:?}", plays(&n));
    let t1 = n.clips.iter().find(|c| c.asset == "t1").unwrap();
    assert_eq!((t1.start, t1.end()), (at(150_000 - 240), at(300_000 + 240)));
    // Over the middle of it: t1 is left on both sides.
    p.promote(t, &k[1], Some((at(200_000), at(250_000))))
        .unwrap();
    let files: Vec<_> = plays(&track(&p)).into_iter().map(|p| p.0).collect();
    assert_eq!(files, ["t2", "t1", "t2", "t1", "t2"]);
    // And all of it back: t2 as it was, and nothing in pieces.
    p.promote(t, &k[1], Some((at(100_000), at(350_000))))
        .unwrap();
    let n = track(&p);
    assert_eq!(plays(&n), [("t2".to_string(), 0, ROUND)]);
    assert_eq!(n.clips.len(), 1);
    assert_eq!(n.clips[0].fade_in, Fade::default());
}

#[test]
fn what_was_changed_by_hand_stays_under_what_hides_it() {
    let (mut p, t, k) = song(3);
    let range = Some((ROUND + 50_000, ROUND + 100_000));
    let id = p.promote(t, &k[0], range).unwrap().remove(0);
    p.set_clip_gain(&id, -6.0).unwrap();
    let old = p
        .add_clip(
            t,
            &Clip {
                asset: "other".into(),
                start: ROUND + 60_000,
                length: 1_000,
                ..Default::default()
            },
        )
        .unwrap();
    p.promote(t, &k[1], None).unwrap();
    let n = track(&p);
    assert!(n.clips.iter().any(|c| c.id == id && c.gain_db == -6.0));
    assert!(n.clips.iter().any(|c| c.id == old));
    // The whole take that played before is only in its lane now.
    assert_eq!(n.clips.len(), 3);
    assert_eq!(plays(&n), [("t2".to_string(), 0, ROUND)]);
}

#[test]
fn a_playlist_is_set_aside_and_comes_back_as_it_was() {
    let (mut p, t, k) = song(3);
    p.promote(t, &k[0], Some((ROUND + 96_000, ROUND + 192_000)))
        .unwrap();
    let comp = track(&p);
    let start = p.snapshot();
    // To a whole take: the comp is a take of its own meanwhile.
    let got = p.swap_playlist(t, Some(&k[1])).unwrap();
    let aside = got.aside.clone().unwrap();
    let n = track(&p);
    assert_eq!(plays(&n), [("t2".to_string(), 0, ROUND)]);
    let lane = n.takes.last().unwrap();
    assert_eq!(
        (&*lane.name, lane.aside, n.takes.len()),
        ("Comp 1", true, 4)
    );
    p.name_take(t, &aside, "Best of").unwrap();
    p.colour_take(t, &aside, 3).unwrap();
    // And back: it leaves the lanes, and t2, a whole take, needs none.
    let back = p.swap_playlist(t, Some(&aside)).unwrap();
    assert_eq!(back.aside, None);
    let n = track(&p);
    assert_eq!((plays(&n), n.takes.len()), (plays(&comp), 3));
    let from =
        |n: &NodeSnapshot| -> Vec<_> { n.clips.iter().map(|c| c.from_take.clone()).collect() };
    assert_eq!(from(&n), from(&comp));
    // It kept its name, and its place when two comps change places.
    let made = p.swap_playlist(t, None).unwrap();
    assert!(made.playing.is_empty() && track(&p).clips.is_empty());
    let n = track(&p);
    let lane = n.takes.last().unwrap();
    assert_eq!((&*lane.name, lane.colour), ("Best of", 3));
    p.promote(t, &k[2], Some((ROUND, ROUND + 9_000))).unwrap();
    let was = lane.number;
    p.swap_playlist(t, Some(&lane.id)).unwrap();
    let n = track(&p);
    let lane = n.takes.last().unwrap();
    assert_eq!(
        (&*lane.name, lane.number, n.takes.len()),
        ("Comp 1", was, 4)
    );
    // Each was one step.
    for _ in 0..7 {
        p.undo().unwrap();
    }
    assert_eq!(p.snapshot(), start);
    let kept = p.keep_playlist(t, Some("Rough")).unwrap();
    let n = track(&p);
    let lane = n.takes.iter().find(|t| t.id == kept).unwrap();
    assert_eq!((&*lane.name, lane.clips.len()), ("Rough", n.clips.len()));
    assert_eq!(
        n.clips, comp.clips,
        "keeping one changes nothing that plays"
    );
}

#[test]
fn two_people_comping_the_same_bar_both_keep_their_pieces() {
    let (mut a, t, k) = song(3);
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    let bar = Some((ROUND + 96_000, ROUND + 192_000));
    let mine = a.promote(t, &k[0], bar).unwrap();
    let yours = b.promote(t, &k[1], bar).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    b.import(&a.export_updates().unwrap()).unwrap();
    let n = track(&a);
    assert_eq!(n, track(&b));
    for id in [&mine[0], &yours[0]] {
        assert!(n.clips.iter().any(|c| c.id == *id));
    }
    assert_eq!(plays(&n).len(), 3, "one of them plays: {:?}", plays(&n));
    assert_eq!(n.takes.len(), 3);
}

#[test]
fn what_makes_no_sense_is_refused_and_changes_nothing() {
    let (mut p, t, k) = song(2);
    let midi = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    let was = p.snapshot();
    let none = TakeId("nope".into());
    assert!(p.promote(t, &none, None).is_err());
    assert!(p.promote(midi, &k[0], None).is_err());
    assert!(p.promote(t, &k[0], Some((9, 9))).is_err());
    assert!(
        p.promote(t, &k[0], Some((0, ROUND))).is_err(),
        "nothing there"
    );
    assert!(p.promote(t, &k[0], Some((i64::MIN, i64::MIN + 1))).is_err());
    assert!(p.swap_playlist(t, Some(&none)).is_err());
    assert!(p.swap_playlist(midi, None).is_err());
    assert!(p.keep_playlist(midi, None).is_err());
    assert!(p.name_take(t, &k[0], "  ").is_err());
    assert!(p.name_take(t, &none, "x").is_err());
    assert!(p.colour_take(t, &k[0], 200).is_err());
    assert_eq!(p.snapshot(), was);
    p.promote(t, &k[0], Some((i64::MIN, i64::MAX))).unwrap();
    assert_eq!(plays(&track(&p)), [("t1".to_string(), 0, ROUND)]);
}

#[test]
fn a_full_track_still_comps_and_refuses_to_drop_a_playlist() {
    let (mut p, t, k) = song(MAX_TAKES);
    let from = ROUND + 1_000;
    p.promote(t, &k[7], Some((from, from + 9_000))).unwrap();
    let was = track(&p);
    let why = p.swap_playlist(t, None).unwrap_err().to_string();
    assert!(why.contains("200 takes"), "{why}");
    assert!(p.keep_playlist(t, None).is_err());
    assert_eq!(track(&p), was);
}

/// Found by the fuzz test below. A promoted speck is hardly longer than its
/// two joins, and the next part ends right beside it.
#[test]
fn a_part_that_ends_beside_a_speck_keeps_the_specks_crossfade() {
    let (mut p, t, k) = song(8);
    let own = p.keep_playlist(t, None).unwrap();
    for at in [123_747, 123_735] {
        let speck = Some((ROUND + at, ROUND + at + 1));
        p.promote(t, &k[0], speck).unwrap();
    }
    let at = ROUND + 123_507;
    let files = |p: &Project| crossing(&track(p), at).into_iter().map(|c| c.0);
    assert!(files(&p).eq(["t8", "t1"]));
    p.promote(t, &own, Some((ROUND + 65_223, ROUND + 123_027)))
        .unwrap();
    assert!(files(&p).eq(["t8", "t1"]));
}

/// Found by the nightly. A take over a moved copy of itself, in a long
/// crossfade: a speck beside the join comes in with that crossfade, so the
/// same two places in the file go on being heard.
#[test]
fn a_speck_beside_a_crossfade_of_a_file_with_itself_keeps_both_its_places() {
    let (mut p, t, k) = song(8);
    let c = track(&p).clips[0].id.clone();
    p.move_clip(&c, ROUND + 45_679, None).unwrap();
    let part = Some((ROUND + 300_710, ROUND + 465_603));
    let top = p.promote(t, &k[7], part).unwrap().remove(0);
    p.set_crossfade(&top, Edge::End, 40_151, None, |_| Some(2 * ROUND))
        .unwrap();
    let own = p.keep_playlist(t, None).unwrap();
    let was = crossing(&track(&p), ROUND + 465_000);
    assert_eq!((was.len(), &was[0].0, &was[1].0), (2, &was[1].0, &was[0].0));
    assert!(!alike(&was[0], &was[1]));
    p.promote(t, &own, Some((ROUND + 485_920, ROUND + 485_921)))
        .unwrap();
    assert_eq!(crossing(&track(&p), ROUND + 465_000), was);
}

/// One step of comping, trimming and going back.
#[derive(Debug, Clone)]
enum Step {
    Promote(usize, i64, i64),
    Whole(usize),
    Swap(usize),
    Fresh,
    Keep,
    Trim(usize, bool, i64),
    Move(usize, i64),
    Crossfade(usize, bool, i64),
    Gain(usize, f64),
    Tempo(i64, f64, bool),
    Undo,
    Redo,
}

fn step() -> impl Strategy<Value = Step> {
    use Step::*;
    let place = || -60_000i64..ROUND + 60_000;
    prop_oneof![
        8 => (0usize..9, place(), 1i64..200_000).prop_map(|(k, a, n)| Promote(k, a, a + n)),
        1 => (0usize..9, place(), 1i64..40).prop_map(|(k, a, n)| Promote(k, a, a + n)),
        1 => (0usize..9).prop_map(Whole),
        2 => (0usize..9).prop_map(Swap),
        1 => Just(Fresh),
        1 => Just(Keep),
        2 => (0usize..9, any::<bool>(), place()).prop_map(|(c, e, a)| Trim(c, e, a)),
        1 => (0usize..9, place()).prop_map(|(c, a)| Move(c, a)),
        2 => (0usize..9, any::<bool>(), 0i64..90_000).prop_map(|(c, e, n)| Crossfade(c, e, n)),
        1 => (0usize..9, -40.0f64..10.0).prop_map(|(c, g)| Gain(c, g)),
        1 => (1i64..30, 60.0f64..200.0, any::<bool>()).prop_map(|(b, v, r)| Tempo(b, v, r)),
        3 => Just(Undo),
        1 => Just(Redo),
    ]
}

proptest! {
    /// Whatever is promoted, trimmed, swapped and undone, whatever the
    /// tempo does: recorded takes keep their files, their order and what
    /// they play; a promoted range plays its take; and nothing that played
    /// outside it is touched.
    #[test]
    fn no_comping_ever_loses_or_changes_a_take(steps in proptest::collection::vec(step(), 1..25)) {
        let (p, t, k) = song(8);
        // Opened again, so that going back stops at the recording.
        let mut p = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        let recorded = |p: &Project| -> Vec<Take> {
            at_once(p).takes.iter().filter(|t| !t.aside).cloned().collect()
        };
        // As stored: what a tempo change moves is only where it's heard.
        let sound = |t: &Take| {
            let c = &t.clips[0];
            (t.id.clone(), t.name.clone(), t.number, t.clips.len(), c.asset.clone(), c.gain_db,
             c.fade_in, c.place.map(|p| (p.at, p.length, p.offset)))
        };
        let mut before: Vec<_> = recorded(&p).iter().map(sound).collect();
        let first = track(&p);
        let mut tempo = false;
        for s in steps {
            let was = at_once(&p);
            let clip = |i: usize| was.clips.get(i % was.clips.len().max(1)).map(|c| c.id.clone());
            let edge = |start: bool| if start { Edge::Start } else { Edge::End };
            match s {
                Step::Promote(i, a, b) => {
                    let all = &was.takes;
                    let id = if i < 8 { k[i].clone() } else { all[all.len() - 1].id.clone() };
                    let (a, b) = (ROUND + a, ROUND + b);
                    let take = all.iter().find(|t| t.id == id).unwrap();
                    let there = NodeSnapshot { clips: take.clips.clone(), ..was.clone() };
                    let within = |x: i64| heard(&there, x);
                    let got = p.promote(t, &id, Some((a, b)));
                    let now = at_once(&p);
                    if got.is_ok() {
                        // Away from the joins, by a sample where tempo rounds.
                        let mid = a + (b - a) / 2;
                        if b - a > 2 * JOIN {
                            for x in [a + JOIN, mid, b - JOIN] {
                                if let (Some(want), Some(has)) = (within(x), heard(&now, x)) {
                                    prop_assert_eq!(&want.0, &has.0);
                                    prop_assert!(want.1.abs_diff(has.1) <= 2, "{:?} {:?}", want, has);
                                }
                            }
                        }
                        for at in [a - 40_000, a - JOIN, b + JOIN, b + 40_000] {
                            let (x, y) = (heard(&was, at), heard(&now, at));
                            match (x, y) {
                                // In a crossfade both of its sounds are heard.
                                (Some(x), Some(y)) => prop_assert!(
                                    alike(&x, &y)
                                        || crossing(&was, at).iter().any(|c| alike(c, &y))
                                        || crossing(&now, at).iter().any(|c| alike(c, &x)),
                                    "{:?} was {:?} at {}", y, x, at
                                ),
                                (x, y) => prop_assert_eq!(x, y),
                            }
                        }
                    } else {
                        prop_assert_eq!(&now, &was);
                    }
                }
                Step::Whole(i) => { p.promote(t, &k[i % 8], None).unwrap(); }
                Step::Swap(i) => {
                    let id = was.takes[i.min(was.takes.len() - 1)].id.clone();
                    p.swap_playlist(t, Some(&id)).unwrap();
                }
                Step::Fresh => { p.swap_playlist(t, None).unwrap(); }
                Step::Keep => { let _ = p.keep_playlist(t, None); }
                Step::Trim(c, e, at) => if let Some(c) = clip(c) {
                    let _ = p.trim_clip(&c, edge(e), ROUND + at);
                },
                Step::Move(c, at) => if let Some(c) = clip(c) {
                    let _ = p.move_clip(&c, (ROUND + at).max(0), None);
                },
                Step::Crossfade(c, e, n) => if let Some(c) = clip(c) {
                    let _ = p.set_crossfade(&c, edge(e), n, None, |_| Some(2 * ROUND));
                },
                Step::Gain(c, db) => if let Some(c) = clip(c) {
                    p.set_clip_gain(&c, db).unwrap();
                },
                Step::Tempo(bar, bpm, ramp) => {
                    let _ = p.add_tempo(bar * 96_000, bpm, ramp);
                    if !tempo {
                        // Now, and only now, they have places in bars.
                        tempo = true;
                        before = recorded(&p).iter().map(sound).collect();
                    }
                }
                Step::Undo => { p.undo().unwrap(); }
                Step::Redo => { p.redo().unwrap(); }
            }
            let now: Vec<_> = recorded(&p).iter().map(sound).collect();
            for (a, b) in now.iter().zip(&before) {
                prop_assert_eq!((&a.0, &a.1, a.2, a.3, &a.4, a.5, a.6), (&b.0, &b.1, b.2, b.3, &b.4, b.5, b.6));
                if a.7.is_some() && b.7.is_some() {
                    prop_assert_eq!(a.7, b.7);
                }
            }
            prop_assert_eq!(now.len(), 8);
        }
        let saved = Project::load(&p.save().unwrap(), Some(9)).unwrap();
        prop_assert_eq!(track(&saved), track(&p));
        let mut back = 0;
        while p.undo().unwrap() { back += 1; }
        prop_assert_eq!(track(&p), first);
        for _ in 0..back { p.redo().unwrap(); }
        prop_assert_eq!(track(&p), track(&saved));
    }
}
