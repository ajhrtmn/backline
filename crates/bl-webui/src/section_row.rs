//! The section row, on top of the ruler (M6-ux, decision 2; M6 piece 10):
//! the parts of the song as blocks with their names. It isn't there while the
//! song has no sections, or when it's hidden. Drag a block to move it with
//! everything in it, drag its ends to mark more or less; tap it for its
//! name, colour and the rest (BL-TCH-01), tap beside one for a new one. Each
//! is one command line, like every other edit.

use crate::edit::TimeRange;
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::quote;
use bl_edit::sections::{bar_of, bar_start, landing, nearest_bar, new_name, room};
use bl_edit::Timeline;
use bl_model::{quarters, Section, TempoMap, MAX_TICK, TICKS_PER_QUARTER};
use bl_web::SongView;
use egui::{
    pos2, vec2, Align2, CornerRadius, CursorIcon, FontId, Popup, PopupCloseBehavior, Rect,
    Response, Sense, SetOpenCommand, Stroke, StrokeKind,
};

/// As high as a finger needs (BL-TCH-02).
pub const HEIGHT: f32 = 24.0;
/// How near an end (points) the pointer is on it.
const GRAB: f32 = 6.0;
/// Narrower than this, a block is all middle.
const ENDS: f32 = 30.0;
/// Letters of another section's name in a menu.
const NAME: usize = 24;
/// Bars in an empty section put in from the menu.
const EMPTY: i64 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    From,
    To,
    /// All of it.
    Whole,
}

/// What the row remembers between frames.
#[derive(Debug, Clone)]
pub struct SectionRow {
    /// Drawn when there's something in it.
    pub shown: bool,
    /// The section being dragged, by id, and by what.
    drag: Option<(String, Part)>,
    /// The name being typed in a section's menu.
    draft: Option<(String, String)>,
    /// Where an empty part of the row was tapped, in ticks.
    beside: i64,
}

impl Default for SectionRow {
    fn default() -> Self {
        SectionRow {
            shown: true,
            drag: None,
            draft: None,
            beside: 0,
        }
    }
}

/// Where the row is, and what's needed to say which place is where.
struct Place<'a> {
    map: &'a TempoMap,
    tl: &'a Timeline,
    row: Rect,
}

impl Place<'_> {
    fn x(&self, tick: i64) -> f32 {
        self.row.left() + self.tl.x_of(self.map.frame(quarters(tick))) as f32
    }

    fn tick(&self, x: f32) -> i64 {
        let at = self.tl.sample_at(f64::from(x - self.row.left())).max(0.0);
        let tick = (self.map.quarter(at) * TICKS_PER_QUARTER as f64).round();
        (tick as i64).clamp(0, MAX_TICK)
    }

    /// A section's block, as far as it's in sight.
    fn block(&self, s: &Section) -> Option<Rect> {
        let (a, b) = (self.x(s.from), self.x(s.to));
        let (a, b) = (a.max(self.row.left()), b.min(self.row.right()));
        (b - a >= 1.0).then(|| Rect::from_x_y_ranges(a..=b, self.row.y_range()))
    }
}

