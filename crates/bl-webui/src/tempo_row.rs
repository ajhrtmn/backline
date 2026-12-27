//! The tempo and meter row of the ruler (M6-ux, decision 2): where they
//! change, the tempo in figures and ramps as a slope. It isn't there while
//! the song has one tempo and one meter, or when it's hidden. Drag a tempo
//! change to move it, double-click to add one, right-click for the rest;
//! each is one command line, like every other edit.

use crate::explain::Explains;
use crate::theme::Theme;
use bl_edit::{Division, Grid, Timeline};
use bl_model::{quarters, Meter, TempoChange, TempoMap, TICKS_PER_QUARTER};
use egui::{pos2, vec2, Align2, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke};
use std::sync::Arc;

pub const HEIGHT: f32 = 18.0;
/// How near a change (points) the pointer is on it.
const GRAB: f32 = 6.0;
/// The meters the menu offers; the command takes any.
const METERS: [&str; 8] = ["2/4", "3/4", "4/4", "5/4", "3/8", "6/8", "7/8", "12/8"];

/// What the row remembers between frames.
#[derive(Debug, Clone)]
pub struct TempoRow {
    /// Drawn when there's something in it.
    pub shown: bool,
    /// The tempo change being dragged, by id.
    drag: Option<String>,
    /// What the open menu is about.
    menu: Option<Spot>,
    /// The tempo in the open menu, until it's let go.
    draft: Option<f64>,
}

impl Default for TempoRow {
    fn default() -> Self {
        TempoRow {
            shown: true,
            drag: None,
            menu: None,
            draft: None,
        }
    }
}

/// A place in the ruler that was right-clicked.
#[derive(Debug, Clone)]
pub struct Spot {
    /// The nearest grid line, in song samples.
    at: i64,
    /// The tempo change there, if there's one.
    tempo: Option<TempoChange>,
}

