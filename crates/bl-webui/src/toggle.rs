//! Arm, mute and solo buttons. Each state shows several ways (BL-ENC-02):
//! its letter, its shape (arm is round, mute and solo square), filled when
//! on and outlined when off, heavier text when on, and its own colour.

use crate::explain::Explains;
use crate::theme::Theme;
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Sense, Stroke, StrokeKind, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Arm,
    Mute,
    Solo,
    /// On/off (§2m): lit when the track is on.
    Power,
    /// Heard while it records. `off_above`: its stack's switch is off, so
    /// it isn't, whatever its own says.
    Monitor {
        off_above: bool,
    },
}

/// Returns true when clicked.
pub fn toggle(ui: &mut Ui, theme: &Theme, kind: Kind, on: bool, what: &str) -> bool {
    let size = 22.0;
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (letter, colour, name) = match kind {
        Kind::Arm => ("R", theme.clip, "record arm"),
        Kind::Mute => ("M", theme.frozen, "mute"),
        Kind::Solo => ("S", theme.solo, "solo"),
        Kind::Power => ("", theme.accent, "power"),
        Kind::Monitor { .. } => ("", theme.accent, "monitor while recording"),
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{what} {name}"))
    });
    let response = response
        .on_hover_text(match (kind, on) {
            (Kind::Monitor { off_above: true }, true) => {
                format!("{name} on, but its stack's is off")
            }
            _ => format!("{name} {}", if on { "on" } else { "off" }),
        })
        .explains(match kind {
            Kind::Arm => "mixer.arm",
            Kind::Mute => "mixer.mute",
            Kind::Solo => "mixer.solo",
            Kind::Power => "mixer.power",
            Kind::Monitor { .. } => "mixer.monitor",
        });
    if ui.is_rect_visible(rect) {
        let g = ui.painter();
        let hover = response.hovered();
        let edge = if on {
            colour
        } else if hover {
            theme.text
        } else {
            theme.muted
        };
        let text = if on {
            Color32::BLACK
        } else if hover {
            theme.text
        } else {
            theme.muted
        };
        let font = if on {
            FontId::new(theme.size(2), egui::FontFamily::Monospace)
        } else {
            FontId::new(theme.size(1), egui::FontFamily::Monospace)
        };
        match kind {
            Kind::Power => {
                // A power symbol: a broken ring and a bar through its gap.
                let c = rect.center();
                let r = size / 2.0 - 5.0;
                let ink = if on { colour } else { edge };
                let ring: Vec<egui::Pos2> = (0..=24)
                    .map(|k| {
                        let a = (-60.0_f32 + 300.0 * k as f32 / 24.0 - 90.0).to_radians();
                        egui::pos2(c.x + r * a.cos(), c.y + r * a.sin())
                    })
                    .collect();
                g.add(egui::Shape::line(ring, Stroke::new(1.6, ink)));
                g.line_segment(
                    [egui::pos2(c.x, c.y - r - 1.5), egui::pos2(c.x, c.y)],
                    Stroke::new(1.6, ink),
                );
            }
            Kind::Monitor { off_above } => {
                let ink = if on && !off_above { colour } else { edge };
                headphones(g, rect.center(), if off_above { theme.muted } else { ink });
                if !on {
                    // Struck through: off shows without its colour.
                    let d = size / 2.0 - 4.0;
                    let c = rect.center();
                    g.line_segment([c + vec2(-d, d), c + vec2(d, -d)], Stroke::new(1.6, ink));
                }
            }
            Kind::Arm => {
                let r = size / 2.0 - 1.0;
                if on {
                    g.circle_filled(rect.center(), r, colour);
                } else {
                    g.circle_stroke(rect.center(), r - 0.5, Stroke::new(1.5, edge));
                }
            }
            _ => {
                let rr = rect.shrink(1.0);
                if on {
                    g.rect_filled(rr, CornerRadius::same(3), colour);
                } else {
                    g.rect_stroke(
                        rr,
                        CornerRadius::same(3),
                        Stroke::new(1.5, edge),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        g.text(rect.center(), Align2::CENTER_CENTER, letter, font, text);
        if response.has_focus() {
            g.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(4),
                Stroke::new(2.0, theme.accent_bright),
                StrokeKind::Outside,
            );
        }
    }
    response.clicked()
}

/// A band over the head and a cup at each end of it.
fn headphones(g: &egui::Painter, c: egui::Pos2, ink: Color32) {
    let r = 6.0;
    let band: Vec<egui::Pos2> = (0..=16)
        .map(|k| {
            let a = std::f32::consts::PI * (1.0 + k as f32 / 16.0);
            egui::pos2(c.x + r * a.cos(), c.y + 1.0 + r * a.sin())
        })
        .collect();
    g.add(egui::Shape::line(band, Stroke::new(1.6, ink)));
    for x in [c.x - r, c.x + r] {
        let cup = egui::Rect::from_center_size(egui::pos2(x, c.y + 3.0), vec2(3.5, 6.0));
        g.rect_filled(cup, CornerRadius::same(1), ink);
    }
}
