//! Getting around, through the window as a hand does it: zoom by control,
//! key and menu, track order by header and by strip, and heights by edges.

use super::menus::Do;
use super::*;
use bl_edit::Action;
use bl_web::Session;
use egui::{pos2, Event, Key, Modifiers, PointerButton, Pos2};

pub(super) struct Hand {
    pub app: App,
    pub song: Session,
    ctx: egui::Context,
    pub size: egui::Vec2,
    shapes: Vec<egui::epaint::ClippedShape>,
    /// Until the next frame, in seconds.
    dt: f32,
}

const CMD: Modifiers = Modifiers {
    alt: false,
    ctrl: true,
    shift: false,
    mac_cmd: false,
    command: true,
};

impl Hand {
    pub fn new(lines: &[&str]) -> Hand {
        let mut song = Session::demo().unwrap();
        for l in lines {
            song.run(l, 0).unwrap();
        }
        let mut h = Hand {
            app: App::new(&song),
            song,
            ctx: egui::Context::default(),
            size: vec2(1280.0, 800.0),
            shapes: Vec::new(),
            dt: 1.0 / 60.0,
        };
        h.app.low_tracks(crate::heights::ROW);
        for _ in 0..3 {
            h.step(vec![]);
        }
        h
    }

    pub fn step(&mut self, events: Vec<Event>) {
        self.held(events, Modifiers::NONE);
    }

    pub fn held(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            predicted_dt: self.dt,
            ..Default::default()
        };
        let mut out = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, 0, &mut self.song));
        out.textures_delta.clear();
        self.shapes = out.shapes;
    }

    /// Long enough for everything to come to rest.
    pub fn rest(&mut self) {
        self.dt = 0.5;
        for _ in 0..4 {
            self.step(vec![]);
        }
        self.dt = 1.0 / 60.0;
        self.step(vec![]);
    }

    /// Is anything in the last frame in just this colour?
    pub fn paints(&self, c: egui::Color32) -> bool {
        let prims = self.ctx.tessellate(self.shapes.clone(), 1.0);
        prims.iter().any(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) => m.vertices.iter().any(|v| v.color == c),
            _ => false,
        })
    }

    /// What egui itself takes for a pane's colour.
    pub fn pane_colour(&self) -> egui::Color32 {
        self.ctx.global_style().visuals.panel_fill
    }

    pub fn to(&mut self, p: Pos2) {
        self.step(vec![Event::PointerMoved(p)]);
    }

    pub fn button(&mut self, pos: Pos2, pressed: bool) {
        self.step(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    pub fn click(&mut self, p: Pos2) {
        self.to(p);
        self.button(p, true);
        self.button(p, false);
    }

    pub fn double(&mut self, p: Pos2) {
        self.click(p);
        self.click(p);
        self.step(vec![]);
    }

    /// Pressed at `from` and moved to `to`, still held.
    pub fn pull(&mut self, from: Pos2, to: Pos2) {
        self.to(from);
        self.button(from, true);
        for k in 1..=4 {
            self.to(from + (to - from) * (k as f32 / 4.0));
        }
    }

    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.pull(from, to);
        self.button(to, false);
        self.step(vec![]);
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.held(vec![event(true)], modifiers);
        self.held(vec![event(false)], Modifiers::NONE);
    }

    pub fn wheel(&mut self, at: Pos2, y: f32, modifiers: Modifiers) {
        self.to(at);
        let turned = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, y),
            modifiers,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        };
        self.held(vec![turned], modifiers);
        for _ in 0..30 {
            self.held(vec![], modifiers); // egui smooths it
        }
        self.step(vec![]);
    }

    pub fn id(&self, name: &str) -> String {
        let n = self.app.view.nodes.iter().find(|n| n.name == name);
        n.unwrap_or_else(|| panic!("no track {name}")).id.clone()
    }

    pub fn row(&self, name: &str) -> Rect {
        let id = self.id(name);
        let r = self.app.edit.rows.iter().find(|r| r.0 == id);
        r.unwrap_or_else(|| panic!("{name} isn't on screen")).1
    }

    /// In a header, clear of its buttons, this share of the way down.
    pub fn head(&self, name: &str, share: f32) -> Pos2 {
        let r = self.row(name);
        pos2(r.left() + 100.0, r.top() + r.height() * share)
    }

    pub fn order(&self) -> Vec<(String, usize)> {
        let nodes = &self.app.view.nodes;
        nodes.iter().map(|n| (n.name.clone(), n.depth)).collect()
    }

    /// What the view shows: the zoom, the scroll and every height.
    pub fn seen(&self) -> Vec<f64> {
        let e = &self.app.edit;
        let mut all = vec![e.timeline.origin, e.timeline.samples_per_px];
        all.push(f64::from(e.scroll_y));
        let nodes = &self.app.view.nodes;
        all.extend(nodes.iter().map(|n| f64::from(e.height_of(&n.id))));
        all
    }

    /// The middle of one part of a zoom control.
    pub fn control(&self, height: bool, part: i32) -> Pos2 {
        let e = &self.app.edit;
        let right = e.lanes.left() - 12.0;
        let one = (crate::zoom::WIDE - 4.0) / 2.0;
        let left = right - crate::zoom::WIDE + if height { one + 4.0 } else { 0.0 };
        let x = left + one / 2.0 + part as f32 * (one / 2.0 - 8.0);
        pos2(x, e.lanes.top() + e.ruler / 2.0)
    }

    pub fn choose(&mut self, a: Action) {
        self.app.choose(Do::Key(a));
        self.step(vec![]);
    }

    /// The words on screen and where they are.
    pub fn words(&mut self) -> Vec<(String, Rect)> {
        self.step(vec![]);
        fn texts(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match s {
                egui::Shape::Text(t) => {
                    let r = Rect::from_min_size(t.pos, t.galley.size());
                    if clip.intersects(r) {
                        out.push((t.galley.text().to_owned(), r));
                    }
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, out)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        for c in &self.shapes {
            texts(&c.shape, c.clip_rect, &mut all);
        }
        all
    }
}

fn close(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| (x - y).abs() <= 0.01 * (1.0 + x.abs() * 1e-3))
}

