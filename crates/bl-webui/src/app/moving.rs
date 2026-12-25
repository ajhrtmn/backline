//! Moving a track with the mouse: by its header in the track view, by its
//! strip in the mixer. Where it lands is `order.rs`'s to say; this draws it
//! and lets go of it.
//!
//! What's held is an id. The song can change under the hand (someone else
//! moves, renames or deletes it, an undo), so its place is found anew in
//! every frame, in the song as it is then.

use super::App;
use crate::order::{self, Held, Mark, Row};
use bl_web::{NodeView, SongView};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Stroke};

/// How near the edge of the tracks the pointer starts scrolling them.
const EDGE: f32 = 28.0;
/// And how fast at the very edge, points a second.
const PULL: f32 = 900.0;

/// Which way the tracks go in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Along {
    /// Rows, their headers left of `split`.
    Down { split: f32 },
    /// Strips, side by side.
    Across,
}

/// Where the names of tracks this deep start in their headers.
fn indent(depth: usize) -> f32 {
    10.0 + depth as f32 * 12.0
}

impl App {
    /// A drag that starts on a header or a strip picks up its track.
    pub(super) fn pick_up(&mut self, r: &egui::Response, n: &NodeView) {
        if r.drag_started_by(egui::PointerButton::Primary) {
            self.order = Some(Held {
                id: n.id.clone(),
                place: None,
            });
            self.edit.selected_track = Some(n.id.clone());
            // It's here: the mixer needn't go and find it.
            self.mix_followed = Some(n.id.clone());
        }
    }

    /// How far to scroll in this frame because the pointer holds a track
    /// near the edge of the tracks.
    pub(super) fn edge_pull(&self, ui: &egui::Ui, body: Rect, down: bool) -> f32 {
        let p = ui.input(|i| i.pointer.latest_pos());
        let (Some(p), true) = (p.filter(|p| body.contains(*p)), self.order.is_some()) else {
            return 0.0;
        };
        let (at, from, to) = if down {
            (p.y, body.top(), body.bottom())
        } else {
            (p.x, body.left(), body.right())
        };
        let edge = EDGE.min((to - from) / 4.0).max(1.0);
        let pull = ((edge - (to - at)) / edge).max(0.0) - ((edge - (at - from)) / edge).max(0.0);
        if pull == 0.0 {
            return 0.0;
        }
        ui.ctx().request_repaint();
        pull * PULL * ui.input(|i| i.stable_dt).min(0.05)
    }

    pub(super) fn scroll_with_track(&mut self, ui: &egui::Ui, body: Rect) {
        self.edit.scroll_y += self.edge_pull(ui, body, true);
    }

