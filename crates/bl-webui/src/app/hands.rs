//! Hands on the window's controls (ADR-0014 §6): what's dragged is heard as
//! it moves, and what a strip's mode has it write goes into its lanes and
//! not into the control's own value.
//!
//! A control says it's held with [`on`] in every frame it's dragged. When it
//! no longer does, the hand let go: also when it's gone from the screen, so
//! nothing stays held.

use super::*;
use crate::auto_lanes;
use bl_edit::writing::WriteMode;
use bl_model::LaneTarget;

/// A control somebody has a hand on in this frame.
#[derive(Clone)]
struct Now {
    strip: String,
    what: LaneTarget,
    value: f64,
    /// Where it stood before it was dragged.
    stood: f64,
}

/// One held since an earlier frame, and where the hand took hold of it.
pub(super) struct HeldNow {
    strip: String,
    what: LaneTarget,
    base: f64,
}

fn list() -> egui::Id {
    egui::Id::unique("hands on controls")
}

/// A hand is on a control of `n` and has it at `value`.
pub(super) fn on(ui: &egui::Ui, n: &NodeView, what: &LaneTarget, value: f64, stood: f64) {
    if !n.takes_lanes() {
        return;
    }
    let now = Now {
        strip: n.id.clone(),
        what: what.clone(),
        value,
        stood,
    };
    ui.data_mut(|d| d.get_temp_mut_or_default::<Vec<Now>>(list()).push(now));
}

/// A control inside a scrolled pane that's no longer in sight: whoever held
/// it lets go. `all` is the pane's whole content, `seen` the part in view.
pub(super) fn let_go_unseen(ctx: &egui::Context, seen: egui::Rect, all: egui::Rect) {
    let Some(r) = ctx.dragged_id().and_then(|id| ctx.read_response(id)) else {
        return;
    };
    let inside = all.contains_rect(r.rect) && r.rect.is_positive();
    if inside && !seen.intersects(r.rect) {
        ctx.stop_dragging();
        ctx.request_repaint();
    }
}

/// What a mode does, in a line.
fn what_it_does(m: WriteMode) -> &'static str {
    match m {
        WriteMode::Read => "Read: play the lanes, write nothing",
        WriteMode::Touch => "Touch: write while you hold a control",
        WriteMode::Latch => "Latch: write from the first touch until you stop",
        WriteMode::Write => "Write: write every lane from play to stop",
        WriteMode::Trim => "Trim: push the lane up or down while you hold",
    }
}

fn name(m: WriteMode) -> &'static str {
    match m {
        WriteMode::Read => "Read",
        WriteMode::Touch => "Touch",
        WriteMode::Latch => "Latch",
        WriteMode::Write => "Write",
        WriteMode::Trim => "Trim",
    }
}

impl App {
    /// Before a frame: what the song's hands and modes are now.
    pub(super) fn see_hands(&mut self, song: &dyn Song) {
        self.standing = song.standing();
        self.edit.auto.modes = song.write_modes();
        self.edit.auto.plays = self.transport.playing();
    }

    pub(super) fn mode_of(&self, id: &str) -> WriteMode {
        self.edit.auto.mode_of(id)
    }

    /// Where a control stands that was let go but not put back.
    pub(super) fn stands(&self, n: &NodeView, t: &LaneTarget) -> Option<f64> {
        let mine = |s: &&(String, LaneTarget, f64)| s.0 == n.id && s.1 == *t;
        self.standing.iter().find(mine).map(|s| s.2)
    }

    /// The control a command moves, and to what if it says.
    fn control_of(&self, line: &str) -> Option<(&NodeView, LaneTarget, Option<String>)> {
        let (who, word, to) = bl_commands::moved_to(line)?;
        let n = if who.eq_ignore_ascii_case("master") {
            &self.view.master
        } else {
            self.track_called(&who).ok()?
        };
        Some((n, n.setting(&word)?, to))
    }

