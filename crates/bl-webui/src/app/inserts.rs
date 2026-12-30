//! Insert slots in the mixer and the inspector: each slot shows its plugin
//! with a bypass dot; an empty slot opens the built-in plugin picker; slots
//! drag to reorder; the inspector opens one insert's settings, turned along
//! each setting's control law (plan §2p), with its gain-reduction readout.
//! Every change is a command (`insert.*`), never a direct edit.

use super::automation::Automated;
use super::modulators::{dropped, ring, ModDrag, ModPlace};
use super::{quote, App, MASTER};
use crate::explain::{self, Explains};
use crate::knob::{law_knob, mod_ring, Look, ModRing, Travel};
use crate::law::{value_text, ControlLaw, Shape};
use crate::theme::Theme;
use bl_web::{InsertView, NodeView, ParamView};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke};

/// Slots a strip shows before any are filled (plan §2q).
pub(crate) const FIRST_SLOTS: usize = 5;
/// Width of one knob with its name and readout ("-20.0 dB", "5.00 ms").
const KNOB_CELL: f32 = 60.0;
/// Past this many inserts the list suggests a stack, a bus or a bounce.
pub(crate) const HINT_AFTER: usize = 8;

/// What a dragged slot carries: whose insert, and from which slot.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SlotDrag {
    node: String,
    from: usize,
}

/// A plugin on its way to another slot, by the pointer; with a plus if it's
/// a copy.
fn carried(ui: &egui::Ui, t: &Theme, at: egui::Pos2, name: &str, copy: bool) {
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carried insert"));
    let g = ui.ctx().layer_painter(layer);
    let word = if copy {
        format!("+ {name}")
    } else {
        name.to_owned()
    };
    let word = g.layout_no_wrap(word, FontId::proportional(t.size(1)), t.accent_bright);
    let r = Rect::from_min_size(at + vec2(12.0, 8.0), word.size() + vec2(12.0, 6.0));
    g.rect(
        r,
        CornerRadius::same(4),
        t.raise,
        Stroke::new(1.0, t.accent),
        egui::StrokeKind::Inside,
    );
    g.galley(r.min + vec2(6.0, 3.0), word, t.text);
}

/// Slots to show for a strip: the filled ones and one empty, at least
/// five, at most the cap.
pub(crate) fn slots_for(n: &NodeView) -> usize {
    slots_for_count(n.inserts.len())
}

fn slots_for_count(filled: usize) -> usize {
    (filled + 1).clamp(FIRST_SLOTS, bl_model::MAX_INSERTS)
}

/// Kinds that reduce gain and so get a GR readout.
fn reduces_gain(kind: &str) -> bool {
    matches!(kind, "gate" | "compressor" | "limiter" | "multiband")
}

