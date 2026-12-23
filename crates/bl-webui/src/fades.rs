//! Fades and crossfades on the clips. A fade is part of its clip, so making
//! one never cuts anything: pull the handle where it ends, or click the
//! handle for its shape. Where two clips meet, the same handles set the
//! crossfade between them, both ways from the join.
//!
//! What a fade takes away is shaded, above its curve; the clip below the
//! curve stays as it was.

use crate::edit::{ClipHit, EditState};
use crate::explain::Explains;
use crate::theme::Theme;
use bl_edit::Timeline;
use bl_model::FadeShape;
use bl_web::{CrossfadeView, NodeView};
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke};

/// Shorter ones (px) are too thin for a curve.
const THINNEST: f32 = 1.0;
/// A curve bends every so many points.
const STEP: f32 = 3.0;

/// The menu a click on a handle opens: whose fade, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeMenu {
    clip: String,
    out: bool,
    at: Pos2,
    /// Opened by the click that is still going on.
    fresh: bool,
}

/// How long something is, as you'd say it.
pub(crate) fn long(samples: i64, rate: u32) -> String {
    let ms = samples.max(0) as f64 * 1000.0 / f64::from(rate.max(1));
    if ms < 9.95 {
        format!("{ms:.1} ms")
    } else if ms < 999.5 {
        format!("{ms:.0} ms")
    } else {
        format!("{:.2} s", ms / 1000.0)
    }
}

/// The crossfade at an end of a clip, if another clip meets it there: its
/// place in the song, 0 long for a straight cut.
pub(crate) fn join<'a>(n: &'a NodeView, clip: &str, out: bool) -> Option<&'a CrossfadeView> {
    let own = |x: &&CrossfadeView| {
        if out {
            x.out_clip == clip
        } else {
            x.in_clip == clip
        }
    };
    n.crossfades.iter().find(own)
}

/// The points of a fade's curve across `r`, only where it shows.
fn curve(shape: FadeShape, out: bool, r: Rect, seen: Rect) -> Vec<Pos2> {
    let from = r.left().max(seen.left() - STEP);
    let to = r.right().min(seen.right() + STEP);
    if to <= from || !(to - from).is_finite() {
        return Vec::new();
    }
    let steps = ((to - from) / STEP).clamp(4.0, 1_000.0) as usize;
    let point = |k: usize| {
        let x = from + (to - from) * k as f32 / steps as f32;
        let f = f64::from((x - r.left()) / r.width());
        let g = shape.gain(if out { 1.0 - f } else { f }) as f32;
        pos2(x, r.bottom() - 1.0 - g * (r.height() - 3.0))
    };
    (0..=steps).map(point).collect()
}

/// What's above a curve, filled.
fn above(points: &[Pos2], top: f32, ink: Color32) -> Shape {
    let mut m = Mesh::default();
    for p in points {
        let k = m.vertices.len() as u32;
        for y in [top, p.y] {
            m.vertices.push(Vertex {
                pos: pos2(p.x, y),
                uv: WHITE_UV,
                color: ink,
            });
        }
        if k >= 2 {
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    Shape::mesh(m)
}

/// One fade over the clip's sound.
pub(crate) fn draw(
    p: &egui::Painter,
    t: &Theme,
    shape: FadeShape,
    out: bool,
    r: Rect,
    ink: Color32,
) {
    if r.width() < THINNEST || !r.intersects(p.clip_rect()) {
        return;
    }
    let line = curve(shape, out, r, p.clip_rect());
    p.add(above(&line, r.top(), t.bg.gamma_multiply(0.6)));
    p.add(Shape::line(line, Stroke::new(1.5, ink)));
}

/// A crossfade: one curve down, one up, and a line at each end of it.
pub(crate) fn draw_cross(p: &egui::Painter, t: &Theme, shape: FadeShape, r: Rect, ink: Color32) {
    if r.width() < THINNEST || !r.intersects(p.clip_rect()) {
        return;
    }
    p.rect_filled(r, CornerRadius::ZERO, t.bg.gamma_multiply(0.35));
    for out in [true, false] {
        let line = curve(shape, out, r, p.clip_rect());
        p.add(Shape::line(line, Stroke::new(1.5, ink)));
    }
    for x in [r.left(), r.right()] {
        let edge = Stroke::new(1.0, ink.gamma_multiply(0.5));
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], edge);
    }
}

