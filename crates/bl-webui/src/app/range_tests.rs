//! The cycle and punch range in the ruler, and what Record goes onto.

use super::tests::{drag, edit_window, frame, key};
use super::*;
use crate::transport::{Request, State};
use bl_web::Session;
use egui::{pos2, Key, Pos2};

/// Where a bar is in the ruler.
fn bar(app: &App, n: i64) -> Pos2 {
    let map = &app.view.tempo;
    let x = app
        .edit
        .timeline
        .x_of(map.sample(map.bar_quarter(n)) as f64) as f32;
    let lanes = app.edit.lanes;
    pos2(lanes.left() + x, lanes.top() + app.edit.ruler - 6.0)
}

fn bars(app: &App, a: i64, b: i64) -> Option<(i64, i64, bool)> {
    let map = &app.view.tempo;
    let at = |n| map.sample(map.bar_quarter(n));
    Some((at(a), at(b), true))
}

#[test]
fn dragging_along_the_ruler_sets_the_cycle_and_an_end_moves() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    let (a, b) = (bar(&app, 2), bar(&app, 4));
    drag(&mut app, &mut song, &ctx, a, b);
    assert_eq!(app.view.cycle, bars(&app, 2, 4));
    // Its end, and from right to left past the other one.
    let to = bar(&app, 5);
    drag(&mut app, &mut song, &ctx, b, to);
    assert_eq!(app.view.cycle, bars(&app, 2, 5));
    let first = bar(&app, 1);
    drag(&mut app, &mut song, &ctx, to, first);
    assert_eq!(app.view.cycle, bars(&app, 1, 2));
    // The punch range's end is taken before the cycle's under it.
    app.run(&mut song, "punch.set --from 1.1 --to 2.1", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let (from, to) = (bar(&app, 2), bar(&app, 3));
    drag(&mut app, &mut song, &ctx, from, to);
    assert_eq!(app.view.punch, bars(&app, 1, 3));
    assert_eq!(app.view.cycle, bars(&app, 1, 2));
}

#[test]
fn the_cycle_key_sets_one_where_there_is_none_then_switches_it() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    let cycle = |app: &App| app.view.cycle;
    let tap = |app: &mut App, song: &mut Session| frame(app, song, &ctx, vec![key(Key::C)]);
    app.edit.cursor = bars(&app, 3, 4).unwrap().0 + 5;
    tap(&mut app, &mut song);
    assert_eq!(cycle(&app), bars(&app, 3, 7));
    app.run(&mut song, "cycle", 0);
    assert!(!cycle(&app).unwrap().2, "off, and still there");
    app.run(&mut song, "cycle.clear", 0);
    // The time selection, when there's one.
    app.run(&mut song, "select.range 2.1 3.1", 0);
    app.run(&mut song, "cycle.set", 0);
    assert_eq!(cycle(&app), bars(&app, 2, 3));
    app.run(&mut song, "punch.set", 0);
    assert_eq!(app.view.punch, bars(&app, 2, 3));
}

#[test]
fn record_goes_onto_the_selected_stack_and_knows_what_was_selected_before() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    app.set_transport(Some(State::default()));
    for l in ["track.add stack Band", "track.add audio Amp --in Band"] {
        app.run(&mut song, l, 0);
    }
    let id = |app: &App, name: &str| {
        let n = app.view.nodes.iter().find(|n| n.name == name);
        n.unwrap_or_else(|| panic!("no {name}")).id.clone()
    };
    let (band, amp) = (id(&app, "Band"), id(&app, "Amp"));
    for sel in [&amp, &band] {
        app.edit.selected_track = Some(sel.clone());
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    let asked = |app: &mut App, song: &mut Session, line: &str| {
        app.run(song, line, 0);
        app.take_transport_requests()
    };
    let got = asked(&mut app, &mut song, "transport.record");
    let [Request::Record(aim)] = &*got else {
        panic!("{got:?}")
    };
    assert_eq!(aim.on.as_ref(), Some(&band));
    assert_eq!(aim.recent[..2], [band.clone(), amp.clone()]);
    // A track that's selected isn't a wish for only that one: armed ones record.
    app.edit.selected_track = Some(amp.clone());
    let got = asked(&mut app, &mut song, "transport.record");
    assert!(matches!(&got[..], [Request::Record(a)] if a.on.is_none()));
    let got = asked(&mut app, &mut song, "transport.record Amp");
    assert!(matches!(&got[..], [Request::Record(a)] if a.on.as_ref() == Some(&amp)));
    assert!(asked(&mut app, &mut song, "transport.record Nobody").is_empty());
    assert!(app.answer.clone().unwrap().1, "refused in words");
}

#[test]
fn ranges_that_make_no_sense_draw_and_drag_without_falling_over() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    let far = i64::MAX / 4;
    for r in [
        (0, 0, true),
        (5, -5, true),
        (0, far, true),
        (far - 1, far, false),
        (-9, 9, true),
    ] {
        let v = Arc::make_mut(&mut app.view);
        (v.cycle, v.punch) = (Some(r), Some(r));
        for ppx in [1e-3, 1.0, 1e9] {
            app.edit.timeline.samples_per_px = ppx;
            frame(&mut app, &mut song, &ctx, vec![]);
            let l = app.edit.lanes;
            let y = l.top() + app.edit.ruler - 4.0;
            let (a, b) = (pos2(l.left() + 40.0, y), pos2(l.left() + 90.0, y));
            drag(&mut app, &mut song, &ctx, a, b);
        }
    }
}
