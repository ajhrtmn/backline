//! Automation lanes: opening them, drawing in them, shapes, and what the
//! faders and knobs show while a lane moves them.

use super::tests::{drag, drawn_at, frame, key, press};
use super::*;
use bl_model::{LaneTarget, LineShape};
use bl_web::{LaneView, Session};
use egui::{pos2, Event, Key, Modifiers, PointerButton, Pos2, Rect};

const BAR: f64 = 96_000.0;

struct Hand {
    song: Session,
    app: App,
    ctx: egui::Context,
}

/// Two tracks, the second under the first, eight bars in view.
fn window(lines: &[&str]) -> Hand {
    let mut song = Session::empty().unwrap();
    for l in ["track.add audio Vox", "track.add audio Gtr"] {
        song.run(l, 0).unwrap();
    }
    let mut app = App::new(&song);
    app.panes = Panes {
        left: false,
        right: false,
        command: true,
    };
    let ctx = egui::Context::default();
    let mut h = Hand { song, app, ctx };
    h.step(vec![]);
    for l in lines {
        h.run(l);
    }
    h.app.edit.timeline = bl_edit::Timeline::new(0.0, 1_000.0);
    h.step(vec![]);
    h
}

impl Hand {
    fn step(&mut self, events: Vec<Event>) {
        frame(&mut self.app, &mut self.song, &self.ctx, events);
    }

    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, 0);
        let said = self.app.answer.clone().unwrap();
        assert!(!said.1, "{line}: {}", said.0);
        self.step(vec![]);
    }

    /// Longer than two clicks are apart when they're one double-click.
    fn rest(&mut self) {
        for _ in 0..40 {
            self.step(vec![]);
        }
    }

    fn click(&mut self, at: Pos2) {
        self.step(vec![Event::PointerMoved(at)]);
        self.step(vec![press(at, true)]);
        self.step(vec![press(at, false)]);
        self.step(vec![]);
    }

    fn right_click(&mut self, at: Pos2) {
        self.step(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.step(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.step(vec![]);
        self.step(vec![]);
    }

    fn click_text(&mut self, text: &str) {
        let at = self.see(text).unwrap_or_else(|| panic!("no \"{text}\""));
        self.click(at.center());
    }

    fn see(&mut self, text: &str) -> Option<Rect> {
        drawn_at(&mut self.app, &mut self.song, &self.ctx, text)
    }

    fn drag(&mut self, a: Pos2, b: Pos2) {
        drag(&mut self.app, &mut self.song, &self.ctx, a, b);
        self.step(vec![]);
    }

    fn tap(&mut self, k: Key) {
        let up = Event::Key {
            key: k,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.step(vec![key(k), up]);
        self.step(vec![]);
    }

    /// The `k`th lane shown: its rectangle right of the headers.
    fn body(&self, k: usize) -> Rect {
        let r = self.app.edit.auto.shown[k].rect;
        r.with_min_x(self.app.edit.lanes.left())
    }

    /// A bar and a share of the travel, on screen.
    fn at(&self, k: usize, bar: f64, pos: f32) -> Pos2 {
        let r = self.body(k).shrink2(egui::vec2(0.0, 6.0));
        let x = self.app.edit.timeline.x_of(bar * BAR) as f32;
        pos2(r.left() + x, r.bottom() - pos * r.height())
    }

    fn lane(&self, track: usize, k: usize) -> &LaneView {
        &self.app.view.nodes[track].lanes[k]
    }

    /// Bars and values of a lane's points.
    fn points(&self, track: usize, k: usize) -> Vec<(f64, f64)> {
        let l = self.lane(track, k);
        let bar = |g: i64| self.app.view.tempo.grain_sample(g) as f64 / BAR;
        let two = |v: f64| (v * 100.0).round() / 100.0;
        let points = l.points.iter();
        points.map(|p| (two(bar(p.at)), two(p.value))).collect()
    }
}

#[test]
fn the_count_opens_the_lanes_and_they_push_the_tracks_down() {
    let mut h = window(&[
        "auto.draw Vox fader 1.1=-6,3.1=0",
        "auto.draw Vox pan 1.1=L20",
    ]);
    let below = h.app.edit.rows[1].1.top();
    assert!(h.app.edit.auto.shown.is_empty());
    h.click_text("2 lanes ▸");
    assert_eq!(h.app.edit.auto.shown.len(), 2);
    let moved = h.app.edit.rows[1].1.top() - below;
    assert_eq!(moved, 2.0 * crate::auto_lanes::LANE);
    assert!(h.see("Fader").is_some() && h.see("Pan").is_some());
    // Kept with the window's preferences, the master's too.
    h.run("auto.lanes master on");
    let mut again = App::new(&h.song);
    again.apply_prefs(&h.app.prefs());
    assert_eq!(again.edit.auto.open, h.app.edit.auto.open);
    assert_eq!(again.edit.auto.open.len(), 2);
    h.click_text("2 lanes ▾");
    assert_eq!(h.app.edit.rows[1].1.top(), below);
}

#[test]
fn an_open_track_with_no_lanes_has_one_to_draw_in_for_what_was_moved_last() {
    let mut h = window(&["insert.add Vox compressor"]);
    h.app.edit.selected_track = Some(h.app.view.nodes[0].id.clone());
    h.step(vec![Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    }]);
    h.step(vec![]);
    assert!(h.see("Fader").is_some());
    h.run("insert.set Vox 1 ratio 3");
    assert!(h.see("Compressor Ratio").is_some());
    assert!(
        h.app.view.nodes[0].lanes.is_empty(),
        "nothing in the song yet"
    );
    let at = h.at(0, 2.0, 0.5);
    h.click(at);
    assert_eq!(h.lane(0, 0).name, "Compressor Ratio");
    assert_eq!(h.points(0, 0).len(), 1);
    // It's what was just moved, so no other is offered.
    assert_eq!(h.app.edit.auto.shown.len(), 1);
    h.run("pan.set Vox L10");
    assert_eq!(h.app.edit.auto.shown.len(), 2);
}

#[test]
fn points_are_added_moved_and_taken_out_by_hand() {
    let mut h = window(&["auto.add Vox pan", "auto.lanes Vox on"]);
    let (a, b) = (h.at(0, 1.0, 0.25), h.at(0, 3.0, 0.75));
    h.click(a);
    h.rest();
    h.click(b);
    h.rest();
    let p = h.points(0, 0);
    let pan = |pos: f64| bl_dsp::automation::Travel::Pan.from_pos(pos);
    assert_eq!(p.len(), 2, "{p:?}");
    assert!(
        (p[0].0 - 1.0).abs() < 0.02 && (p[0].1 - pan(0.25)).abs() < 0.03,
        "{p:?}"
    );
    assert!(
        (p[1].0 - 3.0).abs() < 0.02 && (p[1].1 - pan(0.75)).abs() < 0.03,
        "{p:?}"
    );
    // Drag one.
    let to = h.at(0, 2.0, 1.0);
    h.drag(a, to);
    let p = h.points(0, 0);
    assert!(
        (p[0].0 - 2.0).abs() < 0.02 && (p[0].1 - 1.0).abs() < 0.03,
        "{p:?}"
    );
    h.app.run(&mut h.song, "undo", 0);
    h.step(vec![]);
    assert!(
        (h.points(0, 0)[0].1 - pan(0.25)).abs() < 0.03,
        "one undo step"
    );
    // Near the middle, it's the middle.
    let to = h.at(0, 3.0, 0.52);
    h.drag(b, to);
    assert_eq!(h.points(0, 0)[1].1, 0.0);
    // Press on the line and pull: a new point.
    let on = h.at(0, 2.0, 0.375);
    let up = h.at(0, 2.0, 0.9);
    h.drag(on, up);
    assert_eq!(h.points(0, 0).len(), 3);
    // Double-click takes one out.
    h.rest();
    let mid = h.at(0, 2.0, 0.9);
    h.click(mid);
    assert_eq!(h.points(0, 0).len(), 3, "one click only chooses it");
    h.rest();
    h.click(mid);
    h.click(mid);
    assert_eq!(h.points(0, 0).len(), 2);
    // Or Delete.
    h.rest();
    h.click(a);
    h.tap(Key::Delete);
    assert_eq!(h.points(0, 0).len(), 1);
}

#[test]
fn two_quick_clicks_on_the_line_add_one_point_and_leave_it() {
    let mut h = window(&["auto.add Vox pan", "auto.lanes Vox on"]);
    let at = h.at(0, 1.0, 0.8);
    h.click(at);
    h.click(at);
    assert_eq!(h.points(0, 0).len(), 1);
}

#[test]
fn a_stretch_dragged_in_a_lane_is_cleared_by_delete_and_the_clips_are_left_alone() {
    let mut h = window(&[
        "auto.draw Vox fader 1.1=-6,3.1=-12,5.1=0",
        "auto.lanes Vox on",
        "clip.add Vox tone 0s 8s",
    ]);
    let clips = h.app.view.nodes[0].clips.clone();
    let (a, b) = (h.at(0, 1.5, 0.05), h.at(0, 2.5, 0.05));
    h.drag(a, b);
    assert!(h.app.edit.range.is_some());
    h.tap(Key::Delete);
    let p = h.points(0, 0);
    assert!(p.iter().all(|p| p.1 != -12.0), "{p:?}");
    assert_eq!(h.app.view.nodes[0].clips, clips);
    // Nothing chosen in the lane: it says so and leaves the track alone.
    h.app.edit.range = None;
    h.tap(Key::Delete);
    assert_eq!(h.app.view.nodes[0].clips, clips);
}

#[test]
fn alt_drag_bends_and_the_menu_gives_shapes_stairs_included() {
    let mut h = window(&["auto.draw Vox pan 1.1=L100,5.1=R100", "auto.lanes Vox on"]);
    let on = h.at(0, 2.0, 0.5);
    let alt = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::ALT,
    };
    let up = on - egui::vec2(0.0, 10.0);
    h.step(vec![Event::ModifiersChanged(Modifiers::ALT)]);
    h.step(vec![Event::PointerMoved(on)]);
    h.step(vec![alt(on, true)]);
    h.step(vec![Event::PointerMoved(on - egui::vec2(0.0, 5.0))]);
    h.step(vec![Event::PointerMoved(up)]);
    h.step(vec![alt(up, false)]);
    h.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.step(vec![]);
    let bend = h.lane(0, 0).points[0].bend;
    assert!(bend > 0.2, "pulled up, the line goes up: {bend}");
    let half = h.lane(0, 0).now(&h.app.view.tempo, 2.0 * BAR);
    assert!(half > 0.05, "{half}");
    // The menu.
    let under = h.at(0, 3.5, 0.1);
    h.right_click(under);
    h.click_text("           Stairs");
    let p = h.lane(0, 0).points[0].clone();
    assert_eq!(p.shape, LineShape::Stairs);
    assert!(p.steps >= 2);
    h.right_click(under);
    h.click_text("           S-curve");
    assert_eq!(h.lane(0, 0).points[0].shape, LineShape::SCurve);
}