impl TempoRow {
    pub fn height(&self, map: &TempoMap) -> f32 {
        let empty = map.tempos().len() < 2 && map.meters().len() < 2;
        if self.shown && !empty {
            HEIGHT
        } else {
            0.0
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// The ruler was right-clicked here (anywhere in it), or something
    /// that isn't the ruler was.
    pub(crate) fn ask(&mut self, spot: Option<Spot>) {
        self.menu = spot;
        self.draft = None;
    }

    pub(crate) fn asked(&self) -> bool {
        self.menu.is_some()
    }

    /// Where that was, in song samples.
    pub(crate) fn place(&self) -> Option<i64> {
        self.menu.as_ref().map(|s| s.at)
    }

    /// Draw the row in `row`, and turn what's done to it into commands.
    /// `grid` is where changes land; Shift lets go of it.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        grid: &Grid,
        tl: &Timeline,
        row: Rect,
        out: &mut Vec<String>,
    ) {
        let map = grid.map().clone();
        let resp = ui
            .interact(
                row,
                ui.scope_id().with("tempo row"),
                Sense::click_and_drag(),
            )
            .explains("song.tempochange");
        let p = ui.painter_at(row);
        draw(&p, t, &map, tl, row);

        let under = |at: Pos2| under(&map, tl, row, at.x);
        let hover = resp.hover_pos();
        if self.busy() || hover.is_some_and(|h| under(h).is_some_and(|c| c.at > 0)) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin());
            // The song's first tempo stays at its start.
            let c = press.and_then(under).filter(|c| c.at > 0);
            self.drag = c.map(|c| c.id.0.clone());
        }
        if let (Some(id), Some(at)) = (self.drag.clone(), resp.interact_pointer_pos()) {
            let free = ui.input(|i| i.modifiers.shift);
            let to = place(grid, tl, row, at.x, free);
            let x = row.left() + tl.x_of(to as f64) as f32;
            p.line_segment(
                [pos2(x, row.top()), pos2(x, row.bottom())],
                Stroke::new(2.0, t.accent_bright),
            );
            let there = map.sample(map.quarter(to as f64)) == to;
            if resp.drag_stopped() && there {
                let was = map.tempos().iter().find(|c| c.id.0 == id);
                if was.is_some_and(|c| map.sample(quarters(c.at)) != to) {
                    out.push(format!("tempo.move {id} {}", named(grid, to)));
                }
            }
        }
        if resp.drag_stopped() || !resp.dragged() {
            self.drag = None;
        }
        let pointed = resp.interact_pointer_pos().or(hover);
        if let Some(at) = pointed.filter(|_| resp.double_clicked()) {
            let to = place(grid, tl, row, at.x, false);
            let bpm = map.bpm_at(map.quarter(to as f64));
            out.push(format!("tempo.add {} {}", named(grid, to), figures(bpm)));
        }
        if let Some(at) = pointed.filter(|_| resp.secondary_clicked()) {
            let spot = spot(grid, tl, row, at.x);
            self.ask(Some(spot));
        }
        if self.asked() {
            ruler_popup(&resp).show(|ui| self.menu(ui, grid, out));
        }
    }

    /// The ruler's menu: the tempo and the meter from a place on.
    pub(crate) fn menu(&mut self, ui: &mut egui::Ui, grid: &Grid, out: &mut Vec<String>) {
        let Some(spot) = self.menu.clone() else {
            return;
        };
        let map = grid.map();
        let here = named(grid, spot.at);
        let q = map.quarter(spot.at as f64);
        let now = spot.tempo.as_ref().map_or_else(|| map.bpm_at(q), |c| c.bpm);
        ui.horizontal(|ui| {
            let from = spot
                .tempo
                .as_ref()
                .map_or(spot.at, |c| map.sample(quarters(c.at)));
            ui.label(format!("Tempo from {}", grid.bar_beat(from)));
            let mut bpm = self.draft.unwrap_or(now);
            let r = ui
                .add(
                    egui::DragValue::new(&mut bpm)
                        .speed(0.25)
                        .range(20.0..=999.0)
                        .max_decimals(2),
                )
                .on_hover_text("Drag it, or click and type")
                .explains("song.tempochange");
            if r.changed() {
                self.draft = Some(bpm);
            }
            let set = (r.drag_stopped() || r.lost_focus()).then(|| self.draft.take());
            if let Some(Some(bpm)) = set {
                let ramp = spot.tempo.as_ref().is_some_and(|c| c.ramp);
                let ramp = if ramp { " --ramp" } else { "" };
                // By its exact place in ticks, wherever it is.
                out.push(match &spot.tempo {
                    Some(c) if c.at == 0 => format!("song.tempo {}", figures(bpm)),
                    Some(c) => {
                        let at = map.sample(quarters(c.at));
                        format!("tempo.add {} {}{ramp}", named(grid, at), figures(bpm))
                    }
                    None => format!("tempo.add {here} {}", figures(bpm)),
                });
                ui.close();
            }
        });
        if let Some(c) = &spot.tempo {
            let mut ramp = c.ramp;
            if ui
                .checkbox(&mut ramp, "Ramp to the next change")
                .explains("song.tempochange")
                .clicked()
            {
                let on = if ramp { "on" } else { "off" };
                out.push(format!("tempo.ramp {} {on}", c.id.0));
                ui.close();
            }
            if c.at > 0 && ui.button("Remove this tempo change").clicked() {
                out.push(format!("tempo.remove {}", c.id.0));
                ui.close();
            }
        }
        ui.separator();
        let bar = map.bar_beat(q + 1e-6).bar;
        ui.menu_button(format!("Meter from bar {bar}"), |ui| {
            let is = map.meter_of_bar(bar).to_string();
            for m in METERS {
                if ui.selectable_label(is == m, m).clicked() {
                    out.push(match bar {
                        1 => format!("song.meter {m}"),
                        _ => format!("meter.add {bar} {m}"),
                    });
                    ui.close();
                }
            }
        })
        .response
        .explains("song.meterchange");
        if bar > 1
            && map.meters().iter().any(|m| m.bar == bar)
            && ui.button("Remove this meter change").clicked()
        {
            out.push(format!("meter.remove {bar}"));
            ui.close();
        }
        if map.tempos().len() > 1 || map.meters().len() > 1 {
            ui.separator();
            let (said, on) = if self.shown {
                ("Hide the tempo and meter row", "off")
            } else {
                ("Show the tempo and meter row", "on")
            };
            if ui.button(said).clicked() {
                out.push(format!("tempo.row {on}"));
                ui.close();
            }
        }
    }
}

/// The ruler's menu has a tempo to click and type, so a click in it doesn't
/// close it: what's chosen does.
pub(crate) fn ruler_popup(resp: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::context_menu(resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// The place in the ruler at `x`, for the menu.
pub(crate) fn spot(grid: &Grid, tl: &Timeline, row: Rect, x: f32) -> Spot {
    Spot {
        at: place(grid, tl, row, x, false),
        tempo: under(grid.map(), tl, row, x).cloned(),
    }
}

/// Where in the song `x` is: the nearest grid line, or beat when the grid is
/// coarser.
pub(crate) fn place(grid: &Grid, tl: &Timeline, row: Rect, x: f32, free: bool) -> i64 {
    let at = tl.sample_index_at(f64::from(x - row.left())).max(0);
    if free {
        return at;
    }
    let beats = match grid.division {
        Division::Bar => Grid::new(Division::Quarter, grid.map().clone()),
        _ => grid.clone(),
    };
    beats.snap(at).max(0)
}

/// "5.1" when that's exactly it, else the sample.
pub(crate) fn named(grid: &Grid, at: i64) -> String {
    let name = grid.bar_beat(at);
    if grid.at_bar_beat(&name) == Some(at) {
        name
    } else {
        at.to_string()
    }
}

fn figures(bpm: f64) -> String {
    format!("{}", (bpm * 100.0).round() / 100.0)
}

/// The changes from `from` to `to` (samples), and the one in force at
/// `from`.
fn between(map: &TempoMap, from: f64, to: f64) -> &[TempoChange] {
    let tick = |s: f64| map.quarter(s) * TICKS_PER_QUARTER as f64;
    let (a, b) = (tick(from), tick(to));
    let all = map.tempos();
    let first = all.partition_point(|c| c.at as f64 <= a).saturating_sub(1);
    let last = all.partition_point(|c| c.at as f64 <= b);
    &all[first..last.max(first)]
}

fn under<'a>(map: &'a TempoMap, tl: &Timeline, row: Rect, x: f32) -> Option<&'a TempoChange> {
    let sample = |x: f32| tl.sample_at(f64::from(x - row.left()));
    let far = |c: &&TempoChange| {
        let at = row.left() + tl.x_of(map.frame(quarters(c.at))) as f32;
        (at - x).abs()
    };
    between(map, sample(x - GRAB), sample(x + GRAB))
        .iter()
        .filter(|c| far(c) <= GRAB)
        .min_by(|a, b| far(a).total_cmp(&far(b)))
}