/// A name on one line of this width: a little smaller if that's enough,
/// else cut short.
fn fitted(
    g: &egui::Painter,
    name: &str,
    size: f32,
    colour: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    for smaller in [0.0, 1.0] {
        let font = FontId::proportional(size - smaller);
        let whole = g.layout_no_wrap(name.to_owned(), font, colour);
        if whole.size().x <= width {
            return whole;
        }
    }
    let font = FontId::proportional(size - 1.0);
    let mut job = egui::text::LayoutJob::simple(name.to_owned(), font, colour, width.max(1.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    g.layout_job(job)
}

impl App {
    /// The shell's latest gain reduction for a node's insert, dB (≤ 0).
    pub fn set_reduction(&mut self, node_id: &str, slot: usize, db: f32) {
        if slot >= bl_model::MAX_INSERTS || !db.is_finite() {
            return;
        }
        // The shell calls the master "master".
        let node_id = if node_id == "master" { MASTER } else { node_id };
        let v = self.reductions.entry(node_id.to_owned()).or_default();
        if v.len() <= slot {
            v.resize(slot + 1, 0.0);
        }
        v[slot] = db.clamp(-144.0, 0.0);
    }

    /// The master as a strip the insert slots and inspector can show.
    pub(super) fn master_node(&self) -> NodeView {
        self.view.master.clone()
    }

    fn reduction(&self, node_id: &str, slot: usize) -> Option<f32> {
        self.reductions.get(node_id)?.get(slot).copied()
    }

    /// A strip's insert slots (`rows` of them, so strips line up).
    pub(super) fn strip_inserts(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        rows: usize,
        out: &mut Vec<String>,
    ) {
        for i in 0..rows.min(bl_model::MAX_INSERTS) {
            self.insert_slot(ui, n, i, false, None, out);
        }
    }

    /// One in a track's header, `tall` points high.
    pub(super) fn head_slot(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        i: usize,
        tall: f32,
        out: &mut Vec<String>,
    ) {
        self.insert_slot(ui, n, i, false, Some(tall), out);
    }

    /// The inspector's INSERTS section: slots, the hint past eight, and the
    /// open insert's settings.
    pub(super) fn inspector_inserts(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        out: &mut Vec<String>,
    ) {
        let t = self.theme.clone();
        for i in 0..slots_for(n) {
            self.insert_slot(ui, n, i, true, None, out);
            let open = self
                .open_insert
                .as_ref()
                .is_some_and(|(id, s)| id == &n.id && *s == i);
            if let (true, Some(ins)) = (open, n.inserts.get(i)) {
                self.insert_settings(ui, &t, n, i, ins, out);
            }
        }
        if n.inserts.len() > HINT_AFTER {
            ui.label(
                RichText::new(
                    "That's a lot on one track: a stack, a bus or a bounce may serve better.",
                )
                .size(t.size(0))
                .color(t.muted),
            );
        }
    }

    /// One slot: number, bypass dot, plugin name (or a dash), and on wide
    /// slots the gain reduction. Click an empty slot to pick a plugin;
    /// click a filled one to open its settings; drag one onto another slot
    /// to move it; right-click for bypass and remove.
    fn insert_slot(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        i: usize,
        wide: bool,
        tall: Option<f32>,
        out: &mut Vec<String>,
    ) {
        let t = self.theme.clone();
        let ins = n.inserts.get(i);
        let h = if let Some(tall) = tall {
            tall
        } else if wide {
            t.size(2) + 8.0
        } else {
            t.size(1) + 4.0
        };
        let edge = if tall.is_some() { 0.0 } else { 4.0 };
        let w = (ui.available_width() - edge).max(20.0);
        let sense = if ins.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let (r, resp) = ui.allocate_exact_size(vec2(w, h), sense);
        let open = self
            .open_insert
            .as_ref()
            .is_some_and(|(id, s)| id == &n.id && *s == i);
        // With Option (Alt) it's copied, to any track's slots.
        let copies = ui.input(|i| i.modifiers.alt);
        let dropping = resp
            .dnd_hover_payload::<SlotDrag>()
            .is_some_and(|p| copies || p.node == n.id);
        let size = if wide || tall.is_some() {
            t.size(1)
        } else {
            t.size(0)
        };
        if ui.is_rect_visible(r) {
            let g = ui.painter();
            g.rect(
                r,
                CornerRadius::same(2),
                match (open, ins, tall) {
                    (true, ..) => t.raise,
                    (_, None, Some(_)) if !resp.hovered() => Color32::TRANSPARENT,
                    _ => t.bg,
                },
                Stroke::new(1.0, if dropping || open { t.accent } else { t.line }),
                egui::StrokeKind::Inside,
            );
            g.text(
                r.left_center() + vec2(4.0, 0.0),
                Align2::LEFT_CENTER,
                format!("{}", i + 1),
                FontId::monospace(size - 2.0),
                t.muted,
            );
            let lost =
                ins.is_some_and(|x| self.lost.has(n, Some(i)) || self.offs.why(&x.kind).is_some());
            let name_at = r.left_center() + vec2(if ins.is_some() { 26.0 } else { 16.0 }, 0.0);
            match ins {
                Some(x) => {
                    // The dot is lit while the plugin plays (BL-ENC-01: state by shape and colour).
                    let c = dot_rect(r).center();
                    if x.bypass || self.offs.why(&x.kind).is_some() {
                        g.circle_stroke(c, 3.5, Stroke::new(1.0, t.muted));
                    } else {
                        g.circle_filled(c, 3.5, t.accent);
                    }
                    let colour = if x.bypass || !x.known {
                        t.muted
                    } else {
                        t.text
                    };
                    // Up to the marks at the slot's end, if it has any.
                    let end = match (wide, x.gain_match) {
                        (true, _) => 92.0,
                        (false, true) => 16.0,
                        (false, false) => 4.0,
                    };
                    let end = if lost {
                        // Its settings didn't load: a mark by the name's end.
                        let at = r.right_center() - vec2(end + 2.0, 0.0);
                        let font = FontId::monospace(size);
                        g.text(at, Align2::RIGHT_CENTER, "!", font, t.accent_bright);
                        end + 10.0
                    } else {
                        end
                    };
                    // Blended: a small dial, as full as the plugin is loud.
                    let wet = (x.blend.value / x.blend.max).clamp(0.0, 1.0) as f32;
                    let end = if wet < 1.0 {
                        let at = r.right_center() - vec2(end + 6.0, 0.0);
                        dial(g, at, wet, if x.bypass { t.muted } else { t.accent });
                        end + 14.0
                    } else {
                        end
                    };
                    let name = fitted(g, &x.name, size, colour, r.right() - end - name_at.x);
                    g.galley(name_at - vec2(0.0, name.size().y / 2.0), name, colour);
                    if x.modulators.iter().any(|m| m.on && !m.targets.is_empty()) {
                        // Something moves its settings: a small wave.
                        let left = r.right_center() - vec2(if wide { 88.0 } else { 26.0 }, 0.0);
                        let wave = (0..=12).map(|k| {
                            let x = k as f32;
                            left + vec2(x, -3.0 * (x / 12.0 * std::f32::consts::TAU).sin())
                        });
                        g.add(egui::Shape::line(
                            wave.collect(),
                            Stroke::new(1.5, t.modulation),
                        ));
                    }
                    if x.gain_match {
                        // The gain-match badge: an equals sign by the name's end.
                        let at = if wide {
                            r.right_center() - vec2(64.0, 0.0)
                        } else {
                            r.right_center() - vec2(6.0, 0.0)
                        };
                        g.text(
                            at,
                            Align2::RIGHT_CENTER,
                            "=",
                            FontId::monospace(size),
                            t.accent,
                        );
                    }
                    if wide && reduces_gain(&x.kind) {
                        let gr = self.reduction(&n.id, i).unwrap_or(0.0);
                        g.text(
                            r.right_center() - vec2(4.0, 0.0),
                            Align2::RIGHT_CENTER,
                            format!("GR {gr:.1}"),
                            FontId::monospace(size - 2.0),
                            if gr < -0.05 { t.accent } else { t.muted },
                        );
                    }
                }
                None => {
                    g.text(
                        name_at,
                        Align2::LEFT_CENTER,
                        if tall.is_some() { "+ Insert" } else { "—" },
                        FontId::proportional(size),
                        t.muted,
                    );
                }
            }
        }

        let path = quote(&n.called);
        let dropped = resp.dnd_release_payload::<SlotDrag>();
        if let Some(x) = ins {
            let dot = ui.interact(dot_rect(r), resp.id.with("dot"), Sense::click());
            if dot.clicked() {
                out.push(format!("insert.bypass {path} {}", i + 1));
            }
            dot.on_hover_text(if x.bypass {
                "Bypassed: click to bring back"
            } else {
                "Playing: click to bypass"
            })
            .explains("mixer.bypass");
            resp.dnd_set_drag_payload(SlotDrag {
                node: n.id.clone(),
                from: i,
            });
            if let (true, Some(at)) = (resp.dragged(), ui.input(|i| i.pointer.hover_pos())) {
                carried(ui, &t, at, &x.name, copies);
            }
            if resp.clicked() {
                self.edit.selected_track = Some(n.id.clone());
                self.open_insert = if open { None } else { Some((n.id.clone(), i)) };
            }
            let hover = if let Some(why) = self.offs.why(&x.kind) {
                format!("Insert {}: switched off. {why}", i + 1)
            } else if self.lost.has(n, Some(i)) {
                format!(
                    "Insert {}: {}'s settings couldn't be loaded (click to choose what to do)",
                    i + 1,
                    x.name
                )
            } else if x.known {
                format!(
                    "Insert {}: {} (click for settings, drag to move, with Option or Alt to copy)",
                    i + 1,
                    x.name
                )
            } else {
                format!(
                    "Insert {}: {} isn't available on this computer",
                    i + 1,
                    x.name
                )
            };
            let resp = resp
                .on_hover_text(hover)
                .explains_with(|| explain::insert_topic(x));
            let last = n.inserts.len().saturating_sub(1);
            resp.context_menu(|ui| {
                // Reordering without a drag (every list of plugins can be reordered both ways).
                for (to, label) in [
                    (i.checked_sub(1), "Move up"),
                    ((i < last).then_some(i + 1), "Move down"),
                    ((i > 1).then_some(0), "Move to top"),
                    ((i + 1 < last).then_some(last), "Move to bottom"),
                ] {
                    if let Some(to) = to {
                        if ui.button(label).clicked() {
                            out.push(format!("insert.move {path} {} {}", i + 1, to + 1));
                            ui.close();
                        }
                    }
                }
                ui.separator();
                ui.menu_button("Copy to…", |ui| {
                    if ui.button("The next slot").clicked() {
                        out.push(format!("insert.copy {path} {}", i + 1));
                        ui.close();
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            let all = self.view.nodes.iter().chain([&self.view.master]);
                            for to in all.filter(|to| to.id != n.id && to.kind != "folder_stack") {
                                if ui.button(&to.name).clicked() {
                                    let to = quote(&to.called);
                                    out.push(format!("insert.copy {path} {} --to {to}", i + 1));
                                    ui.close();
                                }
                            }
                        });
                });
                ui.separator();
                if ui
                    .button(if x.bypass { "Bring back" } else { "Bypass" })
                    .clicked()
                {
                    out.push(format!("insert.bypass {path} {}", i + 1));
                    ui.close();
                }
                if ui.button("Remove").clicked() {
                    out.push(format!("insert.remove {path} {}", i + 1));
                    if open {
                        self.open_insert = None;
                    }
                    ui.close();
                }
            });
        } else {
            let resp = resp
                .on_hover_text(format!("Insert {}: empty, click to add a plugin", i + 1))
                .explains("mixer.inserts");
            egui::Popup::menu(&resp).show(|ui| plugin_picker(ui, &t, &path, n, out));
        }
        if let Some(p) = dropped {
            if copies {
                let mut all = self.view.nodes.iter().chain([&self.view.master]);
                let from = all.find(|m| m.id == p.node);
                if let Some(from) = from.filter(|m| m.id != n.id || p.from != i) {
                    let (from, slot) = (quote(&from.called), p.from + 1);
                    out.push(format!("insert.copy {from} {slot} {} --to {path}", i + 1));
                    self.open_insert = None;
                }
            } else if p.node == n.id && p.from != i && !n.inserts.is_empty() {
                let to = i.min(n.inserts.len() - 1);
                if to != p.from {
                    out.push(format!("insert.move {path} {} {}", p.from + 1, to + 1));
                    self.open_insert = None;
                }
            }
        }
    }

    /// The open insert's settings: knobs for levels, times and frequencies,
    /// switches, and choices, each along its law.
    fn insert_settings(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        n: &NodeView,
        i: usize,
        ins: &InsertView,
        out: &mut Vec<String>,
    ) {
        egui::Frame::new()
            .fill(t.panel)
            .stroke(Stroke::new(1.0, t.line))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(vec2(6.0, 4.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.slot_controls(ui, t, n, i, ins, out);
                self.offs.ask(ui, t, &ins.kind, out);
                if self.lost.has(n, Some(i)) {
                    let track = quote(&n.called);
                    let line = |what: &str| format!("insert.settings {track} {} {what}", i + 1);
                    super::lost::ask(ui, t, &ins.name, &line, out);
                }
                if bl_dsp::hosted_id(&ins.kind).is_some() {
                    return;
                }
                if !ins.known {
                    ui.label(
                        RichText::new("Backline can't open this plugin here; the slot keeps it for computers that can.")
                            .size(t.size(0))
                            .color(t.muted),
                    );
                    return;
                }
                if ins.params.is_empty() {
                    ui.label(RichText::new("No settings.").size(t.size(0)).color(t.muted));
                    return;
                }
                let p = quote(&n.called);
                // Sidechain: listen to another track instead. On a row of its
                // own: a track can have any name.
                    if ins.keyed && n.id != MASTER {
                        let name_of = |id: &str| self.view.nodes.iter().find(|x| x.id == id).map(|x| x.name.clone());
                        let shown = match ins.sidechain.as_deref() {
                            None => "own input".to_owned(),
                            Some(id) => name_of(id).unwrap_or_else(|| "a track that's gone".to_owned()),
                        };
                        egui::ComboBox::from_id_salt(("key", &n.id, i))
                            .truncate()
                            .selected_text(RichText::new(format!("Key: {shown}")).size(t.size(0)))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(ins.sidechain.is_none(), "Own input").clicked() {
                                    out.push(format!("insert.sidechain {p} {} off", i + 1));
                                }
                                for x in self.view.nodes.iter().filter(|x| x.id != n.id && x.kind != "folder_stack") {
                                    let on = ins.sidechain.as_deref() == Some(x.id.as_str());
                                    if ui.selectable_label(on, &x.path).clicked() {
                                        out.push(format!("insert.sidechain {p} {} {}", i + 1, quote(&x.called)));
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Sidechain: duck or open this plugin from another track's sound (a kick under a bass)")
                            .explains("mixer.sidechain");
                    }
                let set = |id: &str, v: String| {
                    format!("insert.set {} {} {id} {v}", quote(&n.called), i + 1)
                };
                let place = ModPlace::insert(n, i);
                self.plugin_settings(ui, t, ins, &place, &set, out);
            });
    }

    /// What any plugin's slot has, whoever makes it: how much of it is
    /// heard, gain-match and delta, and the way to its own window.
    fn slot_controls(
        &self,
        ui: &mut egui::Ui,
        t: &Theme,
        n: &NodeView,
        i: usize,
        ins: &InsertView,
        out: &mut Vec<String>,
    ) {
        let p = quote(&n.called);
        let place = ModPlace::insert(n, i);
        let set = |_: &str, v: String| format!("insert.mix {p} {} {v}", i + 1);
        let at = |q: &ParamView| ring(ins, q, self.modulated(&place, ins.params.len()));
        let drop = |d: &ModDrag, q: &ParamView| dropped(d, &place, ins, q);
        let panel = SettingsPanel {
            of: (&ins.kind, &ins.name),
            set: &set,
            ring: &at,
            drop: &drop,
            lanes: Some(Automated::of(self, n, ins)),
        };
        ui.horizontal(|ui| {
            knob_cell(ui, t, &ins.blend, &panel, out);
            ui.vertical(|ui| {
                if bl_dsp::hosted_id(&ins.kind).is_some()
                    && ui
                        .button(format!("Open {}", ins.name))
                        .on_hover_text("Its own window: its settings are kept with the song")
                        .clicked()
                {
                    out.push(format!("insert.open {p} {}", i + 1));
                }
                let word = |w: &str| RichText::new(w).size(t.size(0));
                // Wraps: a row wider than the inspector would push the
                // buttons at the right of what follows out of sight.
                ui.horizontal_wrapped(|ui| {
                    let r = ui
                        .selectable_label(ins.gain_match, word("Gain match"))
                        .on_hover_text(
                            "Trim the output to the input's loudness, so bypass compares fairly",
                        )
                        .explains("mixer.gainmatch");
                    if r.clicked() {
                        let to = if ins.gain_match { "off" } else { "on" };
                        out.push(format!("insert.match {p} {} {to}", i + 1));
                    }
                    let r = ui
                        .selectable_label(ins.delta, word("Delta"))
                        .on_hover_text("Hear only what this plugin changes")
                        .explains("mixer.delta");
                    if r.clicked() {
                        let to = if ins.delta { "off" } else { "on" };
                        out.push(format!("insert.delta {p} {} {to}", i + 1));
                    }
                    let hear = egui::Button::new(word("Hear the difference"));
                    let r = ui
                        .add_enabled(!ins.bypass, hear)
                        .on_hover_text("Flip between the track with this plugin and without it, as loud as each other")
                        .on_disabled_hover_text("It's bypassed, so there's no difference to hear");
                    if r.explains("song.hear").clicked() {
                        out.push(format!("compare.without {p} {}", i + 1));
                    }
                });
            });
        });
    }

    /// A plugin Backline runs: its knobs, with what its modulators do to
    /// them, and the modulators below.
    pub(super) fn plugin_settings(
        &self,
        ui: &mut egui::Ui,
        t: &Theme,
        plugin: &InsertView,
        place: &ModPlace,
        set: &dyn Fn(&str, String) -> String,
        out: &mut Vec<String>,
    ) {
        let all: Vec<&ParamView> = plugin.params.iter().collect();
        let node = self.view.strips().find(|n| n.id == place.node);
        let at = |p: &ParamView| {
            let i = plugin.params.iter().position(|q| q.id == p.id)?;
            ring(plugin, p, self.modulated(place, i))
        };
        let drop = |d: &ModDrag, p: &ParamView| dropped(d, place, plugin, p);
        let panel = SettingsPanel {
            of: (&plugin.kind, &plugin.name),
            set,
            ring: &at,
            drop: &drop,
            lanes: node.map(|n| Automated::of(self, n, plugin)),
        };
        knobs(ui, t, &all, &panel, out);
        self.modulators(ui, t, place, plugin, out);
    }
}

/// How a panel of settings talks to its plugin: the command that sets one,
/// what modulators do to it, and what dropping a modulator on it runs.
pub(super) struct SettingsPanel<'a> {
    /// The plugin (or modulator), by kind and name: what explains them.
    pub of: (&'a str, &'a str),
    pub set: &'a dyn Fn(&str, String) -> String,
    pub ring: &'a dyn Fn(&ParamView) -> Option<ModRing>,
    pub drop: &'a dyn Fn(&ModDrag, &ParamView) -> Option<String>,
    /// The lanes its settings have or can have.
    pub lanes: Option<Automated<'a>>,
}

impl<'a> SettingsPanel<'a> {
    /// Settings nothing modulates.
    pub fn plain(of: (&'a str, &'a str), set: &'a dyn Fn(&str, String) -> String) -> Self {
        SettingsPanel {
            of,
            set,
            ring: &|_| None,
            drop: &|_, _| None,
            lanes: None,
        }
    }
}

/// Settings as controls: switches and choices on one row, then knobs in
/// rows that fit, each along its law.
pub(super) fn knobs(
    ui: &mut egui::Ui,
    t: &Theme,
    params: &[&ParamView],
    panel: &SettingsPanel,
    out: &mut Vec<String>,
) {
    let (knobs, others): (Vec<&ParamView>, Vec<&ParamView>) =
        params.iter().partition(|p| p.is_knob());
    if !others.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for p in others {
                let topic = || explain::setting_topic(panel.of.0, panel.of.1, p.id);
                let moved = panel.lanes.as_ref().and_then(|l| l.moved(p));
                let (r, v) = choice_control(ui, t, moved.as_ref().unwrap_or(p), topic);
                if let Some(v) = v {
                    out.push((panel.set)(p.id, quote(&v)));
                }
                if let Some(l) = &panel.lanes {
                    l.menu(&r, p, out);
                }
            }
        });
    }
    // Wrapping layouts can't know a knob's width before drawing it.
    let cell = KNOB_CELL + ui.spacing().item_spacing.x;
    let cols = ((ui.available_width() / cell).floor() as usize).max(1);
    for row in knobs.chunks(cols) {
        ui.horizontal(|ui| {
            for p in row {
                knob_cell(ui, t, p, panel, out);
            }
        });
    }
}

