//! The level in a track's header: a small fader with the meter in it.

use super::tests::{press, words_at};
use super::*;
use crate::meter::Reading;
use bl_web::Session;
use egui::{vec2, Event, Rect, Vec2};

const WIDE: Vec2 = vec2(1400.0, 900.0);

struct H {
    song: Session,
    app: App,
    ctx: egui::Context,
    size: Vec2,
}

fn open(size: Vec2, row: f32) -> H {
    let mut song = Session::empty().unwrap();
    for (kind, name) in [("audio", "It\"s"), ("stack", "Bus"), ("vca", "All")] {
        song.run(&format!("track.add {kind} {}", quote(name)), 0)
            .unwrap();
    }
    let mut app = App::new(&song);
    // Headers as they come, or lower than they'd be.
    if row != 56.0 {
        app.low_tracks(row);
        app.edit.heads.set_width(heads::WIDTH);
    }
    let ctx = egui::Context::default();
    let mut h = H {
        song,
        app,
        ctx,
        size,
    };
    (0..4).for_each(|_| h.frame(vec![]));
    h
}

impl H {
    fn frame(&mut self, e: Vec<Event>) {
        words_at(&mut self.app, &mut self.song, &self.ctx, self.size, e);
    }

    fn fader(&self, nth: usize) -> Rect {
        let id = &self.app.view.nodes[nth].id;
        let hit = self.app.head_faders.iter().find(|h| h.0 == *id);
        hit.unwrap_or_else(|| panic!("no fader in {id}'s header")).1
    }

    fn level(&self) -> f64 {
        self.song.view().nodes[0].fader_db
    }

    fn drag(&mut self, by: Vec2) {
        let from = self.fader(0).center();
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![press(from, true)]);
        for i in 1..=8 {
            self.frame(vec![Event::PointerMoved(from + by * (i as f32 / 8.0))]);
        }
    }

    fn drop(&mut self, by: Vec2) {
        let at = self.fader(0).center() + by;
        self.frame(vec![press(at, false)]);
        self.frame(vec![]);
    }
}

#[test]
fn dragging_it_across_is_live_and_one_undo_step() {
    let mut h = open(WIDE, 56.0);
    let id = h.app.view.nodes[0].id.clone();
    h.drag(vec2(-25.0, 0.0));
    let live = h.app.dragging.get(&id).expect("a hand is on it").1;
    assert!(live < -3.0, "{live} dB while held");
    assert_eq!(h.level(), 0.0, "it's a command once it's let go");
    h.drop(vec2(-25.0, 0.0));
    assert_eq!(h.level(), live);
    h.song.run("undo", 0).unwrap();
    assert_eq!(h.level(), 0.0);
}

/// Scrolling the tracks with a finger, or a tap, never moves a level.
#[test]
fn a_tap_or_a_scroll_over_it_changes_nothing() {
    let mut h = open(WIDE, 56.0);
    for by in [vec2(0.0, 0.0), vec2(0.0, -90.0), vec2(0.5, 60.0)] {
        h.drag(by);
        h.drop(by);
        assert!(h.level().abs() < 0.3, "{by:?} made it {} dB", h.level());
    }
    // Beside the cap too: it doesn't jump there.
    let at = h.fader(0).left_center() + vec2(6.0, 0.0);
    for e in [Event::PointerMoved(at), press(at, true), press(at, false)] {
        h.frame(vec![e]);
    }
    assert!(h.level().abs() < 0.3);
}

#[test]
fn it_is_big_enough_for_a_finger_and_stays_in_its_header() {
    for size in [WIDE, vec2(420.0, 800.0)] {
        let h = open(size, 56.0);
        for i in 0..h.app.view.nodes.len() {
            let r = h.fader(i);
            assert!(r.height() >= 24.0 && r.width() >= 70.0, "{size:?}: {r:?}");
            assert!(r.left() > 0.0 && r.right() < size.x, "{size:?}: {r:?}");
        }
        let (a, b) = (h.fader(0), h.fader(1));
        assert!(!a.intersects(b), "{a:?} runs into the next, {b:?}");
    }
}

#[test]
fn low_rows_have_only_the_meter() {
    let h = open(WIDE, 40.0);
    assert!(h.app.head_faders.is_empty());
}

/// Whatever a meter says, it's drawn, and inside its header.
#[test]
fn odd_readings_are_drawn_too() {
    for row in [56.0, 40.0, 18.0] {
        let mut h = open(WIDE, row);
        let id = h.app.view.nodes[0].id.clone();
        for db in [
            f64::NAN,
            f64::NEG_INFINITY,
            f64::INFINITY,
            -200.0,
            0.0,
            400.0,
        ] {
            let r = Reading {
                peak_db: db,
                peak_hold_db: db,
                rms_db: db,
                true_peak_db: db,
                true_peak_max_db: db,
                momentary_lufs: db,
                short_term_lufs: db,
                integrated_lufs: db,
                range_lu: db,
            };
            h.app.set_meter(&id, r);
            h.frame(vec![]);
        }
    }
}