#[test]
fn control_key_and_menu_item_lead_to_the_same_view() {
    for (action, key, height, part) in [
        (Action::ZoomIn, Key::Plus, false, 1),
        (Action::ZoomOut, Key::Minus, false, -1),
        (Action::TallerTracks, Key::ArrowDown, true, 1),
        (Action::ShorterTracks, Key::ArrowUp, true, -1),
    ] {
        for preset in bl_edit::Preset::ALL {
            let start = || {
                let mut h = Hand::new(&[]);
                h.app.edit.keymap.preset = preset;
                h.app.edit.timeline = bl_edit::Timeline::new(48_000.0, 200.0);
                h.app.edit.scroll_y = 60.0;
                h.to(pos2(4.0, 4.0));
                h
            };
            let before = start().seen();
            let mut by_control = start();
            by_control.click(by_control.control(height, part));
            let mut by_key = start();
            by_key.key(key, CMD);
            let mut by_menu = start();
            by_menu.choose(action);
            let all = [by_control.seen(), by_key.seen(), by_menu.seen()];
            assert!(!close(&all[0], &before), "{action:?} does nothing");
            assert!(close(&all[0], &all[1]), "{action:?}: {all:?}");
            assert!(close(&all[0], &all[2]), "{action:?}: {all:?}");
        }
    }
    // Fitting: the middle of a control, a key and a menu item.
    let start = || {
        let mut h = Hand::new(&[]);
        h.app.edit.timeline = bl_edit::Timeline::new(48_000.0, 20.0);
        h.app.edit.set_tall(2.0);
        h.step(vec![]);
        h
    };
    let mut a = start();
    a.double(a.control(true, 0));
    let mut b = start();
    b.key(Key::F, Modifiers::ALT);
    let mut c = start();
    c.choose(Action::FitTracks);
    assert!(close(&a.seen(), &b.seen()) && close(&a.seen(), &c.seen()));
    let e = &a.app.edit;
    let all: f32 = a.app.view.nodes.iter().map(|n| e.height_of(&n.id)).sum();
    assert!(
        all <= e
            .window_height
            .max(all.min(32.0 * a.app.view.nodes.len() as f32))
            + 1.0
    );
    let mut a = start();
    a.double(a.control(false, 0));
    let mut b = start();
    b.key(Key::Z, Modifiers::SHIFT);
    let mut c = start();
    c.choose(Action::ZoomToFit);
    assert!(close(&a.seen(), &b.seen()) && close(&a.seen(), &c.seen()));
    assert!(a.app.edit.timeline.origin == 0.0);
    b.key(Key::Num0, Modifiers::ALT);
    assert_eq!(b.app.edit.tall, 1.0);
}