#[test]
fn the_pencil_draws_freely_or_a_shape_over_what_was_there() {
    let mut h = window(&[
        "auto.draw Vox pan 1.1=L100,2.3=R100,5.1=L100",
        "auto.lanes Vox on",
    ]);
    h.app.edit.tool = bl_edit::Tool::Pencil;
    h.step(vec![]);
    assert!(h.see("Draws: Freehand ▾").is_some());
    let path: Vec<Pos2> = (0..=40)
        .map(|i| {
            let x = f64::from(i) / 40.0;
            h.at(0, 1.0 + 2.0 * x, 0.5 + 0.4 * (x * 9.0).sin() as f32)
        })
        .collect();
    h.step(vec![Event::PointerMoved(path[0])]);
    h.step(vec![press(path[0], true)]);
    for p in &path {
        h.step(vec![Event::PointerMoved(*p)]);
    }
    h.step(vec![press(path[40], false)]);
    h.step(vec![]);
    let n = h.points(0, 0).len();
    assert!((8..60).contains(&n), "{n} points");
    let map = h.app.view.tempo.clone();
    for i in 2..39 {
        let x = f64::from(i) / 40.0;
        let want = 0.5 + 0.4 * (x * 9.0).sin();
        let got = h.lane(0, 0).now(&map, (1.0 + 2.0 * x) * BAR);
        let got = bl_dsp::automation::Travel::Pan.to_pos(got);
        assert!((got - want).abs() < 0.05, "at {x}: {got} for {want}");
    }
    // Stairs, a step to each line of the grid.
    h.app.edit.auto.draws = Some(LineShape::Stairs);
    let (a, b) = (h.at(0, 1.0, 0.0), h.at(0, 3.0, 1.0));
    h.drag(a, b);
    let l = h.lane(0, 0);
    let drawn: Vec<_> = l
        .points
        .iter()
        .filter(|p| p.shape == LineShape::Stairs)
        .collect();
    assert_eq!(
        (drawn.len(), drawn[0].steps),
        (1, 8),
        "quarter notes over two bars"
    );
    assert!(l.points.len() < 6, "{}", l.points.len());
}

