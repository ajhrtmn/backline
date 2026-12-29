//! The windows about the song's files, with real damage and a pointer.

use super::super::alternates::tests::Folder;
use super::super::tests::{tap_narrow, words_at};
use super::*;
use bl_project::ProjectBundle;
use std::fs;
use std::time::{Duration, Instant};

const NOW: i64 = 1_766_000_000_000;

/// A `Folder` whose files can be looked at, as the desktop app's can.
struct OnDisk(Folder);

impl Song for OnDisk {
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        self.0.run(line, now_ms)
    }
    fn view(&self) -> bl_web::SongView {
        self.0.view()
    }
    fn now(&self) -> Option<bl_model::ProjectSnapshot> {
        self.0.now()
    }
    fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String> {
        self.0.to_print(line)
    }
    fn mending(&self, now_ms: i64) -> Option<Sheet> {
        Some(mend::sheet(&self.0 .0, now_ms))
    }
    fn to_clean(&self) -> Result<Search, String> {
        self.0 .0.to_search().map_err(|e| e.to_string())
    }
    fn expect_mend(&mut self, planned: Planned) {
        self.0 .0.expect(planned);
    }
    fn expect_clean(&mut self, found: Spares) {
        self.0 .0.expect_clean(found);
    }
}

struct Hand {
    song: OnDisk,
    app: App,
    ctx: egui::Context,
    dir: tempfile::TempDir,
}

/// Half a kilobyte of sound, another for each seed.
fn wav(file: &Path, seed: u32) {
    let body: Vec<u8> = (0..500u32)
        .flat_map(|i| (i.wrapping_mul(seed) as i16).to_le_bytes())
        .collect();
    let head = [
        &b"RIFF\x0c\x04\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0"[..],
        &[0x80, 0xbb, 0, 0, 0, 0x77, 1, 0, 2, 0, 16, 0],
        b"data\xe8\x03\0\0",
    ];
    fs::write(file, [&head.concat()[..], &body].concat()).unwrap();
}

impl Hand {
    /// A song with so many sounds, each on a clip.
    fn new(sounds: u32) -> Hand {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("It's mine.backline");
        let mut b = ProjectBundle::create(root, "Mine", None).unwrap();
        let track = b.project_mut();
        let track = track.add_node(None, bl_model::NodeKind::AudioTrack, "Vox");
        let track = track.unwrap();
        for i in 0..sounds {
            let f = dir.path().join(format!("take {i}.wav"));
            wav(&f, 77 + i);
            b.import_audio(&f, track, i64::from(i) * 1000).unwrap();
        }
        b.save().unwrap();
        let song = OnDisk(Folder(b));
        let mut app = App::new(&song);
        app.saved.desktop = true;
        let ctx = egui::Context::default();
        let mut h = Hand {
            song,
            app,
            ctx,
            dir,
        };
        h.words();
        h
    }
    fn root(&self) -> PathBuf {
        self.song.0 .0.root().to_owned()
    }
    fn frame(&mut self) -> Vec<String> {
        let size = vec2(420.0, 800.0);
        let all = words_at(&mut self.app, &mut self.song, &self.ctx, size, vec![]);
        all.into_iter().map(|w| w.0).collect()
    }
    /// Every word on screen once nothing is under way.
    fn words(&mut self) -> Vec<String> {
        let since = Instant::now();
        self.frame();
        while self.app.mending.job.is_some() || self.app.mending.stale && self.shown() {
            assert!(since.elapsed() < Duration::from_secs(20), "it never ends");
            std::thread::sleep(Duration::from_millis(2));
            self.frame();
        }
        self.frame()
    }
    fn shown(&self) -> bool {
        self.app.mending.open || self.app.mending.cleaning
    }
    fn says(&mut self, what: &str) -> bool {
        self.words().iter().any(|w| w.contains(what))
    }
    fn tap(&mut self, what: &str) {
        self.words();
        tap_narrow(&mut self.app, &mut self.song, &self.ctx, what);
        self.words();
    }
    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, NOW);
        assert!(
            !self.app.answer.as_ref().is_some_and(|a| a.1),
            "{line}: {:?}",
            self.app.answer
        );
    }
    fn files(&self) -> Vec<PathBuf> {
        let all = fs::read_dir(self.root().join("Audio Files")).unwrap();
        all.map(|e| e.unwrap().path()).collect()
    }
}

