//! A track's sends, in the inspector and in the mixer's strips: a level knob
//! each, on and off, before or after the fader, and the way to add one.
//! Everything a right-click or a key does is also in the menu its name
//! opens, for a finger.

use super::*;
use bl_model::LaneTarget;
use bl_web::SendView;

/// How tall one send is in a strip, and the button under them.
const ROW: f32 = 44.0;
const ADD: f32 = 24.0;
/// What the sends leave a fader before they scroll instead.
const FADER: f32 = 220.0;

/// How tall the sends are on every strip when there are `left` points for
/// them and the fader: as many as the fullest strip has, if they fit.
pub(super) fn tall(nodes: &[NodeView], left: f32) -> f32 {
    let one = |n: &NodeView| {
        let more = n.sends.len() < bl_model::MAX_SENDS;
        n.sends.len() as f32 * ROW + if more { ADD } else { 0.0 }
    };
    let all = nodes.iter().map(one).fold(ADD, f32::max);
    let least = if all > ADD { ROW + ADD } else { ADD };
    all.min((left - FADER).max(least))
}

impl App {
    /// The inspector's sends: with room for words.
    pub(super) fn sends(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        for s in &n.sends {
            self.send(ui, n, s, true, out);
        }
        self.add_send(ui, n, out);
    }

    /// A strip's, `tall` points of them; the rest a scroll away.
    pub(super) fn strip_sends(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        tall: f32,
        out: &mut Vec<String>,
    ) {
        let held = ui.ctx().dragged_id();
        let r = egui::ScrollArea::vertical()
            .id_salt(("strip-sends", &n.id))
            .max_height(tall)
            .min_scrolled_height(tall)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .scroll_source(egui::scroll_area::ScrollSource {
                mouse_wheel: held.is_none(),
                ..Default::default()
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for s in &n.sends {
                    self.send(ui, n, s, false, out);
                }
                self.add_send(ui, n, out);
                ui.min_rect()
            });
        hands::let_go_unseen(ui.ctx(), r.inner_rect, r.inner);
    }

