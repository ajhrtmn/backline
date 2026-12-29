//! Compare, driven with a pointer.

use super::super::tests::{all_drawn_at, click, frame, words_at};
use super::*;
use crate::compared::Kind;
use bl_web::Session;

struct Hand {
    song: Session,
    app: App,
    ctx: egui::Context,
}

impl Hand {
    /// Three tracks of clips, kept as the Version "before".
    fn new() -> Hand {
        let song = Session::empty().unwrap();
        let mut app = App::new(&song);
        app.low_tracks(crate::heights::ROW);
        let ctx = egui::Context::default();
        let mut h = Hand { song, app, ctx };
        for l in [
            "track.add audio Vox",
            "track.add audio Bass",
            "track.add audio Keys",
            "clip.add Vox a.wav 0 4s",
            "clip.add Vox b.wav 5s 4s",
            "clip.add Bass c.wav 0 4s",
            "version.save before",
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
    fn run(&mut self, line: &str) {
        let a = self.say(line);
        assert!(!a.1, "{line}: {}", a.0);
    }
    fn rest(&mut self) {
        for _ in 0..3 {
            frame(&mut self.app, &mut self.song, &self.ctx, vec![]);
        }
    }
    fn at(&mut self, says: &str) -> Vec<egui::Rect> {
        all_drawn_at(&mut self.app, &mut self.song, &self.ctx, says)
    }
    fn tap(&mut self, says: &str) {
        let at = self.at(says);
        let at = at.last().unwrap_or_else(|| panic!("no {says:?}")).center();
        click(&mut self.app, &mut self.song, &self.ctx, at);
        self.rest();
    }
    fn lines(&self) -> Vec<String> {
        self.app.compare_lines()
    }
    fn id(&self, track: &str) -> String {
        let n = self.app.view.nodes.iter().find(|n| n.name == track);
        n.expect("the track").id.clone()
    }
    fn kinds(&self, track: &str) -> Vec<Kind> {
        let id = self.id(track);
        let p = self.app.edit.compared.as_ref().expect("a picture");
        p.within(&id, 0, i64::MAX).map(|m| m.kind).collect()
    }
}

#[test]
fn a_version_is_compared_and_closed_by_taps_alone() {
    let mut h = Hand::new();
    h.run("clip.add Keys d.wav 2s 3s");
    let title = h.app.view.title.clone();
    h.tap(&title);
    h.tap("Compare");
    assert!(h.app.right == Right::Compare);
    let lines = h.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0], "[Keys]");
    assert_eq!(h.kinds("Keys"), [Kind::Added]);
    assert!(!h.at("A: before").is_empty() && !h.at("1 change").is_empty());
    h.tap(&lines[1]);
    assert_eq!(h.app.edit.selected_track, Some(h.id("Keys")));
    // The other way round what's new is what's gone.
    h.tap("Swap");
    assert_eq!(h.kinds("Keys"), [Kind::Removed]);
    h.tap("Close");
    assert!(h.app.comparing.is_none() && h.app.edit.compared.is_none());
    assert!(h.app.right == Right::Loops);
    assert!(h.at("Compare").is_empty(), "its tab is gone too");
}

#[test]
fn the_picture_says_what_happened_to_each_clip() {
    let mut h = Hand::new();
    h.run("clip.move Vox#2 12s");
    h.run("clip.delete Bass#1");
    h.run("compare before");
    assert_eq!(h.kinds("Vox"), [Kind::Moved]);
    assert_eq!(h.kinds("Bass"), [Kind::Removed]);
    assert_eq!(h.kinds("Keys"), []);
    let p = h.app.edit.compared.as_ref().unwrap();
    let vox = h.id("Vox");
    let m = p.within(&vox, 0, i64::MAX).next().unwrap();
    let rate = i64::from(h.app.view.sample_rate);
    assert_eq!(
        (m.was, m.is),
        (Some((5 * rate, 9 * rate)), Some((12 * rate, 16 * rate)))
    );
    // Found from either end of the arrow and between them, not beyond.
    for (from, to, seen) in [(0, 4, 0), (6, 7, 1), (10, 11, 1), (15, 20, 1), (17, 20, 0)] {
        let n = p.within(&vox, from * rate, to * rate).count();
        assert_eq!(n, seen, "{from}..{to}");
    }
    h.run("clip.move Vox#2 5s --to Keys");
    let keys = h.id("Keys");
    let p = h.app.edit.compared.as_ref().unwrap();
    let m = p.within(&keys, 0, i64::MAX).next().unwrap();
    assert_eq!((m.kind, m.from.as_deref()), (Kind::Moved, Some(&*vox)));
    h.rest();
}