    /// With the rows (or strips) drawn: show where the held track goes, and
    /// put it there when it's let go.
    pub(super) fn carry(
        &mut self,
        ui: &egui::Ui,
        view: &SongView,
        rows: &[Row],
        body: Rect,
        along: Along,
        out: &mut Vec<String>,
    ) {
        let Some(held) = &mut self.order else {
            return;
        };
        let Some(moved) = view.nodes.iter().position(|n| n.id == held.id) else {
            self.order = None;
            self.answer = Some(("the track you were moving is gone".into(), true));
            return;
        };
        let p = ui.input(|i| i.pointer.latest_pos());
        let inside = p.filter(|p| body.contains(*p));
        held.place = inside.and_then(|p| {
            let (at, out_of) = match along {
                // Left of where deeper names start is out of their stack.
                Along::Down { split } if p.x < split => {
                    let deep = (p.x - body.left() - indent(0)) / 12.0;
                    (p.y, deep.max(0.0) as usize)
                }
                Along::Down { .. } => (p.y, usize::MAX),
                Along::Across => (p.x, usize::MAX),
            };
            order::over(&view.nodes, &self.edit.folded, rows, moved, at, out_of)
        });
        let place = held.place;
        if !ui.input(|i| i.pointer.primary_down()) {
            self.order = None;
            out.extend(
                place
                    .filter(|p| !p.same)
                    .map(|p| order::command(&view.nodes, moved, &p)),
            );
            return;
        }
        ui.ctx().set_cursor_icon(if place.is_some() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::NoDrop
        });
        let t = &self.theme;
        let g = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("held track"),
        ));
        let marks = g.with_clip_rect(body.expand(2.0));
        let row = |node: usize| rows.iter().find(|r| r.node == node);
        let mut word = String::from("not here");
        if let Some(place) = place {
            let within = place.stack.map(|s| view.nodes[s].name.as_str());
            word = match (place.same, within) {
                (true, _) => "stays here".into(),
                (_, Some(s)) => format!("in {}", bl_privacy::redact(s)),
                (_, None) => "in no stack".into(),
            };
            // The stack it would go into lights up, also when the line is
            // somewhere among that stack's tracks.
            let into = matches!(place.mark, Mark::Into(_));
            if let Some((s, r)) = place.stack.and_then(|s| Some((s, row(s)?))) {
                let lit = match along {
                    Along::Down { .. } => {
                        let own = self.edit.height_of(&view.nodes[s].id);
                        let bottom = r.to.min(r.from + own);
                        Rect::from_x_y_ranges(body.x_range(), r.from..=bottom)
                    }
                    Along::Across => Rect::from_x_y_ranges(r.from..=r.to, body.y_range()),
                }
                .shrink(1.0);
                let corner = CornerRadius::same(3);
                marks.rect_filled(lit, corner, t.accent.gamma_multiply(0.18));
                let edge = Stroke::new(if into { 2.0 } else { 1.0 }, t.accent_bright);
                marks.rect_stroke(lit, corner, edge, egui::StrokeKind::Inside);
            }
            match place.mark {
                Mark::Into(_) => {}
                Mark::Line { node, after, depth } => {
                    if let Some(r) = row(node) {
                        let at = if after { r.to } else { r.from };
                        let line = Stroke::new(3.0, t.accent_bright);
                        let (a, b) = match along {
                            Along::Down { .. } => {
                                let y = at.clamp(body.top() + 1.5, body.bottom() - 1.5);
                                let x = body.left() + indent(depth);
                                (pos2(x, y), pos2(body.right(), y))
                            }
                            Along::Across => {
                                let x = at.clamp(body.left() + 1.5, body.right() - 1.5);
                                (pos2(x, body.top()), pos2(x, body.bottom()))
                            }
                        };
                        marks.line_segment([a, b], line);
                        marks.circle_filled(a, 4.0, t.accent_bright);
                    }
                }
            }
        }
        if let Some(p) = p {
            // What's held, by the pointer, with where it goes in words.
            let name = bl_privacy::redact(&view.nodes[moved].name);
            let name: String = name.chars().take(28).collect();
            let name = g.layout_no_wrap(name, FontId::proportional(t.size(1)), t.text);
            let word = g.layout_no_wrap(word, FontId::proportional(t.size(0)), t.muted);
            let size = vec2(
                name.size().x.max(word.size().x) + 16.0,
                name.size().y + word.size().y + 8.0,
            );
            let screen = ui.ctx().content_rect().shrink(2.0);
            let most = (screen.max - size).max(screen.min);
            let at = Align2::LEFT_TOP
                .anchor_size(p + vec2(14.0, 10.0), size)
                .min
                .clamp(screen.min, most);
            let r = Rect::from_min_size(at, size);
            let edge = Stroke::new(1.0, t.accent);
            let inside = egui::StrokeKind::Inside;
            g.rect(r, CornerRadius::same(4), t.raise, edge, inside);
            let below = vec2(8.0, 4.0 + name.size().y);
            g.galley(at + vec2(8.0, 4.0), name, t.text);
            g.galley(at + below, word, t.muted);
        }
    }
}
