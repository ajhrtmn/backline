//! A stretch of a lane: its box, whose handles push, scale and tilt the
//! points in it or carry it along the song, its menu, and what was cut or
//! copied from one.
//!
//! The middle goes up and down (every point as far) or sideways (all of it,
//! a copy with Ctrl). The top and bottom make what it does larger or
//! smaller, the other edge staying put. The sides tilt it: that end goes,
//! the other stays.

use super::*;
use bl_edit::writing::cuts::{patched, taken, Laid, Patch};
use bl_edit::writing::Reshape;
use bl_model::TempoMap;

/// How near a handle the pointer has to be.
const GRIP: f32 = 7.0;
/// The box is never lower than this, so its handles are apart.
const LOWEST: f32 = 22.0;
/// Narrower than this, it has only its middle.
const NARROW: f32 = 40.0;

/// What was cut or copied from a lane, with places from its start.
pub(crate) struct Copied {
    long: i64,
    travel: Travel,
    points: Vec<LanePoint>,
}

impl Copied {
    pub fn of(lane: &LaneView, (from, to): (i64, i64), map: &TempoMap) -> Option<Copied> {
        let travel = lane.travel?;
        if lane.points.is_empty() || to <= from {
            return None;
        }
        let laid = Laid::new(&lane.points, travel, 0.0, map);
        Some(Copied {
            long: to - from,
            travel,
            points: taken(&laid, (from, to), &travel),
        })
    }

    pub fn long(&self) -> i64 {
        self.long
    }

    /// As `auto.paste` takes it, for a setting with this control law.
    pub fn word(&self, law: &Travel, map: &TempoMap) -> String {
        let laid = Laid::new(&self.points, self.travel, 0.0, map);
        bl_commands::paste_word(self.long, taken(&laid, (0, self.long), law))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Handle {
    Middle,
    Top,
    Bottom,
    Left,
    Right,
}

/// What a drag of a handle has done so far.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pull {
    handle: Handle,
    /// The middle goes one way or the other, by how the drag began.
    along: Option<bool>,
    /// Frames, and a share of the travel.
    x: f64,
    y: f64,
    /// It leaves what was there.
    copy: bool,
}

/// The points of a stretch and the box round them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Boxed {
    /// Which knots: from, and one past the last.
    knots: (usize, usize),
    /// The lowest and highest along the travel.
    low: f64,
    high: f64,
    rect: Rect,
    /// The setting only steps: there's nothing to push, only to carry.
    stepped: bool,
}

/// All that a box's points depend on.
pub(super) type Known = ((Which, i64, i64), Option<(usize, usize, f64, f64)>);

impl Boxed {
    /// Where what a drag does is said.
    pub fn top(&self) -> Pos2 {
        self.rect.center_top()
    }

    pub fn handles(&self) -> impl Iterator<Item = (Handle, Pos2)> {
        let (r, c) = (self.rect, self.rect.center());
        let all = [
            (Handle::Middle, c),
            (Handle::Top, pos2(c.x, r.top())),
            (Handle::Bottom, pos2(c.x, r.bottom())),
            (Handle::Left, pos2(r.left(), c.y)),
            (Handle::Right, pos2(r.right(), c.y)),
        ];
        let few = self.stepped || r.width() < NARROW;
        all.into_iter().take(if few { 1 } else { 5 })
    }

    fn at(&self, p: Pos2) -> Option<Handle> {
        let far = |h: &(Handle, Pos2)| h.1.distance(p);
        let near = self.handles().filter(|h| far(h) <= GRIP);
        near.min_by(|a, b| far(a).total_cmp(&far(b))).map(|h| h.0)
    }
}

/// The stretch chosen in this lane, if one is.
pub(super) fn stretch<'a>(
    st: &'a EditState,
    n: &NodeView,
    lane: &LaneView,
) -> Option<&'a TimeRange> {
    let (s, l) = st.auto.chosen.as_ref()?;
    let r = st.range.as_ref()?;
    (*s == n.id && *l == lane.id && r.first == n.id).then_some(r)
}

