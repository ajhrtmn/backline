use super::*;

fn names(s: &ProjectSnapshot) -> Vec<(usize, String)> {
    s.walk()
        .into_iter()
        .map(|(d, n)| (d, n.name.clone()))
        .collect()
}

#[test]
fn demo_project_has_nested_scopes() {
    let p = demo_project(Some(1)).unwrap();
    let s = p.snapshot();
    assert_eq!(
        names(&s),
        vec![
            (0, "Drums".into()),
            (1, "Kick In".into()),
            (1, "Snare Top".into()),
            (1, "Cymbals".into()),
            (2, "Hi-Hat".into()),
            (2, "Overheads".into()),
            (0, "Guitars".into()),
            (1, "Gtr L".into()),
            (1, "Gtr R".into()),
            (0, "Bass Synth".into()),
            (0, "Vox Lead".into()),
        ]
    );
    assert_eq!(s.roots[0].children[0].clips.len(), 1);
    assert_eq!(s.roots[3].clips[0].gain_db, -2.0);
}

#[test]
fn tracks_cannot_hold_tracks_and_stacks_cannot_hold_clips() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "A").unwrap();
    let s = p.add_node(None, NodeKind::FolderStack, "S").unwrap();
    assert!(matches!(
        p.add_node(Some(t), NodeKind::AudioTrack, "B"),
        Err(ModelError::NotAScope(..))
    ));
    let clip = Clip {
        asset: "x".into(),
        start: 0,
        length: 1,
        offset: 0,
        gain_db: 0.0,
        ..Default::default()
    };
    assert!(matches!(
        p.add_clip(s, &clip),
        Err(ModelError::NotATrack(..))
    ));
}

#[test]
fn save_and_load_round_trip() {
    let p = demo_project(Some(1)).unwrap();
    let bytes = p.save().unwrap();
    let q = Project::load(&bytes, Some(2)).unwrap();
    assert_eq!(p.snapshot(), q.snapshot());
}

#[test]
fn concurrent_scope_moves_never_cycle() {
    let mut a = Project::new(Some(1)).unwrap();
    let s1 = a.add_node(None, NodeKind::SummingStack, "One").unwrap();
    let s2 = a.add_node(None, NodeKind::SummingStack, "Two").unwrap();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    a.move_node(s1, Some(s2), None).unwrap();
    b.move_node(s2, Some(s1), None).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    b.import(&a.export_updates().unwrap()).unwrap();
    let (sa, sb) = (a.snapshot(), b.snapshot());
    assert_eq!(sa, sb, "both peers converge");
    assert_eq!(
        sa.roots.len(),
        1,
        "one stack ends up inside the other, no cycle"
    );
    assert_eq!(sa.roots[0].children.len(), 1);
}

#[test]
fn undo_is_per_user() {
    let mut a = Project::new(Some(1)).unwrap();
    let t = a.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    b.rename(t, "Bass").unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    a.set_fader_db(t, -6.0).unwrap();
    assert!(a.undo().unwrap());
    let s = a.snapshot();
    assert_eq!(s.roots[0].fader_db, 0.0, "my fader move is undone");
    assert_eq!(s.roots[0].name, "Bass", "their rename stays");
}

#[test]
fn versions_and_alternates() {
    let mut p = demo_project(Some(1)).unwrap();
    let v1 = p.save_version("First rough", 1_000).unwrap();
    let vox = p.snapshot().roots[3].id;
    p.rename(vox, "Vox Double").unwrap();
    p.set_fader_db(vox, -3.0).unwrap();
    let v2 = p.save_version("Doubled vox", 2_000).unwrap();

    let names: Vec<_> = p.versions().into_iter().map(|v| v.name).collect();
    assert_eq!(names, vec!["First rough", "Doubled vox"]);

    let then = p.snapshot_at(&v1.id).unwrap();
    assert_eq!(then.roots[3].name, "Vox Lead");
    assert_eq!(
        p.snapshot().roots[3].name,
        "Vox Double",
        "looking back changes nothing"
    );

    // Alternate from v1 edits the guitars; merging it back keeps both lines of work.
    let mut alt = p.fork_alternate(&v1.id, Some(7)).unwrap();
    let gtr = alt.snapshot().roots[1].id;
    alt.set_mute(gtr, true).unwrap();
    p.import(&alt.export_updates().unwrap()).unwrap();
    let s = p.snapshot();
    assert!(s.roots[1].mute);
    assert_eq!(s.roots[3].name, "Vox Double");
    assert!(p.snapshot_at(&v2.id).is_ok());
}