/// A word by what's being pulled, on a plate so it reads over any sound.
pub(crate) fn say(p: &egui::Painter, t: &Theme, at: Pos2, align: Align2, text: String) {
    let text = p.layout_no_wrap(text, FontId::proportional(t.size(1)), t.text);
    let mut plate = align.anchor_size(at, text.size()).expand2(vec2(5.0, 2.0));
    // Never off the side of the window.
    let seen = p.clip_rect();
    let over = (plate.right() - seen.right()).max(0.0) - (seen.left() - plate.left()).max(0.0);
    plate = plate.translate(vec2(-over, 0.0));
    p.rect_filled(plate, CornerRadius::same(3), t.raise);
    p.galley(plate.min + vec2(5.0, 2.0), text, t.text);
}

/// The same under a clip's row, over the next one, so the curves stay in
/// sight; over the clip where there's no room below.
pub(crate) fn say_by(ctx: &egui::Context, t: &Theme, seen: Rect, row: Rect, x: f32, text: String) {
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("crossfade said"));
    let p = ctx.layer_painter(layer).with_clip_rect(seen);
    let room = seen.bottom() - row.bottom() >= t.size(1) + 12.0;
    let (y, align) = if room {
        (row.bottom() + 4.0, Align2::CENTER_TOP)
    } else {
        (row.top() - 4.0, Align2::CENTER_BOTTOM)
    };
    say(&p, t, pos2(x, y), align, text);
}

/// The two curves crossing: the sign on a handle that sets a crossfade.
pub(crate) fn draw_cross_sign(p: &egui::Painter, h: Rect, ink: Color32) {
    let s = h.shrink2(vec2(2.5, 3.0));
    let line = Stroke::new(1.5, ink);
    p.line_segment([s.left_top(), s.right_bottom()], line);
    p.line_segment([s.left_bottom(), s.right_top()], line);
}

/// What a crossfade shape is called, and the same shape on a fade.
pub(crate) fn name(s: FadeShape, crossing: bool) -> &'static str {
    match (s, crossing) {
        (FadeShape::Convex, true) => "Equal power",
        (FadeShape::Linear, true) => "Equal gain",
        (FadeShape::Convex, false) => "Round",
        (FadeShape::Linear, false) => "Straight",
        (FadeShape::SCurve, _) => "S-curve",
        (FadeShape::Concave, true) => "Slow start",
        (FadeShape::Concave, false) => "Scooped",
    }
}

const SHAPES: [FadeShape; 4] = [
    FadeShape::Convex,
    FadeShape::Linear,
    FadeShape::SCurve,
    FadeShape::Concave,
];

/// The commands that set a fade's shape, or a crossfade's.
fn shape_line(
    n: &NodeView,
    clip: &bl_web::ClipView,
    out: bool,
    shape: FadeShape,
    rate: u32,
) -> String {
    let short = i64::from(rate) / 100;
    let shape = shape.as_str();
    if let Some(x) = join(n, &clip.id, out) {
        let length = if x.length > 0 { x.length } else { short };
        let end = if out { "end" } else { "start" };
        return format!("clip.crossfade {} {end} {length} --shape {shape}", clip.id);
    }
    let (len, end) = if out {
        (clip.fade_out, "out")
    } else {
        (clip.fade_in, "in")
    };
    let len = if len > 0 { len } else { short };
    format!("clip.fade {} {end} {len} --shape {shape}", clip.id)
}

fn none_line(n: &NodeView, clip: &bl_web::ClipView, out: bool) -> String {
    if join(n, &clip.id, out).is_some() {
        return format!(
            "clip.crossfade {} {} 0",
            clip.id,
            if out { "end" } else { "start" }
        );
    }
    format!("clip.fade {} {} 0", clip.id, if out { "out" } else { "in" })
}

