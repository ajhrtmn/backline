//! A long-throw channel fader: dB scale with ticks, a deep rail, a fill up
//! to the level, and a cap that is the lightest thing on the strip
//! (BL-ACC-02). Drag the cap, click the rail to jump, Shift for fine moves,
//! double-click for 0 dB, arrow keys when focused. The caller gets the new
//! level while dragging and `committed` once, when the move ends, so one
//! gesture is one command.

use crate::meter::Reading;
use crate::taper::{db_text, db_to_pos, pos_to_db, round_db, MARKS};
use crate::theme::Theme;
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui};

pub struct FaderOutput {
    pub response: egui::Response,
    /// The gesture ended with a new level: send one command.
    pub committed: bool,
}

/// `db` is updated while dragging. `height` is the fader's travel area.
pub fn fader(ui: &mut Ui, theme: &Theme, id: egui::Id, db: &mut f64, height: f32) -> FaderOutput {
    fader_with(ui, theme, id, db, height, true)
}

/// A fader whose scale has ticks only (`labels` false): strips after the
/// first leave the numbers to it and the master, which gives the meter room.
pub fn fader_with(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    db: &mut f64,
    height: f32,
    labels: bool,
) -> FaderOutput {
    let [cap_w, cap_h] = theme.cap;
    let width = cap_w + if labels { 34.0 } else { 14.0 };
    // Known by its own id, not by its place in the pane: when another track's
    // fader comes to stand here, a hand on this one isn't on that.
    let (_, rect) = ui.allocate_space(vec2(width, height));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::ResizeVertical);
    let top = rect.top() + cap_h / 2.0;
    let bottom = rect.bottom() - cap_h / 2.0;
    let travel = (bottom - top).max(1.0);
    let rail_x = rect.right() - cap_w / 2.0;
    let y_of = |p: f64| bottom - p as f32 * travel;

    // Where the gesture started, so a drag that ends where it began sends nothing.
    let start_key = id.with("start");
    let fine = ui.input(|i| i.modifiers.shift);

    if response.drag_started() {
        ui.data_mut(|d| d.insert_temp(start_key, *db));
        if let Some(p) = response.interact_pointer_pos() {
            let cap_y = y_of(db_to_pos(*db));
            if (p.y - cap_y).abs() > cap_h / 2.0 {
                // Clicked the rail away from the cap: jump there.
                *db = round_db(pos_to_db(((bottom - p.y) / travel) as f64));
            }
        }
    }
    if response.dragged() {
        let dy = -response.drag_delta().y / travel * if fine { 0.1 } else { 1.0 };
        let p = (db_to_pos(*db) + dy as f64).clamp(0.0, 1.0);
        *db = round_db(pos_to_db(p));
    }
    let committed = settled(ui, &response, start_key, db);

    if ui.is_rect_visible(rect) {
        let g = ui.painter();
        let hot = response.dragged() || response.hovered();
        let focused = response.has_focus();

        // Scale: labels and ticks, with a longer, brighter tick at 0 dB.
        let small = FontId::monospace(theme.size(0) - 1.0);
        // Labels need about 9 px each; on a short fader, close ones are skipped
        // (the ticks stay).
        let mut last_label = f32::NEG_INFINITY;
        for m in MARKS.iter().copied().chain([f64::NEG_INFINITY]) {
            let y = y_of(db_to_pos(m)).round() + 0.5;
            let zero = m == 0.0;
            let tick = if zero { 10.0 } else { 6.0 };
            let colour = if zero { theme.text } else { theme.line };
            g.line_segment(
                [
                    pos2(rail_x - cap_w / 2.0 - tick, y),
                    pos2(rail_x - cap_w / 2.0 - 2.0, y),
                ],
                Stroke::new(1.0, colour),
            );
            let text = if m.is_infinite() {
                "-inf".to_string()
            } else if m > 0.0 {
                format!("+{m}")
            } else {
                format!("{m}")
            };
            if !labels || (y - last_label).abs() < 9.0 {
                continue;
            }
            last_label = y;
            g.text(
                pos2(rail_x - cap_w / 2.0 - tick - 3.0, y),
                Align2::RIGHT_CENTER,
                text,
                small.clone(),
                theme.muted,
            );
        }

        // Rail (deepest), then fill to the level (dim to mid).
        let slot = theme.slot;
        let rail = Rect::from_min_max(
            pos2(rail_x - slot / 2.0, top),
            pos2(rail_x + slot / 2.0, bottom),
        );
        g.rect_filled(
            rail,
            CornerRadius::same((slot / 2.0) as u8),
            theme.accent_deep,
        );
        let pos = db_to_pos(*db);
        let y = y_of(pos);
        if pos > 0.0 {
            let fill = Rect::from_min_max(pos2(rail.left(), y), rail.right_bottom());
            g.rect_filled(
                fill,
                CornerRadius::same((slot / 2.0) as u8),
                theme.accent_dim,
            );
            // The top of the fill is lighter, leading the eye to the cap.
            let lead = Rect::from_min_max(
                pos2(rail.left(), y),
                pos2(rail.right(), (y + 24.0).min(bottom)),
            );
            g.rect_filled(
                lead,
                CornerRadius::same((slot / 2.0) as u8),
                theme.accent.gamma_multiply(0.55),
            );
        }

        // Cap: shadow, body, grip lines, centre line, outline. Lightest on the strip.
        let cap = Rect::from_center_size(pos2(rail_x, y), vec2(cap_w, cap_h));
        let corners = CornerRadius {
            nw: 4,
            ne: 4,
            sw: 4,
            se: 4,
        };
        g.rect_filled(
            cap.translate(vec2(0.0, 3.0)).expand(1.0),
            corners,
            egui::Color32::from_black_alpha(150),
        );
        let body = if hot {
            theme
                .accent_bright
                .lerp_to_gamma(egui::Color32::WHITE, 0.35)
        } else {
            theme.accent_bright
        };
        g.rect_filled(cap, corners, body);
        let lower = Rect::from_min_max(pos2(cap.left(), cap.center().y), cap.right_bottom());
        g.rect_filled(
            lower,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 4,
                se: 4,
            },
            theme.accent.lerp_to_gamma(body, 0.35),
        );
        for dy in [-7.0, -4.0, 4.0, 7.0] {
            let gy = (y + dy).round() + 0.5;
            g.line_segment(
                [pos2(cap.left() + 5.0, gy), pos2(cap.right() - 5.0, gy)],
                Stroke::new(1.0, theme.accent_dim.gamma_multiply(0.8)),
            );
        }
        g.line_segment(
            [pos2(cap.left() + 3.0, y), pos2(cap.right() - 3.0, y)],
            Stroke::new(2.0, theme.accent_deep),
        );
        let outline = if focused {
            Stroke::new(2.5, egui::Color32::WHITE)
        } else {
            Stroke::new(
                1.0,
                theme.accent_bright.lerp_to_gamma(egui::Color32::WHITE, 0.5),
            )
        };
        g.rect_stroke(cap, corners, outline, StrokeKind::Inside);
        if focused {
            g.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(theme.radius),
                Stroke::new(2.0, theme.accent_bright),
                StrokeKind::Outside,
            );
        }
    }

    FaderOutput {
        response,
        committed,
    }
}

