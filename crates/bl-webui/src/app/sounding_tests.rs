//! "Why can't I hear this?", "No sound" and the standard view, by hand.

use super::super::tests::{tap_narrow, words_at};
use super::*;
use bl_web::Session;

struct Hand {
    app: App,
    song: Session,
    ctx: egui::Context,
}

impl Hand {
    fn new(lines: &[&str]) -> Hand {
        let mut song = Session::demo().unwrap();
        for l in lines {
            song.run(l, 0).unwrap_or_else(|e| panic!("{l}: {e}"));
        }
        let mut app = App::new(&song);
        app.saved.desktop = true;
        let ctx = egui::Context::default();
        let mut h = Hand { app, song, ctx };
        h.words();
        h
    }
    fn words(&mut self) -> Vec<String> {
        let mut last = Vec::new();
        for _ in 0..3 {
            let size = vec2(420.0, 800.0);
            last = words_at(&mut self.app, &mut self.song, &self.ctx, size, vec![]);
        }
        last.into_iter().map(|w| w.0).collect()
    }
    fn says(&mut self, what: &str) -> bool {
        self.words().iter().any(|w| w.contains(what))
    }
    fn run(&mut self, line: &str) -> (String, bool) {
        self.app.run(&mut self.song, line, 0);
        self.words();
        self.app.answer.clone().unwrap()
    }
    fn tap(&mut self, label: &str) {
        tap_narrow(&mut self.app, &mut self.song, &self.ctx, label);
        self.words();
    }
}

const TRACK: &[&str] = &["track.add audio Lost", "clip.add Lost a1 0s 60s"];

fn speakers(rate: u32) -> super::super::AudioSetup {
    super::super::AudioSetup {
        output: "Desk".into(),
        outputs: vec!["Desk".into(), "Headphones \"2\"".into()],
        rate,
        ..Default::default()
    }
}

#[test]
fn a_tap_mends_each_reason_until_the_track_is_heard() {
    let mut h = Hand::new(&[TRACK, &["mute Lost", "fader.set Lost -144"]].concat());
    let (said, refused) = h.run("track.why Lost");
    assert!(!refused, "{said}");
    assert_eq!(h.app.sounding.shows(), 2);
    assert!(h.says("Lost is muted") && h.says("all the way down"));
    h.tap("Unmute it");
    assert_eq!(h.app.sounding.shows(), 1);
    assert!(h.says("One thing keeps Lost quiet"));
    h.tap("Bring it up");
    assert!(h.says("Nothing in the song keeps Lost quiet"));
    h.tap("No sound?");
    assert!(h.app.sounding.check && h.app.sounding.sheet.is_none());
}

#[test]
fn the_window_goes_with_its_track() {
    let mut h = Hand::new(TRACK);
    h.run("why Lost");
    assert!(h.app.sounding.open());
    assert!(!h.run("track.delete Lost").1);
    assert!(!h.app.sounding.open());
    assert!(h.run("track.why Lost").1);
}

#[test]
fn no_sound_walks_from_the_device_to_the_song() {
    let mut h = Hand::new(&[]);
    h.app.set_audio_setup(speakers(0));
    h.run("sound.check on");
    assert!(h.says("No speakers or headphones are open"));
    h.tap("Use Headphones \"2\"");
    let asked = h.app.take_audio_requests();
    assert_eq!(
        asked,
        [("output".to_owned(), "Headphones \"2\"".to_owned())]
    );
    h.app.set_audio_setup(speakers(48_000));
    assert!(h.says("Sound goes to Desk"));
    h.run("listening off");
    assert!(h.says("LISTEN is turned down"));
    h.tap("Bring it to 0 dB");
    assert!(h.says("LISTEN is at 0 dB"));
    h.tap("Play the tone");
    assert_eq!(
        h.app.take_audio_requests(),
        [("tone".to_owned(), String::new())]
    );
    h.tap("I don't");
    assert!(h.says("The tone leaves Backline"));
    h.tap("I hear it");
    assert!(h.says("You heard the test tone"));
    // Another device: that says nothing about this one.
    let mut other = speakers(48_000);
    other.output = "Headphones \"2\"".into();
    h.app.set_audio_setup(other);
    assert!(h.says("Do you hear the test tone?"));
}

#[test]
fn what_is_closed_works_nothing_out_and_what_is_open_only_when_asked() {
    let mut h = Hand::new(TRACK);
    h.run("why Lost");
    assert!(!h.app.silence_is_old());
    h.words();
    assert!(!h.app.silence_is_old());
    h.app.sounding.changed();
    assert!(h.app.silence_is_old());
}

#[test]
fn a_view_that_is_only_zoomed_can_be_gone_back_to() {
    let mut h = Hand::new(&[]);
    let song = &h.app.view.clone();
    h.app.edit.timeline = bl_edit::Timeline::new(5e6, 40.0);
    h.words();
    let bent = h.app.shape_for_tests();
    h.run("view.standard");
    assert_ne!(h.app.shape_for_tests(), bent, "it fits the song again");
    h.run("view.standard back");
    assert_eq!(h.app.shape_for_tests(), bent);
    assert_eq!(h.app.view.nodes.len(), song.nodes.len());
}

#[test]
fn the_standard_view_puts_the_window_back_and_never_the_song() {
    let mut h = Hand::new(&[]);
    let made = h.app.shape_for_tests();
    let song = h.song.now().unwrap();
    for l in ["tempo.row off", "section.row off", "transport.follow off"] {
        h.run(l);
    }
    h.app.panes.left = false;
    h.app.panes.command = false;
    h.app.edit.set_tall(2.0);
    h.app.edit.scroll_y = 300.0;
    let first = h.app.view.nodes[0].id.clone();
    h.app.edit.folded.insert(first.clone());
    h.app.edit.keep_height(&first, 200.0);
    h.words();
    let bent = h.app.shape_for_tests();
    assert_ne!(bent, made);
    h.run("view.standard");
    let back = h.app.shape_for_tests();
    assert_eq!(back, made);
    // Twice, and the way back still leads to what was yours.
    h.run("view.standard");
    h.run("view.standard back");
    assert_eq!(h.app.shape_for_tests(), bent);
    assert!(h.run("view.standard back").1);
    assert_eq!(h.song.now().unwrap(), song);
}
