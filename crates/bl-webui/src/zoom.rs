//! The two zoom controls in the corner of the tracks, over the headers:
//! time and height, always in view. Drag one, click its - or +, or
//! double-click its middle to fit. They do what the keys and the menu do;
//! only here it's always the middle of the window that stays put.

use crate::edit::EditState;
use crate::explain::Explains;
use crate::heights::STEP;
use crate::theme::Theme;
use bl_web::SongView;
use egui::{pos2, vec2, CornerRadius, Pos2, Rect, Sense, Stroke};

const HIGH: f32 = 18.0;
const BUTTON: f32 = 17.0;
const MIDDLE: f32 = 20.0;
const GAP: f32 = 4.0;
/// Both, as wide as they are.
pub(crate) const WIDE: f32 = 2.0 * (2.0 * BUTTON + MIDDLE) + GAP;
/// What a drag of one point zooms by.
const PULL: f32 = 0.012;

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Time,
    Height,
}

/// Draw both at the right of `room`, and do what's asked of them.
pub(crate) fn corner(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    room: Rect,
) {
    if room.width() < WIDE || room.height() < HIGH {
        return;
    }
    // A drag can go out over the song: that's not a place pointed at.
    let pointer = st.pointer.take();
    let one = vec2(2.0 * BUTTON + MIDDLE, HIGH);
    let y = room.center().y - HIGH / 2.0;
    let time = Rect::from_min_size(pos2(room.right() - WIDE, y), one);
    control(ui, t, view, st, time, Way::Time);
    let height = time.translate(vec2(one.x + GAP, 0.0));
    control(ui, t, view, st, height, Way::Height);
    st.pointer = pointer;
}

fn control(ui: &mut egui::Ui, t: &Theme, view: &SongView, st: &mut EditState, r: Rect, way: Way) {
    let what = match way {
        Way::Time => "Zoom time",
        Way::Height => "Track height",
    };
    let hint = match way {
        Way::Time => "Zoom time: drag sideways, or double-click to fit the song",
        Way::Height => "Track height: drag down or up, or double-click to fit the tracks",
    };
    ui.painter().rect(
        r,
        CornerRadius::same(3),
        t.bg,
        Stroke::new(1.0, t.line),
        egui::StrokeKind::Inside,
    );
    let less = r.with_max_x(r.left() + BUTTON);
    let more = r.with_min_x(r.right() - BUTTON);
    let middle = Rect::from_min_max(pos2(less.right(), r.top()), pos2(more.left(), r.bottom()));
    for (part, at, sign) in [("less", less, -1i32), ("fit", middle, 0), ("more", more, 1)] {
        let id = ui.scope_id().with(("zoom", what, part));
        let e = ui.interact(at, id, Sense::click_and_drag());
        e.widget_info(|| {
            let label = format!("{what}: {part}");
            egui::WidgetInfo::labeled(egui::Role::Button, true, label)
        });
        let hot = e.hovered() || e.dragged();
        let ink = if hot { t.accent_bright } else { t.muted };
        if hot {
            let back = at.shrink(1.0);
            ui.painter()
                .rect_filled(back, CornerRadius::same(2), t.raise);
        }
        draw(ui.painter(), at.center(), sign, way, Stroke::new(1.5, ink));
        let e = e.on_hover_cursor(match (sign, way) {
            (0, Way::Time) => egui::CursorIcon::ResizeHorizontal,
            (0, Way::Height) => egui::CursorIcon::ResizeVertical,
            _ => egui::CursorIcon::PointingHand,
        });
        let e = e.on_hover_text(hint).explains("edit.zoom");
        if e.dragged() {
            let d = e.drag_delta();
            let by = if way == Way::Time { d.x } else { d.y };
            let slow = if ui.input(|i| i.modifiers.shift) {
                0.2
            } else {
                1.0
            };
            if by != 0.0 {
                zoom(st, view, way, (by * PULL * slow).exp());
            }
        } else if e.clicked() && sign != 0 {
            let step = match way {
                Way::Time => 1.5,
                Way::Height => STEP,
            };
            zoom(st, view, way, if sign > 0 { step } else { 1.0 / step });
        } else if e.double_clicked() {
            match way {
                Way::Time => st.fit(view, st.lanes.width().max(100.0)),
                Way::Height => st.fit_now = true,
            }
        }
    }
}

fn zoom(st: &mut EditState, view: &SongView, way: Way, factor: f32) {
    match way {
        Way::Time => st.zoom_time(f64::from(factor)),
        Way::Height => st.zoom_height(view, factor),
    }
}

/// -, + or, in the middle, an arrow each way.
fn draw(p: &egui::Painter, c: Pos2, sign: i32, way: Way, s: Stroke) {
    let turn = |x: f32, y: f32| match way {
        Way::Time => c + vec2(x, y),
        Way::Height => c + vec2(y, x),
    };
    if sign == 0 {
        p.line_segment([turn(-7.0, 0.0), turn(7.0, 0.0)], s);
        for end in [-7.0, 7.0f32] {
            let back = end - 3.0 * end.signum();
            p.line_segment([turn(end, 0.0), turn(back, -3.0)], s);
            p.line_segment([turn(end, 0.0), turn(back, 3.0)], s);
        }
        return;
    }
    p.line_segment([c - vec2(3.5, 0.0), c + vec2(3.5, 0.0)], s);
    if sign > 0 {
        p.line_segment([c - vec2(0.0, 3.5), c + vec2(0.0, 3.5)], s);
    }
}
