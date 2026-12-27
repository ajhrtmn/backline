//! Clips and takes from another song. Whole brings, with their lanes and
//! plugins, are tested where they're put together: `bl_edit::bring`.

use super::*;
use crate::{Note, GRAINS_PER_QUARTER};

const BAR: i64 = 96_000; // 4/4 at 120 and 48 kHz

fn audio(asset: &str, start: i64, length: i64) -> Clip {
    Clip {
        asset: asset.into(),
        start,
        length,
        offset: 10_000,
        ..Clip::default()
    }
}

fn bars(from: i64, to: i64) -> Passage {
    Passage::same(from * 4 * GRAINS_PER_QUARTER, to * 4 * GRAINS_PER_QUARTER)
}

/// A song with one track, and an Alternate of it.
fn two(kind: NodeKind) -> (Project, Project, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, kind, "Vox").unwrap();
    if kind == NodeKind::AudioTrack {
        p.add_clip(t, &audio("a", 0, 4 * BAR)).unwrap();
    }
    let q = p.fork_now(Some(2)).unwrap();
    (p, q, t)
}

fn bring(p: &mut Project, q: &Project, t: NodeId, part: Option<Passage>) -> (usize, Kept) {
    let theirs = q.snapshot();
    let clips = theirs.find(t).unwrap().clips.clone();
    p.bringing(&[&theirs], |p| {
        let (n, aside) =
            p.bring_clips(t, &theirs, &clips, part, &TakeIds::new(), &mut p.clip_ids())?;
        Ok((n, p.keep_aside(t, &aside, "Before")?))
    })
    .unwrap()
}

fn track(p: &Project, t: NodeId) -> NodeSnapshot {
    p.snapshot().find(t).unwrap().clone()
}

#[test]
fn a_clip_changed_on_both_sides_is_there_as_a_take() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    let id = track(&p, t).clips[0].id.clone();
    p.set_clip_gain(&id, -3.0).unwrap();
    q.set_clip_gain(&id, -9.0).unwrap();
    let was = p.snapshot();
    let (put, kept) = bring(&mut p, &q, t, None);
    let now = track(&p, t);
    assert_eq!((put, now.clips.len()), (1, 1));
    assert_eq!((now.clips[0].gain_db, &now.clips[0].id), (-9.0, &id));
    let take = now.takes.iter().find(|x| Some(&x.id) == kept.take.as_ref());
    assert_eq!(take.unwrap().clips[0].gain_db, -3.0);
    // And that can be heard.
    p.promote(t, &kept.take.unwrap(), None).unwrap();
    p.undo().unwrap();
    assert!(p.undo().unwrap());
    assert_eq!(p.snapshot(), was);
}

#[test]
fn what_is_the_same_stays_as_it_is() {
    let (mut p, q, t) = two(NodeKind::AudioTrack);
    let was = p.snapshot();
    for part in [None, Some(bars(1, 2))] {
        assert_eq!(bring(&mut p, &q, t, part), (0, Kept::default()));
        assert_eq!(p.snapshot(), was);
    }
}

#[test]
fn a_part_is_theirs_and_the_rest_stays() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    let id = track(&q, t).clips[0].id.clone();
    q.delete_clip(&id).unwrap();
    q.add_clip(t, &audio("b", 0, 4 * BAR)).unwrap();
    let (put, kept) = bring(&mut p, &q, t, Some(bars(1, 2)));
    assert_eq!(put, 1);
    let now = track(&p, t);
    let mut clips = now.clips.to_vec();
    clips.sort_by_key(|c| c.start);
    let files: Vec<_> = clips.iter().map(|c| c.asset.as_str()).collect();
    assert_eq!(files, ["a", "b", "a"]);
    let (l, b, r) = (&clips[0], &clips[1], &clips[2]);
    assert_eq!(
        (l.start, l.end(), r.start, r.end()),
        (0, BAR, 2 * BAR, 4 * BAR)
    );
    // Theirs from the first sample to the last, and a crossfade outside it.
    assert_eq!(
        (b.start + b.fade_in.length, b.end() - b.fade_out.length),
        (BAR, 2 * BAR)
    );
    assert_eq!(b.start - b.offset, -10_000);
    assert!(b.fade_in.length > 0 && b.layer > l.layer && b.layer > r.layer);
    let take = &now.takes[0];
    assert_eq!(
        (Some(&take.id), take.clips[0].asset.as_str()),
        (kept.take.as_ref(), "a")
    );
    assert_eq!((take.clips[0].start, take.clips[0].end()), (BAR, 2 * BAR));

    // Once more changes nothing.
    let was = p.snapshot();
    assert_eq!(bring(&mut p, &q, t, Some(bars(1, 2))), (0, Kept::default()));
    assert_eq!(p.snapshot(), was);
}

#[test]
fn nothing_there_is_a_part_too() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    let id = track(&q, t).clips[0].id.clone();
    q.delete_clip(&id).unwrap();
    let (put, kept) = bring(&mut p, &q, t, Some(bars(1, 2)));
    let now = track(&p, t);
    assert_eq!((put, now.clips.len(), now.takes.len()), (0, 2, 1));
    assert!(kept.take.is_some());
    assert!(now
        .clips
        .iter()
        .all(|c| c.end() <= BAR || c.start >= 2 * BAR));
}

