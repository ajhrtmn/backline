//! Tests for notes in MIDI clips.

use super::*;
use crate::{Clip, NodeId};

fn song_with_midi_clip() -> (Project, NodeId, ClipId) {
    let mut p = Project::new(Some(1)).unwrap();
    let keys = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    let clip = p
        .add_clip(
            keys,
            &Clip {
                start: 0,
                length: 96_000,
                ..Default::default()
            },
        )
        .unwrap();
    (p, keys, clip)
}

fn notes_of(p: &Project, clip: &ClipId) -> Vec<Note> {
    p.clip(clip).unwrap().1.notes.to_vec()
}

#[test]
fn notes_added_to_a_midi_clip_read_back_sorted_with_ids() {
    let (mut p, _, clip) = song_with_midi_clip();
    let ids = p
        .add_notes(
            &clip,
            &[Note::new(64, 960, 480, 100), Note::new(60, 0, 480, 90)],
        )
        .unwrap();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    let notes = notes_of(&p, &clip);
    assert_eq!(
        notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        [60, 64],
        "sorted by start"
    );
    assert!(notes.iter().all(|n| !n.id.0.is_empty()));
    let more = p.add_notes(&clip, &[Note::new(67, 0, 1, 1)]).unwrap();
    assert!(!ids.contains(&more[0]), "a later note gets a new id");
}

#[test]
fn notes_cannot_go_in_audio_clips() {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    let c = p
        .add_clip(
            a,
            &Clip {
                asset: "take.wav".into(),
                length: 100,
                ..Default::default()
            },
        )
        .unwrap();
    let err = p
        .add_notes(&c, &[Note::new(60, 0, 10, 100)])
        .unwrap_err()
        .to_string();
    assert!(err.contains("audio clip"), "{err}");
}

#[test]
fn an_audio_clip_needs_a_file_and_a_midi_clip_does_not() {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    let k = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    let empty = Clip {
        length: 100,
        ..Default::default()
    };
    assert!(p.add_clip(a, &empty).is_err());
    assert!(p.add_clip(k, &empty).is_ok());
}

#[test]
fn out_of_range_notes_are_refused_whole() {
    let (mut p, _, clip) = song_with_midi_clip();
    for bad in [
        Note::new(128, 0, 10, 100),
        Note::new(60, -1, 10, 100),
        Note::new(60, 0, 0, 100),
        Note::new(60, 0, 10, 0),
        Note::new(60, 0, 10, 128),
        Note::new(60, MAX_TICK, 10, 100),
        Note::new(60, 0, i64::MAX, 100),
    ] {
        assert!(
            p.add_notes(&clip, &[Note::new(60, 0, 10, 100), bad.clone()])
                .is_err(),
            "{bad:?}"
        );
    }
    assert!(notes_of(&p, &clip).is_empty(), "nothing half-added");
}

#[test]
fn editing_one_note_leaves_the_others_and_undoes_in_one_step() {
    let (mut p, _, clip) = song_with_midi_clip();
    p.add_notes(
        &clip,
        &[Note::new(60, 0, 480, 100), Note::new(62, 480, 480, 100)],
    )
    .unwrap();
    let mut n = notes_of(&p, &clip)[0].clone();
    n.pitch = 61;
    n.velocity = 20;
    p.edit_notes(&clip, &[n.clone()]).unwrap();
    let now = notes_of(&p, &clip);
    assert_eq!(now[0], n);
    assert_eq!(now[1].pitch, 62);
    p.undo().unwrap();
    assert_eq!(notes_of(&p, &clip)[0].pitch, 60);
}

#[test]
fn editing_a_note_that_isnt_there_is_refused() {
    let (mut p, _, clip) = song_with_midi_clip();
    let mut ghost = Note::new(60, 0, 10, 100);
    ghost.id = NoteId("nope".into());
    assert!(p.edit_notes(&clip, &[ghost]).is_err());
}

#[test]
fn removing_notes_skips_unknown_ids() {
    let (mut p, _, clip) = song_with_midi_clip();
    let ids = p
        .add_notes(
            &clip,
            &[Note::new(60, 0, 10, 100), Note::new(61, 0, 10, 100)],
        )
        .unwrap();
    let gone = p
        .remove_notes(&clip, &[ids[0].clone(), NoteId("x".into())])
        .unwrap();
    assert_eq!(gone, 1);
    assert_eq!(notes_of(&p, &clip).len(), 1);
}

#[test]
fn two_people_editing_different_notes_both_keep_theirs() {
    let (mut a, _, clip) = song_with_midi_clip();
    a.add_notes(
        &clip,
        &[Note::new(60, 0, 480, 100), Note::new(64, 0, 480, 100)],
    )
    .unwrap();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    let mut na = notes_of(&a, &clip)[0].clone();
    na.velocity = 10;
    a.edit_notes(&clip, &[na]).unwrap();
    let mut nb = notes_of(&b, &clip)[1].clone();
    nb.velocity = 20;
    b.edit_notes(&clip, &[nb]).unwrap();
    // And B moves the clip at the same time: the notes stay.
    b.move_clip(&clip, 48_000, None).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    let v: Vec<u8> = notes_of(&a, &clip).iter().map(|n| n.velocity).collect();
    assert_eq!(v, [10, 20]);
    assert_eq!(a.clip(&clip).unwrap().1.start, 48_000);
}

