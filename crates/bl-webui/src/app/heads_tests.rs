//! Headers that stack and spread, the caps to choose from, and copying an
//! insert by hand.

use super::super::tests::{press, words_at};
use super::*;
use crate::header::Part;
use bl_web::Session;
use egui::{pos2, Event, Modifiers, Vec2};

struct W {
    song: Session,
    app: App,
    ctx: egui::Context,
    size: Vec2,
}

impl W {
    fn new(size: Vec2, lines: &[&str]) -> W {
        let mut song = Session::empty().unwrap();
        for l in lines {
            song.run(l, 0).unwrap_or_else(|e| panic!("{l}: {e:?}"));
        }
        let app = App::new(&song);
        let ctx = egui::Context::default();
        let mut w = W {
            song,
            app,
            ctx,
            size,
        };
        w.still();
        w
    }

    fn frame(&mut self, e: Vec<Event>) -> Vec<(String, Rect)> {
        words_at(&mut self.app, &mut self.song, &self.ctx, self.size, e)
    }

    fn still(&mut self) {
        (0..4).for_each(|_| {
            self.frame(vec![]);
        });
    }

    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, 0);
        self.still();
    }

    fn row(&self, nth: usize) -> Rect {
        self.app.edit.rows[nth].1
    }
}

const BAND: &[&str] = &[
    "track.add audio Vox",
    "track.add instrument Keys",
    "track.add stack Drums",
    "track.add aux Verb",
    "insert.add Vox compressor",
    "insert.add Vox gate",
    "insert.add Vox utility",
    "insert.add Vox limiter",
    "send.set Vox Verb -9",
];
const WIDE: Vec2 = vec2(1_600.0, 1_200.0);

#[test]
fn a_narrower_header_makes_its_tracks_taller_and_a_wider_one_lower() {
    let mut w = W::new(WIDE, BAND);
    let mut last = 0.0;
    for width in [700.0, 480.0, 340.0, 200.0, 145.0] {
        w.run(&format!("header.width {width}"));
        let h = w.row(0).height();
        assert!(h >= last && h > 30.0, "{width} wide: {h} after {last}");
        last = h;
    }
    assert!(last > 150.0, "{last}");
    // One sized by hand stays as it is.
    let id = w.app.view.nodes[0].id.clone();
    w.app.edit.set_height(&id, 160.0);
    w.run("header.width 700");
    assert!(w.row(0).height() > 1.2 * w.row(1).height());
}

#[test]
fn everything_on_a_header_is_there_and_what_is_not_opens_from_more() {
    let mut w = W::new(WIDE, BAND);
    let all = w.frame(vec![]);
    let has = |all: &[(String, Rect)], x: &str| all.iter().any(|w| w.0.contains(x));
    assert!(has(&all, "Compressor") && has(&all, "Verb"), "{all:?}");
    assert!(has(&all, "+3 more"), "four inserts in two rows: {all:?}");
    w.run("header.fit off");
    w.app.edit.heights.clear();
    w.app.edit.row_height = 40.0;
    w.still();
    let all = w.frame(vec![]);
    assert!(has(&all, "Vox"), "the name always stays");
    assert!(all.iter().any(|w| w.0.starts_with('+')), "{all:?}");
}

#[test]
fn parts_and_sets_are_chosen_by_command_and_kept() {
    let mut w = W::new(WIDE, BAND);
    w.run("header.parts studio");
    assert_eq!(w.app.edit.heads.parts, crate::header::SETS[2].2);
    w.run("header.parts sends level");
    let own = [Part::Name, Part::Sends, Part::Level];
    assert_eq!(w.app.edit.heads.parts, own);
    w.run("header.parts kazoo");
    assert_eq!(w.app.edit.heads.parts, own, "refused");
    w.run("header.width 512");
    w.run("fader.cap grip --colour silver");
    let kept = w.app.prefs();
    let mut next = App::new(&w.song);
    next.apply_prefs(&kept);
    assert_eq!(next.prefs(), kept);
    assert_eq!(next.edit.heads.width, 512.0);
    assert_eq!(next.theme.look.cap.name(), "Grip");
    // Damaged ones are the usual.
    next.apply_prefs("header_width=NaN\nheader_parts=,,x\nfader_cap=\nfader_colour=9");
    assert_eq!(
        (next.edit.heads.width, &next.edit.heads.parts[..]),
        (512.0, &own[..])
    );
    assert_eq!(next.theme.look, Default::default());
}