#[test]
fn it_follows_the_song_and_says_nothing_of_what_was_undone() {
    let mut h = Hand::new();
    h.run("compare before");
    assert!(h.lines().is_empty());
    h.rest();
    assert!(!h.at("Nothing is different.").is_empty());
    h.run("fader.set Vox -6");
    assert_eq!(h.lines().len(), 2);
    let tall = |h: &Hand, n: &str| h.app.edit.height_of(&h.id(n));
    let plain = tall(&h, "Bass");
    assert!(tall(&h, "Vox") > plain, "one that changed stands out");
    h.run("undo");
    assert!(h.lines().is_empty());
    assert_eq!(tall(&h, "Vox"), plain);
    // With both sides fixed an edit changes nothing in the list.
    h.run("fader.set Vox -6");
    h.run("version.save after");
    h.run("compare before after");
    let was = h.lines();
    h.run("track.delete Bass");
    assert_eq!(h.lines(), was);
    h.rest();
}

#[test]
fn what_cant_be_compared_is_said_and_whats_open_stays() {
    let mut h = Hand::new();
    h.run("track.add audio More");
    h.run("compare before");
    let was = h.lines();
    for bad in [
        "compare",
        "compare nothing",
        "compare a b c",
        "compare alt:x",
        "compare \"\"",
    ] {
        assert!(h.say(bad).1, "{bad} should be refused");
    }
    assert_eq!(h.lines(), was);
    h.run("compare.close");
    h.run("compare.close");
    // The answer in the command bar is the summary.
    let said = h.say("compare before").0;
    assert!(
        said.starts_with("from \"before\" to \"") && said.contains("More"),
        "{said}"
    );
}

#[test]
fn versions_say_whats_new_in_them() {
    let mut h = Hand::new();
    h.run("track.add audio Choir");
    h.run("version.save choir");
    h.run("track.delete Bass");
    h.run("version.save \"no bass\"");
    let title = h.app.view.title.clone();
    h.tap(&title);
    (0..4).for_each(|_| h.rest());
    let size = vec2(1280.0, 800.0);
    let all = words_at(&mut h.app, &mut h.song, &h.ctx, size, vec![]);
    let has = |w: &str| all.iter().any(|t| t.0.contains(w));
    assert!(has("Choir") && has("Bass"), "{all:?}");
    assert_eq!(h.app.summaries.said.len(), 3);
    assert!(h.app.summaries.wanted.is_empty(), "each once");
}

#[test]
fn ten_thousand_changes_lay_out_only_whats_in_view() {
    let mut h = Hand::new();
    h.run("compare before");
    let line = |k: i64| Line {
        text: format!("line {k}"),
        at: Some(k),
    };
    let c = h.app.comparing.as_mut().unwrap();
    c.rows = (0..10_000)
        .map(|k| Row::Change(Owner::Song, line(k)))
        .collect();
    h.rest();
    let size = vec2(1280.0, 800.0);
    let all = words_at(&mut h.app, &mut h.song, &h.ctx, size, vec![]);
    let n = all.iter().filter(|t| t.0.starts_with("line ")).count();
    assert!((5..60).contains(&n), "{n} laid out");
}

#[test]
fn on_a_phone_it_covers_the_song_until_a_line_is_tapped() {
    let mut h = Hand::new();
    h.run("clip.add Keys d.wav 2s 3s");
    let size = vec2(420.0, 800.0);
    let ctx = h.ctx.clone();
    let words = |h: &mut Hand, e| words_at(&mut h.app, &mut h.song, &ctx, size, e);
    (0..3).for_each(|_| drop(words(&mut h, vec![])));
    h.app.run(&mut h.song, "compare before", 0);
    (0..3).for_each(|_| drop(words(&mut h, vec![])));
    let line = h.lines()[1].clone();
    let all = words(&mut h, vec![]);
    let start: String = line.chars().take(8).collect();
    let at = all
        .iter()
        .find(|t| t.0.starts_with(&start))
        .expect("its line")
        .1;
    assert!(at.left() >= 0.0 && at.right() <= size.x, "{at:?}");
    let at = at.center();
    use super::super::tests::press;
    for e in [
        egui::Event::PointerMoved(at),
        press(at, true),
        press(at, false),
    ] {
        words(&mut h, vec![e]);
    }
    assert_eq!(h.app.pane_over, None, "back to the song, at its place");
    assert_eq!(h.app.edit.selected_track, Some(h.id("Keys")));
}