#[test]
fn a_split_midi_clip_keeps_its_notes_on_both_sides() {
    let (mut p, _, clip) = song_with_midi_clip();
    p.add_notes(&clip, &[Note::new(60, 0, 480, 100)]).unwrap();
    let right = p.split_clip(&clip, 48_000).unwrap();
    assert_eq!(notes_of(&p, &clip).len(), 1);
    let (_, r) = p.clip(&right).unwrap();
    assert_eq!(r.notes.len(), 1, "the window moves; the notes stay");
    assert_eq!(r.offset, 48_000);
}

#[test]
fn a_midi_clip_moved_to_another_instrument_track_keeps_its_notes() {
    let (mut p, _, clip) = song_with_midi_clip();
    let other = p.add_node(None, NodeKind::InstrumentTrack, "Pad").unwrap();
    let ids = p.add_notes(&clip, &[Note::new(60, 0, 480, 100)]).unwrap();
    p.move_clip(&clip, 0, Some(other)).unwrap();
    let (t, c) = p.clip(&clip).unwrap();
    assert_eq!(t, other);
    assert_eq!(c.notes[0].id, ids[0], "notes keep their ids");
}

#[test]
fn damaged_notes_are_dropped_or_clamped_when_read() {
    let (mut p, _, clip) = song_with_midi_clip();
    p.add_notes(&clip, &[Note::new(60, 0, 480, 100)]).unwrap();
    let m = p.notes_map(&clip, false).unwrap();
    let list = |v: Vec<LoroValue>| LoroValue::List(v.into());
    use LoroValue::{Double, I64};
    m.insert("loud", list(vec![I64(61), I64(0), I64(10), I64(999)]))
        .unwrap();
    m.insert("nan", list(vec![Double(f64::NAN), I64(0), I64(10), I64(9)]))
        .unwrap();
    m.insert("high", list(vec![I64(300), I64(0), I64(10), I64(9)]))
        .unwrap();
    m.insert("short", list(vec![I64(60)])).unwrap();
    m.insert("back", list(vec![I64(60), I64(-5), I64(10), I64(9)]))
        .unwrap();
    m.insert("long", list(vec![I64(62), I64(0), I64(i64::MAX), I64(9)]))
        .unwrap();
    m.insert("text", LoroValue::String("hi".into())).unwrap();
    p.doc().commit();
    let notes = notes_of(&p, &clip);
    let pitches: Vec<u8> = notes.iter().map(|n| n.pitch).collect();
    assert_eq!(pitches, [60, 61, 62]);
    assert_eq!(notes[1].velocity, 127, "velocity clamped");
    assert!(notes.iter().all(|n| n.end() <= MAX_TICK));
}

#[test]
fn a_clip_holds_at_most_the_note_cap() {
    let (mut p, _, clip) = song_with_midi_clip();
    let many: Vec<Note> = (0..MAX_NOTES_PER_CLIP as i64)
        .map(|i| Note::new(60, i, 1, 100))
        .collect();
    p.add_notes(&clip, &many).unwrap();
    assert!(p.add_notes(&clip, &[Note::new(60, 0, 1, 100)]).is_err());
}

#[test]
fn ticks_follow_tempo_and_rate() {
    let map = crate::TempoMap::steady(120.0, crate::Meter::default(), 48_000);
    let clock = crate::Clip::default().note_clock(&map);
    assert_eq!(
        (clock.tick(24_000.0), clock.frame(960.0)),
        (960.0, 24_000.0)
    );
}

#[test]
fn snapshots_see_note_edits_through_the_clip_cache() {
    let (mut p, keys, clip) = song_with_midi_clip();
    let clips_of = |p: &Project| p.snapshot().find(keys).unwrap().clips.clone();
    assert!(clips_of(&p)[0].notes.is_empty());
    let ids = p.add_notes(&clip, &[Note::new(60, 0, 10, 100)]).unwrap();
    assert_eq!(clips_of(&p)[0].notes.len(), 1);
    p.remove_notes(&clip, &ids).unwrap();
    assert!(clips_of(&p)[0].notes.is_empty());
}

#[test]
fn pitches_read_as_numbers_or_names_with_middle_c_as_c4() {
    assert_eq!(parse_pitch("60"), Some(60));
    assert_eq!(parse_pitch("C4"), Some(60));
    assert_eq!(parse_pitch("c#4"), Some(61));
    assert_eq!(parse_pitch("Eb3"), Some(51));
    assert_eq!(parse_pitch("C-1"), Some(0));
    assert_eq!(parse_pitch("G9"), Some(127));
    for bad in [
        "128", "-1", "G#9", "H2", "C", "Cb-1", "", "C99999", "é4", "b",
    ] {
        assert_eq!(parse_pitch(bad), None, "{bad}");
    }
    for p in 0..=127u8 {
        assert_eq!(parse_pitch(&pitch_name(p)), Some(p));
    }
}
