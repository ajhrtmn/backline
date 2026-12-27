//! The tempo and meter row, and clips that keep their own time (M6-ux,
//! decisions 2 and 4), driven with a pointer.

use super::tests::{click, drag, drawn_at, edit_window, frame, key, words_at};
use super::*;
use bl_web::Session;

fn with(lines: &[&str]) -> (Session, App, egui::Context) {
    let (mut song, mut app, ctx) = edit_window(44.0);
    for l in lines {
        app.run(&mut song, l, 0);
        assert!(app.answer.as_ref().is_some_and(|a| !a.1), "{l}");
    }
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(&mut app, &mut song, &ctx, vec![]);
    (song, app, ctx)
}

fn x_of(app: &App, sample: i64) -> f32 {
    app.edit.lanes.left() + app.edit.timeline.x_of(sample as f64) as f32
}

/// A right-click there.
fn ask(app: &mut App, song: &mut Session, ctx: &egui::Context, pos: egui::Pos2) {
    frame(app, song, ctx, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let e = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(app, song, ctx, vec![e]);
    }
    frame(app, song, ctx, vec![]);
}

#[test]
fn a_simple_song_looks_as_it_did_and_the_row_comes_with_the_first_change() {
    let (mut song, mut app, ctx) = with(&[]);
    assert_eq!(app.edit.ruler, crate::edit::RULER);
    let top = app.edit.rows[0].1.top();
    app.run(&mut song, "tempo.add 3.1 97.5", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(app.edit.ruler > crate::edit::RULER);
    let moved = app.edit.rows[0].1.top() - top;
    assert_eq!(moved, app.edit.ruler - crate::edit::RULER);
    assert!(drawn_at(&mut app, &mut song, &ctx, "97.5").is_some());
    // Hidden, and still hidden when the window opens again.
    app.run(&mut song, "tempo.row off", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert_eq!(app.edit.ruler, crate::edit::RULER);
    let mut other = App::new(&song);
    other.apply_prefs(&app.prefs());
    assert!(!other.edit.tempo_row.shown);
}

#[test]
fn dragging_a_change_moves_it_to_the_nearest_beat_and_the_first_one_stays() {
    let (mut song, mut app, ctx) = with(&["tempo.add 3.1 97.5"]);
    let map = app.view.tempo.clone();
    let y = app.edit.lanes.top() + 6.0;
    let at = |app: &App, bar| x_of(app, map.sample(map.bar_quarter(bar)));
    let (from, to) = (at(&app, 3), at(&app, 4));
    drag(
        &mut app,
        &mut song,
        &ctx,
        egui::pos2(from, y),
        egui::pos2(to + 2.0, y),
    );
    let moved = app.view.tempo.clone();
    assert_eq!(moved.tempos().len(), 2);
    assert_eq!(moved.tempos()[1].at, 4 * 960 * 3, "bar 4");
    // The start can't be picked up.
    let start = at(&app, 1);
    drag(
        &mut app,
        &mut song,
        &ctx,
        egui::pos2(start + 1.0, y),
        egui::pos2(to, y),
    );
    assert_eq!(app.view.tempo, moved);
}

#[test]
fn the_rulers_menu_changes_the_meter_and_the_tempo_from_a_place_on() {
    let (mut song, mut app, ctx) = with(&[]);
    let map = app.view.tempo.clone();
    let bar3 = x_of(&app, map.sample(map.bar_quarter(3)));
    let on_ruler = egui::pos2(bar3 + 2.0, app.edit.lanes.top() + 8.0);
    ask(&mut app, &mut song, &ctx, on_ruler);
    assert!(drawn_at(&mut app, &mut song, &ctx, "Tempo from 3.1").is_some());
    // One tempo: there's no row to hide.
    assert!(drawn_at(&mut app, &mut song, &ctx, "Hide the tempo and meter row").is_none());
    let more = drawn_at(&mut app, &mut song, &ctx, "Meter from bar 3").unwrap();
    click(&mut app, &mut song, &ctx, more.center());
    let six = drawn_at(&mut app, &mut song, &ctx, "6/8").expect("the meters");
    click(&mut app, &mut song, &ctx, six.center());
    let now = app.view.tempo.clone();
    assert_eq!(now.meter_of_bar(3).to_string(), "6/8");
    assert_eq!(
        now.meter_of_bar(2).to_string(),
        map.start_meter().to_string()
    );
}

#[test]
fn the_tempo_from_a_place_on_can_be_clicked_and_typed() {
    let (mut song, mut app, ctx) = with(&["song.tempo 140"]);
    let map = app.view.tempo.clone();
    let bar3 = x_of(&app, map.sample(map.bar_quarter(3)));
    let on_ruler = egui::pos2(bar3 + 2.0, app.edit.lanes.top() + 8.0);
    ask(&mut app, &mut song, &ctx, on_ruler);
    let size = egui::vec2(1280.0, 800.0);
    let all = words_at(&mut app, &mut song, &ctx, size, vec![]);
    let label = all.iter().position(|w| w.0 == "Tempo from 3.1");
    let at = all[label.expect("the menu") + 1].clone();
    assert!(at.0.starts_with("140"), "{at:?}");
    let at = at.1.center();
    click(&mut app, &mut song, &ctx, at);
    for _ in 0..3 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    for e in [egui::Event::Text("150".into()), key(egui::Key::Enter)] {
        frame(&mut app, &mut song, &ctx, vec![e]);
    }
    for _ in 0..3 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    let bpms: Vec<f64> = app.view.tempo.tempos().iter().map(|c| c.bpm).collect();
    assert_eq!(bpms, [140.0, 150.0]);
}

#[test]
fn a_clip_with_its_own_time_says_so_in_words() {
    let (mut song, mut app, ctx) = with(&[]);
    assert!(drawn_at(&mut app, &mut song, &ctx, "own time").is_none());
    let hit = app
        .edit
        .hits
        .iter()
        .max_by(|a, b| a.rect.width().total_cmp(&b.rect.width()))
        .unwrap()
        .clip
        .id
        .clone();
    app.run(&mut song, &format!("clip.follow {hit} off"), 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(drawn_at(&mut app, &mut song, &ctx, "own time").is_some());
}

#[test]
fn thousands_of_changes_and_ramps_draw_in_bounds_at_any_zoom() {
    let (mut song, mut app, ctx) = with(&["tempo.add 2.1 20 --ramp", "tempo.add 3.1 999"]);
    let tempos: Vec<_> = (0..10_000)
        .map(|i| bl_model::TempoChange {
            id: bl_model::TempoId(format!("t{i}")),
            at: i * 240,
            bpm: if i % 2 == 0 { 20.0 } else { 999.0 },
            ramp: i % 3 == 0,
        })
        .collect();
    let map = bl_model::TempoMap::new(48_000, tempos, vec![]);
    std::sync::Arc::make_mut(&mut app.view).tempo = map.into();
    for zoom in [1e-3, 1.0, 500.0, 1e6, 1e12] {
        app.edit.timeline.samples_per_px = zoom;
        for start in [0.0, 1e6, 1e12] {
            app.edit.timeline.origin = start;
            frame(&mut app, &mut song, &ctx, vec![]);
        }
    }
}
