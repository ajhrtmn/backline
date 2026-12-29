//! Another Alternate opened while things go on (M6 piece 11): what's under
//! way stays the one's it began in.

use super::*;

struct Song {
    _dir: tempfile::TempDir,
    p: Box<Project>,
}

impl Song {
    fn new(lines: &[&str]) -> Song {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("S.backline");
        let p = project_create_at(&root.to_string_lossy(), "S").unwrap();
        let mut s = Song { _dir: dir, p };
        lines.iter().for_each(|l| drop(s.run(l)));
        s
    }
    fn run(&mut self, line: &str) -> String {
        let said = self.p.run_command(line, 1);
        said.unwrap_or_else(|e| panic!("{line}: {e}"))
    }
    fn id(&self, name: &str) -> String {
        let n = self.p.nodes().into_iter().find(|n| n.name == name);
        n.unwrap_or_else(|| panic!("no {name}")).id
    }
}

#[test]
fn the_shell_hears_of_a_switch_once_and_songs_say_whose_they_are() {
    let mut s = Song::new(&["track.add audio A"]);
    assert_eq!((s.p.alternate(), &*s.p.alternate_name()), ("", ""));
    assert!(!s.p.take_switched());
    s.run("alt.new Edit");
    assert!(s.p.alternate().starts_with("edit-"));
    assert_eq!(s.p.alternate_name(), "Edit");
    assert!(s.p.take_switched() && !s.p.take_switched());
    let song = s.p.engine_song(&engine_song_blank());
    assert_eq!(song.alternate(), s.p.alternate());
    s.run("alt.rename Edit Radio");
    assert!(!s.p.take_switched(), "only its name");
    s.run("alt.switch Main");
    assert_eq!((s.p.alternate(), &*s.p.alternate_name()), ("", "Main"));
}

#[test]
fn a_recording_under_way_keeps_its_alternate_open() {
    let mut s = Song::new(&["track.add audio A", "input A 1", "alt.new Edit"]);
    let how = ffi::BridgeListening {
        rate: 48_000,
        channels: 1,
        hears: vec![ffi::BridgeHears {
            first: 0,
            channels: 1,
        }],
        latency: 0,
        input_latency: 0,
        date: "2026-12-27".into(),
        time: "10:00:00".into(),
    };
    let take = s.p.start_capture(&[s.id("A")], how).unwrap();
    for line in ["alt.switch Main", "alt.new B", "sketch", "alt.remove Edit"] {
        let why = s.p.run_command(line, 1).unwrap_err().to_string();
        assert_eq!(why, "Stop recording first", "{line}");
    }
    s.run("alt.rename Edit Radio");
    s.run("fader.set A -3");
    take.stop();
    s.p.add_capture(take).unwrap();
    s.run("alt.switch Main");
}

#[test]
fn a_print_goes_where_it_was_begun() {
    let mut s = Song::new(&[
        "track.add instrument A",
        "instrument.set A synth",
        "clip.new A 0s 1s",
        "note.add A#1 60 0 1",
    ]);
    let job = |s: &Song| ffi::BridgePrintJob {
        node: s.id("A"),
        alternate: s.p.alternate().into(),
        ..Default::default()
    };
    let in_main = job(&s);
    let print = |s: &mut Song, job: &ffi::BridgePrintJob, meanwhile: &str| {
        let mut p = s.p.start_printing(job).unwrap();
        s.run(meanwhile);
        p.add(&[0.5; 48_000], &[0.5; 48_000]).unwrap();
        p.end_song().unwrap();
        s.p.finish_printing(p, 1).unwrap()
    };
    // Begun in Main, finished in another; and one that waited meanwhile.
    let said = print(&mut s, &in_main, "alt.new Edit");
    assert_eq!(said, "Bounced \"A\", in \"Main\"");
    assert_eq!(s.p.nodes().len(), 1, "nothing here");
    s.run("alt.switch Main");
    assert_eq!(s.p.nodes().len(), 2);
    s.run("undo");
    assert_eq!(s.p.nodes().len(), 1);
    s.run("alt.switch Edit");
    let said = print(&mut s, &in_main, "track.add audio New");
    assert_eq!(said, "Bounced \"A\", in \"Main\"");
    // Its Alternate went meanwhile: said, and nothing is lost.
    let in_edit = job(&s);
    let mut p = s.p.start_printing(&in_edit).unwrap();
    s.run("alt.remove Edit");
    p.add(&[0.5; 480], &[0.5; 480]).unwrap();
    p.end_song().unwrap();
    let why = s.p.finish_printing(p, 1).unwrap_err().to_string();
    assert!(why.contains("isn't there any more"), "{why}");
    assert!(s.p.start_printing(&in_edit).is_err());
}

#[test]
fn a_take_being_listened_to_stays_behind() {
    let mut s = Song::new(&["track.add audio A"]);
    let a = s.id("A").parse().unwrap();
    s.p.listen_to(a, Some(bl_model::TakeId("x".into())));
    s.run("alt.new Edit");
    assert!(!s.p.stop_listening());
}