/// A knob with its name and value, as wide as the others, that takes a
/// modulator dropped on it.
fn knob_cell(
    ui: &mut egui::Ui,
    t: &Theme,
    p: &ParamView,
    panel: &SettingsPanel,
    out: &mut Vec<String>,
) {
    let cell = ui.vertical(|ui| {
        ui.set_width(KNOB_CELL);
        one_knob(ui, t, p, panel, out);
    });
    let r = cell.response;
    if r.dnd_hover_payload::<ModDrag>()
        .is_some_and(|d| (panel.drop)(&d, p).is_some())
    {
        ui.painter().rect_stroke(
            r.rect,
            CornerRadius::same(3),
            Stroke::new(1.5, t.modulation),
            egui::StrokeKind::Outside,
        );
    }
    if let Some(d) = r.dnd_release_payload::<ModDrag>() {
        out.extend((panel.drop)(&d, p));
    }
}

fn one_knob(
    ui: &mut egui::Ui,
    t: &Theme,
    p: &ParamView,
    panel: &SettingsPanel,
    out: &mut Vec<String>,
) {
    ui.label(RichText::new(p.name).size(t.size(0) - 1.0).color(t.muted));
    let moved = panel.lanes.as_ref().and_then(|l| l.moved(p));
    let p = moved.as_ref().unwrap_or(p);
    let law = law_of(p);
    let travel = Travel {
        to_pos: &|v| law.to_pos(v),
        from_pos: &|q| law.from_pos(q),
        text: &|v| value_text(v, p.unit),
    };
    // What it sets says whose it is: in another track's pane the same place
    // is another knob.
    let id = ui
        .scope_id()
        .with(("setting", (panel.set)(p.id, String::new())));
    let look = if p.min < 0.0 && p.max > 0.0 {
        Look::Bipolar
    } else {
        Look::Plain
    };
    let mut k = law_knob(ui, t, id, p.value, p.default, p.name, look, &travel, 36.0);
    k.response = k
        .response
        .explains_with(|| explain::setting_topic(panel.of.0, panel.of.1, p.id));
    if let Some(ring) = (panel.ring)(p) {
        mod_ring(ui, t, k.response.rect, law.to_pos(p.value) as f32, &ring);
    }
    if let Some(v) = k.value {
        out.push((panel.set)(p.id, format!("{v:.4}")));
    }
    if let Some(l) = &panel.lanes {
        if let Some(v) = k.held {
            l.held(ui, p, v);
        }
        l.menu(&k.response, p, out);
    }
}

