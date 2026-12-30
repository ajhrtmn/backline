//! Automation in the rest of the window: a fader, a knob or a mute shows
//! where its lane has it, and its menu gives it one (ADR-0014). The lanes
//! themselves are in `auto_lanes.rs`.

use super::{quote, App, MASTER};
use crate::auto_lanes;
use crate::edit::TimeRange;
use crate::explain::Explains;
use bl_model::LaneTarget;
use bl_web::{InsertView, LaneView, NodeView, ParamView, SongView};
use std::sync::Arc;

impl App {
    /// The song as it is now. What was worked out for lanes that are still
    /// the same is kept.
    pub(super) fn see(&mut self, song: &dyn bl_web::Song) {
        self.history_changed();
        let mut view = song.view();
        view.keep(&self.view);
        let open = |v: &bl_web::SongView| {
            let a = v.alternates.iter().find(|a| a.open);
            a.map(|a| a.id.clone())
        };
        let (was, is) = (open(&self.view), open(&view));
        self.view = Arc::new(view);
        self.edit.make_room(&self.view);
        // A song that's first saved to a folder is the same song.
        let left = was.filter(|w| is.as_ref().is_some_and(|i| i != w));
        if left.is_some() {
            self.alternate_opened();
        }
        self.compare_again(song, left);
        self.let_go_of_hidden();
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
        let who = quote(auto_lanes::whose(n));
        let write = ui
            .button("Write it here")
            .on_hover_text("Into the time selection, or up to its lane's next point")
            .explains("automation.snapshot");
        if write.clicked() {
            out.push(format!(
                "auto.snapshot {who} {}",
                quote(&target.to_string())
            ));
            ui.close();
        }
        let Some(lane) = lane else { return };
        let on = format!("{who} {}", lane.id);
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
            // As the song has it, now that it has run.
            let own = n
                .lane(&target)
                .map_or_else(|| n.blank(&target).stands, |l| l.stands);
            self.remember(n.id.clone(), target, Some(own));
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

    /// Someone moved a setting in an installed plugin's own window, to this
    /// share of its travel.
    pub fn note_touched(&mut self, node: &str, slot: i32, setting: &str, value: f64) {
        let Some((n, i)) = self.plugin_in(node, slot) else {
            return;
        };
        if let Some(target) = lane_for(&i.uid, setting) {
            let value = value.is_finite().then(|| value.clamp(0.0, 1.0));
            self.remember(n.id.clone(), target, value);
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
        let kind = crate::heights::LaneKind::Auto;
        let all = self.edit.lanes_height(&view.master, kind);
        let auto = &mut self.edit.auto;
        if all > room.height() && ui.rect_contains_pointer(room) {
            let (by, plain) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.is_none()));
            auto.master_scroll -= if plain { by } else { 0.0 };
        }
        auto.master_scroll = auto
            .master_scroll
            .clamp(0.0, (all - room.height()).max(0.0));
        let top = room.top() - auto.master_scroll;
        let lane =
            |y: f32, h: f32| Rect::from_min_size(pos2(room.left(), y), egui::vec2(room.width(), h));
        let lanes = self.edit.lanes_at(&view.master, kind, top, room, lane);
        let lanes: Vec<auto_lanes::Lane> = lanes
            .into_iter()
            .map(|(lane, rect)| auto_lanes::Lane {
                node: view.nodes.len(),
                lane,
                rect,
            })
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

/// Settings remembered as moved, for a snapshot.
const MAX_MOVED: usize = 256;

/// What the window made of a line about a stretch of a lane.
pub(super) enum Stretch {
    /// It isn't one, or it has all it needs.
    Not,
    Run(String),
    Said(String, bool),
}

impl App {
    /// A strip by the name a command has for it.
    fn strip_called(&self, who: &str) -> Result<&NodeView, String> {
        if who.trim().eq_ignore_ascii_case("master") {
            Ok(&self.view.master)
        } else {
            self.track_called(who)
        }
    }

    fn lane_called(&self, who: &str, what: &str) -> Result<(&NodeView, LaneView), String> {
        let n = self.strip_called(who)?;
        let t = n.setting(what);
        let t = t.ok_or_else(|| format!("{} has no setting called {what}", n.name))?;
        let lane = n.lane(&t).cloned().unwrap_or_else(|| n.blank(&t));
        Ok((n, lane))
    }

    /// Cut, copy and paste in a window: what's cut or copied is kept, and
    /// what's pasted comes from there, to where the edit cursor is.
    pub(super) fn auto_stretch(&mut self, line: &str) -> Stretch {
        let about = ["auto.cut", "auto.clear", "auto.copy", "auto.paste"];
        if !about.iter().any(|w| line.trim_start().starts_with(w)) {
            return Stretch::Not;
        }
        let Ok(words) = bl_commands::tokenize(line) else {
            return Stretch::Not;
        };
        let name = words.first().and_then(|w| bl_commands::find_command(w));
        let Some(name) = name.map(|c| c.name) else {
            return Stretch::Not;
        };
        let flag = |f: &str| {
            let i = words.iter().position(|w| w == f)?;
            words.get(i + 1)
        };
        let plain = words[1..].iter().take_while(|w| !w.starts_with("--"));
        let plain: Vec<&String> = plain.collect();
        let map = self.view.tempo.clone();
        let place = |f: &str| flag(f).and_then(|t| bl_commands::lane_place(t, &map));
        match (name, &plain[..]) {
            ("auto.cut", [who, what]) | ("auto.copy", [who, what])
                if name == "auto.cut" || flag("--at").is_none() =>
            {
                let (Some(from), Some(to)) = (place("--from"), place("--to")) else {
                    let said = "drag along a stretch of the lane first".to_owned();
                    return if flag("--from").or(flag("--to")).is_some() {
                        Stretch::Not // the command says what's wrong with it
                    } else {
                        Stretch::Said(said, true)
                    };
                };
                let (n, lane) = match self.lane_called(who, what) {
                    Ok(x) => x,
                    Err(e) => return Stretch::Said(e, true),
                };
                let copied = auto_lanes::Copied::of(&lane, (from, to), &map);
                let Some(copied) = copied else {
                    let said = format!("{}'s {} has no points to copy", n.name, lane.name);
                    return Stretch::Said(said, true);
                };
                let said = format!("copied a stretch of {}'s {}", n.name, lane.name);
                self.edit.auto.copied = Some(copied);
                if name == "auto.cut" {
                    Stretch::Not
                } else {
                    Stretch::Said(said, false)
                }
            }
            ("auto.paste", [who, what]) => {
                let Some(copied) = &self.edit.auto.copied else {
                    let said = "nothing was cut or copied from a lane yet".to_owned();
                    return Stretch::Said(said, true);
                };
                let (n, lane) = match self.lane_called(who, what) {
                    Ok(x) => x,
                    Err(e) => return Stretch::Said(e, true),
                };
                let Some(travel) = &lane.travel else {
                    return Stretch::Said("the lane waits for its plugin".into(), true);
                };
                let at = match flag("--at") {
                    None => map.grain_at(self.edit.cursor),
                    Some(_) => match place("--at") {
                        Some(at) => at,
                        None => return Stretch::Not,
                    },
                };
                let line = format!(
                    "auto.paste {} {} {} --at {at}g",
                    quote(auto_lanes::whose(n)),
                    quote(&lane.id),
                    copied.word(travel, &map)
                );
                // What was pasted is the stretch chosen now.
                let range = TimeRange {
                    from: map.grain_sample(at),
                    to: map.grain_sample(at.saturating_add(copied.long())),
                    first: n.id.clone(),
                    last: n.id.clone(),
                };
                self.edit.auto.chosen = Some((n.id.clone(), lane.id.clone()));
                self.edit.range = Some(range);
                Stretch::Run(line)
            }
            _ => Stretch::Not,
        }
    }

    /// The clip and range commands take the automation along when it
    /// follows clips and there is some (plan §2v).
    pub(super) fn with_lanes(&self, line: &str) -> Option<String> {
        if !self.edit.lanes_follow || line.contains("--lanes") {
            return None;
        }
        let first = line.split_whitespace().next()?;
        let name = bl_commands::find_command(first)?.name;
        let moves = matches!(
            name,
            "clip.move"
                | "clip.nudge"
                | "clip.delete"
                | "clip.duplicate"
                | "range.delete"
                | "range.duplicate"
        );
        let any = |n: &NodeView| n.lanes.iter().any(|l| !l.points.is_empty());
        (moves && self.view.nodes.iter().any(any)).then(|| format!("{line} --lanes"))
    }

    /// `auto.follow`: whether automation follows clips.
    pub(super) fn follow_clips(&mut self, on: Option<bool>) -> (String, bool) {
        let on = on.unwrap_or(!self.edit.lanes_follow);
        self.edit.lanes_follow = on;
        self.prefs_dirty = true;
        let said = if on {
            "automation follows clips: moving, copying or cutting one takes it along"
        } else {
            "automation stays where it is when clips move"
        };
        (said.into(), false)
    }

    /// A setting was moved, and to what if that's known.
    pub(super) fn remember(&mut self, strip: String, what: LaneTarget, value: Option<f64>) {
        let moved = &mut self.edit.auto.moved;
        moved.retain(|m| m.0 != strip || m.1 != what);
        if moved.len() == MAX_MOVED {
            moved.remove(0);
        }
        moved.push((strip.clone(), what.clone(), value));
        self.edit.auto.touched = Some((strip, what));
    }

    /// `auto.snapshot`: the command that writes where controls stand into
    /// the time selection, or up to each lane's next point. With no control
    /// named, all that were moved since the last one.
    pub(super) fn snapshot(
        &self,
        track: Option<&str>,
        setting: Option<&str>,
        rest: &str,
    ) -> Result<String, String> {
        let mut all: Vec<(&NodeView, LaneView, Option<f64>)> = Vec::new();
        if let (Some(who), Some(what)) = (track, setting) {
            let (n, lane) = self.lane_called(who, what)?;
            let mine = |m: &&(String, LaneTarget, Option<f64>)| m.0 == n.id && m.1 == lane.target;
            let moved = self.edit.auto.moved.iter().find(mine);
            all.push((n, lane.clone(), moved.and_then(|m| m.2)));
        } else {
            let only = track.map(|who| self.strip_called(who)).transpose()?;
            for (id, t, v) in &self.edit.auto.moved {
                let n = self.view.strips().find(|n| n.id == *id);
                if let Some(n) = n.filter(|n| only.is_none_or(|o| o.id == n.id)) {
                    all.push((n, n.lane(t).cloned().unwrap_or_else(|| n.blank(t)), *v));
                }
            }
        }
        let mut line = String::from("auto.fill");
        for (n, lane, v) in all {
            let Some(travel) = lane.travel else { continue };
            let v = v.or_else(|| self.stands(n, &lane.target));
            let v = auto_lanes::typed(&travel, v.unwrap_or(lane.stands));
            line += &format!(" {} {} {v}", quote(auto_lanes::whose(n)), quote(&lane.id));
        }
        if line.len() == "auto.fill".len() {
            return Err("move a control first: a snapshot writes what was moved".into());
        }
        let map = &self.view.tempo;
        line += &match &self.edit.range {
            Some(r) => format!(
                " --from {}g --to {}g",
                map.grain_at(r.from),
                map.grain_at(r.to)
            ),
            None => format!(" --from {}g", map.grain_at(self.place_now().round() as i64)),
        };
        Ok(line + rest)
    }
}
