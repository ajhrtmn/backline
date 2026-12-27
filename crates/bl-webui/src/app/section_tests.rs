//! The section row (M6 piece 10), driven with a pointer: everything by a
//! plain tap or drag, and by right-click.

use super::tests::{click, drag, drawn_at, edit_window, frame, key, press};
use super::*;
use bl_web::Session;

struct Hand {
    song: Session,
    app: App,
    ctx: egui::Context,
}

fn with(lines: &[&str]) -> Hand {
    let (song, app, ctx) = edit_window(44.0);
    let mut h = Hand { song, app, ctx };
    for l in lines {
        h.run(l);
    }
    h.rest();
    h
}

const THREE: &[&str] = &[
    "section.add Intro 1 5",
    "section.add Verse 5 9",
    "section.add Chorus 9 13",
];

impl Hand {
    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, 0);
        assert!(self.app.answer.as_ref().is_some_and(|a| !a.1), "{line}");
    }

    fn rest(&mut self) {
        for _ in 0..2 {
            frame(&mut self.app, &mut self.song, &self.ctx, vec![]);
        }
    }

    /// The middle of the section row where a bar starts.
    fn at(&self, bar: f64) -> egui::Pos2 {
        let map = &self.app.view.tempo;
        let q = map.bar_quarter(1) + (bar - 1.0) * 4.0;
        let e = &self.app.edit;
        let x = e.lanes.left() + e.timeline.x_of(map.frame(q)) as f32;
        egui::pos2(x, e.lanes.top() + crate::section_row::HEIGHT / 2.0)
    }

    fn click(&mut self, at: egui::Pos2) {
        click(&mut self.app, &mut self.song, &self.ctx, at);
        self.rest();
    }

    fn choose(&mut self, says: &str) {
        let at = self.find(says).unwrap_or_else(|| panic!("no {says}"));
        self.click(at.center());
    }

    fn find(&mut self, says: &str) -> Option<egui::Rect> {
        drawn_at(&mut self.app, &mut self.song, &self.ctx, says)
    }

    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        drag(&mut self.app, &mut self.song, &self.ctx, from, to);
        self.rest();
    }

    /// "Intro 1-4, Verse 5-8"
    fn now(&self) -> String {
        let map = &self.app.view.tempo;
        let bar = |t| bl_edit::sections::bar_of(map, t);
        let one = |s: &bl_model::Section| format!("{} {}-{}", s.name, bar(s.from), bar(s.to - 1));
        let all: Vec<_> = self.app.view.sections.iter().map(one).collect();
        all.join(", ")
    }
}

#[test]
fn a_song_without_sections_looks_as_it_did_and_the_row_can_be_hidden() {
    let mut h = with(&[]);
    assert_eq!(h.app.edit.ruler, crate::edit::RULER);
    let top = h.app.edit.rows[0].1.top();
    h.run("section.add Verse 1 5");
    h.rest();
    assert_eq!(h.app.edit.rows[0].1.top() - top, crate::section_row::HEIGHT);
    assert!(h.find("Verse").is_some());
    h.run("section.row off");
    h.rest();
    assert_eq!(h.app.edit.ruler, crate::edit::RULER);
    let mut other = App::new(&h.song);
    other.apply_prefs(&h.app.prefs());
    assert!(!other.edit.section_row.shown);
}

#[test]
fn dragging_a_section_moves_it_with_whats_in_it_in_one_undo_step() {
    let mut h = with(THREE);
    let clips = |h: &Hand| -> Vec<(i64, i64)> {
        let all = h.app.view.nodes.iter().flat_map(|n| &n.clips);
        all.map(|c| (c.start, c.length)).collect()
    };
    let was = clips(&h);
    h.drag(h.at(10.5), h.at(5.5));
    assert_eq!(h.now(), "Intro 1-4, Chorus 5-8, Verse 9-12");
    assert_ne!(clips(&h), was);
    h.drag(h.at(6.0), h.at(12.0));
    assert_eq!(h.now(), "Intro 1-4, Verse 5-8, Chorus 9-12");
    assert_eq!(clips(&h), was, "back as it was");
    h.run("undo");
    h.run("undo");
    assert_eq!(clips(&h), was);
    // Let go over itself, it stays.
    h.drag(h.at(10.0), h.at(11.0));
    assert_eq!(h.now(), "Intro 1-4, Verse 5-8, Chorus 9-12");
}

#[test]
fn dragging_an_end_marks_more_or_less_and_stops_at_the_next_section() {
    let mut h = with(&THREE[..2]);
    let before = h.app.view.nodes.clone();
    let end = h.at(9.0) - vec2(3.0, 0.0);
    h.drag(end, h.at(11.1));
    assert_eq!(h.now(), "Intro 1-4, Verse 5-10");
    let start = h.at(5.0) + vec2(3.0, 0.0);
    h.drag(start, h.at(2.0));
    assert_eq!(h.now(), "Intro 1-4, Verse 5-10");
    h.drag(start, h.at(7.0));
    assert_eq!(h.now(), "Intro 1-4, Verse 7-10");
    let same = before.iter().zip(&h.app.view.nodes);
    assert!(same
        .into_iter()
        .all(|(a, b)| a.clips.len() == b.clips.len()));
}