impl SectionRow {
    pub fn height(&self, all: &[Section]) -> f32 {
        if self.shown && !all.is_empty() {
            HEIGHT
        } else {
            0.0
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// Draw the row in `row`, and turn what's done to it into commands.
    /// `area` is the row with the lanes under it: where a section will land
    /// shows all the way down (BL-TCH-03).
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        view: &SongView,
        tl: &Timeline,
        (row, area): (Rect, Rect),
        out: &mut Vec<String>,
    ) {
        let all = &view.sections;
        let at = Place {
            map: &view.tempo,
            tl,
            row,
        };
        let p = ui.painter_at(row);
        p.rect_filled(row, CornerRadius::ZERO, t.panel);
        p.line_segment(
            [row.left_bottom(), row.right_bottom()],
            Stroke::new(1.0, t.line),
        );
        self.beside(ui, view, &at, out);
        // Blocks too narrow to be seen apart, from far away: one's enough.
        let mut drawn = f32::NEG_INFINITY;
        let mut typing = false;
        for (n, s) in all.iter().enumerate() {
            let Some(r) = at.block(s).filter(|r| r.right() - drawn >= 1.0) else {
                continue;
            };
            drawn = r.right();
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("section", &s.id.0)),
                    Sense::click_and_drag(),
                )
                .explains("song.section");
            resp.widget_info(|| {
                let says = format!("{}, section", s.name);
                egui::WidgetInfo::labeled(egui::Role::Button, true, says)
            });
            draw(&p, t, s, r, resp.hovered() || resp.has_focus());
            self.drag(ui, t, all, n, &at, (&resp, area), out);
            typing |= self.tapped(t, all, n, at.map, &resp, out);
        }
        // Its menu went away with a name typed in it: that's its name.
        if !typing {
            if let Some((id, name)) = self.draft.take() {
                let was = all.iter().find(|s| s.id.0 == id);
                if was.is_some_and(|s| s.name != name) {
                    out.push(format!("section.rename {id} {}", quote(&name)));
                }
            }
        }
        let there = |id: &String| all.iter().any(|s| s.id.0 == *id);
        let gone = self.drag.as_ref().is_some_and(|(id, _)| !there(id));
        if gone || !ui.input(|i| i.pointer.any_down()) {
            self.drag = None;
        }
    }

    /// The row beside its blocks: a new section there.
    fn beside(
        &mut self,
        ui: &mut egui::Ui,
        view: &SongView,
        at: &Place<'_>,
        out: &mut Vec<String>,
    ) {
        let id = ui.scope_id().with("section row");
        let resp = ui
            .interact(at.row, id, Sense::click())
            .explains("song.section");
        let tapped = resp.clicked() || resp.secondary_clicked();
        if let Some(p) = resp.interact_pointer_pos().filter(|_| tapped) {
            self.beside = at.tick(p.x);
        }
        let tick = self.beside;
        // Only opened (not toggled) does it stay where it was asked for.
        let open = !Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
        Popup::menu(&resp)
            .open_memory(tapped.then_some(SetOpenCommand::Bool(open)))
            .at_pointer_fixed()
            .show(|ui| new_here(ui, view, tick, out));
    }

    #[allow(clippy::too_many_arguments)]
    fn drag(
        &mut self,
        ui: &egui::Ui,
        t: &Theme,
        all: &[Section],
        n: usize,
        at: &Place<'_>,
        (resp, area): (&Response, Rect),
        out: &mut Vec<String>,
    ) {
        let Some(s) = all.get(n) else { return };
        let part_at = |x: f32| {
            let wide = at.x(s.to) - at.x(s.from) >= ENDS;
            if wide && x - at.x(s.from) <= GRAB {
                Part::From
            } else if wide && at.x(s.to) - x <= GRAB {
                Part::To
            } else {
                Part::Whole
            }
        };
        if resp.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin());
            self.drag = press.map(|p| (s.id.0.clone(), part_at(p.x)));
        }
        let mine = self.drag.as_ref().filter(|d| d.0 == s.id.0).map(|d| d.1);
        match (mine, resp.hover_pos().map(|p| part_at(p.x))) {
            (Some(Part::Whole), _) => ui.ctx().set_cursor_icon(CursorIcon::Grabbing),
            (Some(_), _) | (None, Some(Part::From | Part::To)) => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            _ => {}
        }
        let (Some(part), Some(p)) = (mine, resp.interact_pointer_pos()) else {
            return;
        };
        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
        let g = ui.painter_at(area);
        let line = Stroke::new(2.0, t.accent_bright);
        let down = |x: f32| g.line_segment([pos2(x, area.top()), pos2(x, area.bottom())], line);
        if part == Part::Whole {
            // The block goes along with the hand; where it lands is a line.
            let whole = Rect::from_x_y_ranges(at.x(s.from)..=at.x(s.to), at.row.y_range());
            let along = whole.translate(vec2(p.x - press.x, 0.0));
            g.rect_stroke(
                along,
                CornerRadius::same(3),
                Stroke::new(1.0, t.accent),
                StrokeKind::Inside,
            );
            // By where the hand is, not the block's start: a long section
            // would have to be dragged a long way otherwise.
            if let Some(to) = landing(all, &s.id, at.tick(p.x), at.map) {
                down(at.x(to));
                if resp.drag_stopped() {
                    out.push(format!("section.move {} {to}t", s.id.0));
                }
            }
            return;
        }
        // An end stays between its neighbours, and never meets the other.
        let free = ui.input(|i| i.modifiers.shift);
        let to = at.tick(p.x);
        let to = if free { to } else { nearest_bar(at.map, to) };
        let before = n
            .checked_sub(1)
            .and_then(|n| all.get(n))
            .map_or(0, |s| s.to);
        let after = all.get(n + 1).map_or(MAX_TICK, |s| s.from);
        let (from, to) = match part {
            Part::From => (to.max(before), s.to),
            _ => (s.from, to.min(after)),
        };
        if from < to {
            down(at.x(if part == Part::From { from } else { to }));
            if resp.drag_stopped() && (from, to) != (s.from, s.to) {
                out.push(format!("section.resize {} {from}t {to}t", s.id.0));
            }
        }
    }

    /// A section's menu, opened by a tap. Whether it's open.
    #[allow(clippy::too_many_arguments)]
    fn tapped(
        &mut self,
        t: &Theme,
        all: &[Section],
        n: usize,
        map: &TempoMap,
        resp: &Response,
        out: &mut Vec<String>,
    ) -> bool {
        let Some(s) = all.get(n) else { return false };
        let tapped = resp.clicked() || resp.secondary_clicked();
        let draft = &mut self.draft;
        Popup::menu(resp)
            .open_memory(tapped.then_some(SetOpenCommand::Toggle))
            // There's a name to type in it.
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(220.0);
                ui.spacing_mut().interact_size.y = HEIGHT;
                if draft.as_ref().is_none_or(|d| d.0 != s.id.0) {
                    *draft = Some((s.id.0.clone(), s.name.clone()));
                }
                if let Some((_, name)) = draft {
                    let r = ui.add(egui::TextEdit::singleline(name).hint_text("Name"));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        ui.close();
                    }
                    // Escape closes the menu too, with the name as it was.
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        name.clone_from(&s.name);
                    }
                }
                section_menu(ui, t, all, n, map, out);
            })
            .is_some()
    }
}

