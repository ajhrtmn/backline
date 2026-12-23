//! Take lanes: opening them, choosing a stretch, using it, listening.

use super::tests::{drag, drawn_at, frame, key, press};
use super::*;
use bl_model::{Clip, NewTake, NodeKind, Project, Recordings, TakePart};
use bl_web::Session;
use egui::{pos2, Event, Key, Modifiers, Pos2};

const BAR: i64 = 96_000;

/// A track with `takes` takes of eight bars from the start, and another
/// under it with none.
fn window(takes: usize) -> (Session, App, egui::Context) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    let take = |i: usize| NewTake {
        name: format!("Take {}", i + 1),
        pass: 0,
        parts: vec![TakePart {
            clip: Clip {
                asset: format!("t{}", i + 1),
                length: 8 * BAR,
                ..Default::default()
            },
            lead: 0,
        }],
    };
    let new = Recordings {
        takes: (0..takes).map(take).collect(),
        play: takes - 1,
        ..Default::default()
    };
    p.add_recordings(t, &new).unwrap();
    let mut song = Session::load(&p.save().unwrap()).unwrap();
    let mut app = App::new(&song);
    app.panes = Panes {
        left: false,
        right: false,
        command: true,
    };
    let ctx = egui::Context::default();
    for _ in 0..2 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    app.edit.timeline = bl_edit::Timeline::new(0.0, 1_000.0);
    frame(&mut app, &mut song, &ctx, vec![]);
    (song, app, ctx)
}

fn vox(app: &App) -> &NodeView {
    &app.view.nodes[0]
}

/// Which take plays at each bar, by its number.
fn comp(app: &App) -> Vec<usize> {
    let n = vox(app);
    let take = |id: &bl_model::TakeId| 1 + n.takes.iter().position(|t| t.id == *id).unwrap();
    let at = |bar: i64| {
        let at = bar * BAR + BAR / 2;
        let part = n.comp.iter().find(|c| c.from <= at && at < c.to);
        part.map_or(0, |c| take(&c.take))
    };
    (0..8).map(at).collect()
}

/// A bar in the lane of take `k` (from 1).
fn in_lane(app: &App, k: usize, bar: f64) -> Pos2 {
    let shown = &app.edit.take_lanes.shown;
    let lane = shown.iter().find(|l| l.take == k - 1).expect("it shows");
    let x = app.edit.timeline.x_of(bar * BAR as f64) as f32;
    pos2(app.edit.lanes.left() + x, lane.rect.center().y)
}

fn click(app: &mut App, song: &mut Session, ctx: &egui::Context, at: Pos2) {
    frame(app, song, ctx, vec![Event::PointerMoved(at)]);
    frame(app, song, ctx, vec![press(at, true)]);
    frame(app, song, ctx, vec![press(at, false)]);
    frame(app, song, ctx, vec![]);
}

fn click_text(app: &mut App, song: &mut Session, ctx: &egui::Context, text: &str) {
    let at = drawn_at(app, song, ctx, text).unwrap_or_else(|| panic!("no \"{text}\""));
    click(app, song, ctx, at.center());
}

fn tap(app: &mut App, song: &mut Session, ctx: &egui::Context, k: Key) {
    frame(app, song, ctx, vec![key(k)]);
    frame(app, song, ctx, vec![]);
}

#[test]
fn the_count_opens_the_lanes_and_they_push_the_tracks_down() {
    let (mut song, mut app, ctx) = window(5);
    let below = app.edit.rows[1].1.top();
    assert!(app.edit.take_lanes.shown.is_empty());
    click_text(&mut app, &mut song, &ctx, "5 takes ▸");
    assert_eq!(app.edit.take_lanes.shown.len(), 5);
    let moved = app.edit.rows[1].1.top() - below;
    assert_eq!(moved, 5.0 * crate::take_lanes::LANE);
    // Kept with the window's preferences.
    let mut again = App::new(&song);
    again.apply_prefs(&app.prefs());
    assert_eq!(again.edit.take_lanes.open, app.edit.take_lanes.open);
    assert_eq!(app.edit.take_lanes.open.len(), 1);
    click_text(&mut app, &mut song, &ctx, "5 takes ▾");
    assert!(app.edit.take_lanes.shown.is_empty());
    assert_eq!(app.edit.rows[1].1.top(), below);
}