/// What both faders do besides being dragged: the end of a drag, a
/// double-click for 0 dB, the arrow keys, and what a screen reader hears.
/// True when there's a new level to send.
fn settled(ui: &Ui, response: &egui::Response, start_key: egui::Id, db: &mut f64) -> bool {
    let mut committed = false;
    if response.drag_stopped() {
        let start = ui.data(|d| d.get_temp::<f64>(start_key));
        committed = start
            .is_none_or(|s| round_db(s) != round_db(*db) && !(s.is_infinite() && db.is_infinite()));
    }
    if response.double_clicked() {
        *db = 0.0;
        committed = true;
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            let s = if i.modifiers.shift { 0.1 } else { 0.5 };
            if i.key_pressed(egui::Key::ArrowUp) {
                s
            } else if i.key_pressed(egui::Key::ArrowDown) {
                -s
            } else if i.key_pressed(egui::Key::PageUp) {
                3.0
            } else if i.key_pressed(egui::Key::PageDown) {
                -3.0
            } else {
                0.0
            }
        });
        if step != 0.0 {
            let from = if db.is_finite() { *db } else { -60.0 };
            *db = round_db((from + step).clamp(-60.0, 12.0));
            committed = true;
        }
    }

    // Screen readers get the value as text.
    let label = db_text(*db);
    response.widget_info(|| {
        egui::WidgetInfo::slider(
            true,
            if db.is_finite() { *db } else { -144.0 },
            format!("{label} dB"),
        )
    });
    committed
}

/// The cap of [`across`], in points.
const SMALL_CAP: egui::Vec2 = vec2(8.0, 16.0);