#[test]
fn a_fader_shows_where_its_lane_has_it_and_its_menu_makes_one() {
    let mut h = window(&["insert.add Vox compressor", "fader.set Vox -20"]);
    h.app.tab = View::Mixer;
    h.step(vec![]);
    h.step(vec![]);
    let vox = h.app.view.nodes[0].id.clone();
    let hit = |h: &Hand| h.app.fader_hits.iter().find(|x| x.0 == vox).unwrap().1;
    let at = hit(&h).center();
    h.right_click(at);
    h.click_text("Automate");
    assert_eq!(h.lane(0, 0).target, LaneTarget::Fader);
    assert!(h.app.edit.auto.open.contains(&vox));
    // The strip under it still takes a click beside its controls, and the
    // fader its own double-click.
    h.rest();
    h.click(at);
    h.click(at);
    assert_eq!(h.app.view.nodes[0].fader_db, 0.0);
    let name = h.see("Gtr").unwrap().center();
    h.click(name);
    assert_eq!(
        h.app.edit.selected_track,
        Some(h.app.view.nodes[1].id.clone())
    );
    // With points, it's the lane's, along the song; off, its own again.
    h.run("auto.draw Vox fader 1.1=-6,5.1=0");
    let shown = |h: &Hand, t: &LaneTarget| h.app.moved_to(&h.app.view.nodes[0], t);
    assert_eq!(shown(&h, &LaneTarget::Fader), Some(-6.0));
    h.app.edit.cursor = (4.0 * BAR) as i64;
    assert_eq!(shown(&h, &LaneTarget::Fader), Some(0.0));
    h.run("auto.on Vox fader off");
    assert_eq!(shown(&h, &LaneTarget::Fader), None);
    h.run("auto.draw Vox 1.ratio 1.1=2,5.1=10");
    for tab in [View::Mixer, View::Tracks] {
        h.app.tab = tab;
        h.app.panes.left = true;
        h.app.edit.selected_track = Some(vox.clone());
        h.app.open_insert = Some((vox.clone(), 0));
        h.step(vec![]);
        h.step(vec![]);
    }
}

