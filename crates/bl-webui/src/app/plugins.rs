//! The Plugins tab (plan §2j, M4-ux fix 12) and an instrument track's
//! instrument and MIDI FX in the inspector (fix 10). The tab lists
//! instruments (stock first, then installed ones), MIDI FX, the stock
//! effects and installed effects, searchable; clicking one puts it on the
//! selected track through the same command a person would type.
//!
//! Installed plugins come from the desktop app's scan, as untrusted text:
//! the list is capped, names cleaned, and only names that make a valid id
//! (`bl_dsp::hosted_kind`) are kept.

use super::automation::Automated;
use super::inserts::{knobs, SettingsPanel};
use super::modulators::ModPlace;
use super::{quote, section, App};
use crate::explain::{self, Explains};
use bl_web::{InsertView, NodeView};
use egui::RichText;

/// Most installed plugins listed.
pub const MAX_INSTALLED: usize = 2_000;

/// One plugin found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// Its id in songs: `ext:<format>:<name>`.
    pub kind: String,
    pub name: String,
    pub format: String,
    pub instrument: bool,
}

/// Plugins found on this computer, from the shell's scan.
pub fn installed_from(list: impl IntoIterator<Item = (String, String, bool)>) -> Vec<Installed> {
    let mut out: Vec<Installed> = list
        .into_iter()
        .take(MAX_INSTALLED * 2)
        .filter_map(|(name, format, instrument)| {
            let name: String = name.chars().filter(|c| !c.is_control()).collect();
            let kind = bl_dsp::hosted_kind(&format, &name)?;
            Some(Installed {
                kind,
                name: name.trim().to_owned(),
                format: format.trim().to_owned(),
                instrument,
            })
        })
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    out.dedup_by(|a, b| a.kind == b.kind);
    out.truncate(MAX_INSTALLED);
    out
}

/// What a click on a plugin does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Instrument,
    MidiFx,
    Effect,
}

impl App {
    /// The shell's scan: (name, format, is an instrument).
    pub fn set_installed_plugins(
        &mut self,
        list: impl IntoIterator<Item = (String, String, bool)>,
    ) {
        self.installed_plugins = installed_from(list);
        // One that wasn't here before may be now.
        self.edit.auto.asked.clear();
    }

