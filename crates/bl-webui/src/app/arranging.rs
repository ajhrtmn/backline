//! Arrange: what's on the tracks' headers, by hand (docs/milestones/M6b-ux.md,
//! "customizing is something you see and grab"). The parts of a real header
//! lift: one is dragged to its place, dragged off, or pulled in from the
//! tray beside it, where the ready-made sets and the fader caps are pictures
//! to tap. Every track follows while you drag. What's let go of is a command
//! like any other (`header.parts`), and the tray's Undo takes back a step.
//! The tray's other side is how the whole window looks ([`super::looks`]).

use super::*;
use crate::cap::{Cap, Tint};
use crate::header::{self, Part};
use egui::Pos2;

const TRAY: f32 = 324.0;

#[derive(Default)]
pub struct Arranging {
    pub(crate) on: bool,
    /// The tray shows themes and caps, and the headers are left alone.
    pub(crate) look: bool,
    /// What's held, how it was before, and where the parts were then: they
    /// say where it goes, so nothing slips away under the hand.
    held: Option<Held>,
    /// Where the parts are on the header that's arranged, as it was drawn.
    pub(crate) places: Vec<(Part, Rect)>,
    /// That header's track.
    pub(crate) track: String,
}

#[derive(Clone)]
struct Held {
    part: Part,
    was: Vec<Part>,
    places: Vec<(Part, Rect)>,
}

impl Arranging {
    /// Open the tray on its themes.
    pub(super) fn show_looks(&mut self) {
        self.on = true;
        self.look = true;
        self.held = None;
        self.places.clear();
    }
}

impl App {
    /// `header.arrange`: what it says, and whether that's a refusal.
    pub(super) fn arrange_heads(&mut self, on: Option<bool>) -> (String, bool) {
        let a = &mut self.arranging;
        let look = std::mem::take(&mut a.look);
        a.on = on.unwrap_or(!a.on || look);
        a.held = None;
        let said = if a.on {
            self.edit.heads.fits = true;
            self.edit.keep_fitting = false;
            "drag the parts of a track's header to where you want them; Done when you're happy"
        } else {
            a.places.clear();
            "the window is as you left it"
        };
        (said.into(), false)
    }

    /// Which header is the one to arrange: the selected track's if it's in
    /// sight, else the first that has everything.
    pub(super) fn arranged_track(&mut self, rows: &[(usize, Rect)], view: &SongView, body: Rect) {
        self.arranging.places.clear();
        if !self.arranging.on || self.arranging.look {
            self.arranging.track.clear();
            return;
        }
        // While something's held it stays the one.
        if self.arranging.held.is_some() {
            return;
        }
        let whole = |r: &Rect| r.top() >= body.top() - 0.5 && r.bottom() <= body.bottom() + 0.5;
        let seen = rows.iter().filter(|(_, r)| whole(r));
        let seen: Vec<&NodeView> = seen.map(|(i, _)| &view.nodes[*i]).collect();
        let chosen = self.edit.selected_track.as_deref();
        let one = seen.iter().find(|n| Some(n.id.as_str()) == chosen);
        let one = one.or_else(|| seen.iter().find(|n| !is_stack(n)));
        let one = one.or(seen.first());
        self.arranging.track = one.map_or_else(String::new, |n| n.id.clone());
    }

