//! The one knob every rotary setting uses: pan, sends, plugin parameters.
//! Same hand everywhere: drag up or down (Shift for fine), wheel or arrow
//! keys to step, double-click to reset, a readout underneath. It commits once
//! per gesture, so one turn is one command and one undo step.
//!
//! Looks (BL-KNB-01..03 in docs/design/backline-rules.md): a grey body you
//! grab, a dark track ring, the value arc in the accent (from the centre for
//! two-sided values), and a pointer brighter than both (BL-ACC-02). Pan has
//! its own drawings per mode, so you can tell them apart at a glance.

use crate::theme::Theme;
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Sense, Shape, Stroke, Ui};
use std::f32::consts::PI;

/// How a pan knob pans, each drawn its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanMode {
    /// One pointer; the arc grows from the centre. Mono tracks.
    #[default]
    Balance,
    /// Position plus width: the arc spans the stereo image (width arrives with the mixer, M3).
    Stereo,
    /// Left and right placed separately: two pointers, L and R.
    Dual,
    /// A source around your head: a top view with the direction marked.
    Binaural,
}

impl PanMode {
    pub const ALL: [PanMode; 4] = [
        PanMode::Balance,
        PanMode::Stereo,
        PanMode::Dual,
        PanMode::Binaural,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PanMode::Balance => "Balance",
            PanMode::Stereo => "Stereo pan",
            PanMode::Dual => "Dual pan",
            PanMode::Binaural => "Binaural",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    /// 0..max, arc from the minimum.
    Plain,
    /// Two-sided (e.g. -12..+12 dB), arc from the centre, a detent there.
    Bipolar,
    Pan(PanMode),
}

#[derive(Debug, Clone, Copy)]
pub struct Spec<'a> {
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub look: Look,
    /// What it sets, for screen readers and the tooltip.
    pub name: &'a str,
    /// The readout, when the value isn't what to show (a knob turning a
    /// control law's 0..1 travel shows the value that travel sets).
    pub text: Option<&'a str>,
}

pub struct KnobOutput {
    pub response: egui::Response,
    /// True once per finished gesture that changed the value.
    pub committed: bool,
}

/// 270° of travel, from lower left to lower right.
const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

fn angle(f: f32) -> f32 {
    START + SWEEP * f.clamp(0.0, 1.0)
}

fn at(c: Pos2, r: f32, a: f32) -> Pos2 {
    pos2(c.x + r * a.cos(), c.y + r * a.sin())
}

fn arc(c: Pos2, r: f32, a0: f32, a1: f32, stroke: Stroke) -> Shape {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let n = (((a1 - a0) / PI * 24.0).ceil() as usize).max(2);
    Shape::line(
        (0..=n)
            .map(|i| at(c, r, a0 + (a1 - a0) * i as f32 / n as f32))
            .collect(),
        stroke,
    )
}

pub use bl_dsp::taper::pan_text;

/// How long the wheel must have been still before a knob takes it.
const STILL: f64 = 0.3;

/// Which knob has the wheel, and when it last turned. A knob takes it only
/// once the pointer was moved onto it: one that a scrolling pane carries
/// under a still pointer must not turn.
#[derive(Clone, Copy, Default)]
struct Wheel {
    turned: Option<f64>,
    knob: Option<(egui::Id, u64)>,
}

fn wheel_id() -> egui::Id {
    egui::Id::unique("the wheel and the knobs")
}

/// Once a frame, before anything takes the wheel: when it turned.
pub fn watch_wheel(ctx: &egui::Context) {
    let (turns, now) = ctx.input(|i| (i.smooth_scroll_delta != egui::Vec2::ZERO, i.time));
    if turns {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Wheel>(wheel_id()).turned = Some(now));
    }
}

/// The wheel's turn, if this knob under the pointer has it. Then nothing
/// else gets it, and the pane around the knob stays still.
fn take_wheel(ui: &Ui, id: egui::Id) -> f32 {
    let pass = ui.ctx().cumulative_pass_nr();
    let (moved, now) = ui.input(|i| (i.pointer.delta() != egui::Vec2::ZERO, i.time));
    let mine = ui.data_mut(|d| {
        let w = d.get_temp_mut_or_default::<Wheel>(wheel_id());
        let had = w.knob.is_some_and(|(k, seen)| k == id && seen + 1 >= pass);
        let still = w.turned.is_none_or(|t| now - t > STILL);
        let mine = had || (moved && still);
        if mine {
            w.knob = Some((id, pass));
        }
        mine
    });
    if !mine {
        return 0.0;
    }
    ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y)
}

/// A knob `size` points across, with its readout underneath.
pub fn knob(
    ui: &mut Ui,
    t: &Theme,
    id: egui::Id,
    value: &mut f64,
    spec: &Spec,
    size: f32,
) -> KnobOutput {
    knob_with(ui, t, id, value, spec, size, true)
}

