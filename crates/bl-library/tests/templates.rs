//! Templates and recent songs on a real disk.

use bl_library::{Recents, Templates};
use bl_model::{NodeKind, Project};
use bl_templates::{capture, Kind, SaveError, Template, TemplateStore};

fn song(tracks: usize) -> Template {
    let mut p = Project::new(Some(1)).unwrap();
    for i in 0..tracks {
        p.add_node(None, NodeKind::AudioTrack, &format!("T{i}"))
            .unwrap();
    }
    capture::song("Live / set: 1", &p)
}

#[test]
fn a_template_is_a_file_you_can_read_rename_and_get_back() {
    let d = tempfile::tempdir().unwrap();
    let mut t = Templates::at(d.path());
    assert!(t.list(Kind::Song).unwrap().is_empty());
    assert!(!t.save(&song(3), false).unwrap());
    let file = d.path().join("Templates/Live - set- 1.json");
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"T2\""));
    let l = t.list(Kind::Song).unwrap();
    assert_eq!((l[0].name.as_str(), l[0].tracks), ("Live / set: 1", 3));
    assert!(l[0].saved_ms > 0 && l[0].problem.is_none());
    assert_eq!(
        t.load(Kind::Song, "live / SET: 1").unwrap().unwrap(),
        song(3)
    );
    assert!(t.load(Kind::Patch, "Live / set: 1").unwrap().is_none());

    assert_eq!(t.save(&song(4), false), Err(SaveError::Exists));
    assert!(t.save(&song(4), true).unwrap());
    let old = d.path().join("Templates/Old Copies/Live - set- 1 1.json");
    assert_eq!(
        Template::read(&std::fs::read(&old).unwrap()).unwrap(),
        song(3)
    );
    assert_eq!(
        t.list(Kind::Song).unwrap().len(),
        1,
        "old copies aren't listed"
    );

    std::fs::rename(&file, d.path().join("Templates/Festival.json")).unwrap();
    assert_eq!(t.list(Kind::Song).unwrap()[0].name, "Festival");
    assert_eq!(
        t.load(Kind::Song, "festival").unwrap().unwrap().name,
        "Festival"
    );
    t.remove(Kind::Song, "Festival").unwrap();
    assert!(t.list(Kind::Song).unwrap().is_empty());
    assert!(d
        .path()
        .join("Templates/Old Copies/Festival 1.json")
        .exists());
    assert!(t.remove(Kind::Song, "Festival").is_err());
}

#[test]
fn old_copies_are_kept_up_to_a_limit_and_other_files_are_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let mut t = Templates::at(d.path());
    let old = d.path().join("Templates/Old Copies");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("Live - set- 1 notes.json"), "mine").unwrap();
    std::fs::write(old.join("Other 1.json"), "mine").unwrap();
    for _ in 0..25 {
        t.save(&song(1), true).unwrap();
    }
    let names: Vec<String> = std::fs::read_dir(&old)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names.len(),
        22,
        "20 old copies and your two files: {names:?}"
    );
    assert!(names.contains(&"Live - set- 1 24.json".to_string()));
    assert!(!names.contains(&"Live - set- 1 4.json".to_string()));
}

#[test]
fn damaged_and_foreign_files_are_listed_with_why_and_never_block_the_rest() {
    let d = tempfile::tempdir().unwrap();
    let mut t = Templates::at(d.path());
    t.save(&song(1), false).unwrap();
    let dir = d.path().join("Templates");
    std::fs::write(dir.join("Torn.json"), &song(9).write().unwrap()[..200]).unwrap();
    std::fs::write(dir.join("Other.json"), "{\"a\":1}").unwrap();
    std::fs::write(dir.join("Notes.txt"), "not one").unwrap();
    std::fs::create_dir(dir.join("Folder.json")).unwrap();
    let mut strip = Template::new(Kind::Strip, "Stray");
    strip.summary = "x".into();
    std::fs::write(dir.join("Stray.json"), strip.write().unwrap()).unwrap();
    let l = t.list(Kind::Song).unwrap();
    let why = |n: &str| l.iter().find(|e| e.name == n).unwrap().problem.clone();
    assert_eq!(l.len(), 4, "{l:?}");
    assert!(why("Torn").unwrap().contains("can't be read"));
    assert!(why("Other").unwrap().contains("isn't a Backline template"));
    assert!(why("Stray").unwrap().contains("it's a strip"));
    assert!(why("Live / set: 1").is_none());
    assert!(t.load(Kind::Song, "Torn").unwrap_err().contains("Torn"));
    // Saving over a damaged one keeps it too.
    let mut new = song(1);
    new.name = "Torn".into();
    assert!(t.save(&new, true).unwrap());
    assert!(dir.join("Old Copies/Torn 1.json").exists());
}

#[test]
fn a_disk_that_refuses_leaves_the_old_one_in_place() {
    let d = tempfile::tempdir().unwrap();
    // A file where the folder should be: nothing can be made there.
    std::fs::write(d.path().join("Templates"), "in the way").unwrap();
    let mut t = Templates::at(d.path());
    assert!(matches!(t.save(&song(1), false), Err(SaveError::Failed(_))));
    std::fs::remove_file(d.path().join("Templates")).unwrap();
    t.save(&song(1), false).unwrap();
    std::fs::write(d.path().join("Templates/Old Copies"), "in the way").unwrap();
    assert!(matches!(t.save(&song(2), true), Err(SaveError::Failed(_))));
    assert_eq!(
        t.load(Kind::Song, "Live / set: 1")
            .unwrap()
            .unwrap()
            .count(),
        1
    );
    assert_eq!(
        std::fs::read_dir(d.path().join("Templates"))
            .unwrap()
            .count(),
        2
    );
}

#[test]
fn recent_songs_are_newest_first_and_survive_a_bad_file() {
    let d = tempfile::tempdir().unwrap();
    let r = Recents::at(d.path());
    assert!(r.list().is_empty());
    let (a, b) = (d.path().join("A.backline"), d.path().join("B.backline"));
    std::fs::create_dir_all(&a).unwrap();
    let mut p = Project::new(Some(1)).unwrap();
    p.set_title("Night Drive").unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    p.add_clip(
        t,
        &bl_model::Clip {
            asset: "x".into(),
            start: 48_000,
            length: 96_000,
            ..Default::default()
        },
    )
    .unwrap();
    p.save_version("first", 5).unwrap();
    p.save_version("second", 9).unwrap();
    r.note(&a, &p, 100).unwrap();
    r.note(&b, &p, 200).unwrap();
    r.note(&a, &p, 300).unwrap();
    let l = r.list();
    assert_eq!(l.len(), 2);
    assert_eq!(l[0].folder, a.to_str().unwrap());
    assert_eq!(
        (l[0].title.as_str(), l[0].seconds, l[0].tracks),
        ("Night Drive", 3.0, 1)
    );
    assert_eq!(l[0].versions[0].name, "second");
    assert!(!l[0].missing && l[1].missing);
    r.forget(b.to_str().unwrap()).unwrap();
    assert_eq!(r.list().len(), 1);
    for junk in [
        "",
        "{",
        "[]",
        "{\"songs\":[{\"folder\":\"x\",\"tempo\":null}]}",
        "{\"songs\":7}",
    ] {
        std::fs::write(d.path().join("recent.json"), junk).unwrap();
        r.list();
        r.note(&a, &p, 400).unwrap();
        assert_eq!(r.list()[0].title, "Night Drive", "{junk}");
    }
    for i in 0..60 {
        r.note(&d.path().join(format!("S{i}")), &p, i).unwrap();
    }
    assert_eq!(r.list().len(), 50);
}