#[test]
fn restore_version_keeps_every_version_and_undoes_in_one_step() {
    let mut p = Project::new(Some(1)).unwrap();
    let kick = p.add_node(None, NodeKind::AudioTrack, "Kick").unwrap();
    p.set_fader_db(kick, -6.0).unwrap();
    let rough = p.save_version("rough mix", 1_000).unwrap();

    p.set_fader_db(kick, 2.0).unwrap();
    p.add_node(None, NodeKind::AudioTrack, "Shaker").unwrap();
    let later = p.save_version("louder kick", 2_000).unwrap();
    let before = p.snapshot();

    let safety = p.restore_version(&rough.id, 3_000).unwrap();
    let s = p.snapshot();
    assert_eq!(s.roots.len(), 1, "Shaker came after the rough mix");
    assert_eq!(s.roots[0].fader_db, -6.0);

    // Every Version survives, including the later one and the safety Version.
    let ids: Vec<_> = p.versions().into_iter().map(|v| v.id).collect();
    assert!(ids.contains(&rough.id) && ids.contains(&later.id) && ids.contains(&safety.id));
    assert!(safety.name.contains("rough mix"));
    assert_eq!(p.snapshot_at(&safety.id).unwrap().roots, before.roots);

    // Restoring forward works too, and one undo reverses a restore.
    p.restore_version(&later.id, 4_000).unwrap();
    assert_eq!(p.snapshot().roots, before.roots);
    assert!(p.undo().unwrap());
    assert_eq!(
        p.snapshot().roots.len(),
        1,
        "undo went back to the restored rough mix"
    );

    // The restore syncs to a collaborator like any other edit.
    let mut q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    assert_eq!(q.snapshot(), p.snapshot());
    assert!(q.restore_version("v0-nope", 5_000).is_err());
}

#[test]
fn nesting_is_limited_when_editing() {
    let mut p = Project::new(Some(1)).unwrap();
    let mut parent = p.add_node(None, NodeKind::FolderStack, "0").unwrap();
    let mut made = 1;
    while let Ok(n) = p.add_node(Some(parent), NodeKind::FolderStack, &made.to_string()) {
        parent = n;
        made += 1;
        assert!(made <= limits::MAX_DEPTH, "nesting never stopped");
    }
    assert_eq!(made, limits::MAX_DEPTH);
    // Moving a two-level stack under the deepest one is refused too.
    let a = p.add_node(None, NodeKind::FolderStack, "a").unwrap();
    p.add_node(Some(a), NodeKind::AudioTrack, "b").unwrap();
    assert!(p.move_node(a, Some(parent), None).is_err());
}

#[test]
fn a_hostile_document_is_safe_to_read() {
    let p = Project::new(Some(1)).unwrap();
    let tree = p.tree();
    // 20,000 levels deep, written straight into the CRDT (bypassing the
    // editing limits, as a hand-crafted file would). Unbounded recursion
    // would overflow the stack here.
    let mut parent = TreeParentId::Root;
    for _ in 0..20_000 {
        let id = tree.create(parent).unwrap();
        let m = tree.get_meta(id).unwrap();
        m.insert("kind", "folder_stack").unwrap();
        m.insert("fader_db", f64::NAN).unwrap();
        m.insert("pan", f64::INFINITY).unwrap();
        m.insert("name", "x\u{0}\u{7}y").unwrap();
        parent = TreeParentId::Node(id);
    }
    let song = p.doc().get_map("song");
    song.insert("sample_rate", 1.0).unwrap();
    song.insert("tempo_bpm", f64::NAN).unwrap();
    p.doc().commit();

    let s = p.snapshot();
    let all = s.walk();
    assert_eq!(
        all.iter().map(|(d, _)| *d).max(),
        Some(limits::MAX_DEPTH - 1)
    );
    assert!(all.iter().all(|(_, n)| n.fader_db == 0.0 && n.pan == 0.0));
    assert_eq!(all[0].1.name, "xy");
    assert_eq!(s.sample_rate, 48_000);
    assert_eq!(s.tempo.start_bpm(), 120.0);
    // And it survives a save/load round trip without growing new problems.
    let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    assert_eq!(q.snapshot(), s);
}