#[test]
fn a_stretch_dragged_in_a_lane_goes_on_the_track_with_u_or_the_button() {
    let (mut song, mut app, ctx) = window(3);
    app.run(&mut song, "take.lanes Vox on", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert_eq!(comp(&app), [3; 8]);
    let (a, b) = (in_lane(&app, 1, 1.0), in_lane(&app, 1, 3.0));
    drag(&mut app, &mut song, &ctx, a, b);
    let r = app.edit.range.clone().expect("a stretch is chosen");
    assert!((r.from - BAR).abs() < 2_000 && (r.to - 3 * BAR).abs() < 2_000);
    assert_eq!(comp(&app), [3; 8], "choosing changes nothing");
    tap(&mut app, &mut song, &ctx, Key::U);
    assert_eq!(comp(&app), [3, 1, 1, 3, 3, 3, 3, 3]);
    // The next take, the same stretch, by the button.
    tap(&mut app, &mut song, &ctx, Key::ArrowDown);
    assert_eq!(app.edit.range, Some(r));
    click_text(&mut app, &mut song, &ctx, "Use");
    assert_eq!(comp(&app), [3, 2, 2, 3, 3, 3, 3, 3]);
    assert_eq!(vox(&app).takes.len(), 3);
    app.run(&mut song, "undo", 0);
    assert_eq!(comp(&app), [3, 1, 1, 3, 3, 3, 3, 3]);
}

#[test]
fn alt_drag_uses_it_at_once_and_the_grid_holds() {
    let (mut song, mut app, ctx) = window(2);
    app.run(&mut song, "take.lanes Vox on", 0);
    app.edit.mode = bl_edit::EditMode::Grid;
    app.edit.division = bl_edit::Division::Bar;
    frame(&mut app, &mut song, &ctx, vec![]);
    let (a, b) = (in_lane(&app, 1, 2.1), in_lane(&app, 1, 3.9));
    let held = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::ALT,
    };
    let mut step = |events| frame(&mut app, &mut song, &ctx, events);
    step(vec![Event::ModifiersChanged(Modifiers::ALT)]);
    step(vec![Event::PointerMoved(a)]);
    step(vec![held(a, true)]);
    step(vec![Event::PointerMoved(a + (b - a) / 2.0)]);
    step(vec![Event::PointerMoved(b)]);
    step(vec![held(b, false)]);
    step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!(comp(&app), [2, 2, 1, 1, 2, 2, 2, 2]);
    let r = app.edit.range.clone().unwrap();
    assert_eq!((r.from, r.to), (2 * BAR, 4 * BAR));
}