/// Where on a small fader or meter a level is.
fn x_of(rail: Rect, db: f64) -> f32 {
    let p = if db.is_nan() { 0.0 } else { db_to_pos(db) };
    rail.left() + p.clamp(0.0, 1.0) as f32 * rail.width()
}

/// A meter lying down: the solid part is the RMS, the thin one the peak, with
/// a tick where it was highest. Over 0 dB its end says so.
pub fn lying_meter(ui: &Ui, t: &Theme, rail: Rect, reading: Option<&Reading>) {
    let g = ui.painter();
    g.rect_filled(rail, CornerRadius::same(1), t.bg);
    let Some(r) = reading else { return };
    let to = |db: f64, thick: f32| {
        let end = pos2(x_of(rail, db), rail.center().y + thick / 2.0);
        Rect::from_min_max(pos2(rail.left(), rail.center().y - thick / 2.0), end)
    };
    let high = rail.height();
    g.rect_filled(
        to(r.peak_db, (high / 3.0).max(1.0)),
        CornerRadius::ZERO,
        t.text,
    );
    g.rect_filled(to(r.rms_db, high), CornerRadius::ZERO, t.signal);
    if r.peak_hold_db > -90.0 {
        let x = x_of(rail, r.peak_hold_db);
        let tick = Rect::from_x_y_ranges(x - 1.0..=x + 1.0, rail.y_range());
        g.rect_filled(tick, CornerRadius::ZERO, t.text);
    }
    if r.clipped() {
        let end = Rect::from_x_y_ranges(rail.right() - 4.0..=rail.right(), rail.y_range());
        g.rect_filled(end, CornerRadius::ZERO, t.clip);
    }
}

/// A small fader lying down in `rect`, with the meter in its rail, for a
/// track's header. It only moves by being dragged across: tapped, or
/// scrolled over with a finger, the level stays.
pub fn across(
    ui: &Ui,
    theme: &Theme,
    id: egui::Id,
    rect: Rect,
    db: &mut f64,
    reading: Option<&Reading>,
) -> FaderOutput {
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let room = vec2(SMALL_CAP.x / 2.0, (rect.height() - 6.0) / 2.0);
    let rail = rect.shrink2(room);
    let start_key = id.with("start");
    if response.drag_started() {
        ui.data_mut(|d| d.insert_temp(start_key, *db));
    }
    // Rounded only when it's read: a slow hand on a short fader moves less
    // than a tenth of a dB at a time.
    let place = id.with("place");
    if response.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.1
        } else {
            1.0
        };
        let by = response.drag_delta().x / rail.width().max(1.0) * fine;
        let from = ui
            .data(|d| d.get_temp::<f64>(place))
            .filter(|_| !response.drag_started());
        let p = (from.unwrap_or_else(|| db_to_pos(*db)) + f64::from(by)).clamp(0.0, 1.0);
        ui.data_mut(|d| d.insert_temp(place, p));
        if by != 0.0 {
            *db = round_db(pos_to_db(p));
        }
    }
    let committed = settled(ui, &response, start_key, db);

    if ui.is_rect_visible(rect) {
        lying_meter(ui, theme, rail, reading);
        let g = ui.painter();
        let edge = Stroke::new(1.0, theme.line);
        g.rect_stroke(rail, CornerRadius::same(1), edge, StrokeKind::Outside);
        // Where 0 dB is.
        let zero = x_of(rail, 0.0).round() + 0.5;
        g.line_segment(
            [
                pos2(zero, rail.bottom() + 2.0),
                pos2(zero, rail.bottom() + 5.0),
            ],
            Stroke::new(1.0, theme.muted),
        );
        let hot = response.dragged() || response.hovered();
        let cap = Rect::from_center_size(pos2(x_of(rail, *db), rail.center().y), SMALL_CAP);
        let round = CornerRadius::same(2);
        g.rect_filled(
            cap,
            round,
            if hot {
                theme.accent_bright
            } else {
                theme.accent
            },
        );
        let mark = [
            cap.center_top() + vec2(0.0, 3.0),
            cap.center_bottom() - vec2(0.0, 3.0),
        ];
        g.line_segment(mark, Stroke::new(1.0, theme.accent_deep));
        if response.has_focus() {
            let ring = Stroke::new(2.0, theme.accent_bright);
            g.rect_stroke(rect, CornerRadius::same(2), ring, StrokeKind::Inside);
        }
    }
    FaderOutput {
        response,
        committed,
    }
}