fn draw(p: &egui::Painter, t: &Theme, map: &Arc<TempoMap>, tl: &Timeline, row: Rect) {
    p.rect_filled(row, CornerRadius::ZERO, t.panel);
    p.line_segment(
        [row.left_bottom(), row.right_bottom()],
        Stroke::new(1.0, t.line),
    );
    let x_of = |q: f64| row.left() + tl.x_of(map.frame(q)) as f32;
    let (from, to) = (tl.sample_at(0.0), tl.sample_at(f64::from(row.width())));
    let font = FontId::monospace(t.size(0));
    // Labels in order along the row, each only where there's room.
    let mut free = row.left();
    let mut label = |x: f32, text: String, colour| {
        // One off the left edge stays in sight while it's in force.
        let x = x.max(row.left()) + 3.0;
        if x < free {
            return;
        }
        let g = p.layout_no_wrap(text, font.clone(), colour);
        free = x + g.size().x + 4.0;
        p.galley(pos2(x, row.center().y - g.size().y / 2.0), g, colour);
    };

    let tempos = between(map, from, to);
    let bars = (
        map.bar_beat(map.quarter(from)).bar,
        map.bar_beat(map.quarter(to)).bar,
    );
    let meters = map.meters();
    let first = meters
        .partition_point(|m| m.bar <= bars.0)
        .saturating_sub(1);
    let mut meters = meters[first..]
        .iter()
        .take_while(|m| m.bar <= bars.1)
        .map(|m| (map.bar_quarter(m.bar), m.meter))
        .peekable();
    let mut drawn = f32::NEG_INFINITY;
    let mut tick = |x: f32, colour| {
        // Thousands of changes in a few points are one line.
        if x - drawn >= 1.0 {
            drawn = x;
            p.line_segment(
                [pos2(x, row.top() + 2.0), pos2(x, row.bottom())],
                Stroke::new(1.0, colour),
            );
        }
    };
    let meter = |q: f64, m: Meter, label: &mut dyn FnMut(f32, String, egui::Color32)| {
        let x = x_of(q);
        label(x, m.to_string(), t.muted);
        x
    };
    for (i, c) in tempos.iter().enumerate() {
        let q = quarters(c.at);
        while let Some((at, m)) = meters.next_if(|m| m.0 <= q) {
            let x = meter(at, m, &mut label);
            tick(x, t.muted);
        }
        let x = x_of(q);
        tick(x, t.accent);
        label(x, figures(c.bpm), t.accent);
        // A ramp: a slope from this tempo to the next, up or down.
        let next = tempos.get(i + 1).or_else(|| next_after(map, c));
        if let Some(n) = next.filter(|_| c.ramp) {
            let end = x_of(quarters(n.at));
            if end - x >= 3.0 {
                let (low, high) = (row.bottom() - 3.0, row.top() + 3.0);
                let (a, b) = if n.bpm >= c.bpm {
                    (low, high)
                } else {
                    (high, low)
                };
                p.line_segment([pos2(x, a), pos2(end, b)], Stroke::new(1.0, t.accent));
            }
        }
    }
    for (at, m) in meters {
        let x = meter(at, m, &mut label);
        tick(x, t.muted);
    }
}

fn next_after<'a>(map: &'a TempoMap, c: &TempoChange) -> Option<&'a TempoChange> {
    let all = map.tempos();
    all.get(all.partition_point(|x| x.at <= c.at))
}

/// The mark on a clip that keeps its own time: a small clock and the words
/// (BL-ENC-01).
pub(crate) fn own_time_mark(p: &egui::Painter, t: &Theme, clip: Rect) {
    if clip.width() < 16.0 || clip.height() < 14.0 {
        return;
    }
    let left = clip.left().max(p.clip_rect().left());
    let c = pos2(left + 9.0, clip.top() + 10.0);
    let line = Stroke::new(1.0, t.text);
    p.circle(c, 4.5, t.bg, line);
    p.line_segment([c, c - vec2(0.0, 3.0)], line);
    p.line_segment([c, c + vec2(2.0, 0.0)], line);
    if clip.right() - left > 70.0 {
        p.text(
            c + vec2(8.0, 0.0),
            Align2::LEFT_CENTER,
            "own time",
            FontId::proportional(t.size(0)),
            t.text,
        );
    }
}