/// A block: a soft tint and an edge in its colour, and its name (BL-MON-02).
fn draw(p: &egui::Painter, t: &Theme, s: &Section, r: Rect, lit: bool) {
    let colour = colour_of(t, s.colour);
    let r = Rect::from_min_max(r.min + vec2(0.0, 2.0), r.max - vec2(1.0, 2.0));
    let round = CornerRadius::same(3);
    p.rect_filled(r, round, t.raise);
    p.rect_filled(
        r,
        round,
        colour.gamma_multiply(if lit { 0.4 } else { 0.25 }),
    );
    p.rect_filled(r.with_max_x(r.left() + 3.0), CornerRadius::ZERO, colour);
    if r.width() > 16.0 {
        p.with_clip_rect(r.shrink2(vec2(2.0, 0.0)).intersect(p.clip_rect()))
            .text(
                pos2(r.left() + 7.0, r.center().y),
                Align2::LEFT_CENTER,
                &s.name,
                FontId::proportional(t.size(1)),
                t.text,
            );
    }
}

fn colour_of(t: &Theme, colour: u8) -> egui::Color32 {
    let k = usize::from(colour).checked_sub(1);
    k.and_then(|k| t.tracks.get(k)).copied().unwrap_or(t.muted)
}

/// What a section's menu has below its name.
fn section_menu(
    ui: &mut egui::Ui,
    t: &Theme,
    all: &[Section],
    n: usize,
    map: &TempoMap,
    out: &mut Vec<String>,
) {
    let Some(s) = all.get(n) else { return };
    let id = &s.id.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let names = std::iter::once("none").chain(bl_model::CLIP_COLOURS.iter().copied());
        for (k, name) in names.enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, HEIGHT), Sense::click());
            let is = usize::from(s.colour) == k;
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, is, name)
            });
            let r = r.shrink2(vec2(3.0, 4.0));
            let round = CornerRadius::same(3);
            if k > 0 {
                let c = colour_of(t, k as u8);
                ui.painter().rect_filled(r, round, c);
            }
            let edge = if is || resp.has_focus() {
                t.text
            } else {
                t.line
            };
            let edge = Stroke::new(if is { 2.0 } else { 1.0 }, edge);
            ui.painter()
                .rect_stroke(r, round, edge, StrokeKind::Outside);
            if resp.on_hover_text(name).clicked() {
                out.push(format!("section.colour {id} {name}"));
                ui.close();
            }
        }
    });
    ui.horizontal(|ui| {
        // Its first and last bar; the ends in the row are small for a finger.
        let (first, last) = (bar_of(map, s.from), bar_of(map, s.to - 1));
        let before = n
            .checked_sub(1)
            .and_then(|n| all.get(n))
            .map_or(0, |s| s.to);
        let after = all.get(n + 1).map_or(MAX_TICK, |s| s.from);
        let set = |ui: &mut egui::Ui, now: i64, says: &str| {
            let key = ui.scope_id().with((id, says));
            let mut bar = ui.data(|d| d.get_temp(key)).unwrap_or(now);
            let r = ui.add(egui::DragValue::new(&mut bar).range(1..=bl_model::MAX_METER_BAR));
            let r = r.on_hover_text(says).explains("song.section");
            if r.changed() {
                ui.data_mut(|d| d.insert_temp(key, bar));
            }
            let done = r.drag_stopped() || r.lost_focus();
            if done {
                ui.data_mut(|d| d.remove::<i64>(key));
            }
            (done && bar != now).then_some(bar)
        };
        ui.label("Bars");
        let from = set(ui, first, "Its first bar");
        ui.label("to");
        let to = set(ui, last, "Its last bar");
        let from = from.map(|b| bar_start(map, b).max(before));
        let to = to.map(|b| bar_start(map, b + 1).min(after));
        if from.is_some() || to.is_some() {
            let (from, to) = (from.unwrap_or(s.from), to.unwrap_or(s.to));
            out.push(format!("section.resize {id} {from}t {to}t"));
        }
    });
    ui.separator();
    let mut item = |ui: &mut egui::Ui, on: bool, says: &str, line: String| {
        let r = ui.add_enabled(on, egui::Button::new(says));
        if r.explains("song.section").clicked() {
            out.push(line);
            ui.close();
        }
    };
    let before = n.checked_sub(1).and_then(|n| all.get(n));
    let after = all.get(n + 1);
    for (way, other) in [("before", before), ("after", after)] {
        let Some(o) = other else {
            ui.add_enabled(false, egui::Button::new(format!("Move {way}…")));
            continue;
        };
        let mut name: String = o.name.chars().take(NAME).collect();
        if name.len() < o.name.len() {
            name.push('…');
        }
        let line = format!("section.move {id} --{way} {}", o.id.0);
        item(ui, true, &format!("Move {way} \"{name}\""), line);
    }
    item(ui, true, "Duplicate", format!("section.duplicate {id}"));
    let line = format!(
        "section.insert {} {}t {EMPTY}",
        quote(&new_name(all)),
        s.from
    );
    item(ui, true, "Put 8 empty bars before it", line);
    ui.separator();
    let line = format!("section.remove {id}");
    item(ui, true, "Remove the mark, keep what plays", line);
    let line = format!("section.delete {id}");
    item(ui, true, "Delete it with everything in it", line);
}

