//! What goes into a template comes out of it, and nothing in a file can
//! hurt a song.

use bl_model::{Input, Insert, Modulator, NodeKind, Output, Project, Strip};
use bl_templates::{apply, capture, Kind, Template};
use proptest::prelude::*;

fn band() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    p.set_tempo(92.0).unwrap();
    p.set_meter("6/8".parse().unwrap()).unwrap();
    p.set_key(Some("A minor".parse().unwrap())).unwrap();
    p.set_strip_default("audio_track", Some("vocal")).unwrap();
    let plate = p.add_node(None, NodeKind::AuxTrack, "Plate").unwrap();
    let drums = p.add_node(None, NodeKind::SummingStack, "Drums").unwrap();
    let kick = p
        .add_node(Some(drums), NodeKind::AudioTrack, "Kick")
        .unwrap();
    let bass = p.add_node(None, NodeKind::AudioTrack, "Bass").unwrap();
    let keys = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    p.set_input(bass, Input::Mono(2)).unwrap();
    p.set_fader_db(bass, -4.5).unwrap();
    p.set_pan(bass, 0.25).unwrap();
    p.set_active(keys, false).unwrap();
    p.set_output(bass, Output::Bus(drums)).unwrap();
    p.set_send(kick, plate, -9.0, true).unwrap();
    p.set_send(bass, plate, -20.0, false).unwrap();
    let mut comp = Insert::new("compressor", vec![("ratio".into(), 4.0)]);
    comp.sidechain = Some(kick);
    comp.gain_match = true;
    comp.mix = 37.5;
    comp.state = Some("a".repeat(64));
    let mut lfo = Modulator::new("lfo", vec![("rate".into(), 2.0)]);
    lfo.targets = vec![("threshold".into(), -0.5)];
    comp.modulators = vec![lfo];
    p.set_inserts(bass, &[comp]).unwrap();
    p.set_instrument(
        keys,
        Some(&Insert::new("synth", vec![("cutoff".into(), 800.0)])),
    )
    .unwrap();
    p.set_midi_fx(keys, &[Insert::new("arp", vec![])]).unwrap();
    p.set_inserts(Strip::Master, &[Insert::new("limiter", vec![])])
        .unwrap();
    p
}

/// A song's setup without the ids, which differ from song to song.
fn text(p: &Project) -> String {
    capture::song("x", p).write().unwrap()
}

#[test]
fn a_song_made_from_a_songs_template_is_set_up_the_same() {
    let p = band();
    let t = capture::song("Band", &p);
    let read = Template::read(t.write().unwrap().as_bytes()).unwrap();
    assert_eq!(read, t);
    let mut q = Project::new(Some(2)).unwrap();
    let added = apply::fill(&mut q, &read).unwrap();
    assert!(added.missing.is_empty(), "{:?}", added.missing);
    assert_eq!(text(&q), text(&p));
    let s = q.snapshot();
    let (bass, kick, drums) = (&s.roots[2], &s.roots[1].children[0], &s.roots[1]);
    assert_eq!(bass.output, Output::Bus(drums.id));
    assert_eq!(bass.inserts[0].sidechain, Some(kick.id));
    assert_eq!(kick.sends[0].to, s.roots[0].id);
}

#[test]
fn a_patch_finds_its_buses_by_name_and_says_which_are_missing() {
    let p = band();
    let s = p.snapshot();
    let t = capture::patch("Low end", &s.roots[2], &s);
    // A song with a plate, but no drums to go through or listen to.
    let mut q = Project::new(Some(2)).unwrap();
    q.add_node(None, NodeKind::AuxTrack, "plate").unwrap();
    q.add_node(None, NodeKind::AudioTrack, "bass").unwrap();
    let added = apply::add(&mut q, &t, None).unwrap();
    assert_eq!(added.missing, ["Drums", "Kick"]);
    let s = q.snapshot();
    assert_eq!(s.roots[2].name, "Bass 2", "the name was taken");
    assert_eq!(s.roots[2].sends[0].to, s.roots[0].id);
    assert_eq!(s.roots[2].output, Output::Main);
    assert!(q.undo().unwrap());
    assert_eq!(q.snapshot().roots.len(), 2, "one undo step");
}