    /// After a frame: tell the song whose hands are on what and who let go.
    /// Gives the commands still to be run: not those of controls whose moves
    /// are written.
    pub(super) fn follow_hands(
        &mut self,
        ctx: &egui::Context,
        song: &mut dyn Song,
        mut commands: Vec<String>,
        now_ms: i64,
    ) -> Vec<String> {
        let mut now: Vec<Now> = ctx.data_mut(|d| d.remove_temp(list())).unwrap_or_default();
        if self.life.is_past() {
            // Nothing is there to be moved: it's the song as it was.
            now.clear();
        }
        if !(now.is_empty() && self.held.is_empty()) {
            let had = std::mem::take(&mut self.held);
            for t in &now {
                let was = had.iter().find(|h| h.strip == t.strip && h.what == t.what);
                let base = was.map_or(t.stood, |h| h.base);
                song.touch(&t.strip, &t.what, t.value, base);
                self.held.push(HeldNow {
                    strip: t.strip.clone(),
                    what: t.what.clone(),
                    base,
                });
            }
            for h in had {
                if now.iter().any(|t| t.strip == h.strip && t.what == h.what) {
                    continue;
                }
                match song.let_go(&h.strip, &h.what, now_ms) {
                    Ok(false) => {}
                    Ok(true) => {
                        commands.retain(|c| {
                            let own = self.control_of(c);
                            own.is_none_or(|(n, what, _)| n.id != h.strip || what != h.what)
                        });
                        self.wrote(song, h.strip, h.what);
                    }
                    Err(e) => self.answer = Some((e, true)),
                }
                ctx.request_repaint();
            }
        }
        if self.transport.playing() && !self.edit.auto.modes.is_empty() {
            commands.retain(|c| !self.tapped(song, c));
        }
        commands
    }

    /// A command that moves a control while its strip writes: a click on
    /// mute, a value typed. True when it's written.
    fn tapped(&mut self, song: &mut dyn Song, line: &str) -> bool {
        let Some((n, what, to)) = self.control_of(line) else {
            return false;
        };
        if self.mode_of(&n.id) == WriteMode::Read {
            return false;
        }
        let lane = n.lane(&what).cloned().unwrap_or_else(|| n.blank(&what));
        let stood = self.moved_to(n, &what).unwrap_or(lane.stands);
        let value = match (&what, to) {
            (LaneTarget::Mute, None) => Some(f64::from(u8::from(stood < 0.5))),
            (_, Some(text)) => lane.travel.and_then(|t| t.parse(&text)),
            _ => None,
        };
        // The same line can change where a send is taken from.
        if let LaneTarget::Send(to) = &what {
            let to = to.to_string();
            let pre = line.split_whitespace().any(|w| w == "--pre");
            if n.sends
                .iter()
                .find(|s| s.to == to)
                .is_none_or(|s| s.pre != pre)
            {
                return false;
            }
        }
        let id = n.id.clone();
        let Some(value) = value else { return false };
        if !song.tap(&id, &what, value, stood) {
            return false;
        }
        self.edit.auto.touched = Some((id, what));
        true
    }

    /// Something was written for a control, or will be.
    fn wrote(&mut self, song: &dyn Song, strip: String, what: LaneTarget) {
        self.edit.auto.touched = Some((strip, what));
        self.see(song);
        self.dirty = true;
    }