    pub(super) fn plugins_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.add(egui::TextEdit::singleline(&mut self.plugin_search).hint_text("Search plugins"));
        let target = self.inspected();
        let instrument_track = target
            .as_ref()
            .is_some_and(|n| n.kind == "instrument_track");
        ui.label(
            RichText::new(match &target {
                Some(n) => format!("Click to add to \"{}\"", n.name),
                None => "Select a track to add plugins to it".into(),
            })
            .size(t.size(0))
            .color(t.muted),
        );
        let q = self.plugin_search.trim().to_lowercase();
        let hit = |name: &str, summary: &str| {
            q.is_empty() || name.to_lowercase().contains(&q) || summary.to_lowercase().contains(&q)
        };
        let installed = self.installed_plugins.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut row = |ui: &mut egui::Ui, kind: &str, name: &str, summary: &str, role: Role| {
                let fits = match role {
                    Role::Effect => target.is_some(),
                    Role::Instrument | Role::MidiFx => instrument_track,
                };
                let r = ui
                    .add_enabled(fits, egui::Button::new(name).frame(false))
                    .on_hover_text(summary)
                    .on_disabled_hover_text(match role {
                        Role::Effect => "Select a track first".to_owned(),
                        _ => format!("{summary} (instrument tracks only)"),
                    });
                if r.clicked() {
                    if let Some(n) = &target {
                        let path = if n.kind == "master" { "master".into() } else { quote(&n.path) };
                        out.push(match role {
                            Role::Instrument => format!("instrument.set {path} {}", quote(kind)),
                            Role::MidiFx => format!("midifx.add {path} {}", quote(kind)),
                            Role::Effect => format!("insert.add {path} {}", quote(kind)),
                        });
                    }
                }
            };
            egui::CollapsingHeader::new("Instruments").default_open(true).show(ui, |ui| {
                for s in bl_dsp::INSTRUMENTS.iter().filter(|s| hit(s.name, s.summary)) {
                    row(ui, s.kind, s.name, s.summary, Role::Instrument);
                }
                for p in installed.iter().filter(|p| p.instrument && hit(&p.name, &p.format)) {
                    row(ui, &p.kind, &p.name, &p.format, Role::Instrument);
                }
            });
            egui::CollapsingHeader::new("MIDI FX").default_open(true).show(ui, |ui| {
                for s in bl_dsp::MIDI_FX.iter().filter(|s| hit(s.name, s.summary)) {
                    row(ui, s.kind, s.name, s.summary, Role::MidiFx);
                }
            });
            egui::CollapsingHeader::new("Stock effects").default_open(true).show(ui, |ui| {
                for s in bl_dsp::CATALOG.iter().filter(|s| hit(s.name, s.summary) || hit(s.group, "")) {
                    row(ui, s.kind, s.name, s.summary, Role::Effect);
                }
            });
            // 186 of them: closed until you search.
            let aw: Vec<_> = bl_dsp::AIRWINDOWS
                .iter()
                .filter(|s| hit(s.name, s.summary) || hit(s.group, ""))
                .collect();
            let searching = aw.len() < bl_dsp::AIRWINDOWS.len();
            egui::CollapsingHeader::new(format!("Airwindows ({})", aw.len()))
                .id_salt("airwindows")
                .open(searching.then_some(!aw.is_empty()))
                .show(ui, |ui| {
                    for s in aw {
                        row(ui, s.kind, s.name, s.group.trim_start_matches("Airwindows · "), Role::Effect);
                    }
                });
            egui::CollapsingHeader::new("Installed").default_open(true).show(ui, |ui| {
                if installed.is_empty() {
                    ui.label(
                        RichText::new(
                            "Plugins on this computer show here once the desktop app has scanned them (File ▸ Plugins…).",
                        )
                        .size(t.size(0))
                        .color(t.muted),
                    );
                }
                for p in installed.iter().filter(|p| !p.instrument && hit(&p.name, &p.format)) {
                    row(ui, &p.kind, &p.name, &p.format, Role::Effect);
                }
            });
        });
    }

    /// An instrument track's MIDI FX and instrument, above its inserts, in
    /// the order its notes meet them.
    pub(super) fn instrument_sections(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        out: &mut Vec<String>,
    ) {
        if n.kind != "instrument_track" {
            return;
        }
        let t = self.theme.clone();
        let path = quote(&n.path);
        section(ui, &t, "MIDI FX").show(ui, |ui| {
            // Drag a row, or use its arrows, to reorder: notes go through
            // them top to bottom.
            let count = n.midi_fx.len();
            for (i, fx) in n.midi_fx.iter().enumerate() {
                let drag = ui.dnd_drag_source(
                    ui.scope_id().with(("midifx", &n.id, i)),
                    FxDrag {
                        node: n.id.clone(),
                        from: i,
                    },
                    |ui| {
                        slot_row(
                            ui,
                            &t,
                            fx,
                            &format!("midifx.bypass {path} {}", i + 1),
                            &format!("midifx.remove {path} {}", i + 1),
                            None,
                            [
                                (i > 0).then(|| format!("midifx.move {path} {} {}", i + 1, i)),
                                (i + 1 < count)
                                    .then(|| format!("midifx.move {path} {} {}", i + 1, i + 2)),
                            ],
                            out,
                        )
                    },
                );
                if fx.known && !fx.params.is_empty() {
                    let set =
                        |id: &str, v: String| format!("midifx.param {path} {} {id} {v}", i + 1);
                    settings_fold(ui, &t, ("midifx settings", &n.id, i), |ui| {
                        let all: Vec<_> = fx.params.iter().collect();
                        let panel = SettingsPanel {
                            lanes: Some(Automated::of(self, n, fx)),
                            ..SettingsPanel::plain((&fx.kind, &fx.name), &set)
                        };
                        knobs(ui, &t, &all, &panel, out);
                    });
                }
                let r = drag.response.on_hover_text("Drag to reorder");
                if r.dnd_hover_payload::<FxDrag>()
                    .is_some_and(|p| p.node == n.id && p.from != i)
                {
                    ui.painter().hline(
                        r.rect.x_range(),
                        r.rect.top(),
                        egui::Stroke::new(2.0, t.accent),
                    );
                }
                if let Some(p) = r.dnd_release_payload::<FxDrag>() {
                    if p.node == n.id && p.from != i {
                        out.push(format!("midifx.move {path} {} {}", p.from + 1, i + 1));
                    }
                }
            }
            if n.midi_fx.len() < bl_model::MAX_MIDI_FX {
                ui.menu_button(
                    RichText::new("+ MIDI FX").size(t.size(1)).color(t.muted),
                    |ui| {
                        for s in bl_dsp::MIDI_FX {
                            if ui.button(s.name).on_hover_text(s.summary).clicked() {
                                out.push(format!("midifx.add {path} {}", s.kind));
                                ui.close();
                            }
                        }
                    },
                );
            }
        });
        section(ui, &t, "INSTRUMENT").show(ui, |ui| match &n.instrument {
            Some(ins) => {
                slot_row(
                    ui,
                    &t,
                    ins,
                    &format!("instrument.bypass {path}"),
                    &format!("instrument.remove {path}"),
                    bl_dsp::hosted_id(&ins.kind)
                        .is_some()
                        .then(|| format!("instrument.open {path}"))
                        .as_deref(),
                    [None, None],
                    out,
                );
                if ins.known && !ins.params.is_empty() {
                    let set = |id: &str, v: String| format!("instrument.param {path} {id} {v}");
                    settings_fold(ui, &t, ("instrument settings", &n.id), |ui| {
                        let place = ModPlace::instrument(n);
                        self.plugin_settings(ui, &t, ins, &place, &set, out);
                    });
                }
            }
            None => {
                ui.label(
                    RichText::new("Empty: its notes play nothing")
                        .size(t.size(1))
                        .color(t.muted),
                );
                if ui.button("Stock synth").clicked() {
                    out.push(format!("instrument.set {path} synth"));
                }
            }
        });
        let midi = bl_model::Input::Midi.to_string();
        if n.input == midi {
            let on = self.midi.on_count();
            ui.label(
                RichText::new(match (self.midi.devices().len(), on) {
                    (0, _) => "MIDI in: no MIDI devices found".to_owned(),
                    (_, 0) => "MIDI in: every device is off (midi.inputs)".to_owned(),
                    (_, 1) => "MIDI in: 1 device, when this track is selected".to_owned(),
                    (_, k) => format!("MIDI in: {k} devices, when this track is selected"),
                })
                .size(t.size(0))
                .color(t.muted),
            );
        }
    }
}