#[test]
fn dragging_a_control_zooms_and_dragging_back_puts_it_back() {
    let mut h = Hand::new(&[]);
    h.app.edit.timeline = bl_edit::Timeline::new(480_000.0, 200.0);
    h.step(vec![]);
    let before = h.seen();
    let at = h.control(false, 0);
    h.drag(at, at + vec2(120.0, 0.0));
    assert!(h.app.edit.timeline.samples_per_px < 60.0);
    h.drag(at, at - vec2(120.0, 0.0));
    let near = |a: f64, b: f64| (a - b).abs() <= 2.0 * 200.0;
    assert!(near(h.seen()[0], before[0]) && (h.seen()[1] - before[1]).abs() < 0.5);
    let row = h.app.edit.height_of("any");
    let at = h.control(true, 1);
    // Out over the song and on: it's still the control that's held.
    h.drag(at, at + vec2(300.0, 40.0));
    assert!(h.app.edit.height_of("any") > row * 1.4);
    assert_eq!(h.app.edit.selected_clip, None);
    assert!(h.app.order.is_none());
}

#[test]
fn what_the_pointer_is_on_stays_there_by_wheel_and_key() {
    let more: Vec<String> = (0..30).map(|k| format!("track.add audio T{k}")).collect();
    let more: Vec<&str> = more.iter().map(String::as_str).collect();
    let mut h = Hand::new(&more);
    h.app.edit.timeline = bl_edit::Timeline::new(960_000.0, 200.0);
    h.app.edit.scroll_y = 500.0;
    h.app.edit.selected_track = None;
    h.step(vec![]);
    let at = pos2(
        h.app.edit.lanes.left() + 333.0,
        h.app.edit.lanes.top() + 280.0,
    );
    h.to(at);
    let on = |h: &Hand| {
        let e = &h.app.edit;
        let (id, r) = e
            .rows
            .iter()
            .find(|r| r.1.y_range().contains(at.y))
            .unwrap();
        let sample = e.timeline.sample_at(f64::from(at.x - e.lanes.left()));
        (sample, id.clone(), (at.y - r.top()) / r.height())
    };
    let stays = |h: &Hand, was: &(f64, String, f32), how: &str| {
        let now = on(h);
        let e = &h.app.edit;
        let px = (now.0 - was.0) / e.timeline.samples_per_px;
        assert!(px.abs() < 1.0, "{how}: {px} px along");
        assert_eq!(now.1, was.1, "{how}");
        let r = e.rows.iter().find(|r| r.0 == was.1).unwrap().1;
        assert!((now.2 - was.2).abs() * r.height() < 1.0, "{how}: down");
    };
    let was = on(&h);
    let tall = h.app.edit.tall;
    h.wheel(at, 120.0, CMD);
    stays(&h, &was, "wheel in");
    h.wheel(at, 80.0, Modifiers::ALT);
    assert!(h.app.edit.tall > tall * 1.2);
    stays(&h, &was, "alt+wheel");
    for (key, how) in [
        (Key::Plus, "time in"),
        (Key::ArrowDown, "taller"),
        (Key::Minus, "time out"),
        (Key::Minus, "time out again"),
        (Key::ArrowUp, "shorter"),
        (Key::ArrowUp, "shorter again"),
    ] {
        h.key(key, CMD);
        stays(&h, &was, how);
    }
    // With a track selected, Alt+wheel is its own.
    let id = h.app.view.nodes[4].id.clone();
    h.app.edit.selected_track = Some(id.clone());
    let (tall, other) = (h.app.edit.tall, h.app.edit.height_of("other"));
    let own = h.app.edit.height_of(&id);
    h.wheel(at, 80.0, Modifiers::ALT);
    assert!(h.app.edit.height_of(&id) > own * 1.2);
    assert_eq!(
        (h.app.edit.tall, h.app.edit.height_of("other")),
        (tall, other)
    );
}