/// One without its readout underneath (`says` false), where there's no room:
/// it's in the tooltip, and beside the knob while it's turned.
pub fn knob_with(
    ui: &mut Ui,
    t: &Theme,
    id: egui::Id,
    value: &mut f64,
    spec: &Spec,
    size: f32,
    says: bool,
) -> KnobOutput {
    let span = (spec.max - spec.min).max(f64::EPSILON);
    if !value.is_finite() {
        *value = spec.default;
    }
    *value = value.clamp(spec.min, spec.max);
    // Known by its own id, as a fader is.
    let under = if says { 14.0 } else { 0.0 };
    let (_, rect) = ui.allocate_space(vec2(size, size + under));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let response = response.on_hover_text(format!(
        "{}: drag, Shift for fine, double-click to reset",
        spec.name
    ));
    let before = *value;
    let mut committed = false;

    // Input.
    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let dy = -response.drag_delta().y as f64;
        *value =
            (*value + dy / 200.0 * span * if fine { 0.1 } else { 1.0 }).clamp(spec.min, spec.max);
    }
    if response.drag_stopped() {
        let start = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(before);
        committed = (*value - start).abs() > f64::EPSILON;
    }
    if response.drag_started() {
        ui.data_mut(|d| d.insert_temp(id, before));
    }
    if response.double_clicked() {
        *value = spec.default;
        committed = true;
    }
    if response.hovered() {
        let wheel = take_wheel(ui, id);
        if wheel != 0.0 {
            *value = (*value + (wheel as f64).signum() * span / 100.0).clamp(spec.min, spec.max);
            committed = true;
        }
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            let mut s = 0.0;
            if i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowRight) {
                s += 1.0;
            }
            if i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowLeft) {
                s -= 1.0;
            }
            s
        });
        if step != 0.0 {
            *value = (*value + step * span / 100.0).clamp(spec.min, spec.max);
            committed = true;
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    let v = *value;
    response.widget_info(|| egui::WidgetInfo::slider(true, v, spec.name));

    // Drawing.
    if ui.is_rect_visible(rect) {
        let g = ui.painter();
        let c = pos2(rect.center().x, rect.top() + size / 2.0);
        let r = size / 2.0 - 3.0;
        let f = ((v - spec.min) / span) as f32;
        let centre = angle(0.5);
        let focused = response.has_focus() || response.dragged();
        // Track ring (deepest), then the value arc.
        g.add(arc(
            c,
            r,
            angle(0.0),
            angle(1.0),
            Stroke::new(3.0, t.accent_deep),
        ));
        let (a0, a1) = match spec.look {
            Look::Plain => (angle(0.0), angle(f)),
            _ => (centre, angle(f)),
        };
        g.add(arc(c, r, a0, a1, Stroke::new(3.0, t.accent_dim)));
        // Body: grey, lifted when you hold it.
        let body = r - 5.0;
        g.circle(
            c,
            body,
            if focused { t.line } else { t.raise },
            Stroke::new(1.0, t.line),
        );
        match spec.look {
            Look::Pan(PanMode::Stereo) => {
                // The stereo image: an arc either side of the position (full width for now).
                let w = 0.25f32;
                g.add(arc(
                    c,
                    r,
                    angle((f - w).max(0.0)),
                    angle((f + w).min(1.0)),
                    Stroke::new(3.0, t.accent),
                ));
                g.line_segment(
                    [c, at(c, body - 2.0, angle(f))],
                    Stroke::new(2.0, t.accent_bright),
                );
            }
            Look::Pan(PanMode::Dual) => {
                // Two pointers, lettered; for now both follow the one pan value.
                for (letter, off) in [("L", -0.2f32), ("R", 0.2)] {
                    let a = angle((f + off).clamp(0.0, 1.0));
                    g.line_segment([c, at(c, body - 2.0, a)], Stroke::new(1.5, t.accent_bright));
                    g.text(
                        at(c, body + 1.0, a),
                        Align2::CENTER_CENTER,
                        letter,
                        FontId::monospace(8.0),
                        t.accent_bright,
                    );
                }
            }
            Look::Pan(PanMode::Binaural) => {
                // Top view: a head in the middle, the source on a circle around it.
                g.circle_stroke(c, body - 3.0, Stroke::new(1.0, t.muted));
                g.circle_filled(c, 2.5, t.muted);
                let a = -PI / 2.0 + (f - 0.5) * PI; // straight ahead at C
                g.circle_filled(at(c, body - 3.0, a), 3.0, t.accent_bright);
            }
            _ => {
                g.line_segment(
                    [at(c, body * 0.25, angle(f)), at(c, body - 2.0, angle(f))],
                    Stroke::new(2.0, t.accent_bright),
                );
            }
        }
        // Centre detent tick for two-sided knobs.
        if !matches!(spec.look, Look::Plain) {
            g.line_segment(
                [at(c, r + 2.0, centre), at(c, r + 5.0, centre)],
                Stroke::new(1.0, t.muted),
            );
        }
        if focused {
            g.circle_stroke(c, r + 2.5, Stroke::new(1.5, t.accent_bright));
        }
        let text = match spec.look {
            _ if spec.text.is_some() => spec.text.unwrap_or_default().to_owned(),
            Look::Pan(_) => pan_text(v),
            _ if span <= 2.0 => format!("{v:.2}"),
            _ => format!("{v:.1}"),
        };
        let ink = if focused { t.accent_bright } else { t.accent };
        let font = FontId::monospace(t.size(0));
        if says {
            let at = pos2(c.x, rect.bottom());
            g.text(at, Align2::CENTER_BOTTOM, text, font, ink);
        } else if response.dragged() {
            // Over the hand, for as long as it's turned.
            let layer = egui::LayerId::new(egui::Order::Tooltip, id);
            let g = ui.ctx().layer_painter(layer);
            let word = g.layout_no_wrap(text, font, ink);
            let size = word.size() + vec2(10.0, 6.0);
            let r = egui::Rect::from_center_size(pos2(c.x, rect.top() - 14.0), size);
            g.rect_filled(r, egui::CornerRadius::same(4), t.raise);
            g.galley(r.min + vec2(5.0, 3.0), word, ink);
        }
    }
    let _ = Color32::TRANSPARENT;
    KnobOutput {
        response,
        committed,
    }
}

