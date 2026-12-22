//! Tempo and meter changes as they're stored.

use super::*;
use loro::ValueOrContainer;

fn meter(beats: u8, unit: u8) -> Meter {
    Meter { beats, unit }
}

#[test]
fn a_song_without_changes_stores_nothing_new() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, crate::NodeKind::AudioTrack, "T").unwrap();
    let clip = crate::Clip {
        asset: "a".into(),
        start: 7,
        length: 9,
        ..Default::default()
    };
    p.add_clip(t, &clip).unwrap();
    let _ = (p.snapshot(), p.tempo_map());
    let text = format!("{:?}", p.doc().get_deep_value());
    for key in [
        TEMPO,
        METER,
        "clips_tempo",
        "tempo_ramp",
        "\"at\"",
        "beats\"",
        "own_time",
    ] {
        assert!(
            !text.contains(key) || key == "beats\"" && !text.contains("offset_beats"),
            "{key}"
        );
    }
}

#[test]
fn the_map_is_read_again_only_when_the_songs_settings_change() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, crate::NodeKind::AudioTrack, "T").unwrap();
    let first = p.snapshot().tempo;
    p.set_fader_db(t, -3.0).unwrap();
    assert!(Arc::ptr_eq(&first, &p.snapshot().tempo));
    // A setting that isn't tempo or meter: read, found the same, shared.
    p.set_title("Other").unwrap();
    assert!(Arc::ptr_eq(&first, &p.snapshot().tempo));
    p.set_meter(meter(3, 4)).unwrap();
    assert!(!Arc::ptr_eq(&first, &p.snapshot().tempo));
}

#[test]
fn a_meter_change_touches_no_clip_and_no_tempo_change_reads_one_again() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, crate::NodeKind::AudioTrack, "T").unwrap();
    let clip = crate::Clip {
        asset: "a".into(),
        length: 9,
        ..Default::default()
    };
    p.add_clip(t, &clip).unwrap();
    let clips = |p: &Project| p.snapshot().roots[0].clips.clone();
    let before = clips(&p);
    p.add_meter(3, meter(7, 8)).unwrap();
    assert!(Arc::ptr_eq(&before, &clips(&p)));
}

#[test]
fn meters_are_added_changed_and_taken_away_by_bar() {
    let mut p = Project::new(Some(1)).unwrap();
    p.add_meter(5, meter(7, 8)).unwrap();
    p.add_meter(5, meter(5, 8)).unwrap();
    p.add_meter(1, meter(3, 4)).unwrap();
    let map = p.tempo_map();
    let all: Vec<String> = map
        .meters()
        .iter()
        .map(|m| format!("{}:{}", m.bar, m.meter))
        .collect();
    assert_eq!(all, ["1:3/4", "5:5/8"]);
    for bad in [0, -1, MAX_METER_BAR + 1, i64::MAX] {
        assert!(p.add_meter(bad, meter(4, 4)).is_err());
        assert!(p.remove_meter(bad).is_err());
    }
    assert!(p.add_meter(2, meter(4, 3)).is_err());
    assert!(p.remove_meter(1).is_err());
    p.remove_meter(5).unwrap();
    assert!(p.remove_meter(5).is_err());
    assert_eq!(p.tempo_map().meters().len(), 1);
}

#[test]
fn tempo_changes_off_the_map_are_refused() {
    let mut p = Project::new(Some(1)).unwrap();
    for (at, bpm) in [
        (-1, 90.0),
        (MAX_TICK + 1, 90.0),
        (0, f64::NAN),
        (960, f64::INFINITY),
    ] {
        assert!(p.add_tempo(at, bpm, false).is_err());
    }
    assert!(p.set_tempo(f64::NAN).is_err());
    assert!(p.remove_tempo(&TempoId("nope".into())).is_err());
    assert!(
        p.song().get("clips_tempo").is_none(),
        "refused before anything changed"
    );
    // One there already is changed, not doubled.
    let a = p.add_tempo(960, 90.0, false).unwrap();
    assert_eq!(p.add_tempo(960, 5.0, true).unwrap(), a);
    let map = p.tempo_map();
    assert_eq!((map.tempos().len(), map.tempos()[1].bpm), (2, 20.0));
}

#[test]
fn ten_thousand_changes_are_the_most_a_song_takes() {
    let mut p = Project::new(Some(1)).unwrap();
    let song = p.song();
    for k in 0..MAX_CHANGES + 50 {
        let v = vec![
            LoroValue::Double(k as f64 * 0.5 + 1.0),
            LoroValue::Double(90.0),
        ];
        song.insert(&format!("{TEMPO}x{k}"), LoroValue::List(v.into()))
            .unwrap();
    }
    p.doc().commit();
    assert_eq!(p.tempo_map().tempos().len(), MAX_CHANGES);
    assert!(p.add_tempo(1, 100.0, false).is_err());
}

#[test]
fn damaged_changes_are_left_out() {
    let p = Project::new(Some(1)).unwrap();
    let song = p.song();
    let list = |v: Vec<LoroValue>| LoroValue::List(v.into());
    let d = LoroValue::Double;
    for (k, v) in [
        ("tempo_map/", list(vec![d(4.0), d(90.0)])),
        ("tempo_map/start", list(vec![d(4.0), d(90.0)])),
        ("tempo_map/a", list(vec![])),
        ("tempo_map/b", list(vec![d(f64::NAN), d(90.0)])),
        ("tempo_map/c", list(vec![d(-3.0), d(90.0)])),
        ("tempo_map/d", d(3.0)),
        ("tempo_map/e", list(vec![d(1e300), d(90.0)])),
        (
            "tempo_map/ok",
            list(vec![d(4.0), d(1e9), LoroValue::Bool(true)]),
        ),
        ("meter_map/x", list(vec![d(3.0), d(4.0)])),
        ("meter_map/05", list(vec![d(3.0), d(4.0)])),
        ("meter_map/-2", list(vec![d(3.0), d(4.0)])),
        ("meter_map/7", list(vec![d(f64::NAN), d(4.0)])),
        ("meter_map/8", list(vec![d(3000.0), d(5.0)])),
    ] {
        song.insert(k, v).unwrap();
    }
    p.doc().commit();
    let map = p.tempo_map();
    assert_eq!(map.tempos().len(), 2);
    assert_eq!(map.tempos()[1].bpm, 999.0);
    assert_eq!(map.meters().len(), 2);
    assert_eq!(map.meters()[1].meter, meter(32, 4));
    assert!(matches!(
        song.get("tempo_map/a"),
        Some(ValueOrContainer::Value(_))
    ));
}

#[test]
fn the_tempo_changes_after_a_track_with_clips_is_deleted_and_brought_back() {
    let mut a = Project::new(Some(1)).unwrap();
    let track = a
        .add_node(None, crate::NodeKind::AudioTrack, "Gtr")
        .unwrap();
    let clip = crate::Clip {
        start: 96_000,
        length: 48_000,
        asset: "take".into(),
        ..Default::default()
    };
    a.add_clip(track, &clip).unwrap();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    a.delete_node(track).unwrap();
    b.import(&a.export_updates().unwrap()).unwrap();
    b.set_tempo(60.0).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    assert!(a.undo().unwrap());
    let s = a.snapshot();
    let c = &s.roots[0].clips[0];
    assert_eq!((c.start, c.length), (192_000, 96_000), "still bar 2");
}
