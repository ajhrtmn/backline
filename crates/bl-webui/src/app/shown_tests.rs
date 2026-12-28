//! Show Actions on Screen: what's done is written in the corner for whoever
//! watches, and is gone again by itself.

use super::tests::press;
use super::*;
use bl_commands::quote;
use bl_edit::Action;
use bl_web::Session;
use std::time::Duration;

struct Watched {
    song: Session,
    app: App,
    ctx: egui::Context,
    now: f64,
    size: egui::Vec2,
    /// When the last frame wants the next one.
    again: Duration,
}

impl Watched {
    fn new() -> Self {
        let song = Session::demo().unwrap();
        let app = App::new(&song);
        let mut w = Watched {
            song,
            app,
            ctx: egui::Context::default(),
            now: 10.0,
            size: vec2(1280.0, 800.0),
            again: Duration::MAX,
        };
        w.run("actions.show on");
        w.later(20.0);
        w
    }

    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, 0);
    }

    /// A frame at this moment: the words of the strip in the corner.
    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.now),
            events,
            ..Default::default()
        };
        let mut out = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, 0, &mut self.song));
        out.textures_delta.clear();
        self.again = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        self.app.shown.drawn.clone()
    }

    fn later(&mut self, seconds: f64) {
        self.frame(vec![]); // what's done is on screen at once
        self.now += seconds;
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }

    fn says(&mut self) -> Vec<String> {
        self.frame(vec![]).into_iter().map(|w| w.0).collect()
    }

    fn press(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }
}

#[test]
fn what_was_done_is_shown_for_a_while_and_then_the_window_rests() {
    let mut w = Watched::new();
    assert!(w.says().is_empty());
    w.run("track.add audio \"Tin Whistle\"");
    assert_eq!(w.says(), ["track.add audio \"Tin Whistle\""]);
    w.later(5.0);
    assert_eq!(w.says().len(), 1);
    // Nothing moves until it begins to fade.
    assert!(w.again > Duration::from_millis(500), "{:?}", w.again);
    w.later(1.7);
    assert_eq!(w.says().len(), 1, "fading");
    assert!(w.again < Duration::from_millis(100), "{:?}", w.again);
    w.later(2.0);
    assert!(w.says().is_empty());
    assert!(w.again > Duration::from_secs(3600), "{:?}", w.again);
}

#[test]
fn it_is_off_until_asked_for_and_stays_as_it_was_left() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    app.run(&mut song, "track.add audio Quiet", 0);
    assert!(!app.shown.on && app.shown.is_empty());
    assert!(app.prefs().contains("actions=false"));
    app.run(&mut song, "actions.show", 0);
    assert!(app.shown.on);
    let mut other = App::new(&song);
    other.apply_prefs(&app.prefs());
    assert!(other.shown.on);
    other.apply_prefs("actions=perhaps\nactions\nactions=\n");
    assert!(other.shown.on, "nonsense changes nothing");
    // Off takes away what's there.
    app.run(&mut song, "track.add audio Loud", 0);
    app.run(&mut song, "actions.show off", 0);
    assert!(app.shown.is_empty());
}

#[test]
fn the_view_menu_switches_it() {
    let mut w = Watched::new();
    let at = |w: &Watched| {
        let items = w.app.menu_items(false);
        let i = items
            .iter()
            .position(|i| i.name == "Show Actions on Screen");
        let i = i.expect("it's in a menu");
        assert_eq!(items[i].menu, "View");
        (i, items[i].lit)
    };
    let (i, lit) = at(&w);
    assert!(lit);
    w.app.choose_item(i);
    w.frame(vec![]);
    assert!(!at(&w).1 && !w.app.shown.on);
}