    /// `auto.mode`: what a strip's controls write, or every strip's.
    pub(super) fn set_mode(
        &mut self,
        song: &mut dyn Song,
        track: &str,
        mode: Option<WriteMode>,
        now_ms: i64,
    ) -> (String, bool) {
        let all = track.trim().eq_ignore_ascii_case("all");
        let strips: Vec<(String, String)> = if all {
            let any = self.view.strips().filter(|n| n.takes_lanes());
            any.map(|n| (n.id.clone(), n.name.clone())).collect()
        } else if track.trim().eq_ignore_ascii_case("master") {
            vec![(MASTER.into(), "The master".into())]
        } else {
            match self.track_called(track) {
                Ok(n) if n.takes_lanes() => vec![(n.id.clone(), n.name.clone())],
                Ok(n) => {
                    let said = format!("{} has nothing to automate: its tracks do", n.name);
                    return (said, true);
                }
                Err(e) => return (e, true),
            }
        };
        let who = match &strips[..] {
            [(_, name)] if !all => name.clone(),
            _ => "Every strip".into(),
        };
        let Some(mode) = mode else {
            let now = strips
                .first()
                .map_or(WriteMode::Read, |s| self.mode_of(&s.0));
            let same = strips.iter().all(|s| self.mode_of(&s.0) == now);
            let is = if same {
                now.as_str()
            } else {
                "more than one mode"
            };
            return (format!("{who} is in {is}"), false);
        };
        for (id, _) in &strips {
            if let Err(e) = song.set_write_mode(id, mode, now_ms) {
                return (e, true);
            }
        }
        self.see_hands(song);
        self.see(song);
        self.dirty = true;
        (format!("{who} is in {}", mode.as_str()), false)
    }
}

/// A strip's automation mode: its letter, and with it a corner cut off
/// for a mode that writes, filled while the song plays. So it reads
/// without its colour, and apart from record (M6 UX 8).
pub(crate) fn mode_button(
    ui: &mut egui::Ui,
    t: &Theme,
    n: &NodeView,
    auto: &auto_lanes::AutoLanes,
    out: &mut Vec<String>,
) {
    if !n.takes_lanes() {
        return;
    }
    let mode = auto.mode_of(&n.id);
    let (rect, r) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let says = format!("{} automation: {}", n.name, name(mode));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &says));
    let r = r
        .on_hover_text(what_it_does(mode))
        .explains("automation.modes");
    if ui.is_rect_visible(rect) {
        let g = ui.painter();
        let writes = mode != WriteMode::Read;
        let now = writes && auto.plays;
        let ink = match (writes, r.hovered()) {
            (true, _) => t.modulation,
            (_, true) => t.text,
            _ => t.muted,
        };
        let b = rect.shrink(2.0);
        let cut = if writes { 6.0 } else { 0.0 };
        let outline = vec![
            b.left_top(),
            b.right_top(),
            b.right_bottom() - vec2(0.0, cut),
            b.right_bottom() - vec2(cut, 0.0),
            b.left_bottom(),
        ];
        let fill = if now { ink } else { Color32::TRANSPARENT };
        g.add(egui::Shape::convex_polygon(
            outline,
            fill,
            Stroke::new(1.5, ink),
        ));
        let letter = &name(mode)[..1];
        // Read and Trim have two letters' worth of company: R is record's.
        let letter = if mode == WriteMode::Read { "A" } else { letter };
        g.text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter,
            FontId::monospace(t.size(1)),
            if now { crate::sight::ink_on(ink) } else { ink },
        );
        if r.has_focus() {
            g.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(4),
                Stroke::new(2.0, t.accent_bright),
                egui::StrokeKind::Outside,
            );
        }
    }
    egui::Popup::menu(&r).show(|ui| {
        for m in WriteMode::ALL {
            if ui.selectable_label(m == mode, what_it_does(m)).clicked() {
                let who = quote(auto_lanes::whose(n));
                out.push(format!("auto.mode {who} {}", m.as_str()));
                ui.close();
            }
        }
        ui.separator();
        let mine = auto.moved.iter().filter(|m| m.0 == n.id).count();
        let word = match mine {
            0 => "Snapshot: move a control first".to_owned(),
            1 => "Snapshot: write what you moved".to_owned(),
            k => format!("Snapshot: write the {k} settings you moved"),
        };
        let b = ui.add_enabled(mine > 0, egui::Button::new(word).frame(false));
        if b.explains("automation.snapshot").clicked() {
            out.push(format!("auto.snapshot {}", quote(auto_lanes::whose(n))));
            ui.close();
        }
    });
}