/// The box round the chosen stretch's points. Which they are is worked out
/// again only when the stretch or the line has changed.
pub(super) fn boxed(
    st: &mut EditState,
    n: &NodeView,
    lane: &LaneView,
    curve: Option<&Curve>,
    a: &Axes,
) -> Option<Boxed> {
    let (from, to) = stretch(st, n, lane).map(|r| (r.from, r.to))?;
    let curve = curve?;
    let k = curve.knots();
    if st.tool == Tool::Pencil {
        return None;
    }
    let key = (curve.which(), from, to);
    let known = st.auto.boxed.take().filter(|b| b.0 == key).map(|b| b.1);
    let found = known.unwrap_or_else(|| {
        let first = k.partition_point(|k| k.frame < from as f64 - 0.5);
        let end = k.partition_point(|k| k.frame <= to as f64 + 0.5);
        let inside = k.get(first..end).filter(|k| !k.is_empty())?;
        let low = inside.iter().fold(1.0, |l: f64, k| l.min(k.pos));
        let high = inside.iter().fold(0.0, |h: f64, k| h.max(k.pos));
        Some((first, end, low, high))
    });
    st.auto.boxed = Some((key, found));
    let (first, end, low, high) = found?;
    let mut rect = Rect::from_x_y_ranges(a.x(from as f64)..=a.x(to as f64), a.y(high)..=a.y(low));
    let short = LOWEST - rect.height();
    if short > 0.0 {
        rect = rect.expand2(vec2(0.0, short / 2.0));
        let over = (rect.bottom() - a.body.bottom() + 2.0).max(0.0);
        let under = (a.body.top() + 2.0 - rect.top()).max(0.0);
        rect = rect.translate(vec2(0.0, under - over));
    }
    Some(Boxed {
        knots: (first, end),
        low,
        high,
        rect,
        stepped: lane.travel.is_none_or(|t| t.is_stepped()),
    })
}

/// What a press there takes hold of.
pub(super) fn grab(b: &Boxed, at: Pos2) -> Option<Pull> {
    let handle = b.at(at)?;
    Some(Pull {
        handle,
        along: match handle {
            Handle::Middle => b.stepped.then_some(true),
            _ => Some(false),
        },
        x: 0.0,
        y: 0.0,
        copy: false,
    })
}

impl Pull {
    pub fn by(&mut self, d: egui::Vec2, a: &Axes, slow: f64, copy: bool) {
        self.along.get_or_insert(d.x.abs() > d.y.abs());
        self.x += f64::from(d.x) * a.tl.samples_per_px;
        self.y -= f64::from(d.y / a.travel()) * slow;
        self.copy = copy;
    }

    fn carries(&self) -> bool {
        self.along == Some(true)
    }

    fn reshape(&self, b: &Boxed) -> Reshape {
        let y = self.y.clamp(-1.0, 1.0);
        let tall = b.high - b.low;
        let grown = |tall_now: f64, around: f64| Reshape {
            scale: (tall_now / tall).clamp(0.0, 100.0),
            around,
            ..Reshape::default()
        };
        let tilted = |tilt: f64| Reshape {
            offset: y / 2.0,
            tilt,
            ..Reshape::default()
        };
        match self.handle {
            Handle::Top if tall > 1e-3 => grown(tall + y, b.low),
            Handle::Bottom if tall > 1e-3 => grown(tall - y, b.high),
            Handle::Left => tilted(-y / 2.0),
            Handle::Right => tilted(y / 2.0),
            // All as high: there's nothing to grow.
            _ => Reshape {
                offset: y,
                ..Reshape::default()
            },
        }
    }

    /// Where the stretch lands when it's carried.
    fn lands(&self, view: &SongView, st: &EditState, r: &TimeRange, fine: bool) -> i64 {
        snapped(view, st, r.from as f64 + self.x, fine) as i64
    }

