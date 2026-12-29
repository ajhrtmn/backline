//! Alternates in a song's folder (ADR-0015): nothing crosses between them,
//! nothing saved is ever lost, and whatever is wrong in the folder costs at
//! most the one it's about.

use bl_model::{NodeKind, Project};
use bl_project::alternates::{ALTERNATES_DIR, LIST_FILE, MAIN, MAX_ALTERNATES, OLD_COPIES};
use bl_project::{ProjectBundle, ProjectError};
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

struct Song {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn song() -> (Song, ProjectBundle) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Song.backline");
    let mut b = ProjectBundle::create(&root, "Song", Some(1)).unwrap();
    b.project_mut()
        .add_node(None, NodeKind::AudioTrack, "Vox")
        .unwrap();
    b.save().unwrap();
    (Song { _dir: dir, root }, b)
}

fn open(root: &Path) -> ProjectBundle {
    ProjectBundle::open(root, None).unwrap().0
}

fn add(b: &mut ProjectBundle, name: &str) {
    b.project_mut()
        .add_node(None, NodeKind::AudioTrack, name)
        .unwrap();
}

fn tracks(p: &Project) -> Vec<String> {
    p.snapshot().roots.iter().map(|n| n.name.clone()).collect()
}

/// Everything in every one of them, by name; what was open is open again.
fn all(b: &mut ProjectBundle) -> BTreeMap<String, Vec<String>> {
    let here = b.open_alternate().id.clone();
    let list = b.alternates().to_vec();
    let mut out = BTreeMap::new();
    for a in list {
        b.switch_alternate(&a.id).unwrap();
        out.insert(a.name, tracks(b.project()));
    }
    b.switch_alternate(&here).unwrap();
    out
}

fn file(root: &Path, id: &str) -> PathBuf {
    root.join("Project")
        .join(ALTERNATES_DIR)
        .join(format!("{id}.loro"))
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for f in fs::read_dir(from).unwrap().flatten() {
        let to = to.join(f.file_name());
        if f.path().is_dir() {
            copy(&f.path(), &to);
        } else if f.file_name() != ".session.lock" {
            fs::copy(f.path(), to).unwrap();
        }
    }
}

type Files = BTreeMap<PathBuf, (std::time::SystemTime, Vec<u8>)>;

fn files(root: &Path) -> Files {
    let mut out = Files::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for f in fs::read_dir(d).unwrap().flatten() {
            let p = f.path();
            if p.is_dir() {
                dirs.push(p);
            } else if f.file_name() != ".session.lock" {
                let at = f.metadata().unwrap().modified().unwrap();
                let bytes = fs::read(&p).unwrap();
                out.insert(p.strip_prefix(root).unwrap().to_path_buf(), (at, bytes));
            }
        }
    }
    out
}

#[test]
fn a_song_without_alternates_has_none_of_their_files() {
    let (s, b) = song();
    assert_eq!(
        (b.alternates().len(), b.open_alternate().name.as_str()),
        (1, "Main")
    );
    b.close().unwrap();
    let p = s.root.join("Project");
    assert!(!p.join(LIST_FILE).exists() && !p.join(ALTERNATES_DIR).exists());
}