#[test]
fn a_key_is_shown_beside_what_it_did() {
    use egui::os::OperatingSystem::{Mac, Windows};
    for (os, undo) in [(Mac, "Cmd+Z"), (Windows, "Ctrl+Z")] {
        let mut w = Watched::new();
        w.ctx.set_os(os);
        w.run("track.add audio Whistle");
        w.later(20.0);
        w.press(egui::Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(w.says(), ["undo", undo]);
        // One that only changes what you see has no command: it says what it does.
        w.later(20.0);
        let keys = &w.app.edit.keymap;
        let zoom = keys.label_for(Action::ZoomIn, os.is_mac()).unwrap();
        w.press(egui::Key::Plus, egui::Modifiers::COMMAND);
        assert_eq!(w.says(), [Action::ZoomIn.describe(), zoom]);
    }
}

#[test]
fn what_was_refused_is_not_shown() {
    let mut w = Watched::new();
    for bad in ["fader.set Nobody 0", "nonsense", "\"", "clip.move x#1 3.1"] {
        w.run(bad);
        assert!(w.app.answer().unwrap().1, "{bad}");
    }
    assert!(w.says().is_empty());
}

#[test]
fn clips_and_tracks_are_called_by_name() {
    let mut w = Watched::new();
    let node = w.app.view.nodes.iter().find(|n| !n.clips.is_empty());
    let (node, name, path) = node
        .map(|n| (n.id.clone(), n.name.clone(), n.path.clone()))
        .unwrap();
    let mut clips = w
        .app
        .view
        .nodes
        .iter()
        .find(|n| n.id == node)
        .unwrap()
        .clips
        .clone();
    clips.sort_by_key(|c| (c.start, c.id.clone()));
    w.run(&format!("clip.mute {}", clips[0].id));
    let said = w.says();
    assert_eq!(said, [format!("clip.mute {}", quote(&format!("{path}#1")))]);
    // What it says can be typed.
    w.run(&said[0]);
    assert!(!w.app.answer().unwrap().1, "{:?}", w.app.answer());
    w.later(20.0);
    w.run(&format!("track.rename {node} Other"));
    assert_eq!(w.says(), [format!("track.rename {} Other", quote(&path))]);
    // Gone afterwards, but called what it was.
    w.later(20.0);
    w.run(&format!("track.delete {node}"));
    let gone = path.replace(&name, "Other");
    assert_eq!(w.says(), [format!("track.delete {}", quote(&gone))]);
}

#[test]
fn the_same_again_is_counted_not_listed() {
    let mut w = Watched::new();
    for _ in 0..4 {
        w.run("tempo 97");
    }
    assert_eq!(w.says(), ["tempo 97", "× 4"]);
    for i in 0..9 {
        w.run(&format!("track.add audio T{i}"));
    }
    let said = w.says();
    assert_eq!(said.len(), 5, "{said:?}");
    assert_eq!(said[4], "track.add audio T8", "the newest is at the bottom");
}

#[test]
fn long_and_odd_lines_stay_in_any_window() {
    let mut w = Watched::new();
    let odd = [
        "x".repeat(3 << 20),
        "track.add audio \"\u{202e}مرحبا 🎸\u{0}\u{7}\"\nsecond line".into(),
        "é".repeat(500),
        String::new(),
        "\"".into(),
    ];
    for size in [vec2(1280.0, 800.0), vec2(360.0, 640.0), vec2(120.0, 90.0)] {
        w.size = size;
        for o in &odd {
            w.app.shown.add(o, o);
        }
        let inside = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        for (what, at) in w.frame(vec![]) {
            assert!(what.chars().count() <= 200 && !what.contains(char::is_control));
            assert!(inside.contains_rect(at), "{at:?} in {size:?}");
        }
    }
}

#[test]
fn a_click_goes_through_it() {
    let mut w = Watched::new();
    w.run("track.add audio Whistle");
    let at = w.frame(vec![])[0].1.center();
    w.frame(vec![egui::Event::PointerMoved(at)]);
    let over = w.ctx.layer_id_at(at);
    assert!(
        over.is_none_or(|l| l.order == egui::Order::Background),
        "{over:?} would take it"
    );
    w.frame(vec![press(at, true)]);
    w.frame(vec![press(at, false)]);
    assert_eq!(w.says().len(), 1);
}

#[test]
fn what_the_shell_does_is_shown_too() {
    let mut w = Watched::new();
    w.app.show_action("save", "Ctrl+S");
    assert_eq!(w.says(), ["save", "Ctrl+S"]);
    w.run("actions.show off");
    w.app.show_action("save", "Ctrl+S");
    assert!(w.says().is_empty());
}

/// Its windows run commands by id, as this one's gestures do.
#[test]
fn what_the_shell_runs_is_called_by_name_too() {
    let mut w = Watched::new();
    w.run("version.save \"Rough mix\"");
    w.later(20.0);
    let n = w.app.view.nodes[0].clone();
    let version = w.app.view.versions[0].id.clone();
    w.app.show_action(&format!("fader.set {} -20", n.id), "");
    w.app
        .show_action(&format!("version.restore \"{version}\""), "");
    let fader = format!("fader.set {} -20", quote(&n.path));
    assert_eq!(w.says(), [fader.as_str(), "version.restore \"Rough mix\""]);
}
