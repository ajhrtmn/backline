//! The cases nobody plans for: disks that fill up, files that can't be moved,
//! names and links from elsewhere, clocks that jump.

use super::judge::{Trouble, Unset};
use super::*;
use std::fs;

const NOW: i64 = 1_800_000_000_000;

fn wav(file: &Path, seed: u8) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(file, spec).unwrap();
    for i in 0..400u32 {
        w.write_sample((i * (u32::from(seed) + 1)) as i16).unwrap();
    }
    w.finalize().unwrap();
}

/// A closed song with a sound on a track, worked on twice.
fn song(dir: &Path) -> PathBuf {
    let root = dir.join("Song.backline");
    let mut b = ProjectBundle::create(&root, "Song", None).unwrap();
    let t = b.project_mut().add_node(None, NodeKind::AudioTrack, "Gtr");
    let take = dir.join("Take.wav");
    wav(&take, 1);
    b.import_audio(&take, t.unwrap(), 0).unwrap();
    fs::remove_file(take).unwrap();
    b.close().unwrap();
    root
}

fn open(root: &Path) -> ProjectBundle {
    ProjectBundle::open(root, None).unwrap().0
}

fn says(all: &[Trouble]) -> Vec<&str> {
    all.iter().map(|t| t.says.as_str()).collect()
}

fn take(root: &Path) -> PathBuf {
    root.join("Audio Files/Take.wav")
}

#[test]
fn a_healthy_song_has_nothing_to_say() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    assert!(look(&root, true).unwrap().troubles(NOW).is_empty());
    let b = open(&root);
    assert!(b.glance().troubles(NOW).is_empty());
    assert!(b.examine().troubles(NOW).is_empty());
}

#[test]
fn what_other_systems_leave_in_a_folder_isnt_a_sound() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let audio = root.join("Audio Files");
    for junk in [
        ".DS_Store",
        "._Take.wav",
        "Thumbs.db",
        "desktop.ini",
        "a.wav.part",
        "b.tmp",
    ] {
        fs::write(audio.join(junk), "junk").unwrap();
    }
    // The same sound twice is no news either.
    fs::copy(take(&root), audio.join("Take copy.wav")).unwrap();
    let found = look(&root, true).unwrap().troubles(NOW);
    assert_eq!(says(&found), Vec::<&str>::new());
    fs::remove_file(root.join("Project/assets.json")).unwrap();
    let mut b = open(&root);
    b.mend(&Does::List, NOW).unwrap();
    assert_eq!(b.folder().manifest().assets.len(), 1);
}

#[test]
fn a_sound_with_a_name_no_list_may_hold_isnt_asked_about_for_ever() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let long = format!("{}.wav", "é".repeat(120));
    for (i, name) in [
        "Take 2 \"loud\" $HOME `x`.wav",
        " .wav",
        "日本語 🎸.wav",
        &long,
    ]
    .into_iter()
    .enumerate()
    {
        let file = root.join("Audio Files").join(name);
        if fs::write(&file, "").is_ok() {
            wav(&file, 10 + i as u8);
        }
    }
    #[cfg(unix)]
    wav(&root.join("Audio Files/12:30\\x.wav"), 30);
    let mut b = open(&root);
    assert_eq!(says(&b.examine().troubles(NOW)).len(), 1);
    b.mend(&Does::List, NOW).unwrap();
    assert_eq!(says(&b.examine().troubles(NOW)), Vec::<&str>::new());
    assert!(b.folder().manifest().assets.len() >= 4);
}

#[test]
fn a_sound_is_found_under_the_same_name_spelt_in_other_bytes() {
    // A Mac takes "é" apart, others don't: a zip keeps what it was given.
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let list = root.join("Project/assets.json");
    let text = fs::read_to_string(&list).unwrap();
    fs::write(&list, text.replace("Take.wav", "Pr\u{e9}lude.wav")).unwrap();
    fs::rename(take(&root), root.join("Audio Files/Pre\u{301}lude.wav")).unwrap();
    let mut b = open(&root);
    if !b.glance().sounds.is_empty() {
        b.mend(&Does::Find(None), NOW).unwrap();
    }
    assert!(b.examine().troubles(NOW).is_empty());
}

