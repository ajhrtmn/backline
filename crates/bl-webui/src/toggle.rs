//! Arm, mute and solo buttons. Each state shows several ways (BL-ENC-02):
//! its letter, its shape (arm is round, mute and solo square), filled when
//! on and outlined when off, heavier text when on, and its own colour.

use crate::theme::Theme;
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Sense, Stroke, StrokeKind, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Arm,
    Mute,
    Solo,
}

/// Returns true when clicked.
pub fn toggle(ui: &mut Ui, theme: &Theme, kind: Kind, on: bool, what: &str) -> bool {
    let size = 22.0;
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (letter, colour, name) = match kind {
        Kind::Arm => ("R", theme.clip, "record arm"),
        Kind::Mute => ("M", theme.frozen, "mute"),
        Kind::Solo => ("S", theme.solo, "solo"),
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{what} {name}"))
    });
    let response = response.on_hover_text(format!("{name} {}", if on { "on" } else { "off" }));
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
