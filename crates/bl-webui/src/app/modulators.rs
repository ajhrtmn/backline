//! Modulators in the inspector (plan §2d): under a plugin's settings, each
//! modulator with its own settings and what it moves. Drag a modulator's
//! name onto a knob, or pick the setting from its menu; the knob then wears
//! a violet ring for how far it's moved and a dot for where it is now.
//! Every change is a command (`mod.*`).

use super::inserts::{knobs, SettingsPanel};
use super::{quote, App, MASTER};
use crate::explain::Explains;
use crate::knob::{law_knob, Look, ModRing, Travel};
use crate::theme::Theme;
use bl_web::{InsertView, ModulatorView, NodeView, ParamView};
use egui::{vec2, CornerRadius, RichText, Stroke};
use std::collections::HashMap;

/// How far a modulator dropped on a knob moves it, percent.
const FIRST_DEPTH: i32 = 25;

/// Where a plugin's modulators live, as commands name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModPlace {
    pub node: String,
    /// The insert (0-based), or -1 for the instrument.
    pub slot: i32,
    /// `"Lead Vox" 2` or `Keys instrument`.
    pub at: String,
}

impl ModPlace {
    pub fn insert(n: &NodeView, slot: usize) -> Self {
        ModPlace {
            node: n.id.clone(),
            slot: slot as i32,
            at: format!("{} {}", quote(&n.called), slot + 1),
        }
    }

    pub fn instrument(n: &NodeView) -> Self {
        ModPlace {
            node: n.id.clone(),
            slot: -1,
            at: format!("{} instrument", quote(&n.called)),
        }
    }
}

/// A modulator being dragged onto a knob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModDrag {
    pub place: ModPlace,
    /// Which one, 0-based.
    pub index: usize,
}

/// Where plugins' settings stand as their modulators move them, from the
/// engine: by node id, then slot, one position per setting (-1 not moved).
#[derive(Default)]
pub(super) struct Positions(HashMap<String, Vec<(i32, Vec<f32>)>>);

/// Slots remembered per strip: every insert and the instrument.
const MAX_SLOTS: usize = bl_model::MAX_INSERTS + 1;

impl Positions {
    fn set(&mut self, node: &str, slot: i32, positions: &[f32]) {
        if !(-1..bl_model::MAX_INSERTS as i32).contains(&slot)
            || (self.0.len() >= 8192 && !self.0.contains_key(node))
        {
            return;
        }
        let clean = positions
            .iter()
            .take(bl_model::MAX_MOD_TARGETS * 32)
            .map(|p| {
                if p.is_finite() {
                    p.clamp(-1.0, 1.0)
                } else {
                    -1.0
                }
            });
        let slots = self.0.entry(node.to_owned()).or_default();
        if let Some((_, v)) = slots.iter_mut().find(|(s, _)| *s == slot) {
            v.clear();
            v.extend(clean);
        } else if slots.len() < MAX_SLOTS {
            slots.push((slot, clean.collect()));
        }
    }

    fn get(&self, node: &str, slot: i32, setting: usize) -> Option<f32> {
        let (_, v) = self.0.get(node)?.iter().find(|(s, _)| *s == slot)?;
        v.get(setting).copied().filter(|p| *p >= 0.0)
    }
}

/// How far a plugin's modulators can move a setting, and where it is now.
pub(super) fn ring(plugin: &InsertView, p: &ParamView, now: Option<f32>) -> Option<ModRing> {
    let (mut down, mut up) = (0.0f64, 0.0f64);
    let mut moved = false;
    for m in plugin.modulators.iter().filter(|m| m.on && m.known) {
        for t in m.targets.iter().filter(|t| t.id == p.id) {
            moved = true;
            if m.both_ways() {
                down -= t.depth.abs();
                up += t.depth.abs();
            } else {
                down += t.depth.min(0.0);
                up += t.depth.max(0.0);
            }
        }
    }
    moved.then_some(ModRing {
        down: down as f32,
        up: up as f32,
        now,
    })
}

/// Whether a modulator uses this one of its own settings as it's set now:
/// a rate only when it isn't in time with the song, and so on.
fn in_use(m: &ModulatorView, id: &str) -> bool {
    let v = |id: &str| {
        m.params
            .iter()
            .find(|p| p.id == id)
            .map_or(0.0, |p| p.value)
    };
    match (m.kind.as_str(), id) {
        ("lfo", "rate") => v("sync") < 0.5,
        ("lfo", "length") => v("sync") >= 0.5,
        ("envelope", "threshold") => v("trigger") == 0.0,
        ("envelope", "length") => v("trigger") == 1.0,
        _ => true,
    }
}