impl App {
    /// `insert.open` / `instrument.open`: an installed plugin's own window
    /// (the shell opens it), or Backline's settings in the inspector.
    pub(super) fn open_plugin(&mut self, track: &str, slot: Option<u16>) -> Result<String, String> {
        let node = if track.eq_ignore_ascii_case("master") {
            self.master_node()
        } else {
            let found: Vec<&NodeView> = self
                .view
                .nodes
                .iter()
                .filter(|n| n.path == track || n.id == track)
                .chain(
                    self.view
                        .nodes
                        .iter()
                        .filter(|n| n.name.eq_ignore_ascii_case(track)),
                )
                .collect();
            match found.first() {
                Some(n) if found.iter().all(|m| m.id == n.id) || found[0].path == track => {
                    (*n).clone()
                }
                Some(_) => {
                    return Err(format!(
                        "more than one track is called \"{track}\": use its path"
                    ))
                }
                None => return Err(format!("there's no track called \"{track}\"")),
            }
        };
        let (ins, index) = match slot {
            None => match &node.instrument {
                Some(i) => (i.clone(), -1),
                None => return Err(format!("{} has no instrument", node.name)),
            },
            Some(s) => match node.inserts.get(usize::from(s).saturating_sub(1)) {
                Some(i) => (i.clone(), i32::from(s) - 1),
                None => return Err(format!("{} has no insert in slot {s}", node.name)),
            },
        };
        self.edit.selected_track = Some(node.id.clone());
        self.left = super::Left::Inspector;
        if bl_dsp::hosted_id(&ins.kind).is_some() {
            if self.plugin_windows.len() < 64 {
                // The shell calls the master "master".
                let id = if node.id == super::MASTER {
                    "master".to_owned()
                } else {
                    node.id.clone()
                };
                self.plugin_windows.push((id, index));
            }
            return Ok(format!("Opening {}'s window", ins.name));
        }
        if index >= 0 {
            self.open_insert = Some((node.id.clone(), index as usize));
        }
        Ok(format!("{}'s settings are in the inspector", ins.name))
    }