    /// The parts of that header, to be grabbed, and the tray. Drawn after
    /// everything on the headers and lanes, so it has the first say.
    pub(super) fn arrange(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        edge: f32,
        out: &mut Vec<String>,
    ) {
        if !self.arranging.on || self.arranging.look {
            return;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            match self.arranging.held.take() {
                Some(h) => self.edit.heads.show_parts(&h.was),
                None => self.arranging.on = false,
            }
        }
        let t = self.theme.clone();
        let heads = Rect::from_min_max(area.min, egui::pos2(edge, area.bottom()));
        let places = std::mem::take(&mut self.arranging.places);
        for (part, r) in &places {
            let held = self
                .arranging
                .held
                .as_ref()
                .is_some_and(|h| h.part == *part);
            let id = ui.scope_id().with(("arrange", part.as_str()));
            let e = ui
                .interact(r.expand(2.0), id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            let g = ui.painter();
            let lit = held || e.hovered();
            let round = CornerRadius::same(5);
            g.rect_filled(
                r.expand(2.0),
                round,
                t.accent.gamma_multiply(if lit { 0.28 } else { 0.10 }),
            );
            let edge = Stroke::new(
                if lit { 2.0 } else { 1.0 },
                if lit { t.accent_bright } else { t.accent_dim },
            );
            g.rect_stroke(r.expand(2.0), round, edge, egui::StrokeKind::Inside);
            e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, part.name()));
            self.lifted(&e, *part, &places);
        }
        let wide = TRAY.min(area.width() - 24.0).max(120.0);
        let left = (edge + 16.0)
            .min(area.right() - wide - 12.0)
            .max(area.left() + 8.0);
        let top = area.top() + self.edit.ruler + 12.0;
        let room = Rect::from_min_max(
            egui::pos2(left, top),
            egui::pos2(left + wide, area.bottom() - 12.0),
        );
        self.tray(ui.ctx(), room, &places, &t, out);
        self.carry_part(ui, heads, &t, out);
        self.arranging.places = places;
        self.edit.heads.still = self.arranging.held.is_some();
    }

    /// Something's taken hold of, on the header or in the tray.
    fn lifted(&mut self, e: &egui::Response, part: Part, places: &[(Part, Rect)]) {
        if e.drag_started() && self.arranging.held.is_none() {
            self.arranging.held = Some(Held {
                part,
                was: self.edit.heads.parts.clone(),
                places: places.to_vec(),
            });
        }
    }

    /// What's held follows the hand, and every header shows what letting go
    /// here would do.
    fn carry_part(&mut self, ui: &mut egui::Ui, heads: Rect, t: &Theme, out: &mut Vec<String>) {
        let Some(Held { part, was, places }) = self.arranging.held.clone() else {
            return;
        };
        let (at, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let Some(at) = at else { return };
        let over = heads.expand(8.0).contains(at);
        let to = over.then(|| {
            let others = places.iter().filter(|p| p.0 != part);
            let others: Vec<Rect> = in_order(others, &was);
            header::spot(&others, near_row(at, &others))
        });
        // The name stays, so off the headers it's back where it was.
        let now = match to {
            None if part == Part::Name => was.clone(),
            _ => header::moved(&was, part, to),
        };
        // Off the headers it's shown as gone, but stays in the hand.
        if now != self.edit.heads.parts {
            self.edit.heads.show_parts(&now);
            ui.ctx().request_repaint();
        }
        let gone = to.is_none() && part != Part::Name;
        ghost(ui, t, at, part.name(), gone);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if down {
            return;
        }
        self.arranging.held = None;
        self.edit.heads.show_parts(&was);
        if now != was {
            out.push(say(&now));
        }
    }

    /// The tray with the themes, over any view: at the right, or the lower
    /// half of a narrow window, so what changes is seen.
    pub(super) fn look_tray(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        start: bool,
        out: &mut Vec<String>,
    ) {
        let a = &self.arranging;
        if !a.on || !(a.look || (self.tab == View::Mixer && !start)) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            out.push("header.arrange off".into());
        }
        self.arranging.look = true;
        // What's in the middle can be wider than a narrow window.
        let area = area.intersect(ctx.content_rect());
        let room = if area.width() < 2.0 * TRAY {
            Rect::from_min_max(egui::pos2(area.left(), area.center().y), area.max)
        } else {
            let wide = area.right() - TRAY - 12.0;
            Rect::from_min_max(
                egui::pos2(wide, area.top() + 12.0),
                area.max - vec2(12.0, 12.0),
            )
        };
        let t = self.theme.clone();
        self.tray(ctx, room, &[], &t, out);
    }

    fn tray(
        &mut self,
        ctx: &egui::Context,
        room: Rect,
        places: &[(Part, Rect)],
        t: &Theme,
        out: &mut Vec<String>,
    ) {
        let look = self.arranging.look;
        let size = vec2(
            room.width().clamp(80.0, 2.0 * TRAY),
            room.height().max(80.0),
        );
        // One for each side: an area keeps the size it had.
        let id = egui::Id::unique(("arrange tray", look));
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(room.min)
            .default_size(size)
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(t.raise)
                    .stroke(Stroke::new(1.0, t.accent_dim))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(14));
                frame.show(ui, |ui| {
                    ui.set_width(size.x - 28.0);
                    self.tray_sides(ui, t, out);
                    // Undo and Done stay in sight under what scrolls.
                    let most = (size.y - 28.0 - 44.0 - 52.0).max(24.0);
                    egui::ScrollArea::vertical()
                        .max_height(most)
                        .min_scrolled_height(most)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            if look {
                                self.tray_look(ui, t, out);
                            } else {
                                self.tray_parts(ui, places, t, out);
                            }
                        });
                    self.tray_end(ui, out);
                });
            });
    }

    /// The tray's two sides.
    fn tray_sides(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let look = self.arranging.look;
        ui.horizontal(|ui| {
            if chip(ui, t, "Look", look).explains("look").clicked() && !look {
                out.push("theme".into());
            }
            if chip(ui, t, "Headers", !look).clicked() && look {
                // They're on the tracks.
                self.tab = View::Tracks;
                self.saved.open = false;
                out.push("header.arrange on".into());
            }
        });
        ui.add_space(4.0);
    }

    fn tray_parts(
        &mut self,
        ui: &mut egui::Ui,
        places: &[(Part, Rect)],
        t: &Theme,
        out: &mut Vec<String>,
    ) {
        ui.label(
            RichText::new("Arrange your track headers")
                .size(t.size(4))
                .strong(),
        );
        ui.label(
            RichText::new("Drag a part to move it. Drag it off to take it away.").color(t.muted),
        );
        let head = |ui: &mut egui::Ui, s: &str| {
            ui.add_space(4.0);
            ui.label(RichText::new(s).size(t.size(0)).color(t.muted));
        };
        let now = self.edit.heads.parts.clone();
        let rest: Vec<Part> = Part::ALL.into_iter().filter(|p| !now.contains(p)).collect();
        head(
            ui,
            if rest.is_empty() {
                "EVERYTHING IS ON THE HEADERS"
            } else {
                "DRAG IN, OR TAP"
            },
        );
        ui.horizontal_wrapped(|ui| {
            for p in rest {
                let e = chip(ui, t, &format!("+ {}", p.name()), false);
                self.lifted(&e, p, places);
                if e.clicked() {
                    out.push(say(&header::moved(&now, p, Some(now.len()))));
                }
            }
        });
        head(ui, "START FROM");
        ui.horizontal_wrapped(|ui| {
            for (id, name, parts) in header::SETS {
                let on = now[..] == *parts;
                if chip(ui, t, name, on).clicked() && !on {
                    out.push(format!("header.parts {id}"));
                }
            }
        });
    }

    pub(super) fn tray_caps(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        ui.add_space(4.0);
        ui.label(RichText::new("FADERS").size(t.size(0)).color(t.muted));
        let now = t.look;
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for cap in Cap::ALL {
                let look = crate::cap::Look { cap, ..now };
                if pictured(ui, t, look, look == now, cap.name()) {
                    picked = Some(format!("fader.cap {}", cap.name().to_lowercase()));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for tint in Tint::ALL {
                let on = tint == now.tint;
                let name = if tint == Tint::Track {
                    "The track's"
                } else {
                    tint.name()
                };
                if chip(ui, t, name, on).clicked() && !on {
                    let line = format!("fader.cap --colour {}", tint.name().to_lowercase());
                    picked = Some(line);
                }
            }
        });
        if let Some(line) = picked {
            out.push(line);
        }
    }

    fn tray_end(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can = self.can_look_back();
            let undo = egui::Button::new("Undo").min_size(vec2(84.0, 36.0));
            if ui.add_enabled(can, undo).clicked() {
                out.push("look.back".into());
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let done = RichText::new("Done")
                    .strong()
                    .color(self.theme.accent_bright);
                let done = egui::Button::new(done)
                    .fill(self.theme.accent_deep)
                    .min_size(vec2(84.0, 36.0));
                if ui.add(done).clicked() {
                    out.push("header.arrange off".into());
                }
            });
        });
    }
}