#[test]
fn the_masters_lanes_open_under_its_row_and_scroll_when_there_are_many() {
    let mut h = window(&["insert.add master eq", "auto.draw master fader 1.1=-6"]);
    h.click_text("1 lane ▸");
    assert_eq!(h.app.edit.auto.shown.len(), 1);
    let at = h.at(0, 3.0, 0.2);
    h.click(at);
    assert_eq!(h.app.view.master.lanes[0].points.len(), 2);
    let slot = h.app.view.master.inserts.len();
    let params = h.app.view.master.inserts[slot - 1].params.clone();
    for p in params.iter().take(12) {
        h.run(&format!("auto.add master {slot}.{}", p.id));
    }
    assert!(h.app.edit.auto.shown.len() < 13);
    let room = h.app.edit.auto.shown[0].rect;
    h.step(vec![Event::PointerMoved(room.center())]);
    for _ in 0..60 {
        h.step(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -100.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert_eq!(h.app.edit.auto.shown.last().unwrap().lane, 12);
    // Undone under it all, nothing is left of them.
    for _ in 0..14 {
        h.app.run(&mut h.song, "undo", 0);
        h.step(vec![]);
    }
    assert!(h.app.view.master.lanes.len() < 2);
}

#[test]
fn a_waiting_lane_says_so_and_a_folder_has_none() {
    let mut h = window(&[
        "insert.add Vox compressor",
        "auto.draw Vox 1.ratio 1.1=2,3.1=8",
        "track.add folder Drums",
        "auto.lanes Vox on",
    ]);
    h.run("insert.remove Vox 1");
    assert!(h
        .see("Waiting for its plugin. Its points are kept.")
        .is_some());
    let at = h.at(0, 2.0, 0.5);
    h.click(at);
    h.drag(at, h.at(0, 3.0, 0.9));
    h.right_click(at);
    assert_eq!(h.points(0, 0).len(), 2, "nothing drawn in it");
    h.click_text("Remove this lane");
    assert!(h.app.view.nodes[0].lanes.is_empty());
    h.app.run(&mut h.song, "auto.lanes Drums on", 0);
    assert!(h.app.answer.as_ref().unwrap().1);
}

#[test]
fn an_undo_under_the_hand_lets_go() {
    let mut h = window(&["auto.draw Vox pan 1.1=L50,3.1=R50", "auto.lanes Vox on"]);
    let (a, b) = (h.at(0, 2.0, 0.75), h.at(0, 3.0, 0.1));
    for moves in 0..3 {
        h.step(vec![Event::PointerMoved(a)]);
        h.step(vec![press(a, true)]);
        for _ in 0..moves {
            h.step(vec![Event::PointerMoved(b)]);
        }
        h.app.run(&mut h.song, "auto.remove Vox pan", 0);
        h.step(vec![Event::PointerMoved(b)]);
        h.step(vec![press(b, false)]);
        h.step(vec![]);
        assert!(!h.app.edit.busy());
        h.app.run(&mut h.song, "undo", 0);
        h.step(vec![]);
    }
}

#[test]
fn an_installed_plugins_settings_are_asked_for_once_and_named_as_it_names_them() {
    let mut h = window(&[]);
    h.app
        .set_installed_plugins(vec![("Big Verb".into(), "VST3".into(), false)]);
    let kind = bl_dsp::hosted_kind("VST3", "Big Verb").unwrap();
    h.run(&format!("insert.add Vox {}", quote(&kind)));
    h.run("auto.draw Vox 1.1886548852 1.1=0.2,3.1=0.8");
    h.run("auto.lanes Vox on");
    let vox = h.app.view.nodes[0].id.clone();
    assert_eq!(h.app.take_setting_asks(), [(vox.clone(), 0)]);
    h.step(vec![]);
    assert!(h.app.take_setting_asks().is_empty(), "once");
    let list = [
        ("1886548852", "Pre-Delay"),
        ("7", " \u{7}Size "),
        ("8", ""),
        ("", "Nothing"),
    ];
    let list = list.map(|(a, b)| (a.to_owned(), b.to_owned()));
    let long = ("x".repeat(5_000), "Too long to keep".to_owned());
    h.app
        .set_plugin_settings(&vox, 0, list.into_iter().chain([long]));
    assert!(h.see("Big Verb Pre-Delay").is_some());
    let uid = h.app.view.nodes[0].inserts[0].uid.clone();
    let named = &h.app.edit.auto.named[&uid];
    let names: Vec<&str> = named.iter().map(|x| x.1.as_str()).collect();
    assert_eq!(names, ["Pre-Delay", "Size", "8"]);
    // Moved in its own window: offered at once.
    h.app.note_touched(&vox, 0, "7", 0.25);
    assert!(h.see("Big Verb Size").is_some());
    // Nonsense from the shell changes nothing.
    for (node, slot) in [
        ("nobody", 0),
        (vox.as_str(), 9),
        (vox.as_str(), -7),
        ("master", 0),
    ] {
        h.app.note_touched(node, slot, "8", f64::NAN);
        h.app
            .set_plugin_settings(node, slot, vec![("9".into(), "Nine".into())]);
    }
    assert!(h.see("Big Verb Size").is_some());
    assert_eq!(h.app.edit.auto.named.len(), 1);
}

/// Where a value is along a lane's travel.
fn share(h: &Hand, v: f64) -> f64 {
    h.lane(0, 0).travel.unwrap().to_pos(v)
}

/// The chosen stretch of the first lane shown, in bars, and its box.
fn choose(h: &mut Hand, from: f64, to: f64) {
    let (a, b) = (h.at(0, from, 0.98), h.at(0, to, 0.98));
    h.drag(a, b);
    assert!(h.app.edit.range.is_some());
    h.step(vec![]);
}

#[test]
fn the_handles_push_grow_and_tilt_a_stretch_as_one_undo_step_each() {
    let mut h = window(&[
        "auto.draw Vox pan 1.1=L60,2.1=R20,3.1=L60,4.1=R20,6.1=0",
        "auto.lanes Vox on",
    ]);
    choose(&mut h, 0.5, 3.5);
    let was = h.points(0, 0);
    let pos = |v: f64| bl_dsp::automation::Travel::Pan.to_pos(v) as f32;
    let (low, high) = (pos(-0.6), pos(0.2));
    let mid = (low + high) / 2.0;
    // The handle, how far it goes, and where the three points in it end up.
    for (bar, at, by, want) in [
        (2.0, mid, 0.2, [high + 0.2, low + 0.2, high + 0.2]),
        (2.0, high, 0.2, [high + 0.2, low, high + 0.2]),
        (2.0, low, 0.2, [high, low + 0.2, high]),
        (3.5, mid, 0.2, [high, low + 0.1, high + 0.2]),
        (0.5, mid, -0.2, [high - 0.2, low - 0.1, high]),
    ] {
        let (a, b) = (h.at(0, bar, at), h.at(0, bar, at + by));
        h.drag(a, b);
        let got = h.points(0, 0);
        for (g, w) in got[1..4].iter().zip(want) {
            assert!((pos(g.1) - w).abs() < 0.03, "{bar} {at}: {got:?}: {want:?}");
        }
        let places = |p: &[(f64, f64)]| p.iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(places(&got), places(&was));
        assert_eq!(
            (got[0], got[4]),
            (was[0], was[4]),
            "outside it nothing moves"
        );
        h.app.run(&mut h.song, "undo", 0);
        h.step(vec![]);
        assert_eq!(h.points(0, 0), was, "one step");
        assert!(h.app.edit.range.is_some(), "it's still chosen");
    }
}

#[test]
fn a_stretch_is_carried_along_by_its_middle_and_copied_with_ctrl() {
    let mut h = window(&[
        "auto.draw Vox pan 2.1=L60,2.3=R20,3.1=L60",
        "auto.lanes Vox on",
    ]);
    choose(&mut h, 0.9, 2.1);
    let was = h.points(0, 0);
    let mid = |h: &Hand| {
        let (l, r) = (share(h, -0.6), share(h, 0.2));
        ((l + r) / 2.0) as f32
    };
    let (a, b) = (h.at(0, 1.5, mid(&h)), h.at(0, 4.5, mid(&h)));
    h.drag(a, b);
    let got = h.points(0, 0);
    let high = got.iter().find(|p| p.1 > 0.15).unwrap();
    assert!((high.0 - 4.5).abs() < 0.03, "{got:?}");
    let r = h.app.edit.range.clone().unwrap();
    assert!((r.from as f64 / BAR - 3.9).abs() < 0.03, "it goes along");
    h.app.run(&mut h.song, "undo", 0);
    h.step(vec![]);
    assert_eq!(h.points(0, 0), was);
    choose(&mut h, 0.9, 2.1);
    let ctrl = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::COMMAND,
    };
    h.step(vec![Event::ModifiersChanged(Modifiers::COMMAND)]);
    h.step(vec![Event::PointerMoved(a)]);
    h.step(vec![ctrl(a, true)]);
    h.step(vec![Event::PointerMoved(a + (b - a) * 0.5)]);
    h.step(vec![Event::PointerMoved(b)]);
    h.step(vec![ctrl(b, false)]);
    h.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    let got = h.points(0, 0);
    let high = got.iter().filter(|p| p.1 > 0.15).count();
    assert_eq!(high, 2, "{got:?}");
}

#[test]
fn a_stretch_is_cut_copied_and_pasted_with_the_keys() {
    let mut h = window(&[
        "auto.draw Vox pan 2.1=L60,2.3=R20,3.1=L60",
        "auto.draw Gtr fader 1.1=-6",
        "auto.lanes Vox on",
        "auto.lanes Gtr on",
        "clip.add Vox tone 0s 8s",
    ]);
    let clips = h.app.view.nodes[0].clips.clone();
    choose(&mut h, 0.9, 2.1);
    let was = h.points(0, 0);
    h.step(vec![Event::Copy]);
    assert_eq!(h.points(0, 0), was);
    h.app.edit.cursor = (4.9 * BAR) as i64;
    h.step(vec![Event::Paste("whatever was there".into())]);
    h.step(vec![]);
    let got = h.points(0, 0);
    let high = got.iter().filter(|p| p.1 > 0.15);
    let high: Vec<f64> = high.map(|p| p.0).collect();
    assert_eq!(high.len(), 2, "{got:?}");
    assert!((high[1] - high[0] - 4.0).abs() < 0.03, "{got:?}");
    // What was pasted is chosen: cut it, and paste it in another's fader.
    h.step(vec![Event::Cut]);
    h.step(vec![]);
    assert_eq!(h.points(0, 0).iter().filter(|p| p.1 > 0.15).count(), 1);
    let on = h.at(1, 6.0, 0.02);
    h.click(on);
    h.app.edit.cursor = 0;
    h.app.edit.range = None;
    h.step(vec![Event::Paste(String::new())]);
    h.step(vec![]);
    let got = h.points(1, 0);
    let top = got.iter().map(|p| p.1).fold(-200.0, f64::max);
    let want = h.lane(1, 0).travel.unwrap().from_pos(share(&h, 0.2));
    assert!((top - want).abs() < 0.1, "{got:?}: {want}");
    // D copies on and on, X splits, and no clip was touched.
    let n = h.app.view.nodes[0].clips.len();
    choose(&mut h, 0.9, 2.1);
    h.tap(Key::D);
    h.tap(Key::D);
    assert_eq!(h.points(0, 0).iter().filter(|p| p.1 > 0.15).count(), 3);
    h.app.edit.range = None;
    h.app.edit.cursor = (6.25 * BAR) as i64;
    let many = h.points(0, 0).len();
    h.tap(Key::X);
    assert_eq!(h.points(0, 0).len(), many + 1);
    assert_eq!((h.app.view.nodes[0].clips.len(), n), (1, 1));
    assert_eq!(h.app.view.nodes[0].clips, clips);
}

#[test]
fn a_snapshot_writes_what_was_moved_into_the_selection() {
    let mut h = window(&[
        "insert.add Vox compressor",
        "auto.draw Vox fader 1.1=-6,9.1=-6",
    ]);
    h.app.edit.auto.moved.clear();
    h.app.run(&mut h.song, "auto.snapshot", 0);
    assert!(h.app.answer().unwrap().1, "nothing was moved yet");
    h.run("fader.set Vox -3");
    h.run("insert.set Vox 1 ratio 5");
    h.run("pan.set Gtr R30");
    h.run("pan.set Gtr R40");
    h.run("select.range 3.1 5.1");
    h.run("auto.snapshot Vox");
    let now = |h: &Hand, t: usize, id: &str, bar: f64| {
        let n = &h.app.view.nodes[t];
        let target = n.setting(id).unwrap();
        let l = n.lane(&target).cloned();
        l.map(|l| l.now(&h.app.view.tempo, bar * BAR))
    };
    assert!((now(&h, 0, "fader", 3.0).unwrap() + 3.0).abs() < 0.01);
    assert!((now(&h, 0, "fader", 1.9).unwrap() + 6.0).abs() < 0.01);
    assert!((now(&h, 0, "fader", 4.1).unwrap() + 6.0).abs() < 0.01);
    assert!((now(&h, 0, "1.ratio", 3.0).unwrap() - 5.0).abs() < 0.01);
    assert_eq!(now(&h, 1, "pan", 3.0), None, "only Vox's");
    h.app.run(&mut h.song, "undo", 0);
    h.step(vec![]);
    assert_eq!(now(&h, 0, "1.ratio", 3.0), None, "one step");
    // One by name, with no selection: up to its next point.
    h.run("select.clear");
    h.app.edit.cursor = (4.0 * BAR) as i64;
    h.run("auto.snapshot Vox fader --shape hold");
    assert!((now(&h, 0, "fader", 7.9).unwrap() + 3.0).abs() < 0.01);
    assert!((now(&h, 0, "fader", 3.9).unwrap() + 6.0).abs() < 0.01);
    assert!((now(&h, 0, "fader", 8.1).unwrap() + 6.0).abs() < 0.01);
    // A setting in a plugin's own window, by what it was moved to.
    h.run("insert.add Vox ext:VST3:Thing");
    let vox = h.app.view.nodes[0].id.clone();
    h.app.note_touched(&vox, 1, "7", 0.25);
    h.run("auto.snapshot");
    let l = h.app.view.nodes[0].lanes.iter();
    let l = l.clone().find(|l| l.id.ends_with("/7")).unwrap();
    assert!((l.now(&h.app.view.tempo, 6.0 * BAR) - 0.25).abs() < 1e-4);
}

#[test]
fn lanes_follow_clips_by_the_switch_and_only_when_there_are_lanes() {
    let mut h = window(&["clip.add Vox tone 0s 2s"]);
    assert!(h.see("Lanes follow clips").is_none());
    h.run("auto.draw Vox pan 1.1=L60,1.3=R20,2.1=L60");
    assert!(h.see("Lanes follow clips").is_some());
    let clip = h.app.view.nodes[0].clips[0].id.clone();
    let high = |h: &Hand| {
        let p = h.points(0, 0);
        p.iter().find(|p| p.1 > 0.15).unwrap().0
    };
    h.run(&format!("clip.move {clip} 8s"));
    assert_eq!(high(&h), 4.5);
    h.click_text("Lanes follow clips");
    assert!(!h.app.edit.lanes_follow);
    h.run(&format!("clip.move {clip} 0s"));
    assert_eq!(high(&h), 4.5);
    // Kept with the window's preferences.
    let mut again = App::new(&h.song);
    assert!(again.edit.lanes_follow, "on, until it's turned off");
    again.apply_prefs(&h.app.prefs());
    assert!(!again.edit.lanes_follow);
}

#[test]
fn a_lanes_menu_has_what_a_stretch_can_have_done_to_it() {
    let mut h = window(&[
        "auto.draw Vox pan 1.1=L60,3.1=R20,5.1=L60",
        "auto.lanes Vox on",
    ]);
    let at = h.at(0, 1.0, 0.98);
    h.right_click(at);
    h.click_text("Split here");
    assert_eq!(h.points(0, 0).len(), 4);
    choose(&mut h, 0.5, 2.5);
    let at = h.at(0, 1.5, 0.98);
    h.right_click(at);
    for word in [
        "Cut",
        "Copy",
        "Duplicate",
        "Set it to where the control is",
        "Shape its lines",
    ] {
        assert!(h.see(word).is_some(), "{word}");
    }
    assert!(h.see("Paste at the cursor").is_none());
    h.click_text("Copy");
    h.right_click(at);
    assert!(h.see("Paste at the cursor").is_some());
}

#[test]
fn a_tracks_mode_is_in_its_first_lanes_header() {
    let mut h = window(&["auto.draw Vox pan 1.1=L60", "auto.lanes Vox on"]);
    let head = h.app.edit.auto.shown[0].rect;
    let at = pos2(h.app.edit.lanes.left() - 1.0 - 19.0 - 24.0, head.center().y);
    h.click(at);
    h.click_text("Latch: write from the first touch until you stop");
    let (said, refused) = h.app.answer().unwrap().clone();
    assert!(refused && said.contains("nothing plays here"), "{said}");
}

mod any_hand {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Do {
        /// Press, move over some places and let go, with these keys held.
        Drag(Vec<(f32, f32)>, u8, bool),
        Click(f32, f32, u8, bool),
        Key(u8),
        Tool(u8, u8, bool),
        View(f64, f64),
        Line(u8, u8, f64, i64),
        /// A stretch chosen in a lane, then pulled about where its handles
        /// may be: how far along it, how high, how far, and with which keys.
        Pull(i64, i64, f32, f32, f32, f32, u8),
        /// The clipboard, and a snapshot.
        Edit(u8),
        /// The song changed under a held button.
        Under(f32, f32, u8),
    }

    fn step() -> impl Strategy<Value = Do> {
        let at = || (0.1f32..1.0, 0.0f32..1.0);
        prop_oneof![
            6 => (proptest::collection::vec(at(), 2..8), 0u8..4, any::<bool>())
                .prop_map(|(p, m, w)| Do::Drag(p, m, w)),
            4 => (at(), 0u8..4, any::<bool>()).prop_map(|((x, y), m, r)| Do::Click(x, y, m, r)),
            2 => (0u8..8).prop_map(Do::Key),
            2 => (0u8..5, 0u8..8, any::<bool>()).prop_map(|(t, s, g)| Do::Tool(t, s, g)),
            1 => (0.01f64..50_000.0, -1e6f64..1e8).prop_map(|(z, o)| Do::View(z, o)),
            5 => (0u8..20, 0u8..6, prop_oneof![-2.0f64..2.0, Just(f64::NAN), Just(1e300)], 0i64..40)
                .prop_map(|(w, s, v, at)| Do::Line(w, s, v, at)),
            4 => (0i64..500_000, 1i64..500_000, prop::sample::select(vec![0.0f32, 0.5, 1.0, 0.3]), 0.0f32..1.0, -400.0f32..400.0, -40.0f32..40.0, 0u8..8)
                .prop_map(|(a, l, x, y, dx, dy, m)| Do::Pull(a, l, x, y, dx, dy, m)),
            3 => (0u8..4).prop_map(Do::Edit),
            1 => (at(), 0u8..20).prop_map(|((x, y), w)| Do::Under(x, y, w)),
        ]
    }

    fn line(what: u8, setting: u8, v: f64, at: i64) -> String {
        let s = ["fader", "pan", "mute", "1.ratio", "send:Room", "1.knee"][setting as usize % 6];
        let strip = ["Vox", "Gtr", "master"][at as usize % 3];
        match what {
            0..=2 => format!("auto.draw {strip} {s} {}g={v}", at * 700_000),
            3 => format!(
                "auto.draw {strip} {s} {}g=0:stairs9:80,{}g=1:slow:-100",
                at * 9_000,
                at * 990_000 + 1
            ),
            4 => format!("auto.remove {strip} {s}"),
            5 => format!("auto.on {strip} {s}"),
            6 => format!("auto.point {strip} {s} all --value {v}"),
            7 => format!("insert.remove {strip} 1"),
            8 => format!("insert.add {strip} compressor"),
            9 => format!("song.tempo {}", 40 + at * 4),
            10 | 11 => "undo".into(),
            12 => "redo".into(),
            13 => format!("track.delete {strip}"),
            14 => format!("auto.lanes {strip}"),
            15 => format!(
                "auto.fill {strip} {s} {v} --from {}g --to {}g",
                at * 800_000,
                at * 800_000 + 9_000_000
            ),
            16 => format!(
                "auto.move {strip} {s} --from {at}g --to {}g --at {}g",
                at + 40_000_000,
                at * 3_000_000
            ),
            17 => format!(
                "auto.copy {strip} {s} --from 0g --to 90000000g --at {}g --on Gtr --for pan",
                at * 9_000_000
            ),
            18 => format!("auto.transform {strip} {s} all --scale {v} --tilt 20"),
            _ => format!("fader.set {strip} {v}"),
        }
    }

    /// Everything a lane promises, whatever was done.
    fn sound(h: &Hand) {
        for n in h.app.view.strips() {
            for l in &n.lanes {
                assert!(l.points.len() <= bl_model::MAX_LANE_POINTS);
                assert!(l.points.windows(2).all(|w| w[0].at < w[1].at), "{}", l.id);
                for p in l.points.iter() {
                    assert!(
                        p.at >= 0 && p.value.is_finite() && p.bend.abs() <= 1.0,
                        "{p:?}"
                    );
                }
                let v = l.now(&h.app.view.tempo, h.app.edit.cursor as f64);
                // A fader all the way down is silent: minus infinity.
                assert!(!v.is_nan() && v < f64::INFINITY, "{}: {v}", l.id);
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(
            // Every step is a frame or more: the nightly gives it 1,000.
            std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(24)
        ))]

        #[test]
        fn any_hand_in_the_lanes_leaves_a_song_that_draws_and_saves(
            steps in proptest::collection::vec(step(), 1..30)
        ) {
            let mut h = window(&[
                "track.add aux Room", "send.set Vox Room -9", "insert.add Vox compressor",
                "auto.draw Vox fader 1.1=-6,2.1=0:s-curve,3.1=-20:stairs", "auto.draw Vox 1.ratio 1.1=2,3.1=9",
                "auto.lanes Vox on", "auto.lanes master on",
            ]);
            let area = |x: f32, y: f32| pos2(x * 1280.0, 60.0 + y * 700.0);
            let held = |m: u8| Modifiers { alt: m & 1 > 0, shift: m & 2 > 0, command: m & 4 > 0, ..Modifiers::NONE };
            let button = |pos, button, pressed, m| Event::PointerButton { pos, button, pressed, modifiers: held(m) };
            use PointerButton::{Primary, Secondary};
            for s in steps {
                match s {
                    Do::Drag(path, m, off) => {
                        let (x, y) = path[0];
                        h.step(vec![Event::ModifiersChanged(held(m)), Event::PointerMoved(area(x, y))]);
                        h.step(vec![button(area(x, y), Primary, true, m)]);
                        let mut last = area(x, y);
                        for (x, y) in &path[1..] {
                            last = area(*x, *y) - egui::vec2(if off { 400.0 } else { 0.0 }, 0.0);
                            h.step(vec![Event::PointerMoved(last)]);
                        }
                        h.step(vec![button(last, Primary, false, m)]);
                        h.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
                        prop_assert!(!h.app.edit.auto.busy());
                    }
                    Do::Click(x, y, m, right) => {
                        let which = if right { Secondary } else { Primary };
                        h.step(vec![Event::ModifiersChanged(held(m)), Event::PointerMoved(area(x, y))]);
                        h.step(vec![button(area(x, y), which, true, m)]);
                        h.step(vec![button(area(x, y), which, false, m)]);
                        h.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
                    }
                    Do::Key(k) => h.tap([Key::Delete, Key::Escape, Key::T, Key::ArrowDown, Key::X, Key::D, Key::E, Key::Backspace][k as usize]),
                    Do::Tool(t, shape, grid) => {
                        h.app.edit.tool = bl_edit::Tool::ALL[t as usize];
                        h.app.edit.auto.draws = LineShape::ALL.get(shape as usize).copied();
                        h.app.edit.mode = if grid { bl_edit::EditMode::Grid } else { bl_edit::EditMode::Slip };
                    }
                    Do::View(zoom, origin) => h.app.edit.timeline = bl_edit::Timeline::new(origin, zoom),
                    Do::Line(w, s, v, at) => {
                        h.app.run(&mut h.song, &line(w, s, v, at), 0);
                        h.step(vec![]);
                    }
                    Do::Pull(from, long, x, y, dx, dy, m) => {
                        let Some(l) = h.app.edit.auto.shown.first().copied() else { continue };
                        let n = crate::auto_lanes::strip(&h.app.view, l.node);
                        let Some(lane) = n.lanes.get(l.lane) else { continue };
                        let id = n.id.clone();
                        h.app.edit.auto.chosen = Some((id.clone(), lane.id.clone()));
                        let to = from + long;
                        h.app.edit.range = Some(crate::edit::TimeRange { from, to, first: id.clone(), last: id });
                        h.step(vec![]);
                        let left = h.app.edit.lanes.left() + h.app.edit.timeline.x_of((from as f64) + x as f64 * long as f64) as f32;
                        let at = pos2(left, l.rect.top() + y * l.rect.height());
                        h.step(vec![Event::ModifiersChanged(held(m)), Event::PointerMoved(at)]);
                        h.step(vec![button(at, Primary, true, m)]);
                        h.step(vec![Event::PointerMoved(at + egui::vec2(dx, dy) * 0.5)]);
                        h.step(vec![Event::PointerMoved(at + egui::vec2(dx, dy))]);
                        h.step(vec![button(at + egui::vec2(dx, dy), Primary, false, m)]);
                        h.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
                        prop_assert!(!h.app.edit.auto.busy());
                    }
                    Do::Edit(k) => {
                        let e = [Event::Copy, Event::Cut, Event::Paste("x".into()), Event::Copy][k as usize].clone();
                        if k == 3 {
                            h.app.run(&mut h.song, "auto.snapshot", 0);
                        }
                        h.step(vec![e]);
                        h.step(vec![]);
                    }
                    Do::Under(x, y, w) => {
                        h.step(vec![Event::PointerMoved(area(x, y))]);
                        h.step(vec![button(area(x, y), Primary, true, 0)]);
                        h.step(vec![Event::PointerMoved(area(x, y) + egui::vec2(30.0, 9.0))]);
                        h.app.run(&mut h.song, &line(w, 0, 0.5, 3), 0);
                        h.step(vec![Event::PointerMoved(area(x, y) + egui::vec2(50.0, -9.0))]);
                        h.step(vec![button(area(x, y), Primary, false, 0)]);
                    }
                }
                sound(&h);
            }
            let again = Session::load(&h.song.save().unwrap()).unwrap();
            let lanes = |s: &Session| {
                let v = s.view();
                v.strips().map(|n| n.lanes.clone()).collect::<Vec<_>>()
            };
            prop_assert_eq!(lanes(&again), lanes(&h.song));
        }
    }
}