#[test]
fn a_healthy_song_opens_with_no_window_and_says_so_when_asked() {
    let mut h = Hand::new(2);
    h.app.look_over(&h.song, NOW);
    assert!(!h.shown());
    assert!(h.app.mending.sheet.is_none(), "nothing's kept of it");
    h.run("mend.window");
    assert!(h.says("Nothing's wrong with the song's files."));
    h.tap("Read every sound");
    assert!(h.says("Every sound was read, and is whole."));
    h.run("mend.window off");
    h.frame();
    assert!(h.app.mending.sheet.is_none(), "nothing's kept of it");
}

#[test]
fn missing_sounds_are_said_on_opening_and_found_in_a_folder_thats_chosen() {
    let mut h = Hand::new(3);
    let away = h.dir.path().join("Old $drive 'x'");
    fs::create_dir(&away).unwrap();
    for (i, f) in h.files().iter().enumerate() {
        fs::rename(f, away.join(format!("{i}.wav"))).unwrap();
    }
    h.app.look_over(&h.song, NOW);
    assert!(h.says("is missing."));
    // Here it isn't, which is said in the window.
    h.tap("Find all 3 sounds");
    assert!(h.says("choose a folder to look in"));
    h.tap("Look in a folder...");
    assert_eq!(h.app.saved.take_requests(), [SongRequest::LookIn]);
    h.app.look_in(&away);
    assert!(h.says("Found 3 sounds"), "{:?}", h.app.mending.said);
    assert!(h.says("Nothing's wrong"));
    assert_eq!(h.files().len(), 3);
    h.tap("Take it back");
    assert!(h.says("Find all 3 sounds"));
    h.tap("Do it again");
    assert!(h.says("Nothing's wrong"));
    // Twice, for what can't be taken back.
    h.tap("Let go of them...");
    h.tap("Keep it");
    assert!(h.says("Take it back"));
    h.tap("Let go of them...");
    h.tap("Yes, for good");
    assert!(!h.says("Take it back"));
}

/// The song may change between the search and the line that uses it.
#[test]
fn what_was_found_for_a_song_that_changed_since_is_looked_for_again() {
    let mut h = Hand::new(1);
    let away = h.dir.path().join("away");
    fs::create_dir(&away).unwrap();
    fs::rename(&h.files()[0], away.join("x.wav")).unwrap();
    let line = format!("mend.find {}", quote(&away.to_string_lossy()));
    let planned = mend::work_out(&h.root(), &line, NOW).unwrap();
    let new = h.dir.path().join("new.wav");
    wav(&new, 900);
    let track = h.song.0 .0.project().snapshot().roots[0].id;
    h.song.0 .0.import_audio(&new, track, 0).unwrap();
    h.song.expect_mend(planned);
    h.run(&line);
    let song = &h.song.0 .0;
    assert!(song.glance().sounds.is_empty());
    assert_eq!(song.folder().manifest().assets.len(), 2, "the new one too");
}

#[test]
fn a_song_that_cant_be_opened_is_mended_and_opened_with_one_tap() {
    let mut h = Hand::new(1);
    let root = h.dir.path().join("Broken.backline");
    let b = ProjectBundle::create(&root, "Broken", None).unwrap();
    b.close().unwrap();
    fs::write(root.join("Project/song.loro"), "loro, once").unwrap();
    let was = fs::read(root.join("Project/song.loro")).unwrap();
    let why = ProjectBundle::open(&root, None).err().unwrap().to_string();
    h.app.cant_open(&root, &why);
    assert!(h.says("\"Broken\" couldn't be opened."));
    assert!(h.says("The song's own file is damaged."));
    assert_eq!(fs::read(root.join("Project/song.loro")).unwrap(), was);
    h.tap("Mend it and open it");
    let path = Some(root.to_string_lossy().into_owned());
    let open = SongRequest::Open {
        path,
        version: None,
    };
    assert_eq!(h.app.saved.take_requests(), [open]);
    ProjectBundle::open(&root, None).unwrap();
}