    /// The line as it will be.
    pub fn preview(
        &self,
        view: &SongView,
        st: &EditState,
        (n, lane): (&NodeView, &LaneView),
        b: &Boxed,
        fine: bool,
    ) -> Option<Curve> {
        let (map, travel) = (&*view.tempo, lane.travel?);
        if !self.carries() {
            let mut k = lane.curve(map)?.knots().to_vec();
            let inside = &mut k[b.knots.0..b.knots.1];
            let (first, last) = (inside.first()?.frame, inside.last()?.frame);
            let by = self.reshape(b);
            for k in inside {
                let along = (k.frame - first) / (last - first);
                k.pos = by.pos(k.pos, if last > first { along } else { 0.5 });
            }
            return Curve::new(travel, k);
        }
        let r = stretch(st, n, lane)?;
        let (from, to) = (map.grain_at(r.from), map.grain_at(r.to));
        let at = map.grain_at(self.lands(view, st, r, fine));
        let laid = Laid::new(&lane.points, travel, 0.0, map);
        let gone = Patch {
            from,
            to,
            of: None,
            by_time: false,
        };
        let new = Patch {
            from: at,
            to: at + (to - from),
            of: Some((&laid, from, to)),
            by_time: false,
        };
        let patches = if self.copy { &[new][..] } else { &[gone, new] };
        let mut points = lane.points.to_vec();
        for s in patched(&laid, patches) {
            points.retain(|p| p.at < s.from || p.at > s.to);
            let i = points.partition_point(|p| p.at < s.from);
            points.splice(i..i, s.points);
        }
        lanes::curve(&points, travel, map)
    }

    /// Let go: the command it comes to. A stretch that was carried is still
    /// the chosen one where it lands.
    pub fn done(
        &self,
        view: &SongView,
        st: &mut EditState,
        (n, lane): (&NodeView, &LaneView),
        b: &Boxed,
        fine: bool,
    ) -> Option<String> {
        let map = &view.tempo;
        let on = format!("{} {}", quote(whose(n)), lane.id);
        if self.carries() {
            let r = stretch(st, n, lane)?;
            let (from, to) = (map.grain_at(r.from), map.grain_at(r.to));
            let start = self.lands(view, st, r, fine);
            if start == r.from {
                return None;
            }
            let at = map.grain_at(start);
            let end = map.grain_sample(at + (to - from));
            if let Some(r) = &mut st.range {
                (r.from, r.to) = (start, end);
            }
            let verb = if self.copy { "copy" } else { "move" };
            return Some(format!(
                "auto.{verb} {on} --from {from}g --to {to}g --at {at}g"
            ));
        }
        let by = self.reshape(b);
        let inside = lane.points.get(b.knots.0..b.knots.1)?;
        let (first, last) = (inside.first()?, inside.last()?);
        let mut line = format!("auto.transform {on} {}g..{}g", first.at, last.at);
        let mut say = |what: &str, v: f64, still: f64| {
            if (v - still).abs() > 1e-6 {
                line += &format!(" --{what} {:.4}", v * 100.0);
                return true;
            }
            false
        };
        let mut any = say("offset", by.offset, 0.0);
        any |= say("tilt", by.tilt, 0.0);
        if say("scale", by.scale, 1.0) {
            any = true;
            let travel = lane.travel?;
            line += &format!(" --around {}", typed(&travel, travel.from_pos(by.around)));
        }
        any.then_some(line)
    }

    /// Where it's held now, and what to say there.
    pub fn said(&self, view: &SongView, st: &EditState, b: &Boxed, travel: &Travel) -> String {
        let text = |pos: f64| travel.text(travel.from_pos(pos));
        if self.carries() {
            let Some(r) = &st.range else {
                return String::new();
            };
            let at = self.lands(view, st, r, false);
            return crate::edit::grid(view, st.division)
                .bar_beat(at)
                .to_string();
        }
        let by = self.reshape(b);
        match self.handle {
            Handle::Middle => format!("highest {}", text(by.pos(b.high, 0.5))),
            Handle::Top => text(by.pos(b.high, 0.5)),
            Handle::Bottom => text(by.pos(b.low, 0.5)),
            Handle::Left | Handle::Right => format!("{:+.0}%", self.y.clamp(-1.0, 1.0) * 100.0),
        }
    }
}