fn say(parts: &[Part]) -> String {
    let parts: Vec<_> = parts.iter().map(|p| p.as_str()).collect();
    format!("header.parts {}", parts.join(" "))
}

/// The places of parts, in the order the parts have.
fn in_order<'a>(places: impl Iterator<Item = &'a (Part, Rect)>, parts: &[Part]) -> Vec<Rect> {
    let mut all: Vec<&(Part, Rect)> = places.collect();
    all.sort_by_key(|p| parts.iter().position(|x| *x == p.0));
    all.into_iter().map(|p| p.1).collect()
}

/// Over another track's header it counts as if it were over the one that's
/// arranged: they're all the same.
fn near_row(at: Pos2, places: &[Rect]) -> Pos2 {
    let all = places.iter().fold(Rect::NOTHING, |a, r| a.union(*r));
    if all.is_positive() {
        egui::pos2(at.x, at.y.clamp(all.top(), all.bottom()))
    } else {
        at
    }
}

/// What's in the hand.
fn ghost(ui: &egui::Ui, t: &Theme, at: Pos2, name: &str, gone: bool) {
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("arranged part"));
    let g = ui.ctx().layer_painter(layer);
    let word = if gone {
        format!("Take away: {name}")
    } else {
        name.to_owned()
    };
    let ink = if gone { t.muted } else { t.accent_bright };
    let word = g.layout_no_wrap(word, FontId::proportional(t.size(2)), ink);
    let size = word.size() + vec2(20.0, 14.0);
    let r = Rect::from_center_size(at + vec2(0.0, -size.y), size);
    let fill = if gone { t.raise } else { t.accent_deep };
    let edge = if gone { t.muted } else { t.accent };
    let round = CornerRadius::same(8);
    g.rect_filled(
        r.translate(vec2(0.0, 4.0)),
        round,
        Color32::from_black_alpha(120),
    );
    g.rect(
        r,
        round,
        fill,
        Stroke::new(1.5, edge),
        egui::StrokeKind::Inside,
    );
    g.galley(r.min + vec2(10.0, 7.0), word, ink);
}