impl App {
    /// The engine's latest: where a plugin's settings stand as its
    /// modulators move them. `slot` is the insert (0-based) or -1 for the
    /// instrument.
    pub fn set_modulation(&mut self, node_id: &str, slot: i32, positions: &[f32]) {
        let node_id = if node_id == "master" { MASTER } else { node_id };
        self.modulation.set(node_id, slot, positions);
    }

    /// Where setting number `setting` of a plugin stands now, if moved.
    pub(super) fn modulated(&self, place: &ModPlace, setting: usize) -> Option<f32> {
        self.modulation.get(&place.node, place.slot, setting)
    }

    /// A plugin's modulators: one block each, and a menu to add one.
    pub(super) fn modulators(
        &self,
        ui: &mut egui::Ui,
        t: &Theme,
        place: &ModPlace,
        plugin: &InsertView,
        out: &mut Vec<String>,
    ) {
        if !plugin.can_modulate {
            return;
        }
        for (i, m) in plugin.modulators.iter().enumerate() {
            ui.push_id(("mod", i), |ui| {
                modulator(ui, t, place, plugin, i, m, out);
            });
        }
        if plugin.modulators.len() < bl_model::MAX_MODULATORS {
            ui.menu_button(
                RichText::new("+ Modulator").size(t.size(0)).color(t.muted),
                |ui| {
                    for s in bl_dsp::MODULATORS {
                        if ui.button(s.name).on_hover_text(s.summary).clicked() {
                            out.push(format!("mod.add {} {}", place.at, s.kind));
                            ui.close();
                        }
                    }
                },
            )
            .response
            .explains("mixer.modulators");
        }
    }
}

/// One modulator: its name (the handle you drag), on, remove, its settings,
/// and what it moves.
fn modulator(
    ui: &mut egui::Ui,
    t: &Theme,
    place: &ModPlace,
    plugin: &InsertView,
    i: usize,
    m: &ModulatorView,
    out: &mut Vec<String>,
) {
    let me = format!("{} {}", place.at, i + 1);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, if m.on { t.modulation } else { t.line }))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(vec2(5.0, 3.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let drag = ModDrag {
                    place: place.clone(),
                    index: i,
                };
                let name = RichText::new(format!("∷ {} {}", m.name, i + 1))
                    .size(t.size(0))
                    .color(if m.on { t.modulation } else { t.muted });
                ui.dnd_drag_source(ui.scope_id().with("handle"), drag, |ui| {
                    ui.label(name);
                })
                .response
                .on_hover_text("Drag onto a knob to move it")
                .explains_with(|| match m.known {
                    true => m.kind.clone(),
                    false => "mixer.modulators".to_owned(),
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text("Remove").clicked() {
                        out.push(format!("mod.remove {me}"));
                    }
                    let (word, tip) = if m.on {
                        ("On", "Moving: click to switch off")
                    } else {
                        ("Off", "Switched off: click to bring back")
                    };
                    if ui
                        .selectable_label(m.on, RichText::new(word).size(t.size(0)))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        out.push(format!("mod.on {me} {}", if m.on { "off" } else { "on" }));
                    }
                });
            });
            if !m.known {
                ui.label(
                    RichText::new("From a newer Backline: kept, but it moves nothing here.")
                        .size(t.size(0))
                        .color(t.muted),
                );
                return;
            }
            let set = |id: &str, v: String| format!("mod.set {me} {id} {v}");
            let own: Vec<&ParamView> = m.params.iter().filter(|p| in_use(m, p.id)).collect();
            knobs(
                ui,
                t,
                &own,
                &SettingsPanel::plain((&m.kind, &m.name), &set),
                out,
            );
            targets(ui, t, &me, plugin, m, out);
        });
}