#[test]
fn a_patch_put_on_a_track_changes_its_sound_and_nothing_else() {
    let p = band();
    let s = p.snapshot();
    let bass = capture::patch("Low end", &s.roots[2], &s);
    let keys = capture::patch("Pad", &s.roots[3], &s);
    let drums = capture::patch("Kit", &s.roots[1], &s);
    let mut q = band();
    let kick = q.snapshot().roots[1].children[0].id;
    let vox = q.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    q.set_fader_db(vox, -2.0).unwrap();
    q.set_mono(vox, true).unwrap();
    q.set_inserts(
        vox,
        &[Insert::new("eq", vec![]), Insert::new("gate", vec![])],
    )
    .unwrap();
    let before = q.snapshot().find(vox).unwrap().clone();
    apply::put_on(&mut q, &bass, vox).unwrap();
    let now = q.snapshot().find(vox).unwrap().clone();
    assert_eq!(
        (now.name.as_str(), now.fader_db, now.pan),
        ("Vox", -2.0, 0.0)
    );
    assert!(!now.mono && now.output == Output::Main && now.input == before.input);
    assert_eq!(now.inserts.len(), 1);
    assert_eq!(now.inserts[0].sidechain, Some(kick));
    assert_eq!(now.sends.len(), 1);
    assert!(q.undo().unwrap());
    assert_eq!(q.snapshot().find(vox).unwrap(), &before, "one undo step");
    for wrong in [&keys, &drums] {
        assert!(apply::put_on(&mut q, wrong, vox).is_err());
    }
    let ks = q.snapshot().roots[3].id;
    assert!(
        apply::put_on(&mut q, &bass, ks).is_err(),
        "it would fall silent"
    );
    assert_eq!(q.snapshot().find(vox).unwrap(), &before);
}

#[test]
fn a_template_that_fails_half_way_leaves_the_song_alone() {
    let mut p = band();
    let before = p.snapshot();
    for bad in [
        // A track inside a track, two tracks with one number, a kind nobody
        // knows, and a send that comes back round to itself.
        r#"[{"id":1,"kind":"audio_track","name":"a","tracks":[{"id":2,"kind":"audio_track","name":"b"}]}]"#,
        r#"[{"id":1,"kind":"summing_stack","name":"a","tracks":[{"id":1,"kind":"audio_track","name":"b"}]}]"#,
        r#"[{"id":1,"kind":"theremin","name":"a"}]"#,
        r#"[{"id":1,"kind":"summing_stack","name":"s","tracks":[{"id":2,"kind":"aux_track","name":"a","sends":[{"to":3,"level_db":0}]},{"id":3,"kind":"aux_track","name":"b","sends":[{"to":2,"level_db":0}]}]}]"#,
    ] {
        let text = format!(
            r#"{{"format":"backline-template","version":1,"kind":"patch","name":"x","tracks":{bad}}}"#
        );
        let t = Template::read(text.as_bytes()).unwrap();
        assert!(apply::add(&mut p, &t, None).is_err(), "{bad}");
        assert_eq!(p.snapshot(), before, "{bad}");
    }
}

