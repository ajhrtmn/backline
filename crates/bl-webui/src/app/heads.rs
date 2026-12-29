//! Tracks' headers: what's on them and where ([`crate::header`] says that),
//! how high that makes the tracks, and what a header shows when it's too
//! small for all of it. The same controls as on the mixer's strips, sending
//! the same commands.

use super::*;
use crate::cap::{Cap, Tint};
use crate::header::{self, Cell, Counts, Layout, Part};
use bl_commands::HeadersAsk;
use std::rc::Rc;

/// A header as wide as it is to begin with, and how far that goes.
pub(crate) const WIDTH: f32 = 340.0;
const NARROWEST: f32 = 120.0;
const WIDEST: f32 = 900.0;
/// What's left in headers a narrow window makes narrower than they'd be:
/// their tracks stay low, and the rest is behind "+3".
const IN_BRIEF: [Part; 3] = [Part::Name, Part::Switches, Part::Level];
/// The most layouts kept: one for each height there is.
const MOST_KEPT: usize = 64;

/// What the headers have on them, and how big they are.
pub struct Heads {
    pub(crate) parts: Vec<Part>,
    pub(crate) width: f32,
    /// Tracks are as high as their headers need.
    pub(crate) fits: bool,
    /// Something's in a hand: tracks keep the height they have.
    pub(crate) still: bool,
    /// Worked out for a width and what the fullest track has; by height.
    made: (f32, Counts),
    kept: Vec<(f32, Rc<Layout>)>,
}

impl Default for Heads {
    fn default() -> Self {
        Heads {
            parts: header::SETS[1].2.to_vec(),
            width: WIDTH,
            fits: true,
            still: false,
            made: (0.0, Counts::default()),
            kept: Vec::new(),
        }
    }
}

impl Heads {
    fn set_parts(&mut self, parts: &[Part]) {
        self.parts = header::whole(parts);
        self.kept.clear();
    }

    /// While something's dragged: not kept, and not a command yet.
    pub(super) fn show_parts(&mut self, parts: &[Part]) {
        self.set_parts(parts);
    }

    pub(crate) fn set_width(&mut self, w: f32) {
        if w.is_finite() {
            self.width = w.clamp(NARROWEST, WIDEST);
        }
    }

    /// For headers this wide on these tracks. Gives how high they are by
    /// themselves, if tracks fit them.
    pub(crate) fn begin(&mut self, width: f32, nodes: &[NodeView]) -> Option<f32> {
        let most = |of: fn(&NodeView) -> usize| nodes.iter().map(of).max().unwrap_or(0);
        let counts = Counts {
            inserts: most(|n| n.inserts.len()),
            sends: most(|n| n.sends.len()),
        };
        if self.made != (width, counts) {
            self.made = (width, counts);
            self.kept.clear();
        }
        if !self.fits || self.still {
            return None;
        }
        let brief: Vec<Part>;
        let parts = if width < self.width.min(WIDTH) - 1.0 {
            let stays = |p: &&Part| IN_BRIEF.contains(p);
            brief = self.parts.iter().filter(stays).copied().collect();
            &brief
        } else {
            &self.parts
        };
        Some(header::flow(parts, width, counts))
    }

    pub(crate) fn layout(&mut self, height: f32) -> Rc<Layout> {
        if let Some((_, l)) = self.kept.iter().find(|(h, _)| *h == height) {
            return l.clone();
        }
        let (width, counts) = self.made;
        let l = Rc::new(header::arrange(&self.parts, width, height, counts));
        if self.kept.len() >= MOST_KEPT {
            self.kept.clear();
        }
        self.kept.push((height, l.clone()));
        l
    }

    /// As kept between sessions.
    pub(crate) fn prefs(&self) -> String {
        let parts: Vec<_> = self.parts.iter().map(|p| p.as_str()).collect();
        format!(
            "header_parts={}\nheader_width={}\nheader_fit={}\n",
            parts.join(","),
            self.width,
            self.fits
        )
    }

    /// One of those lines; a damaged one is skipped.
    pub(crate) fn apply(&mut self, key: &str, value: &str) {
        match key {
            "header_parts" => {
                let parts: Vec<Part> = value.split(',').filter_map(Part::parse).collect();
                if !parts.is_empty() {
                    self.set_parts(&parts);
                }
            }
            "header_width" => self.set_width(value.trim().parse().unwrap_or(f32::NAN)),
            "header_fit" => self.fits = value.trim() != "false",
            _ => {}
        }
    }
}