#[test]
fn bad_values_are_refused_or_clamped() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
    assert!(p.set_fader_db(t, f64::NAN).is_err());
    assert!(p.set_pan(t, f64::NEG_INFINITY).is_err());
    p.set_fader_db(t, 500.0).unwrap();
    assert_eq!(p.snapshot().roots[0].fader_db, limits::FADER_MAX_DB);
    let clip = |start, length, gain_db| Clip {
        asset: "a".into(),
        start,
        length,
        offset: 0,
        gain_db,
        ..Default::default()
    };
    assert!(p.add_clip(t, &clip(-1, 10, 0.0)).is_err());
    assert!(p.add_clip(t, &clip(0, 0, 0.0)).is_err());
    assert!(p.add_clip(t, &clip(0, 10, f64::NAN)).is_err());
    p.add_clip(t, &clip(0, 10, 1e9)).unwrap();
    assert_eq!(
        p.snapshot().roots[0].clips[0].gain_db,
        limits::CLIP_GAIN_MAX_DB
    );
    p.rename(t, &"n".repeat(10_000)).unwrap();
    assert_eq!(
        p.snapshot().roots[0].name.chars().count(),
        limits::NAME_MAX_CHARS
    );
}

/// The same for everything on a strip: each setting is changed while the
/// cache holds the track, then undone and redone.
#[test]
fn cached_strips_match_a_fresh_read_after_every_setting() {
    type Edit = fn(&mut Project, NodeId, NodeId, NodeId) -> Result<()>;
    let edits: &[(&str, Edit)] = &[
        ("name", |p, t, _, _| p.rename(t, "New")),
        ("fader", |p, t, _, _| p.set_fader_db(t, -7.0)),
        ("pan", |p, t, _, _| p.set_pan(t, 0.5)),
        ("mute", |p, t, _, _| p.set_mute(t, true)),
        ("solo", |p, t, _, _| p.set_solo(t, true)),
        ("mono", |p, t, _, _| p.set_mono(t, true)),
        ("off", |p, t, _, _| p.set_active(t, false)),
        ("meter", |p, t, _, _| p.set_meter_pre(t, true)),
        ("monitor", |p, t, _, _| p.set_monitor(t, false)),
        ("armed", |p, t, _, _| p.set_armed(t, true)),
        ("input", |p, t, _, _| p.set_input(t, Input::Mono(3))),
        ("output", |p, t, bus, _| p.set_output(t, Output::Bus(bus))),
        ("a new send", |p, t, bus, _| p.set_send(t, bus, -3.0, false)),
        ("a send's level", |p, t, bus, _| {
            p.set_send(t, bus, -9.0, true)
        }),
        ("no send", |p, t, bus, _| p.remove_send(t, bus)),
        ("inserts", |p, t, _, _| {
            let one = Insert::new("gain", vec![("gain_db".into(), 1.0)]);
            p.set_inserts(t, &[one.clone(), one])
        }),
        ("an insert's setting", |p, t, _, _| {
            p.set_insert_param(t, 1, "gain_db", 4.0)
        }),
        ("bypass", |p, t, _, _| p.set_insert_bypass(t, 0, true)),
        ("insert order", |p, t, _, _| p.move_insert(t, 0, 1)),
        ("no insert", |p, t, _, _| p.remove_insert(t, 0).map(|_| ())),
        ("freeze", |p, t, _, _| p.set_frozen(t, Some(("f", 10)))),
        ("no freeze", |p, t, _, _| p.set_frozen(t, None)),
        ("instrument", |p, _, _, keys| {
            p.set_instrument(
                keys,
                Some(&Insert::new("synth", vec![("cutoff".into(), 1.0)])),
            )
        }),
        ("an instrument's setting", |p, _, _, keys| {
            p.set_instrument_param(keys, "cutoff", 0.5)
        }),
        ("MIDI FX", |p, _, _, keys| {
            p.set_midi_fx(keys, &[Insert::new("arp", vec![("rate".into(), 1.0)])])
        }),
        ("a MIDI FX's setting", |p, _, _, keys| {
            p.set_midi_fx_param(keys, 0, "rate", 2.0)
        }),
        ("a move into a stack", |p, t, bus, _| {
            p.move_node(t, Some(bus), None)
        }),
        ("a delete", |p, t, _, _| p.delete_node(t)),
    ];
    let mut p = Project::new(Some(1)).unwrap();
    let bus = p.add_node(None, NodeKind::SummingStack, "Bus").unwrap();
    let inner = p.add_node(Some(bus), NodeKind::FolderStack, "In").unwrap();
    let t = p.add_node(Some(inner), NodeKind::AudioTrack, "T").unwrap();
    let keys = p.add_node(None, NodeKind::InstrumentTrack, "K").unwrap();
    let mut before = p.snapshot();
    for (what, edit) in edits {
        edit(&mut p, t, bus, keys).unwrap_or_else(|e| panic!("{what}: {e}"));
        let after = p.snapshot();
        assert_ne!(after, before, "{what} changed nothing");
        assert_eq!(after, snapshot_of(&p.doc), "after {what}");
        if p.undo().unwrap() {
            assert_eq!(p.snapshot(), snapshot_of(&p.doc), "after undoing {what}");
            p.redo().unwrap();
            assert_eq!(p.snapshot(), snapshot_of(&p.doc), "after redoing {what}");
        }
        before = p.snapshot();
    }
    // The deleted track isn't kept: only the bus, the stack in it and the
    // keys, and the keys' clip list.
    assert_eq!(p.cache.sizes(), (3, 1));
    // Back through all of it, deleted track included.
    while p.undo().unwrap() {
        assert_eq!(p.snapshot(), snapshot_of(&p.doc), "on the way back");
    }
}

