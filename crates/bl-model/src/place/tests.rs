//! Clips in musical time: they keep their bars, touch what they touched,
//! and never creep.

use super::*;
use crate::tempo::tests::any_map;
use crate::{
    ClipId, Meter, NodeId, NodeKind, Project, TempoEdit, TempoId, GRAINS_PER_QUARTER, MAX_PASSES,
};
use proptest::prelude::*;

const Q: i64 = TICKS_PER_QUARTER;

fn audio(start: i64, length: i64) -> Clip {
    Clip {
        asset: "a".into(),
        start,
        length,
        ..Default::default()
    }
}

fn midi(start: i64, length: i64, notes: &[(i64, i64)]) -> Clip {
    let notes: Vec<Note> = notes
        .iter()
        .map(|&(s, l)| Note::new(60, s, l, 100))
        .collect();
    Clip {
        start,
        length,
        notes: notes.into(),
        ..Default::default()
    }
}

fn song() -> (Project, NodeId, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let m = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    (p, a, m)
}

fn at(p: &Project, id: &ClipId) -> (i64, i64, i64) {
    let c = p.clip(id).unwrap().1;
    (c.start, c.length, c.offset)
}

#[test]
fn clips_keep_their_bars_when_the_tempo_changes_and_come_back_with_it() {
    let (mut p, a, m) = song();
    let vox = p.add_clip(a, &audio(96_000, 48_000)).unwrap();
    let keys = p
        .add_clip(m, &midi(96_000, 96_000, &[(0, Q), (Q, Q)]))
        .unwrap();
    let before = p.snapshot();
    p.set_tempo(60.0).unwrap();
    assert_eq!(at(&p, &vox), (192_000, 96_000, 0));
    assert_eq!(at(&p, &keys), (192_000, 192_000, 0));
    let s = p.snapshot();
    let c = &s.find(m).unwrap().clips[0];
    let clock = c.note_clock(&s.tempo);
    assert_eq!(clock.frame(Q as f64), 192_000.0 + 48_000.0);
    p.set_tempo(120.0).unwrap();
    assert_eq!(at(&p, &vox), (96_000, 48_000, 0));
    assert_eq!(at(&p, &keys), (96_000, 96_000, 0));
    p.undo().unwrap();
    p.undo().unwrap();
    assert_eq!(p.snapshot(), before, "one undo step each");
}

#[test]
fn the_first_tempo_change_and_the_clips_bars_are_one_undo_step() {
    let (mut p, a, _) = song();
    p.add_clip(a, &audio(5, 100)).unwrap();
    let before = p.snapshot();
    p.add_tempo(4 * Q, 90.0, true).unwrap();
    p.undo().unwrap();
    assert_eq!(p.snapshot(), before);
    p.redo().unwrap();
    assert_eq!(p.snapshot().tempo.tempos().len(), 2);
}

#[test]
fn a_clip_that_keeps_its_own_time_stays_at_its_seconds_and_so_do_its_notes() {
    let (mut p, a, m) = song();
    let vox = p.add_clip(a, &audio(96_000, 48_000)).unwrap();
    let keys = p.add_clip(m, &midi(96_000, 96_000, &[(Q, Q)])).unwrap();
    p.set_clips_follow(&[vox.clone(), keys.clone()], false)
        .unwrap();
    p.set_tempo(60.0).unwrap();
    for id in [&vox, &keys] {
        assert_eq!(at(&p, id).0, 96_000);
    }
    let map = p.tempo_map();
    let frame = |p: &Project| p.clip(&keys).unwrap().1.note_clock(&map).frame(Q as f64);
    assert_eq!(frame(&p), 120_000.0);
    // Following again, it's on the bar it's at now, as long in beats.
    p.set_clips_follow(std::slice::from_ref(&keys), true)
        .unwrap();
    assert_eq!(at(&p, &keys), (96_000, 192_000, 0));
    assert_eq!(frame(&p), 96_000.0 + 48_000.0);
    p.undo().unwrap();
    assert_eq!(at(&p, &keys), (96_000, 96_000, 0));
}

