//! Compare by ear, driven with a pointer; the deck is played by the test.

use super::super::tests::{all_drawn_at, click, frame};
use super::*;
use bl_web::Session;

struct Hand {
    song: Session,
    app: App,
    ctx: egui::Context,
}

impl Hand {
    fn new() -> Hand {
        let song = Session::empty().unwrap();
        let mut app = App::new(&song);
        app.saved.desktop = true;
        let ctx = egui::Context::default();
        let mut h = Hand { song, app, ctx };
        for l in [
            "track.add audio Vox",
            "track.add audio Bass",
            "clip.add Vox a.wav 0 4s",
            "insert.add Vox compressor",
            "insert.set Vox 1 ratio 8",
            "version.save before",
            "fader.set Vox -3",
        ] {
            h.run(l);
        }
        h.rest();
        h
    }
    fn say(&mut self, line: &str) -> (String, bool) {
        self.app.run(&mut self.song, line, 0);
        self.app.answer.clone().unwrap_or_default()
    }
    fn run(&mut self, line: &str) -> String {
        let a = self.say(line);
        assert!(!a.1, "{line}: {}", a.0);
        a.0
    }
    fn refused(&mut self, line: &str) -> String {
        let a = self.say(line);
        assert!(a.1, "{line} ran: {}", a.0);
        a.0
    }
    fn rest(&mut self) {
        for _ in 0..3 {
            frame(&mut self.app, &mut self.song, &self.ctx, vec![]);
        }
    }
    fn sees(&mut self, says: &str) -> bool {
        let (app, song) = (&mut self.app, &mut self.song);
        !all_drawn_at(app, song, &self.ctx, says).is_empty()
    }
    fn tap(&mut self, says: &str) {
        let (app, song) = (&mut self.app, &mut self.song);
        let at = all_drawn_at(app, song, &self.ctx, says);
        let at = at.first().unwrap_or_else(|| panic!("no {says:?}")).center();
        click(&mut self.app, &mut self.song, &self.ctx, at);
        self.rest();
    }
    /// What was asked of the shell, without the songs.
    fn asked(&mut self) -> Vec<String> {
        let name = |a| match a {
            HearAsk::Pair(p) => {
                let f = |s: &ProjectSnapshot| s.roots.first().map_or(9.0, |n| n.fader_db);
                format!("pair {} {}", f(&p[0]), f(&p[1]))
            }
            a => format!("{a:?}"),
        };
        self.app.take_hear_asks().into_iter().map(name).collect()
    }
}

#[test]
fn a_and_b_are_flipped_by_taps_alone_and_tapping_again_is_the_song() {
    let mut h = Hand::new();
    h.run("compare before");
    h.rest();
    assert!(h.asked().is_empty(), "nothing is rendered until you listen");
    h.tap("A");
    assert_eq!(h.asked(), ["pair 0 -3", "Hear(A)"]);
    h.tap("B");
    h.tap("Difference");
    assert_eq!(h.asked(), ["Hear(B)", "Hear(Difference)"]);
    h.tap("Difference");
    assert_eq!(h.asked(), ["Hear(Song)"]);
    h.run("compare.listen");
    h.run("ab");
    h.run("ab flip");
    assert_eq!(h.asked(), ["Hear(A)", "Hear(B)", "Hear(A)"]);
    h.tap("Same loudness");
    assert_eq!(h.asked(), ["Match(false)"]);
    h.tap("Close");
    assert_eq!(h.asked(), ["Stop"]);
    assert_eq!(h.app.hearing.asked, Hear::Song);
    assert!(h
        .refused("compare.listen a")
        .contains("nothing is being compared"));
}

#[test]
fn an_edit_while_you_listen_is_heard_and_one_before_costs_nothing() {
    let mut h = Hand::new();
    h.run("compare before");
    h.run("fader.set Vox -4");
    h.rest();
    assert!(h.asked().is_empty());
    h.run("compare.listen b");
    h.asked();
    h.run("fader.set Vox -9");
    h.rest();
    assert_eq!(h.asked(), ["pair 0 -9"]);
    // Looked at the other way round.
    h.tap("Swap");
    assert_eq!(h.asked(), ["pair -9 0"]);
}

