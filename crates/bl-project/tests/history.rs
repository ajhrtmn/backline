//! The song's life (M6 piece 14): marks of every Alternate, and the song at
//! any of them.

use bl_model::NodeKind;
use bl_project::history::Row;
use bl_project::ProjectBundle;

fn song() -> (tempfile::TempDir, ProjectBundle) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("Song.backline"), "Song", Some(1)).unwrap();
    b.project_mut()
        .add_node(None, NodeKind::AudioTrack, "Vox")
        .unwrap();
    (d, b)
}

fn marks(rows: &[Row]) -> Vec<(String, Vec<String>)> {
    let names = |r: &Row| r.marks.iter().map(|v| v.name.clone()).collect();
    rows.iter()
        .map(|r| (r.alternate.name.clone(), names(r)))
        .collect()
}

fn is(name: &str, all: &[&str]) -> (String, Vec<String>) {
    (name.into(), all.iter().map(|s| s.to_string()).collect())
}

#[test]
fn each_version_is_in_the_row_it_was_made_in() {
    let (_d, mut b) = song();
    b.project_mut().save_version("one", 1).unwrap();
    let edit = b.new_alternate("Edit", None, false, 2).unwrap();
    b.project_mut().save_version("two", 3).unwrap();
    let vox = b.project().snapshot().roots[0].id;
    b.project_mut().rename(vox, "Lead").unwrap();
    let three = b.project_mut().save_version("three", 4).unwrap();
    b.switch_alternate("song").unwrap();
    b.project_mut().save_version("four", 5).unwrap();
    let rows = b.history();
    let all = [is("Main", &["one", "four"]), is("Edit", &["two", "three"])];
    assert_eq!(marks(&rows), all);
    assert_eq!((rows[0].open, rows[1].open), (true, false));
    // Any of them can be looked at, and nothing is opened for it.
    let was = b.song_at(&edit, &three.id).unwrap();
    assert_eq!(was.roots[0].name, "Lead");
    assert_eq!(b.open_alternate().name, "Main");

    // The same from the files alone, twice: the second time from the marks.
    let root = b.root().to_path_buf();
    b.close().unwrap();
    let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
    for _ in 0..2 {
        assert_eq!(marks(&b.history()), all);
    }
    assert_eq!(b.song_at(&edit, &three.id).unwrap(), was);
    // One that's written to since is read again.
    b.switch_alternate(&edit).unwrap();
    b.project_mut().save_version("five", 6).unwrap();
    b.switch_alternate("song").unwrap();
    assert_eq!(
        marks(&b.history())[1],
        is("Edit", &["two", "three", "five"])
    );
}

#[test]
fn an_export_marks_the_song_it_was_made_of() {
    let (_d, mut b) = song();
    let was = b.project().snapshot();
    let mark = b.project().mark();
    let vox = was.roots[0].id;
    b.project_mut().rename(vox, "Lead").unwrap();
    let edit = b.new_alternate("Edit", None, false, 2).unwrap();
    // It was finished while another one was open.
    b.mark_exported("song", "Song.wav", 3, &mark).unwrap();
    assert_eq!(b.open_alternate().id, edit);
    let rows = b.history();
    let v = &rows[0].marks[0];
    assert_eq!(v.exported.as_deref(), Some("Song.wav"));
    assert!(v.automatic && rows[1].marks.is_empty());
    assert_eq!(b.song_at("song", &v.id).unwrap(), was);
    // Undo is about what you did to the song.
    b.switch_alternate("song").unwrap();
    b.project_mut().undo().unwrap();
    assert_eq!(b.project().snapshot().roots[0].name, "Vox");
    assert_eq!(b.project().versions().len(), 1);
}

#[test]
fn a_damaged_alternate_says_so_and_the_others_are_there() {
    let (_d, mut b) = song();
    b.project_mut().save_version("one", 1).unwrap();
    let edit = b.new_alternate("Edit", None, false, 2).unwrap();
    b.switch_alternate("song").unwrap();
    let root = b.root().to_path_buf();
    b.close().unwrap();
    let file = root.join("Project/Alternates").join(format!("{edit}.loro"));
    for bytes in [&b"nonsense"[..], b""] {
        std::fs::write(&file, bytes).unwrap();
        let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
        let rows = b.history();
        assert_eq!(marks(&rows), [is("Main", &["one"]), is("Edit", &[])]);
        assert!(rows[1].problem.as_ref().unwrap().contains("Edit"));
        assert!(b.song_at(&edit, "nope").is_err());
        assert!(b.song_at("song", "nope").is_err());
        assert!(b.song_at("nope", "nope").is_err());
        b.close().unwrap();
    }
    std::fs::remove_file(&file).unwrap();
    let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
    assert!(b.history()[1].problem.is_some());
}

