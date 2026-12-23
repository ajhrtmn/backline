//! Takes as they're stored, read, shared and undone.

use super::*;
use crate::{courses, snapshot_of, NodeSnapshot, Sound, TICKS_PER_QUARTER};
use loro::LoroValue;

fn clip(asset: &str, start: i64, length: i64) -> Clip {
    Clip {
        asset: asset.into(),
        start,
        length,
        ..Default::default()
    }
}

/// `n` times round a cycle, all in one file.
fn cycled(asset: &str, from: i64, round: i64, n: usize) -> Recordings {
    let take = |i: usize| NewTake {
        name: format!("Take 1, pass {}", i + 1),
        pass: i as u32 + 1,
        parts: vec![TakePart {
            clip: Clip {
                offset: i as i64 * round,
                ..clip(asset, from, round)
            },
            lead: i as i64 * round,
        }],
    };
    Recordings {
        takes: (0..n).map(take).collect(),
        play: n - 1,
        covered_name: "Before take 1".into(),
        made_at: None,
    }
}

fn song() -> (Project, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    (p, t)
}

fn track(p: &Project) -> NodeSnapshot {
    let s = p.snapshot();
    // However it was read, it's what a fresh look says.
    assert_eq!(s.roots[0].takes, snapshot_of(p.doc()).roots[0].takes);
    s.roots[0].clone()
}

#[test]
fn eight_passes_are_eight_takes_and_the_newest_plays_over_what_was_there() {
    let (mut p, t) = song();
    let old = p.add_clip(t, &clip("old", 90_000, 48_000)).unwrap();
    let far = p.add_clip(t, &clip("far", 900_000, 48_000)).unwrap();
    let before = track(&p);
    let got = p
        .add_recordings(t, &cycled("new", 96_000, 24_000, 8))
        .unwrap();
    assert_eq!((got.takes.len(), got.left_out), (8, 0));
    let n = track(&p);
    let names: Vec<_> = n.takes.iter().map(|t| (&*t.name, t.pass)).collect();
    assert_eq!(names[0], ("Before take 1", 0));
    assert_eq!(names[8], ("Take 1, pass 8", 8));
    for (i, take) in n.takes[1..].iter().enumerate() {
        let c = &take.clips[0];
        assert_eq!(
            (c.start, c.length, c.offset),
            (96_000, 24_000, i as i64 * 24_000)
        );
        assert_eq!(got.takes[i], take.id);
    }
    // The old one is still there, whole, and known as its take's.
    let on = |id: &ClipId| n.clips.iter().find(|c| c.id == *id).unwrap();
    assert_eq!((on(&old).start, on(&old).length), (90_000, 48_000));
    assert_eq!(on(&old).from_take, got.covered);
    assert_eq!(on(&far).from_take, None);
    let plays = on(&got.playing[0]);
    assert_eq!(plays.from_take.as_ref(), got.takes.last());
    assert_eq!(plays.offset, 7 * 24_000);
    assert!(plays.layer > on(&old).layer);
    let assets: Vec<_> = n.every_clip().map(|c| &*c.asset).collect();
    assert_eq!(assets.len(), 3 + 9);

    // Again over the same place: what's covered is a take already.
    let again = p
        .add_recordings(t, &cycled("third", 96_000, 24_000, 1))
        .unwrap();
    assert_eq!(again.covered, None);
    assert_eq!(track(&p).takes.len(), 10);

    // Each recording is one step back.
    p.undo().unwrap();
    assert_eq!(track(&p).takes, n.takes);
    p.undo().unwrap();
    assert_eq!(
        (&track(&p).clips, &track(&p).takes),
        (&before.clips, &before.takes)
    );
    p.redo().unwrap();
    assert_eq!(track(&p).takes, n.takes);
    let p = Project::load(&p.save().unwrap(), Some(3)).unwrap();
    assert_eq!(track(&p).takes, n.takes);
}

#[test]
fn a_track_keeps_two_hundred_takes_and_says_what_it_left_out() {
    let (mut p, t) = song();
    p.add_clip(t, &clip("old", 0, 48_000)).unwrap();
    let got = p.add_recordings(t, &cycled("a", 0, 1_000, 250)).unwrap();
    assert_eq!((got.takes.len(), got.left_out), (199, 51));
    assert!(got.covered.is_some());
    let n = track(&p);
    assert_eq!(
        (n.takes.len(), n.takes[1].pass, n.takes[199].pass),
        (200, 52, 250)
    );
    // Full: what's recorded still plays.
    let got = p.add_recordings(t, &cycled("b", 0, 1_000, 2)).unwrap();
    assert_eq!(
        (got.takes.len(), got.left_out, got.playing.len()),
        (0, 2, 1)
    );
    let n = track(&p);
    assert_eq!(n.takes.len(), 200);
    let top = n.clips.iter().max_by_key(|c| c.layer).unwrap();
    assert_eq!((&*top.asset, &top.from_take), ("b", &None));
}

#[test]
fn two_people_recording_on_one_track_both_keep_their_takes() {
    let (mut a, t) = song();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    a.add_recordings(t, &cycled("a", 0, 1_000, 3)).unwrap();
    b.add_recordings(t, &cycled("b", 0, 1_000, 2)).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    b.import(&a.export_updates().unwrap()).unwrap();
    assert_eq!(track(&a).takes.len(), 5);
    assert_eq!(track(&a).takes, track(&b).takes);
    assert_eq!(track(&a).clips.len(), 2);
}