/// How a knob's travel maps to what it sets: the value at a point of the
/// travel and back (a control law, plan §2p), and the readout.
pub struct Travel<'a> {
    pub to_pos: &'a dyn Fn(f64) -> f64,
    pub from_pos: &'a dyn Fn(f64) -> f64,
    pub text: &'a dyn Fn(f64) -> String,
}

/// How far modulators can move a knob's setting, as shares of its travel
/// from where the knob stands, and where the setting is now (0..=1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModRing {
    pub down: f32,
    pub up: f32,
    pub now: Option<f32>,
}

/// Draw a knob's modulation: a violet ring outside the value arc over the
/// stretch it can move through, and a dot riding it where it is now.
/// `rect` is the knob's (size and readout), `stands` its own place (0..=1).
pub fn mod_ring(ui: &Ui, t: &Theme, rect: egui::Rect, stands: f32, ring: &ModRing) {
    let size = rect.width();
    let c = pos2(rect.center().x, rect.top() + size / 2.0);
    let r = size / 2.0 + 0.5;
    let place = |by: f32| angle((stands + by).clamp(0.0, 1.0));
    let g = ui.painter();
    g.add(arc(
        c,
        r,
        place(ring.down),
        place(ring.up),
        Stroke::new(2.0, t.modulation),
    ));
    if let Some(now) = ring.now.filter(|n| n.is_finite()) {
        g.circle_filled(at(c, r, angle(now)), 2.5, t.modulation);
    }
}

/// What a [`law_knob`] did: the new value once a gesture changed it, and
/// its response (for its place, hovering and drops).
pub struct LawKnob {
    pub value: Option<f64>,
    /// While it's dragged, where the hand has it.
    pub held: Option<f64>,
    pub response: egui::Response,
}

/// A knob that turns along a control law. It holds the live value while
/// dragged (so the readout follows the hand before the song changes) and
/// returns the new value once a gesture changed it.
#[allow(clippy::too_many_arguments)]
pub fn law_knob(
    ui: &mut Ui,
    t: &Theme,
    id: egui::Id,
    stored: f64,
    default: f64,
    name: &str,
    look: Look,
    travel: &Travel,
    size: f32,
) -> LawKnob {
    let live = id.with("live");
    let mut pos = ui
        .data(|d| d.get_temp::<f64>(live))
        .unwrap_or_else(|| (travel.to_pos)(stored));
    let text = (travel.text)((travel.from_pos)(pos));
    let spec = Spec {
        min: 0.0,
        max: 1.0,
        default: (travel.to_pos)(default),
        look,
        name,
        text: Some(&text),
    };
    let k = knob(ui, t, id, &mut pos, &spec, size);
    if k.response.dragged() {
        ui.data_mut(|d| d.insert_temp(live, pos));
    } else {
        ui.data_mut(|d| d.remove::<f64>(live));
    }
    LawKnob {
        value: k.committed.then(|| (travel.from_pos)(pos)),
        held: k.response.dragged().then(|| (travel.from_pos)(pos)),
        response: k.response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_reads_like_a_strip() {
        assert_eq!(pan_text(0.0), "C");
        assert_eq!(pan_text(-0.3), "L30");
        assert_eq!(pan_text(1.0), "R100");
        assert_eq!(pan_text(0.004), "C");
    }

    #[test]
    fn hostile_values_are_held_in_range_and_every_mode_draws() {
        let t = Theme::from_tokens();
        let ctx = egui::Context::default();
        for look in [Look::Plain, Look::Bipolar]
            .into_iter()
            .chain(PanMode::ALL.map(Look::Pan))
        {
            for start in [f64::NAN, f64::INFINITY, -1e300, 0.3] {
                let mut v = start;
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    let spec = Spec {
                        min: -1.0,
                        max: 1.0,
                        default: 0.0,
                        look,
                        name: "pan",
                        text: None,
                    };
                    knob(ui, &t, egui::Id::NULL.with("k"), &mut v, &spec, 40.0);
                });
                out.textures_delta.clear();
                assert!((-1.0..=1.0).contains(&v), "{look:?} {start}");
            }
        }
    }
}