#[test]
fn a_closed_song_is_mended_by_the_fix_thats_chosen_and_nothing_else_is_touched() {
    let mut h = Hand::new(1);
    let root = h.dir.path().join("Broken.backline");
    ProjectBundle::create(&root, "B", None)
        .unwrap()
        .close()
        .unwrap();
    fs::write(root.join("Project/assets.json"), "[").unwrap();
    h.app.cant_open(&root, "why");
    h.tap("Make the list again");
    assert!(h.says("The list has 0 sounds"));
    assert!(h.says("Open the song"));
    h.tap("Take it back");
    assert!(h.says("sounds is damaged."));
    assert!(h.song.0 .0.glance().sounds.is_empty());
}

#[test]
fn what_is_no_song_or_is_held_by_another_says_why() {
    let mut h = Hand::new(1);
    let none = h.dir.path().join("nothing here");
    h.app.cant_open(&none, "it isn't a Backline project");
    assert!(h.says("couldn't be opened."));
    assert!(!h.says("Mend it and open it"));
    // This one is whole, and open here.
    let root = h.root();
    h.app.cant_open(&root, "it's open in another window");
    assert!(h.says("it's open in another window"));
    assert!(h.says("Open the song"));
}

#[test]
fn clean_up_shows_what_nothing_uses_and_its_bin_gives_it_back() {
    let mut h = Hand::new(3);
    h.run("clean.window");
    assert!(h.says("Every sound is used."));
    // One was in a Version, one never was.
    h.run("clip.delete Vox#3");
    h.run("version.save Early");
    h.run("clip.delete Vox#2");
    assert!(h.says("1 sound nothing uses, 1 kB"));
    assert!(h.says("1 sound only older Versions use, 1 kB"));
    assert!(h.says("in Early"));
    h.tap("Move to the bin");
    assert!(h.says("Every sound is used.") && h.says("THE BIN"));
    assert_eq!(h.files().len(), 2);
    h.tap("Put back");
    assert!(h.says("1 sound nothing uses") && !h.says("THE BIN"));
    assert_eq!(h.files().len(), 3);
    h.tap("Move to the bin");
    h.tap("Empty the bin...");
    h.tap("Keep it");
    assert!(h.says("THE BIN"));
    h.tap("Empty the bin...");
    h.tap("Yes, for good");
    assert!(!h.says("THE BIN"));
    // The other one takes its place, and doesn't lie over it.
    h.run("mend.window");
    assert!(h.app.mending.open && !h.app.mending.cleaning);
    h.run("clean.window");
    assert!(!h.app.mending.open && h.app.mending.cleaning);
    h.words();
    h.run("clean.window off");
    h.frame();
    assert!(h.app.mending.spares.is_none() && h.app.mending.sheet.is_none());
}

/// Names are the song's, so anything can be in them: none is drawn as
/// something else, and a thousand don't slow a frame.
#[test]
fn a_thousand_missing_sounds_are_a_list_that_ends() {
    let mut h = Hand::new(1);
    let fix = Fix {
        label: "Find it".into(),
        tells: "x".repeat(5000),
        line: "mend.find".into(),
        looks: true,
    };
    let row = |i: usize| Row {
        says: format!("\"{i}\u{202e}\n\t\0{}\" is missing.", "long ".repeat(200)),
        stops: false,
        fixes: vec![fix.clone(); 2],
    };
    h.run("mend.window");
    h.words();
    h.app.mending.sheet.as_mut().unwrap().rows = (0..1000).map(row).collect();
    let all = h.frame();
    assert!(all.iter().any(|w| w == "Find all 1000 sounds"));
    for size in [vec2(200.0, 150.0), vec2(4000.0, 2000.0), vec2(1.0, 1.0)] {
        words_at(&mut h.app, &mut h.song, &h.ctx, size, vec![]);
    }
}

#[test]
fn a_song_in_memory_has_no_such_windows() {
    let mut song = bl_web::Session::demo().unwrap();
    let mut app = App::new(&song);
    app.look_over(&song, NOW);
    for line in ["mend.window", "clean.window"] {
        app.run(&mut song, line, NOW);
        let said = app.answer.clone().unwrap();
        assert!(said.1 && said.0.contains("save the song"), "{said:?}");
    }
    assert!(!app.mending.open && !app.mending.cleaning);
}