impl App {
    /// What a command asks of the headers. What it says, and whether that's
    /// a refusal.
    pub(super) fn headers(&mut self, ask: HeadersAsk) -> (String, bool) {
        let h = &mut self.edit.heads;
        match ask {
            HeadersAsk::Parts(words) => {
                let named = |w: &String| {
                    let set = header::SETS.iter();
                    set.clone()
                        .find(|s| words.len() == 1 && s.0.eq_ignore_ascii_case(w.trim()))
                };
                if let Some(set) = words.first().and_then(named) {
                    h.set_parts(set.2);
                    return (format!("the headers' set is {}", set.1), false);
                }
                let mut parts = Vec::new();
                for w in &words {
                    match Part::parse(w) {
                        Some(p) => parts.push(p),
                        None => {
                            let all = Part::ALL.map(Part::as_str).join(", ");
                            return (format!("\"{w}\" isn't a part of a header: there are {all}, and the sets clean, mix and studio"), true);
                        }
                    }
                }
                h.set_parts(&parts);
                let names: Vec<_> = h.parts.iter().map(|p| p.as_str()).collect();
                (format!("the headers have {}", names.join(", ")), false)
            }
            HeadersAsk::Width(w) => {
                h.set_width(w as f32);
                (format!("the headers are {:.0} points wide", h.width), false)
            }
            HeadersAsk::Arrange(on) => self.arrange_heads(on),
            HeadersAsk::Fit(on) => {
                h.fits = on.unwrap_or(!h.fits);
                if h.fits {
                    self.edit.keep_fitting = false;
                    ("tracks are as high as their headers need".into(), false)
                } else {
                    ("tracks keep the height you give them".into(), false)
                }
            }
        }
    }

    /// Choose what's on the headers, by touch or a right-click.
    pub(super) fn heads_menu(&self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        ui.menu_button("Track headers", |ui| {
            let now = &self.edit.heads.parts;
            for (id, name, parts) in header::SETS {
                if ui.selectable_label(now[..] == *parts, name).clicked() {
                    out.push(format!("header.parts {id}"));
                    ui.close();
                }
            }
            ui.separator();
            // Added last, taken out where it was: that's how they get their
            // order. The menu stays for the next.
            for p in Part::ALL.into_iter().filter(|p| *p != Part::Name) {
                let mut on = now.contains(&p);
                if ui.checkbox(&mut on, p.name()).changed() {
                    let mut parts: Vec<_> = now.iter().copied().filter(|x| *x != p).collect();
                    if on {
                        parts.push(p);
                    }
                    let parts: Vec<_> = parts.iter().map(|p| p.as_str()).collect();
                    out.push(format!("header.parts {}", parts.join(" ")));
                }
            }
            ui.separator();
            for (name, width) in [
                ("Narrow", 160.0),
                ("Standard width", WIDTH),
                ("Wide", 660.0),
            ] {
                if ui.button(name).clicked() {
                    out.push(format!("header.width {width}"));
                    ui.close();
                }
            }
            if ui.button("Arrange…").clicked() {
                out.push("header.arrange on".into());
                ui.close();
            }
            let mut fits = self.edit.heads.fits;
            if ui.checkbox(&mut fits, "As high as they need").changed() {
                out.push(format!("header.fit {}", on_off(fits)));
            }
        });
    }