/// The shapes to choose from, each with its curve, and no fade at all.
pub(crate) fn shapes(
    ui: &mut egui::Ui,
    t: &Theme,
    n: &NodeView,
    clip: &bl_web::ClipView,
    out: bool,
    rate: u32,
    lines: &mut Vec<String>,
) -> bool {
    let crossing = join(n, &clip.id, out);
    let (length, now) = match crossing {
        Some(x) => (x.length, x.shape),
        None if out => (clip.fade_out, clip.fade_out_shape),
        None => (clip.fade_in, clip.fade_in_shape),
    };
    let what = match (crossing.is_some(), out) {
        (true, _) => "Crossfade",
        (_, false) => "Fade in",
        (_, true) => "Fade out",
    };
    let title = if length > 0 {
        format!("{what}  {}", long(length, rate))
    } else {
        what.into()
    };
    ui.label(egui::RichText::new(title).size(t.size(0)).color(t.muted));
    let mut done = false;
    for s in SHAPES {
        let on = length > 0 && FadeShape::parse(now) == Some(s);
        // Room on the left for the curve.
        let label = format!("           {}", name(s, crossing.is_some()));
        let r = ui
            .add(egui::Button::selectable(on, label).min_size(vec2(140.0, 24.0)))
            .explains("edit.fadeshape");
        let sign = Rect::from_min_size(r.rect.min + vec2(7.0, 5.0), vec2(26.0, 14.0));
        let ink = if on { t.text } else { t.muted };
        let ways: &[bool] = if crossing.is_some() {
            &[true, false]
        } else {
            &[out]
        };
        for &out in ways {
            let line = curve(s, out, sign, Rect::EVERYTHING);
            ui.painter().add(Shape::line(line, Stroke::new(1.5, ink)));
        }
        if r.clicked() {
            lines.push(shape_line(n, clip, out, s, rate));
            done = true;
        }
    }
    let none = if crossing.is_some() {
        "Straight cut"
    } else {
        "No fade"
    };
    if ui.selectable_label(length == 0, none).clicked() {
        if length > 0 {
            lines.push(none_line(n, clip, out));
        }
        done = true;
    }
    done
}

impl EditState {
    /// A click on a fade's handle: its shapes to choose from.
    pub(crate) fn open_shapes(&mut self, hit: &ClipHit, out: bool, at: Pos2) {
        self.shape_menu = Some(ShapeMenu {
            clip: hit.clip.id.clone(),
            out,
            at,
            fresh: true,
        });
    }

    /// That menu, until something is chosen or it's clicked away.
    pub(crate) fn show_shapes(
        &mut self,
        ui: &egui::Ui,
        t: &Theme,
        view: &bl_web::SongView,
        lines: &mut Vec<String>,
    ) {
        let Some(m) = &mut self.shape_menu else {
            return;
        };
        let whose = |n: &'_ &NodeView| n.clips.iter().any(|c| c.id == m.clip);
        let n = view.nodes.iter().find(whose);
        let clip = n.and_then(|n| n.clips.iter().find(|c| c.id == m.clip));
        let (Some(n), Some(clip)) = (n, clip) else {
            self.shape_menu = None;
            return;
        };
        let mut done = false;
        let area = egui::Area::new(egui::Id::unique("fade shapes"))
            .order(egui::Order::Foreground)
            .constrain(true)
            .fixed_pos(m.at + vec2(0.0, 10.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    done = shapes(ui, t, n, clip, m.out, view.sample_rate, lines);
                });
            });
        let away = ui.input(|i| {
            let elsewhere = i
                .pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p));
            i.key_pressed(egui::Key::Escape) || (i.pointer.any_pressed() && elsewhere)
        });
        if done || (away && !m.fresh) {
            self.shape_menu = None;
        } else {
            m.fresh = false;
        }
    }
}

/// Where a crossfade is on screen.
pub(crate) fn cross_rect(from: i64, length: i64, tl: &Timeline, left: f32, r: Rect) -> Rect {
    let x = |s: i64| left + tl.x_of(s as f64) as f32;
    Rect::from_x_y_ranges(x(from)..=x(from.saturating_add(length)), r.y_range())
}

/// How far each way a crossfade may be pulled before one of the clips has
/// nothing left to show; the recordings may end sooner.
pub(crate) fn most(n: &NodeView, x: &CrossfadeView) -> i64 {
    let length = |id: &str| n.clips.iter().find(|c| c.id == id).map_or(0, |c| c.length);
    length(&x.out_clip).min(length(&x.in_clip)).max(0)
}
