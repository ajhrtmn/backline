//! The page: transport bar, Tracks or Mixer view, command bar.

use crate::fader::fader;
use crate::taper::{db_text, round_db};
use crate::theme::{display, Theme};
use crate::toggle::{toggle, Kind};
use bl_web::{NodeView, Session, SongView};
use egui::{
    vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, StrokeKind,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Tracks,
    Mixer,
}

pub struct App {
    pub session: Session,
    pub view: SongView,
    pub tab: View,
    theme: Theme,
    line: String,
    history: Vec<String>,
    /// The last command's answer, and whether it was refused.
    answer: Option<(String, bool)>,
    /// Fader levels while a drag is in progress, by node id.
    dragging: std::collections::HashMap<String, f64>,
    /// Set when the song changed and should be saved.
    pub dirty: bool,
    installed: bool,
}

impl App {
    pub fn new(session: Session) -> Self {
        let view = session.view();
        App {
            session,
            view,
            tab: View::Tracks,
            theme: Theme::from_tokens(),
            line: String::new(),
            history: Vec::new(),
            answer: None,
            dragging: Default::default(),
            dirty: false,
            installed: false,
        }
    }

    /// Run one command line (from a click, a drag or the command bar).
    pub fn run(&mut self, line: &str, now_ms: i64) {
        match self.session.run(line, now_ms) {
            Ok(msg) => {
                self.answer = Some((msg, false));
                self.view = self.session.view();
                self.dirty = true;
            }
            Err(e) => self.answer = Some((e, true)),
        }
    }