/// The snapshot keeps clip lists between calls (`cache.rs`); after every kind
/// of change it must equal a fresh read of the document.
#[test]
fn cached_snapshots_match_a_fresh_read_after_every_kind_of_change() {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.add_node(None, NodeKind::AudioTrack, "A").unwrap();
    let b = p.add_node(None, NodeKind::AudioTrack, "B").unwrap();
    let fresh = |p: &Project| snapshot_of(&p.doc);
    let check = |p: &Project, what: &str| assert_eq!(p.snapshot(), fresh(p), "after {what}");
    let c1 = p
        .add_clip(
            a,
            &Clip {
                asset: "x".into(),
                start: 0,
                length: 100,
                ..Default::default()
            },
        )
        .unwrap();
    check(&p, "adding a clip");
    let c2 = p
        .add_clip(
            b,
            &Clip {
                asset: "y".into(),
                start: 50,
                length: 100,
                ..Default::default()
            },
        )
        .unwrap();
    check(&p, "adding to another track");
    p.set_fade(&c1, Edge::Start, 10, FadeShape::SCurve).unwrap();
    check(&p, "a field change");
    p.move_clip(&c1, 500, Some(b)).unwrap();
    check(&p, "a move between tracks");
    let right = p.split_clip(&c2, 100).unwrap();
    check(&p, "a split");
    p.delete_clip(&right).unwrap();
    check(&p, "a delete");
    p.undo().unwrap();
    check(&p, "undo");
    p.redo().unwrap();
    check(&p, "redo");
    let v = p.save_version("one", 1).unwrap();
    p.set_clip_gain(&c1, -6.0).unwrap();
    check(&p, "gain");
    p.restore_version(&v.id, 2).unwrap();
    check(&p, "restoring a version");

    // Someone else's change arriving.
    let mut other = Project::load(&p.save().unwrap(), Some(9)).unwrap();
    other.trim_clip(&c1, Edge::End, 550).unwrap();
    p.import(&other.export_updates().unwrap()).unwrap();
    check(&p, "importing another peer's edit");
    assert_eq!(p.clip(&c1).unwrap().1.length, 50);

    p.delete_node(b).unwrap();
    check(&p, "deleting a track");
    p.together(|p| {
        let c = p.add_clip(
            a,
            &Clip {
                asset: "z".into(),
                start: 0,
                length: 5,
                ..Default::default()
            },
        )?;
        p.set_clip_gain(&c, 3.0)
    })
    .unwrap();
    check(&p, "a grouped edit");
}