#[test]
fn zoom_to_selection_fills_the_window_both_ways() {
    let mut h = Hand::new(&[]);
    h.app
        .run(&mut h.song, "select.range 3.1 5.1 --tracks \"Kick In\"", 0);
    assert!(h.app.edit.range.is_some(), "{:?}", h.app.answer);
    h.key(Key::Z, Modifiers::NONE);
    let e = &h.app.edit;
    let r = e.range.clone().unwrap();
    let x = |s: i64| e.timeline.x_of(s as f64);
    let wide = f64::from(e.lanes.width());
    assert!(x(r.from) >= -1.0 && x(r.to) <= wide + 1.0 && x(r.to) - x(r.from) > wide * 0.8);
    let row = h.row("Kick In");
    assert_eq!(row.height(), crate::edit::ROW_MAX.min(e.window_height));
    assert!(row.top() >= e.lanes.top() + e.ruler - 1.0 && row.bottom() <= e.lanes.bottom() + 1.0);
}

/// The song as `track.move` makes it.
fn moved(line: &str) -> Vec<(String, usize)> {
    let mut h = Hand::new(&[]);
    h.app.run(&mut h.song, line, 0);
    assert!(!h.app.answer.as_ref().unwrap().1, "{:?}", h.app.answer);
    h.order()
}

#[test]
fn a_track_dragged_by_its_header_goes_where_track_move_puts_it() {
    let mut h = Hand::new(&[]);
    h.app.edit.row_height = 34.0;
    h.step(vec![]);
    let start = h.order();
    let stack = h.app.view.nodes.iter().position(super::is_stack).unwrap();
    let stack = h.app.view.nodes[stack].clone();
    let kids: Vec<_> = h
        .app
        .view
        .nodes
        .iter()
        .filter(|n| n.path.starts_with(&format!("{}/", stack.path)))
        .cloned()
        .collect();
    let out = h
        .app
        .view
        .nodes
        .iter()
        .rfind(|n| n.depth == 0 && !is_stack(n));
    let out = out.unwrap().clone();
    let into = stack.name.as_str();
    // Into the stack, by its middle.
    let (from, to) = (h.head(&out.name, 0.3), h.head(into, 0.5));
    h.drag(from, to);
    let want = moved(&format!("track.move \"{}\" --in \"{into}\"", out.name));
    assert_eq!(h.order(), want);
    assert_eq!(h.app.edit.selected_track, Some(out.id.clone()));
    // Out again and to the very top.
    let (from, to) = (h.head(&out.name, 0.3), h.head(&h.order()[0].0.clone(), 0.1));
    h.drag(from, to);
    let want = moved(&format!("track.move \"{}\" --top --at 0", out.name));
    assert_eq!(h.order(), want);
    // Each is one step back.
    h.key(Key::Z, CMD);
    h.key(Key::Z, CMD);
    assert_eq!(h.order(), start);
    // Between two tracks of the stack.
    let (from, to) = (h.head(&out.name, 0.3), h.head(&kids[0].name, 0.8));
    h.drag(from, to);
    let want = moved(&format!(
        "track.move \"{}\" --in \"{into}\" --at 1",
        out.name
    ));
    assert_eq!(h.order(), want);
    h.key(Key::Z, CMD);
    assert_eq!(h.order(), start);
}

