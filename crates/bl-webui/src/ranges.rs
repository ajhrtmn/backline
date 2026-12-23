//! The cycle and the punch range in the ruler's bars. Drag along them to set
//! the cycle, an end of either to move it; the ruler's menu has the rest.
//! Each is one command line, like every other edit.

use crate::edit::TimeRange;
use crate::explain::Explains;
use crate::tempo_row::{named, place};
use crate::theme::Theme;
use bl_edit::{Grid, Timeline};
use bl_web::SongView;
use egui::{pos2, CornerRadius, CursorIcon, Pos2, Rect, Stroke};

/// How near an end (points) the pointer is on it.
const GRAB: f32 = 5.0;
/// Height of the cycle's band, at the top of the ruler's bars.
const BAND: f32 = 10.0;
/// The roll lengths the menu offers; the commands take up to 16.
const ROLLS: [u8; 5] = [0, 1, 2, 4, 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Cycle,
    Punch,
}

impl What {
    fn command(self) -> &'static str {
        match self {
            What::Cycle => "cycle.set",
            What::Punch => "punch.set",
        }
    }
}

/// A range being drawn, or one end of one being moved.
#[derive(Debug, Clone, Copy)]
struct Drag {
    what: What,
    /// The end that stays, in song samples.
    fixed: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Ranges {
    drag: Option<Drag>,
}

type Seen = Option<(i64, i64, bool)>;

/// The end of a range under `x`: which range, and its other end.
fn end_under(view: &SongView, tl: &Timeline, left: f32, x: f32) -> Option<Drag> {
    let near = |s: i64| (left + tl.x_of(s as f64) as f32 - x).abs() <= GRAB;
    let ends = |what, r: Seen| {
        let (from, to, _) = r?;
        let fixed = if near(to) {
            from
        } else if near(from) {
            to
        } else {
            return None;
        };
        Some(Drag { what, fixed })
    };
    // The punch range is inside the cycle more often than round it.
    ends(What::Punch, view.punch).or_else(|| ends(What::Cycle, view.cycle))
}

impl Ranges {
    pub(crate) fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// The ruler was pressed here, and dragged.
    pub(crate) fn grab(
        &mut self,
        view: &SongView,
        grid: &Grid,
        tl: &Timeline,
        row: Rect,
        at: Pos2,
    ) {
        let new = || Drag {
            what: What::Cycle,
            fixed: place(grid, tl, row, at.x, false),
        };
        self.drag = Some(end_under(view, tl, row.left(), at.x).unwrap_or_else(new));
    }

    /// Follow the pointer; `done` when it was let go. Shift lets go of the
    /// grid.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drag(
        &mut self,
        p: &egui::Painter,
        t: &Theme,
        grid: &Grid,
        tl: &Timeline,
        row: Rect,
        at: Option<Pos2>,
        (free, done): (bool, bool),
        out: &mut Vec<String>,
    ) {
        let Some(d) = self.drag else { return };
        if let Some(at) = at {
            let to = place(grid, tl, row, at.x, free);
            let (a, b) = (d.fixed.min(to), d.fixed.max(to));
            band(p, t, tl, row, d.what, (a, b, true));
            if done && b > a {
                let line = d.what.command();
                out.push(format!(
                    "{line} --from {} --to {}",
                    named(grid, a),
                    named(grid, b)
                ));
            }
        }
        if done {
            self.drag = None;
        }
    }