#[test]
fn a_song_stops_at_the_track_ceiling() {
    let mut p = Project::new(Some(1)).unwrap();
    for i in 0..limits::MAX_NODES {
        p.add_node(None, NodeKind::AudioTrack, &format!("T{i}"))
            .unwrap();
    }
    let e = p.add_node(None, NodeKind::AudioTrack, "one too many");
    assert!(e.is_err(), "the ceiling holds");
    assert_eq!(p.snapshot().roots.len(), limits::MAX_NODES);
}

#[test]
fn a_track_is_heard_while_it_records_if_its_stacks_are_on_too() {
    let mut p = Project::new(Some(1)).unwrap();
    let outer = p.add_node(None, NodeKind::FolderStack, "Outer").unwrap();
    let inner = p.add_node(Some(outer), NodeKind::SummingStack, "Inner");
    let inner = inner.unwrap();
    let a = p.add_node(Some(inner), NodeKind::AudioTrack, "A").unwrap();
    let b = p.add_node(None, NodeKind::AudioTrack, "B").unwrap();
    let gone = p.add_node(None, NodeKind::AudioTrack, "Gone").unwrap();
    p.delete_node(gone).unwrap();
    let heard = |p: &Project| p.snapshot().monitored(&[a, b, gone, a]);
    // As in every song made before there was a switch.
    assert_eq!(heard(&p), [true, true, false, true]);
    for stack in [outer, inner] {
        p.set_monitor(stack, false).unwrap();
        assert_eq!(heard(&p), [false, true, false, false]);
        assert!(
            p.snapshot().find(a).unwrap().monitor,
            "its own is untouched"
        );
        p.set_monitor(stack, true).unwrap();
    }
    p.set_monitor(a, false).unwrap();
    p.move_node(a, None, None).unwrap();
    assert_eq!(heard(&p), [false, true, false, false]);
    let q = Project::load(&p.save().unwrap(), None).unwrap();
    assert_eq!(heard(&q), [false, true, false, false], "kept with the song");
    for k in [
        NodeKind::InstrumentTrack,
        NodeKind::AuxTrack,
        NodeKind::VcaTrack,
    ] {
        let n = p.add_node(None, k, "X").unwrap();
        assert!(p.set_monitor(n, false).is_err(), "{k:?}");
    }
    assert!(p.set_monitor(gone, false).is_err());
}

#[test]
fn an_alternate_goes_on_under_a_peer_id_nobody_has_used() {
    let mut p = Project::new(Some(1)).unwrap();
    p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let v = p.save_version("v", 1).unwrap();
    assert!(p.fork_now(Some(1)).is_err(), "the song's own");
    assert!(p.fork_alternate(&v.id, Some(1)).is_err());
    let a = p.fork_now(Some(2)).unwrap();
    assert!(a.has_edits_by(1) && a.has_edits_by(2) && !p.has_edits_by(2));
    assert!(a.fork_now(Some(1)).is_err(), "one from its history");
    assert!(a.began_as(2) && !a.began_as(1) && !p.began_as(1) && !p.began_as(9));
    // It stays so: through edits, a Version from before it, and a file.
    let mut b = a.fork_now(Some(3)).unwrap();
    b.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    b.restore_version(&v.id, 2).unwrap();
    while b.undo().unwrap() {}
    b.set_title("B").unwrap();
    let b = Project::load(&b.save().unwrap(), Some(3)).unwrap();
    assert!(b.began_as(2) && b.began_as(3) && !b.began_as(1));
    // Left to chance, they all differ.
    let ids: std::collections::HashSet<u64> = (0..50)
        .map(|_| p.fork_now(None).unwrap().peer_id())
        .chain([1])
        .collect();
    assert_eq!(ids.len(), 51);
}