#[test]
fn a_strip_dragged_in_the_mixer_goes_there_too() {
    let mut h = Hand::new(&[]);
    h.app.tab = View::Mixer;
    h.size = vec2(2400.0, 900.0);
    h.step(vec![]);
    let start = h.order();
    let names: Vec<String> = start.iter().map(|n| n.0.clone()).collect();
    let find = |h: &mut Hand, name: &str| {
        let e = strips(h);
        e.into_iter().find(|s| s.0 == name).unwrap().1
    };
    let (a, b) = (names[names.len() - 1].clone(), names[1].clone());
    let from = find(&mut h, &a);
    let to = find(&mut h, &b);
    // By a bare part of the strip: its bottom edge.
    let grab = pos2(from.center().x, from.bottom() - 3.0);
    h.pull(grab, pos2(to.left() + 4.0, to.center().y));
    let place = h.app.order.as_ref().and_then(|o| o.place).unwrap();
    let mut other = Hand::new(&[]);
    let nodes = other.app.view.nodes.clone();
    let line = crate::order::command(&nodes, nodes.len() - 1, &place);
    h.button(pos2(to.left() + 4.0, to.center().y), false);
    h.step(vec![]);
    other.app.run(&mut other.song, &line, 0);
    assert_eq!(h.order(), other.order());
    assert_ne!(h.order(), start);
    h.key(Key::Z, CMD);
    assert_eq!(h.order(), start);
    // On the master: nowhere.
    let master = pos2(2400.0 - 60.0, 400.0);
    h.drag(grab, master);
    assert_eq!(h.order(), start);
}

/// Where each strip is, by its name.
fn strips(h: &mut Hand) -> Vec<(String, Rect)> {
    h.step(vec![]);
    let nodes = &h.app.view.nodes;
    let named = |(id, r): &(String, Rect)| {
        let n = nodes.iter().find(|n| n.id == *id)?;
        Some((n.name.clone(), *r))
    };
    h.app.strip_hits.iter().filter_map(named).collect()
}

#[test]
fn escape_and_nowhere_change_nothing() {
    let mut h = Hand::new(&[]);
    h.app.edit.row_height = 34.0;
    h.step(vec![]);
    let (start, line) = (h.order(), h.app.answer.clone());
    let last = h.order().last().unwrap().0.clone();
    let from = h.head(&last, 0.3);
    let top = h.head(&start[0].0, 0.1);
    h.pull(from, top);
    assert!(h.app.order.as_ref().unwrap().place.is_some());
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.order.is_none());
    h.to(top + vec2(3.0, 3.0));
    h.button(top, false);
    h.step(vec![]);
    assert_eq!(h.order(), start);
    let master = pos2(from.x, h.app.edit.lanes.bottom() + 20.0);
    for to in [
        master,
        pos2(-50.0, 300.0),
        pos2(500.0, 9_000.0),
        pos2(700.0, 10.0),
        from + vec2(0.0, 5.0),
    ] {
        h.drag(from, to);
        assert_eq!(h.order(), start, "let go at {to:?}");
        assert!(h.app.order.is_none());
    }
    assert_eq!(h.app.answer, line, "no command ran");
    // A stack on itself, and on a track of its own.
    let stack = h.app.view.nodes.iter().find(|n| is_stack(n)).unwrap();
    let (name, path) = (stack.name.clone(), format!("{}/", stack.path));
    let kid = h.app.view.nodes.iter().find(|n| n.path.starts_with(&path));
    let kid = kid.unwrap().name.clone();
    let from = h.head(&name, 0.5);
    for to in [h.head(&name, 0.8), h.head(&kid, 0.1), h.head(&kid, 0.9)] {
        h.drag(from, to);
        assert_eq!(h.order(), start);
    }
}