#[test]
fn a_second_repair_or_an_open_song_is_refused_and_nothing_changes() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    fs::remove_file(root.join("Project/assets.json")).unwrap();
    let b = open(&root);
    let is_open = |r: Result<String>| matches!(r, Err(ProjectError::AlreadyOpen(_)));
    assert!(is_open(mend(&root, &Does::List, NOW)));
    assert!(matches!(
        unmend(&root, false),
        Err(ProjectError::AlreadyOpen(_))
    ));
    assert!(step::made(&root).is_empty());
    drop(b);
}

/// The first of so many moves can't be made, and all the others can: a file
/// that's open in another program.
struct Stuck(std::cell::Cell<usize>);

impl step::Disk for Stuck {
    fn write(&self, f: &Path, b: &[u8]) -> std::io::Result<()> {
        Real.write(f, b)
    }
    fn copy(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        Real.copy(a, b)
    }
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        let left = self.0.get();
        self.0.set(left.wrapping_sub(1));
        match left {
            0 => Err(std::io::Error::other("it's open in another program")),
            _ => Real.rename(a, b),
        }
    }
    fn remove(&self, f: &Path) -> std::io::Result<()> {
        Real.remove(f)
    }
}

/// The disk is full from this write on; moving and removing still go.
struct Full(std::cell::Cell<usize>);

impl Full {
    fn room(&self) -> std::io::Result<()> {
        let left = self.0.get();
        self.0.set(left.saturating_sub(1));
        match left {
            0 => Err(std::io::Error::other("no space left on the disk")),
            _ => Ok(()),
        }
    }
}

impl step::Disk for Full {
    fn write(&self, f: &Path, b: &[u8]) -> std::io::Result<()> {
        self.room().and_then(|_| Real.write(f, b))
    }
    fn copy(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        self.room().and_then(|_| Real.copy(a, b))
    }
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        Real.rename(a, b)
    }
    fn remove(&self, f: &Path) -> std::io::Result<()> {
        Real.remove(f)
    }
}

fn three() -> Vec<Swap> {
    vec![
        swap("Project/song.loro", New::Bytes(b"new".to_vec())),
        swap("Project/assets.json", New::Gone),
        swap("Audio Files/Take 2.wav", New::Bytes(b"more".to_vec())),
    ]
}

fn files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let all = files_in(root).into_iter();
    all.map(|(f, _)| (f.clone(), fs::read(f).unwrap()))
        .collect()
}

#[test]
fn a_repair_that_cant_be_finished_leaves_the_song_as_it_was() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let was = files(&root);
    // Every move, and every write but the last, which only notes the end.
    for at in 0..4 {
        let stuck = Stuck(at.into());
        assert!(step::make(&stuck, &root, "x", NOW, &three()).is_err());
        assert_eq!(files(&root), was, "stuck at {at}");
    }
    for at in 0..3 {
        let full = Full(at.into());
        assert!(step::make(&full, &root, "x", NOW, &three()).is_err());
        assert_eq!(files(&root), was, "full at {at}");
    }
    // All is in place by then.
    step::make(&Full(3.into()), &root, "x", NOW, &three()).unwrap();
    // Neither can its undo be left half way.
    let mended = files(&root);
    let songs = |all: &[(PathBuf, Vec<u8>)]| -> Vec<_> {
        let own = |f: &Path| !f.starts_with(root.join("Project/Mended"));
        all.iter().filter(|(f, _)| own(f)).cloned().collect()
    };
    for at in 0..4 {
        assert!(step::undo(&Stuck(at.into()), &root).is_err());
        assert_eq!(songs(&files(&root)), songs(&mended), "stuck at {at}");
    }
    step::undo(&Real, &root).unwrap();
    assert_eq!(songs(&files(&root)), was);
}

#[test]
fn what_a_power_cut_left_before_a_repair_began_is_cleared() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let left = root.join("Project/Mended/0001");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join("new-0"), vec![0; 1000]).unwrap();
    fs::write(left.join("new-1.tmp"), vec![0; 1000]).unwrap();
    // One whose note can't be read holds what was replaced: that stays.
    let kept = root.join("Project/Mended/0002");
    fs::create_dir_all(&kept).unwrap();
    fs::write(kept.join("old-0"), "the only one").unwrap();
    fs::write(kept.join("step.json"), "{").unwrap();
    step::make(&Real, &root, "x", NOW, &three()).unwrap();
    assert!(!left.exists() && kept.join("old-0").exists());
    assert!(root.join("Project/Mended/0003/step.json").exists());
}