/// What a modulator moves: a depth knob for each, and a menu for more.
fn targets(
    ui: &mut egui::Ui,
    t: &Theme,
    me: &str,
    plugin: &InsertView,
    m: &ModulatorView,
    out: &mut Vec<String>,
) {
    if m.targets.is_empty() {
        ui.label(
            RichText::new("Moves nothing yet: drag its name onto a knob above.")
                .size(t.size(0))
                .color(t.muted),
        );
    }
    let percent = Travel {
        to_pos: &|v| (v + 100.0) / 200.0,
        from_pos: &|p| (p * 200.0 - 100.0).round(),
        text: &|v| format!("{v:+.0}%"),
    };
    for target in &m.targets {
        ui.horizontal(|ui| {
            let id = ui.scope_id().with(("depth", me, &target.id));
            let name = format!("How far it moves {}", target.name);
            let k = law_knob(
                ui,
                t,
                id,
                target.depth * 100.0,
                0.0,
                &name,
                Look::Bipolar,
                &percent,
                28.0,
            );
            if let Some(v) = k.value {
                out.push(format!("mod.target {me} {} {v:.0}", target.id));
            }
            ui.label(RichText::new(&target.name).size(t.size(0)));
            if ui
                .small_button("×")
                .on_hover_text("Leave this setting alone")
                .clicked()
            {
                out.push(format!("mod.target {me} {} off", target.id));
            }
        });
    }
    let free: Vec<&ParamView> = plugin
        .params
        .iter()
        .filter(|p| p.is_knob() && !m.targets.iter().any(|x| x.id == p.id))
        .collect();
    if m.targets.len() < bl_model::MAX_MOD_TARGETS && !free.is_empty() {
        ui.menu_button(
            RichText::new("+ Setting").size(t.size(0)).color(t.muted),
            |ui| {
                for p in free {
                    if ui.button(p.name).clicked() {
                        out.push(format!("mod.target {me} {} {FIRST_DEPTH}", p.id));
                        ui.close();
                    }
                }
            },
        );
    }
}