#[test]
fn one_that_was_left_keeps_its_undo_while_it_rests() {
    let (_d, mut b) = song();
    let was = b.project().snapshot();
    b.new_alternate("Edit", None, false, 2).unwrap();
    b.switch_alternate("song").unwrap();
    b.switch_alternate("nope").unwrap_err();
    assert_eq!(b.project().snapshot(), was);
    let now = b.project().snapshot();
    assert!(b.project_mut().undo().unwrap());
    assert_ne!(b.project().snapshot(), now);
    assert!(b.project_mut().redo().unwrap());
    assert_eq!(b.project().snapshot(), now);
}

/// Every Version reads the same from what's kept ready as from the song.
#[test]
fn what_is_kept_ready_is_the_song_and_is_made_again_if_it_is_not() {
    let (_d, mut b) = song();
    let mut were = Vec::new();
    for k in 0..6 {
        let p = b.project_mut();
        let t = p
            .add_node(None, NodeKind::AudioTrack, &format!("T{k}"))
            .unwrap();
        let clip = bl_model::Clip {
            asset: "a".into(),
            start: k * 1_000,
            length: 90_000,
            ..Default::default()
        };
        p.add_clip(t, &clip).unwrap();
        if k == 3 {
            p.set_tempo(93.0).unwrap();
        }
        let v = p.save_version(&format!("v{k}"), k).unwrap();
        were.push((v.id, p.snapshot()));
    }
    let kept = b.root().join("Project/Cache/Versions");
    let files = || -> Vec<_> {
        let all = std::fs::read_dir(&kept).into_iter().flatten().flatten();
        all.map(|f| f.path()).collect()
    };
    for _ in 0..2 {
        for (id, was) in &were {
            assert_eq!(b.song_at("song", id).unwrap(), *was);
        }
        assert_eq!(files().len(), 6);
    }
    // Damaged, cut short, empty or swapped for nonsense: never shown.
    for (k, f) in files().iter().enumerate() {
        let mut bytes = std::fs::read(f).unwrap();
        match k % 3 {
            0 => bytes.truncate(bytes.len() / 2),
            1 => bytes.clear(),
            _ => bytes
                .iter_mut()
                .skip(30)
                .step_by(3)
                .for_each(|b| *b ^= 0x5a),
        }
        std::fs::write(f, bytes).unwrap();
    }
    for (id, was) in &were {
        assert_eq!(b.song_at("song", id).unwrap(), *was);
    }
    // Nowhere to keep them: they're read all the same.
    std::fs::remove_dir_all(&kept).unwrap();
    std::fs::write(&kept, "in the way").unwrap();
    for (id, was) in &were {
        assert_eq!(b.song_at("song", id).unwrap(), *was);
    }
    b.tidy();
    b.close().unwrap();
}

/// Whatever was done to the tracks since, a Version by itself is that Version.
#[test]
fn a_version_by_itself_is_the_same_whatever_came_after() {
    for since in 0..6 {
        let mut p = bl_model::Project::new(Some(1)).unwrap();
        let add =
            |p: &mut bl_model::Project, up, kind, name: &str| p.add_node(up, kind, name).unwrap();
        let s = add(&mut p, None, NodeKind::SummingStack, "Drums");
        let kick = add(&mut p, Some(s), NodeKind::AudioTrack, "Kick");
        let vox = add(&mut p, None, NodeKind::AudioTrack, "Vox");
        let v = p.save_version("one", 1).unwrap();
        let was = p.snapshot();
        match since {
            0 => drop(add(&mut p, None, NodeKind::AudioTrack, "New")),
            1 => drop(add(&mut p, Some(s), NodeKind::AudioTrack, "In it")),
            2 => p.delete_node(kick).unwrap(),
            3 => p.move_node(vox, Some(s), Some(0)).unwrap(),
            4 => {
                p.delete_node(s).unwrap();
                p.undo().unwrap();
            }
            _ => {
                add(&mut p, None, NodeKind::AudioTrack, "New");
                p.delete_node(vox).unwrap();
                p.restore_version(&v.id, 5).unwrap();
            }
        }
        let there = p.past().unwrap().place(&v.id).unwrap();
        let alone = bl_model::Moment::read_alone(&there.alone().unwrap()).unwrap();
        assert_eq!(alone, was, "{since}");
        assert_eq!(there.song().unwrap(), was, "{since}");
    }
}
