//! Fades and crossfades by hand: the handles, their shapes, and joins.

use super::tests::{clip_now, drag, drawn_at, frame, press};
use super::*;
use crate::edit::ClipHit;
use bl_model::{Clip, NodeKind, Project};
use bl_web::Session;
use egui::{pos2, Event, Pos2};

const S: i64 = 48_000;

/// Two clips meeting at 4 s with more of both recordings to find, and one
/// by itself from 10 s on.
fn window() -> (Session, App, egui::Context) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    for (start, length) in [(0, 4 * S), (4 * S, 4 * S), (10 * S, 4 * S)] {
        let clip = Clip {
            asset: "a".into(),
            start,
            length,
            offset: 5 * S,
            ..Default::default()
        };
        p.add_clip(t, &clip).unwrap();
    }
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
    app.edit.timeline = bl_edit::Timeline::new(0.0, 700.0);
    frame(&mut app, &mut song, &ctx, vec![]);
    (song, app, ctx)
}

fn hit(app: &App, k: usize) -> ClipHit {
    let mut all = app.edit.hits.clone();
    all.sort_by_key(|h| h.clip.start);
    all[k].clone()
}

/// The handle just inside a clip's edge, along its top.
fn handle(app: &App, k: usize, end: bool) -> Pos2 {
    let r = hit(app, k).rect;
    let x = if end {
        r.right() - 19.0
    } else {
        r.left() + 19.0
    };
    pos2(x, r.top() + 7.0)
}

fn click(app: &mut App, song: &mut Session, ctx: &egui::Context, at: Pos2) {
    frame(app, song, ctx, vec![Event::PointerMoved(at)]);
    frame(app, song, ctx, vec![press(at, true)]);
    frame(app, song, ctx, vec![press(at, false)]);
    frame(app, song, ctx, vec![]);
}

#[test]
fn pulling_a_join_from_either_side_sets_the_crossfade_and_splits_nothing() {
    for end in [true, false] {
        let (mut song, mut app, ctx) = window();
        let was = app.view.nodes[0].crossfades[0].length;
        let from = handle(&app, usize::from(!end), end);
        frame(&mut app, &mut song, &ctx, vec![Event::PointerMoved(from)]);
        assert_eq!(was, 0, "cut straight, until it's pulled");
        assert!(drawn_at(&mut app, &mut song, &ctx, "Crossfade").is_some());
        // Away from the join, by 100 px of 700 samples, both ways.
        let to = from + egui::vec2(if end { -100.0 } else { 100.0 }, 3.0);
        drag(&mut app, &mut song, &ctx, from, to);
        let n = &app.view.nodes[0];
        assert_eq!(n.clips.len(), 3, "no clip was made");
        let x = &n.crossfades[0];
        assert!((x.length - was - 140_000).abs() < 1_500, "{x:?}");
        app.run(&mut song, "undo", 0);
        assert_eq!(app.view.nodes[0].crossfades[0].length, was);
    }
}

#[test]
fn a_crossfade_is_pulled_shut_again_and_leaves_no_gap() {
    let (mut song, mut app, ctx) = window();
    let first = hit(&app, 0).clip.id;
    app.run(&mut song, &format!("clip.crossfade {first} end 2s"), 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let x = app.view.nodes[0].crossfades[0].clone();
    assert!((x.length - 2 * S).abs() < 10, "{x:?}");
    let left = app.edit.lanes.left();
    let px = |s: i64| left + app.edit.timeline.x_of(s as f64) as f32;
    // On the part of the first clip that shows.
    let at = pos2(px(x.at) - 19.0, hit(&app, 0).rect.top() + 7.0);
    let past = at + egui::vec2(200.0, 0.0);
    drag(&mut app, &mut song, &ctx, at, past);
    let x = &app.view.nodes[0].crossfades[0];
    assert_eq!(x.length, 0, "a straight cut, not a gap");
    assert_eq!(app.view.nodes[0].clips.len(), 3);
}

#[test]
fn clicking_a_handle_offers_the_shapes_and_the_playhead_stays() {
    let (mut song, mut app, ctx) = window();
    let cursor = app.edit.cursor;
    // A free end: a fade of its own.
    let at = handle(&app, 2, false);
    click(&mut app, &mut song, &ctx, at);
    let pick = drawn_at(&mut app, &mut song, &ctx, "           S-curve");
    click(&mut app, &mut song, &ctx, pick.expect("the menu").center());
    let c = clip_now(&app, &hit(&app, 2).clip.id).unwrap();
    assert_eq!((c.fade_in, c.fade_in_shape), (S / 100, "s-curve"));
    assert!(drawn_at(&mut app, &mut song, &ctx, "           S-curve").is_none());
    assert_eq!(app.edit.cursor, cursor);
    // A join: the crossfade's.
    let at = handle(&app, 1, false);
    click(&mut app, &mut song, &ctx, at);
    let pick = drawn_at(&mut app, &mut song, &ctx, "           Equal gain");
    click(&mut app, &mut song, &ctx, pick.expect("the menu").center());
    let x = &app.view.nodes[0].crossfades[0];
    assert_eq!(x.shape, "linear");
    assert!(x.length > 0);
    // Clicked away, nothing changes.
    let was = song.save().unwrap();
    click(&mut app, &mut song, &ctx, at);
    assert!(drawn_at(&mut app, &mut song, &ctx, "           Equal gain").is_some());
    let empty = pos2(at.x, app.edit.lanes.bottom() - 30.0);
    click(&mut app, &mut song, &ctx, empty);
    assert!(drawn_at(&mut app, &mut song, &ctx, "           Equal gain").is_none());
    assert_eq!(song.save().unwrap(), was);
}

#[test]
fn a_fade_says_how_long_it_is_while_its_pulled() {
    let (mut song, mut app, ctx) = window();
    let from = handle(&app, 2, false);
    let to = from + egui::vec2(100.0, 0.0);
    frame(&mut app, &mut song, &ctx, vec![Event::PointerMoved(from)]);
    frame(&mut app, &mut song, &ctx, vec![press(from, true)]);
    frame(&mut app, &mut song, &ctx, vec![Event::PointerMoved(to)]);
    assert!(drawn_at(&mut app, &mut song, &ctx, "Fade in 1.46 s").is_some());
    frame(&mut app, &mut song, &ctx, vec![press(to, false)]);
    frame(&mut app, &mut song, &ctx, vec![]);
    let c = clip_now(&app, &hit(&app, 2).clip.id).unwrap();
    assert!((c.fade_in - 70_000).abs() < 800, "{}", c.fade_in);
}