#[test]
fn a_selection_on_the_track_picks_from_any_take_and_cuts_only_the_track() {
    let (mut song, mut app, ctx) = window(3);
    app.run(&mut song, "take.lanes Vox on", 0);
    app.run(&mut song, "select.range 3.1 5.1 --tracks Vox", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.edit.selected_track = Some(vox(&app).id.clone());
    tap(&mut app, &mut song, &ctx, Key::ArrowDown);
    tap(&mut app, &mut song, &ctx, Key::ArrowDown);
    tap(&mut app, &mut song, &ctx, Key::U);
    assert_eq!(comp(&app), [3, 3, 2, 2, 3, 3, 3, 3]);
    // With a take chosen, Delete says so and leaves the track alone.
    tap(&mut app, &mut song, &ctx, Key::Delete);
    assert_eq!(comp(&app), [3, 3, 2, 2, 3, 3, 3, 3]);
    // Typed without places, it's the selection's.
    app.run(&mut song, "comp.promote Vox #1", 0);
    assert_eq!(comp(&app), [3, 3, 1, 1, 3, 3, 3, 3]);
    // One on another track isn't this one's.
    app.run(&mut song, "select.range 1.1 2.1 --tracks Gtr", 0);
    app.run(&mut song, "comp.promote Vox #2", 0);
    assert_eq!(comp(&app), [2; 8]);
}

#[test]
fn listening_changes_nothing_in_the_song_and_follows_the_lane() {
    let (mut song, mut app, ctx) = window(3);
    app.run(&mut song, "take.lanes Vox on", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let was = song.save().unwrap();
    let at = in_lane(&app, 1, 2.0);
    click(&mut app, &mut song, &ctx, at);
    tap(&mut app, &mut song, &ctx, Key::L);
    let heard = |app: &App| {
        let n = vox(app);
        let id = n.listening.as_ref()?;
        n.takes.iter().find(|t| t.id == *id).map(|t| t.name.clone())
    };
    assert_eq!(heard(&app).as_deref(), Some("Take 1"));
    assert!(drawn_at(&mut app, &mut song, &ctx, "Listening to Take 1 ✕").is_some());
    tap(&mut app, &mut song, &ctx, Key::ArrowDown);
    assert_eq!(heard(&app).as_deref(), Some("Take 2"));
    assert_eq!(song.save().unwrap(), was, "not a change to the song");
    // An edit elsewhere leaves it on; using a take goes back to the track.
    app.run(&mut song, "fader.set Gtr -3", 0);
    assert_eq!(heard(&app).as_deref(), Some("Take 2"));
    tap(&mut app, &mut song, &ctx, Key::U);
    assert_eq!(heard(&app), None);
    app.run(&mut song, "listen Vox \"take 3\"", 0);
    assert_eq!(heard(&app).as_deref(), Some("Take 3"));
    click_text(&mut app, &mut song, &ctx, "Listening to Take 3 ✕");
    assert_eq!(heard(&app), None);
    // What isn't there is refused.
    for line in ["listen Vox #9", "listen Nobody #1", "take.lanes Gtr"] {
        app.run(&mut song, line, 0);
        assert!(app.answer.as_ref().unwrap().1, "{line}");
    }
}

#[test]
fn a_take_is_renamed_in_its_lane() {
    let (mut song, mut app, ctx) = window(2);
    app.run(&mut song, "take.lanes Vox on", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let at = drawn_at(&mut app, &mut song, &ctx, "Take 1")
        .unwrap()
        .center();
    for _ in 0..2 {
        frame(
            &mut app,
            &mut song,
            &ctx,
            vec![Event::PointerMoved(at), press(at, true)],
        );
        frame(&mut app, &mut song, &ctx, vec![press(at, false)]);
    }
    for _ in 0..2 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![Event::Text(" \"best\"".into())],
    );
    tap(&mut app, &mut song, &ctx, Key::Enter);
    assert_eq!(vox(&app).takes[0].name, "Take 1 \"best\"");
}

#[test]
fn two_hundred_takes_only_cost_the_lanes_on_screen() {
    let (mut song, mut app, ctx) = window(200);
    app.run(&mut song, "take.lanes Vox on", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let shown = app.edit.take_lanes.shown.len();
    assert!((5..40).contains(&shown), "{shown}");
    app.edit.selected_track = Some(vox(&app).id.clone());
    for _ in 0..200 {
        tap(&mut app, &mut song, &ctx, Key::ArrowDown);
    }
    let lanes = &app.edit.take_lanes.shown;
    assert_eq!(lanes.last().unwrap().take, 199, "scrolled to the last");
    // Taken away while it was chosen: nothing left behind.
    app.run(&mut song, "undo", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let edit = &app.edit.take_lanes;
    let there = |s: &(String, bl_model::TakeId)| vox(&app).takes.iter().any(|t| t.id == s.1);
    assert!(edit.selected.as_ref().is_none_or(there));
}