    fn send(
        &self,
        ui: &mut egui::Ui,
        n: &NodeView,
        s: &SendView,
        wide: bool,
        out: &mut Vec<String>,
    ) {
        let t = &self.theme;
        let (track, small) = (quote(&n.path), t.size(0));
        let line = ui.horizontal(|ui| {
            if !wide {
                ui.set_height(ROW);
                ui.spacing_mut().item_spacing.x = 3.0;
            }
            self.send_level(ui, n, s, if wide { 32.0 } else { 28.0 }, out);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 1.0);
                ui.horizontal(|ui| {
                    // Lit while it sends, as an insert's dot is while it plays.
                    let (r, dot) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::click());
                    let (g, c) = (ui.painter(), r.center());
                    if s.on {
                        g.circle_filled(c, 3.5, t.accent);
                    } else {
                        g.circle_stroke(c, 3.5, Stroke::new(1.0, t.muted));
                    }
                    let says = if s.on {
                        "Sending: click to turn it off"
                    } else {
                        "Off: click to bring it back"
                    };
                    let dot = dot.on_hover_text(says).explains("mixer.sendon");
                    if dot.clicked() {
                        out.push(switch(&track, s));
                    }
                    let colour = if s.on { t.text } else { t.muted };
                    let size = if wide { t.size(1) } else { small };
                    let name = RichText::new(&s.name).size(size).color(colour);
                    let name = egui::Label::new(name)
                        .truncate()
                        .selectable(false)
                        .sense(Sense::click());
                    let name = ui
                        .add(name)
                        .on_hover_text(what_it_says(s))
                        .explains("mixer.sends");
                    let ask = name.clicked() || name.secondary_clicked();
                    egui::Popup::menu(&name)
                        .open_memory(ask.then_some(egui::SetOpenCommand::Toggle))
                        .show(|ui| send_menu(ui, n, s, &track, out));
                });
                ui.horizontal(|ui| {
                    // Pre or post the fader, by word (BL-ENC-01).
                    let word = RichText::new(if s.pre { "PRE" } else { "POST" }).size(small - 1.0);
                    let r = ui
                        .selectable_label(s.pre, word)
                        .on_hover_text("Take the send before or after the fader")
                        .explains("mixer.prepost");
                    if r.clicked() {
                        out.push(other_side(&track, s));
                    }
                    if wide {
                        let r = ui.small_button("×").on_hover_text("Remove this send");
                        if r.clicked() {
                            out.push(remove(&track, s));
                        }
                    }
                });
            });
        });
        // Clear of the next one's, whatever a font makes of the words.
        debug_assert!(wide || line.response.rect.height() <= ROW + 4.0);
    }

    fn send_level(
        &self,
        ui: &mut egui::Ui,
        n: &NodeView,
        s: &SendView,
        size: f32,
        out: &mut Vec<String>,
    ) {
        let travel = Travel {
            to_pos: &|db| db_to_pos(db.min(6.0)),
            from_pos: &|p| round_db(pos_to_db(p).min(6.0)),
            text: &db_text,
        };
        let target = s.to.parse().ok().map(LaneTarget::Send);
        let moved = target.as_ref().and_then(|x| self.moved_to(n, x));
        // Its own by track and bus: the same place is another knob when the
        // strips or the sends move.
        let id = ui.scope_id().with(("send", &n.id, &s.to));
        let name = format!("send to {}", s.name);
        let stands = moved.unwrap_or(s.level_db);
        let got = law_knob(
            ui,
            &self.theme,
            id,
            stands,
            0.0,
            &name,
            Look::Plain,
            &travel,
            size,
        );
        let r = got.response.explains("mixer.sends");
        if let Some(target) = &target {
            if let Some(v) = got.held {
                hands::on(ui, n, target, v, stands);
            }
            r.context_menu(|ui| Self::automate_menu(ui, n, target, out));
        }
        if let Some(v) = got.value {
            out.push(set(&quote(&n.path), s, v, s.pre));
        }
    }

    /// One click to send to any bus, or to a new one.
    fn add_send(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = self.theme.clone();
        if n.sends.len() >= bl_model::MAX_SENDS {
            return;
        }
        let busses = self.busses_for(n);
        let new_bus = self.new_bus_name();
        ui.menu_button(RichText::new("+ Send").color(t.muted), |ui| {
            for (id, name, path) in &busses {
                let taken = n.sends.iter().any(|s| &s.to == id);
                if ui.add_enabled(!taken, egui::Button::new(name)).clicked() {
                    out.push(format!("send.set {} {} -12", quote(&n.path), quote(path)));
                    ui.close();
                }
            }
            if !busses.is_empty() {
                ui.separator();
            }
            if ui.button(format!("+ New bus ({new_bus})")).clicked() {
                out.push(format!("track.add aux {}", quote(&new_bus)));
                out.push(format!(
                    "send.set {} {} -12",
                    quote(&n.path),
                    quote(&new_bus)
                ));
                ui.close();
            }
            // Ready-made returns: a wet reverb or a tempo-timed delay on a
            // new aux track, this track sending to it.
            ui.separator();
            for (preset, label) in [
                ("plate", "+ Plate reverb return"),
                ("room", "+ Room reverb return"),
                ("delay", "+ Quarter-note delay return"),
                ("space", "+ Plate and delay returns"),
            ] {
                if ui.button(label).clicked() {
                    out.push(format!("sends.add {preset} --from {}", quote(&n.path)));
                    ui.close();
                }
            }
        });
    }
}

fn set(track: &str, s: &SendView, db: f64, pre: bool) -> String {
    let pre = if pre { " --pre" } else { "" };
    format!("send.set {track} {} {db:.1}{pre}", s.to)
}

fn other_side(track: &str, s: &SendView) -> String {
    set(track, s, s.level_db, !s.pre)
}

fn switch(track: &str, s: &SendView) -> String {
    let to = if s.on { "off" } else { "on" };
    format!("send.on {track} {} {to}", s.to)
}

fn remove(track: &str, s: &SendView) -> String {
    format!("send.remove {track} {}", s.to)
}

fn what_it_says(s: &SendView) -> String {
    format!(
        "Send to {}: {:+.1} dB, {}{}",
        s.name,
        s.level_db,
        if s.pre {
            "before the fader"
        } else {
            "after the fader"
        },
        if s.on { "" } else { ", off" }
    )
}

/// All a send can do, for a click on its name.
fn send_menu(ui: &mut egui::Ui, n: &NodeView, s: &SendView, track: &str, out: &mut Vec<String>) {
    ui.set_min_width(170.0);
    ui.label(RichText::new(what_it_says(s)).weak());
    let side = if s.pre {
        "Take it after the fader"
    } else {
        "Take it before the fader"
    };
    for (word, line) in [
        (if s.on { "Turn off" } else { "Turn on" }, switch(track, s)),
        (side, other_side(track, s)),
        ("Remove", remove(track, s)),
    ] {
        if ui.button(word).clicked() {
            out.push(line);
            ui.close();
        }
    }
    if let Ok(bus) = s.to.parse() {
        ui.separator();
        App::automate_menu(ui, n, &LaneTarget::Send(bus), out);
    }
}