#[test]
fn files_that_are_not_templates_say_so() {
    let why = |t: &str| Template::read(t.as_bytes()).unwrap_err();
    assert!(why("").contains("can't be read"));
    assert!(why("{}").contains("isn't a Backline template"));
    assert!(why(r#"{"format":"backline-template","version":9,"kind":"macro"}"#).contains("newer"));
    assert!(
        why(r#"{"format":"backline-template","version":1,"kind":"song","name":"x"}"#)
            .contains("settings are missing")
    );
    assert!(
        why(r#"{"format":"backline-template","version":1,"kind":"patch","name":"x"}"#)
            .contains("one track")
    );
    // Deeper than any song goes: an error, not a crash.
    let deep = r#"{"id":1,"kind":"summing_stack","name":"a","tracks":["#.repeat(5_000);
    assert!(why(&format!(
        r#"{{"format":"backline-template","version":1,"kind":"patch","name":"x","tracks":[{deep}"#
    ))
    .contains("can't be read"));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// A damaged file is refused, or gives a song within its limits that
    /// saves and loads.
    #[test]
    fn damaged_templates_never_hurt_a_song(
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6),
        swaps in proptest::collection::vec((any::<prop::sample::Index>(), prop::sample::select(vec![
            "-1e300", "1e300", "0", "-1", "4294967295", "\"\"", "null", "[]", "true",
        ])), 0..4),
    ) {
        let mut text = capture::song("Band", &band()).write().unwrap();
        for (at, new) in swaps {
            // Swap one value (after ": ") for another.
            let spots: Vec<usize> = text.match_indices(": ").map(|(i, _)| i + 2).collect();
            let from = *at.get(&spots);
            let to = text[from..].find(['\n', ',']).map_or(text.len(), |n| from + n);
            text.replace_range(from..to, new);
        }
        let whole = text.clone();
        let mut bytes = text.into_bytes();
        for (at, v) in flips {
            let i = at.index(bytes.len());
            bytes[i] = v;
        }
        for b in [whole.as_bytes(), &bytes] {
            let Ok(t) = Template::read(b) else { continue };
            let mut p = Project::new(Some(3)).unwrap();
            let before = p.snapshot();
            if apply::fill(&mut p, &t).is_err() {
                prop_assert_eq!(p.snapshot(), before);
                continue;
            }
            let s = p.snapshot();
            for (_, n) in s.walk() {
                prop_assert!(n.fader_db.is_finite() && n.fader_db <= 12.0);
                prop_assert!((-1.0..=1.0).contains(&n.pan));
                prop_assert!(n.inserts.len() <= bl_model::MAX_INSERTS);
            }
            prop_assert_eq!(Project::load(&p.save().unwrap(), Some(4)).unwrap().snapshot(), s);
        }
    }
}

#[test]
fn a_file_reads_like_a_description() {
    let mut p = Project::new(Some(1)).unwrap();
    let v = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    p.set_inserts(v, &[Insert::new("eq", vec![("hiGain".into(), 2.0)])])
        .unwrap();
    let s = p.snapshot();
    let t = capture::patch("Vocal", &s.roots[0], &s);
    assert_eq!(t.kind, Kind::Patch);
    let text = t.write().unwrap();
    for quiet in ["mute", "sends", "fader", "modulators", "state", "null"] {
        assert!(!text.contains(quiet), "{quiet} says nothing here:\n{text}");
    }
}

#[test]
fn a_copy_is_set_up_the_same_right_below_and_has_no_clips() {
    let mut p = band();
    let bass = p.snapshot().roots[2].id;
    p.set_solo(bass, true).unwrap();
    p.set_monitor(bass, false).unwrap();
    p.set_armed(bass, true).unwrap();
    let clip = bl_model::Clip {
        asset: "a".into(),
        length: 48_000,
        ..Default::default()
    };
    p.add_clip(bass, &clip).unwrap();
    let before = p.snapshot();
    let copy = apply::duplicate(&mut p, bass).unwrap();
    let s = p.snapshot();
    let (one, two) = (&s.roots[2], &s.roots[3]);
    assert_eq!((one.id, two.id), (bass, copy));
    assert_eq!(two.name, "Bass 2");
    assert_eq!((one.clips.len(), two.clips.len()), (1, 0));
    assert!(!two.armed, "it would record the same thing twice");
    assert_eq!(
        (two.fader_db, two.pan, two.solo, two.monitor, two.input),
        (one.fader_db, one.pan, one.solo, one.monitor, one.input)
    );
    assert_eq!((&two.sends, two.output), (&one.sends, one.output));
    let (a, b) = (&one.inserts[0], &two.inserts[0]);
    assert_eq!(
        (&a.params, &a.state, a.mix, a.sidechain),
        (&b.params, &b.state, b.mix, b.sidechain)
    );
    assert_ne!(a.uid, b.uid, "a lane that moves one doesn't move the other");
    assert!(p.undo().unwrap());
    assert_eq!(p.snapshot(), before, "one step to undo");
}

/// Names can be there twice: the copy goes where the first one goes.
#[test]
fn a_copy_goes_to_the_same_buses_whatever_they_are_called() {
    let mut p = Project::new(Some(1)).unwrap();
    let _first = p.add_node(None, NodeKind::AuxTrack, "Verb").unwrap();
    let second = p.add_node(None, NodeKind::AuxTrack, "Verb").unwrap();
    let vox = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    p.set_send(vox, second, -9.0, false).unwrap();
    p.set_output(vox, Output::Bus(second)).unwrap();
    let copy = apply::duplicate(&mut p, vox).unwrap();
    let s = p.snapshot();
    let copy = s.find(copy).unwrap();
    assert_eq!(copy.sends[0].to, second);
    assert_eq!(copy.output, Output::Bus(second));
}

#[test]
fn a_copied_stack_brings_what_is_in_it_and_is_wired_to_itself() {
    let mut p = band();
    let drums = p.snapshot().roots[1].id;
    let kick = p.snapshot().roots[1].children[0].id;
    let snare = p
        .add_node(Some(drums), NodeKind::AudioTrack, "Snare")
        .unwrap();
    let mut gate = Insert::new("gate", vec![]);
    gate.sidechain = Some(kick);
    p.set_inserts(snare, &[gate]).unwrap();
    let copy = apply::duplicate(&mut p, drums).unwrap();
    let s = p.snapshot();
    assert_eq!(s.roots[2].id, copy);
    assert_eq!(s.roots[2].name, "Drums 2");
    let inside = &s.roots[2].children;
    assert_eq!(inside.len(), 2);
    assert_eq!(inside[0].name, "Kick");
    assert_eq!(inside[1].inserts[0].sidechain, Some(inside[0].id));
    // One inside a stack is copied inside it.
    let copy = apply::duplicate(&mut p, kick).unwrap();
    let s = p.snapshot();
    let names: Vec<_> = s.roots[1].children.iter().map(|n| &n.name[..]).collect();
    assert_eq!(names, ["Kick", "Kick 2", "Snare"]);
    assert_eq!(s.roots[1].children[1].id, copy);
}

#[test]
fn copies_count_on_from_the_number_they_have() {
    let mut p = Project::new(Some(1)).unwrap();
    let mut id = p.add_node(None, NodeKind::AudioTrack, "Audio 1").unwrap();
    for want in ["Audio 2", "Audio 3"] {
        id = apply::duplicate(&mut p, id).unwrap();
        assert_eq!(p.snapshot().find(id).unwrap().name, want);
    }
    for (name, want) in [
        ("808", "808 2"),
        (
            "Take 99999999999999999999999",
            "Take 99999999999999999999999 2",
        ),
        ("", " 2"),
        ("Gtr 007", "Gtr 8"),
    ] {
        let id = p.add_node(None, NodeKind::AudioTrack, name).unwrap();
        let id = apply::duplicate(&mut p, id).unwrap();
        assert_eq!(p.snapshot().find(id).unwrap().name.trim(), want.trim());
    }
}

#[test]
fn a_copy_there_is_no_room_for_leaves_the_song_as_it_was() {
    let mut p = Project::new(Some(1)).unwrap();
    let stack = p.add_node(None, NodeKind::FolderStack, "All").unwrap();
    while p.add_node(Some(stack), NodeKind::AudioTrack, "One").is_ok() {}
    let before = p.snapshot();
    let why = apply::duplicate(&mut p, stack).unwrap_err().to_string();
    assert!(why.contains("at most"), "{why}");
    assert_eq!(p.snapshot(), before);
    p.delete_node(stack).unwrap();
    assert!(apply::duplicate(&mut p, stack).is_err(), "it's gone");
}