#[cfg(unix)]
#[test]
fn links_in_a_song_lead_nowhere() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let own = d.path().join("my own file");
    fs::write(&own, "mine").unwrap();
    // Where a save would write beside the song's file.
    for name in ["song.loro.tmp", "assets.json.tmp", "alternates.json.tmp"] {
        symlink(&own, root.join("Project").join(name)).unwrap();
    }
    symlink(d.path(), root.join("Audio Files/round")).unwrap();
    symlink(&own, root.join("Audio Files/Mine.wav")).unwrap();
    let mut b = open(&root);
    b.project_mut()
        .add_node(None, NodeKind::AudioTrack, "2")
        .unwrap();
    b.save().unwrap();
    let _ = b.mend(&Does::List, NOW);
    assert_eq!(b.folder().manifest().assets.len(), 1);
    b.close().unwrap();
    assert_eq!(fs::read(&own).unwrap(), b"mine");

    // Nor through a folder that's a link.
    let away = d.path().join("away");
    fs::rename(root.join("Audio Files"), &away).unwrap();
    symlink(&away, root.join("Audio Files")).unwrap();
    let was = files(&away);
    let swaps = [swap("Audio Files/x.wav", New::Bytes(vec![1]))];
    assert!(step::make(&Real, &root, "x", NOW, &swaps).is_err());
    assert_eq!(files(&away), was);
}

#[test]
fn whatever_lies_where_the_song_was_it_comes_back() {
    let far = 1 << 40;
    type Put = fn(&Path);
    let kinds: [(&str, Put); 5] = [
        ("a folder", |f| fs::create_dir(f).unwrap()),
        ("nothing in it", |f| fs::write(f, "").unwrap()),
        ("only how it begins", |f| fs::write(f, "loro").unwrap()),
        ("zeros", |f| fs::write(f, vec![0; 100_000]).unwrap()),
        ("text", |f| {
            fs::write(f, "loro but not really, only a text").unwrap()
        }),
    ];
    for (what, put) in kinds {
        let d = tempfile::tempdir().unwrap();
        let root = song(d.path());
        let file = root.join("Project/song.loro");
        fs::remove_file(&file).unwrap();
        put(&file);
        assert!(ProjectBundle::open(&root, None).is_err(), "{what}");
        assert_eq!(mend_to_open(&root, NOW).unwrap().len(), 1, "{what}");
        let b = open(&root);
        assert_eq!(b.project().snapshot().walk().len(), 1, "{what}");
        drop(b);
        unmend(&root, false).unwrap();
        assert!(ProjectBundle::open(&root, None).is_err(), "{what}");
        unmend(&root, true).unwrap();
        step::forget(&root).unwrap();
        open(&root);
    }
    // One that says it's a terabyte isn't read at all.
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let file = root.join("Project/song.loro");
    let f = fs::OpenOptions::new().write(true).open(&file).unwrap();
    if f.set_len(far).is_ok() {
        assert!(ProjectBundle::open(&root, None).is_err());
        assert_eq!(mend_to_open(&root, NOW).unwrap().len(), 1);
        open(&root);
    }
}

#[test]
fn a_sound_on_a_disk_that_cant_be_written_is_found_and_brought_in() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let away = d.path().join("Backup");
    fs::create_dir_all(away.join("deep/er")).unwrap();
    let there = away.join("deep/er/other name.WAV");
    fs::rename(take(&root), &there).unwrap();
    let mut about = fs::metadata(&there).unwrap().permissions();
    about.set_readonly(true);
    fs::set_permissions(&there, about).unwrap();
    // The same length, and not it.
    let mut near = fs::read(&there).unwrap();
    *near.last_mut().unwrap() ^= 1;
    fs::write(away.join("a.wav"), near).unwrap();

    let mut b = open(&root);
    assert_eq!(b.glance().sounds.len(), 1);
    assert!(b.mend(&Does::Find(None), NOW).is_err());
    b.mend(&Does::Find(Some(away.clone())), NOW).unwrap();
    assert!(b.examine().troubles(NOW).is_empty());
    assert_eq!(fs::read(take(&root)).unwrap(), fs::read(&there).unwrap());
    assert!(!fs::metadata(take(&root)).unwrap().permissions().readonly());
    // And back, and again, with the song open.
    b.unmend(false).unwrap();
    assert_eq!(b.glance().sounds.len(), 1);
    b.unmend(true).unwrap();
    assert!(b.glance().sounds.is_empty());
}

