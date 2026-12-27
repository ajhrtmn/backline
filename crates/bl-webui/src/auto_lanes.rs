//! Automation lanes: under a track, after its takes, one for each setting
//! that moves by itself (ADR-0014). They open and fold with the count in
//! the track's header ("3 lanes"); an open track with none has one to draw
//! in, for what was moved last.
//!
//! Click to add a point, drag one to move it, double-click it to take it
//! out. Alt-drag bends the line between two points, right-click it for its
//! shape. The Pencil draws freely, or a line, a curve or stairs. A lane is
//! drawn along its setting's own control law, as its knob or fader turns.

use crate::edit::{EditState, TimeRange};
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::quote;
use bl_dsp::automation::{Curve, Knot, Shape as Way, Travel, Which};
use bl_edit::modes::EditMode;
use bl_edit::writing::WriteMode;
use bl_edit::{lanes, Action, Timeline, Tool};
use bl_model::{LanePoint, LaneTarget, LineShape, PointId};
use bl_web::{LaneView, NodeView, SongView, MASTER};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

mod selection;
pub(crate) use selection::Copied;

/// How high a lane is to begin with; its bottom edge sizes it.
pub const LANE: f32 = 52.0;
/// Room above and below the line at the ends of its travel.
const PAD: f32 = 6.0;
/// How near a point or the line counts as on it.
const REACH: f32 = 7.0;
/// Most points one stroke of the pencil leaves: a command has to hold them.
const STROKE: usize = 200;
/// Steps offered for stairs.
const STEPS: [u8; 7] = [2, 3, 4, 6, 8, 12, 16];
/// How close the pointer's level comes to 0 dB or the centre to be on it.
const DETENT: f32 = 3.0;

/// The lanes' own state (not part of the song).
#[derive(Default)]
pub struct AutoLanes {
    /// Strips whose lanes are open, by id; kept between sessions.
    pub open: HashSet<String>,
    /// The lane worked in: its strip's id, and its own.
    pub chosen: Option<(String, String)>,
    /// The point chosen in it.
    pub point: Option<PointId>,
    /// The setting moved by hand last, and whose.
    pub touched: Option<(String, LaneTarget)>,
    /// Settings moved since the last snapshot, and to what if that's known.
    pub(crate) moved: Vec<(String, LaneTarget, Option<f64>)>,
    /// What was cut or copied from a lane.
    pub(crate) copied: Option<Copied>,
    /// What each strip's controls write (the ones not in Read), and whether
    /// they do now: the song plays.
    pub(crate) modes: Vec<(String, WriteMode)>,
    pub(crate) plays: bool,
    /// The points in the chosen stretch, as found last.
    boxed: Option<selection::Known>,
    /// What the Pencil draws: a shape from press to release, or freely.
    pub draws: Option<LineShape>,
    /// What installed plugins call their settings, by the plugin's lasting
    /// id: (id, name), in its own order.
    pub(crate) named: HashMap<String, Vec<(String, String)>>,
    /// Plugins whose settings' names are needed, and all asked for so far.
    pub(crate) wanted: Vec<String>,
    pub(crate) asked: HashSet<String>,
    /// How far the master's lanes are scrolled, when they don't all fit.
    pub master_scroll: f32,
    /// The lanes as drawn last frame.
    pub shown: Vec<Lane>,
    grab: Option<Grab>,
    /// A point just added, to be the chosen one when it's there.
    added: Option<i64>,
    /// The one the last click made: a second click right after leaves it.
    made: Option<PointId>,
    /// What was right-clicked: a point, or the one a stretch starts at.
    menu: Option<(usize, bool)>,
    /// And where.
    menu_at: Option<i64>,
    /// The lines as traced last frame, for the ones that are the same.
    traced: Vec<(Key, Vec<Pos2>)>,
}

/// One lane on screen: which strip's (its place in the view; one past the
/// last is the master), which of its lanes, and where, header included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    pub node: usize,
    pub lane: usize,
    pub rect: Rect,
}

/// All a traced line depends on.
type Key = (Which, u64, u64, u32, u32);

/// What a drag does.
#[derive(Clone, Debug)]
struct Grab {
    strip: String,
    lane: String,
    kind: Kind,
    /// The line as it will be, for this state of the drag.
    preview: Option<(Kind, Arc<Curve>)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A point: which one (`None`: a new one), what it was, and where it's
    /// held now, before snapping.
    Move {
        point: Option<usize>,
        was: Knot,
        x: f64,
        pos: f64,
    },
    /// The stretch from a point: its bend, and which way is up.
    Bend { point: usize, bend: f64, up: f64 },
    /// Freehand: the travel at each px drawn over.
    Free { line: BTreeMap<i32, f64>, last: i32 },
    /// A shape from one place to another.
    Line { from: (f64, f64), to: (f64, f64) },
    /// Choosing a stretch of time.
    Stretch { from: i64 },
    /// A handle of the chosen stretch.
    Pull(selection::Pull),
}

/// The strip a lane belongs to.
pub(crate) fn strip(view: &SongView, node: usize) -> &NodeView {
    view.nodes.get(node).unwrap_or(&view.master)
}

impl AutoLanes {
    pub(crate) fn mode_of(&self, id: &str) -> WriteMode {
        let m = self.modes.iter().find(|m| m.0 == id);
        m.map_or(WriteMode::Read, |m| m.1)
    }

    pub(crate) fn is_open(&self, n: &NodeView) -> bool {
        self.open.contains(&n.id) && n.takes_lanes()
    }

    /// The setting an open strip shows a lane for though it has none: what
    /// was moved last, or the fader where there's no lane at all.
    fn extra(&self, n: &NodeView) -> Option<LaneTarget> {
        let last = self.touched.as_ref().filter(|(id, _)| *id == n.id);
        match last {
            Some((_, t)) if n.lane(t).is_none() => Some(t.clone()),
            _ if n.lanes.is_empty() => Some(LaneTarget::Fader),
            _ => None,
        }
    }

    pub(crate) fn many(&self, n: &NodeView) -> usize {
        if self.is_open(n) {
            n.lanes.len() + usize::from(self.extra(n).is_some())
        } else {
            0
        }
    }

    /// The settings of an installed plugin; asked for once when they
    /// aren't known yet.
    fn settings(&mut self, uid: &str) -> &[(String, String)] {
        if !self.named.contains_key(uid) && self.asked.insert(uid.to_owned()) {
            self.wanted.push(uid.to_owned());
        }
        self.named.get(uid).map_or(&[], Vec::as_slice)
    }

    /// A lane's name, an installed plugin's setting as the plugin calls it.
    fn title(&mut self, n: &NodeView, lane: &LaneView) -> String {
        if let LaneTarget::Plugin { uid, param } = &lane.target {
            let whose = n.plugins().find(|i| i.uid == *uid);
            if let Some(i) = whose.filter(|i| bl_dsp::hosted_id(&i.kind).is_some()) {
                let mut known = self.settings(uid).iter();
                if let Some((_, name)) = known.find(|(id, _)| id == param) {
                    return bl_privacy::redact(&format!("{} {name}", i.name));
                }
            }
        }
        bl_privacy::redact(&lane.name)
    }

    pub(crate) fn busy(&self) -> bool {
        self.grab.is_some()
    }

    pub(crate) fn unchoose(&mut self) {
        self.chosen = None;
        self.point = None;
    }

