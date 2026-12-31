//! The scrolling inspector, the wheel over knobs, and the bars for the
//! processor and memory.

use super::around_tests::Hand;
use super::*;
use egui::{pos2, vec2, Event, Key, Modifiers, Pos2};

/// The first track with ten inserts and a send, in a window this high.
fn window(height: f32, inserts: usize) -> Hand {
    let mut lines = vec!["track.add aux Room".to_owned()];
    lines.push("send.add \"Kick In\" Room".into());
    lines.extend((0..inserts).map(|_| "insert.add \"Kick In\" compressor".to_owned()));
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut h = Hand::new(&lines);
    h.size = vec2(1280.0, height);
    h.app.edit.selected_track = Some(h.id("Kick In"));
    h.app.panes.left = true;
    h.app.left = Left::Inspector;
    for _ in 0..3 {
        h.step(vec![]);
    }
    h
}

fn fader(h: &Hand) -> Rect {
    let id = h.id("Kick In");
    let all = &h.app.fader_hits;
    all.iter().find(|f| f.0 == id).expect("there's a fader").1
}

fn turn(h: &mut Hand, y: f32) {
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, y),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    };
    h.step(vec![wheel]);
}

fn rest(h: &mut Hand) {
    h.rest();
}

#[test]
fn a_long_pane_scrolls_to_the_fader_and_back() {
    let mut h = window(520.0, 10);
    let start = fader(&h);
    assert!(start.top() > 520.0, "it's out of reach: {start:?}");
    h.to(pos2(20.0, 300.0));
    let mut seen = vec![start.height()];
    for _ in 0..60 {
        turn(&mut h, -40.0);
        seen.push(fader(&h).height());
    }
    rest(&mut h);
    let end = fader(&h);
    assert!(end.top() > 60.0 && end.bottom() < 520.0, "{end:?}");
    assert!(seen.iter().all(|s| *s == start.height()), "{seen:?}");
    // It can be used from there.
    let before = h.app.view.nodes[1].fader_db;
    let cap = end.center();
    h.drag(cap, cap + vec2(0.0, 30.0));
    assert_ne!(h.app.view.nodes[1].fader_db, before);
    // The tabs are where they were, and all the way back is all the way.
    h.to(pos2(20.0, 300.0));
    for _ in 0..80 {
        turn(&mut h, 40.0);
    }
    rest(&mut h);
    assert_eq!(fader(&h), start);
}

#[test]
fn a_pane_that_fits_does_not_move() {
    let mut h = window(1400.0, 1);
    let start = fader(&h);
    assert!(start.bottom() < 1400.0);
    for y in [-400.0, 400.0] {
        h.to(pos2(20.0, 300.0));
        for _ in 0..10 {
            turn(&mut h, y);
        }
        rest(&mut h);
        assert_eq!(fader(&h), start);
    }
}

#[test]
fn scrolling_past_the_knobs_turns_none_of_them() {
    let mut h = window(520.0, 10);
    let (log, start) = (h.song.log_text(), fader(&h));
    // Down each column a knob can be in, slowly and fast, with a hand that
    // isn't quite still.
    for x in (20..LEFT as i32 - 10).step_by(22) {
        for by in [24.0, 60.0, 400.0] {
            for way in [-1.0, 1.0] {
                h.to(pos2(4.0, 8.0));
                h.to(pos2(x as f32, 250.0));
                // The pointer came to rest on whatever is here: the first
                // turn is a knob's if it's on one. Start from a bare place.
                rest(&mut h);
                h.app.edit.selected_track = Some(h.id("Kick In"));
                let mut left = 1_600.0;
                while left > 0.0 {
                    turn(&mut h, way * by);
                    let shake = if (left / by) as i32 % 2 == 0 {
                        0.4
                    } else {
                        0.0
                    };
                    h.to(pos2(x as f32 + shake, 250.0));
                    left -= by;
                }
                rest(&mut h);
            }
        }
    }
    assert_eq!(h.song.log_text(), log);
    assert_eq!(fader(&h), start);
}

/// Where the pan knob is: under its word.
fn pan(h: &mut Hand) -> Pos2 {
    let f = fader(h);
    let all = h.words();
    let word = all
        .iter()
        .find(|w| w.0 == "PAN" && w.1.left() < f.right() + 200.0);
    let word = word.unwrap_or_else(|| panic!("no pan: {all:?}")).1;
    word.left_bottom() + vec2(22.0, 24.0)
}