/// The box and its handles.
pub(super) fn draw(p: &egui::Painter, t: &Theme, b: &Boxed, hot: Option<Handle>) {
    let edge = Stroke::new(1.0, t.accent.gamma_multiply(0.8));
    p.rect_stroke(b.rect, CornerRadius::ZERO, edge, egui::StrokeKind::Middle);
    for (h, at) in b.handles() {
        let on = hot == Some(h);
        let r = Rect::from_center_size(at, vec2(8.0, 8.0));
        let fill = if on { t.accent_bright } else { t.bg };
        p.rect_filled(r, CornerRadius::same(2), fill);
        let line = Stroke::new(1.5, t.accent_bright);
        p.rect_stroke(r, CornerRadius::same(2), line, egui::StrokeKind::Middle);
    }
}

pub(super) fn over(b: Option<&Boxed>, p: Option<Pos2>) -> Option<Handle> {
    b?.at(p?)
}

pub(super) fn cursor(h: Handle) -> egui::CursorIcon {
    match h {
        Handle::Middle => egui::CursorIcon::Move,
        _ => egui::CursorIcon::ResizeVertical,
    }
}

pub(super) fn hint(h: Handle, stepped: bool) -> &'static str {
    match h {
        Handle::Middle if stepped => "Drag along: move it",
        Handle::Middle => "Up or down: all of it. Along: move it (Ctrl: a copy)",
        Handle::Top | Handle::Bottom => "Make it larger or smaller",
        Handle::Left | Handle::Right => "Tilt: this end moves, the other stays",
    }
}

/// The part of a lane's menu about its chosen stretch and the clipboard.
pub(super) fn items(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &EditState,
    (n, lane): (&NodeView, &LaneView),
    at: Option<i64>,
    out: &mut Vec<String>,
) {
    let on = format!("{} {}", quote(whose(n)), lane.id);
    let mut item = |ui: &mut egui::Ui, word: &str, topic: &'static str, line: String| {
        if ui.button(word).explains(topic).clicked() {
            out.push(line);
            ui.close();
        }
    };
    let map = &view.tempo;
    let drawn = !lane.points.is_empty();
    let r = stretch(st, n, lane).map(|r| (map.grain_at(r.from), map.grain_at(r.to)));
    if let (Some(at), true) = (at, drawn) {
        item(
            ui,
            "Split here",
            "automation.stretch",
            format!("auto.split {on} {at}g"),
        );
    }
    let mut shown = false;
    if let Some((from, to)) = r {
        let span = format!("--from {from}g --to {to}g");
        if drawn {
            for (word, verb) in [("Cut", "cut"), ("Copy", "copy"), ("Duplicate", "duplicate")] {
                let line = format!("auto.{verb} {on} {span}");
                item(ui, word, "automation.stretch", line);
            }
        }
        shown = true;
    }
    if st.auto.copied.is_some() {
        let line = format!("auto.paste {on}");
        item(ui, "Paste at the cursor", "automation.stretch", line);
        shown = true;
    }
    if r.is_some() {
        let stepped = lane.travel.is_none_or(|t| t.is_stepped());
        if stepped {
            let line = format!("auto.snapshot {on}");
            item(
                ui,
                "Set it to where the control is",
                "automation.snapshot",
                line,
            );
        } else {
            ui.menu_button("Set it to where the control is", |ui| {
                for s in LineShape::ALL {
                    if shape_button(ui, t, s, false).clicked() {
                        out.push(format!("auto.snapshot {on} --shape {}", shape_word(s, 0)));
                        ui.close();
                    }
                }
            })
            .response
            .explains("automation.snapshot");
        }
        // The line after the last point is outside.
        let inside = r.and_then(|(from, to)| {
            let i = lane.points.partition_point(|p| p.at < from);
            let k = lane.points.partition_point(|p| p.at <= to);
            let p = lane.points.get(i..k.checked_sub(1)?)?;
            Some((p.first()?.at, p.last()?.at))
        });
        if let (Some((a, b)), false) = (inside, stepped) {
            ui.menu_button("Shape its lines", |ui| {
                for s in LineShape::ALL {
                    if shape_button(ui, t, s, false).clicked() {
                        let word = shape_word(s, 0);
                        out.push(format!("auto.point {on} {a}g..{b}g --shape {word}"));
                        ui.close();
                    }
                }
            });
        }
    }
    if shown {
        ui.separator();
    }
}