    /// Forget what isn't there any more.
    pub(crate) fn settle(&mut self, view: &SongView) {
        let find = |id: &str| view.strips().find(|n| n.id == id);
        if let Some((s, l)) = &self.chosen {
            let n = find(s).filter(|n| self.is_open(n));
            let lane = n.and_then(|n| n.lanes.iter().find(|x| x.id == *l));
            if let Some(at) = self.added {
                if let Some(p) = lane.and_then(|l| l.points.iter().find(|p| p.at == at)) {
                    self.point = Some(p.id.clone());
                    self.made = self.point.clone();
                    self.added = None;
                }
            }
            let there = |p: &PointId| lane.is_some_and(|l| l.points.iter().any(|q| q.id == *p));
            if self.point.as_ref().is_some_and(|p| !there(p)) {
                self.point = None;
            }
            if n.is_none() {
                self.unchoose();
            }
        }
        if let Some(g) = &self.grab {
            // Changed under the hand (an undo): let go.
            let lane = find(&g.strip).and_then(|n| n.lanes.iter().find(|l| l.id == g.lane));
            let n = lane.map_or(0, |l| l.points.len());
            let gone = match &g.kind {
                Kind::Move { point: Some(i), .. } => *i >= n,
                Kind::Bend { point, .. } => *point + 1 >= n,
                _ => false,
            };
            if gone || find(&g.strip).is_none() {
                self.grab = None;
            }
        }
    }

    /// The chosen lane, with its strip.
    pub fn chosen<'a>(&self, view: &'a SongView) -> Option<(&'a NodeView, &'a LaneView)> {
        let (s, l) = self.chosen.as_ref()?;
        let n = view.strips().find(|n| n.id == *s)?;
        Some((n, n.lanes.iter().find(|x| x.id == *l)?))
    }

    /// Keys about a stretch, with a lane chosen.
    pub(crate) fn key(
        &self,
        action: Action,
        view: &SongView,
        range: Option<&TimeRange>,
        cursor: i64,
        out: &mut Vec<String>,
    ) -> Option<String> {
        let no = || Some("drag along a stretch of the lane first".to_owned());
        // One nobody has drawn in can be pasted into.
        let (s, l) = self.chosen.as_ref()?;
        let Some(n) = view.strips().find(|n| n.id == *s) else {
            return no();
        };
        let on = format!("{} {}", quote(whose(n)), quote(l));
        if action == Action::Paste {
            out.push(format!("auto.paste {on}"));
            return None;
        }
        let map = &view.tempo;
        let r = range.filter(|r| r.first == n.id);
        let r = r.map(|r| (map.grain_at(r.from), map.grain_at(r.to)));
        let verb = match (action, r) {
            (Action::Split, Some((a, b))) => {
                out.push(format!("auto.split {on} {a}g,{b}g"));
                return None;
            }
            (Action::Split, None) => {
                out.push(format!("auto.split {on} {}g", map.grain_at(cursor)));
                return None;
            }
            (_, None) => return no(),
            (Action::Copy, _) => "copy",
            (Action::Cut, _) => "cut",
            _ => "duplicate",
        };
        out.push(format!("auto.{verb} {on}"));
        None
    }

    /// Delete, with a lane chosen: its chosen point, or what's in the
    /// stretch. `None` when there's nothing of it to delete.
    pub(crate) fn delete(&self, view: &SongView, range: Option<&TimeRange>) -> Option<String> {
        let (n, l) = self.chosen(view)?;
        let on = format!("{} {}", quote(whose(n)), l.id);
        if let Some(p) = &self.point {
            return Some(format!("auto.point.remove {on} {p}"));
        }
        let r = range.filter(|r| r.first == n.id)?;
        let (a, b) = (view.tempo.grain_at(r.from), view.tempo.grain_at(r.to));
        Some(format!("auto.draw {on} --from {a}g --to {b}g"))
    }
}

/// A strip as commands call it.
pub(crate) fn whose(n: &NodeView) -> &str {
    if n.id == MASTER {
        "master"
    } else {
        &n.id
    }
}

/// A value as a command takes it, and no finer than anyone can hear.
pub(crate) fn typed(travel: &Travel, v: f64) -> String {
    match travel {
        Travel::Level { .. } if v <= -100.0 => "-inf".into(),
        Travel::Level { .. } => format!("{:.2}", v),
        Travel::Pan => format!("{v:.3}"),
        Travel::Switch => if v >= 0.5 { "on" } else { "off" }.into(),
        _ if travel.is_stepped() => format!("{:.0}", v),
        _ => format!("{v:.5}"),
    }
}

fn shape_word(shape: LineShape, steps: u8) -> String {
    match (shape, steps) {
        (LineShape::Stairs, n) if n > 0 => format!("stairs{n}"),
        _ => shape.as_str().into(),
    }
}

fn shape_name(s: LineShape) -> &'static str {
    match s {
        LineShape::Linear => "Straight",
        LineShape::Fast => "Fast",
        LineShape::Slow => "Slow",
        LineShape::SCurve => "S-curve",
        LineShape::Hold => "Hold, then jump",
        LineShape::Stairs => "Stairs",
    }
}

/// How a lane's places and values are on screen.
#[derive(Clone, Copy)]
struct Axes {
    tl: Timeline,
    body: Rect,
}

impl Axes {
    fn x(&self, frame: f64) -> f32 {
        self.body.left() + self.tl.x_of(frame) as f32
    }
    fn frame(&self, x: f32) -> f64 {
        self.tl.sample_at(f64::from(x - self.body.left())).max(0.0)
    }
    fn travel(&self) -> f32 {
        (self.body.height() - 2.0 * PAD).max(1.0)
    }
    fn y(&self, pos: f64) -> f32 {
        self.body.bottom() - PAD - pos as f32 * self.travel()
    }
    fn pos(&self, y: f32) -> f64 {
        f64::from((self.body.bottom() - PAD - y) / self.travel()).clamp(0.0, 1.0)
    }
    /// The same, held at 0 dB and the centre when it comes close.
    fn pos_near(&self, travel: &Travel, pos: f64) -> f64 {
        let zero = travel.to_pos(0.0);
        let near = f64::from(DETENT / self.travel());
        if zero > 0.02 && zero < 0.98 && (pos - zero).abs() < near {
            zero
        } else {
            pos.clamp(0.0, 1.0)
        }
    }
}

/// A line across the screen: as few points as it needs, and never more
/// than a few for each px, however many the lane has.
struct Trace {
    out: Vec<Pos2>,
    /// The px being drawn over: lowest, highest and last y.
    now: Option<(f32, f32, f32, f32, u32)>,
}

impl Trace {
    fn put(&mut self, x: f32, y: f32) {
        match &mut self.now {
            Some((at, lo, hi, last, n)) if (*at - x).abs() < 0.5 => {
                (*lo, *hi, *last, *n) = (lo.min(y), hi.max(y), y, *n + 1);
            }
            _ => {
                self.flush();
                self.now = Some((x, y, y, y, 1));
            }
        }
    }

    fn flush(&mut self) {
        if let Some((x, lo, hi, last, n)) = self.now.take() {
            if n > 1 {
                let up = self.out.last().is_some_and(|p| p.y > hi);
                let (a, b) = if up { (hi, lo) } else { (lo, hi) };
                self.out.extend([pos2(x, a), pos2(x, b)]);
            }
            if self.out.last() != Some(&pos2(x, last)) {
                self.out.push(pos2(x, last));
            }
        }
    }
}

/// A curve over the width of its lane.
fn trace(c: &Curve, a: &Axes) -> Vec<Pos2> {
    let (left, right) = (a.body.left(), a.body.right());
    let mut t = Trace {
        out: Vec::new(),
        now: None,
    };
    let from = a.frame(left);
    let k = c.knots();
    let first = k.partition_point(|k| k.frame <= from);
    t.put(left, a.y(c.pos(from, &mut 0)));
    for i in first.saturating_sub(1)..k.len() {
        let (p, x0) = (&k[i], a.x(k[i].frame));
        if x0 > right {
            break;
        }
        if x0 >= left {
            t.put(x0, a.y(p.pos));
        }
        let Some(q) = k.get(i + 1) else { break };
        let x1 = a.x(q.frame);
        if p.pos == q.pos || x1 - x0 < 1.0 {
            continue; // its end is all there is to see
        }
        let at = |x: f32| {
            let along = f64::from((x - x0) / (x1 - x0));
            a.y(p.pos + (q.pos - p.pos) * p.come(along))
        };
        match p.shape {
            Way::Hold => {
                if x1 <= right {
                    t.flush();
                    t.out.push(pos2(x1, a.y(p.pos)));
                }
            }
            Way::Stairs(_) => {
                let mut from = x0;
                for along in p.stairs() {
                    let x = x0 + (x1 - x0) * along as f32;
                    let level = at(0.5 * (from + x));
                    for x in [from, x] {
                        if x >= left && x <= right {
                            t.flush();
                            t.out.push(pos2(x, level));
                        }
                    }
                    from = x;
                }
            }
            Way::Linear if p.bend == 0.0 && p.part.is_none() => {}
            _ => {
                let (from, to) = (x0.max(left), x1.min(right));
                let n = ((to - from) / 3.0).ceil().clamp(1.0, 2_000.0) as usize;
                for s in 1..n {
                    let x = from + (to - from) * s as f32 / n as f32;
                    t.put(x, at(x));
                }
            }
        }
        if x1 > right {
            t.put(right, at(right - 0.01));
        }
    }
    t.flush();
    // Where it ends, it stays.
    if let Some(p) = t.out.last().copied().filter(|p| p.x < right) {
        t.out.push(pos2(right, p.y));
    }
    t.out
}