#[test]
fn a_sound_is_taken_from_the_song_beside_which_isnt_touched() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let twin = d.path().join("Song old.backline");
    fs::create_dir_all(twin.join("Audio Files")).unwrap();
    fs::rename(take(&root), twin.join("Audio Files/x.wav")).unwrap();
    let was = files(&twin);
    open(&root).mend(&Does::Find(None), NOW).unwrap();
    assert!(look(&root, true).unwrap().troubles(NOW).is_empty());
    assert_eq!(files(&twin), was);
}

#[test]
fn a_sound_gone_on_without_isnt_said_again_and_says_so_when_its_back() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let away = d.path().join("away.wav");
    fs::rename(take(&root), &away).unwrap();
    let mut b = open(&root);
    let t = b.glance().troubles(NOW);
    assert_eq!(says(&t), ["\"Take.wav\" is missing."]);
    b.mend(&t[0].fixes[1].does, NOW).unwrap();
    assert!(b.examine().troubles(NOW).is_empty());
    b.unmend(false).unwrap();
    assert_eq!(b.glance().sounds.len(), 1);
    fs::rename(&away, take(&root)).unwrap();
    assert!(b.examine().troubles(NOW).is_empty());
}

#[test]
fn a_sound_that_changed_or_was_cut_off_is_kept_as_it_is() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let whole = fs::read(take(&root)).unwrap();
    for left in [whole.len() / 2, 44, 10, 0] {
        fs::write(take(&root), &whole[..left]).unwrap();
        let mut b = open(&root);
        let t = b.glance().troubles(NOW);
        assert_eq!(t.len(), 1, "{left}");
        assert!(t[0].says.contains("is cut off"), "{}", t[0].says);
        b.mend(&t[0].fixes[1].does, NOW).unwrap();
        assert!(b.examine().troubles(NOW).is_empty(), "{left}");
        b.unmend(false).unwrap();
        b.close().unwrap();
    }
    let mut other = whole;
    other[60] ^= 9;
    fs::write(take(&root), other).unwrap();
    let b = open(&root);
    assert!(b.glance().sounds.is_empty());
    assert_eq!(
        says(&b.examine().troubles(NOW)),
        ["\"Take.wav\" isn't the sound it was."]
    );
}

#[test]
fn two_copies_that_went_their_own_ways_are_put_together_or_side_by_side() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let file = root.join("Project/song.loro");
    let copy = root.join("Project/song (AJ's conflicted copy 2026-12-29).loro");
    fs::copy(&file, &copy).unwrap();
    let mut b = open(&root);
    // Nothing new in it yet.
    let t = b.glance().troubles(NOW);
    assert_eq!(t[0].fixes[0].label, "Put it away");
    let add = |b: &mut ProjectBundle, n: &str| {
        b.project_mut()
            .add_node(None, NodeKind::AudioTrack, n)
            .unwrap();
    };
    add(&mut b, "Here");
    b.close().unwrap();
    let mine = fs::read(&file).unwrap();
    fs::rename(&copy, &file).unwrap();
    let mut b = open(&root);
    add(&mut b, "There");
    b.save().unwrap();
    b.release();
    fs::rename(&file, &copy).unwrap();
    fs::write(&file, mine).unwrap();
    // What the other computer autosaved didn't come over.
    let mut b = open(&root);
    let names = |b: &ProjectBundle| -> Vec<String> {
        let s = b.project().snapshot();
        s.walk().iter().map(|(_, n)| n.name.clone()).collect()
    };
    let t = b.glance().troubles(NOW);
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!(t[0].fixes.len(), 2);
    b.mend(&t[0].fixes[0].does, NOW).unwrap();
    assert_eq!(names(&b).len(), 3);
    assert!(!copy.exists() && b.glance().troubles(NOW).is_empty());
    b.unmend(false).unwrap();
    assert_eq!(names(&b), ["Gtr", "Here"]);
    assert!(copy.exists());
    b.mend(&t[0].fixes[1].does, NOW).unwrap();
    assert_eq!(names(&b), ["Gtr", "Here"]);
    let other = b.alternates()[1].id.clone();
    let there = b
        .look_at(&other, |p| Ok(p.snapshot().walk().len()))
        .unwrap();
    assert_eq!(there, 2);
    // Another song's file, called the same way, is nobody's copy.
    b.unmend(false).unwrap();
    let stranger = Project::new(None).unwrap();
    fs::write(&copy, stranger.save().unwrap()).unwrap();
    assert!(b.glance().troubles(NOW).is_empty());
    assert!(b.mend(&t[0].fixes[0].does, NOW).is_err());
}

