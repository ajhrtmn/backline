//! Cutting and joining by hand: the scissors and the Join key.

use super::around_tests::Hand;
use bl_edit::{keys::Action, zones::Tool, EditMode};
use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2};

const ALT: Modifiers = Modifiers {
    alt: true,
    ..Modifiers::NONE
};

/// The demo song with two MIDI tracks under it, all playing over its start.
fn hand() -> Hand {
    let mut h = Hand::new(&[
        "track.add instrument Keys",
        "clip.new Keys 0s 30s",
        "note.add Keys#1 C4 0 1",
        "track.add instrument Pad",
        "clip.new Pad 0s 30s",
        "track.add instrument Later",
        "clip.new Later 0s 30s",
    ]);
    h.choose(Action::SetTool(Tool::Scissors));
    h.app.edit.mode = EditMode::Slip;
    h
}

fn audio(h: &Hand) -> crate::edit::ClipHit {
    let hits = h.app.edit.hits.iter();
    let long = |x: &&crate::edit::ClipHit| !x.midi && x.group.is_empty() && x.rect.width() > 60.0;
    let mut hits = hits.filter(long);
    hits.next().expect("an audio clip in view").clone()
}

fn starts(h: &Hand, track: &str) -> Vec<i64> {
    let n = h.app.view.nodes.iter().find(|n| n.id == track).unwrap();
    let mut all: Vec<i64> = n.clips.iter().map(|c| c.start).collect();
    all.sort_unstable();
    all
}

fn click_with(h: &mut Hand, p: Pos2, modifiers: Modifiers) {
    h.held(vec![Event::PointerMoved(p)], modifiers);
    for pressed in [true, false] {
        let button = Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        h.held(vec![button], modifiers);
    }
    h.step(vec![]);
}

fn sample(h: &Hand, x: f32) -> i64 {
    let e = &h.app.edit;
    e.timeline.sample_index_at(f64::from(x - e.lanes.left()))
}

#[test]
fn the_scissors_cut_a_clip_where_you_click_and_nothing_else_moves() {
    let mut h = hand();
    let hit = audio(&h);
    let (was, cursor) = (starts(&h, &hit.track), h.app.edit.cursor);
    let p = hit.rect.center() + vec2(7.0, 0.0);
    h.click(p);
    let now = starts(&h, &hit.track);
    assert_eq!(now.len(), was.len() + 1);
    assert!(now.contains(&sample(&h, p.x)), "{now:?}");
    assert_eq!(h.app.edit.cursor, cursor);
    h.app.run(&mut h.song, "undo", 0);
    assert_eq!(starts(&h, &hit.track), was, "one step back");
}

#[test]
fn the_cut_lands_on_the_grid_in_grid_mode_and_where_you_point_with_shift() {
    let mut h = hand();
    let hit = audio(&h);
    let p = hit.rect.center() + vec2(7.0, 0.0);
    h.app.edit.mode = EditMode::Grid;
    let grid = crate::edit::grid(&h.app.view, h.app.edit.division);
    let line = grid.snap(sample(&h, p.x));
    assert_ne!(line, sample(&h, p.x), "the test points beside a line");
    h.click(p);
    assert!(starts(&h, &hit.track).contains(&line));
    h.app.run(&mut h.song, "undo", 0);
    h.step(vec![]);
    click_with(&mut h, p, Modifiers::SHIFT);
    assert!(starts(&h, &hit.track).contains(&sample(&h, p.x)));
}

#[test]
fn a_cut_can_be_lined_up_while_the_button_is_down() {
    let mut h = hand();
    let hit = audio(&h);
    let (from, to) = (hit.rect.center(), hit.rect.center() + vec2(25.0, 0.0));
    h.drag(from, to);
    let now = starts(&h, &hit.track);
    assert!(now.contains(&sample(&h, to.x)) && !now.contains(&sample(&h, from.x)));
    // Let go beside every clip: no cut. Begun in the ruler: a cycle.
    let count = now.len();
    let below = pos2(hit.rect.center().x, h.app.edit.lanes.bottom() - 2.0);
    if !h.app.edit.hits.iter().any(|x| x.rect.contains(below)) {
        h.drag(from, below);
    }
    let ruler = pos2(
        hit.rect.left() + 5.0,
        h.app.edit.lanes.top() + h.app.edit.ruler - 4.0,
    );
    h.drag(ruler, from);
    assert_eq!(starts(&h, &hit.track).len(), count);
}