    /// The edge between the headers and the song, to drag. Drawn after both,
    /// so it has the first say; in the ruler it's wide enough for a finger.
    pub(super) fn heads_edge(&mut self, ui: &mut egui::Ui, area: Rect, x: f32) {
        let t = self.theme.clone();
        let ruler = self.edit.ruler;
        let line = Rect::from_x_y_ranges(x - 3.0..=x + 2.0, area.top() + ruler..=area.bottom());
        let grip = Rect::from_x_y_ranges(x - 9.0..=x + 1.0, area.top()..=area.top() + ruler);
        let mut hot = false;
        for (k, r) in [line, grip].into_iter().enumerate() {
            let id = ui.scope_id().with(("header-width", k));
            let e = ui
                .interact(r, id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text("Drag to make the headers wider or narrower; double-click for the standard width");
            if e.dragged() {
                if let Some(p) = e.interact_pointer_pos() {
                    self.edit.heads.set_width(p.x - area.left());
                }
            }
            if e.double_clicked() {
                self.edit.heads.set_width(WIDTH);
            }
            hot |= e.hovered() || e.dragged();
        }
        let g = ui.painter();
        if hot {
            let ends = [
                egui::pos2(x - 0.5, line.top()),
                egui::pos2(x - 0.5, line.bottom()),
            ];
            g.line_segment(ends, Stroke::new(2.0, t.accent));
        }
        let colour = if hot { t.accent_bright } else { t.muted };
        for by in [-6.0, -3.0] {
            let at = grip.right_center() + vec2(by, 0.0);
            let ends = [at - vec2(0.0, 5.0), at + vec2(0.0, 5.0)];
            g.line_segment(ends, Stroke::new(1.0, colour));
        }
    }

    /// The line with a track's name: a stack's triangle, the name, what's
    /// special about the track, and how many takes and lanes it has.
    pub(super) fn head_name(
        &mut self,
        ui: &mut egui::Ui,
        view: &SongView,
        n: &NodeView,
        selected: bool,
        mut room: Rect,
        out: &mut Vec<String>,
    ) {
        let t = self.theme.clone();
        // Deep in stacks the name still has most of the room.
        room.min.x += (n.depth as f32 * 12.0).min(room.width() * 0.3);
        if is_stack(n) {
            self.fold_mark(ui, view, n, room);
            room.min.x += 16.0;
        }
        let wide = room.width() > 170.0;
        // Frozen or hidden: a word, not colour alone (BL-ENC-01). A summing
        // stack is a bus; an instrument track says what plays its notes.
        let (word, colour) = match (n.frozen, n.away) {
            (1, _) if wide => ("FROZEN", t.accent),
            (1, _) => ("FRZ", t.accent),
            (2.., _) if wide => ("FROZEN · EDITED", t.muted),
            (2.., _) => ("FRZ·ED", t.muted),
            (0, true) if wide => ("HIDDEN", t.muted),
            (0, true) => ("HID", t.muted),
            _ if n.kind == "summing_stack" => ("BUS", t.muted),
            _ if n.kind == "instrument_track" && wide => {
                let plays = n.instrument.as_ref();
                (plays.map_or("no instrument", |i| i.name.as_str()), t.muted)
            }
            _ => ("", t.muted),
        };
        let place = egui::UiBuilder::new()
            .id_salt("name")
            .max_rect(room)
            .layout(egui::Layout::right_to_left(Align::Center));
        ui.scope_builder(place, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // First, so a long name is cut short and doesn't run under them.
            if (n.armed || !n.monitor) && has_monitor(n) {
                self.switches(ui, n, &[monitor_of(n)], out);
            }
            crate::auto_lanes::count(ui, &t, view, &mut self.edit.auto, n);
            crate::take_lanes::count(ui, &t, view, &mut self.edit.take_lanes, n, !wide);
            if !word.is_empty() {
                let short: String = word.chars().take(16).collect();
                let font = FontId::monospace(t.size(0) - 1.0);
                let word = RichText::new(short).font(font).color(colour);
                ui.add(egui::Label::new(word).selectable(false));
            }
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                let name = RichText::new(&n.name).color(if !n.on {
                    t.muted.gamma_multiply(0.5) // off: dimmed (§2m)
                } else if selected {
                    t.accent_bright
                } else {
                    t.text
                });
                let name = if is_stack(n) { name.strong() } else { name };
                // Not selectable: a selectable label takes the click, and
                // the header wouldn't select (UX fix 8).
                ui.add(egui::Label::new(name).truncate().selectable(false))
                    .on_hover_text(&n.path);
            });
        });
    }

    /// Stacks fold like Logic's: the triangle folds this one, Alt-click folds
    /// or opens every stack.
    fn fold_mark(&mut self, ui: &mut egui::Ui, view: &SongView, n: &NodeView, room: Rect) {
        let t = self.theme.clone();
        let folded = self.edit.folded.contains(&n.id);
        let tri = Rect::from_center_size(room.left_center() + vec2(6.0, 0.0), vec2(16.0, 20.0));
        let r = ui
            .interact(tri, ui.scope_id().with(("fold", &n.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Fold or open this stack; Alt-click for every stack")
            .explains("mixer.stack");
        ui.painter().text(
            tri.center(),
            Align2::CENTER_CENTER,
            if folded { "▸" } else { "▾" },
            FontId::proportional(t.size(0)),
            if r.hovered() { t.text } else { t.muted },
        );
        if !r.clicked() {
            return;
        }
        if ui.input(|i| i.modifiers.alt) {
            let stacks = view.nodes.iter().filter(|m| m.kind.ends_with("_stack"));
            let stacks: Vec<String> = stacks.map(|m| m.id.clone()).collect();
            if folded {
                self.edit.folded.clear();
            } else {
                self.edit.folded.extend(stacks);
            }
        } else if !self.edit.folded.remove(&n.id) {
            self.edit.folded.insert(n.id.clone());
        }
    }

    /// `fader.cap`: what it says, and whether that's a refusal.
    pub(super) fn fader_cap(&mut self, cap: Option<&str>, colour: Option<&str>) -> (String, bool) {
        let mut look = self.theme.look;
        if let Some(c) = cap {
            let Some(c) = Cap::parse(c) else {
                let all = Cap::ALL.map(|c| c.name().to_lowercase()).join(", ");
                return (format!("there's no cap \"{c}\": there are {all}"), true);
            };
            look.cap = c;
        }
        if let Some(c) = colour {
            let Some(c) = Tint::parse(c) else {
                let all = Tint::ALL.map(|c| c.name().to_lowercase()).join(", ");
                return (format!("a cap can't be \"{c}\": it can be {all}"), true);
            };
            look.tint = c;
        }
        self.theme.look = look;
        let (cap, tint) = (look.cap.name(), look.tint.name().to_lowercase());
        (format!("faders have the {cap} cap, in {tint}"), false)
    }

    /// Choose the faders' cap from pictures of them.
    pub(super) fn caps_menu(&self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        ui.menu_button("Fader cap", |ui| {
            let now = self.theme.look;
            let mut row = |ui: &mut egui::Ui, look: crate::cap::Look, name: &str, line: String| {
                let (r, resp) = ui.allocate_exact_size(vec2(150.0, 40.0), Sense::click());
                let mut t = self.theme.clone();
                t.look = look;
                let g = ui.painter();
                if look == now || resp.hovered() {
                    let fill = if look == now { t.accent_deep } else { t.raise };
                    g.rect_filled(r, CornerRadius::same(t.radius), fill);
                }
                let at = r.left_center() + vec2(28.0, 0.0);
                let slot = Rect::from_center_size(at, vec2(t.slot, 34.0));
                g.rect_filled(slot, CornerRadius::same(2), t.accent_dim);
                crate::cap::draw(g, &t, at, false, resp.hovered(), false);
                let font = FontId::proportional(t.size(2));
                let at = r.left_center() + vec2(60.0, 0.0);
                g.text(at, Align2::LEFT_CENTER, name, font, t.text);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::RadioButton, true, name));
                if resp.clicked() {
                    out.push(line);
                }
            };
            for cap in Cap::ALL {
                let look = crate::cap::Look { cap, ..now };
                let name = cap.name();
                row(ui, look, name, format!("fader.cap {}", name.to_lowercase()));
            }
            ui.separator();
            for tint in Tint::ALL {
                let look = crate::cap::Look { tint, ..now };
                let name = tint.name();
                let line = format!("fader.cap --colour {}", name.to_lowercase());
                row(ui, look, name, line);
            }
        });
    }

    /// Everything on a track's header but its name line's own: `name` draws
    /// that, in the room it's given.
    pub(super) fn head_parts(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        header: Rect,
        out: &mut Vec<String>,
        mut name: impl FnMut(&mut Self, &mut egui::Ui, Rect, &mut Vec<String>),
    ) {
        let l = self.edit.heads.layout(header.height());
        let mut x = header.left() + header::LEFT;
        let mut level = false;
        for c in &l.columns {
            let tall: f32 =
                c.lines.iter().map(|l| l.height + header::GAP).sum::<f32>() - header::GAP;
            // A single line sits in the middle; more begin at the top.
            let mut y = if c.lines.len() == 1 && c.lines[0].cells[0].rows == 0 {
                let middle = if header.height() <= 60.0 {
                    header.center().y
                } else {
                    header.top() + header::TOP + tall / 2.0
                };
                middle - tall / 2.0
            } else {
                header.top() + ((header.height() - tall) / 2.0).min(header::TOP)
            };
            for line in &c.lines {
                let mut left = x;
                for cell in &line.cells {
                    let wide = match cell.part {
                        Part::Level | Part::Name => {
                            let others = line.cells.iter().filter(|o| *o != cell);
                            c.width - others.map(|o| o.part.width() + 8.0).sum::<f32>()
                        }
                        p if cell.rows > 0 => c.width.max(p.width()),
                        p => p.width(),
                    };
                    let at = Rect::from_min_size(egui::pos2(left, y), vec2(wide, line.height));
                    left += wide + 8.0;
                    if self.arranging.on && self.arranging.track == n.id {
                        self.arranging.places.push((cell.part, at));
                    }
                    match cell.part {
                        Part::Name => {
                            let mut room = at;
                            if !l.folded.is_empty() {
                                let more = Rect::from_min_max(
                                    egui::pos2(at.right() - 28.0, at.top()),
                                    at.max,
                                );
                                room.max.x = more.left() - 4.0;
                                self.unfold(
                                    ui,
                                    n,
                                    more,
                                    &format!("+{}", l.folded.len()),
                                    &l.folded,
                                    out,
                                );
                            }
                            name(self, ui, room, out);
                        }
                        part => {
                            level |= part == Part::Level;
                            self.head_part(ui, n, at, *cell, c.row, out);
                        }
                    }
                }
                y += line.height + header::GAP;
            }
            x += c.width + header::BETWEEN;
        }
        // No room for its level: the meter by itself along the bottom.
        if !level && n.kind != "folder_stack" {
            let foot = header.shrink2(vec2(6.0, 1.0));
            let line = Rect::from_min_max(egui::pos2(foot.left(), foot.bottom() - 3.0), foot.max);
            let reading = self.meters.get(&n.id).copied();
            crate::fader::lying_meter(ui, &self.theme, line, reading.as_ref());
        }
    }

    /// A small button that opens what there's no room for.
    fn unfold(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        at: Rect,
        word: &str,
        parts: &[Part],
        out: &mut Vec<String>,
    ) {
        let t = self.theme.clone();
        let id = ui.scope_id().with(("more", &n.id, parts));
        let r = ui.interact(at.expand2(vec2(2.0, 3.0)), id, Sense::click());
        let g = ui.painter();
        let edge = if r.hovered() { t.accent } else { t.line };
        g.rect(
            at,
            CornerRadius::same(4),
            t.raise,
            Stroke::new(1.0, edge),
            egui::StrokeKind::Inside,
        );
        let font = FontId::proportional(t.size(1));
        g.text(
            at.center(),
            Align2::CENTER_CENTER,
            word,
            font,
            t.accent_bright,
        );
        let names: Vec<_> = parts.iter().map(|p| p.name()).collect();
        let says = format!("{}: {}", n.name, names.join(", "));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &says));
        let r = r.on_hover_text(names.join(", "));
        egui::Popup::menu(&r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(220.0);
                for p in parts {
                    ui.label(RichText::new(p.name()).size(t.size(0)).color(t.muted));
                    match p {
                        Part::Inserts => {
                            let rows = super::inserts::slots_for(n);
                            for i in 0..rows {
                                self.head_slot(ui, n, i, 26.0, out);
                            }
                        }
                        Part::Sends => self.sends(ui, n, out),
                        Part::Routes => {
                            ui.horizontal(|ui| {
                                self.input_picker(ui, n, out);
                            });
                            ui.horizontal(|ui| self.output_picker(ui, n, out));
                        }
                        _ => {
                            let size = vec2(200.0, 28.0);
                            let (at, _) = ui.allocate_exact_size(size, Sense::hover());
                            let cell = Cell { part: *p, rows: 0 };
                            self.head_part(ui, n, at, cell, 26.0, out);
                        }
                    }
                }
            });
    }

    fn head_part(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        at: Rect,
        cell: Cell,
        row: f32,
        out: &mut Vec<String>,
    ) {
        let part = cell.part;
        let place = egui::UiBuilder::new()
            .id_salt(("head", part.as_str()))
            .max_rect(at)
            .layout(egui::Layout::left_to_right(Align::Center));
        match part {
            Part::Name => {}
            Part::Switches => {
                ui.scope_builder(place, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let all = [Kind::Arm, Kind::Mute, Kind::Solo, Kind::Power];
                    self.switches(ui, n, &all, out);
                });
            }
            Part::Level => {
                if n.kind == "folder_stack" {
                    return; // sound goes through none
                }
                let high = 24.0_f32.min(at.height());
                let at = Rect::from_center_size(at.center(), vec2(at.width(), high));
                let draw = |ui: &mut egui::Ui,
                            t: &Theme,
                            id: egui::Id,
                            db: &mut f64,
                            reading: Option<&Reading>| {
                    let mut f = crate::fader::across(ui, t, id, at, db, reading);
                    f.response = f.response.explains("mixer.fader");
                    f
                };
                let (_, rect) = self.level_by(ui, n, "head-fader", out, draw);
                self.head_faders.push((n.id.clone(), rect));
            }
            Part::Pan => {
                if n.kind != "folder_stack" {
                    ui.scope_builder(place, |ui| self.pan_knob(ui, n, 26.0, false, out));
                }
            }
            Part::Inserts | Part::Sends | Part::Routes => {
                let place = place.layout(egui::Layout::top_down(Align::Min));
                ui.scope_builder(place, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    self.head_list(ui, n, cell, row, out);
                });
            }
        }
    }

    /// Rows of a list, and "+2 more" when some don't fit; one row only says
    /// how many there are.
    fn head_list(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        Cell { part, rows }: Cell,
        row: f32,
        out: &mut Vec<String>,
    ) {
        let many = match part {
            Part::Inserts => n.inserts.len(),
            Part::Sends => n.sends.len(),
            _ => 2,
        };
        let size = vec2(ui.available_width(), row);
        // Nothing in it: a quiet place to add the first.
        if many == 0 {
            return match part {
                Part::Inserts => self.head_slot(ui, n, 0, row, out),
                _ => self.head_add_send(ui, n, size, out),
            };
        }
        if rows <= 1 {
            let (at, _) = ui.allocate_exact_size(size, Sense::hover());
            let word = match (part, many) {
                (Part::Routes, _) => format!("{} · {}", n.input, n.output_name),
                (Part::Inserts, 1) => "1 insert".into(),
                (Part::Inserts, k) => format!("{k} inserts"),
                (_, 1) => "1 send".into(),
                (_, k) => format!("{k} sends"),
            };
            return self.unfold(ui, n, at, &word, &[part], out);
        }
        // All of them, or as many as leave a row to say there's more.
        let whole = if many > rows { rows - 1 } else { many };
        for i in 0..whole {
            match part {
                Part::Inserts => self.head_slot(ui, n, i, row, out),
                Part::Sends => self.head_send(ui, n, i, size, out),
                _ => {
                    let (at, _) = ui.allocate_exact_size(size, Sense::hover());
                    let place = egui::UiBuilder::new()
                        .id_salt(("route", i))
                        .max_rect(at)
                        .layout(egui::Layout::left_to_right(Align::Center));
                    ui.scope_builder(place, |ui| match i {
                        0 => self.input_button(ui, n, out),
                        _ => self.output_button(ui, n, out),
                    });
                }
            }
        }
        if many > rows {
            let (at, _) = ui.allocate_exact_size(size, Sense::hover());
            self.unfold(ui, n, at, &format!("+{} more", many - whole), &[part], out);
        } else if many < rows {
            match part {
                Part::Inserts => self.head_slot(ui, n, many, row, out),
                Part::Sends => self.head_add_send(ui, n, size, out),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
impl App {
    /// Low tracks beside a narrow header, for tests of what's on the lanes.
    pub(super) fn low_tracks(&mut self, row: f32) {
        self.edit.heads.fits = false;
        self.edit.heads.set_width(edit::HEADER);
        self.edit.row_height = row;
    }
}

#[cfg(test)]
#[path = "heads_tests.rs"]
mod heads_tests;