/// What a new section's line is, from the bar a tick is in.
fn added(view: &SongView, tick: i64) -> (String, i64, i64) {
    let (from, to) = room(&view.sections, tick, &view.tempo);
    let name = quote(&new_name(&view.sections));
    let line = format!("section.add {name} {from}t {to}t");
    let map = &view.tempo;
    (line, bar_of(map, from), bar_of(map, to - 1))
}

/// The tick a sample is on.
fn tick_of(view: &SongView, sample: i64) -> i64 {
    let q = view.tempo.quarter(sample.max(0) as f64);
    ((q * TICKS_PER_QUARTER as f64).round() as i64).clamp(0, MAX_TICK)
}

/// New sections from a place in the row or the ruler.
fn new_here(ui: &mut egui::Ui, view: &SongView, tick: i64, out: &mut Vec<String>) {
    ui.spacing_mut().interact_size.y = HEIGHT;
    let (line, first, last) = added(view, tick);
    let r = ui.button(format!("New section, bars {first} to {last}"));
    if r.explains("song.section").clicked() {
        out.push(line);
        ui.close();
    }
}

/// The ruler's menu: a section from a place on or over the time selection,
/// and whether the row shows.
pub(crate) fn ruler_menu(
    ui: &mut egui::Ui,
    view: &SongView,
    shown: bool,
    sample: i64,
    selected: Option<&TimeRange>,
    out: &mut Vec<String>,
) {
    ui.separator();
    new_here(ui, view, tick_of(view, sample), out);
    if let Some(r) = selected {
        let b = ui.button("New section over the time selection");
        if b.explains("song.section").clicked() {
            out.push(over(view, r));
            ui.close();
        }
    }
    if !view.sections.is_empty() {
        let (says, on) = if shown {
            ("Hide the section row", "off")
        } else {
            ("Show the section row", "on")
        };
        if ui.button(says).clicked() {
            out.push(format!("section.row {on}"));
            ui.close();
        }
    }
}

fn over(view: &SongView, r: &TimeRange) -> String {
    let (from, to) = (tick_of(view, r.from), tick_of(view, r.to));
    format!(
        "section.add {} {from}t {to}t",
        quote(&new_name(&view.sections))
    )
}

/// What New Section in the menus does: over the time selection, else from
/// the cursor's bar.
pub(crate) fn new_section(view: &SongView, selected: Option<&TimeRange>, cursor: i64) -> String {
    match selected {
        Some(r) => over(view, r),
        None => added(view, tick_of(view, cursor)).0,
    }
}