/// A small round of a knob's travel, filled up to `share` of it.
fn dial(g: &egui::Painter, at: egui::Pos2, share: f32, colour: egui::Color32) {
    use std::f32::consts::PI;
    let point = |q: f32| {
        let a = PI * (0.75 + 1.5 * q);
        at + 4.5 * vec2(a.cos(), a.sin())
    };
    let arc = |to: f32| (0..=12).map(|k| point(to * k as f32 / 12.0)).collect();
    let faint = colour.gamma_multiply(0.35);
    g.add(egui::Shape::line(arc(1.0), Stroke::new(1.5, faint)));
    if share > 0.0 {
        g.add(egui::Shape::line(arc(share), Stroke::new(1.5, colour)));
    }
    g.line_segment([at, point(share)], Stroke::new(1.0, colour));
}

/// The bypass dot's hit area inside a slot.
fn dot_rect(slot: Rect) -> Rect {
    Rect::from_center_size(slot.left_center() + vec2(18.0, 0.0), vec2(12.0, 12.0))
}

/// A setting's control law, from its catalogue law and range.
pub(crate) fn law_of(p: &ParamView) -> ControlLaw {
    let shape = if p.law == "log" {
        Shape::Log
    } else {
        Shape::Linear
    };
    ControlLaw::new(shape, p.min, p.max)
}