    pub fn take_plugin_windows(&mut self) -> Vec<(String, i32)> {
        std::mem::take(&mut self.plugin_windows)
    }

    /// `track.freeze`: queue a freeze for the shell, or unfreeze.
    pub(super) fn freeze(&mut self, track: &str, on: Option<bool>) -> Result<FreezeStep, String> {
        let n = self
            .view
            .nodes
            .iter()
            .find(|n| n.path == track || n.id == track || n.name == track)
            .ok_or_else(|| format!("there's no track \"{track}\""))?;
        if !(n.kind == "audio_track" || n.kind == "instrument_track") {
            return Err("only tracks freeze for now: freeze the tracks inside the stack".into());
        }
        let on = on.unwrap_or(n.frozen != 1);
        if !on {
            return if n.frozen == 0 {
                Err(format!("\"{}\" isn't frozen", n.path))
            } else {
                Ok(FreezeStep::Run(format!(
                    "track.unfreeze {}",
                    quote(&n.path)
                )))
            };
        }
        if n.frozen == 1 {
            return Ok(FreezeStep::Said(format!(
                "\"{}\" is frozen already",
                n.path
            )));
        }
        if self.freeze_requests.len() >= 64 {
            return Err("too many freezes waiting".into());
        }
        if !self.freeze_requests.contains(&n.id) {
            self.freeze_requests.push(n.id.clone());
        }
        Ok(FreezeStep::Said(format!("freezing \"{}\"…", n.path)))
    }

    pub fn take_freeze_requests(&mut self) -> Vec<String> {
        std::mem::take(&mut self.freeze_requests)
    }

    /// Low latency mode as the engine should run it now: switched on, or
    /// on by itself while a track is armed.
    pub fn low_latency_now(&self) -> bool {
        self.low_latency || (self.low_latency_auto && self.view.nodes.iter().any(|n| n.armed))
    }

    /// The engine's report for it; hostile values are clamped, lists capped.
    pub fn set_low_latency_report(&mut self, before_ms: f32, after_ms: f32, changed: Vec<String>) {
        let ms = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 10_000.0)
            } else {
                0.0
            }
        };
        let changed = changed
            .into_iter()
            .take(256)
            .map(|c| c.chars().take(120).collect())
            .collect();
        self.low_latency_report = (ms(before_ms), ms(after_ms), changed);
    }

    /// The header badge: the mode's state, the latency before and after,
    /// and (on hover) what it changed. A click switches it.
    pub(super) fn low_latency_badge(
        &mut self,
        ui: &mut egui::Ui,
        t: &crate::theme::Theme,
        out: &mut Vec<String>,
    ) {
        let on = self.low_latency_now();
        let (before, after, changed) = &self.low_latency_report;
        let label = if on {
            format!("LOW LATENCY {before:.1} → {after:.1} ms")
        } else {
            "Low latency".to_owned()
        };
        let hover = if !on {
            "Low latency mode (Alt+L): bypass plugins that add delay while you play or record"
                .to_owned()
        } else if changed.is_empty() {
            "Low latency mode is on; nothing needed changing. Alt+L turns it off".to_owned()
        } else {
            format!(
                "Bypassed while it's on:\n{}\nAlt+L turns it off",
                changed.join("\n")
            )
        };
        let text = RichText::new(label).size(t.size(0));
        let text = if on {
            text.color(t.accent_bright)
        } else {
            text
        };
        if ui
            .selectable_label(on, text)
            .on_hover_text(hover)
            .explains("song.lowlatency")
            .clicked()
        {
            out.push(if on {
                "lowlatency off".into()
            } else {
                "lowlatency on".into()
            });
        }
    }
}

impl App {
    /// The engine's measured load while playing (None when stopped).
    pub fn set_live_load(&mut self, load: Option<f32>) {
        self.live_load = load.filter(|l| l.is_finite()).map(|l| l.clamp(0.0, 1.0));
    }