#[test]
fn the_song_can_change_under_the_hand() {
    let mut h = Hand::new(&[]);
    h.app.edit.row_height = 34.0;
    h.step(vec![]);
    let last = h.order().last().unwrap().0.clone();
    let (from, to) = (h.head(&last, 0.3), h.head(&h.order()[0].0.clone(), 0.1));
    // Renamed: it still lands.
    h.pull(from, to);
    h.app
        .run(&mut h.song, &format!("track.rename \"{last}\" New"), 0);
    h.step(vec![]);
    h.button(to, false);
    h.step(vec![]);
    assert_eq!(h.order()[0].0, "New");
    // An undo while it's held: it lands from where it is then.
    let from = h.head("New", 0.3);
    let to = h.head(&h.order()[3].0.clone(), 0.9);
    h.pull(from, to);
    h.key(Key::Z, CMD);
    let place = h.app.order.as_ref().unwrap().place;
    h.button(to, false);
    h.step(vec![]);
    assert!(place.is_some());
    assert!(h.app.order.is_none());
    // Moved by someone else, then deleted: said, and nothing done.
    let last = h.order().last().unwrap().0.clone();
    let from = h.head(&last, 0.3);
    h.pull(from, to);
    h.app.run(
        &mut h.song,
        &format!("track.move \"{last}\" --top --at 0"),
        0,
    );
    h.step(vec![]);
    h.app
        .run(&mut h.song, &format!("track.delete \"{last}\""), 0);
    let now = h.order();
    h.step(vec![]);
    assert!(h.app.order.is_none());
    assert!(h.app.answer.as_ref().unwrap().0.contains("gone"));
    h.button(to, false);
    h.step(vec![]);
    assert_eq!(h.order(), now);
}

#[test]
fn a_held_track_scrolls_the_song_at_the_edges() {
    let more: Vec<String> = (0..40).map(|k| format!("track.add audio T{k}")).collect();
    let more: Vec<&str> = more.iter().map(String::as_str).collect();
    let mut h = Hand::new(&more);
    let from = h.head("Kick In", 0.3);
    let edge = pos2(from.x, h.app.edit.lanes.bottom() - 3.0);
    h.pull(from, edge);
    for _ in 0..400 {
        h.step(vec![]);
    }
    assert!(
        h.row("T39").bottom() <= h.app.edit.lanes.bottom() + 1.0,
        "it got to the end"
    );
    h.button(edge, false);
    h.step(vec![]);
    let at = |h: &Hand, n: &str| h.order().iter().position(|x| x.0 == n).unwrap();
    assert!(at(&h, "Kick In") > at(&h, "T37"));
    assert_eq!(h.order().len(), Hand::new(&more).order().len());
    // By key it stays in sight.
    for _ in 0..60 {
        h.key(Key::ArrowUp, Modifiers::ALT);
        let r = h.row("Kick In");
        assert!(r.top() >= h.app.edit.lanes.top() + h.app.edit.ruler - 1.0);
    }
    assert_eq!(at(&h, "Kick In"), 0);
}