    /// Draw one frame. `now_ms` stamps any command the frame runs.
    pub fn ui(&mut self, root: &mut egui::Ui, now_ms: i64) {
        let ctx = &root.ctx().clone();
        if !self.installed {
            self.theme.install(ctx);
            self.installed = true;
        }
        let mut commands: Vec<String> = Vec::new();
        self.shortcuts(ctx, &mut commands);

        egui::Panel::top("transport")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(self.theme.raise)
                    .inner_margin(vec2(self.theme.gap(2), 6.0)),
            )
            .show(root, |ui| self.transport(ui, &mut commands));
        egui::Panel::bottom("command")
            .frame(
                egui::Frame::new()
                    .fill(self.theme.bg)
                    .inner_margin(self.theme.gap(1)),
            )
            .show(root, |ui| self.command_bar(ui, &mut commands));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(self.theme.panel)
                    .inner_margin(self.theme.gap(1)),
            )
            .show(root, |ui| match self.tab {
                View::Tracks => self.tracks(ui, &mut commands),
                View::Mixer => self.mixer(ui, &mut commands),
            });

        for c in commands {
            self.run(&c, now_ms);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input_mut(|i| {
            if i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) {
                out.push("redo".into());
            } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
                out.push("undo".into());
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::X) {
                self.tab = if self.tab == View::Mixer {
                    View::Tracks
                } else {
                    View::Mixer
                };
            }
        });
    }

    fn transport(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("BACKLINE")
                    .font(FontId::new(t.size(5), display()))
                    .color(t.accent_bright),
            );
            ui.add_space(t.gap(3));
            ui.label(RichText::new(&self.view.title).strong());
            ui.add_space(t.gap(2));
            // Views come first, so a narrow window never hides them.
            for (tab, name) in [(View::Tracks, "Tracks"), (View::Mixer, "Mixer")] {
                if ui
                    .selectable_label(self.tab == tab, name)
                    .on_hover_text("X switches views")
                    .clicked()
                {
                    self.tab = tab;
                }
            }
            ui.add_space(t.gap(3));
            // The song's numbers, as readouts.
            readout(ui, &t, "TEMPO", &format!("{:.1}", self.view.tempo_bpm));
            readout(ui, &t, "METER", &self.view.meter);
            readout(
                ui,
                &t,
                "KEY",
                if self.view.key.is_empty() {
                    "—"
                } else {
                    &self.view.key
                },
            );
            ui.add_space(t.gap(1));
            let click_on = self.view.click != "off";
            let label = match self.view.click {
                "always" => "Click: always",
                "recording" => "Click: rec only",
                _ => "Click: off",
            };
            if ui
                .selectable_label(click_on, label)
                .on_hover_text("Metronome: off, while recording, or always")
                .clicked()
            {
                let next = match self.view.click {
                    "off" => "recording",
                    "recording" => "always",
                    _ => "off",
                };
                out.push(format!("click {next}"));
            }
            if ui
                .selectable_label(
                    self.view.count_in_bars > 0,
                    format!("Count-in {}", self.view.count_in_bars),
                )
                .clicked()
            {
                out.push(format!("countin {}", (self.view.count_in_bars + 1) % 3));
            }
            if self.view.stream_safe {
                ui.add_space(t.gap(1));
                ui.label(
                    RichText::new("STREAM SAFE")
                        .monospace()
                        .strong()
                        .color(Color32::BLACK)
                        .background_color(t.solo),
                );
            }
        });
    }

    fn tracks(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let rate = self.view.sample_rate.max(1) as f64;
        let px_per_second = 24.0;
        let nodes = self.view.nodes.clone();
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            for (i, n) in nodes.iter().enumerate() {
                let colour = t.track_colour(i);
                ui.horizontal(|ui| {
                    // Header: colour chip, indent, name, R M S.
                    let (chip, _) = ui.allocate_exact_size(vec2(4.0, 40.0), Sense::hover());
                    ui.painter()
                        .rect_filled(chip, CornerRadius::same(2), colour);
                    ui.add_space(n.depth as f32 * 12.0);
                    ui.allocate_ui_with_layout(
                        vec2(180.0 - n.depth as f32 * 12.0, 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let name = RichText::new(&n.name);
                            ui.label(if is_stack(n) { name.strong() } else { name })
                                .on_hover_text(&n.path);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                self.rms(ui, n, out)
                            });
                        },
                    );
                    // Lane: clips as blocks in the track colour.
                    let width = ui.available_width().max(600.0);
                    let (lane, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
                    let g = ui.painter();
                    g.rect_filled(lane, CornerRadius::ZERO, t.bg);
                    for s in 0..((width / px_per_second) as i32) {
                        let x = lane.left() + s as f32 * px_per_second;
                        if s % 4 == 0 {
                            g.line_segment(
                                [egui::pos2(x, lane.top()), egui::pos2(x, lane.bottom())],
                                Stroke::new(1.0, t.line),
                            );
                        }
                    }
                    for &(start, len) in &n.clips {
                        let x0 = lane.left() + (start as f64 / rate) as f32 * px_per_second;
                        let w = ((len as f64 / rate) as f32 * px_per_second).max(3.0);
                        let r = egui::Rect::from_min_size(
                            egui::pos2(x0, lane.top() + 3.0),
                            vec2(w, lane.height() - 6.0),
                        );
                        g.rect_filled(r, CornerRadius::same(3), colour.gamma_multiply(0.35));
                        g.rect_stroke(
                            r,
                            CornerRadius::same(3),
                            Stroke::new(1.0, colour),
                            StrokeKind::Inside,
                        );
                        g.rect_filled(
                            egui::Rect::from_min_size(r.min, vec2(w, 4.0)),
                            CornerRadius::same(2),
                            colour,
                        );
                    }
                });
            }
            if nodes.is_empty() {
                ui.label(
                    RichText::new("No tracks yet. Try “track.add audio Vox” below.").color(t.muted),
                );
            }
        });
    }

    fn mixer(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let nodes = self.view.nodes.clone();
        let height = (ui.available_height() - 110.0).clamp(220.0, 520.0);
        egui::ScrollArea::horizontal()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for (i, n) in nodes.iter().enumerate() {
                        let colour = t.track_colour(i);
                        egui::Frame::new()
                            .fill(if is_stack(n) { t.raise } else { t.panel })
                            .stroke(Stroke::new(1.0, t.line))
                            .corner_radius(CornerRadius::same(t.radius))
                            .inner_margin(6.0)
                            .show(ui, |ui| {
                                ui.set_width(84.0);
                                ui.vertical_centered(|ui| {
                                    ui.horizontal(|ui| self.rms(ui, n, out));
                                    let id = ui.scope_id().with(("fader", &n.id));
                                    let stored = if n.fader_db <= -144.0 {
                                        f64::NEG_INFINITY
                                    } else {
                                        n.fader_db
                                    };
                                    let mut db = *self.dragging.get(&n.id).unwrap_or(&stored);
                                    let f = fader(ui, &t, id, &mut db, height);
                                    if f.response.dragged() {
                                        self.dragging.insert(n.id.clone(), db);
                                    } else {
                                        self.dragging.remove(&n.id);
                                    }
                                    if f.committed {
                                        let v = if db.is_finite() {
                                            format!("{}", round_db(db))
                                        } else {
                                            "-inf".into()
                                        };
                                        out.push(format!("fader.set {} {v}", quote(&n.path)));
                                    }
                                    ui.label(
                                        RichText::new(db_text(db)).monospace().color(t.accent),
                                    );
                                    let (chip, _) =
                                        ui.allocate_exact_size(vec2(72.0, 3.0), Sense::hover());
                                    ui.painter()
                                        .rect_filled(chip, CornerRadius::same(1), colour);
                                    let name = RichText::new(&n.name).size(t.size(1));
                                    ui.label(if is_stack(n) { name.strong() } else { name })
                                        .on_hover_text(&n.path);
                                });
                            });
                    }
                });
            });
    }

    /// R (tracks only), M and S buttons for one row or strip.
    fn rms(&self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = &self.theme;
        let p = quote(&n.path);
        if toggle(ui, t, Kind::Solo, n.solo, &n.name) {
            out.push(format!("solo {p} {}", on_off(!n.solo)));
        }
        if toggle(ui, t, Kind::Mute, n.mute, &n.name) {
            out.push(format!("mute {p} {}", on_off(!n.mute)));
        }
        if !is_stack(n) && toggle(ui, t, Kind::Arm, n.armed, &n.name) {
            out.push(format!("arm {p} {}", on_off(!n.armed)));
        }
    }

    fn command_bar(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        if let Some((msg, refused)) = &self.answer {
            let colour = if *refused { t.clip } else { t.muted };
            let mark = if *refused { "✕ " } else { "› " };
            ui.label(
                RichText::new(format!("{mark}{}", msg.lines().next().unwrap_or("")))
                    .monospace()
                    .color(colour),
            );
        }
        let edit = egui::TextEdit::singleline(&mut self.line)
            .hint_text("Type a command, e.g. tempo 96 · help")
            .font(FontId::monospace(t.size(2)))
            .desired_width(f32::INFINITY);
        let r = ui.add(edit);
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let line = std::mem::take(&mut self.line);
            if !line.trim().is_empty() {
                self.history.push(line.clone());
                out.push(line);
            }
            r.request_focus();
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            r.request_focus();
        }
        let _ = Align2::CENTER_CENTER;
    }
}