/// The same curve with one of its points changed, or a new one put in.
fn changed(c: Option<&Curve>, travel: Travel, point: Option<usize>, knot: Knot) -> Option<Curve> {
    let mut k: Vec<Knot> = c.map_or_else(Vec::new, |c| c.knots().to_vec());
    if let Some(i) = point.filter(|i| *i < k.len()) {
        k.remove(i);
    }
    // One moved onto another takes its place.
    k.retain(|x| (x.frame - knot.frame).abs() > 0.5);
    k.insert(k.partition_point(|x| x.frame <= knot.frame), knot);
    Curve::new(travel, k)
}

/// Draw the lanes, their headers in the first of the two panes, and turn
/// what's done in them into commands. `more` when others were drawn before
/// (the master's have a place of their own).
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    shown: &[Lane],
    [heads, song]: [Rect; 2],
    out: &mut Vec<String>,
) {
    let split = song.left();
    for l in shown {
        let n = strip(view, l.node);
        let blank;
        let lane = match n.lanes.get(l.lane) {
            Some(x) => x,
            None => match st.auto.extra(n) {
                Some(target) => {
                    blank = n.blank(&target);
                    &blank
                }
                None => continue,
            },
        };
        let body = Rect::from_min_max(pos2(split, l.rect.top()), l.rect.max);
        lane_body(ui, t, view, st, (n, lane, l.node), body, song, out);
        let head = Rect::from_min_max(l.rect.min, pos2(split - 1.0, l.rect.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(head), |ui| {
            ui.set_clip_rect(head.intersect(heads));
            header(ui, t, view, st, (n, lane, l.node), head, out);
        });
    }
}

/// After every lane is drawn: let go of what's no longer held.
pub(crate) fn finish(ui: &egui::Ui, st: &mut EditState, shown: Vec<Lane>, traced: usize) {
    if !ui.input(|i| i.pointer.any_down()) {
        st.auto.grab = None;
    }
    // Keep only this frame's lines.
    st.auto.traced.drain(..traced.min(st.auto.traced.len()));
    st.auto.shown = shown;
}

/// How many lines are kept from last frame, for [`finish`].
pub(crate) fn begin(st: &EditState) -> usize {
    st.auto.traced.len()
}

fn colour(t: &Theme, node: usize, n: &NodeView) -> Color32 {
    if n.id == MASTER {
        t.accent
    } else {
        t.track_colour(node)
    }
}

/// What the pointer is over.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Over {
    Point(usize),
    /// The line, after this point (`None`: before the first).
    Line(Option<usize>),
    Space(Option<usize>),
}