#[test]
fn an_alternate_of_now_is_the_song_with_no_undo_of_its_own() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let mut a = p.fork_now(Some(2)).unwrap();
    assert_eq!(a.snapshot(), p.snapshot());
    assert!(!a.undo().unwrap(), "what came before isn't its to undo");
    a.rename(t, "Lead").unwrap();
    assert_eq!(p.snapshot().roots[0].name, "Vox");
    assert!(a.undo().unwrap());
    assert_eq!(a.snapshot(), p.snapshot());
    assert!(p.undo().unwrap());
    assert_eq!((p.snapshot().roots.len(), a.snapshot().roots.len()), (0, 1));
}

#[test]
fn versions_made_in_one_millisecond_are_all_kept() {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.save_version("a", 7).unwrap();
    p.set_title("Later").unwrap();
    p.save_version("b", 7).unwrap();
    p.restore_version(&a.id, 7).unwrap();
    let names: Vec<_> = p.versions().into_iter().map(|v| v.name).collect();
    assert_eq!(names, ["a", "b", "Before restoring “a”"]);
}

#[test]
fn versions_backline_makes_by_itself_are_marked() {
    let mut p = Project::new(Some(1)).unwrap();
    let v = p.save_version("rough mix", 1).unwrap();
    p.restore_version(&v.id, 2).unwrap();
    let made: Vec<bool> = p.versions().iter().map(|v| v.automatic).collect();
    assert_eq!(made, [false, true]);
    // From before they were marked: known by their name.
    p.save_version("Before restoring \u{201c}old\u{201d}", 3)
        .unwrap();
    p.save_version("Before restoring the chorus", 4).unwrap();
    let made: Vec<bool> = p.versions().iter().map(|v| v.automatic).collect();
    assert_eq!(made, [false, true, true, false]);
}

#[test]
fn a_mark_moves_with_edits_only() {
    let mut p = Project::new(Some(1)).unwrap();
    let was = p.mark();
    let _ = (p.snapshot(), p.save().unwrap());
    assert_eq!(p.mark(), was);
    p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    assert_ne!(p.mark(), was);
}

/// Edits that come to nothing, in a group that fails: what was done before
/// them isn't taken back with them.
#[test]
fn a_failure_that_changed_nothing_undoes_nothing() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    p.set_fader_db(t, -6.0).unwrap();
    let was = p.snapshot();
    let failed: Result<()> = p.together(|p| {
        p.set_fader_db(t, 3.0)?;
        p.set_fader_db(t, -6.0)?;
        Err(ModelError::Invalid("no".into()))
    });
    assert!(failed.is_err());
    assert_eq!(p.snapshot(), was);
    p.undo().unwrap();
    assert_eq!(p.snapshot().roots[0].fader_db, 0.0);

    // Also after something that's two steps and undone as one.
    let v = p.save_version("v", 1).unwrap();
    p.set_fader_db(t, -9.0).unwrap();
    p.delete_node(t).unwrap();
    let was = p.snapshot();
    p.restore_version(&v.id, 2).unwrap();
    let restored = p.snapshot();
    let failed: Result<()> = p.together(|p| {
        p.set_fader_db(t, 3.0)?;
        p.set_fader_db(t, 0.0)?;
        Err(ModelError::Invalid("no".into()))
    });
    assert!(failed.is_err());
    assert_eq!(p.snapshot(), restored);
    p.undo().unwrap();
    assert_eq!(p.snapshot(), was);
}