#[test]
fn a_tap_opens_everything_there_is_to_do_with_a_section() {
    let mut h = with(THREE);
    h.click(h.at(6.0));
    h.choose("Move before \"Intro\"");
    assert_eq!(h.now(), "Verse 1-4, Intro 5-8, Chorus 9-12");
    h.click(h.at(2.0));
    h.choose("Move after \"Intro\"");
    assert_eq!(h.now(), "Intro 1-4, Verse 5-8, Chorus 9-12");
    h.click(h.at(6.0));
    h.choose("Duplicate");
    assert_eq!(h.now(), "Intro 1-4, Verse 5-8, Verse 9-12, Chorus 13-16");
    h.click(h.at(10.0));
    h.choose("Delete it with everything in it");
    assert_eq!(h.now(), "Intro 1-4, Verse 5-8, Chorus 9-12");
    h.click(h.at(6.0));
    h.choose("Remove the mark, keep what plays");
    assert_eq!(h.now(), "Intro 1-4, Chorus 9-12");
    // Beside them: a new one, as long as there's room.
    h.click(h.at(6.5));
    h.choose("New section, bars 6 to 8");
    assert_eq!(h.now(), "Intro 1-4, Section 1 6-8, Chorus 9-12");
    h.click(h.at(10.0));
    h.choose("Put 8 empty bars before it");
    assert_eq!(
        h.now(),
        "Intro 1-4, Section 1 6-8, Section 2 9-16, Chorus 17-20"
    );
}

#[test]
fn a_name_typed_in_the_menu_is_kept_and_escape_forgets_it() {
    let mut h = with(THREE);
    let name = |h: &mut Hand, keys: Vec<egui::Event>| {
        h.click(h.at(6.0));
        // The field with its name: the one below the row.
        let at = h.at(6.0);
        let field = egui::pos2(at.x.max(h.at(5.0).x + 30.0), at.y + 28.0);
        h.click(field);
        frame(&mut h.app, &mut h.song, &h.ctx, keys);
        h.rest();
    };
    name(
        &mut h,
        vec![key(egui::Key::End), egui::Event::Text(" 1 \"a\"".into())],
    );
    // Anywhere else.
    h.click(egui::pos2(900.0, 700.0));
    assert_eq!(h.now(), "Intro 1-4, Verse 1 \"a\" 5-8, Chorus 9-12");
    name(
        &mut h,
        vec![key(egui::Key::End), egui::Event::Text("zz".into())],
    );
    frame(
        &mut h.app,
        &mut h.song,
        &h.ctx,
        vec![key(egui::Key::Escape)],
    );
    h.rest();
    assert_eq!(h.now(), "Intro 1-4, Verse 1 \"a\" 5-8, Chorus 9-12");
}

#[test]
fn a_section_that_goes_while_its_dragged_lets_go() {
    let mut h = with(THREE);
    let (from, to) = (h.at(10.5), h.at(3.0));
    frame(
        &mut h.app,
        &mut h.song,
        &h.ctx,
        vec![egui::Event::PointerMoved(from)],
    );
    frame(&mut h.app, &mut h.song, &h.ctx, vec![press(from, true)]);
    frame(
        &mut h.app,
        &mut h.song,
        &h.ctx,
        vec![egui::Event::PointerMoved(to)],
    );
    assert!(h.app.edit.busy());
    h.run("section.remove Chorus");
    h.rest();
    assert!(!h.app.edit.busy());
    frame(&mut h.app, &mut h.song, &h.ctx, vec![press(to, false)]);
    h.rest();
    assert_eq!(h.now(), "Intro 1-4, Verse 5-8");
}

#[test]
fn new_section_marks_from_the_cursor_from_the_menus_or_the_bar() {
    let mut h = with(&[]);
    h.app.choose(menus::Do::Section);
    h.rest();
    assert_eq!(h.now(), "Section 1 1-8");
    h.app.choose(menus::Do::Section);
    h.rest();
    assert_eq!(h.now(), "Section 1 1-8, Section 2 9-16");
    assert!(h.find("+ Section").is_none(), "the row has the rest");
    // And by a plain tap where there are no menus.
    let mut h = with(&[]);
    if h.find("+ Section").is_none() {
        h.choose("More ▾");
    }
    h.choose("+ Section");
    assert_eq!(h.now(), "Section 1 1-8");
}

#[test]
fn a_thousand_sections_draw_in_bounds_at_any_zoom() {
    let mut h = with(&["section.add A 1 2"]);
    let all: Vec<_> = (0..1_000)
        .map(|i| bl_model::Section {
            id: bl_model::SectionId(format!("s{i}")),
            from: i * 1_000,
            to: i * 1_000 + 999,
            name: "\u{202e}\u{1f3b8}".repeat(40),
            colour: (i % 9) as u8,
            source: None,
        })
        .collect();
    std::sync::Arc::make_mut(&mut h.app.view).sections = all.into();
    for zoom in [1e-3, 1.0, 500.0, 1e6, 1e12] {
        h.app.edit.timeline.samples_per_px = zoom;
        for start in [0.0, 1e6, 1e12] {
            h.app.edit.timeline.origin = start;
            h.rest();
        }
    }
}
