//! The scissors tool (plan §2v): a line where the cut will land, and the
//! command that cuts there. A click on a clip cuts it; inside a time
//! selection every selected track is cut at that place; with Alt/Option,
//! every track. In Grid mode the cut goes to the nearest line; with Shift it
//! stays where you point, to the sample when zoomed in that far.

use crate::app::quote;
use crate::edit::{ClipHit, TimeRange};
use bl_edit::Timeline;
use egui::{pos2, vec2, Rect, Stroke};

/// The toolbar's switch beside the scissors, for hands without an Alt key.
pub(crate) const ALL: &str = "All tracks";

/// A cut that a click would make.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cut {
    pub at: i64,
    through: Through,
}

/// Whose clips it goes through.
#[derive(Debug, Clone, PartialEq)]
enum Through {
    Clip(String),
    /// From the first to the last of the tracks selected.
    Tracks(String, String),
    All,
}

impl Cut {
    /// The cut at `at`, a place already on its grid line, with the pointer
    /// on `hit`. `picked` is where the pointer is itself.
    pub fn new(hit: &ClipHit, at: i64, picked: i64, range: Option<&TimeRange>, all: bool) -> Cut {
        let selected = range.filter(|r| (r.from..=r.to).contains(&picked));
        let through = match selected {
            _ if all => Through::All,
            Some(r) => Through::Tracks(r.first.clone(), r.last.clone()),
            None => Through::Clip(hit.clip.id.clone()),
        };
        Cut { at, through }
    }

    pub fn command(&self) -> String {
        let at = self.at;
        match &self.through {
            Through::Clip(id) => format!("clip.split {id} {at}"),
            Through::Tracks(a, b) => format!("clip.cut {at} --tracks {}..{}", quote(a), quote(b)),
            Through::All => format!("clip.cut {at}"),
        }
    }

    /// The line the cut follows: down the clip, or down the rows it goes
    /// through. `rows` are the ones shown, by node id.
    pub fn draw(
        &self,
        painter: &egui::Painter,
        colour: egui::Color32,
        hit: &ClipHit,
        rows: &[(&str, Rect)],
        tl: &Timeline,
        left: f32,
    ) {
        let x = left + tl.x_of(self.at as f64) as f32;
        let row = |id: &str| rows.iter().position(|(n, _)| *n == id);
        let (top, bottom) = match &self.through {
            Through::Clip(_) => (hit.rect.top(), hit.rect.bottom()),
            Through::All => (painter.clip_rect().top(), painter.clip_rect().bottom()),
            // An end that's folded away or gone: up to the edge of what shows.
            Through::Tracks(a, b) => (
                row(a).map_or(painter.clip_rect().top(), |i| rows[i].1.top()),
                row(b).map_or(painter.clip_rect().bottom(), |i| rows[i].1.bottom()),
            ),
        };
        painter.line_segment([pos2(x, top), pos2(x, bottom)], Stroke::new(1.5, colour));
        // Open scissors at the top, their blades on the line.
        icon(
            painter,
            pos2(x, top.max(painter.clip_rect().top()) + 9.0),
            colour,
        );
    }
}

/// Open scissors pointing up, their screw at `pivot`: 14 points wide, 18
/// high.
fn icon(painter: &egui::Painter, pivot: egui::Pos2, colour: egui::Color32) {
    let stroke = Stroke::new(1.5, colour);
    for side in [-1.0, 1.0] {
        let (handle, tip) = (vec2(side * 3.0, 6.0), vec2(side * 3.0, 7.0));
        painter.line_segment([pivot + handle, pivot - tip], stroke);
        painter.circle_stroke(pivot + vec2(side * 4.5, 8.5), 2.5, stroke);
    }
}

/// How wide the toolbar's button is, without its padding.
pub(crate) const ICON: f32 = 16.0;

/// The toolbar's scissors: the picture the cut's line has.
pub(crate) fn button(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let pad = ui.spacing().button_padding.x;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let high = ui.fonts_mut(|f| f.row_height(&font)) + 2.0 * ui.spacing().button_padding.y;
    let high = high.max(ui.spacing().interact_size.y);
    let (r, got) = ui.allocate_exact_size(vec2(ICON + 2.0 * pad, high), egui::Sense::click());
    got.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, "Scissors"));
    let look = ui.style().interact_selectable(&got, on);
    if on || got.hovered() || got.has_focus() {
        let g = ui.painter();
        g.rect(
            r,
            look.corner_radius,
            look.weak_bg_fill,
            look.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
    icon(ui.painter(), r.center() - vec2(0.0, 2.0), look.text_color());
    got
}