#[test]
fn lanes_are_sized_by_their_edges_and_kept() {
    let mut h = Hand::new(&["auto.add \"Kick In\" pan"]);
    let id = h.id("Kick In");
    h.app.edit.auto.open.insert(id.clone());
    h.app.edit.auto.open.insert(MASTER.into());
    h.step(vec![]);
    let lane = |h: &Hand, strip: &str| {
        let n = h.app.view.strips().position(|n| n.id == strip).unwrap();
        let of = if strip == MASTER {
            h.app.view.nodes.len()
        } else {
            n
        };
        let l = h.app.edit.auto.shown.iter().find(|l| l.node == of);
        l.unwrap().rect
    };
    let was = lane(&h, &id);
    let edge = |r: Rect| pos2(r.left() + 60.0, r.bottom() - 2.0);
    h.drag(edge(was), edge(was) + vec2(0.0, 31.0));
    assert_eq!(lane(&h, &id).height(), 80.0, "on a standard height");
    h.drag(edge(lane(&h, &id)), edge(lane(&h, &id)) + vec2(0.0, 18.0));
    assert_eq!(lane(&h, &id).height(), 98.0);
    // It grows along with the tracks, and is there next time.
    h.key(Key::ArrowDown, CMD);
    assert!((lane(&h, &id).height() - 98.0 * crate::heights::STEP).abs() < 0.1);
    let mut next = App::new(&h.song);
    next.apply_prefs(&h.app.prefs());
    assert_eq!(next.prefs(), h.app.prefs());
    assert!(
        (next
            .edit
            .lane_height(crate::heights::LaneKind::Auto, &id, "pan")
            - 122.5)
            .abs()
            < 0.1
    );
    h.key(Key::ArrowUp, CMD);
    h.double(edge(lane(&h, &id)));
    assert_eq!(lane(&h, &id).height(), was.height());
    // A track's own edge isn't its header: it isn't picked up by it.
    let row = h.row("Kick In");
    let order = h.order();
    h.drag(edge(row), edge(row) + vec2(0.0, 60.0));
    assert_eq!(h.order(), order);
    assert!(h.row("Kick In").height() > row.height() + 50.0);
}

mod fuzz {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Step {
        Drag(f32, f32, f32, f32),
        Wheel(f32, f32, f32, u8),
        Key(u8, u8),
        Size(u8),
        Tab,
        Hold(f32, f32, f32, f32, u8),
        Fold(u8),
    }

    fn odd() -> impl Strategy<Value = f32> {
        prop_oneof![
            6 => -300.0f32..300.0,
            // The canvas lets nothing past this in (bl-canvas's `point`).
            1 => Just(99_999.0f32),
            1 => Just(-99_999.0f32),
        ]
    }

    fn step() -> impl Strategy<Value = Step> {
        let p = || 0.0f32..1.0;
        prop_oneof![
            4 => (p(), p(), p(), p()).prop_map(|(a, b, c, d)| Step::Drag(a, b, c, d)),
            2 => (p(), p(), odd(), 0u8..4).prop_map(|(a, b, c, d)| Step::Wheel(a, b, c, d)),
            3 => (0u8..12, 0u8..3).prop_map(|(k, m)| Step::Key(k, m)),
            1 => (0u8..6).prop_map(Step::Size),
            1 => Just(Step::Tab),
            2 => (p(), p(), p(), p(), 0u8..5).prop_map(|(a, b, c, d, e)| Step::Hold(a, b, c, d, e)),
            1 => any::<u8>().prop_map(Step::Fold),
        ]
    }