/// Something to tap or drag, big enough for a finger.
pub(super) fn chip(ui: &mut egui::Ui, t: &Theme, name: &str, on: bool) -> egui::Response {
    let ink = if on { t.accent_bright } else { t.text };
    let word = ui
        .painter()
        .layout_no_wrap(name.to_owned(), FontId::proportional(t.size(2)), ink);
    let size = vec2(word.size().x + 24.0, 36.0);
    let (r, e) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if on { t.accent_deep } else { t.panel };
    let edge = match (on, e.hovered()) {
        (true, _) => t.accent,
        (false, true) => t.accent_bright,
        (false, false) => t.line,
    };
    let g = ui.painter();
    let round = CornerRadius::same(8);
    g.rect(
        r,
        round,
        fill,
        Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    g.galley(r.center() - word.size() / 2.0, word, ink);
    e.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    e
}

/// A cap as it looks on a fader, to tap.
fn pictured(ui: &mut egui::Ui, t: &Theme, look: crate::cap::Look, on: bool, name: &str) -> bool {
    let (r, e) = ui.allocate_exact_size(vec2(66.0, 62.0), Sense::click());
    let g = ui.painter();
    let fill = if on { t.accent_deep } else { t.panel };
    let edge = match (on, e.hovered()) {
        (true, _) => t.accent,
        (false, true) => t.accent_bright,
        (false, false) => t.line,
    };
    let round = CornerRadius::same(8);
    g.rect(
        r,
        round,
        fill,
        Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    let at = egui::pos2(r.center().x, r.top() + 23.0);
    let slot = Rect::from_center_size(at, vec2(t.slot, 36.0));
    g.rect_filled(slot, CornerRadius::same(2), t.accent_dim);
    let mut t = t.clone();
    t.look = look;
    crate::cap::draw(g, &t, at, false, e.hovered(), false);
    let font = FontId::proportional(t.size(0));
    let word = egui::pos2(r.center().x, r.bottom() - 9.0);
    g.text(word, Align2::CENTER_CENTER, name, font, t.text);
    e.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    e.clicked() && !on
}