fn readout(ui: &mut egui::Ui, t: &Theme, caption: &str, value: &str) {
    egui::Frame::new()
        .fill(t.bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(vec2(8.0, 2.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(caption).size(t.size(0) - 1.0).color(t.muted));
                ui.label(RichText::new(value).monospace().color(t.accent));
            });
        });
}

/// Stacks sum other tracks and hold no clips, so they have no arm button.
fn is_stack(n: &NodeView) -> bool {
    n.kind.ends_with("stack")
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// Quote a track path for the command line.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1280.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0));
        assert!(!out.shapes.is_empty(), "the frame drew something");
        out.textures_delta.clear();
    }

    #[test]
    fn draws_both_views_and_runs_commands() {
        let mut app = App::new(Session::demo().unwrap());
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![]);
        app.tab = View::Mixer;
        frame(&mut app, &ctx, vec![]);
        let i = app
            .view
            .nodes
            .iter()
            .position(|n| !is_stack(n))
            .expect("the demo has a track");
        let path = app.view.nodes[i].path.clone();
        app.run(&format!("arm {} on", quote(&path)), 0);
        assert!(app.view.nodes[i].armed, "{:?}", app.answer);
        let stack = app
            .view
            .nodes
            .iter()
            .position(is_stack)
            .expect("the demo has a stack");
        app.run(
            &format!("arm {} on", quote(&app.view.nodes[stack].path.clone())),
            0,
        );
        assert!(app.answer.as_ref().unwrap().1, "stacks cannot be armed");
        app.run("click always", 0);
        assert_eq!(app.view.click, "always");
        app.run("not a command", 0);
        assert!(
            app.answer.as_ref().unwrap().1,
            "refused commands are shown as refused"
        );
        frame(&mut app, &ctx, vec![]);
    }

    #[test]
    fn hostile_track_names_quote_safely() {
        assert_eq!(quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        let mut app = App::new(Session::empty().unwrap());
        app.run(r#"track.add audio "we\"ird \\ name""#, 0);
        let p = app.view.nodes[0].path.clone();
        app.run(&format!("mute {} on", quote(&p)), 0);
        assert!(app.view.nodes[0].mute, "{:?}", app.answer);
    }

    #[test]
    fn the_theme_reads_every_token() {
        let t = Theme::from_tokens();
        assert_eq!(t.accent, Color32::from_rgb(0xE8, 0x79, 0xF9));
        assert_eq!(t.cap, [36.0, 22.0]);
        assert_eq!(t.sizes.len(), 7);
        assert!(t.tracks.len() >= 6);
    }
}
