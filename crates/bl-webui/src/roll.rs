//! The piano roll (M4): one widget, given a rectangle. The editor window
//! gives it more room and a keyboard strip; tall instrument tracks show it
//! in place inside each MIDI clip (M4-ux, decision 6). The rules (where a
//! tick and a pitch are, what a gesture writes) are bl-edit's `roll`;
//! every edit leaves here as a `note.*` command line.
//!
//! Gestures: click empty space to add a note (one grid step long), drag a
//! note to move it, drag its right end to change its length, right-click
//! (or Alt+click) a note to remove it. Shift drags off the grid. With
//! scale lock on, rows off the scale are shaded and edits snap to it (the
//! commands do the snapping, so every way in agrees).

use crate::theme::Theme;
use bl_edit::roll::{self, Axes, Edit, Part, RollNote};
use bl_model::Note;
use bl_model::{ScaleLock, TICKS_PER_QUARTER};
use bl_web::ClipView;
use egui::{pos2, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke};

/// Width of the keyboard strip in the editor window.
pub const KEYS: f32 = 44.0;
/// Most ghost notes drawn (a dense song can't slow the frame).
pub const MAX_GHOSTS: usize = 2000;

/// A drag in progress: which clip, what part of which note, where it began.
#[derive(Debug, Clone, Default)]
pub struct RollState {
    drag: Option<(String, Part, Pos2, RollNote)>,
}

impl RollState {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

pub fn notes_of(c: &ClipView) -> Vec<RollNote> {
    c.notes.iter().map(note).collect()
}

fn note(n: &Note) -> RollNote {
    RollNote {
        id: n.id.0.clone(),
        pitch: n.pitch,
        start: n.start,
        length: n.length,
        velocity: n.velocity,
    }
}

pub(crate) fn black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

/// One piano roll, drawn and listened to for a frame.
pub struct PianoRoll<'a> {
    pub clip: &'a ClipView,
    /// How to name the clip in commands (quoted).
    pub clip_ref: String,
    pub axes: Axes<'a>,
    /// Grid in ticks (below 2: no grid).
    pub grid: i64,
    pub lock: Option<ScaleLock>,
    /// Other tracks' notes, in this clip's ticks.
    pub ghosts: &'a [RollNote],
    pub colour: Color32,
    /// Draw a keyboard strip down the left (the window).
    pub keyboard: bool,
    /// The clip's window (ticks from its origin): notes outside it are muted.
    pub window: (i64, i64),
}