    /// What this song asks of the machine, in budget units.
    pub fn song_cost(&self) -> f32 {
        crate::budget::song_cost(&self.view, self.view.master.inserts.len())
    }

    /// The machine notice (§2q) and the one-time big-song notice: calm
    /// words in the transport bar with what to do, never a refusal.
    pub(super) fn budget_notice(
        &mut self,
        ui: &mut egui::Ui,
        t: &crate::theme::Theme,
        out: &mut Vec<String>,
    ) {
        let near = crate::budget::advice(self.song_cost(), self.budget, self.live_load)
            == crate::budget::Advice::Near;
        let big = !self.big_song_seen && self.view.nodes.len() > 200;
        if !(near && !self.budget_dismissed) && !big {
            return;
        }
        let selected = self
            .edit
            .selected_track
            .as_ref()
            .and_then(|id| self.view.nodes.iter().find(|n| &n.id == id))
            .filter(|n| n.kind != "stack")
            .map(|n| crate::app::quote(&n.path));
        let (label, words) = if near && !self.budget_dismissed {
            (
                "Near this computer's limit",
                "This song is near what this computer can play live: freeze a track, bounce, or raise the buffer.",
            )
        } else {
            (
                "Over 200 tracks",
                "A big song: stacks, folding and bouncing keep it easy to find your way and light to play.",
            )
        };
        ui.menu_button(RichText::new(label).size(t.size(0)).color(t.accent), |ui| {
            ui.label(words);
            if let Some(p) = &selected {
                if ui.button("Freeze the selected track").clicked() {
                    out.push(format!("track.freeze {p} on"));
                    ui.close();
                }
            }
            if ui.button("OK").clicked() {
                if near {
                    self.budget_dismissed = true;
                } else {
                    self.big_song_seen = true;
                }
                ui.close();
            }
        })
        .response
        .on_hover_text(words)
        .explains(if near { "song.budget" } else { "mixer.freeze" });
    }
}

/// A plugin's settings under its row, folded until you open them.
fn settings_fold(
    ui: &mut egui::Ui,
    t: &crate::theme::Theme,
    salt: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut egui::Ui),
) {
    egui::CollapsingHeader::new(RichText::new("Settings").size(t.size(0)).color(t.muted))
        .id_salt(salt)
        .show(ui, add);
}

/// A MIDI FX row being dragged to a new place.
#[derive(Clone)]
struct FxDrag {
    node: String,
    from: usize,
}

/// One slot: its name, bypass, remove.
#[allow(clippy::too_many_arguments)]
fn slot_row(
    ui: &mut egui::Ui,
    t: &crate::theme::Theme,
    s: &InsertView,
    bypass: &str,
    remove: &str,
    open: Option<&str>,
    moves: [Option<String>; 2],
    out: &mut Vec<String>,
) {
    ui.horizontal(|ui| {
        let colour = if s.bypass { t.muted } else { t.text };
        ui.label(RichText::new(&s.name).color(colour))
            .on_hover_text(if s.known {
                "Its settings are below".to_owned()
            } else {
                format!("{}: its settings live in the plugin", s.kind)
            })
            .explains_with(|| explain::insert_topic(s));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("×").on_hover_text("Remove").clicked() {
                out.push(remove.to_owned());
            }
            let [up, down] = moves;
            for (cmd, label, tip) in [(down, "↓", "Move down"), (up, "↑", "Move up")] {
                if let Some(cmd) = cmd {
                    if ui.small_button(label).on_hover_text(tip).clicked() {
                        out.push(cmd);
                    }
                }
            }
            if ui
                .selectable_label(s.bypass, "Byp")
                .on_hover_text("Bypass")
                .explains("mixer.bypass")
                .clicked()
            {
                out.push(bypass.to_owned());
            }
            if let Some(open) = open {
                if ui
                    .small_button("Open")
                    .on_hover_text("Open its window")
                    .clicked()
                {
                    out.push(open.to_owned());
                }
            }
        });
    });
}

