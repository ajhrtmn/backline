//! Automation in the rest of the window: a fader, a knob or a mute shows
//! where its lane has it, and its menu gives it one (ADR-0014). The lanes
//! themselves are in `auto_lanes.rs`.

use super::{quote, App, MASTER};
use crate::auto_lanes;
use crate::explain::Explains;
use bl_model::LaneTarget;
use bl_web::{InsertView, NodeView, ParamView, SongView};
use std::sync::Arc;

impl App {
    /// The song as it is now. What was worked out for lanes that are still
    /// the same is kept.
    pub(super) fn see(&mut self, song: &dyn bl_web::Song) {
        let mut view = song.view();
        view.keep(&self.view);
        self.view = Arc::new(view);
    }

    /// Where the song is: the playhead, or the cursor with no engine.
    fn place_now(&self) -> f64 {
        let at = self.transport.state().map(|s| s.position);
        at.unwrap_or(self.edit.cursor) as f64
    }

    /// Where a hand left a setting, or its lane has it now; `None` when it
    /// stands where the song says.
    pub(super) fn moved_to(&self, n: &NodeView, t: &LaneTarget) -> Option<f64> {
        if let Some(v) = self.stands(n, t) {
            return Some(v);
        }
        let lane = n.lane(t).filter(|l| l.plays())?;
        Some(lane.now(&self.view.tempo, self.place_now()))
    }

    /// The part of a control's menu about its lane.
    pub(super) fn automate_menu(
        ui: &mut egui::Ui,
        n: &NodeView,
        target: &LaneTarget,
        out: &mut Vec<String>,
    ) {
        let lane = n.lane(target);
        let word = if lane.is_some() {
            "Show its automation"
        } else {
            "Automate"
        };
        if ui.button(word).explains("automation.lanes").clicked() {
            out.extend(auto_lanes::automate(n, target));
            ui.close();
        }
        let Some(lane) = lane else { return };
        let on = format!("{} {}", quote(auto_lanes::whose(n)), lane.id);
        let word = if lane.off {
            "Turn its lane on"
        } else {
            "Turn its lane off"
        };
        if ui.button(word).explains("automation.on").clicked() {
            out.push(format!("auto.on {on}"));
            ui.close();
        }
    }

    /// Note what a command moved, for the lane shown for it.
    pub(super) fn note_moved(&mut self, line: &str) {
        let Some((who, word)) = bl_commands::moved_by(line) else {
            return;
        };
        let n = if who.eq_ignore_ascii_case("master") {
            Some(&self.view.master)
        } else {
            self.track_called(&who).ok()
        };
        if let Some((n, target)) = n.and_then(|n| Some((n, n.setting(&word)?))) {
            self.edit.auto.touched = Some((n.id.clone(), target));
        }
    }

    /// `auto.lanes`: open or fold a strip's automation.
    pub(super) fn auto_lanes(&mut self, track: &str, on: Option<bool>) -> (String, bool) {
        let n = if track.trim().eq_ignore_ascii_case("master") {
            &self.view.master
        } else {
            match self.track_called(track) {
                Ok(n) => n,
                Err(e) => return (e, true),
            }
        };
        let (id, name) = (n.id.clone(), n.name.clone());
        if !n.takes_lanes() {
            return (
                format!("{name} has nothing to automate: its tracks do"),
                true,
            );
        }
        let open = &mut self.edit.auto.open;
        if on.unwrap_or(!open.contains(&id)) {
            open.insert(id);
            (format!("{name}'s automation is open"), false)
        } else {
            open.remove(&id);
            (format!("{name}'s automation is folded"), false)
        }
    }

    /// The strips with open lanes, as kept between sessions.
    pub(super) fn open_autos(&self) -> String {
        let name = |id: &String| {
            if id == MASTER {
                "master".into()
            } else {
                id.clone()
            }
        };
        let mut f: Vec<String> = self.edit.auto.open.iter().map(name).collect();
        f.sort();
        f.join(",")
    }
}

/// Settings of one plugin remembered.
const MAX_SETTINGS: usize = 4096;
/// Plugins whose settings are remembered.
const MAX_NAMED: usize = 1024;

/// The lane for a plugin's setting, if its id is one a song can keep whole.
fn lane_for(uid: &str, setting: &str) -> Option<LaneTarget> {
    let target = LaneTarget::plugin(uid, setting);
    let whole = matches!(&target, LaneTarget::Plugin { param, .. } if **param == *setting);
    (whole && !setting.is_empty()).then_some(target)
}

impl App {
    /// The plugin in a slot (-1 the instrument), as the shell says it.
    fn plugin_in(&self, node: &str, slot: i32) -> Option<(&NodeView, &InsertView)> {
        let id = if node == "master" { MASTER } else { node };
        let n = self.view.strips().find(|n| n.id == id)?;
        let i = match usize::try_from(slot) {
            Ok(k) => n.inserts.get(k),
            Err(_) => n.instrument.as_ref(),
        };
        Some((
            n,
            i.filter(|i| !i.uid.is_empty() && bl_dsp::hosted_id(&i.kind).is_some())?,
        ))
    }

