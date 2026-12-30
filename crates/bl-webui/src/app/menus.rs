//! File, Edit, Track, Transport, View and Help, for windows that have no
//! menu bar of their own (the desktop app uses the system's). An item runs
//! the same command or key as the button for it, so nothing here can do
//! something the rest of the window can't.

use super::{App, View};
use crate::explain::Explains;
use bl_commands::quote;
use bl_edit::Action;

/// What choosing an item does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Do {
    /// Run a command line.
    Line(&'static str),
    /// A command that needs words: put it in the command bar to finish.
    Type(&'static str),
    /// What a key does.
    Key(Action),
    /// Add a track of this kind.
    Track(&'static str),
    /// Mark a section: the time selection, or eight bars from the cursor.
    Section,
    DeleteTrack,
    /// Run this command on the selected track or stack.
    OnTrack(&'static str),
    Show(&'static str),
    Close,
}

type Item = Option<(&'static str, Do)>;

/// `None` is a dividing line.
#[rustfmt::skip]
pub(super) const MENUS: &[(&str, &[Item])] = &[
    ("File", &[
        Some(("New Song…", Do::Line("song.new"))),
        Some(("Open Song…", Do::Line("song.open"))),
        Some(("Start Page", Do::Line("start"))),
        None,
        Some(("Save a Version…", Do::Type("version.save "))),
        Some(("New Alternate…", Do::Type("alt.new "))),
        Some(("Sketch", Do::Line("sketch"))),
        Some(("Export as WAV…", Do::Line("song.export"))),
        None,
        Some(("Check the Song's Files…", Do::Line("mend.window"))),
        Some(("Clean Up…", Do::Line("clean.window"))),
        Some(("Plugins That Are Off…", Do::Line("plugins.check"))),
        None,
        Some(("Settings…", Do::Key(Action::Settings))),
        Some(("Close", Do::Close)),
    ]),
    ("Edit", &[
        Some(("Undo", Do::Key(Action::Undo))),
        Some(("Redo", Do::Key(Action::Redo))),
        None,
        Some(("Split at the Cursor", Do::Key(Action::Split))),
        Some(("Duplicate", Do::Key(Action::Duplicate))),
        Some(("Delete", Do::Key(Action::Delete))),
        Some(("Mute Clip", Do::Key(Action::MuteClip))),
        Some(("Default Fades", Do::Key(Action::DefaultFades))),
        Some(("Bounce in Place", Do::Key(Action::Bounce))),
        None,
        Some(("Nudge Left", Do::Key(Action::NudgeLeft))),
        Some(("Nudge Right", Do::Key(Action::NudgeRight))),
    ]),
    ("Track", &[
        Some(("New Audio Track", Do::Track("audio"))),
        Some(("New Instrument Track", Do::Track("instrument"))),
        Some(("New Aux", Do::Track("aux"))),
        Some(("New Stack", Do::Track("stack"))),
        None,
        Some(("Show Takes", Do::Key(Action::TakeLanes))),
        Some(("Show Automation", Do::Key(Action::AutoLanes))),
        Some(("Use the Selected Take", Do::Key(Action::UseTake))),
        Some(("Listen to the Selected Take", Do::Key(Action::ListenToTake))),
        None,
        Some(("Musical Typing", Do::Line("keys.musical"))),
        Some(("Chord Pads", Do::Line("pads"))),
        None,
        Some(("Solo", Do::Key(Action::Solo))),
        Some(("Mute", Do::Key(Action::Mute))),
        Some(("Duplicate Track", Do::Key(Action::DuplicateTrack))),
        Some(("Move Up", Do::Key(Action::MoveTrackUp))),
        Some(("Move Down", Do::Key(Action::MoveTrackDown))),
        None,
        Some(("Bounce Track in Place", Do::OnTrack("track.bounce"))),
        Some(("Freeze Track", Do::OnTrack("track.freeze"))),
        Some(("Hide Track", Do::OnTrack("track.hide"))),
        Some(("Why Can't I Hear It?", Do::OnTrack("track.why"))),
        Some(("Delete Track", Do::DeleteTrack)),
    ]),
    ("Transport", &[
        Some(("Play / Stop", Do::Key(Action::PlayStop))),
        Some(("Record", Do::Key(Action::Record))),
        Some(("Return to Start", Do::Key(Action::ReturnToStart))),
        None,
        Some(("Cycle", Do::Key(Action::Cycle))),
        Some(("Punch In and Out", Do::Line("punch"))),
        Some(("Set the Punch Range…", Do::Type("punch.set --from "))),
        None,
        Some(("New Section", Do::Section)),
        Some(("Section Row", Do::Line("section.row"))),
        Some(("Tempo and Meter Row", Do::Line("tempo.row"))),
        Some(("Follow the Playhead", Do::Line("transport.follow"))),
        Some(("Low Latency Mode", Do::Key(Action::LowLatency))),
        None,
        Some(("All Solos Off", Do::Line("solo.off"))),
        Some(("No Sound?", Do::Line("sound.check"))),
    ]),
    ("View", &[
        Some(("Tracks", Do::Show("tracks"))),
        Some(("Mixer", Do::Show("mixer"))),
        None,
        Some(("History", Do::Line("history"))),
        Some(("Comp Sections", Do::Line("history.comp"))),
        Some(("Hidden Tracks", Do::Line("tracks.hidden"))),
        Some(("Left Pane", Do::Show("left"))),
        Some(("Right Pane", Do::Show("right"))),
        Some(("Command Bar", Do::Show("command"))),
        Some(("Processor and Memory", Do::Show("usage"))),
        Some(("Piano Roll", Do::Line("roll"))),
        Some(("Show Actions on Screen", Do::Line("actions.show"))),
        None,
        Some(("Zoom In", Do::Key(Action::ZoomIn))),
        Some(("Zoom Out", Do::Key(Action::ZoomOut))),
        Some(("Zoom to Selection", Do::Key(Action::ZoomToSelection))),
        Some(("Zoom to Fit the Song", Do::Key(Action::ZoomToFit))),
        None,
        Some(("Taller Tracks", Do::Key(Action::TallerTracks))),
        Some(("Shorter Tracks", Do::Key(Action::ShorterTracks))),
        Some(("Fit Tracks to the Window", Do::Key(Action::FitTracks))),
        Some(("Standard Track Heights", Do::Key(Action::StandardTracks))),
        None,
        Some(("Standard View", Do::Line("view.standard"))),
        Some(("Back from the Standard View", Do::Line("view.standard back"))),
        None,
        Some(("Themes…", Do::Line("theme"))),
        Some(("Controls in the Track's Colour", Do::Line("theme.tracks"))),
        Some(("Open a Look…", Do::Line("look.open"))),
        Some(("Share This Look…", Do::Line("look.share"))),
        Some(("Undo the Last Change of Look", Do::Line("look.back"))),
        None,
        Some(("Arrange Track Headers", Do::Line("header.arrange"))),
        Some(("Headers: Clean", Do::Line("header.parts clean"))),
        Some(("Headers: Mix as You Go", Do::Line("header.parts mix"))),
        Some(("Headers: Studio", Do::Line("header.parts studio"))),
        Some(("Tracks as High as Their Headers", Do::Line("header.fit"))),
        Some(("Fader Cap…", Do::Type("fader.cap "))),
    ]),
    ("Help", &[
        Some(("Keys", Do::Key(Action::CheatSheet))),
        Some(("Everything Explained", Do::Line("explain"))),
    ]),
];

/// One item as a system menu bar needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub menu: &'static str,
    /// Empty for a dividing line.
    pub name: &'static str,
    /// Its key, as written on this computer.
    pub key: String,
    /// Showing or switched on now.
    pub lit: bool,
    /// Why it can't be chosen now ("" when it can).
    pub why_not: &'static str,
}

impl App {
    /// The same menus, for a shell whose menu bar is the system's.
    pub fn menu_items(&self, mac: bool) -> Vec<MenuItem> {
        let mut all = Vec::new();
        for (menu, items) in MENUS {
            all.extend(items.iter().map(|item| {
                let (name, what) = item.map_or(("", None), |(n, w)| (n, Some(w)));
                let key = match what {
                    Some(Do::Key(a)) => self.edit.keymap.label_for(a, mac),
                    _ => None,
                };
                MenuItem {
                    menu,
                    name,
                    key: key.unwrap_or_default(),
                    lit: what.is_some_and(|w| self.menu_lit(w)),
                    why_not: what.and_then(|w| self.menu_why_not(w)).unwrap_or(""),
                }
            }));
        }
        all
    }

    /// Choose the item at this place in [`App::menu_items`]. Returns true
    /// when it was Close; a place with no item, or one that can't be chosen
    /// now, does nothing.
    pub fn choose_item(&mut self, index: usize) -> bool {
        let mut items = MENUS.iter().flat_map(|(_, i)| i.iter());
        let Some(Some((_, what))) = items.nth(index) else {
            return false;
        };
        if self.menu_why_not(*what).is_none() {
            self.choose(*what);
        }
        *what == Do::Close
    }

    /// Draw the menus in the shell's own bar, before [`App::ui`]. Returns
    /// true when Close was chosen.
    pub fn menus(&mut self, ui: &mut egui::Ui) -> bool {
        let mut chosen = None;
        let mac = ui.ctx().os().is_mac();
        for (menu, items) in MENUS {
            ui.menu_button(*menu, |ui| {
                ui.set_min_width(220.0);
                for item in *items {
                    let Some((name, what)) = item else {
                        ui.separator();
                        continue;
                    };
                    let key = match what {
                        Do::Key(a) => self.edit.keymap.label_for(*a, mac),
                        _ => None,
                    };
                    let b = egui::Button::selectable(self.menu_lit(*what), *name)
                        .shortcut_text(key.unwrap_or_default());
                    let why_not = self.menu_why_not(*what);
                    let r = ui.add_enabled(why_not.is_none(), b);
                    if r.clicked() {
                        chosen = Some(*what);
                        ui.close();
                    }
                    if let Some(why) = why_not {
                        r.on_disabled_hover_text(why);
                    }
                }
            });
        }
        match chosen {
            Some(Do::Close) => true,
            Some(what) => {
                self.choose(what);
                false
            }
            None => false,
        }
    }

    /// "+ Track" over the headers, or "+" where that's too long. Returns
    /// where it ends.
    pub(super) fn add_track_button(
        &mut self,
        ui: &mut egui::Ui,
        t: &crate::theme::Theme,
        room: egui::Rect,
    ) -> f32 {
        let words = if room.width() >= 56.0 { "+ Track" } else { "+" };
        let b = egui::Button::new(egui::RichText::new(words).size(t.size(0)));
        let place = egui::Rect::from_center_size(room.center(), egui::vec2(room.width(), 20.0));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut chosen = None;
        let over = egui::UiBuilder::new().max_rect(place).layout(layout);
        let r = ui.scope_builder(over, |ui| {
            ui.spacing_mut().button_padding.x = 6.0;
            let r = ui.add(b.min_size(egui::vec2(20.0, 20.0)));
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(170.0);
                for (name, kind) in [
                    ("Audio", "audio"),
                    ("Instrument", "instrument"),
                    ("Aux (for sends)", "aux"),
                    ("Stack", "stack"),
                ] {
                    let item = egui::Button::selectable(false, name);
                    if ui.add(item.min_size(egui::vec2(170.0, 26.0))).clicked() {
                        chosen = Some(Do::Track(kind));
                        ui.close();
                    }
                }
            });
            r.on_hover_text("Add a track. Audio files dropped below the last one make their own")
                .explains("song.track")
        });
        if let Some(what) = chosen {
            self.choose(what);
            ui.ctx().request_repaint();
        }
        r.inner.rect.right()
    }

    /// Lit when what it shows is showing.
    fn menu_lit(&self, what: Do) -> bool {
        match what {
            Do::Show("tracks") => !self.saved.open && self.tab == View::Tracks,
            Do::Show("mixer") => !self.saved.open && self.tab == View::Mixer,
            Do::Show("left") => self.panes_seen().0,
            Do::Show("right") => self.panes_seen().1,
            Do::Show("command") => self.panes.command,
            Do::Show("usage") => !self.usage.hidden,
            Do::Line("transport.follow") => self.transport.follow,
            Do::Line("start") => self.saved.open,
            Do::Line("roll") => self.roll_open,
            Do::Line("keys.musical") => self.live.on(),
            Do::Line("pads") => self.live.pads().is_some(),
            Do::Line("actions.show") => self.shown.on,
            Do::Line("theme.tracks") => self.looks.tint,
            Do::Line("history") => self.life.open,
            Do::Line("history.comp") => self.life.open && self.life.comping,
            Do::Line("tracks.hidden") => self.edit.show_hidden,
            Do::OnTrack("track.freeze") => self.selected().is_some_and(|n| n.frozen == 1),
            Do::OnTrack("track.hide") => self.selected().is_some_and(|n| n.hidden),
            Do::Key(Action::LowLatency) => self.low_latency_now(),
            Do::Key(Action::Cycle) => self.view.cycle.is_some_and(|c| c.2),
            Do::Line("section.row") => {
                self.edit.section_row.shown && !self.view.sections.is_empty()
            }
            Do::Line("punch") => self.view.punch.is_some_and(|p| p.2),
            _ => false,
        }
    }

    /// Why an item can't be chosen now, if it can't.
    fn menu_why_not(&self, what: Do) -> Option<&'static str> {
        if what == Do::Line("song.export") {
            return self.export_why_not();
        }
        let song = matches!(what, Do::Line("song.new" | "song.open"));
        if song && !self.saved.desktop {
            return Some("Songs open in the desktop app");
        }
        let engine = matches!(
            what,
            Do::Key(Action::PlayStop | Action::Record | Action::ReturnToStart)
        );
        if engine && self.transport.state().is_none() {
            return Some("Playback and recording run in the desktop app");
        }
        let covered = matches!(what, Do::Key(a) if a != Action::Settings && a != Action::CheatSheet)
            || matches!(
                what,
                Do::Track(_) | Do::Section | Do::DeleteTrack | Do::OnTrack(_)
            );
        if covered && self.saved.open {
            return Some("Close the start page first");
        }
        if what == Do::Line("section.row") && self.view.sections.is_empty() {
            return Some("Make a section first");
        }
        if what == Do::Line("history.comp")
            && (self.view.alternates.len() < 2 || self.view.sections.is_empty())
        {
            return Some("Make sections and an Alternate first");
        }
        if what == Do::Line("look.back") && !self.can_look_back() {
            return Some("The look hasn't been changed");
        }
        if what == Do::Line("punch") && self.view.punch.is_none() {
            return Some("Set the punch range first");
        }
        let moves = matches!(
            what,
            Do::Key(Action::MoveTrackUp | Action::MoveTrackDown | Action::DuplicateTrack)
        );
        let on_track = what == Do::DeleteTrack || matches!(what, Do::OnTrack(_));
        if (moves || on_track) && self.selected_path().is_none() {
            return Some("Select a track first");
        }
        if what == Do::Line("tracks.hidden") && !self.view.nodes.iter().any(|n| n.away) {
            return Some("No tracks are hidden");
        }
        None
    }

    /// An instrument track is selected.
    pub(super) fn plays_notes(&self) -> bool {
        self.selected()
            .is_some_and(|n| n.kind == "instrument_track")
    }

    fn selected(&self) -> Option<&bl_web::NodeView> {
        let id = self.edit.selected_track.as_deref()?;
        self.view.nodes.iter().find(|n| n.id == id)
    }

    fn selected_path(&self) -> Option<&str> {
        self.selected().map(|n| n.called.as_str())
    }

    /// Do it, or queue its command for the next frame.
    pub(super) fn choose(&mut self, what: Do) {
        match what {
            Do::Line(l) => self.menu_lines.push(l.into()),
            Do::Type(l) => {
                self.type_command(l);
            }
            Do::Key(a) => {
                let mut out = Vec::new();
                if let Some(note) = self.edit.act(a, &self.view, &mut out) {
                    self.note = Some(note.clone());
                    // The mixer has no place for a note; the answer line does.
                    self.answer = Some((note, true));
                }
                self.menu_lines.append(&mut out);
            }
            Do::Track(kind) => {
                let word = match kind {
                    "audio" => "Audio",
                    "instrument" => "Instrument",
                    "aux" => "Aux",
                    _ => "Stack",
                };
                let taken = |name: &str| self.view.nodes.iter().any(|n| n.name == name);
                let name = (1..)
                    .map(|i| format!("{word} {i}"))
                    .find(|n| !taken(n))
                    .unwrap_or_else(|| word.into());
                self.menu_lines
                    .push(format!("track.add {kind} {}", quote(&name)));
                self.new_track = Some(name);
            }
            Do::Section => {
                let range = self.edit.range.as_ref();
                let line = crate::section_row::new_section(&self.view, range, self.edit.cursor);
                self.menu_lines.push(line);
            }
            Do::DeleteTrack => {
                if let Some(p) = self.selected_path() {
                    let line = format!("track.delete {}", quote(p));
                    self.menu_lines.push(line);
                }
            }
            Do::OnTrack(command) => {
                if let Some(n) = self.selected() {
                    let off = command == "track.hide" && n.hidden;
                    let line = format!(
                        "{command} {}{}",
                        quote(&n.id),
                        if off { " off" } else { "" }
                    );
                    self.menu_lines.push(line);
                }
            }
            Do::Show(what) => match what {
                "left" => self.toggle_pane(false),
                "right" => self.toggle_pane(true),
                "command" => self.panes.command = !self.panes.command,
                "usage" => self.usage.hidden = !self.usage.hidden,
                tab => {
                    self.saved.open = false;
                    self.tab = if tab == "mixer" {
                        View::Mixer
                    } else {
                        View::Tracks
                    };
                }
            },
            Do::Close => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::frame;
    use super::*;
    use bl_web::Session;

    fn all() -> impl Iterator<Item = (&'static str, Do)> {
        MENUS.iter().flat_map(|(_, i)| i.iter().copied().flatten())
    }

    #[test]
    fn every_menu_command_exists_and_no_name_is_used_twice() {
        let mut seen = std::collections::HashSet::new();
        for (name, what) in all() {
            assert!(seen.insert(name), "{name} is there twice");
            if let Do::Line(l) | Do::Type(l) = what {
                let word = l.split(' ').next().unwrap();
                assert!(bl_commands::find_command(word).is_some(), "{l}");
            }
        }
    }

    #[test]
    fn every_item_can_be_chosen_in_any_order_without_a_fall() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        frame(&mut app, &mut song, &ctx, vec![]);
        for round in 0..3 {
            for (name, what) in all() {
                if app.menu_why_not(what).is_none() {
                    app.choose(what);
                }
                frame(&mut app, &mut song, &ctx, vec![]);
                assert!(app.menu_lines.is_empty(), "{name} (round {round})");
            }
        }
    }

    #[test]
    fn a_system_menu_bar_gets_the_same_items() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let items = app.menu_items(false);
        let undo = items.iter().position(|i| i.name == "Undo").unwrap();
        assert_eq!(items[undo].key, "Ctrl+Z");
        let play = items.iter().position(|i| i.name == "Play / Stop").unwrap();
        assert!(!items[play].why_not.is_empty(), "no engine here");
        let add = items.iter().position(|i| i.name == "New Aux").unwrap();
        let before = app.view.nodes.len();
        assert!(!app.choose_item(add));
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(app.view.nodes.len(), before + 1);
        let close = items.iter().position(|i| i.name == "Close").unwrap();
        assert!(app.choose_item(close));
        assert!(!app.choose_item(usize::MAX));
        let line = items.iter().position(|i| i.name.is_empty()).unwrap();
        assert!(!app.choose_item(line));
    }

    #[test]
    fn new_tracks_get_names_of_their_own_and_undo_takes_them_back() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let before = app.view.nodes.len();
        for _ in 0..2 {
            app.choose(Do::Track("audio"));
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        assert_eq!(app.view.nodes.len(), before + 2);
        assert!(app.view.nodes.iter().any(|n| n.name == "Audio 2"));
        app.choose(Do::Key(Action::Undo));
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(app.view.nodes.len(), before + 1);
    }

    #[test]
    fn cmd_d_makes_another_track_below_without_its_clips_in_every_key_set() {
        for preset in bl_edit::Preset::ALL {
            let mut song = Session::demo().unwrap();
            let mut app = App::new(&song);
            let ctx = egui::Context::default();
            frame(&mut app, &mut song, &ctx, vec![]);
            app.edit.keymap.preset = preset;
            let press = |app: &mut App, song: &mut Session| {
                let e = |pressed| egui::Event::Key {
                    key: egui::Key::D,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                };
                frame(app, song, &ctx, vec![e(true), e(false)]);
                frame(app, song, &ctx, vec![]);
            };
            let before = app.view.nodes.len();
            press(&mut app, &mut song);
            assert_eq!(app.view.nodes.len(), before, "nothing is selected");
            // A clip was clicked last: it's the track all the same.
            let at = app.view.nodes.iter().position(|n| !n.clips.is_empty());
            let at = at.unwrap();
            let (id, clips) = (
                app.view.nodes[at].id.clone(),
                app.view.nodes[at].clips.len(),
            );
            app.edit.selected_track = Some(id.clone());
            app.edit.selected_clip = Some(app.view.nodes[at].clips[0].id.clone());
            press(&mut app, &mut song);
            let said = format!("{}: {:?} {:?}", preset.as_str(), app.answer, app.note);
            assert_eq!(app.view.nodes.len(), before + 1, "{said}");
            assert_eq!(app.view.nodes[at].clips.len(), clips);
            let copy = &app.view.nodes[at + 1];
            assert!(copy.clips.is_empty());
            assert_eq!(copy.kind, app.view.nodes[at].kind);
            assert_eq!(app.edit.selected_track.as_ref(), Some(&copy.id));
            // Again copies the copy, and each is one step to undo.
            press(&mut app, &mut song);
            assert_eq!(app.view.nodes.len(), before + 2);
            app.run(&mut song, "undo", 0);
            app.run(&mut song, "undo", 0);
            assert_eq!(app.view.nodes.len(), before);
            app.edit.selected_track = Some(bl_web::MASTER.into());
            press(&mut app, &mut song);
            assert_eq!(app.view.nodes.len(), before, "there's one master");
        }
    }

    #[test]
    fn a_menu_opens_with_a_click_and_runs_what_is_chosen() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let draw = |app: &mut App, song: &mut Session, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::top("menus").show(ui, |ui| {
                    ui.horizontal(|ui| app.menus(ui));
                });
                app.ui(ui, 0, song);
            });
            out.textures_delta.clear();
            // Where each piece of text landed.
            let mut at = std::collections::HashMap::new();
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape {
                    at.insert(t.galley.text().to_owned(), t.pos + t.galley.size() / 2.0);
                }
            }
            at
        };
        let click = |pos| {
            [true, false].map(|pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
        };
        draw(&mut app, &mut song, vec![]);
        let at = draw(&mut app, &mut song, vec![]);
        for m in ["File", "Edit", "Track", "Transport", "View", "Help"] {
            assert!(at.contains_key(m), "{m} is on the bar");
        }
        let view = at["View"];
        let mut events = vec![egui::Event::PointerMoved(view)];
        events.extend(click(view));
        draw(&mut app, &mut song, events);
        draw(&mut app, &mut song, vec![]);
        let at = draw(&mut app, &mut song, vec![]);
        let item = at["Command Bar"];
        assert!(app.panes.command);
        draw(&mut app, &mut song, vec![egui::Event::PointerMoved(item)]);
        draw(&mut app, &mut song, click(item).to_vec());
        assert!(!app.panes.command, "the item did its work");
    }
}