    fn names(v: &SongView) -> Vec<String> {
        let mut all: Vec<String> = v
            .nodes
            .iter()
            .flat_map(|n| {
                let clips = n.clips.iter().map(|c| c.id.clone());
                std::iter::once(n.id.clone()).chain(clips)
            })
            .collect();
        all.sort();
        all
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(
            std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(24)
        ))]

        #[test]
        fn no_drag_or_zoom_loses_a_track_or_a_clip(steps in proptest::collection::vec(step(), 1..20)) {
            let mut h = Hand::new(&[]);
            let start = (names(&h.app.view), h.order());
            for s in steps {
                let at = |h: &Hand, x: f32, y: f32| pos2(x * h.size.x, y * h.size.y);
                match s {
                    // From the headers or the strips, mostly.
                    Step::Drag(a, b, c, d) => {
                        let (from, to) = (at(&h, 0.18 + a * 0.3, 0.1 + b * 0.8), at(&h, c, d));
                        h.drag(from, to);
                    }
                    Step::Hold(a, b, c, d, what) => {
                        let (from, to) = (at(&h, 0.18 + a * 0.3, 0.1 + b * 0.8), at(&h, c, d));
                        h.pull(from, to);
                        let line = match what {
                            // Not into how the song itself was made.
                            0 if h.order() != start.1 => "undo",
                            1 => "redo",
                            2 => "track.move \"Kick In\" --top --at 1",
                            _ => "track.rename \"Kick In\" \"Kick In\"",
                        };
                        h.app.run(&mut h.song, line, 0);
                        h.button(to, false);
                    }
                    Step::Wheel(x, y, by, m) => {
                        let m = [Modifiers::NONE, Modifiers::ALT, CMD, Modifiers::SHIFT][usize::from(m)];
                        h.to(at(&h, x, y));
                        let turned = Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, by),
                            modifiers: m,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                        };
                        h.held(vec![turned], m);
                        h.held(vec![], m);
                    }
                    Step::Key(k, m) => {
                        let keys = [
                            Key::ArrowUp, Key::ArrowDown, Key::Plus, Key::Minus, Key::F, Key::Num0,
                            Key::Z, Key::Escape, Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown,
                        ];
                        let m = [Modifiers::ALT, CMD, Modifiers::NONE][usize::from(m)];
                        let k = keys[usize::from(k)];
                        if k != Key::Z || m != CMD || h.order() != start.1 {
                            h.key(k, m);
                        }
                    }
                    Step::Size(k) => {
                        let sizes = [(1.0, 1.0), (10_000.0, 700.0), (420.0, 300.0), (1280.0, 800.0), (900.0, 10_000.0), (1000.0, 640.0)];
                        let (x, y) = sizes[usize::from(k)];
                        h.size = vec2(x, y);
                        h.step(vec![]);
                    }
                    Step::Tab => {
                        h.app.tab = if h.app.tab == View::Tracks { View::Mixer } else { View::Tracks };
                        h.step(vec![]);
                    }
                    Step::Fold(k) => {
                        let i = usize::from(k) % h.app.view.nodes.len();
                        let id = h.app.view.nodes[i].id.clone();
                        if !h.app.edit.folded.remove(&id) {
                            h.app.edit.folded.insert(id);
                        }
                    }
                }
                let e = &h.app.edit;
                prop_assert!(e.tall.is_finite() && e.scroll_y.is_finite() && e.scroll_y >= 0.0);
                prop_assert!(e.row_height.is_finite() && e.timeline.samples_per_px.is_finite());
                prop_assert_eq!(&names(&h.app.view), &start.0, "something is gone");
            }
            h.step(vec![Event::PointerGone]);
            // Back by undoing: the same tracks in the same order.
            for _ in 0..200 {
                if h.order() == start.1 {
                    break;
                }
                h.app.run(&mut h.song, "undo", 0);
            }
            prop_assert_eq!(h.order(), start.1);
            // And what's kept opens the same.
            let mut next = App::new(&h.song);
            next.apply_prefs(&h.app.prefs());
            prop_assert_eq!(next.prefs(), h.app.prefs());
        }
    }
}

#[test]
fn the_toolbar_never_pushes_the_tracks_out_of_the_window() {
    let mut plain = Hand::new(&[]);
    let mut lanes = Hand::new(&["auto.draw \"Kick In\" pan 1.1=L60,1.3=R20"]);
    let vox = lanes.id("Kick In");
    lanes.app.edit.auto.open.insert(vox);
    for tool in bl_edit::Tool::ALL {
        lanes.app.edit.tool = tool;
        for width in (700..1700).step_by(50) {
            let right = |h: &mut Hand| {
                h.size.x = width as f32;
                h.rest();
                h.app.edit.lanes.right()
            };
            let (without, with) = (right(&mut plain), right(&mut lanes));
            assert!(with <= without + 0.5, "{width}: {with}, not {without}");
        }
    }
}