impl PianoRoll<'_> {
    /// Draw in `rect` and turn gestures into commands on `out`.
    pub fn show(
        self,
        ui: &mut egui::Ui,
        t: &Theme,
        rect: Rect,
        state: &mut RollState,
        out: &mut Vec<String>,
    ) -> egui::Response {
        let id = ui.scope_id().with(("roll", &self.clip.id, self.keyboard));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let a = self.axes.clone();
        let notes_rect = if self.keyboard {
            Rect::from_min_max(pos2(rect.left() + KEYS, rect.top()), rect.max)
        } else {
            rect
        };
        let notes = notes_of(self.clip);

        // Rows: black keys darker, off-scale rows shaded, a line under each C.
        let first = a.pitch(rect.bottom());
        let last = a.pitch(rect.top());
        for p in first..=last {
            let y = a.y(p);
            let row = Rect::from_min_max(
                pos2(notes_rect.left(), y),
                pos2(notes_rect.right(), y + a.row),
            );
            let mut fill = if black(p) { t.bg } else { t.panel };
            if self.lock.is_some_and(|l| !l.contains(p)) {
                fill = fill.gamma_multiply(0.55);
            }
            painter.rect_filled(row, CornerRadius::ZERO, fill);
            if p % 12 == 0 {
                painter.line_segment(
                    [row.left_bottom(), row.right_bottom()],
                    Stroke::new(1.0, t.line),
                );
            }
        }

        // Grid lines while they're at least 6 points apart; beats stronger.
        let step = if self.grid >= 2 {
            self.grid
        } else {
            TICKS_PER_QUARTER
        };
        if step as f32 * a.px_per_tick >= 6.0 {
            let t0 = a.tick(notes_rect.left()).div_euclid(step) * step;
            let t1 = a.tick(notes_rect.right());
            let mut tk = t0;
            let mut n = 0;
            while tk <= t1 && n < 2000 {
                let x = a.x(tk);
                let c = if tk % (TICKS_PER_QUARTER * 4) == 0 {
                    t.muted
                } else if tk % TICKS_PER_QUARTER == 0 {
                    t.line
                } else {
                    t.line.gamma_multiply(0.45)
                };
                painter.line_segment(
                    [pos2(x, notes_rect.top()), pos2(x, notes_rect.bottom())],
                    Stroke::new(1.0, c),
                );
                tk += step;
                n += 1;
            }
        }

        // Outside the clip's window: shaded (those notes don't play).
        let (w0, w1) = (a.x(self.window.0), a.x(self.window.1));
        for r in [
            Rect::from_min_max(
                notes_rect.min,
                pos2(w0.max(notes_rect.left()), notes_rect.bottom()),
            ),
            Rect::from_min_max(
                pos2(w1.min(notes_rect.right()), notes_rect.top()),
                notes_rect.max,
            ),
        ] {
            if r.width() > 0.0 {
                painter.rect_filled(r, CornerRadius::ZERO, t.bg.gamma_multiply(0.6));
            }
        }

        let note_rect = |n: &RollNote| {
            Rect::from_min_max(
                pos2(a.x(n.start), a.y(n.pitch) + 1.0),
                pos2(
                    a.x(n.end()).max(a.x(n.start) + 3.0),
                    a.y(n.pitch) + a.row - 1.0,
                ),
            )
        };
        for g in self.ghosts.iter().take(MAX_GHOSTS) {
            painter.rect_stroke(
                note_rect(g),
                CornerRadius::same(1),
                Stroke::new(1.0, t.muted),
                egui::StrokeKind::Inside,
            );
        }
        let dragged = state
            .drag
            .as_ref()
            .filter(|d| d.0 == self.clip.id)
            .map(|d| d.3.id.clone());
        for n in &notes {
            let r = note_rect(n);
            if !r.intersects(notes_rect) {
                continue;
            }
            let shade = 0.45 + 0.55 * f32::from(n.velocity) / 127.0;
            let fill = if dragged.as_deref() == Some(n.id.as_str()) {
                self.colour.gamma_multiply(0.35)
            } else {
                self.colour.gamma_multiply(shade)
            };
            painter.rect_filled(r, CornerRadius::same(2), fill);
            painter.rect_stroke(
                r,
                CornerRadius::same(2),
                Stroke::new(1.0, t.text.gamma_multiply(0.6)),
                egui::StrokeKind::Inside,
            );
        }

        if self.keyboard {
            let keys = Rect::from_min_max(rect.min, pos2(rect.left() + KEYS, rect.bottom()));
            painter.rect_filled(keys, CornerRadius::ZERO, t.raise);
            for p in first..=last {
                let y = a.y(p);
                let k =
                    Rect::from_min_max(pos2(keys.left(), y), pos2(keys.right() - 2.0, y + a.row));
                let fill = if black(p) {
                    t.bg
                } else {
                    t.text.gamma_multiply(0.85)
                };
                painter.rect_filled(k.shrink2(egui::vec2(0.0, 0.5)), CornerRadius::ZERO, fill);
                if p % 12 == 0 && a.row >= 7.0 {
                    painter.text(
                        pos2(k.right() - 3.0, k.center().y),
                        Align2::RIGHT_CENTER,
                        bl_model::pitch_name(p),
                        FontId::monospace(t.size(0).min(a.row)),
                        t.bg,
                    );
                }
            }
        }

        // Gestures.
        let fine = ui.input(|i| i.modifiers.shift);
        let grid = if fine { 1 } else { self.grid };
        let over = |p: Pos2| {
            notes_rect
                .contains(p)
                .then(|| roll::hit(&notes, &a, p.x, p.y))
                .flatten()
        };
        if let Some(p) = resp.hover_pos() {
            match over(p) {
                Some(Part::End(_)) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
                Some(Part::Body(_)) => ui.ctx().set_cursor_icon(if state.dragging() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                }),
                None => {}
            }
        }
        if resp.drag_started() {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos());
            state.drag = press.and_then(|p| {
                let part = over(p)?;
                let i = match part {
                    Part::Body(i) | Part::End(i) => i,
                };
                Some((self.clip.id.clone(), part, p, notes.get(i)?.clone()))
            });
        }
        let drag = state.drag.clone().filter(|d| d.0 == self.clip.id);
        if let Some((_, part, from, n)) = drag {
            let edit = resp
                .interact_pointer_pos()
                .or(resp.hover_pos())
                .and_then(|p| match part {
                    Part::Body(_) => roll::moved(&n, &a, (from.x, from.y), (p.x, p.y), grid),
                    Part::End(_) => roll::resized(&n, &a, p.x, grid),
                });
            let preview = match &edit {
                Some(Edit::Move { pitch, start, .. }) => Some(RollNote {
                    pitch: *pitch,
                    start: *start,
                    ..n.clone()
                }),
                Some(Edit::Resize { length, .. }) => Some(RollNote {
                    length: *length,
                    ..n.clone()
                }),
                _ => None,
            };
            if let Some(pv) = preview {
                let r = note_rect(&pv);
                painter.rect_filled(r, CornerRadius::same(2), self.colour);
                painter.rect_stroke(
                    r,
                    CornerRadius::same(2),
                    Stroke::new(1.5, t.accent_bright),
                    egui::StrokeKind::Inside,
                );
            }
            if resp.drag_stopped() {
                if let Some(e) = edit {
                    out.push(e.command(&self.clip_ref));
                }
                state.drag = None;
            }
        }
        let alt = ui.input(|i| i.modifiers.alt);
        if let Some(p) = resp
            .interact_pointer_pos()
            .filter(|p| notes_rect.contains(*p))
        {
            let remove = resp.secondary_clicked() || (resp.clicked() && alt);
            if remove {
                if let Some(Part::Body(i) | Part::End(i)) = over(p) {
                    out.push(
                        Edit::Remove {
                            id: notes[i].id.clone(),
                        }
                        .command(&self.clip_ref),
                    );
                }
            } else if resp.clicked() && over(p).is_none() {
                out.push(
                    roll::add_at(&a, p.x, p.y, self.grid, roll::new_length(self.grid))
                        .command(&self.clip_ref),
                );
            }
        }
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};

    const Q: i64 = TICKS_PER_QUARTER;

    fn clip() -> ClipView {
        let mut s = bl_web::Session::empty().unwrap();
        s.run("track.add instrument Keys", 0).unwrap();
        s.run("clip.new Keys 0 4s", 0).unwrap();
        s.run("note.add Keys#1 C4 1 1", 0).unwrap();
        s.view().nodes[0].clips[0].clone()
    }

    /// Axes: a quarter note is 40 points from x = 0; rows 10 points, B4 (71) on top.
    fn axes() -> Axes<'static> {
        Axes {
            x0: 0.0,
            px_per_tick: 40.0 / Q as f32,
            y0: 0.0,
            top: 71.0,
            row: 10.0,
            bent: None,
        }
    }

    /// Run frames of pointer events over a roll; the commands it wrote.
    fn gesture(c: &ClipView, frames: Vec<Vec<Event>>) -> Vec<String> {
        let ctx = egui::Context::default();
        let t = Theme::from_tokens();
        let mut st = RollState::default();
        let mut out = Vec::new();
        for events in frames {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut o = ctx.run_ui(input, |ui| {
                PianoRoll {
                    clip: c,
                    clip_ref: "c".into(),
                    axes: axes(),
                    grid: Q / 4,
                    lock: None,
                    ghosts: &[],
                    colour: t.accent,
                    keyboard: false,
                    window: (0, 8 * Q),
                }
                .show(
                    ui,
                    &t,
                    Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0)),
                    &mut st,
                    &mut out,
                );
            });
            o.textures_delta.clear();
        }
        out
    }

    fn at(x: f32, y: f32) -> Event {
        Event::PointerMoved(pos2(x, y))
    }

    fn button(x: f32, y: f32, b: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(x, y),
            button: b,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn a_click_on_empty_space_adds_a_note() {
        let c = clip();
        let out = gesture(
            &c,
            vec![
                vec![at(5.0, 25.0)],
                vec![button(5.0, 25.0, PointerButton::Primary, true)],
                vec![button(5.0, 25.0, PointerButton::Primary, false)],
            ],
        );
        assert_eq!(out, ["note.add c 69 0t 240t --vel 100"]);
    }

    #[test]
    fn dragging_moves_and_resizes_and_right_click_removes() {
        let c = clip();
        let id = &c.notes[0].id;
        // C4 (60) is row 11 (y 110-120), from x 40 to 80.
        let drag = |from: (f32, f32), to: (f32, f32)| {
            let mut f = vec![
                vec![at(from.0, from.1)],
                vec![button(from.0, from.1, PointerButton::Primary, true)],
            ];
            for i in 1..=6 {
                let k = i as f32 / 6.0;
                f.push(vec![at(
                    from.0 + (to.0 - from.0) * k,
                    from.1 + (to.1 - from.1) * k,
                )]);
            }
            f.push(vec![button(to.0, to.1, PointerButton::Primary, false)]);
            f
        };
        assert_eq!(
            gesture(&c, drag((50.0, 115.0), (90.0, 105.0))),
            [format!("note.edit c {id} --pitch 61 --at 1920t")]
        );
        assert_eq!(
            gesture(&c, drag((78.0, 115.0), (118.0, 115.0))),
            [format!("note.edit c {id} --length 1920t")]
        );
        let out = gesture(
            &c,
            vec![
                vec![at(60.0, 115.0)],
                vec![button(60.0, 115.0, PointerButton::Secondary, true)],
                vec![button(60.0, 115.0, PointerButton::Secondary, false)],
            ],
        );
        assert_eq!(out, [format!("note.remove c {id}")]);
    }

    #[test]
    fn a_dense_clip_and_hostile_axes_still_draw() {
        let mut c = clip();
        let notes: Vec<Note> = (0..20_000)
            .map(|i| Note {
                id: bl_model::NoteId(format!("n{i}")),
                pitch: (i % 128) as u8,
                start: i as i64 * 7,
                length: 1 + i as i64 % 500,
                velocity: 1 + (i % 127) as u8,
            })
            .collect();
        c.notes = notes.into();
        let ghosts: Vec<RollNote> = notes_of(&c);
        let ctx = egui::Context::default();
        let t = Theme::from_tokens();
        for a in [
            axes(),
            Axes {
                px_per_tick: 1e-6,
                ..axes()
            },
            Axes {
                row: 0.5,
                top: 127.0,
                ..axes()
            },
        ] {
            let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
                PianoRoll {
                    clip: &c,
                    clip_ref: "c".into(),
                    axes: a.clone(),
                    grid: 1,
                    lock: Some(bl_model::ScaleLock {
                        tonic: 0,
                        scale: bl_model::Scale::parse("blues").unwrap(),
                    }),
                    ghosts: &ghosts,
                    colour: t.accent,
                    keyboard: true,
                    window: (0, 1),
                }
                .show(
                    ui,
                    &t,
                    Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0)),
                    &mut RollState::default(),
                    &mut Vec::new(),
                );
            });
            o.textures_delta.clear();
        }
    }
}