/// A switch (a word that lights) or a choice (a short menu). Returns the
/// new value, as the command takes it, when changed.
fn choice_control(
    ui: &mut egui::Ui,
    t: &Theme,
    p: &ParamView,
    topic: impl FnOnce() -> String,
) -> (egui::Response, Option<String>) {
    if p.law == "switch" {
        let on = p.value >= 0.5;
        let r = ui
            .selectable_label(on, RichText::new(p.name).size(t.size(0)))
            .on_hover_text(format!("{}: {}", p.name, if on { "on" } else { "off" }))
            .explains_with(topic);
        let picked = r
            .clicked()
            .then(|| if on { "off" } else { "on" }.to_owned());
        return (r, picked);
    }
    let now = p.value.round().max(0.0) as usize;
    let shown = p.choices.get(now).copied().unwrap_or("?");
    let mut picked = None;
    let r = egui::ComboBox::from_id_salt(("choice", p.id))
        .selected_text(RichText::new(format!("{}: {shown}", p.name)).size(t.size(0)))
        .show_ui(ui, |ui| {
            for (k, c) in p.choices.iter().enumerate() {
                if ui.selectable_label(k == now, *c).clicked() && k != now {
                    picked = Some(c.to_string());
                }
            }
        })
        .response
        .explains_with(topic);
    (r, picked)
}