#[test]
fn takes_stay_on_their_bars_and_a_fader_reads_none_of_them_again() {
    let (mut p, t) = song();
    p.add_recordings(t, &cycled("a", 96_000, 48_000, 3))
        .unwrap();
    let first = track(&p);
    p.set_fader_db(t, -3.0).unwrap();
    assert!(Arc::ptr_eq(&first.takes, &track(&p).takes));
    p.set_tempo(60.0).unwrap();
    for take in track(&p).takes.iter() {
        assert_eq!(
            (take.clips[0].start, take.clips[0].length),
            (192_000, 96_000)
        );
    }
    p.set_tempo(120.0).unwrap();
    for (now, was) in track(&p).takes.iter().zip(first.takes.iter()) {
        let at = |t: &Take| (t.clips[0].start, t.clips[0].length, t.clips[0].offset);
        assert_eq!(at(now), at(was));
    }
}

#[test]
fn a_pass_recorded_over_a_tempo_change_plays_as_it_was_and_then_follows() {
    let (mut p, t) = song();
    // Two bars at 120 and on at 90; the cycle is bars 2 and 3.
    p.add_tempo(8 * TICKS_PER_QUARTER, 90.0, false).unwrap();
    let map = p.tempo_map();
    let (from, to) = (map.sample(4.0), map.sample(12.0));
    p.add_recordings(t, &cycled("a", from, to - from, 3))
        .unwrap();
    let n = track(&p);
    for (i, take) in n.takes.iter().enumerate() {
        let c = &take.clips[0];
        assert_eq!((c.start, c.length), (from, to - from));
        let got = &courses(&take.clips, &map)[0];
        assert_eq!(got.sound, Sound::Recording, "pass {i} is untouched");
        assert_eq!(got.offset, i as i64 * (to - from));
        let frame = c.recording_frame(from as f64 + 7.0, &map);
        assert!((frame - (got.offset + 7) as f64).abs() < 1e-3);
    }
    let saved = Project::load(&p.save().unwrap(), Some(5)).unwrap();
    assert_eq!(track(&saved).takes, n.takes);
    // The change moves: every beat still plays the frame it was recorded at.
    p.set_tempo(100.0).unwrap();
    let new = p.tempo_map();
    for (i, take) in track(&p).takes.iter().enumerate() {
        for q in [4.5, 7.0, 9.0, 11.5] {
            let frame = take.clips[0].recording_frame(new.frame(q), &new);
            let want = i as f64 * (to - from) as f64 + map.frame(q) - from as f64;
            assert!(
                (frame - want).abs() < 1.0,
                "pass {i}, {q}: {frame} not {want}"
            );
        }
    }
}

#[test]
fn a_tempo_changed_while_recording_leaves_what_was_played_on_its_beats() {
    let (mut p, t) = song();
    let was = p.tempo_map();
    p.set_tempo(60.0).unwrap();
    let new = Recordings {
        made_at: Some(was),
        ..cycled("a", 48_000, 48_000, 2)
    };
    p.add_recordings(t, &new).unwrap();
    let n = track(&p);
    // Beats 3 and 4 of bar 1, whatever the tempo.
    for (i, take) in n.takes.iter().enumerate() {
        let c = &take.clips[0];
        assert_eq!((c.start, c.length), (96_000, 96_000));
        let frame = c.recording_frame(144_000.0, &p.tempo_map());
        assert!((frame - (i as f64 * 48_000.0 + 24_000.0)).abs() < 1.0);
    }
    assert_eq!(n.clips[0].from_take.as_ref(), n.takes.last().map(|t| &t.id));
}

#[test]
fn what_makes_no_sense_is_refused_and_changes_nothing() {
    let (mut p, t) = song();
    let stack = p.add_node(None, NodeKind::SummingStack, "Sum").unwrap();
    let before = p.save().unwrap().len();
    let good = cycled("a", 0, 1_000, 2);
    let broken = |f: &dyn Fn(&mut Recordings)| {
        let mut r = good.clone();
        f(&mut r);
        r
    };
    assert!(p.add_recordings(stack, &good).is_err());
    for r in [
        Recordings::default(),
        broken(&|r| r.play = 2),
        broken(&|r| r.takes[0].parts[0].clip.length = 0),
        broken(&|r| r.takes[1].parts[0].clip.start = -5),
        broken(&|r| r.takes[0].parts[0].clip.asset.clear()),
    ] {
        assert!(p.add_recordings(t, &r).is_err(), "{r:?}");
    }
    assert_eq!(p.save().unwrap().len(), before);
}

#[test]
fn damaged_takes_read_as_sane() {
    let (mut p, t) = song();
    p.add_recordings(t, &cycled("a", 0, 1_000, 2)).unwrap();
    let meta = p.meta(t).unwrap();
    meta.insert("take/", 5i64).unwrap();
    meta.insert("take/text", "hello").unwrap();
    meta.insert("takes", LoroValue::Null).unwrap();
    let long = format!("take/{}", "x".repeat(65));
    meta.insert_container(&long, LoroMap::new()).unwrap();
    meta.insert_container("take/bare", LoroMap::new()).unwrap();
    let odd = meta.insert_container("take/odd", LoroMap::new()).unwrap();
    odd.insert("name", "n".repeat(100_000)).unwrap();
    odd.insert("number", f64::NAN).unwrap();
    odd.insert("pass", -4i64).unwrap();
    odd.insert("colour", 1e9).unwrap();
    let list = odd.insert_container("clips", LoroList::new()).unwrap();
    list.push(3i64).unwrap();
    list.push_container(LoroMap::new()).unwrap();
    p.doc().commit();
    let n = track(&p);
    assert_eq!(n.takes.len(), 3);
    let odd = &n.takes[0];
    assert_eq!(
        (odd.pass, odd.colour, odd.number, odd.clips.len()),
        (0, 0, 0, 0)
    );
    assert!(odd.name.len() <= 1_000);
    p.set_tempo(77.0).unwrap(); // reaches every clip, these too
    track(&p);
}