/// What `track.freeze` does next.
pub(super) enum FreezeStep {
    /// Run this command (unfreezing is an ordinary edit).
    Run(String),
    /// Say this (a freeze is queued for the shell, or nothing to do).
    Said(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_plugins_from_a_hostile_scan_are_cleaned_capped_and_sorted() {
        let list = installed_from(vec![
            ("Zeta".into(), "VST3".into(), false),
            ("alpha\u{1}".into(), "CLAP".into(), true),
            ("Zeta".into(), "VST3".into(), false),
            ("bad".into(), "V S T".into(), false),
            (" ".into(), "VST3".into(), false),
        ]);
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Zeta"]);
        assert_eq!(list[0].kind, "ext:CLAP:alpha");
        let many = installed_from((0..10_000).map(|i| (format!("P{i}"), "VST3".into(), false)));
        assert_eq!(many.len(), MAX_INSTALLED);
    }

    #[test]
    fn an_instrument_track_shows_its_instrument_midi_fx_and_the_plugins_tab_draws() {
        use bl_web::Session;
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.run(&mut song, "track.add instrument Keys", 0);
        for line in [
            "instrument.set Keys synth",
            "midifx.add Keys chord",
            "midifx.add Keys \"arp\"",
            "midifx.bypass Keys 2",
        ] {
            app.run(&mut song, line, 0);
            assert!(!app.answer.as_ref().unwrap().1, "{line}: {:?}", app.answer);
        }
        let n = app
            .view
            .nodes
            .iter()
            .find(|n| n.name == "Keys")
            .unwrap()
            .clone();
        assert_eq!(n.instrument.as_ref().unwrap().name, "Synth");
        assert_eq!(n.midi_fx.len(), 2);
        assert!(n.midi_fx[1].bypass);
        app.edit.selected_track = Some(n.id.clone());
        app.set_installed_plugins(vec![("Big \"Pad\"".into(), "VST3".into(), true)]);
        for left in [super::super::Left::Inspector, super::super::Left::Plugins] {
            app.left = left;
            app.plugin_search = "pad".into();
            let mut out = ctx.run_ui(Default::default(), |ui| app.ui(ui, 0, &mut song));
            out.textures_delta.clear();
        }
        // An installed synth, by its id, quoted as the tab would.
        app.run(&mut song, "instrument.set Keys \"ext:VST3:Big Pad\"", 0);
        let n = app.view.nodes.iter().find(|n| n.name == "Keys").unwrap();
        assert_eq!(n.instrument.as_ref().unwrap().name, "Big Pad");
    }

    #[test]
    fn opening_a_plugin_asks_the_shell_for_installed_ones_only() {
        use bl_web::Session;
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        for line in [
            "track.add instrument Keys",
            "instrument.set Keys \"ext:VST3:Big Pad\"",
            "insert.add Keys eq",
            "insert.add Keys \"ext:AU:Room\"",
            "insert.add master \"ext:VST3:Glue\"",
        ] {
            app.run(&mut song, line, 0);
            assert!(!app.answer.as_ref().unwrap().1, "{line}: {:?}", app.answer);
        }
        let keys = app
            .view
            .nodes
            .iter()
            .find(|n| n.name == "Keys")
            .unwrap()
            .id
            .clone();
        for line in [
            "instrument.open Keys",
            "insert.open keys 2",
            "insert.open master 1",
        ] {
            app.run(&mut song, line, 0);
            assert!(!app.answer.as_ref().unwrap().1, "{line}: {:?}", app.answer);
        }
        assert_eq!(
            app.take_plugin_windows(),
            [(keys.clone(), -1), (keys.clone(), 1), ("master".into(), 0)]
        );
        // Backline's own EQ opens in the inspector instead.
        app.run(&mut song, "insert.open Keys 1", 0);
        assert!(app.take_plugin_windows().is_empty());
        assert_eq!(app.open_insert, Some((keys, 0)));
        for bad in [
            "insert.open Keys 9",
            "insert.open Nobody 1",
            "instrument.open master",
            "instrument.open \"Lead Vox\"",
        ] {
            app.run(&mut song, bad, 0);
            assert!(app.answer.as_ref().unwrap().1, "{bad}: {:?}", app.answer);
        }
        // A flood of requests is capped.
        for _ in 0..500 {
            app.run(&mut song, "instrument.open Keys", 0);
        }
        assert_eq!(app.take_plugin_windows().len(), 64);
    }
}