#[test]
fn the_edge_is_dragged_and_a_double_click_takes_it_back() {
    let mut w = W::new(WIDE, BAND);
    let x = w.app.edit.heads.width + w.row(0).left();
    let at = pos2(x - 0.5, w.row(0).center().y);
    w.frame(vec![Event::PointerMoved(at)]);
    w.frame(vec![press(at, true)]);
    for i in 1..=5 {
        w.frame(vec![Event::PointerMoved(at + vec2(30.0 * i as f32, 0.0))]);
    }
    w.frame(vec![press(at + vec2(150.0, 0.0), false)]);
    let now = w.app.edit.heads.width;
    assert!((now - 490.0).abs() < 8.0, "{now}");
}

/// Any size of window, header and track, any parts: it's drawn, and every
/// fader in a header stays in it.
#[test]
fn no_size_or_choice_of_parts_makes_it_fall_over() {
    let mut w = W::new(WIDE, BAND);
    let sets = [
        "clean",
        "mix",
        "studio",
        "io pan",
        "sends inserts name",
        "level",
    ];
    for (k, set) in sets.iter().enumerate() {
        for (size, width) in [
            (WIDE, 900.0),
            (vec2(420.0, 800.0), 340.0),
            (vec2(700.0, 300.0), 120.0),
        ] {
            w.size = size;
            w.run(&format!("header.parts {set}"));
            w.run(&format!("header.width {width}"));
            for (cap, h) in Cap::ALL
                .iter()
                .zip([0.0, 32.0, 40.0, 56.0, 90.0, 200.0, 320.0])
            {
                w.run(&format!("fader.cap {}", cap.name()));
                w.run(if h == 0.0 {
                    "header.fit on"
                } else {
                    "header.fit off"
                });
                if h > 0.0 {
                    w.app.edit.row_height = h;
                }
                w.still();
                for (id, r) in &w.app.head_faders {
                    let row = w.app.edit.rows.iter().find(|x| x.0 == *id).unwrap().1;
                    assert!(
                        r.height() <= row.height() + 0.1 && r.left() > 0.0,
                        "{k} {h} {r:?} {row:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn option_drag_copies_an_insert_to_another_track_and_without_it_moves() {
    use super::super::around_tests::Hand;
    let mut h = Hand::new(&[
        "track.add audio Vox",
        "track.add instrument Keys",
        "track.move Keys --top",
        "track.move Vox --top",
        "insert.add Vox compressor",
        "insert.add Vox gate",
    ]);
    h.size = vec2(1_280.0, 2_600.0);
    h.app.edit.heads = Heads::default();
    h.app.edit.heads.set_parts(&[Part::Name, Part::Inserts]);
    h.app.edit.heads.set_width(200.0);
    h.app.edit.heads.fits = false;
    h.app.edit.row_height = 160.0;
    h.app.edit.folded.clear();
    h.rest();
    let slot = |h: &mut Hand, track: &str, word: &str| {
        let row = h.row(track);
        let words = h.words();
        let mine = |v: &&(String, Rect)| {
            v.0 == word && row.contains(v.1.center()) && v.1.left() < row.left() + 200.0
        };
        let found = words.iter().find(mine);
        found
            .unwrap_or_else(|| panic!("no {word} on {track}"))
            .1
            .center()
    };
    let kinds = |h: &Hand, track: &str| -> Vec<String> {
        let nodes = &h.app.view.nodes;
        let n = nodes.iter().find(|n| n.name == track).unwrap();
        n.inserts.iter().map(|i| i.kind.clone()).collect()
    };
    let drag = |h: &mut Hand, from: egui::Pos2, to: egui::Pos2, keys: Modifiers| {
        h.to(from);
        h.button(from, true);
        for k in 1..=5 {
            let at = from + (to - from) * (k as f32 / 5.0);
            h.held(vec![Event::PointerMoved(at)], keys);
        }
        let up = Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: keys,
        };
        h.held(vec![up], keys);
        h.rest();
    };
    // To another track: a copy with the key, and nothing without it.
    let from = slot(&mut h, "Vox", "Compressor");
    let to = slot(&mut h, "Keys", "+ Insert");
    drag(&mut h, from, to, Modifiers::NONE);
    assert!(kinds(&h, "Keys").is_empty());
    drag(&mut h, from, to, Modifiers::ALT);
    assert_eq!(kinds(&h, "Keys"), ["compressor"]);
    assert_eq!(kinds(&h, "Vox"), ["compressor", "gate"]);
    // On its own track: moved without the key, another one with it.
    let (from, to) = (
        slot(&mut h, "Vox", "Compressor"),
        slot(&mut h, "Vox", "Gate"),
    );
    drag(&mut h, from, to, Modifiers::NONE);
    assert_eq!(kinds(&h, "Vox"), ["gate", "compressor"]);
    let (from, to) = (
        slot(&mut h, "Vox", "Compressor"),
        slot(&mut h, "Vox", "Gate"),
    );
    drag(&mut h, from, to, Modifiers::ALT);
    assert_eq!(kinds(&h, "Vox"), ["compressor", "gate", "compressor"]);
}

mod arranging {
    use super::super::super::around_tests::Hand;
    use super::*;

    fn hand() -> Hand {
        let mut h = Hand::new(&["track.add audio Vox", "track.move Vox --top"]);
        h.size = vec2(1_400.0, 1_800.0);
        h.app.edit.heads = Heads::default();
        h.app.edit.selected_track = Some(h.id("Vox"));
        run(&mut h, "header.arrange on");
        h
    }

    fn run(h: &mut Hand, line: &str) {
        h.app.run(&mut h.song, line, 0);
        h.rest();
    }

    fn place(h: &Hand, part: Part) -> Rect {
        let all = &h.app.arranging.places;
        all.iter()
            .find(|p| p.0 == part)
            .unwrap_or_else(|| panic!("no {part:?} in {all:?}"))
            .1
    }

    fn word(h: &mut Hand, s: &str) -> egui::Pos2 {
        let all = h.words();
        all.iter()
            .rev()
            .find(|w| w.0 == s)
            .unwrap_or_else(|| panic!("no {s}: {all:?}"))
            .1
            .center()
    }

    fn parts(h: &Hand) -> Vec<Part> {
        h.app.edit.heads.parts.clone()
    }

    #[test]
    fn a_part_is_dragged_to_its_place_and_all_tracks_follow_while_it_is_held() {
        let mut h = hand();
        let was = parts(&h);
        assert_eq!(
            h.app.arranging.places.len(),
            was.len(),
            "all of them can be grabbed"
        );
        let (from, to) = (place(&h, Part::Sends).center(), place(&h, Part::Name));
        let to = to.center_top() + vec2(0.0, 1.0);
        h.pull(from, to);
        h.to(to);
        assert_eq!(parts(&h)[0], Part::Sends, "it shows before it's let go");
        h.button(to, false);
        h.rest();
        assert_eq!(parts(&h)[..2], [Part::Sends, Part::Name]);
        assert_eq!(parts(&h).len(), was.len());
        assert!(h.app.prefs().contains("header_parts=sends,name"));
        let undo = word(&mut h, "Undo");
        h.click(undo);
        h.rest();
        assert_eq!(parts(&h), was);
    }

    #[test]
    fn dragged_off_it_is_gone_and_a_tap_in_the_tray_brings_it_back() {
        let mut h = hand();
        let was = parts(&h);
        let off = pos2(1_300.0, 1_500.0);
        for part in [Part::Pan, Part::Name] {
            let from = place(&h, part).center();
            h.pull(from, off);
            h.to(off);
            h.button(off, false);
            h.rest();
        }
        let left: Vec<Part> = was.iter().copied().filter(|p| *p != Part::Pan).collect();
        assert_eq!(parts(&h), left, "a track keeps its name");
        let back = word(&mut h, "+ Pan");
        h.click(back);
        h.rest();
        assert_eq!(parts(&h).last(), Some(&Part::Pan));
    }

    #[test]
    fn sets_and_caps_are_a_tap_and_done_ends_it() {
        let mut h = hand();
        let at = word(&mut h, "Clean");
        h.click(at);
        h.rest();
        assert_eq!(parts(&h), crate::header::SETS[0].2);
        for s in ["Look", "Round"] {
            let at = word(&mut h, s);
            h.click(at);
            h.rest();
        }
        assert_eq!(h.app.theme.look.cap, Cap::Round);
        for _ in 0..2 {
            let undo = word(&mut h, "Undo");
            h.click(undo);
            h.rest();
        }
        assert_eq!(parts(&h), crate::header::SETS[1].2);
        assert_eq!(h.app.theme.look.cap, Cap::Pointer);
        let done = word(&mut h, "Done");
        h.click(done);
        h.rest();
        assert!(!h.app.arranging.on);
        // The controls are controls again.
        assert!(h.app.arranging.places.is_empty());
    }

    #[test]
    fn escape_puts_back_what_is_held_and_no_window_is_too_small() {
        let mut h = hand();
        let was = parts(&h);
        let from = place(&h, Part::Level).center();
        h.pull(from, pos2(1_300.0, 1_500.0));
        h.key(egui::Key::Escape, Modifiers::NONE);
        assert_eq!(parts(&h), was);
        assert!(h.app.arranging.on);
        h.button(pos2(1_300.0, 1_500.0), false);
        h.rest();
        assert_eq!(parts(&h), was);
        for size in [vec2(360.0, 640.0), vec2(700.0, 240.0), vec2(90.0, 90.0)] {
            h.size = size;
            h.rest();
        }
        h.key(egui::Key::Escape, Modifiers::NONE);
        assert!(!h.app.arranging.on);
    }
}
