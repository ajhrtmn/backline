//! What Compare found, drawn over the tracks (M6 piece 12): what's new has
//! an outline and a plus, what's gone is a crossed-out ghost where it was,
//! what moved an arrow from there. The shapes say it, not the colours alone
//! (BL-ENC-01).
//!
//! It's worked out once, when the song or what it's compared with changes.
//! A frame only looks up what's in view.

use crate::edit::EditState;
use crate::theme::Theme;
use bl_model::compare::{Both, Change, ClipChange, ClipOn, ClipPart, Owner, What};
use bl_model::{Clip, TempoMap};
use bl_web::SongView;
use egui::{pos2, vec2, Color32, Pos2, Rect};
use std::collections::HashMap;

/// A track that changed is at least so high while its changes are shown.
pub(crate) const TALL: f32 = 72.0;
/// Under this, a mark is a line and has no sign in it.
const ROOM: f32 = 14.0;

type Span = (i64, i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Added,
    Removed,
    Moved,
    /// In its place, but not the same.
    Changed,
}

/// One clip that isn't the same, in samples of the song that's open.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub kind: Kind,
    pub was: Option<Span>,
    pub is: Option<Span>,
    /// The track it came from, if that's another.
    pub from: Option<String>,
}

impl Mark {
    fn reach(&self) -> Span {
        let (a, b) = (self.was.or(self.is), self.is.or(self.was));
        let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
        (a.0.min(b.0), a.1.max(b.1))
    }
}

#[derive(Debug, Default)]
struct Track {
    /// By where they begin.
    marks: Vec<Mark>,
    /// How far any of them up to this one goes: where to begin looking.
    reach: Vec<i64>,
}

/// The marks of every track that has any change at all.
#[derive(Debug, Default)]
pub struct Picture {
    tracks: HashMap<String, Track>,
}

/// Where a clip lies in the open song: on its bars, or at its seconds.
fn span(c: &Clip, theirs: &TempoMap, open: &TempoMap) -> Span {
    if c.own_time.is_some() {
        return (c.start, c.end());
    }
    let (a, b) = c.grains(theirs);
    (open.grain_sample(a), open.grain_sample(b))
}

impl Picture {
    /// `maps`: the tempo of the two songs, and of the one that's open.
    pub fn of(changes: &[Change], maps: &Both<&TempoMap>, open: &TempoMap) -> Picture {
        let mut out = Picture::default();
        for c in changes {
            let Owner::Node(id) = c.on else { continue };
            let marks = &mut out.tracks.entry(id.to_string()).or_default().marks;
            match &c.what {
                What::Clip(x) => marks.push(mark(x, maps, open)),
                What::Node(x) => {
                    let added = x.added();
                    let map = if added { maps.b } else { maps.a };
                    let clips = x.any().map_or(&[][..], |p| &p.node.clips);
                    marks.extend(clips.iter().map(|c| {
                        let at = Some(span(c, map, open));
                        Mark {
                            kind: if added { Kind::Added } else { Kind::Removed },
                            was: at.filter(|_| !added),
                            is: at.filter(|_| added),
                            from: None,
                        }
                    }));
                }
                _ => {}
            }
        }
        for t in out.tracks.values_mut() {
            t.marks.sort_by_key(|m| m.reach());
            let mut far = i64::MIN;
            t.reach = t
                .marks
                .iter()
                .map(|m| {
                    far = far.max(m.reach().1);
                    far
                })
                .collect();
        }
        out
    }

    /// Whether anything about this track changed.
    pub fn touches(&self, id: &str) -> bool {
        self.tracks.contains_key(id)
    }

    /// The marks of a track that reach into `from..to`.
    pub fn within(&self, id: &str, from: i64, to: i64) -> impl Iterator<Item = &Mark> {
        let t = self.tracks.get(id);
        let first = t.map_or(0, |t| t.reach.partition_point(|r| *r < from));
        let marks = t.map_or(&[][..], |t| &t.marks[first..]);
        let here = marks.iter().take_while(move |m| m.reach().0 <= to);
        here.filter(move |m| m.reach().1 >= from)
    }
}

fn mark(x: &ClipChange, maps: &Both<&TempoMap>, open: &TempoMap) -> Mark {
    let at = |c: &Option<ClipOn>, map| c.as_ref().map(|c| span(&c.clip, map, open));
    let (was, is) = (at(&x.both.a, maps.a), at(&x.both.b, maps.b));
    let crossed = x.how.contains(&ClipPart::Track);
    let from = x.both.a.as_ref().filter(|_| crossed);
    Mark {
        kind: match (was, is) {
            (None, _) => Kind::Added,
            (_, None) => Kind::Removed,
            _ if crossed || x.how.contains(&ClipPart::Place) => Kind::Moved,
            _ => Kind::Changed,
        },
        was,
        is,
        from: from.map(|c| c.track.to_string()),
    }
}

/// The marks in view as one mesh: a thousand of them are one shape to lay
/// out, and straight edges are sharp without smoothing.
struct Pen<'a> {
    p: egui::Painter,
    t: &'a Theme,
    mesh: egui::Mesh,
}

#[derive(Clone, Copy)]
enum Sign {
    Plus,
    Minus,
    PlusMinus,
    None,
}