#[test]
fn the_difference_a_setting_makes_is_its_track_with_it_and_without() {
    let mut h = Hand::new();
    h.run("compare.without Vox 1 ratio");
    let asks = h.app.take_hear_asks();
    let [HearAsk::Pair(p), HearAsk::Hear(Hear::B)] = &asks[..] else {
        panic!("{asks:?}");
    };
    let ratio = |s: &ProjectSnapshot| s.roots[0].inserts[0].param("ratio");
    assert_eq!((ratio(&p[0]), ratio(&p[1])), (None, Some(8.0)));
    assert!(p.iter().all(|s| s.walk().len() == 1), "the track by itself");
    // The list says what it is, and follows what's done to it.
    h.rest();
    assert!(h.sees("A: without Compressor's Ratio"));
    h.run("insert.set Vox 1 ratio 4");
    h.rest();
    let asks = h.app.take_hear_asks();
    let [HearAsk::Pair(p)] = &asks[..] else {
        panic!("{asks:?}");
    };
    assert_eq!((ratio(&p[0]), ratio(&p[1])), (None, Some(4.0)));
    // Without the plugin there's no difference left.
    h.run("insert.remove Vox 1");
    h.rest();
    assert_eq!(h.asked(), ["Stop"]);
    for (line, why) in [
        ("compare.without Vox 1", "no plugin"),
        ("compare.without Nobody 1", "Nobody"),
        ("compare.without Vox 0", "slot"),
        ("compare.without Vox instrument", "no plugin"),
    ] {
        let said = h.refused(line);
        assert!(said.contains(why), "{line}: {said}");
    }
    h.run("insert.add Vox compressor");
    assert!(h
        .refused("compare.without Vox 1 ratio")
        .contains("starts out"));
    assert!(h
        .refused("compare.without Vox 1 wobble")
        .contains("no setting"));
    h.run("insert.bypass Vox 1 on");
    assert!(h.refused("compare.without Vox 1").contains("bypassed"));
}

#[test]
fn an_explainer_and_a_plugins_panel_offer_it() {
    let mut h = Hand::new();
    let vox = h.app.view.nodes[0].id.clone();
    // Nothing on the track it's about, nothing to hear.
    h.run("explain reverb");
    h.rest();
    assert!(!h.sees("Hear the difference"));
    h.app.edit.selected_track = Some(vox.clone());
    h.run("explain compressor ratio");
    h.rest();
    assert_eq!(
        h.app.hear_line("compressor.ratio").as_deref(),
        Some("compare.without Vox 1 ratio")
    );
    h.tap("Hear the difference");
    assert_eq!(h.asked(), ["pair 0 0", "Hear(B)"]);
    // The plugin's own button.
    h.run("compare.close");
    h.run("explain");
    h.app.open_insert = Some((vox, 0));
    h.rest();
    h.asked();
    h.tap("Hear the difference");
    assert_eq!(h.asked(), ["pair 0 0", "Hear(B)"]);
}

#[test]
fn in_the_browser_the_buttons_say_there_is_no_sound_yet() {
    let mut h = Hand::new();
    h.app.saved.desktop = false;
    h.run("compare before");
    h.rest();
    h.tap("A");
    assert!(h.asked().is_empty());
    assert!(h.sees("Hear them in the desktop app: there's no sound in the browser yet."));
    assert!(h.refused("compare.listen a").contains("desktop app"));
    // The list is there all the same.
    assert!(h.sees("A: before"));
}

#[test]
fn it_says_what_you_would_want_to_know() {
    let s = HearStatus {
        asked: Hear::B,
        ready: true,
        playing: true,
        matched: true,
        louder_db: Some(13),
        ..Default::default()
    };
    let says = |f: &dyn Fn(&mut HearStatus)| {
        let mut s = s.clone();
        f(&mut s);
        s.words()
    };
    assert_eq!(
        says(&|_| {}),
        "B is 1.3 dB louder, so it's turned down to match."
    );
    assert_eq!(says(&|s| s.matched = false), "B is 1.3 dB louder than A.");
    assert!(says(&|s| s.louder_db = Some(-5)).starts_with("A is 0.5 dB louder"));
    assert_eq!(
        says(&|s| s.louder_db = Some(0)),
        "Both are as loud as each other."
    );
    assert!(says(&|s| (s.ready, s.lit) = (false, false)).contains("Getting"));
    assert!(!says(&|s| (s.ready, s.lit) = (false, true)).contains("Getting"));
    assert!(says(&|s| s.again = true).contains("again"));
    let lacks = |sounds, plugins| Missing { sounds, plugins };
    let none = Missing::default();
    assert!(says(&|s| s.missing = [lacks(2, 1), none]).contains("2 sounds' files are missing in A"));
    assert!(says(&|s| s.missing = [none, lacks(0, 1)]).contains("A plugin in B isn't on this"));
    assert!(says(&|s| s.missing = [none, lacks(0, 3)]).contains("3 plugins in B aren't on this"));
    assert!(says(&|s| s.asked = Hear::Difference).contains("Silence"));
    assert_eq!(
        says(&|s| s.said = "The disk is full.".into()),
        "The disk is full."
    );
    assert!(says(&|s| s.louder_db = Some(i32::MIN + 1)).contains("dB louder"));
}
