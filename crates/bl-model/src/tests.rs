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
