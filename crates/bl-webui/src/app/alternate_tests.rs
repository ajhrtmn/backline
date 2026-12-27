//! The menu on the song's name, driven with a pointer.

use super::super::tests::{all_drawn_at, click, frame, tap_narrow};
use super::*;
use bl_commands::compare::{self, Side};
use bl_commands::{run, Context};
use bl_project::ProjectBundle;

/// A song in a folder, as the desktop app has one.
pub(in crate::app) struct Folder(pub(in crate::app) ProjectBundle);

impl Song for Folder {
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        let done = run(&mut self.0, line, &Context { now_ms });
        done.map(|o| o.message).map_err(|e| e.to_string())
    }
    fn view(&self) -> bl_web::SongView {
        bl_web::SongView::of(self.0.project()).in_folder(&self.0)
    }
    fn now(&self) -> Option<bl_model::ProjectSnapshot> {
        Some(self.0.project().snapshot())
    }
    fn versions(&self) -> Vec<bl_model::Version> {
        self.0.project().versions()
    }
    fn compare_side(&self, what: &str) -> Result<(Side, String), String> {
        compare::side(&self.0, what).map_err(|e| e.to_string())
    }
    fn compare_read(&mut self, side: &Side) -> Result<bl_model::ProjectSnapshot, String> {
        compare::read(&mut self.0, side).map_err(|e| e.to_string())
    }
    fn history(&mut self) -> Vec<bl_commands::history::Row> {
        bl_commands::history::rows(&mut self.0)
    }
    fn past(&mut self, alternate: &str) -> Result<bl_project::history::Life, String> {
        bl_commands::history::past(&self.0, alternate).map_err(|e| e.to_string())
    }
    fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String> {
        bl_commands::to_print(self.0.project(), line).map_err(|e| e.to_string())
    }
}

struct Hand {
    song: Folder,
    app: App,
    ctx: egui::Context,
    _dir: tempfile::TempDir,
}

impl Hand {
    fn new(lines: &[&str]) -> Hand {
        let d = tempfile::tempdir().unwrap();
        let b = ProjectBundle::create(d.path().join("S.backline"), "Demo Song", Some(1)).unwrap();
        let song = Folder(b);
        let app = App::new(&song);
        let ctx = egui::Context::default();
        let mut h = Hand {
            song,
            app,
            ctx,
            _dir: d,
        };
        lines.iter().for_each(|l| h.run(l));
        h.rest();
        h
    }
    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, 0);
        assert!(self.app.answer.as_ref().is_some_and(|a| !a.1), "{line}");
    }
    fn rest(&mut self) {
        for _ in 0..3 {
            frame(&mut self.app, &mut self.song, &self.ctx, vec![]);
        }
    }
    fn sees(&mut self, says: &str) -> bool {
        !all_drawn_at(&mut self.app, &mut self.song, &self.ctx, says).is_empty()
    }
    fn tap(&mut self, says: &str) {
        let at = all_drawn_at(&mut self.app, &mut self.song, &self.ctx, says);
        let at = at.last().unwrap_or_else(|| panic!("no {says:?}")).center();
        click(&mut self.app, &mut self.song, &self.ctx, at);
        self.rest();
    }
    fn open(&self) -> &str {
        &self.song.0.open_alternate().name
    }
}

#[test]
fn a_song_with_no_alternates_shows_its_name_as_ever() {
    let mut h = Hand::new(&[]);
    assert!(h.sees("Demo Song"));
    h.tap("Demo Song");
    assert!(h.sees("New Alternate…") && h.sees("Main"));
    assert!(!h.sees("Remove This Alternate"));
    // Not in a folder yet: said, and Versions still work.
    let mut song = bl_web::Session::demo().unwrap();
    let mut app = App::new(&song);
    let title = app.view.title.clone();
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    let at = all_drawn_at(&mut app, &mut song, &ctx, &title)[0].center();
    click(&mut app, &mut song, &ctx, at);
    let why = "Save the song to a folder to give it Alternates.";
    assert!(!all_drawn_at(&mut app, &mut song, &ctx, why).is_empty());
}

#[test]
fn everything_is_there_by_a_plain_tap() {
    let mut h = Hand::new(&["track.add audio Vox"]);
    h.tap("Demo Song");
    h.tap("New Alternate…");
    assert_eq!(h.app.line, "alt.new ", "named in the command bar");
    h.run("alt.new \"Radio edit\"");
    h.rest();
    assert!(h.sees("Demo Song · Radio edit"));
    h.tap("Demo Song · Radio edit");
    h.tap("Main");
    assert_eq!(h.open(), "Main");
    h.tap("Demo Song · Main");
    h.tap("Sketch");
    assert_eq!(h.open(), "Sketch");
    h.tap("Demo Song · Sketch");
    assert!(h.sees("Sketch (sketch)"));
    h.tap("Drop This Sketch");
    assert_eq!(h.open(), "Main");
    h.run("sketch Riff");
    h.rest();
    h.tap("Demo Song · Riff");
    h.tap("Keep This Sketch");
    h.tap("Demo Song · Riff");
    assert!(!h.sees("Keep This Sketch"));
    h.tap("Rename \"Riff\"…");
    assert_eq!(h.app.line, "alt.rename Riff ");
    h.tap("Demo Song · Riff");
    h.tap("Remove This Alternate");
    assert_eq!((h.open(), h.song.0.alternates().len()), ("Main", 2));
}