impl Pen<'_> {
    fn fill(&mut self, r: Rect, colour: Color32) {
        self.mesh.add_colored_rect(r, colour);
    }

    fn frame(&mut self, r: Rect, w: f32, colour: Color32) {
        let w = w.min(r.width() / 2.0).min(r.height() / 2.0);
        self.fill(r.with_max_y(r.top() + w), colour);
        self.fill(r.with_min_y(r.bottom() - w), colour);
        let sides = Rect::from_x_y_ranges(r.x_range(), (r.top() + w)..=(r.bottom() - w));
        self.fill(sides.with_max_x(r.left() + w), colour);
        self.fill(sides.with_min_x(r.right() - w), colour);
    }

    /// A frame with its sign in a tab in the corner, if there's room.
    fn mark(&mut self, r: Rect, w: f32, colour: Color32, sign: Sign) {
        self.frame(r, w, colour);
        if matches!(sign, Sign::None) || r.width() < ROOM || r.height() < ROOM {
            return;
        }
        let tab = Rect::from_min_size(pos2(r.right() - ROOM, r.top()), vec2(ROOM, ROOM));
        self.fill(tab, colour);
        let (c, ink) = (tab.center(), self.t.bg);
        let across = |y: f32| Rect::from_center_size(pos2(c.x, c.y + y), vec2(8.0, 2.0));
        let up = |y: f32, h: f32| Rect::from_center_size(pos2(c.x, c.y + y), vec2(2.0, h));
        match sign {
            Sign::Plus => {
                self.fill(across(0.0), ink);
                self.fill(up(0.0, 8.0), ink);
            }
            Sign::Minus => self.fill(across(0.0), ink),
            Sign::PlusMinus => {
                self.fill(across(-1.5), ink);
                self.fill(up(-1.5, 7.0), ink);
                self.fill(across(4.0), ink);
            }
            Sign::None => {}
        }
    }

    fn line(&mut self, a: Pos2, b: Pos2, w: f32, colour: Color32) {
        let along = b - a;
        if along.length() < 0.5 {
            return;
        }
        let side = along.normalized().rot90() * (w / 2.0);
        let first = self.mesh.vertices.len() as u32;
        for at in [a + side, b + side, b - side, a - side] {
            self.mesh.colored_vertex(at, colour);
        }
        self.mesh.add_triangle(first, first + 1, first + 2);
        self.mesh.add_triangle(first, first + 2, first + 3);
    }

    fn arrow(&mut self, from: Pos2, to: Pos2, colour: Color32) {
        let along = to - from;
        if along.length() < 6.0 {
            return;
        }
        let d = along.normalized() * 9.0;
        let side = d.rot90() * 0.6;
        self.line(from, to - d * 0.5, 2.0, colour);
        let first = self.mesh.vertices.len() as u32;
        for at in [to, to - d + side, to - d - side] {
            self.mesh.colored_vertex(at, colour);
        }
        self.mesh.add_triangle(first, first + 1, first + 2);
    }

    fn ghost(&mut self, r: Rect) {
        let red = self.t.clip;
        self.fill(r, red.gamma_multiply(0.16));
        self.mark(r, 1.0, red, Sign::Minus);
        if r.width() >= ROOM {
            self.line(r.left_bottom(), r.right_top(), 1.0, red);
        }
    }
}

/// Over the clips in view.
pub(crate) fn draw(
    ui: &egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &EditState,
    rows: &[(usize, Rect)],
    area: Rect,
) {
    let Some(picture) = &st.compared else { return };
    let lanes = Rect::from_min_max(pos2(area.left(), area.top() + st.ruler), area.max);
    let mut pen = Pen {
        p: ui.painter_at(lanes),
        t,
        mesh: egui::Mesh::default(),
    };
    let tl = st.timeline;
    let x_of = |s: i64| area.left() + tl.x_of(s as f64) as f32;
    let (from, to) = (tl.sample_at(0.0), tl.sample_at(f64::from(area.width())));
    let lane = |row: Rect, s: Span| {
        let left = x_of(s.0).max(lanes.left() - 40.0);
        let right = x_of(s.1).min(lanes.right() + 40.0).max(left + 1.0);
        Rect::from_min_max(pos2(left, row.top() + 2.0), pos2(right, row.bottom() - 2.0))
    };
    for (i, row) in rows {
        // Marks too close together to tell apart are drawn once.
        let mut last = (f32::MIN, Kind::Added);
        for m in picture.within(&view.nodes[*i].id, from as i64, to as i64) {
            let is = m.is.map(|s| lane(*row, s));
            let was = m.was.map(|s| lane(*row, s));
            let Some(at) = is.or(was) else { continue };
            if at.right() < last.0 + 1.0 && m.kind == last.1 {
                continue;
            }
            last = (at.right(), m.kind);
            let bright = t.accent_bright;
            match m.kind {
                Kind::Added => pen.mark(at, 2.0, t.signal, Sign::Plus),
                Kind::Removed => pen.ghost(at),
                Kind::Changed => {
                    // Where its edges were, if those are what changed.
                    if let Some(w) = was.filter(|w| *w != at) {
                        pen.frame(w, 1.0, t.muted);
                    }
                    pen.mark(at, 2.0, bright, Sign::PlusMinus);
                }
                Kind::Moved => {
                    let there = match m.from.as_deref() {
                        None => Some(*row),
                        // From a track that isn't in view: only where it is.
                        Some(f) => {
                            let r = rows.iter().find(|(i, _)| view.nodes[*i].id == f);
                            r.map(|(_, r)| *r)
                        }
                    };
                    if let Some(old) = there.zip(m.was).map(|(r, s)| lane(r, s)) {
                        pen.fill(old, t.bg.gamma_multiply(0.45));
                        pen.frame(old, 1.0, t.muted);
                        pen.arrow(old.center(), at.center(), bright);
                    }
                    pen.mark(at, 2.0, bright, Sign::None);
                }
            }
        }
    }
    if !pen.mesh.is_empty() {
        pen.p.add(pen.mesh);
    }
}