#[test]
fn hands_write_into_the_one_they_were_on() {
    let mut s = Song::new(&["track.add audio A", "alt.new Edit"]);
    let a = s.id("A");
    let fader = bl_model::LaneTarget::Fader;
    s.p.set_mode_of(&a, bl_edit::writing::WriteMode::Touch, 1)
        .unwrap();
    let stamper = hands::hand_stamper_new();
    let song = s.p.engine_song(&engine_song_blank());
    s.p.engine_has(&song);
    stamper.follow(&song);
    let gains = lanes::gains_new();
    gains.follow_strip(&song, 0);
    let plays = lanes::fader_new(&gains, 48_000.0);
    s.p.follow_hands(true, 0, true, 1);
    for k in 0..20 {
        assert!(s.p.touch_control(&a, &fader, -f64::from(k), 0.0));
        let (mut l, mut r) = ([0.0_f32; 480], [0.0_f32; 480]);
        // SAFETY: both hold 480 samples, and nobody else plays it.
        unsafe {
            let (l, r) = (l.as_mut_ptr(), r.as_mut_ptr());
            plays.rt_fade(l, r, 480, i64::from(k) * 480, true);
        }
        stamper.rt_stamp(f64::from(k) * 0.01, 0.01);
        s.p.follow_hands(true, i64::from(k) * 480, true, 1);
    }
    s.run("alt.switch Main");
    let lanes = |s: &Song| s.p.model().snapshot().roots[0].lanes.len();
    assert_eq!(lanes(&s), 0, "none of it here");
    assert!(!s.p.follow_hands(true, 48_000, true, 1), "nor later");
    assert_eq!(lanes(&s), 0);
    s.run("alt.switch Edit");
    assert_eq!(lanes(&s), 1);
}

#[test]
fn an_autosave_from_a_crash_is_offered_when_its_alternate_opens() {
    let mut s = Song::new(&["track.add audio A", "alt.new Edit"]);
    s.p.save_to_disk().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    s.run("track.add audio Lost");
    s.p.autosave(5).unwrap();
    let root = s.p.root_path();
    s.p.abandon_session().unwrap();
    // The song was the one open last, says a list from before.
    let mut p = project_open_at(&root).unwrap();
    assert!(!p.newer_autosave().is_empty(), "it was open");
    let auto = p.newer_autosave();
    p.run_command("alt.switch Main", 1).unwrap();
    assert_eq!(p.newer_autosave(), "", "none for this one");
    assert!(
        p.recover_autosave(&auto).is_err(),
        "and it isn't merged in here"
    );
    assert_eq!(p.nodes().len(), 1);
}

#[test]
fn an_export_is_marked_where_it_was_begun() {
    let mut s = Song::new(&["track.add audio A", "alt.new Edit"]);
    let to = s._dir.path().join("Mix.wav");
    let out = s.p.start_export(&to.to_string_lossy(), false, "", "");
    drop(out.unwrap());
    let was = s.p.model().snapshot();
    s.run("track.add audio B");
    s.run("alt.switch Main");
    s.p.exported(9).unwrap();
    s.p.exported(10).unwrap(); // once
    let said = s.run("history.list");
    assert_eq!(said, "* Main\n  Edit\n    Mix.wav  (export)");
    s.run("alt.switch Edit");
    let v = s.p.model().versions();
    assert_eq!(v.len(), 1);
    assert_eq!(s.p.model().snapshot_at(&v[0].id).unwrap(), was);
}

/// The engine keeps the files it opened: after a repair it's to open them
/// anew, and only then.
#[test]
fn the_shell_hears_once_that_files_were_put_back() {
    let mut s = Song::new(&["track.add audio A"]);
    let wav = s._dir.path().join("a.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    (0..480).for_each(|i| w.write_sample(i as i16).unwrap());
    w.finalize().unwrap();
    let wav = bl_commands::quote(&wav.to_string_lossy());
    s.run(&format!("audio.import A {wav}"));
    assert!(!s.p.take_remade(), "an import is an edit like any other");
    let clip = s.p.clips()[0].asset.clone();
    let there = std::path::PathBuf::from(s.p.playable_path(&clip).unwrap());
    std::fs::rename(&there, s._dir.path().join("S.backline/moved.wav")).unwrap();
    assert!(s.p.playable_path(&clip).is_err());
    s.run("mend");
    assert!(!s.p.take_remade(), "it only said something");
    let folder = bl_commands::quote(&s._dir.path().to_string_lossy());
    s.run(&format!("mend.find {folder}"));
    assert!(s.p.take_remade() && !s.p.take_remade());
    assert!(s.p.playable_path(&clip).is_ok());
}

#[test]
fn no_file_is_moved_under_a_recording() {
    let mut s = Song::new(&["track.add audio A"]);
    let under = std::sync::Arc::new(capture::Under::Way);
    *s.p.recording.borrow_mut() = std::sync::Arc::downgrade(&under);
    for line in ["mend.find", "mend.undo", "clean.up", "bin.back 1"] {
        let why = s.p.run_command(line, 1).unwrap_err().to_string();
        assert!(why.contains("Stop recording first"), "{line}: {why}");
    }
    drop(under);
    s.run("clean.up");
}