#[test]
fn automatic_versions_are_marked_and_can_be_hidden() {
    let mut h = Hand::new(&["version.save rough", "version.restore rough"]);
    let auto = "Before restoring “rough”";
    h.tap("Demo Song");
    assert!(h.sees("rough") && h.sees(auto));
    h.tap("Show Automatic Ones");
    assert!(h.sees("rough") && !h.sees(auto), "the menu stays open");
    h.tap("rough");
    assert_eq!(h.song.0.project().versions().len(), 3, "restored");
    let mut h = Hand::new(&["version.save rough"]);
    h.tap("Demo Song");
    assert!(!h.sees("Show Automatic Ones"), "there are none");
}

#[test]
fn a_long_list_uses_the_windows_height_before_it_scrolls() {
    let names: Vec<String> = (0..7).map(|k| format!("version.save take{k}")).collect();
    let lines: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut h = Hand::new(&lines);
    h.run("alt.new B");
    h.run("alt.new C");
    h.rest();
    h.tap("Demo Song · C");
    let at = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, "take0");
    let last = at.last().expect("the oldest of them").bottom();
    assert!((400.0..800.0).contains(&last), "{last}");
}

#[test]
fn in_a_narrow_window_the_menu_opens_from_more() {
    let mut h = Hand::new(&["alt.new \"Radio edit\""]);
    let ctx = egui::Context::default();
    for says in ["More ▾", "Demo Song · Radio edit", "Main"] {
        tap_narrow(&mut h.app, &mut h.song, &ctx, says);
    }
    assert_eq!(h.open(), "Main");
}

#[test]
fn what_the_window_remembers_of_one_alternates_edits_goes() {
    let mut h = Hand::new(&["track.add audio Vox", "alt.new B"]);
    let id = h.app.view.nodes[0].id.clone();
    let moved = (id, bl_model::LaneTarget::Fader, Some(-3.0));
    h.app.edit.auto.moved.push(moved.clone());
    h.run("fader.set Vox -4");
    assert_eq!(h.app.edit.auto.moved.len(), 1);
    h.run("alt.switch Main");
    assert!(h.app.edit.auto.moved.is_empty());
}

#[test]
fn long_and_hostile_names_draw_and_stay_in_the_bar() {
    let mut h = Hand::new(&["track.add audio Vox"]);
    for name in [
        "W".repeat(80),
        "\u{202e}evil\u{200b}".into(),
        "🎸".repeat(80),
        "a \\\"b\\\" #1".into(),
    ] {
        h.run(&format!("alt.new \"{name}\""));
        h.rest();
        for width in [320.0, 700.0, 1280.0] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(width, 500.0),
                )),
                ..Default::default()
            };
            let (app, song) = (&mut h.app, &mut h.song);
            let mut out = h.ctx.run_ui(input, |ui| app.ui(ui, 0, song));
            out.textures_delta.clear();
        }
        // It can be gone back to by its menu, whatever is in its name.
        let now = h.open().to_owned();
        h.run("alt.switch Main");
        h.run(&format!("alt.switch {}", quote(&now)));
        assert_eq!(h.open(), now);
    }
}

#[test]
fn a_comparison_stays_with_the_alternate_it_was_begun_in() {
    let mut h = Hand::new(&[
        "track.add audio Vox",
        "alt.new Radio",
        "track.add audio Choir",
    ]);
    h.tap("Demo Song · Radio");
    h.tap("Compare");
    let ends = |h: &Hand| h.app.comparing_names().expect("comparing");
    assert_eq!(ends(&h), ["Main", "Radio"]);
    // The other one opened: still from Main to Radio, and Main is now the
    // one that can change.
    let new = |h: &Hand| h.app.compare_lines();
    assert_eq!(new(&h).len(), 2, "{:?}", new(&h));
    h.run("alt.switch Main");
    assert_eq!(
        (ends(&h), new(&h).len()),
        (["Main".into(), "Radio".into()], 2)
    );
    h.run("track.add audio Horns");
    assert_eq!(new(&h).len(), 4, "gone in Radio: {:?}", new(&h));
    h.run("alt.switch Radio");
    assert_eq!(
        (ends(&h), new(&h).len()),
        (["Main".into(), "Radio".into()], 4)
    );
    h.run("undo");
    assert_eq!(new(&h).len(), 2, "Choir is taken back: {:?}", new(&h));
    h.run("alt.switch Main");
    h.run("alt.remove Radio");
    h.rest();
    assert!(h.app.comparing_names().is_none(), "one side is gone");
}