    /// Installed plugins whose settings' names the lanes need: (node, slot).
    pub fn take_setting_asks(&mut self) -> Vec<(String, i32)> {
        if self.edit.auto.wanted.is_empty() {
            return Vec::new();
        }
        let wanted = std::mem::take(&mut self.edit.auto.wanted);
        let place = |uid: &String| {
            self.view.strips().find_map(|n| {
                let nth = n.inserts.iter().position(|i| i.uid == *uid);
                let own = n.instrument.as_ref().filter(|i| i.uid == *uid);
                let slot = nth.map(|k| k as i32).or(own.map(|_| -1))?;
                let node = auto_lanes::whose(n).to_owned();
                Some((node, slot))
            })
        };
        wanted.iter().filter_map(place).collect()
    }

    /// What an installed plugin calls its settings: (id, name).
    pub fn set_plugin_settings(
        &mut self,
        node: &str,
        slot: i32,
        list: impl IntoIterator<Item = (String, String)>,
    ) {
        let Some(uid) = self.plugin_in(node, slot).map(|(_, i)| i.uid.clone()) else {
            return;
        };
        let clean = |(id, name): (String, String)| {
            let shown: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
            let shown = shown.trim();
            let named = if shown.is_empty() { &id } else { shown }.to_owned();
            lane_for(&uid, &id).map(|_| (id, named))
        };
        let list: Vec<_> = list
            .into_iter()
            .take(MAX_SETTINGS)
            .filter_map(clean)
            .collect();
        let named = &mut self.edit.auto.named;
        if !list.is_empty() && (named.len() < MAX_NAMED || named.contains_key(&uid)) {
            named.insert(uid, list);
        }
    }

    /// Someone moved a setting in an installed plugin's own window.
    pub fn note_touched(&mut self, node: &str, slot: i32, setting: &str) {
        let Some((n, i)) = self.plugin_in(node, slot) else {
            return;
        };
        if let Some(target) = lane_for(&i.uid, setting) {
            self.edit.auto.touched = Some((n.id.clone(), target));
        }
    }
}

/// A plugin's settings with the lanes they have.
pub(super) struct Automated<'a> {
    pub app: &'a App,
    pub node: &'a NodeView,
    pub uid: &'a str,
}

impl<'a> Automated<'a> {
    pub fn of(app: &'a App, node: &'a NodeView, plugin: &'a InsertView) -> Self {
        let uid = plugin.uid.as_str();
        Automated { app, node, uid }
    }

    /// A setting as its lane has it now, if one moves it.
    pub fn moved(&self, p: &ParamView) -> Option<ParamView> {
        if self.node.lanes.is_empty() && self.app.standing.is_empty() {
            return None;
        }
        let target = LaneTarget::plugin(self.uid, p.id);
        let value = self.app.moved_to(self.node, &target)?;
        Some(ParamView { value, ..p.clone() })
    }

    /// A hand is on a setting.
    pub fn held(&self, ui: &egui::Ui, p: &ParamView, value: f64) {
        if !self.uid.is_empty() {
            let target = LaneTarget::plugin(self.uid, p.id);
            super::hands::on(ui, self.node, &target, value, p.value);
        }
    }

    /// Right-click a setting: its lane.
    pub fn menu(&self, r: &egui::Response, p: &ParamView, out: &mut Vec<String>) {
        if !self.uid.is_empty() {
            r.context_menu(|ui| {
                App::automate_menu(ui, self.node, &LaneTarget::plugin(self.uid, p.id), out);
            });
        }
    }
}

impl App {
    /// The master's lanes, under its row: as many as fit, the rest a scroll
    /// away.
    pub(super) fn master_lanes(
        &mut self,
        ui: &mut egui::Ui,
        view: &SongView,
        room: egui::Rect,
        lanes_left: f32,
        shown: &mut Vec<auto_lanes::Lane>,
        out: &mut Vec<String>,
    ) {
        use egui::{pos2, Rect, Stroke};
        let t = self.theme.clone();
        let auto = &mut self.edit.auto;
        let many = auto.many(&view.master);
        let all = many as f32 * auto_lanes::LANE;
        if all > room.height() && ui.rect_contains_pointer(room) {
            let (by, plain) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.is_none()));
            auto.master_scroll -= if plain { by } else { 0.0 };
        }
        auto.master_scroll = auto
            .master_scroll
            .clamp(0.0, (all - room.height()).max(0.0));
        let top = room.top() - auto.master_scroll;
        let lanes: Vec<auto_lanes::Lane> = (0..many)
            .map(|k| auto_lanes::Lane {
                node: view.nodes.len(),
                lane: k,
                rect: Rect::from_min_size(
                    pos2(room.left(), top + k as f32 * auto_lanes::LANE),
                    egui::vec2(room.width(), auto_lanes::LANE),
                ),
            })
            .filter(|l| l.rect.intersects(room))
            .collect();
        let heads = room.with_max_x(lanes_left - 1.0);
        let panes = [heads, room.with_min_x(lanes_left)];
        auto_lanes::show(ui, &t, view, &mut self.edit, &lanes, panes, out);
        shown.extend(lanes);
        // The cursor and the playhead go on down through them.
        let p = ui.painter_at(panes[1]);
        let line = |at: i64, width: f32, colour| {
            let x = lanes_left + self.edit.timeline.x_of(at as f64) as f32;
            let ends = [pos2(x, room.top()), pos2(x, room.bottom())];
            p.line_segment(ends, Stroke::new(width, colour));
        };
        line(self.edit.cursor, 1.0, t.accent_bright);
        if let Some(s) = self.transport.state() {
            line(s.position, 2.0, if s.recording { t.clip } else { t.text });
        }
    }
}