/// The built-in plugin picker: the catalogue by group, effects first;
/// generators say that they replace the track's sound.
fn plugin_picker(ui: &mut egui::Ui, t: &Theme, path: &str, n: &NodeView, out: &mut Vec<String>) {
    ui.set_min_width(180.0);
    if n.inserts.len() >= bl_model::MAX_INSERTS {
        ui.label(RichText::new("This track's slots are full.").color(t.muted));
        return;
    }
    let mut groups: Vec<&str> = bl_dsp::CATALOG.iter().map(|s| s.group).collect();
    groups.dedup();
    groups.sort_by_key(|g| (*g == "Utility", *g));
    groups.dedup();
    for g in groups {
        ui.label(
            RichText::new(g.to_uppercase())
                .size(t.size(0) - 1.0)
                .color(t.muted),
        );
        for s in bl_dsp::CATALOG.iter().filter(|s| s.group == g) {
            let label = if s.generator {
                format!("{} (replaces the sound)", s.name)
            } else {
                s.name.to_owned()
            };
            if ui.button(label).on_hover_text(s.summary).clicked() {
                out.push(format!("insert.add {path} {}", s.kind));
                ui.close();
            }
        }
    }
    // Airwindows: one submenu, by kind (186 would fill the screen).
    ui.separator();
    ui.menu_button(format!("Airwindows ({})", bl_dsp::AIRWINDOWS.len()), |ui| {
        let mut kinds: Vec<&str> = bl_dsp::AIRWINDOWS.iter().map(|s| s.group).collect();
        kinds.sort_unstable();
        kinds.dedup();
        for g in kinds {
            ui.menu_button(g.trim_start_matches("Airwindows · "), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(420.0)
                    .show(ui, |ui| {
                        for s in bl_dsp::AIRWINDOWS.iter().filter(|s| s.group == g) {
                            if ui.button(s.name).on_hover_text(s.summary).clicked() {
                                out.push(format!("insert.add {path} {}", s.kind));
                                ui.close();
                            }
                        }
                    });
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::app::View;
    use bl_web::Session;

    #[test]
    fn strips_show_five_slots_and_grow_to_the_cap() {
        assert_eq!(slots_for_count(0), FIRST_SLOTS);
        assert_eq!(slots_for_count(7), 8);
        assert_eq!(slots_for_count(40), bl_model::MAX_INSERTS);
    }

    fn draw(app: &mut App, song: &mut Session, ctx: &egui::Context) {
        let mut out = ctx.run_ui(Default::default(), |ui| app.ui(ui, 0, song));
        out.textures_delta.clear();
    }

    #[test]
    fn inserts_are_added_set_bypassed_and_drawn_in_both_places() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let n = app
            .view
            .nodes
            .iter()
            .find(|n| n.kind == "audio_track")
            .unwrap()
            .clone();
        let p = quote(&n.called);
        for k in ["compressor", "gate", "limiter", "utility", "tone", "noise"] {
            app.run(&mut song, &format!("insert.add {p} {k}"), 0);
        }
        app.run(&mut song, &format!("insert.set {p} 1 ratio 8"), 0);
        app.run(&mut song, &format!("insert.bypass {p} 2"), 0);
        app.run(&mut song, &format!("insert.match {p} 1 on"), 0);
        app.run(&mut song, &format!("insert.delta {p} 1"), 0);
        let now = app
            .view
            .nodes
            .iter()
            .find(|x| x.id == n.id)
            .unwrap()
            .clone();
        assert_eq!(now.inserts.len(), 6);
        assert!(now.inserts[1].bypass);
        assert!(now.inserts[0].gain_match && now.inserts[0].delta);
        let ratio = now.inserts[0]
            .params
            .iter()
            .find(|q| q.id == "ratio")
            .unwrap();
        assert_eq!(ratio.value, 8.0);
        app.edit.selected_track = Some(n.id.clone());
        for slot in 0..6 {
            app.open_insert = Some((n.id.clone(), slot));
            app.set_reduction(&n.id, slot, -4.5);
            for tab in [View::Tracks, View::Mixer] {
                app.tab = tab;
                draw(&mut app, &mut song, &ctx);
            }
        }
        // Past eight, the hint; past the cap, a refusal, not a panic.
        for _ in 0..10 {
            app.run(&mut song, &format!("insert.add {p} utility"), 0);
        }
        let full = app.view.nodes.iter().find(|x| x.id == n.id).unwrap();
        assert_eq!(full.inserts.len(), bl_model::MAX_INSERTS);
        assert!(app.answer.as_ref().unwrap().1, "the thirteenth is refused");
        draw(&mut app, &mut song, &ctx);
    }

    #[test]
    fn every_settings_panel_draws_with_any_stored_value() {
        // Stored values from a hostile song are clamped by the view; the
        // panel must draw for every built-in at its edges.
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let n = app
            .view
            .nodes
            .iter()
            .find(|n| n.kind == "audio_track")
            .unwrap()
            .clone();
        let p = quote(&n.called);
        app.edit.selected_track = Some(n.id.clone());
        for spec in bl_dsp::CATALOG {
            app.run(&mut song, &format!("insert.add {p} {}", spec.kind), 0);
            let slot = app
                .view
                .nodes
                .iter()
                .find(|x| x.id == n.id)
                .unwrap()
                .inserts
                .len();
            for q in spec.params {
                for v in ["-1e30", "1e30", "0"] {
                    app.run(&mut song, &format!("insert.set {p} {slot} {} {v}", q.id), 0);
                }
            }
            app.open_insert = Some((n.id.clone(), slot - 1));
            draw(&mut app, &mut song, &ctx);
            app.run(&mut song, &format!("insert.remove {p} {slot}"), 0);
        }
    }

    #[test]
    fn the_master_strip_and_inspector_show_master_inserts() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.run(&mut song, "strip.apply master master", 0);
        app.run(&mut song, "insert.add master multiband", 0);
        assert_eq!(app.view.master.inserts.len(), 2);
        assert!(app.view.master.inserts[0].bypass);
        app.edit.selected_track = Some(MASTER.into());
        app.open_insert = Some((MASTER.into(), 1));
        for tab in [View::Tracks, View::Mixer] {
            app.tab = tab;
            draw(&mut app, &mut song, &ctx);
        }
        assert_eq!(app.inspected().map(|n| n.id), Some(MASTER.to_string()));
        app.run(&mut song, "master.target -16", 0);
        assert_eq!(app.view.loudness_target, -16.0);
    }

    #[test]
    fn hostile_reductions_are_ignored_or_clamped() {
        let song = Session::demo().unwrap();
        let mut app = App::new(&song);
        app.set_reduction("a", 0, f32::NAN);
        app.set_reduction("a", usize::MAX, -3.0);
        app.set_reduction("a", 2, -1e9);
        app.set_reduction("a", 1, 7.0);
        assert_eq!(app.reduction("a", 2), Some(-144.0));
        assert_eq!(app.reduction("a", 1), Some(0.0));
        assert_eq!(app.reduction("a", 0), Some(0.0));
        assert!(app.reductions["a"].len() <= bl_model::MAX_INSERTS);
    }
}