#[test]
fn a_plugin_whose_settings_are_gone_is_left_out_and_undone_like_any_edit() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let mut b = open(&root);
    let track = b.project().snapshot().walk()[0].1.id;
    let strip = bl_model::Strip::Node(track);
    b.project_mut()
        .add_insert(strip, None, "compressor", &[])
        .unwrap();
    let mut gone = b.project().snapshot().walk()[0].1.inserts.clone();
    gone[0].kind = "plugin:x".into();
    gone[0].state = Some("0".repeat(64));
    b.project_mut().set_inserts(strip, &gone).unwrap();
    let found = b.glance();
    let unset = Unset {
        plugin: "plugin:x".into(),
        track: Some("Gtr".into()),
        on: Some(track),
        slot: Some(0),
    };
    assert_eq!(found.unset, [unset]);
    b.mend(&found.troubles(NOW)[0].fixes[0].does, NOW).unwrap();
    assert!(b.glance().troubles(NOW).is_empty());
    assert!(b.project_mut().undo().unwrap());
    assert_eq!(b.glance().unset.len(), 1);
}

#[test]
fn a_clock_that_jumps_loses_no_autosave_and_says_no_nonsense() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let mut b = open(&root);
    for (i, now) in [NOW, 0, -5, i64::MAX, i64::MIN, NOW]
        .into_iter()
        .enumerate()
    {
        b.project_mut().set_title(&format!("T{i}")).unwrap();
        let file = b.autosave(now).unwrap();
        let p = Project::load(&fs::read(&file).unwrap(), None).unwrap();
        assert_eq!(p.snapshot().title, format!("T{i}"));
        assert_eq!(
            autosaves_in(&b.dir().join("Autosave")).unwrap().last(),
            Some(&file)
        );
    }
    for (then, now) in [(NOW, 0), (i64::MAX, i64::MIN), (i64::MIN, i64::MAX), (0, 0)] {
        assert!(judge::ago(then, now).ends_with(" ago"));
    }
}

#[test]
fn a_song_in_a_folder_with_an_awkward_name_is_mended_too() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let odd = d.path().join("It's 100% \"done\" $(x) & é.backline");
    if fs::rename(&root, &odd).is_err() {
        return; // Windows allows no quotes in a name.
    }
    fs::write(odd.join("Project/song.loro"), "gone").unwrap();
    fs::write(odd.join("Project/assets.json"), "gone").unwrap();
    assert_eq!(mend_to_open(&odd, NOW).unwrap().len(), 2);
    assert!(look(&odd, true).unwrap().troubles(NOW).is_empty());
}

#[test]
fn a_folder_that_isnt_a_song_or_is_empty_is_said_so() {
    let d = tempfile::tempdir().unwrap();
    assert!(look(d.path(), true).is_err());
    assert!(look(&d.path().join("no such"), true).is_err());
    assert!(mend_to_open(d.path(), NOW).is_err());
    fs::create_dir(d.path().join("Project")).unwrap();
    let found = look(d.path(), true).unwrap();
    assert!(!found.opens());
    // Nothing to begin from is still a song to begin.
    mend_to_open(d.path(), NOW).unwrap();
    open(d.path());
}

#[test]
fn what_a_cloud_folder_puts_back_in_between_is_kept_aside() {
    let d = tempfile::tempdir().unwrap();
    let root = song(d.path());
    let file = root.join("Project/song.loro");
    let was = fs::read(&file).unwrap();
    // Two moves were made, and the power went.
    let store = root.join("Project/Mended/0001");
    step::make(&Real, &root, "x", NOW, &three()).unwrap();
    let note = fs::read_to_string(store.join("step.json")).unwrap();
    fs::rename(&file, store.join("new-0")).unwrap();
    fs::write(
        store.join("step.json"),
        note.replace("\"done\"", "\"doing\""),
    )
    .unwrap();
    fs::write(&file, "from the cloud").unwrap();
    step::finish(&Real, &root).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"new");
    assert_eq!(
        fs::read(store.join("aside-0-0")).unwrap(),
        b"from the cloud"
    );
    step::undo(&Real, &root).unwrap();
    assert_eq!(fs::read(&file).unwrap(), was);
}