#[test]
fn a_looped_midi_clip_across_a_tempo_change_plays_its_notes_on_the_beat() {
    let (mut p, _, m) = song();
    let id = p
        .add_clip(m, &midi(0, 96_000, &[(0, Q), (3 * Q, 2 * Q)]))
        .unwrap();
    p.loop_clip(&id, 4 * 96_000).unwrap();
    // The second bar on at half the speed: its passes take twice as long.
    p.add_tempo(4 * Q, 60.0, false).unwrap();
    let s = p.snapshot();
    let c = &s.find(m).unwrap().clips[0];
    assert_eq!((c.start, c.length), (0, 96_000 + 3 * 192_000));
    let clock = c.note_clock(&s.tempo);
    let heard = clock.heard(&c.notes, 0, c.length, 100);
    let frames: Vec<i64> = heard
        .iter()
        .map(|h| clock.frame(h.start).round() as i64)
        .collect();
    assert_eq!(
        frames,
        [0, 72_000, 96_000, 240_000, 288_000, 432_000, 480_000, 624_000]
    );
    assert_eq!(
        heard[1].end,
        (4 * Q) as f64,
        "the note over the seam stops at it"
    );
    // Cut inside the third pass: both halves play what they did.
    let right = p.split_clip(&id, 384_000).unwrap();
    let s = p.snapshot();
    let mut after = Vec::new();
    for c in s.find(m).unwrap().clips.iter() {
        let clock = c.note_clock(&s.tempo);
        let heard = clock.heard(&c.notes, c.start, c.end(), 100);
        after.extend(heard.iter().map(|h| clock.frame(h.start).round() as i64));
    }
    assert_eq!(after, frames);
    assert_eq!(p.clip(&right).unwrap().1.start, 384_000);
}

#[test]
fn a_copy_keeps_its_bars_wherever_it_lands() {
    let (mut p, a, _) = song();
    let id = p.add_clip(a, &audio(0, 96_000)).unwrap();
    p.add_tempo(4 * Q, 60.0, false).unwrap();
    let mut copy = p.clip(&id).unwrap().1;
    copy.start = 96_000;
    let copy = p.add_clip(a, &copy).unwrap();
    assert_eq!(at(&p, &copy), (96_000, 192_000, 0));
    // Shorter than it was: what its samples say counts.
    let mut half = p.clip(&id).unwrap().1;
    half.length = 48_000;
    half.start = 96_000;
    let half = p.add_clip(a, &half).unwrap();
    assert_eq!(at(&p, &half), (96_000, 48_000, 0));
}

#[test]
fn a_looped_clip_has_as_many_passes_at_any_tempo() {
    let (mut p, a, _) = song();
    let id = p.add_clip(a, &audio(0, 1_000)).unwrap();
    p.loop_clip(&id, 1_000 * MAX_PASSES).unwrap();
    p.set_tempo(20.0).unwrap();
    let c = p.clip(&id).unwrap().1;
    assert_eq!(c.length, 6 * 1_000 * MAX_PASSES);
    assert_eq!(c.times(), MAX_PASSES as f64);
    p.set_tempo(120.0).unwrap();
    assert_eq!(p.clip(&id).unwrap().1.length, 1_000 * MAX_PASSES);
}

/// One edit of a song with clips in it.
#[derive(Debug, Clone)]
enum Do {
    Tempo(i64, f64, bool),
    Start(f64),
    Untempo(usize),
    Meter(i64, u8),
    Move(usize, i64),
    Trim(usize, bool, i64),
    Loop(usize, i64),
    Split(usize, i64),
    Stretch(usize, bool, i64),
    Follow(usize, bool),
    Undo,
}

fn any_do() -> impl Strategy<Value = Do> {
    let sample = 0i64..2_000_000;
    prop_oneof![
        (0i64..40 * Q, 20.0f64..999.0, any::<bool>()).prop_map(|(a, b, r)| Do::Tempo(a, b, r)),
        (20.0f64..999.0).prop_map(Do::Start),
        any::<usize>().prop_map(Do::Untempo),
        (1i64..20, 1u8..13).prop_map(|(b, n)| Do::Meter(b, n)),
        (any::<usize>(), sample.clone()).prop_map(|(c, s)| Do::Move(c, s)),
        (any::<usize>(), any::<bool>(), sample.clone()).prop_map(|(c, e, s)| Do::Trim(c, e, s)),
        (any::<usize>(), sample.clone()).prop_map(|(c, s)| Do::Loop(c, s)),
        (any::<usize>(), sample.clone()).prop_map(|(c, s)| Do::Split(c, s)),
        (any::<usize>(), any::<bool>(), sample).prop_map(|(c, e, s)| Do::Stretch(c, e, s)),
        (any::<usize>(), any::<bool>()).prop_map(|(c, on)| Do::Follow(c, on)),
        Just(Do::Undo),
    ]
}

fn ids(p: &Project) -> Vec<ClipId> {
    let s = p.snapshot();
    let all = s.walk().into_iter().flat_map(|(_, n)| n.clips.iter());
    all.map(|c| c.id.clone()).collect()
}