#[test]
fn a_knob_the_pointer_was_moved_onto_takes_the_wheel_and_the_pane_stays() {
    let mut h = window(520.0, 10);
    h.to(pos2(20.0, 300.0));
    for _ in 0..60 {
        turn(&mut h, -60.0);
    }
    rest(&mut h);
    let at = fader(&h);
    let knob = pan(&mut h);
    let was = h.app.view.nodes[1].pan;
    // Come upon while the wheel still turns: it's the pane's.
    turn(&mut h, -40.0);
    h.to(knob);
    turn(&mut h, -40.0);
    h.to(knob + vec2(0.5, 0.0));
    turn(&mut h, -40.0);
    assert_eq!(h.app.view.nodes[1].pan, was);
    rest(&mut h);
    h.to(knob);
    turn(&mut h, 40.0);
    rest(&mut h);
    assert!(h.app.view.nodes[1].pan > was);
    assert_eq!(fader(&h), at);
    // Off it, the pane has the wheel again.
    h.to(knob - vec2(0.0, 200.0));
    h.to(pos2(20.0, 200.0));
    turn(&mut h, 200.0);
    rest(&mut h);
    assert!(fader(&h).top() > at.top());
}

#[test]
fn a_hand_lets_go_when_its_control_leaves_the_screen() {
    let down = |height: f32, inserts: usize| {
        let mut h = window(height, inserts);
        h.app.tab = View::Mixer;
        h.to(pos2(20.0, 300.0));
        for _ in 0..60 {
            turn(&mut h, -60.0);
        }
        rest(&mut h);
        // The inspector's fader is the first drawn.
        let f = fader(&h);
        h.pull(f.center(), f.center() + vec2(0.0, 12.0));
        assert_eq!((h.app.held.len(), h.app.dragging.len()), (1, 1));
        h
    };
    let free = |h: &Hand| h.app.held.is_empty() && h.app.dragging.is_empty();
    // The wheel doesn't scroll it away while it's held.
    let mut h = down(520.0, 10);
    let at = fader(&h);
    turn(&mut h, 300.0);
    rest(&mut h);
    assert_eq!(fader(&h), at);
    assert!(!free(&h));
    // Pushed out of sight by what comes above it.
    let mut h = down(420.0, 1);
    for aux in ["A", "B", "C", "D"] {
        // By somebody else: a track of your own would be selected.
        h.song.run(&format!("track.add aux {aux}"), 0).unwrap();
        let line = format!("send.add \"Kick In\" {aux}");
        h.app.run(&mut h.song, &line, 0);
    }
    for _ in 0..11 {
        let line = "insert.add \"Kick In\" compressor";
        h.app.run(&mut h.song, line, 0);
    }
    for _ in 0..4 {
        h.step(vec![]);
    }
    assert!(fader(&h).top() > 420.0, "{:?}", fader(&h));
    assert!(free(&h));
    // Another track selected; the pane closed; the track deleted.
    let mut h = down(520.0, 10);
    h.app.edit.selected_track = Some(h.id("Gtr L"));
    let log = h.song.log_text();
    h.step(vec![]);
    h.step(vec![]);
    assert!(free(&h));
    // The hand isn't on the fader that stands there now.
    h.to(pos2(60.0, 200.0));
    h.to(pos2(60.0, 280.0));
    assert!(free(&h));
    h.button(pos2(60.0, 280.0), false);
    assert_eq!(h.song.log_text(), log);
    let mut h = down(520.0, 10);
    h.app.panes.left = false;
    h.step(vec![]);
    h.step(vec![]);
    assert!(free(&h));
    let mut h = down(520.0, 10);
    h.app.run(&mut h.song, "track.delete \"Kick In\"", 0);
    h.step(vec![]);
    h.step(vec![]);
    assert!(free(&h));
}

#[test]
fn a_dropout_shows_at_every_width_until_it_is_clicked() {
    for width in [2400.0f32, 1000.0, 640.0, 420.0] {
        let mut h = Hand::new(&[]);
        h.size = vec2(width, 700.0);
        rest(&mut h);
        assert!(!h
            .words()
            .iter()
            .any(|w| w.0 == "!2" || w.0.contains("Dropout")));
        assert!(h.app.usage.set_load(0.4, 0.6, 2, true));
        rest(&mut h);
        let all = h.words();
        let mark = all
            .iter()
            .find(|w| w.0 == "!2" || w.0.contains("Dropout"))
            .unwrap_or_else(|| panic!("nothing at {width}: {all:?}"));
        assert!(mark.1.right() <= width, "at {width}: {mark:?}");
        h.click(mark.1.center());
        if mark.0.contains("Dropout") {
            rest(&mut h);
            let inside = h.words().into_iter().find(|w| w.0 == "!2");
            h.click(inside.expect("it's in More").1.center());
        }
        assert_eq!(h.app.usage.missed(), 0, "at {width}");
    }
}

#[test]
fn the_bars_can_be_hidden_and_stay_so() {
    let mut h = Hand::new(&[]);
    h.size = vec2(2400.0, 800.0);
    rest(&mut h);
    let there = |h: &mut Hand| h.words().iter().any(|w| w.0 == "CPU");
    assert!(there(&mut h));
    h.app.choose(menus::Do::Show("usage"));
    rest(&mut h);
    assert!(!there(&mut h));
    let mut next = App::new(&h.song);
    next.apply_prefs(&h.app.prefs());
    assert!(next.usage.hidden);
    h.key(Key::Escape, Modifiers::NONE);
    h.app.choose(menus::Do::Show("usage"));
    rest(&mut h);
    assert!(there(&mut h));
}