/// The exit test of M6 piece 11.
#[test]
fn five_alternates_are_edited_switched_saved_and_opened_with_nothing_crossing() {
    let (s, mut b) = song();
    let sound = s.root.parent().unwrap().join("in.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&sound, spec).unwrap();
    (0..4800).for_each(|i| w.write_sample((i % 99) as i16).unwrap());
    w.finalize().unwrap();
    let vox = b.project().snapshot().roots[0].id;
    let asset = b.import_audio(&sound, vox, 0).unwrap().asset_id;

    let names = ["Radio edit", "Mix B", "Acoustic", "Ünï 🎸", "Live"];
    for (i, name) in names.iter().enumerate() {
        b.switch_alternate(MAIN).unwrap();
        b.new_alternate(name, None, false, i as i64).unwrap();
        assert_eq!(b.open_alternate().name, *name);
        add(&mut b, &format!("Only {name}"));
        // The same sound again, in this one: still one file.
        b.import_audio(&sound, vox, 96_000 * (i as i64 + 1))
            .unwrap();
    }
    b.switch_alternate(MAIN).unwrap();
    add(&mut b, "Only Main");
    let was = all(&mut b);
    assert_eq!(was.len(), 6);
    for (name, tracks) in &was {
        assert_eq!(tracks, &["Vox".to_owned(), format!("Only {name}")]);
    }
    let live = b.alternates()[5].id.clone();
    b.switch_alternate(&live).unwrap();
    b.close().unwrap();

    let mut b = open(&s.root);
    assert_eq!(b.open_alternate().name, "Live");
    assert_eq!(all(&mut b), was);
    let order: Vec<_> = b.alternates().iter().map(|a| a.name.clone()).collect();
    assert_eq!(order[1..], names);
    let audio = fs::read_dir(s.root.join("Audio Files")).unwrap().count();
    assert_eq!(audio, 1, "one copy of the audio");
    assert!(b.playable_path(&asset).unwrap().exists());
}

#[test]
fn each_has_an_undo_of_its_own_for_as_long_as_the_song_is_open() {
    let (_s, mut b) = song();
    let edit = b.new_alternate("Radio edit", None, false, 1).unwrap();
    add(&mut b, "Strings");
    b.switch_alternate(MAIN).unwrap();
    add(&mut b, "Horns");
    b.switch_alternate(&edit).unwrap();
    assert!(b.project_mut().undo().unwrap());
    assert_eq!(tracks(b.project()), ["Vox"]);
    assert!(!b.project_mut().undo().unwrap(), "Vox came before it");
    assert!(b.project_mut().redo().unwrap());
    b.switch_alternate(MAIN).unwrap();
    assert_eq!(tracks(b.project()), ["Vox", "Horns"]);
    assert!(b.project_mut().undo().unwrap() && b.project_mut().undo().unwrap());
    assert!(tracks(b.project()).is_empty());
    b.switch_alternate(&edit).unwrap();
    assert_eq!(tracks(b.project()), ["Vox", "Strings"]);
}

#[test]
fn one_can_start_at_a_version_of_the_song() {
    let (_s, mut b) = song();
    let v = b.project_mut().save_version("rough", 1).unwrap();
    add(&mut b, "Later");
    assert!(b.new_alternate("X", Some("nope"), false, 2).is_err());
    assert_eq!(b.alternates().len(), 1);
    b.new_alternate("From rough", Some(&v.id), false, 2)
        .unwrap();
    assert_eq!(tracks(b.project()), ["Vox"]);
    let a = b.open_alternate();
    assert_eq!(
        (a.from.as_deref(), a.from_version.as_deref()),
        (Some(MAIN), Some("rough"))
    );
}

#[test]
fn names_are_cleaned_and_there_are_no_two_alike() {
    let (_s, mut b) = song();
    for bad in ["", "  ", "\u{7}\n", "main", "MAIN"] {
        assert!(b.new_alternate(bad, None, false, 0).is_err(), "{bad:?}");
    }
    for name in [
        "../../out",
        "C:\\Windows\\x",
        "CON",
        "nul",
        "a/b",
        ".",
        "..",
        "\u{202e}x",
    ] {
        let id = b.new_alternate(name, None, false, 0).unwrap();
        let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        assert!(id.chars().all(ok), "{name:?} became {id:?}");
        assert!(file(b.root(), &id).is_file());
    }
    let long = "ü".repeat(10_000);
    let id = b.new_alternate(&long, None, false, 0).unwrap();
    assert!(b.open_alternate().name.chars().count() <= 80 && id.len() <= 64);
    assert_eq!(b.rename_alternate(&id, " a \n b ").unwrap(), "a b");
    assert!(b.rename_alternate(&id, "con").is_err(), "taken");
    assert_eq!(
        b.rename_alternate(&id, "A B").unwrap(),
        "A B",
        "its own is not"
    );
    assert_eq!(b.rename_alternate(MAIN, "Album").unwrap(), "Album");
    assert!(b.rename_alternate("nobody-00000000", "x").is_err());
}

#[test]
fn a_sketch_is_kept_or_dropped() {
    let (s, mut b) = song();
    let one = b.new_alternate("", None, true, 0).unwrap();
    add(&mut b, "Idea");
    let two = b.new_alternate("", None, true, 0).unwrap();
    assert_eq!(b.open_alternate().name, "Sketch 2");
    assert!(b.open_alternate().sketch);
    add(&mut b, "Worse idea");
    b.remove_alternate(&two).unwrap();
    assert_eq!(b.open_alternate().id, one, "back to where it came from");
    b.keep_sketch(&one).unwrap();
    assert!(b.keep_sketch(&one).is_err() && b.keep_sketch(MAIN).is_err());
    b.close().unwrap();
    let b = open(&s.root);
    assert_eq!(b.alternates().len(), 2);
    assert!(!b.open_alternate().sketch);
    assert_eq!(tracks(b.project()), ["Vox", "Idea"]);
}

#[test]
fn a_removed_one_is_in_old_copies_whole_and_can_be_put_back() {
    let (s, mut b) = song();
    let a = b.new_alternate("Mix B", None, false, 0).unwrap();
    add(&mut b, "Strings");
    let child = b.new_alternate("Mix C", None, false, 0).unwrap();
    assert!(b.remove_alternate(MAIN).is_err());
    let (went, _) = b.remove_alternate(&a).unwrap();
    assert!(went.starts_with(s.root.join("Project").join(OLD_COPIES)) && went.exists());
    assert_eq!(b.open_alternate().id, child, "another one stays open");
    assert!(b.switch_alternate(&a).is_err());
    // Its child is still whole, and still opens.
    b.close().unwrap();
    let mut b = open(&s.root);
    assert_eq!(tracks(b.project()), ["Vox", "Strings"]);
    // The same name twice in Old Copies: both are there.
    let again = b.new_alternate("Mix B", None, false, 0).unwrap();
    b.remove_alternate(&again).unwrap();
    assert_eq!(fs::read_dir(went.parent().unwrap()).unwrap().count(), 2);
    b.close().unwrap();
    fs::rename(&went, file(&s.root, &a)).unwrap();
    let mut b = open(&s.root);
    assert_eq!(b.alternates()[2].name, "Mix b", "from its file's name");
    b.switch_alternate(&a).unwrap();
    assert_eq!(tracks(b.project()), ["Vox", "Strings"]);
}

#[test]
fn a_crash_at_any_point_loses_nothing_that_was_saved() {
    type Op = fn(&mut ProjectBundle, &str);
    let ops: [(&str, Op); 5] = [
        ("switching", |b, _| drop(b.switch_alternate(MAIN).unwrap())),
        ("saving", |b, _| b.save().unwrap()),
        ("a new one", |b, _| {
            drop(b.new_alternate("New", None, false, 5).unwrap())
        }),
        ("removing", |b, id| drop(b.remove_alternate(id).unwrap())),
        ("renaming", |b, id| {
            drop(b.rename_alternate(id, "Else").unwrap())
        }),
    ];
    for (what, op) in ops {
        let (s, mut b) = song();
        let id = b.new_alternate("Radio edit", None, false, 1).unwrap();
        add(&mut b, "Saved");
        b.save().unwrap();
        let before = files(&s.root);
        add(&mut b, "Not saved yet");
        op(&mut b, &id);
        drop(b); // no close: a crash
        let after = files(&s.root);
        // What it did to the folder, one after the other.
        let mut steps: Vec<(PathBuf, Option<&Vec<u8>>)> = Vec::new();
        let mut written: Vec<_> = after
            .iter()
            .filter(|(p, (_, bytes))| before.get(*p).map(|x| &x.1) != Some(bytes))
            .collect();
        written.sort_by_key(|(_, (at, _))| *at);
        steps.extend(written.into_iter().map(|(p, (_, b))| (p.clone(), Some(b))));
        // A move is both at once: seen here as the old name going last.
        steps.extend(
            before
                .keys()
                .filter(|p| !after.contains_key(*p))
                .map(|p| (p.clone(), None)),
        );
        assert!(!steps.is_empty(), "{what} did nothing");
        for done in 0..=steps.len() {
            let d = tempfile::tempdir().unwrap();
            let root = d.path().join("Crashed.backline");
            for (p, (_, bytes)) in &before {
                fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
                fs::write(root.join(p), bytes).unwrap();
            }
            fs::create_dir_all(root.join("Audio Files")).unwrap();
            for (p, bytes) in &steps[..done] {
                let p = root.join(p);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                match bytes {
                    Some(b) => fs::write(p, b).unwrap(),
                    None => fs::remove_file(p).unwrap(),
                }
            }
            // And the next one half written, under its passing name.
            if let Some((p, Some(b))) = steps.get(done) {
                let mut torn = root.join(p).into_os_string();
                torn.push(".tmp");
                fs::create_dir_all(Path::new(&torn).parent().unwrap()).unwrap();
                fs::write(torn, &b[..b.len() / 2]).unwrap();
            }
            let (mut b, report) = ProjectBundle::open(&root, None).unwrap();
            assert_eq!(report.trouble, None, "{what}, after {done} steps");
            let all = all(&mut b);
            assert!(all["Main"].starts_with(&["Vox".to_owned()]));
            let saved = all.values().any(|t| t.contains(&"Saved".to_owned()));
            let away = root.join("Project").join(OLD_COPIES);
            assert!(
                saved || away.exists(),
                "{what}, after {done} steps: {all:?}"
            );
        }
    }
}

#[test]
fn a_crash_is_recovered_in_the_one_it_happened_in() {
    let (s, mut b) = song();
    let id = b.new_alternate("Radio edit", None, false, 1).unwrap();
    b.save().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    add(&mut b, "Autosaved");
    b.autosave(10).unwrap();
    drop(b);
    let (mut b, report) = ProjectBundle::open(&s.root, None).unwrap();
    assert!(report.previous_session_unclean);
    assert_eq!(b.open_alternate().id, id);
    let auto = report.newer_autosave.expect("its autosave is offered");
    // Left for the song first: it's offered when it's opened again by the
    // next session, and only for this one.
    let main = b.switch_alternate(MAIN).unwrap();
    assert_eq!(main, None);
    assert_eq!(tracks(b.project()), ["Vox"]);
    drop(b);
    let mut b = open(&s.root);
    assert_eq!(b.open_alternate().id, MAIN);
    assert_eq!(b.switch_alternate(&id).unwrap().as_ref(), Some(&auto));
    b.recover(&auto).unwrap();
    assert_eq!(tracks(b.project()), ["Vox", "Autosaved"]);
    b.close().unwrap();
    let mut b = open(&s.root);
    assert_eq!(tracks(b.project()), ["Vox", "Autosaved"]);
    assert_eq!(b.switch_alternate(MAIN).unwrap(), None);
    assert_eq!(tracks(b.project()), ["Vox"]);
}

#[test]
fn one_that_was_autosaved_and_left_is_not_offered_again() {
    let (s, mut b) = song();
    let id = b.new_alternate("Radio edit", None, false, 1).unwrap();
    b.save().unwrap();
    b.autosave(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    b.switch_alternate(MAIN).unwrap();
    b.close().unwrap();
    assert_eq!(open(&s.root).switch_alternate(&id).unwrap(), None);
}

#[test]
fn damaged_missing_foreign_and_swapped_files_cost_only_themselves() {
    let (s, mut b) = song();
    let a = b.new_alternate("A", None, false, 1).unwrap();
    add(&mut b, "In A");
    b.switch_alternate(MAIN).unwrap();
    let c = b.new_alternate("C", None, false, 1).unwrap();
    add(&mut b, "In C");
    b.close().unwrap();
    let (fa, fc) = (file(&s.root, &a), file(&s.root, &c));
    let (whole_a, whole_c) = (fs::read(&fa).unwrap(), fs::read(&fc).unwrap());
    let foreign = Project::new(None).unwrap().save().unwrap();
    let main = fs::read(s.root.join("Project/song.loro")).unwrap();
    for (what, bytes) in [
        ("missing", None),
        ("empty", Some(vec![])),
        ("cut short", Some(whole_c[..whole_c.len() / 2].to_vec())),
        ("noise", Some(b"not a song".to_vec())),
        ("another song's", Some(foreign)),
        ("the song's own", Some(main)),
        ("A's", Some(whole_a.clone())),
    ] {
        match &bytes {
            Some(b) => fs::write(&fc, b).unwrap(),
            None => fs::remove_file(&fc).unwrap(),
        }
        // It was open: the song is opened instead, and says so.
        let (mut b, report) = ProjectBundle::open(&s.root, None).unwrap();
        let why = report
            .trouble
            .unwrap_or_else(|| panic!("{what}: opened as it is"));
        assert!(why.contains("\"C\""), "{what}: {why}");
        assert_eq!(b.open_alternate().id, MAIN, "{what}");
        assert_eq!(b.alternates().len(), 3, "{what}: it stays on the list");
        // Asked for, it's refused, and what's open stays.
        b.switch_alternate(&a).unwrap();
        assert!(b.switch_alternate(&c).is_err(), "{what}");
        assert_eq!(tracks(b.project()), ["Vox", "In A"], "{what}");
        b.close().unwrap();
        // Nothing touched the file; put right, it's all there.
        assert_eq!(fs::read(&fc).ok(), bytes, "{what}");
        fs::write(&fc, &whole_c).unwrap();
        let mut b = open(&s.root);
        b.switch_alternate(&c).unwrap();
        assert_eq!(tracks(b.project()), ["Vox", "In C"], "{what}");
        b.close().unwrap();
    }
    // Swapped with each other, and with the song.
    let whole_c = fs::read(&fc).unwrap();
    fs::write(&fa, &whole_c).unwrap();
    fs::write(&fc, &whole_a).unwrap();
    let (mut b, report) = ProjectBundle::open(&s.root, None).unwrap();
    assert!(report.trouble.unwrap().contains("holds \"A\""));
    assert!(b
        .switch_alternate(&a)
        .unwrap_err()
        .to_string()
        .contains("holds \"C\""));
    drop(b);
    fs::write(s.root.join("Project/song.loro"), &whole_a).unwrap();
    assert!(matches!(
        ProjectBundle::open(&s.root, None),
        Err(ProjectError::Alternate(_))
    ));
}

#[test]
fn two_with_one_peer_id_are_refused() {
    let (s, mut b) = song();
    let a = b.new_alternate("A", None, false, 1).unwrap();
    b.switch_alternate(MAIN).unwrap();
    b.close().unwrap();
    // The file and its entry copied by hand.
    let list = s.root.join("Project").join(LIST_FILE);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    let mut twin = json["alternates"][1].clone();
    twin["id"] = "twin-00000000".into();
    twin["name"] = "Twin".into();
    json["alternates"].as_array_mut().unwrap().push(twin);
    fs::write(&list, json.to_string()).unwrap();
    fs::copy(file(&s.root, &a), file(&s.root, "twin-00000000")).unwrap();
    let mut b = open(&s.root);
    for id in [a.as_str(), "twin-00000000"] {
        let why = b.switch_alternate(id).unwrap_err().to_string();
        assert!(why.contains("one peer id"), "{why}");
    }
    b.remove_alternate("twin-00000000").unwrap();
    b.switch_alternate(&a).unwrap();
}

#[test]
fn without_a_readable_list_the_documents_are_found() {
    let (s, mut b) = song();
    b.new_alternate("Radio edit", None, false, 1).unwrap();
    add(&mut b, "Strings");
    b.close().unwrap();
    let list = s.root.join("Project").join(LIST_FILE);
    let huge = vec![b' '; 2 << 20];
    for bad in [
        None,
        Some(&b"{"[..]),
        Some(b""),
        Some(b"[1,2]"),
        Some(&huge),
    ] {
        match bad {
            Some(b) => fs::write(&list, b).unwrap(),
            None => fs::remove_file(&list).unwrap(),
        }
        let mut b = open(&s.root);
        assert_eq!(b.open_alternate().id, MAIN);
        let all = all(&mut b);
        assert_eq!(all["Radio edit"], ["Vox", "Strings"]);
        b.close().unwrap();
    }
    // Those it couldn't read were put aside.
    let old = fs::read_dir(s.root.join("Project").join(OLD_COPIES)).unwrap();
    assert_eq!(old.count(), 4);
}

#[test]
fn a_list_can_only_name_files_of_its_own_folder() {
    let (s, b) = song();
    b.close().unwrap();
    let bad = [
        "../song",
        "..",
        "",
        "/etc/passwd",
        "a/b-00000000",
        "C:x-00000000",
        "con",
        "x-0000000g",
        "-00000000",
        "A-00000000",
        "x\u{0}-00000000",
        "song",
        "x-00000000.",
        "ü-00000000",
    ];
    let entries: Vec<_> = bad
        .iter()
        .map(|id| serde_json::json!({"id": id, "name": "x", "from": id}))
        .collect();
    let list = serde_json::json!({"version": 1, "open": "../song", "alternates": entries});
    fs::write(s.root.join("Project").join(LIST_FILE), list.to_string()).unwrap();
    let b = open(&s.root);
    assert_eq!(b.alternates().len(), 1, "{:?}", b.alternates());
    assert_eq!(b.open_alternate().id, MAIN);
}

#[test]
fn whatever_the_list_says_the_song_itself_opens() {
    let (s, mut b) = song();
    let a = b.new_alternate("A", None, false, 1).unwrap();
    b.close().unwrap();
    // The song's own peer id, given to an Alternate.
    let list = s.root.join("Project").join(LIST_FILE);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    json["alternates"][1]["peer"] = "1".into();
    fs::write(&list, json.to_string()).unwrap();
    let mut b = open(&s.root);
    // Its id says who began it as well: the wrong number costs nothing.
    assert_eq!(b.open_alternate().id, a);
    b.switch_alternate(MAIN).unwrap();
    b.switch_alternate(&a).unwrap();
}

#[test]
fn a_ring_of_where_they_came_from_ends() {
    let (s, mut b) = song();
    let a = b.new_alternate("A", None, false, 1).unwrap();
    let c = b.new_alternate("C", None, false, 1).unwrap();
    b.close().unwrap();
    let list = s.root.join("Project").join(LIST_FILE);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    json["alternates"][1]["from"] = c.clone().into();
    fs::write(&list, json.to_string()).unwrap();
    let (mut b, _) = ProjectBundle::open(&s.root, None).unwrap();
    let _ = b.switch_alternate(&a);
    let _ = b.remove_alternate(&c);
    let _ = b.remove_alternate(&a);
}

#[test]
fn what_cannot_be_written_changes_nothing() {
    let (s, mut b) = song();
    let id = b.new_alternate("A", None, false, 1).unwrap();
    add(&mut b, "In A");
    b.save().unwrap();
    let list = s.root.join("Project").join(LIST_FILE);
    let aside = s.root.join("list");
    // A folder in its place can't be written over, on any system.
    fs::rename(&list, &aside).unwrap();
    fs::create_dir_all(list.join("in the way")).unwrap();
    assert!(b.switch_alternate(MAIN).is_err());
    assert!(b.new_alternate("B", None, false, 1).is_err());
    assert!(b.rename_alternate(&id, "B").is_err());
    assert!(b.remove_alternate(&id).is_err());
    assert_eq!(b.open_alternate().name, "A");
    assert_eq!(b.alternates().len(), 2);
    assert_eq!(tracks(b.project()), ["Vox", "In A"]);
    fs::remove_dir_all(&list).unwrap();
    fs::rename(&aside, &list).unwrap();
    b.switch_alternate(MAIN).unwrap();
    assert_eq!(tracks(b.project()), ["Vox"]);
    b.close().unwrap();
    assert_eq!(
        fs::read_dir(s.root.join("Project").join(ALTERNATES_DIR))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn a_song_with_alternates_is_open_once() {
    let (s, mut b) = song();
    b.new_alternate("A", None, false, 1).unwrap();
    assert!(matches!(
        ProjectBundle::open(&s.root, None),
        Err(ProjectError::AlreadyOpen(_))
    ));
    b.switch_alternate(MAIN).unwrap();
    assert!(matches!(
        ProjectBundle::open(&s.root, None),
        Err(ProjectError::AlreadyOpen(_))
    ));
}

#[test]
fn a_hundred_and_no_more_than_there_may_be() {
    let (s, mut b) = song();
    for i in 0..100 {
        b.new_alternate(&format!("Take {i}"), None, false, i)
            .unwrap();
        add(&mut b, &format!("T{i}"));
    }
    assert_eq!(
        tracks(b.project()).len(),
        101,
        "each came from the one before"
    );
    b.close().unwrap();
    let mut b = open(&s.root);
    assert_eq!(b.alternates().len(), 101);
    let first = b.alternates()[1].id.clone();
    b.switch_alternate(&first).unwrap();
    assert_eq!(tracks(b.project()), ["Vox", "T0"]);
    b.close().unwrap();
    // More files than there may be: the first ones, and no more can be made.
    let bytes = fs::read(file(&s.root, &first)).unwrap();
    for i in 0..200 {
        fs::write(file(&s.root, &format!("found-{i:08x}")), &bytes).unwrap();
    }
    let mut b = open(&s.root);
    assert_eq!(b.alternates().len(), MAX_ALTERNATES + 1);
    assert!(b.new_alternate("One more", None, false, 0).is_err());
}

#[test]
fn something_done_in_one_that_was_left_stays_in_it() {
    let (s, mut b) = song();
    let id = b.new_alternate("A", None, false, 1).unwrap();
    b.in_alternate(MAIN, |b| {
        add(b, "Bounced");
        Ok(())
    })
    .unwrap();
    assert_eq!(b.open_alternate().id, id);
    assert_eq!(tracks(b.project()), ["Vox"]);
    let gone = b.in_alternate("gone-00000000", |_| Ok(()));
    assert!(gone.is_err());
    drop(b); // it was saved there and then
    let mut b = open(&s.root);
    b.switch_alternate(MAIN).unwrap();
    assert_eq!(tracks(b.project()), ["Vox", "Bounced"]);
}

#[derive(Debug, Clone)]
enum Do {
    Add(u8),
    Remove(u8),
    Undo,
    Redo,
    Switch(u8),
    New(u8, bool),
    Drop(u8),
    Rename(u8, u8),
    Save,
    Autosave,
    Reopen,
    Crash,
}

fn doing() -> impl Strategy<Value = Do> {
    prop_oneof![
        6 => any::<u8>().prop_map(Do::Add),
        2 => any::<u8>().prop_map(Do::Remove),
        2 => Just(Do::Undo),
        1 => Just(Do::Redo),
        6 => any::<u8>().prop_map(Do::Switch),
        2 => (any::<u8>(), any::<bool>()).prop_map(|(n, s)| Do::New(n, s)),
        1 => any::<u8>().prop_map(Do::Drop),
        1 => (any::<u8>(), any::<u8>()).prop_map(|(a, n)| Do::Rename(a, n)),
        2 => Just(Do::Save),
        1 => Just(Do::Autosave),
        1 => Just(Do::Reopen),
        1 => Just(Do::Crash),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..Default::default() })]

    /// Beside a plain table of what each one holds and what of it is saved.
    #[test]
    fn random_edits_never_cross_between_alternates(all_of_it in proptest::collection::vec(doing(), 1..50)) {
        let (s, b) = song();
        let mut b = Some(b);
        // id -> (now, on disk)
        let mut want: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
        want.insert(MAIN.into(), (vec!["Vox".into()], vec!["Vox".into()]));
        for (i, d) in all_of_it.into_iter().enumerate() {
            let bundle = b.as_mut().unwrap();
            let here = bundle.open_alternate().id.clone();
            let pick = |n: u8, b: &ProjectBundle| b.alternates()[n as usize % b.alternates().len()].id.clone();
            match d {
                Do::Add(n) => add(bundle, &format!("{n}.{i}")),
                Do::Remove(n) => {
                    let roots = bundle.project().snapshot().roots.clone();
                    if let Some(r) = roots.get(n as usize % roots.len().max(1)) {
                        bundle.project_mut().delete_node(r.id).unwrap();
                    }
                }
                Do::Undo => drop(bundle.project_mut().undo().unwrap()),
                Do::Redo => drop(bundle.project_mut().redo().unwrap()),
                Do::Switch(n) => {
                    let to = pick(n, bundle);
                    bundle.switch_alternate(&to).unwrap();
                    if to != here {
                        let w = want.get_mut(&here).unwrap();
                        w.1 = w.0.clone();
                    }
                }
                Do::New(n, sketch) => {
                    let now = tracks(bundle.project());
                    if let Ok(id) = bundle.new_alternate(&format!("N{n}"), None, sketch, 0) {
                        want.insert(here.clone(), (now.clone(), now.clone()));
                        want.insert(id, (now.clone(), now));
                    }
                }
                Do::Drop(n) => {
                    let id = pick(n, bundle);
                    if bundle.remove_alternate(&id).is_ok() {
                        want.remove(&id);
                    }
                }
                Do::Rename(a, n) => drop(bundle.rename_alternate(&pick(a, bundle), &format!("R{n}"))),
                Do::Save => {
                    bundle.save().unwrap();
                    let w = want.get_mut(&here).unwrap();
                    w.1 = w.0.clone();
                }
                Do::Autosave => drop(bundle.autosave(i as i64).unwrap()),
                Do::Reopen | Do::Crash => {
                    let old = b.take().unwrap();
                    if matches!(d, Do::Reopen) {
                        old.close().unwrap();
                        let w = want.get_mut(&here).unwrap();
                        w.1 = w.0.clone();
                    } else {
                        drop(old);
                    }
                    for w in want.values_mut() {
                        w.0 = w.1.clone();
                    }
                    let (again, report) = ProjectBundle::open(&s.root, None).unwrap();
                    prop_assert_eq!(report.trouble, None);
                    b = Some(again);
                }
            }
            let bundle = b.as_ref().unwrap();
            let open = bundle.open_alternate().id.clone();
            let now = tracks(bundle.project());
            if matches!(d, Do::Add(_) | Do::Remove(_) | Do::Undo | Do::Redo) {
                want.get_mut(&open).unwrap().0 = now;
            } else {
                prop_assert_eq!(&now, &want[&open].0);
            }
            let ids: std::collections::BTreeSet<_> = bundle.alternates().iter().map(|a| a.id.clone()).collect();
            prop_assert_eq!(ids, want.keys().cloned().collect());
        }
        let mut b = b.unwrap();
        for (id, (now, _)) in &want {
            b.switch_alternate(id).unwrap();
            prop_assert_eq!(&tracks(b.project()), now);
        }
    }

    /// Whatever is in the folder, opening it and going through all there are
    /// neither panics nor changes a document.
    #[test]
    fn random_files_in_the_folder_never_crash(
        list in prop_oneof![
            proptest::collection::vec(any::<u8>(), 0..300),
            "\\{\"version\":[0-9]{1,12},\"open\":\"[a-z0-9./-]{0,12}\",\"alternates\":\\[\\{\"id\":\"[a-z]{1,3}-[0-9a-f]{8}\",\"name\":\"[^\"\\\\]{0,9}\",\"peer\":\"[0-9]{0,22}\",\"from\":\"[a-z0-9-]{0,12}\"\\}\\]\\}"
                .prop_map(String::into_bytes),
        ],
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
    ) {
        let (s, mut b) = song();
        let id = b.new_alternate("A", None, false, 1).unwrap();
        add(&mut b, "In A");
        b.close().unwrap();
        let mut bytes = fs::read(file(&s.root, &id)).unwrap();
        for (at, x) in &flips {
            let at = at.index(bytes.len());
            bytes[at] = *x;
        }
        fs::write(file(&s.root, &id), &bytes).unwrap();
        fs::write(s.root.join("Project").join(LIST_FILE), &list).unwrap();
        let (mut b, _) = ProjectBundle::open(&s.root, None).unwrap();
        for a in b.alternates().to_vec() {
            let _ = b.switch_alternate(&a.id);
        }
        b.switch_alternate(MAIN).unwrap();
        prop_assert_eq!(tracks(b.project()), ["Vox"]);
        prop_assert_eq!(fs::read(file(&s.root, &id)).unwrap(), bytes);
    }
}

#[test]
fn a_copy_of_the_folder_is_a_song_of_its_own() {
    let (s, mut b) = song();
    b.new_alternate("A", None, false, 1).unwrap();
    add(&mut b, "In A");
    b.close().unwrap();
    let to = s.root.parent().unwrap().join("Copy.backline");
    copy(&s.root, &to);
    let mut b = open(&to);
    add(&mut b, "In the copy");
    b.close().unwrap();
    assert_eq!(tracks(open(&s.root).project()), ["Vox", "In A"]);
    assert_eq!(tracks(open(&to).project()), ["Vox", "In A", "In the copy"]);
}