#[test]
fn notes_changed_on_both_sides_are_kept_muted() {
    let (mut p, _, t) = two(NodeKind::InstrumentTrack);
    let clip = Clip {
        length: 2 * BAR,
        notes: vec![Note::new(60, 0, 480, 90)].into(),
        ..Clip::default()
    };
    let id = p.add_clip(t, &clip).unwrap();
    let mut q = p.fork_now(Some(3)).unwrap();
    q.add_notes(&id, &[Note::new(64, 480, 480, 90)]).unwrap();
    p.add_notes(&id, &[Note::new(67, 960, 480, 90)]).unwrap();
    let (put, kept) = bring(&mut p, &q, t, None);
    assert_eq!((put, kept.muted, kept.take), (1, 1, None));
    let now = track(&p, t);
    let pitches = |muted: bool| {
        let c = now.clips.iter().find(|c| c.muted == muted).unwrap();
        c.notes.iter().map(|n| n.pitch).collect::<Vec<_>>()
    };
    assert_eq!(
        (pitches(false), pitches(true)),
        (vec![60, 64], vec![60, 67])
    );
    assert_eq!(bring(&mut p, &q, t, None), (0, Kept::default()));
}

#[test]
fn clips_land_on_their_bars_in_another_tempo() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    q.add_clip(t, &audio("b", 5 * BAR, BAR)).unwrap();
    q.set_tempo(60.0).unwrap();
    let was = p.snapshot();
    let (put, kept) = bring(&mut p, &q, t, None);
    assert_eq!((put, kept.take), (1, None), "{:?}", track(&p, t).clips);
    let now = track(&p, t);
    let b = now.clips.iter().find(|c| c.asset == "b").unwrap();
    assert_eq!((b.start, b.length), (5 * BAR, BAR));
    assert!(p.undo().unwrap());
    assert_eq!(p.snapshot(), was);
    // And the other way round: ours has the changes.
    p.set_tempo(90.0).unwrap();
    q.undo().unwrap();
    bring(&mut p, &q, t, None);
    let now = track(&p, t);
    let b = now.clips.iter().find(|c| c.asset == "b").unwrap();
    assert_eq!(b.start, 5 * BAR * 4 / 3);
}

#[test]
fn takes_keep_their_ids_and_come_once() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    let (put, _) = bring(&mut p, &q, t, None);
    assert_eq!(put, 0);
    let id = q.keep_playlist(t, Some("Theirs")).unwrap();
    let theirs = q.snapshot();
    let takes = theirs.find(t).unwrap().takes.clone();
    for _ in 0..2 {
        let (ids, left) = p.bring_takes(t, &theirs, &takes).unwrap();
        assert_eq!((ids.get(&id), left), (Some(&id), 0));
        assert_eq!(track(&p, t).takes.len(), 1);
    }
}

#[test]
fn a_full_track_keeps_what_made_way_muted() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    let id = track(&p, t).clips[0].id.clone();
    q.set_clip_gain(&id, -9.0).unwrap();
    for _ in 0..MAX_TAKES {
        p.keep_playlist(t, None).unwrap();
    }
    p.set_clip_gain(&id, -2.0).unwrap();
    let (_, kept) = bring(&mut p, &q, t, None);
    assert_eq!((kept.take, kept.muted), (None, 1));
    let now = track(&p, t);
    assert!(now.clips.iter().any(|c| c.muted && c.gain_db == -2.0));
}

#[test]
fn a_track_brought_over_is_known_again() {
    let (mut p, mut q, _) = two(NodeKind::AudioTrack);
    let bass = q.add_node(None, NodeKind::AudioTrack, "Bass").unwrap();
    let theirs = q.snapshot();
    assert_eq!(Kin::of(&p.snapshot(), &theirs).here(bass), None);
    let here = p.bring_node(theirs.find(bass).unwrap(), None, 0).unwrap();
    let ours = p.snapshot();
    assert_eq!(ours.roots[0].id, here);
    assert_eq!(Kin::of(&ours, &theirs).here(bass), Some(here));
    // From here back to there it's the same one, too.
    assert_eq!(Kin::of(&theirs, &ours).here(here), Some(bass));
}

#[test]
fn a_version_kept_before_is_no_step() {
    let (mut p, _, t) = two(NodeKind::AudioTrack);
    p.rename(t, "Lead").unwrap();
    let v = p.keep_before("Before", 5).unwrap();
    assert!(v.automatic);
    p.undo().unwrap();
    assert_eq!(track(&p, t).name, "Vox");
    assert_eq!(p.versions().len(), 1);
    p.drop_kept(&v.id).unwrap();
    assert!(p.versions().is_empty());
}

/// Found by the random songs.
#[test]
fn a_clip_that_keeps_its_seconds_stays_in_the_part_in_a_faster_song() {
    let (mut p, mut q, t) = two(NodeKind::AudioTrack);
    let id = q.add_clip(t, &audio("b", 3 * BAR, BAR / 2)).unwrap();
    let long = q.add_clip(t, &audio("c", 2 * BAR, BAR)).unwrap();
    q.set_clips_follow(&[id, long], false).unwrap();
    p.set_tempo(240.0).unwrap();
    bring(&mut p, &q, t, Some(bars(2, 4)));
    let ends = 4 * BAR / 2 + join(&p.tempo_map());
    let now = track(&p, t);
    assert!(now.clips.iter().any(|c| c.asset == "c"));
    let own = now.clips.iter().filter(|c| c.own_time.is_some());
    assert!(
        own.clone().all(|c| c.end() <= ends),
        "{:?}",
        own.collect::<Vec<_>>()
    );
    let was = p.snapshot();
    assert_eq!(bring(&mut p, &q, t, Some(bars(2, 4))), (0, Kept::default()));
    assert_eq!(p.snapshot(), was);
}