/// Refused edits (a trim past the end) are fine; the song stays sound.
fn carry_out(p: &mut Project, d: &Do) {
    let clips = ids(p);
    let clip = |i: &usize| {
        clips
            .get(i % clips.len().max(1))
            .cloned()
            .unwrap_or_default()
    };
    let _ = match d {
        Do::Tempo(at, bpm, ramp) => p.add_tempo(*at, *bpm, *ramp).map(|_| ()),
        Do::Start(bpm) => p.set_tempo(*bpm),
        Do::Untempo(i) => {
            let map = p.tempo_map();
            p.remove_tempo(&map.tempos()[i % map.tempos().len()].id)
        }
        Do::Meter(bar, beats) => p.add_meter(
            *bar,
            Meter {
                beats: *beats,
                unit: 8,
            },
        ),
        Do::Move(c, s) => p.move_clip(&clip(c), *s, None),
        Do::Trim(c, end, s) => {
            let edge = if *end { Edge::End } else { Edge::Start };
            p.trim_clip(&clip(c), edge, *s)
        }
        Do::Loop(c, s) => p.loop_clip(&clip(c), *s),
        Do::Split(c, s) => p.split_clip(&clip(c), *s).map(|_| ()),
        Do::Stretch(c, end, s) => {
            let edge = if *end { Edge::End } else { Edge::Start };
            p.stretch_clip(&clip(c), edge, *s).map(|_| ())
        }
        Do::Follow(c, on) => p.set_clips_follow(&[clip(c)], *on),
        Do::Undo => p.undo().map(|_| ()),
    };
}

fn started() -> Project {
    let (mut p, a, m) = song();
    let mut shaped = audio(1_234, 77_777);
    shaped.fade_in.length = 500;
    shaped.gain_points = vec![crate::GainPoint { at: 7, db: 1.0 }];
    p.add_clip(a, &shaped).unwrap();
    p.add_clip(a, &audio(96_000, 96_000)).unwrap();
    p.add_clip(m, &midi(48_000, 96_000, &[(0, Q), (Q / 2, 3 * Q)]))
        .unwrap();
    p.forget_undo();
    p
}

fn sound(p: &Project) -> std::result::Result<(), TestCaseError> {
    let s = p.snapshot();
    let fresh = Project::load(&p.save().unwrap(), Some(99)).unwrap();
    prop_assert_eq!(&fresh.snapshot(), &s, "what's kept is what's stored");
    for (_, n) in s.walk() {
        for c in n.clips.iter() {
            prop_assert!(c.start >= 0 && c.length > 0 && c.offset >= 0);
            prop_assert!(c.place.is_some() || c.loop_ok());
            prop_assert!(c.place.is_none() || c.is_midi() || c.recorded.is_some());
            let clock = c.note_clock(&s.tempo);
            for h in clock.heard(&c.notes, c.start, c.end(), 1_000) {
                prop_assert!(h.start < h.end && clock.frame(h.start).is_finite());
            }
        }
    }
    Ok(())
}