/// A modulator dropped on a knob: the command that has it move that setting
/// (none if it already does, or it belongs to another plugin).
pub(super) fn dropped(
    drag: &ModDrag,
    place: &ModPlace,
    plugin: &InsertView,
    p: &ParamView,
) -> Option<String> {
    let m = plugin.modulators.get(drag.index)?;
    let moves_it = m.targets.iter().any(|x| x.id == p.id);
    (drag.place == *place && p.is_knob() && !moves_it).then(|| {
        format!(
            "mod.target {} {} {} {FIRST_DEPTH}",
            place.at,
            drag.index + 1,
            p.id
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::View;
    use bl_web::Session;

    fn draw(app: &mut App, song: &mut Session, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 1600.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
        out.textures_delta.clear();
    }

    fn run(app: &mut App, song: &mut Session, line: &str) {
        app.run(song, line, 0);
        assert!(!app.answer.as_ref().unwrap().1, "{line}: {:?}", app.answer);
    }

    /// Keys with a synth and a utility, both modulated, selected and open.
    fn song() -> (Session, App, NodeView) {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        for line in [
            "track.add instrument Keys",
            "insert.add Keys utility",
            "mod.add Keys 1 lfo gain",
            "mod.add Keys 1 follower width -50",
            "mod.add Keys instrument envelope cutoff 60",
        ] {
            run(&mut app, &mut song, line);
        }
        let n = keys(&app);
        app.edit.selected_track = Some(n.id.clone());
        app.open_insert = Some((n.id.clone(), 0));
        (song, app, n)
    }

    fn keys(app: &App) -> NodeView {
        let mut nodes = app.view.nodes.iter();
        nodes.find(|n| n.name == "Keys").unwrap().clone()
    }

    #[test]
    fn the_buttons_of_a_modulator_stay_inside_the_inspector() {
        let (mut song, mut app, n) = song();
        // The widest header there is: a compressor keyed by a long name.
        let long = "A very long name for a track that keys a compressor";
        for line in [
            format!("track.add audio \"{long}\""),
            "insert.add Keys compressor".into(),
            format!("insert.sidechain Keys 2 \"{long}\""),
            "mod.add Keys 2 follower threshold -40".into(),
        ] {
            run(&mut app, &mut song, &line);
        }
        // The track just added is the selected one.
        app.edit.selected_track = Some(n.id.clone());
        app.open_insert = Some((n.id.clone(), 1));
        let ctx = egui::Context::default();
        let mut seen = 0;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 2400.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
            out.textures_delta.clear();
            seen = 0;
            for s in &out.shapes {
                if let egui::Shape::Text(text) = &s.shape {
                    if text.galley.text() == "×" && s.clip_rect.left() < 100.0 {
                        seen += 1;
                        let r = text.visual_bounding_rect();
                        assert!(
                            r.right() <= s.clip_rect.right(),
                            "a × at {r:?} is cut off by {:?}",
                            s.clip_rect
                        );
                    }
                }
            }
        }
        assert!(seen >= 2, "the modulator and its setting: saw {seen}");
    }

    #[test]
    fn modulators_draw_with_live_hostile_and_missing_positions() {
        let (mut song, mut app, n) = song();
        let ctx = egui::Context::default();
        for positions in [
            vec![],
            vec![0.3, -1.0, 0.5, 0.9],
            vec![f32::NAN, f32::INFINITY, -1e30, 1e30],
            vec![0.5; 100_000],
        ] {
            app.set_modulation(&n.id, 0, &positions);
            app.set_modulation(&n.id, -1, &positions);
            app.set_modulation("master", 0, &positions);
            app.set_modulation(&n.id, 999, &positions);
            app.set_modulation(&n.id, i32::MIN, &positions);
            for tab in [View::Tracks, View::Mixer] {
                app.tab = tab;
                draw(&mut app, &mut song, &ctx, vec![]);
            }
        }
        assert!(app.modulation.0[&n.id].len() <= MAX_SLOTS);
        let place = ModPlace::insert(&n, 0);
        assert_eq!(app.modulated(&place, 0), Some(0.5));
        app.set_modulation(&n.id, 0, &[f32::NAN, 0.25]);
        assert_eq!(app.modulated(&place, 0), None);
        assert_eq!(app.modulated(&place, 1), Some(0.25));
        assert_eq!(app.modulated(&place, 9), None);
    }

    #[test]
    fn rings_reach_as_far_as_the_modulators_do() {
        let (mut song, mut app, _) = song();
        let ring_of = |app: &App, id: &str| {
            let u = keys(app).inserts[0].clone();
            let p = u.params.iter().find(|p| p.id == id).unwrap().clone();
            ring(&u, &p, None).map(|r| (r.down, r.up))
        };
        assert_eq!(ring_of(&app, "gain"), Some((-0.25, 0.25)));
        assert_eq!(ring_of(&app, "width"), Some((-0.5, 0.0)));
        run(&mut app, &mut song, "mod.set Keys 1 1 way \"one way\"");
        assert_eq!(ring_of(&app, "gain"), Some((0.0, 0.25)));
        run(&mut app, &mut song, "mod.on Keys 1 1 off");
        assert_eq!(ring_of(&app, "gain"), None);
        assert_eq!(ring_of(&app, "swap"), None);
    }

    #[test]
    fn only_the_settings_in_use_show() {
        let (mut song, mut app, _) = song();
        let lfo = keys(&app).inserts[0].modulators[0].clone();
        assert!(in_use(&lfo, "length") && !in_use(&lfo, "rate") && in_use(&lfo, "shape"));
        run(&mut app, &mut song, "mod.set Keys 1 1 sync off");
        let lfo = keys(&app).inserts[0].modulators[0].clone();
        assert!(!in_use(&lfo, "length") && in_use(&lfo, "rate"));
    }

    #[test]
    fn a_modulator_dropped_on_a_knob_moves_it_once_and_only_on_its_plugin() {
        let (mut song, mut app, n) = song();
        let u = n.inserts[0].clone();
        let place = ModPlace::insert(&n, 0);
        let param = |id: &str| u.params.iter().find(|p| p.id == id).unwrap();
        let drag = |place: &ModPlace, index| ModDrag {
            place: place.clone(),
            index,
        };
        let line = dropped(&drag(&place, 0), &place, &u, param("width")).unwrap();
        assert_eq!(line, "mod.target Keys 1 1 width 25");
        run(&mut app, &mut song, &line);
        assert_eq!(keys(&app).inserts[0].modulators[0].targets.len(), 2);
        assert_eq!(dropped(&drag(&place, 0), &place, &u, param("gain")), None);
        assert_eq!(dropped(&drag(&place, 0), &place, &u, param("swap")), None);
        assert_eq!(dropped(&drag(&place, 7), &place, &u, param("width")), None);
        let other = ModPlace::instrument(&n);
        assert_eq!(dropped(&drag(&other, 0), &place, &u, param("width")), None);
    }

    #[test]
    fn a_modulator_from_a_newer_backline_is_shown_and_can_be_removed() {
        let mut p = bl_model::Project::new(Some(1)).unwrap();
        let t = p
            .add_node(None, bl_model::NodeKind::AudioTrack, "Vox")
            .unwrap();
        p.add_insert(t, None, "utility", &[]).unwrap();
        let mut m = bl_model::Modulator::new("orbit", vec![("spin".into(), 1.0)]);
        m.targets.push(("gain".into(), 0.5));
        p.add_modulator(t, bl_model::Slot::Insert(0), &m).unwrap();
        let v = InsertView::of(&p.plugin_in(t, bl_model::Slot::Insert(0)).unwrap());
        assert!(!v.modulators[0].known && v.modulators[0].name == "orbit");
        assert!(ring(&v, &v.params[0], None).is_none());
    }
}