fn over(c: Option<&Curve>, a: &Axes, p: Pos2, stands: f64) -> Over {
    let frame = a.frame(p.x);
    let Some(c) = c else {
        let near = (a.y(stands) - p.y).abs() <= REACH;
        return if near {
            Over::Line(None)
        } else {
            Over::Space(None)
        };
    };
    let k = c.knots();
    let reach = f64::from(REACH) * a.tl.samples_per_px;
    let from = k.partition_point(|k| k.frame < frame - reach);
    let far = |k: &Knot| pos2(a.x(k.frame), a.y(k.pos)).distance(p);
    let near = k[from..]
        .iter()
        .take_while(|k| k.frame <= frame + reach)
        .enumerate()
        .map(|(i, k)| (from + i, far(k)))
        .filter(|(_, d)| *d <= REACH + 1.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((i, _)) = near {
        return Over::Point(i);
    }
    let after = k.partition_point(|k| k.frame <= frame).checked_sub(1);
    // Steep lines count sideways, too.
    let y = |x: f32| a.y(c.pos(a.frame(x), &mut 0));
    let (y0, y1, y2) = (y(p.x - 4.0), y(p.x), y(p.x + 4.0));
    let (lo, hi) = (y0.min(y1).min(y2), y0.max(y1).max(y2));
    if p.y >= lo - REACH + 1.0 && p.y <= hi + REACH - 1.0 {
        Over::Line(after)
    } else {
        Over::Space(after)
    }
}

fn choose(st: &mut EditState, n: &NodeView, lane: &LaneView, point: Option<PointId>) {
    st.auto.chosen = Some((n.id.clone(), lane.id.clone()));
    st.auto.point = point;
    st.take_lanes.selected = None;
    st.selected_track = Some(n.id.clone());
    st.selected_clip = None;
}

#[allow(clippy::too_many_arguments)]
fn lane_body(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    (n, lane, node): (&NodeView, &LaneView, usize),
    body: Rect,
    song: Rect,
    out: &mut Vec<String>,
) {
    let shown = body.intersect(song);
    if shown.width() < 2.0 || shown.height() < 2.0 {
        return;
    }
    let id = ui.scope_id().with(("auto", &n.id, &lane.id));
    let resp = ui.interact(shown, id, Sense::click_and_drag());
    let p = ui.painter_at(shown);
    let a = Axes {
        tl: st.timeline,
        body,
    };
    let chosen = st
        .auto
        .chosen
        .as_ref()
        .is_some_and(|(s, l)| *s == n.id && *l == lane.id);
    // The grid shows through.
    p.rect_filled(body, CornerRadius::ZERO, t.bg.gamma_multiply(0.6));
    if chosen {
        p.rect_filled(body, CornerRadius::ZERO, t.raise.gamma_multiply(0.45));
    }
    p.line_segment(
        [body.left_bottom(), body.right_bottom()],
        Stroke::new(1.0, t.line),
    );
    let Some(travel) = lane.travel else {
        p.text(
            pos2(body.left() + 10.0, body.center().y),
            Align2::LEFT_CENTER,
            "Waiting for its plugin. Its points are kept.",
            FontId::proportional(t.size(1)),
            t.muted,
        );
        if resp.clicked() {
            choose(st, n, lane, None);
        }
        resp.explains("automation.lanes")
            .context_menu(|ui| lane_items(ui, &mut st.auto, n, lane, out));
        return;
    };
    let own = colour(t, node, n);
    let ink = if lane.plays() { own } else { t.muted };
    // 0 dB, or the centre: a faint line to aim at.
    let zero = travel.to_pos(0.0);
    if zero > 0.02 && zero < 0.98 {
        let y = a.y(zero);
        p.line_segment(
            [pos2(shown.left(), y), pos2(shown.right(), y)],
            Stroke::new(1.0, t.line.gamma_multiply(0.7)),
        );
    }
    let curve = lane.curve(&view.tempo);
    let stands = travel.to_pos(lane.stands);

    let round = selection::boxed(st, n, lane, curve, &a);
    let held = gesture(
        ui,
        view,
        st,
        (n, lane),
        &travel,
        (&a, round.as_ref()),
        &resp,
        out,
    );
    let preview = st.auto.grab.as_ref().filter(|_| held);
    let changed = preview
        .and_then(|g| g.preview.as_ref())
        .map(|x| x.1.clone());
    let freehand = preview.and_then(|g| match &g.kind {
        Kind::Free { line, .. } => {
            let at = |(x, pos): (&i32, &f64)| pos2(body.left() + *x as f32, a.y(*pos));
            Some(line.iter().map(at).collect::<Vec<Pos2>>())
        }
        _ => None,
    });
    let drawn = changed.as_deref().or(curve);
    match drawn {
        None => {
            // Nothing in it: where the knob stands, dashed.
            let y = a.y(stands);
            let ends = [pos2(shown.left(), y), pos2(shown.right(), y)];
            p.extend(Shape::dashed_line(
                &ends,
                Stroke::new(1.5, t.muted),
                6.0,
                5.0,
            ));
        }
        Some(c) => {
            let line = st.auto.line(c, &a);
            fill(&p, &line, body.bottom(), ink.gamma_multiply(0.13));
            let width = if lane.plays() { 2.0 } else { 1.0 };
            p.add(Shape::line(line, Stroke::new(width, ink)));
        }
    }
    if let Some(line) = freehand {
        p.add(Shape::line(line, Stroke::new(2.0, t.accent_bright)));
    }
    let hot = selection::over(round.as_ref(), resp.hover_pos().filter(|_| !held));
    let hover = resp.hover_pos().filter(|_| !held && hot.is_none());
    let at = hover.map(|q| (q, over(curve, &a, q, stands)));
    if let Some(c) = drawn {
        let k = c.knots();
        let from = k.partition_point(|k| a.x(k.frame) < shown.left() - 5.0);
        let to = k.partition_point(|k| a.x(k.frame) <= shown.right() + 5.0);
        // Too close together to be told apart, they'd only hide the line.
        let room = (to - from) as f32 * 7.0 < shown.width();
        let picked = st.auto.point.as_ref().filter(|_| chosen && !held);
        for (i, k) in k[from..to].iter().enumerate().map(|(i, k)| (from + i, k)) {
            let mark = pos2(a.x(k.frame), a.y(k.pos));
            let on = picked.is_some_and(|p| lane.points.get(i).is_some_and(|q| q.id == *p));
            let hot = matches!(at, Some((_, Over::Point(h))) if h == i);
            if on || hot {
                p.circle_filled(mark, 5.0, t.accent_bright);
            } else if room {
                p.circle(mark, 3.5, t.bg, Stroke::new(1.5, ink));
            }
        }
    }

    // What the line says there, or what a click would set.
    let said = if held {
        st.auto
            .grab
            .as_ref()
            .and_then(|g| said(g, view, st, &travel, &a, round.as_ref()))
    } else {
        at.map(|(q, over)| {
            let pos = match (over, curve) {
                (Over::Point(i), Some(c)) => c.knots()[i].pos,
                (Over::Line(_), Some(c)) => c.pos(a.frame(q.x), &mut 0),
                (Over::Line(_), None) => stands,
                _ => a.pos_near(&travel, a.pos(q.y)),
            };
            (q, travel.text(travel.from_pos(pos)))
        })
    };
    if let Some((q, text)) = said {
        tag(&p, t, shown, q, &text);
    }
    if let Some((_, over)) = at {
        let alt = ui.input(|i| i.modifiers.alt);
        let cursor = match over {
            _ if st.tool == Tool::Pencil => egui::CursorIcon::Crosshair,
            _ if alt => egui::CursorIcon::ResizeVertical,
            Over::Point(_) => egui::CursorIcon::Grab,
            Over::Line(_) => egui::CursorIcon::PointingHand,
            Over::Space(_) => egui::CursorIcon::Crosshair,
        };
        ui.ctx().set_cursor_icon(cursor);
    }
    if let (true, Some(r)) = (chosen, st.range.as_ref().filter(|r| r.first == n.id)) {
        let x = |s: i64| {
            a.x(s as f64)
                .clamp(shown.left() - 20.0, shown.right() + 20.0)
        };
        let band = Rect::from_x_y_ranges(x(r.from)..=x(r.to), shown.y_range());
        p.rect_filled(band, CornerRadius::ZERO, t.accent.gamma_multiply(0.18));
    }
    if let Some(b) = round.filter(|_| !held) {
        selection::draw(&p, t, &b, hot);
    }
    let resp = match hot {
        Some(h) => {
            ui.ctx().set_cursor_icon(selection::cursor(h));
            let stepped = travel.is_stepped();
            // One tip beside the pointer, and `?` still opens the card.
            crate::explain::here(ui.ctx(), "automation.stretch");
            resp.on_hover_ui_at_pointer(|ui| {
                ui.label(selection::hint(h, stepped));
                ui.weak("? explains");
            })
        }
        None => resp.explains("automation.lanes"),
    };
    if resp.secondary_clicked() {
        let at = resp.interact_pointer_pos();
        let place = |q: Pos2| snapped(view, st, a.frame(q.x), false);
        st.auto.menu_at = at.map(|q| view.tempo.grain_at(place(q) as i64));
        st.auto.menu = at.and_then(|q| match over(curve, &a, q, stands) {
            Over::Point(i) => Some((i, true)),
            Over::Line(i) | Over::Space(i) => i.map(|i| (i, false)),
        });
        choose(st, n, lane, None);
    }
    let (menu, menu_at) = (st.auto.menu, st.auto.menu_at);
    resp.context_menu(|ui| {
        point_items(ui, t, n, lane, menu, out);
        selection::items(ui, t, view, st, (n, lane), menu_at, out);
        lane_items(ui, &mut st.auto, n, lane, out);
    });
}

impl AutoLanes {
    /// A line as traced last frame, if it's still the same one.
    fn line(&mut self, c: &Curve, a: &Axes) -> Vec<Pos2> {
        let key = (
            c.which(),
            a.tl.sample_at(0.0).to_bits(),
            a.tl.samples_per_px.to_bits(),
            a.body.width().to_bits(),
            a.body.height().to_bits(),
        );
        let (corner, home) = (
            a.body.min.to_vec2(),
            Rect::from_min_size(Pos2::ZERO, a.body.size()),
        );
        let had = self.traced.iter().position(|x| x.0 == key);
        let line = match had {
            Some(i) => self.traced[i].1.clone(),
            None => trace(
                c,
                &Axes {
                    tl: a.tl,
                    body: home,
                },
            ),
        };
        self.traced.push((key, line.clone()));
        line.into_iter().map(|p| p + corner).collect()
    }
}

/// The room under a line.
fn fill(p: &egui::Painter, line: &[Pos2], bottom: f32, colour: Color32) {
    let mut m = egui::Mesh::default();
    m.reserve_vertices(line.len() * 2);
    m.reserve_triangles(line.len() * 2);
    for (i, q) in line.iter().enumerate() {
        m.colored_vertex(*q, colour);
        m.colored_vertex(pos2(q.x, bottom), colour);
        if i > 0 {
            let k = 2 * i as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(Shape::mesh(m));
}

/// A few words by the pointer.
fn tag(p: &egui::Painter, t: &Theme, room: Rect, at: Pos2, text: &str) {
    let g = p.layout_no_wrap(text.to_owned(), FontId::monospace(t.size(0)), t.text);
    let size = g.size() + vec2(8.0, 4.0);
    let x = if at.x + 12.0 + size.x > room.right() {
        at.x - 12.0 - size.x
    } else {
        at.x + 12.0
    };
    let top = room.top() + 1.0;
    let y = (at.y - size.y - 4.0).clamp(top, (room.bottom() - size.y).max(top));
    let r = Rect::from_min_size(pos2(x, y), size);
    p.rect_filled(r, CornerRadius::same(3), t.raise);
    p.galley(r.min + vec2(4.0, 2.0), g, t.text);
}

/// Snapped to the grid in Grid mode, unless Shift is held.
fn snapped(view: &SongView, st: &EditState, frame: f64, free: bool) -> f64 {
    let at = frame.max(0.0).round() as i64;
    if st.mode == EditMode::Grid && !free {
        crate::edit::grid(view, st.division).snap(at).max(0) as f64
    } else {
        at as f64
    }
}

fn way(p: &LanePoint) -> Way {
    lanes::shape(p)
}

/// The knot a drag makes of where the hand is.
fn landed(
    view: &SongView,
    st: &EditState,
    k: &Kind,
    a: &Axes,
    travel: &Travel,
    fine: bool,
) -> Option<Knot> {
    let Kind::Move { was, x, pos, .. } = k else {
        return None;
    };
    let pos = if fine { *pos } else { a.pos_near(travel, *pos) };
    Some(Knot {
        frame: if *x == was.frame {
            was.frame
        } else {
            snapped(view, st, *x, fine)
        },
        pos: pos.clamp(0.0, 1.0),
        ..*was
    })
}

/// Stairs drawn over a stretch: a step for each line of the grid.
fn steps_over(view: &SongView, st: &EditState, from: f64, to: f64) -> u8 {
    let one = crate::edit::grid(view, st.division)
        .tightest(from, to)
        .max(1.0);
    ((to - from) / one)
        .round()
        .clamp(2.0, f64::from(bl_model::MAX_STAIRS)) as u8
}

/// The two points a drawn shape is.
fn drawn_line(view: &SongView, st: &EditState, kind: &Kind, fine: bool) -> Option<[Knot; 2]> {
    let Kind::Line { from, to } = kind else {
        return None;
    };
    let (p, q) = if from.0 <= to.0 {
        (from, to)
    } else {
        (to, from)
    };
    let (x0, x1) = (snapped(view, st, p.0, fine), snapped(view, st, q.0, fine));
    let shape = match st.auto.draws.unwrap_or_default() {
        LineShape::Stairs => Way::Stairs(steps_over(view, st, x0, x1)),
        s => lanes::shape(&LanePoint {
            shape: s,
            ..LanePoint::new(0, 0.0)
        }),
    };
    let knot = |frame, pos, shape| Knot {
        frame,
        pos,
        shape,
        bend: 0.0,
        part: None,
    };
    (x1 > x0).then(|| [knot(x0, p.1, shape), knot(x1, q.1, Way::Linear)])
}

/// What a drag says by the pointer.
fn said(
    g: &Grab,
    view: &SongView,
    st: &EditState,
    travel: &Travel,
    a: &Axes,
    round: Option<&selection::Boxed>,
) -> Option<(Pos2, String)> {
    let at = |k: Knot| pos2(a.x(k.frame), a.y(k.pos));
    let text = |k: &Knot| travel.text(travel.from_pos(k.pos));
    match &g.kind {
        Kind::Move { .. } => {
            let k = landed(view, st, &g.kind, a, travel, false)?;
            let place = crate::edit::grid(view, st.division).bar_beat(k.frame as i64);
            Some((at(k), format!("{}  {place}", text(&k))))
        }
        Kind::Line { to, .. } => {
            let q = pos2(a.x(to.0), a.y(to.1));
            Some((q, travel.text(travel.from_pos(to.1))))
        }
        Kind::Free { line, last } => {
            let pos = *line.get(last)?;
            let q = pos2(a.body.left() + *last as f32, a.y(pos));
            Some((q, travel.text(travel.from_pos(pos))))
        }
        Kind::Bend { point, bend, .. } => {
            let c = &g.preview.as_ref()?.1;
            let k = *c.knots().get(*point)?;
            Some((at(k), format!("bend {:.0}", bend * 100.0)))
        }
        Kind::Stretch { .. } => None,
        Kind::Pull(p) => {
            let b = round?;
            Some((b.top(), p.said(view, st, b, travel)))
        }
    }
}

/// Clicks and drags in a lane. Whether this lane is the one held.
#[allow(clippy::too_many_arguments)]
fn gesture(
    ui: &egui::Ui,
    view: &SongView,
    st: &mut EditState,
    (n, lane): (&NodeView, &LaneView),
    travel: &Travel,
    (a, round): (&Axes, Option<&selection::Boxed>),
    resp: &egui::Response,
    out: &mut Vec<String>,
) -> bool {
    let (keys, press) = ui.input(|i| (i.modifiers, i.pointer.press_origin()));
    let (fine, alt) = (keys.shift, keys.alt);
    let curve = lane.curve(&view.tempo);
    let stands = travel.to_pos(lane.stands);
    let on = format!("{} {}", quote(whose(n)), lane.id);
    let grain = |frame: f64| view.tempo.grain_at(frame.round() as i64);
    // A new point goes on as the line did there.
    let fresh = |q: Pos2, over: Over| {
        let after = match over {
            Over::Point(i) => Some(i),
            Over::Line(i) | Over::Space(i) => i,
        };
        let like = after.and_then(|i| lane.points.get(i));
        let pos = match (over, curve) {
            (Over::Line(_), Some(c)) => c.pos(a.frame(q.x), &mut 0),
            (Over::Line(_), None) => stands,
            _ => a.pos_near(travel, a.pos(q.y)),
        };
        Knot {
            frame: a.frame(q.x),
            pos,
            shape: like.map_or(Way::Linear, way),
            bend: like.map_or(0.0, |p| p.bend),
            part: None,
        }
    };
    let add = |k: &Knot| {
        let shape = match k.shape {
            Way::Linear => "linear".into(),
            Way::Fast => "fast".into(),
            Way::Slow => "slow".into(),
            Way::SCurve => "s-curve".into(),
            Way::Hold => "hold".into(),
            Way::Stairs(n) => format!("stairs{n}"),
        };
        let v = typed(travel, travel.from_pos(k.pos));
        let bend = k.bend * 100.0;
        format!("{}g={v}:{shape}:{bend:.0}", grain(k.frame))
    };

    if resp.drag_started() {
        if let Some(q) = press.or(resp.interact_pointer_pos()) {
            let over = over(curve, a, q, stands);
            choose(st, n, lane, None);
            st.auto.added = None;
            let place = (a.frame(q.x), a.pos_near(travel, a.pos(q.y)));
            let pull = round.and_then(|b| selection::grab(b, q));
            let kind = match over {
                _ if pull.is_some() => pull.map(Kind::Pull),
                _ if st.tool == Tool::Pencil && st.auto.draws.is_none() => {
                    let x = (q.x - a.body.left()).round() as i32;
                    Some(Kind::Free {
                        line: BTreeMap::from([(x, a.pos(q.y))]),
                        last: x,
                    })
                }
                _ if st.tool == Tool::Pencil => Some(Kind::Line {
                    from: place,
                    to: place,
                }),
                Over::Point(i) | Over::Line(Some(i)) | Over::Space(Some(i)) if alt => {
                    let k = curve.map_or(&[][..], |c| c.knots());
                    // Hold and steps between choices have nothing to bend.
                    let bends = k.get(i).filter(|k| k.shape != Way::Hold);
                    let up = |k: &Knot, to: &Knot| if to.pos >= k.pos { 1.0 } else { -1.0 };
                    bends.zip(k.get(i + 1)).map(|(k, to)| Kind::Bend {
                        point: i,
                        bend: k.bend,
                        up: up(k, to),
                    })
                }
                Over::Point(i) => curve.map(|c| {
                    let was = c.knots()[i];
                    Kind::Move {
                        point: Some(i),
                        was,
                        x: was.frame,
                        pos: was.pos,
                    }
                }),
                Over::Line(_) => {
                    let mut was = fresh(q, over);
                    was.frame = snapped(view, st, was.frame, fine);
                    Some(Kind::Move {
                        point: None,
                        was,
                        x: was.frame,
                        pos: was.pos,
                    })
                }
                Over::Space(_) => {
                    let from = snapped(view, st, a.frame(q.x), fine) as i64;
                    st.range = None;
                    Some(Kind::Stretch { from })
                }
            };
            st.auto.grab = kind.map(|kind| Grab {
                strip: n.id.clone(),
                lane: lane.id.clone(),
                kind,
                preview: None,
            });
        }
    }

    let mine = |g: &Grab| g.strip == n.id && g.lane == lane.id;
    let held = st.auto.grab.as_ref().is_some_and(mine);
    if held && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.auto.grab = None;
        return false;
    }
    if let (true, Some(q)) = (held, resp.interact_pointer_pos()) {
        // From where it was pressed: a drag starts a few px later.
        let by = match press.filter(|_| resp.drag_started()) {
            Some(from) => q - from,
            None => resp.drag_delta(),
        };
        let slow = if fine { 0.1 } else { 1.0 };
        let Some(mut g) = st.auto.grab.take() else {
            return false;
        };
        match &mut g.kind {
            Kind::Move { x, pos, .. } => {
                *x = (*x + f64::from(by.x) * a.tl.samples_per_px).max(0.0);
                *pos = (*pos - f64::from(by.y / a.travel()) * slow).clamp(-0.2, 1.2);
            }
            Kind::Bend { bend, up, .. } => {
                let d = f64::from(by.y / a.travel()) * 2.0 * slow * *up;
                *bend = (*bend - d).clamp(-1.0, 1.0);
            }
            Kind::Free { line, last } => {
                // Over what was drawn there before, with nothing left out
                // between two looks at the pointer.
                let x = (q.x - a.body.left())
                    .round()
                    .clamp(-1.0, a.body.width() + 1.0) as i32;
                let to = a.pos(q.y);
                let from = line.get(last).copied().unwrap_or(to);
                let span = f64::from(x - *last);
                for k in x.min(*last)..=x.max(*last) {
                    let along = if span == 0.0 {
                        1.0
                    } else {
                        f64::from(k - *last) / span
                    };
                    line.insert(k, from + (to - from) * along);
                }
                *last = x;
            }
            Kind::Line { to, .. } => *to = (a.frame(q.x), a.pos_near(travel, a.pos(q.y))),
            Kind::Pull(p) => p.by(by, a, slow, keys.command),
            Kind::Stretch { from } => {
                let to = snapped(view, st, a.frame(q.x), fine) as i64;
                st.range = (to != *from).then(|| TimeRange {
                    from: to.min(*from),
                    to: to.max(*from),
                    first: n.id.clone(),
                    last: n.id.clone(),
                });
            }
        }
        // The line as it will be: worked out when the hand has moved.
        if g.preview.as_ref().is_none_or(|(k, _)| *k != g.kind) {
            let made = match &g.kind {
                Kind::Move { point, .. } => landed(view, st, &g.kind, a, travel, fine)
                    .and_then(|k| changed(curve, *travel, *point, k)),
                Kind::Bend { point, bend, .. } => curve.and_then(|c| {
                    let mut k = c.knots().to_vec();
                    let k1 = k.get_mut(*point)?;
                    (k1.bend, k1.part) = (*bend, None);
                    Curve::new(*travel, k)
                }),
                Kind::Line { .. } => drawn_line(view, st, &g.kind, fine).and_then(|[p, q]| {
                    let had = curve.map_or(&[][..], |c| c.knots());
                    let keep = had
                        .iter()
                        .filter(|k| k.frame < p.frame || k.frame > q.frame);
                    let mut k: Vec<Knot> = keep.copied().collect();
                    let i = k.partition_point(|x| x.frame < p.frame);
                    k.splice(i..i, [p, q]);
                    Curve::new(*travel, k)
                }),
                Kind::Pull(p) => round.and_then(|b| p.preview(view, st, (n, lane), b, fine)),
                Kind::Free { .. } | Kind::Stretch { .. } => None,
            };
            g.preview = made.map(|c| (g.kind.clone(), Arc::new(c)));
        }
        if resp.drag_stopped() {
            match &g.kind {
                Kind::Move { point, was, .. } => {
                    if let Some(k) = landed(view, st, &g.kind, a, travel, fine) {
                        let old = point.and_then(|i| lane.points.get(i));
                        let moved = k.frame != was.frame || (k.pos - was.pos).abs() > 1e-6;
                        match (point, old) {
                            (Some(_), Some(p)) if moved => {
                                let mut line = format!("auto.point {on} {}", p.id);
                                if k.frame != was.frame {
                                    line += &format!(" --at {}g", grain(k.frame));
                                }
                                if (k.pos - was.pos).abs() > 1e-6 {
                                    line += &format!(
                                        " --value {}",
                                        typed(travel, travel.from_pos(k.pos))
                                    );
                                }
                                out.push(line);
                                st.auto.point = Some(p.id.clone());
                            }
                            (Some(_), Some(p)) => st.auto.point = Some(p.id.clone()),
                            (None, _) => {
                                out.push(format!("auto.draw {on} {}", add(&k)));
                                st.auto.added = Some(grain(k.frame));
                            }
                            _ => {}
                        }
                    }
                }
                Kind::Bend { point, bend, .. } => {
                    if let Some(p) = lane.points.get(*point) {
                        out.push(format!(
                            "auto.point {on} {} --bend {:.0}",
                            p.id,
                            bend * 100.0
                        ));
                    }
                }
                Kind::Line { .. } => {
                    if let Some([p, q]) = drawn_line(view, st, &g.kind, fine) {
                        let (from, to) = (grain(p.frame), grain(q.frame));
                        let points = format!("{},{}", add(&p), add(&q));
                        out.push(format!("auto.draw {on} {points} --from {from}g --to {to}g"));
                    }
                }
                Kind::Free { line, .. } => out.extend(stroke(line, travel, a, &grain, &on)),
                Kind::Stretch { .. } => {}
                Kind::Pull(p) => {
                    out.extend(round.and_then(|b| p.done(view, st, (n, lane), b, fine)));
                }
            }
        } else {
            st.auto.grab = Some(g);
            return true;
        }
        return false;
    }

    if resp.clicked() {
        if let Some(q) = resp.interact_pointer_pos() {
            let over = over(curve, a, q, stands);
            // The second click of two on a point takes it out, unless the
            // first one made it.
            if !resp.double_clicked() {
                st.auto.made = None;
            }
            match over {
                Over::Point(i) => {
                    let Some(p) = lane.points.get(i) else {
                        return held;
                    };
                    let known = st.auto.point.as_ref() == Some(&p.id);
                    choose(st, n, lane, Some(p.id.clone()));
                    let made = st.auto.made.as_ref() == Some(&p.id);
                    if resp.double_clicked() && known && !made {
                        out.push(format!("auto.point.remove {on} {}", p.id));
                    }
                }
                _ if resp.double_clicked() => {}
                _ => {
                    let mut k = fresh(q, over);
                    k.frame = snapped(view, st, k.frame, fine);
                    choose(st, n, lane, None);
                    st.range = None;
                    out.push(format!("auto.draw {on} {}", add(&k)));
                    st.auto.added = Some(grain(k.frame));
                }
            }
        }
    }
    held
}

/// A line drawn by hand, as the few points it needs.
fn stroke(
    line: &BTreeMap<i32, f64>,
    travel: &Travel,
    a: &Axes,
    grain: &impl Fn(f64) -> i64,
    on: &str,
) -> Option<String> {
    let all: Vec<(f64, f64)> = line.iter().map(|(x, p)| (f64::from(*x), *p)).collect();
    let kept: Vec<(f64, f64)> = if travel.is_stepped() {
        // Where it says something new.
        let value = |p: f64| travel.from_pos(p);
        let new = |i: &usize| *i == 0 || value(all[*i].1) != value(all[*i - 1].1);
        let new = (0..all.len()).filter(new).map(|i| all[i]);
        new.take(STROKE).collect()
    } else {
        let near = f64::from(0.75 / a.travel());
        let kept = lanes::thinned(&all, near, STROKE);
        kept.into_iter().map(|i| all[i]).collect()
    };
    let place = |x: f64| grain(a.frame(a.body.left() + x as f32));
    let (from, to) = (place(all.first()?.0), place(all.last()?.0));
    let say =
        |(x, p): &(f64, f64)| format!("{}g={}", place(*x), typed(travel, travel.from_pos(*p)));
    let points: Vec<String> = kept.iter().map(say).collect();
    Some(format!(
        "auto.draw {on} {} --from {from}g --to {to}g",
        points.join(",")
    ))
}

/// A shape's own small picture.
fn sign(p: &egui::Painter, r: Rect, way: Way, ink: Color32) {
    let knot = |frame, pos, shape| Knot {
        frame,
        pos,
        shape,
        bend: 0.0,
        part: None,
    };
    let c = Curve::new(
        Travel::Share,
        [knot(0.0, 0.0, way), knot(f64::from(r.width()), 1.0, way)],
    );
    let a = Axes {
        tl: Timeline::new(0.0, 1.0),
        body: r.expand2(vec2(0.0, PAD)),
    };
    if let Some(c) = c {
        p.add(Shape::line(trace(&c, &a), Stroke::new(1.5, ink)));
    }
}

/// One shape to choose, with its picture.
fn shape_button(ui: &mut egui::Ui, t: &Theme, s: LineShape, on: bool) -> egui::Response {
    let label = format!("           {}", shape_name(s));
    let r = ui.add(egui::Button::selectable(on, label).min_size(vec2(150.0, 24.0)));
    let at = Rect::from_min_size(r.rect.min + vec2(7.0, 5.0), vec2(26.0, 14.0));
    let way = lanes::shape(&LanePoint {
        shape: s,
        steps: 4,
        ..LanePoint::new(0, 0.0)
    });
    sign(ui.painter(), at, way, if on { t.text } else { t.muted });
    r.explains("automation.shapes")
}

/// What can be done to a point, and to the line after it.
fn point_items(
    ui: &mut egui::Ui,
    t: &Theme,
    n: &NodeView,
    lane: &LaneView,
    at: Option<(usize, bool)>,
    out: &mut Vec<String>,
) {
    let Some((i, on_point)) = at else { return };
    let Some(p) = lane.points.get(i) else { return };
    let on = format!("{} {} {}", quote(whose(n)), lane.id, p.id);
    if on_point && ui.button("Take this point out").clicked() {
        out.push(format!("auto.point.remove {on}"));
        ui.close();
    }
    if i + 1 >= lane.points.len() || lane.travel.is_none_or(|t| t.is_stepped()) {
        return;
    }
    ui.label(
        egui::RichText::new("To the next point")
            .size(t.size(0))
            .color(t.muted),
    );
    for s in LineShape::ALL {
        let now = p.shape == s;
        if shape_button(ui, t, s, now).clicked() {
            if !now {
                out.push(format!("auto.point {on} --shape {}", shape_word(s, 0)));
            }
            ui.close();
        }
    }
    if p.shape == LineShape::Stairs {
        ui.menu_button("Steps", |ui| {
            for k in STEPS {
                if ui.selectable_label(p.steps == k, k.to_string()).clicked() {
                    out.push(format!("auto.point {on} --shape stairs{k}"));
                    ui.close();
                }
            }
        });
    }
    if p.bend != 0.0 && ui.button("Take the bend out").clicked() {
        out.push(format!("auto.point {on} --bend 0"));
        ui.close();
    }
    ui.separator();
}

/// What can be done to a whole lane.
fn lane_items(
    ui: &mut egui::Ui,
    auto: &mut AutoLanes,
    n: &NodeView,
    lane: &LaneView,
    out: &mut Vec<String>,
) {
    let on = format!("{} {}", quote(whose(n)), lane.id);
    if !lane.blank {
        let word = if lane.off { "Turn on" } else { "Turn off" };
        if ui.button(word).explains("automation.on").clicked() {
            out.push(format!("auto.on {on}"));
            ui.close();
        }
        if ui.button("Remove this lane").clicked() {
            out.push(format!("auto.remove {on}"));
            ui.close();
        }
    }
    ui.menu_button("Automate", |ui| settings_menu(ui, auto, n, out));
}

/// Every setting of a strip that a lane can move: the ones with a lane are
/// marked. Choosing one gives it a lane and shows it.
pub(crate) fn settings_menu(
    ui: &mut egui::Ui,
    auto: &mut AutoLanes,
    n: &NodeView,
    out: &mut Vec<String>,
) {
    let mut item = |ui: &mut egui::Ui, target: &LaneTarget, label: &str| {
        if ui
            .selectable_label(n.lane(target).is_some(), label)
            .explains("automation.lanes")
            .clicked()
        {
            out.extend(automate(n, target));
            ui.close();
        }
    };
    let touched = auto.touched.as_ref().filter(|(id, _)| *id == n.id);
    if let Some(l) = touched.map(|(_, t)| n.blank(t)) {
        let name = auto.title(n, &l);
        item(ui, &l.target, &format!("Moved last: {name}"));
        ui.separator();
    }
    item(ui, &LaneTarget::Fader, "Fader");
    if n.id != MASTER {
        item(ui, &LaneTarget::Pan, "Pan");
        item(ui, &LaneTarget::Mute, "Mute");
        for s in &n.sends {
            if let Ok(to) = s.to.parse() {
                item(ui, &LaneTarget::Send(to), &format!("Send to {}", s.name));
            }
        }
    }
    for i in n.plugins().filter(|i| !i.uid.is_empty()) {
        let hosted = bl_dsp::hosted_id(&i.kind).is_some();
        if i.params.is_empty() && !hosted {
            continue;
        }
        ui.push_id(&i.uid, |ui| {
            ui.menu_button(&i.name, |ui| {
                ui.set_min_width(200.0);
                let room = egui::ScrollArea::vertical().max_height(420.0);
                if !hosted {
                    room.show(ui, |ui| {
                        for p in &i.params {
                            item(ui, &LaneTarget::plugin(&i.uid, p.id), p.name);
                        }
                    });
                    return;
                }
                // Some have thousands: only the ones in view are made.
                let all = auto.settings(&i.uid);
                if all.is_empty() {
                    ui.label("Its settings aren't known: it isn't on this computer, or has none");
                    return;
                }
                let high = ui.spacing().interact_size.y;
                room.show_rows(ui, high, all.len(), |ui, rows| {
                    for (id, name) in &all[rows] {
                        item(ui, &LaneTarget::plugin(&i.uid, id), name);
                    }
                });
            });
        });
    }
}

/// The commands that give a setting a lane (if it has none) and show it.
pub(crate) fn automate(n: &NodeView, target: &LaneTarget) -> Vec<String> {
    let who = quote(whose(n));
    let mut out = Vec::new();
    if n.lane(target).is_none() {
        out.push(format!("auto.add {who} {target}"));
    }
    out.push(format!("auto.lanes {who} on"));
    out
}

fn header(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    (n, lane, node): (&NodeView, &LaneView, usize),
    head: Rect,
    out: &mut Vec<String>,
) {
    let chosen = st
        .auto
        .chosen
        .as_ref()
        .is_some_and(|(s, l)| *s == n.id && *l == lane.id);
    // What its controls write, once for all its lanes.
    let first = n.lanes.first().is_none_or(|l| l.id == lane.id);
    let r = ui.interact(
        head,
        ui.scope_id().with(("auto header", &n.id, &lane.id)),
        Sense::click(),
    );
    let name = st.auto.title(n, lane);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &name));
    let p = ui.painter();
    let back = if chosen { t.raise } else { t.bg };
    p.rect_filled(head, CornerRadius::ZERO, back);
    p.line_segment(
        [head.left_bottom(), head.right_bottom()],
        Stroke::new(1.0, t.line),
    );
    // Set in from its track, with the track's colour as a thin chip.
    let left = head.left() + 22.0 + n.depth as f32 * 12.0;
    let ink = if lane.plays() {
        colour(t, node, n)
    } else {
        t.line
    };
    let chip = Rect::from_min_max(
        pos2(left, head.top() + 8.0),
        pos2(left + 3.0, head.bottom() - 8.0),
    );
    p.rect_filled(chip, CornerRadius::same(1), ink);
    let power =
        Rect::from_center_size(pos2(head.right() - 19.0, head.center().y), vec2(22.0, 22.0));
    let mode = power.translate(vec2(-24.0, 0.0));
    let words = Rect::from_min_max(
        pos2(left + 9.0, head.top()),
        pos2(if first { mode } else { power }.left() - 4.0, head.bottom()),
    );
    let clipped = ui.painter_at(words.intersect(ui.clip_rect()));
    let bright = if lane.plays() { t.text } else { t.muted };
    let mid = head.center().y;
    clipped.text(
        pos2(words.left(), mid - 1.0),
        Align2::LEFT_BOTTOM,
        &name,
        FontId::proportional(t.size(1)),
        bright,
    );
    let under = match &lane.travel {
        None => "waiting".to_owned(),
        Some(_) if lane.blank => "click in the lane to draw".into(),
        Some(_) if lane.off => "off".into(),
        Some(travel) => travel.text(lane.now(&view.tempo, st.here())),
    };
    clipped.text(
        pos2(words.left(), mid + 2.0),
        Align2::LEFT_TOP,
        under,
        FontId::monospace(t.size(0)),
        t.muted,
    );
    if r.clicked() || r.secondary_clicked() {
        choose(st, n, lane, None);
    }
    r.on_hover_text(&name)
        .explains("automation.lanes")
        .context_menu(|ui| lane_items(ui, &mut st.auto, n, lane, out));
    if first {
        ui.scope_builder(egui::UiBuilder::new().max_rect(mode), |ui| {
            crate::app::hands::mode_button(ui, t, n, &st.auto, out);
        });
    }
    if lane.blank {
        return;
    }
    let kind = crate::heights::LaneKind::Auto;
    crate::heights::lane_edge(ui, st, kind, head, (&n.id, &lane.id));
    let b = ui
        .interact(
            power,
            ui.scope_id().with(("auto on", &n.id, &lane.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    b.widget_info(|| {
        let label = format!("{name} lane");
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, !lane.off, label)
    });
    let g = ui.painter();
    if b.hovered() {
        g.rect_filled(power.shrink(2.0), CornerRadius::same(3), t.raise);
    }
    // Lit and filled while the lane moves its setting, an empty ring when
    // it's off.
    if lane.off {
        g.circle_stroke(power.center(), 5.0, Stroke::new(1.5, t.muted));
    } else {
        g.circle(power.center(), 5.0, t.accent, Stroke::new(1.5, t.accent));
    }
    let hint = if lane.off {
        "Off: the setting stays where its knob is. Click to turn the lane on"
    } else {
        "On: the lane moves the setting. Click to turn it off"
    };
    if b.on_hover_text(hint).explains("automation.on").clicked() {
        out.push(format!("auto.on {} {}", quote(whose(n)), lane.id));
    }
}

/// The count in a strip's header, which opens and folds its lanes; with
/// Alt those of every strip that has some.
pub(crate) fn count(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    auto: &mut AutoLanes,
    n: &NodeView,
) {
    let (open, many) = (auto.is_open(n), n.lanes.len());
    if many == 0 && !open {
        return;
    }
    let word = if many == 1 { "lane" } else { "lanes" };
    let text = format!("{many} {word} {}", if open { "▾" } else { "▸" });
    let label = egui::RichText::new(text).size(t.size(0)).color(t.muted);
    let r = ui.add(
        egui::Label::new(label)
            .selectable(false)
            .sense(Sense::click()),
    );
    r.widget_info(|| {
        let label = format!("{} automation", n.name);
        egui::WidgetInfo::selected(egui::Role::Button, true, open, label)
    });
    let r = r
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open or fold this track's automation; Alt-click for every track")
        .explains("automation.lanes");
    if !r.clicked() {
        return;
    }
    let every = ui.input(|i| i.modifiers.alt);
    let these = view
        .strips()
        .filter(|m| m.id == n.id || (every && !m.lanes.is_empty()));
    for m in these {
        if open {
            auto.open.remove(&m.id);
        } else {
            auto.open.insert(m.id.clone());
        }
    }
}

/// What the Pencil draws, as its menu's button says it.
pub(crate) fn draws(auto: &AutoLanes) -> String {
    format!("Draws: {} ▾", auto.draws.map_or("Freehand", shape_name))
}

/// What the Pencil draws in a lane, by the tools; and what it does to a
/// `wave`, where there's no room for a menu about that.
pub(crate) fn pencil_menu(
    ui: &mut egui::Ui,
    t: &Theme,
    auto: &mut AutoLanes,
    wave: Option<&mut crate::clicks::Clicks>,
) {
    ui.menu_button(draws(auto), |ui| {
        if ui
            .selectable_label(auto.draws.is_none(), "Freehand")
            .clicked()
        {
            auto.draws = None;
            ui.close();
        }
        for s in LineShape::ALL {
            if shape_button(ui, t, s, auto.draws == Some(s)).clicked() {
                auto.draws = Some(s);
                ui.close();
            }
        }
        if let Some(wave) = wave {
            ui.separator();
            ui.weak("On a wave");
            wave.choices(ui);
        }
    })
    .response
    .on_hover_text("What the Pencil draws in an automation lane")
    .explains("automation.draw");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axes(per_px: f64) -> Axes {
        Axes {
            tl: Timeline::new(0.0, per_px),
            body: Rect::from_min_size(pos2(0.0, 0.0), vec2(1_000.0, LANE)),
        }
    }

    fn wave(points: usize, shape: Way) -> Curve {
        let knot = |i: usize| Knot {
            frame: i as f64 * 1_000.0,
            pos: (i * 7919 % 101) as f64 / 100.0,
            shape,
            bend: 0.3,
            part: None,
        };
        Curve::new(Travel::Share, (0..points).map(knot)).unwrap()
    }

    #[test]
    fn a_traced_line_is_where_the_curve_is() {
        let a = axes(20.0);
        for shape in [
            Way::Linear,
            Way::Fast,
            Way::Slow,
            Way::SCurve,
            Way::Hold,
            Way::Stairs(4),
        ] {
            let c = wave(40, shape);
            let line = trace(&c, &a);
            assert!(line.windows(2).all(|w| w[0].x <= w[1].x), "{shape:?}");
            assert_eq!((line[0].x, line.last().unwrap().x), (0.0, 1_000.0));
            for w in line.windows(2).filter(|w| w[1].x - w[0].x > 0.6) {
                let mid = w[0] + (w[1] - w[0]) * 0.5;
                let y = a.y(c.pos(a.frame(mid.x), &mut 0));
                assert!((mid.y - y).abs() < 1.0, "{shape:?} at {mid:?}: {y}");
            }
        }
    }

    /// After an undo the new line can come to lie where the old one was in
    /// memory, with as many points. Found by CI on Windows (Dec 25, 2026).
    #[test]
    fn a_line_in_an_old_ones_place_in_memory_is_traced_anew() {
        let a = axes(20.0);
        let mut all = AutoLanes::default();
        for k in 0..200 {
            let knot = |i: usize| Knot {
                frame: i as f64 * 1_000.0,
                pos: (i * 37 + k * 13) as f64 % 101.0 / 100.0,
                shape: Way::Linear,
                bend: 0.0,
                part: None,
            };
            let c = Curve::new(Travel::Share, (0..5).map(knot)).unwrap();
            assert_eq!(all.line(&c, &a), trace(&c, &a), "line {k}");
            let last = all.traced.len() - 1;
            all.traced.drain(..last);
        }
    }

    #[test]
    fn twenty_thousand_points_are_a_few_for_each_px() {
        let c = wave(20_000, Way::SCurve);
        for per_px in [20_000.0, 2_000.0, 100.0, 1.0, 0.01] {
            let line = trace(&c, &axes(per_px));
            assert!(line.len() <= 8_000, "{per_px}: {}", line.len());
            assert!(line.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        }
        // Everything between the extremes is there where they crowd.
        let line = trace(&c, &axes(20_000.0));
        let high = line.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert!((high - PAD).abs() < 0.1, "{high}");
    }

    #[test]
    fn a_stroke_fits_in_a_command_however_wild() {
        let a = axes(480.0);
        let line = (0..1_000)
            .map(|x| (x, f64::from(x * 7919 % 101) / 100.0))
            .collect();
        for travel in [Travel::Share, Travel::Pan, Travel::Switch, lanes::FADER] {
            let line = stroke(&line, &travel, &a, &|f| f as i64 * 1_000_000, "x y").unwrap();
            assert!(
                line.len() < bl_commands::MAX_LINE,
                "{travel:?}: {}",
                line.len()
            );
        }
    }
}