#[test]
fn inside_a_time_selection_every_selected_track_is_cut_and_with_alt_all_of_them() {
    let mut h = hand();
    let hit = audio(&h);
    let p = hit.rect.center() + vec2(7.0, 0.0);
    let at = sample(&h, p.x);
    let playing = |h: &Hand| -> Vec<String> {
        let nodes = h.app.view.nodes.iter();
        let under = |n: &&bl_web::NodeView| n.clips.iter().any(|c| c.start < at && at < c.end());
        nodes.filter(under).map(|n| n.id.clone()).collect()
    };
    let all = playing(&h);
    assert!(all.len() > 2, "{all:?}");
    let cut = |h: &Hand| -> Vec<String> {
        let nodes = h.app.view.nodes.iter();
        let here = |n: &&bl_web::NodeView| n.clips.iter().any(|c| c.start == at);
        nodes.filter(here).map(|n| n.id.clone()).collect()
    };
    let (a, b) = (all[0].clone(), all[1].clone());
    h.app.edit.range = Some(crate::edit::TimeRange {
        from: at - 1000,
        to: at + 1000,
        first: a.clone(),
        last: b.clone(),
    });
    h.step(vec![]);
    click_with(&mut h, p, Modifiers::NONE);
    let got = cut(&h);
    assert!(got.contains(&a) && got.contains(&b), "{got:?}");
    assert!(h.app.edit.range.is_some(), "the selection stays");
    h.app.run(&mut h.song, "undo", 0);
    assert!(cut(&h).is_empty(), "one step");
    h.step(vec![]);
    click_with(&mut h, p, ALT);
    assert_eq!(cut(&h), all);
}

#[test]
fn the_scissors_cut_a_midi_clip_with_its_roll_open() {
    let mut h = hand();
    let keys = h.id("Keys");
    h.app.edit.heights.insert(keys.clone(), 180.0);
    h.app.edit.show_track = Some(keys);
    h.rest();
    let rolled = h.app.edit.hits.iter().find(|x| x.rolled).cloned();
    let hit = rolled.expect("a roll in place");
    let seen = hit.rect.intersect(h.app.edit.lanes);
    let was = starts(&h, &hit.track);
    h.click(pos2(seen.center().x, hit.rect.top() + 60.0));
    assert_eq!(starts(&h, &hit.track).len(), was.len() + 1);
}

#[test]
fn join_puts_the_pieces_of_a_midi_clip_back_together() {
    let mut h = hand();
    let n = h.app.view.nodes.iter();
    let mut midi = n.filter(|n| n.kind == "instrument_track" && !n.clips.is_empty());
    let n = midi.next().unwrap().clone();
    let c = n.clips.iter().min_by_key(|c| c.start).unwrap().clone();
    let at = c.start + c.length / 2;
    h.app
        .run(&mut h.song, &format!("clip.split {} {at}", c.id), 0);
    h.step(vec![]);
    assert_eq!(starts(&h, &n.id).len(), n.clips.len() + 1);
    // Nothing selected, then the clip, then along both.
    h.app.edit.selected_clip = None;
    h.choose(Action::Join);
    assert_eq!(starts(&h, &n.id).len(), n.clips.len() + 1);
    h.app.edit.selected_clip = Some(c.id.clone());
    h.choose(Action::Join);
    assert_eq!(starts(&h, &n.id).len(), n.clips.len());
    h.app.run(&mut h.song, "undo", 0);
    h.app.edit.range = Some(crate::edit::TimeRange {
        from: c.start,
        to: c.end(),
        first: n.id.clone(),
        last: n.id.clone(),
    });
    h.choose(Action::Join);
    assert_eq!(starts(&h, &n.id).len(), n.clips.len());
}

/// A finger: it isn't anywhere before it lands or once it's lifted.
#[test]
fn a_finger_alone_can_cut_one_clip_or_every_track() {
    let mut h = hand();
    let hit = audio(&h);
    let tap = |h: &mut Hand, from: Pos2, to: Pos2| {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.step(vec![Event::PointerMoved(from), button(from, true)]);
        h.step(vec![Event::PointerMoved(to)]);
        h.step(vec![button(to, false), Event::PointerGone]);
        h.step(vec![]);
    };
    let count = |h: &Hand| -> usize { h.app.view.nodes.iter().map(|n| n.clips.len()).sum() };
    let (was, p) = (count(&h), hit.rect.center() + vec2(7.0, 0.0));
    tap(&mut h, p, p + vec2(20.0, 0.0));
    assert_eq!(count(&h), was + 1, "slid into place");
    h.app.run(&mut h.song, "undo", 0);
    h.app.edit.cut_all = true;
    h.step(vec![]);
    tap(&mut h, p, p);
    assert!(count(&h) > was + 2, "{} of {was}", count(&h));
}