    /// Draw both ranges, under the bar numbers.
    pub(crate) fn show(
        &self,
        ui: &egui::Ui,
        t: &Theme,
        view: &SongView,
        tl: &Timeline,
        row: Rect,
        hover: Option<Pos2>,
    ) {
        let p = &ui.painter_at(row);
        let moving = self.drag.map(|d| d.what);
        for (what, r) in [(What::Cycle, view.cycle), (What::Punch, view.punch)] {
            if let Some(r) = r.filter(|_| moving != Some(what)) {
                band(p, t, tl, row, what, r);
            }
        }
        let over = hover.filter(|h| row.contains(*h));
        let on_end = over.is_some_and(|h| end_under(view, tl, row.left(), h.x).is_some());
        if self.busy() || on_end {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if over.is_some() {
            crate::explain::here(ui.ctx(), "song.cycle");
        }
    }
}

fn band(p: &egui::Painter, t: &Theme, tl: &Timeline, row: Rect, what: What, r: (i64, i64, bool)) {
    let x = |s: i64| row.left() + tl.x_of(s as f64) as f32;
    // Drawn in what's seen, however far a range goes on.
    let (a, b) = (x(r.0).max(row.left() - 2.0), x(r.1).min(row.right() + 2.0));
    if b < row.left() || a > row.right() || b < a {
        return;
    }
    match what {
        What::Cycle => {
            let colour = if r.2 { t.accent_deep } else { t.line };
            let top = Rect::from_min_max(pos2(a, row.top()), pos2(b, row.top() + BAND));
            p.rect_filled(top, CornerRadius::ZERO, colour);
            let edge = Stroke::new(1.0, if r.2 { t.accent } else { t.muted });
            for x in [a, b] {
                p.line_segment([pos2(x, row.top()), pos2(x, row.top() + BAND)], edge);
            }
        }
        What::Punch => {
            // Brackets along the bottom.
            let edge = Stroke::new(2.0, if r.2 { t.signal } else { t.muted });
            let y = row.bottom() - 1.0;
            p.line_segment([pos2(a, y), pos2(b, y)], edge);
            for x in [a, b] {
                p.line_segment([pos2(x, row.top() + BAND), pos2(x, y)], edge);
            }
        }
    }
}

/// The ruler's menu, below the tempo and meter: both ranges and the rolls.
pub(crate) fn menu(
    ui: &mut egui::Ui,
    view: &SongView,
    selected: Option<&TimeRange>,
    out: &mut Vec<String>,
) {
    ui.separator();
    let ranges = [
        ("Cycle", "cycle", "song.cycle", view.cycle),
        ("Punch in and out", "punch", "song.punch", view.punch),
    ];
    for (name, command, topic, range) in ranges {
        if let Some((_, _, on)) = range {
            let mut on = on;
            if ui.checkbox(&mut on, name).explains(topic).clicked() {
                out.push(format!("{command} {}", if on { "on" } else { "off" }));
                ui.close();
            }
        }
        if let Some(r) = selected {
            let said = format!("{name} over the time selection");
            if ui.button(said).explains(topic).clicked() {
                out.push(format!("{command}.set --from {} --to {}", r.from, r.to));
                ui.close();
            }
        }
        if range.is_some() && ui.button(format!("Remove the {command} range")).clicked() {
            out.push(format!("{command}.clear"));
            ui.close();
        }
    }
    let rolls = [
        ("Pre-roll", "preroll", view.pre_roll_bars),
        ("Post-roll", "postroll", view.post_roll_bars),
    ];
    for (name, command, now) in rolls {
        ui.menu_button(format!("{name}: {}", bars(now)), |ui| {
            for n in ROLLS {
                if ui.selectable_label(now == n, bars(n)).clicked() {
                    out.push(format!("{command} {n}"));
                    ui.close();
                }
            }
        })
        .response
        .explains("song.preroll");
    }
}

fn bars(n: u8) -> String {
    match n {
        0 => "none".into(),
        1 => "1 bar".into(),
        n => format!("{n} bars"),
    }
}

/// What the Cycle key and button do: on or off, or with no range yet, set
/// one: the time selection, or four bars from the cursor's.
pub(crate) fn toggle(view: &SongView, selected: Option<&TimeRange>, cursor: i64) -> String {
    if view.cycle.is_some() {
        return "cycle".into();
    }
    if let Some(r) = selected {
        return format!("cycle.set --from {} --to {}", r.from, r.to);
    }
    let map = &view.tempo;
    let bar = map.bar_beat(map.quarter(cursor.max(0) as f64)).bar;
    format!("cycle.set --from {bar}.1 --to {}.1", bar + 4)
}