/// Found by the test below on Windows: the recording that left the tempo had
/// the song's meters with it, and looked changed when those did.
#[test]
fn a_new_meter_is_nothing_to_a_recording_that_keeps_its_own_time() {
    let mut p = started();
    for d in [
        Do::Tempo(1, 20.0, false),
        Do::Follow(0, false),
        Do::Meter(1, 1),
        Do::Untempo(1),
    ] {
        carry_out(&mut p, &d);
        sound(&p).unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn any_run_of_edits_leaves_a_sound_song_that_reads_back_the_same(
        run in prop::collection::vec(any_do(), 1..14),
    ) {
        let mut p = started();
        for d in &run {
            carry_out(&mut p, d);
        }
        sound(&p)?;
    }

    /// Two people change tempo and move clips without hearing of each
    /// other; once each has the other's changes, they have one song.
    #[test]
    fn two_people_changing_tempo_and_moving_clips_end_up_the_same(
        mine in prop::collection::vec(any_do(), 0..7),
        yours in prop::collection::vec(any_do(), 0..7),
    ) {
        let mut a = started();
        let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
        for d in &mine {
            carry_out(&mut a, d);
        }
        for d in &yours {
            carry_out(&mut b, d);
        }
        let (from_a, from_b) = (a.export_updates().unwrap(), b.export_updates().unwrap());
        a.import(&from_b).unwrap();
        b.import(&from_a).unwrap();
        prop_assert_eq!(a.snapshot(), b.snapshot());
        sound(&a)?;
    }

    #[test]
    fn a_clip_put_somewhere_is_there_and_stays_through_any_number_of_saves(
        map in any_map(), start in 0i64..50_000_000, length in 1i64..5_000_000,
    ) {
        let map = Arc::new(map);
        for mut c in [audio(start, length), midi(start, length, &[])] {
            c.settle_in(&map, true);
            prop_assert_eq!((c.start, c.length, c.offset), (start, length, 0));
            let once = c.clone();
            for _ in 0..3 {
                c.move_to(c.start, &map);
                c.settle_in(&map, true);
            }
            prop_assert_eq!(c, once);
        }
    }

    /// Clips that touch go on touching, whatever happens to the tempo. One
    /// that would be less than a sample long now is still one, so it lies
    /// over the start of the next.
    #[test]
    fn touching_clips_touch_at_any_tempo(
        cuts in prop::collection::vec(1i64..400_000, 1..6), bpm in 20.0f64..999.0,
        at in 1i64..30 * Q, ramp in any::<bool>(),
    ) {
        let (mut p, a, _) = song();
        p.set_tempo(133.0).unwrap();
        let id = p.add_clip(a, &audio(777, 400_000)).unwrap();
        for c in cuts {
            for id in ids(&p) {
                let _ = p.split_clip(&id, 777 + c);
            }
        }
        p.set_tempo(bpm).unwrap();
        p.add_tempo(at, 77.7, ramp).unwrap();
        let _ = id;
        let s = p.snapshot();
        let mut all = s.find(a).unwrap().clips.to_vec();
        all.sort_by_key(|c| c.place.unwrap().at);
        for w in all.windows(2) {
            let speck = w[0].length == 1 && w[0].start == w[1].start;
            prop_assert!(speck || w[0].end() == w[1].start, "{:?}", w);
        }
    }
}

#[test]
fn somebody_who_hadnt_heard_of_the_tempo_change_moves_a_clip_to_the_bar_they_saw() {
    let mut a = started();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    let id = ids(&a)[1].clone();
    a.set_tempo(60.0).unwrap();
    b.move_clip(&id, 192_000, None).unwrap(); // bar 3 at 120
    let track = b.clip(&id).unwrap().0;
    let new = b.add_clip(track, &audio(288_000, 96_000)).unwrap(); // bar 4
    a.import(&b.export_updates().unwrap()).unwrap();
    assert_eq!(at(&a, &id), (384_000, 192_000, 0));
    assert_eq!(at(&a, &new), (576_000, 192_000, 0));
}

#[test]
fn places_a_damaged_song_holds_never_reach_the_engine() {
    use loro::LoroValue as V;
    let mut p = started();
    p.set_tempo(90.0).unwrap();
    let bad = [
        V::Null,
        V::Double(f64::NAN),
        V::List(vec![].into()),
        V::List(vec![V::Double(f64::NAN), V::I64(96_000)].into()),
        V::List(vec![V::Double(f64::INFINITY), V::I64(96_000)].into()),
        V::List(vec![V::Double(-1e300), V::I64(96_000)].into()),
        V::List(vec![V::Double(-4.0), V::I64(96_000)].into()),
        V::List(vec![V::Double(1e8), V::I64(48_000)].into()),
        V::List(vec![V::String("x".into()), V::Bool(true)].into()),
        V::List(vec![V::Double(1e8), V::Double(-1.0), V::I64(0), V::I64(0)].into()),
        V::List(vec![V::Double(9.0), V::Double(1e-9), V::I64(0), V::I64(0)].into()),
    ];
    for id in ids(&p) {
        for key in [
            "at",
            "beats",
            "offset_beats",
            "repeat_beats",
            "own_time",
            "recorded",
            "fade_in_beats",
            "gain_points",
        ] {
            for v in &bad {
                let (_, m) = p.clip_map(&id).unwrap();
                m.insert(key, v.clone()).unwrap();
                sound(&p).unwrap();
            }
        }
    }
}

#[test]
fn the_start_tempo_and_what_it_ramps_to_are_edits_like_any_other() {
    let (mut p, _, _) = song();
    let id = p.add_tempo(8 * Q, 60.0, false).unwrap();
    let start = TempoId::start();
    let ramp = TempoEdit {
        ramp: Some(true),
        ..Default::default()
    };
    p.edit_tempo(&start, ramp).unwrap();
    assert_eq!(p.tempo_map().steps().len(), 8 * 16 + 1);
    assert!(p
        .edit_tempo(
            &start,
            TempoEdit {
                at: Some(5),
                ..ramp
            }
        )
        .is_err());
    assert!(p.remove_tempo(&start).is_err());
    p.edit_tempo(
        &id,
        TempoEdit {
            at: Some(4 * Q),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(p.tempo_map().tempos()[1].at, 4 * Q);
    p.remove_tempo(&id).unwrap();
    assert_eq!(p.tempo_map().steps().len(), 1);
    assert_eq!(GRAINS_PER_QUARTER, 960 * GRAINS_PER_TICK);
}
