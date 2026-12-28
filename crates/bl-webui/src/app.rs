//! The page: transport bar on top; on the left the inspector (the selected
//! track's fader, buttons and plugin slots) or the plugin browser; on the
//! right loops and lyrics; in the middle the edit window or the mixer; the
//! command bar at the bottom (plan §2j, Dec 20, 2026).

use crate::edit::{self, EditState};
use crate::explain::{self, Explains};
use crate::fader::{fader_with, FaderOutput};
use crate::knob::{knob, law_knob, Look, PanMode, Spec, Travel};
use crate::meter::{meter, Reading, Readout};
use crate::taper::{db_text, db_to_pos, pos_to_db, round_db};
use crate::theme::Theme;
use crate::toggle::{toggle, Kind};
use crate::transport::{self, Transport};
use bl_web::{NodeView, Song, SongView};
use egui::Rect;
use std::sync::Arc;

mod alternates;
mod automation;
mod bar;
mod comparing;
mod export;
mod files;
pub(crate) mod hands;
mod inputs;
mod inserts;
mod lost;
mod menus;
pub use menus::MenuItem;
mod hearing;
mod history;
mod modulators;
mod moving;
mod plugins;
pub use hearing::{HearAsk, HearStatus, Missing};
mod printing;
pub use printing::{PrintAsk, Printing};
mod saved;
mod sends;
mod settings;
mod shown;
use egui::{vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke};
pub use saved::{Saved, SongRequest};
pub use settings::{AudioRequest, AudioSetup};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Tracks,
    Mixer,
}

pub struct App {
    /// Shared, not copied, by whatever draws it.
    pub view: Arc<SongView>,
    pub tab: View,
    theme: Theme,
    line: String,
    history: Vec<String>,
    /// Commands chosen from the menus, run on the next frame.
    menu_lines: Vec<String>,
    /// The track they add, to be shown once it's there.
    new_track: Option<String>,
    /// Audio files let go over the window, for the next frame.
    dropped: Vec<files::Drop>,
    /// Put the keyboard in the command bar on the next frame.
    focus_line: bool,
    /// The last command's answer, and whether it was refused.
    answer: Option<(String, bool)>,
    /// A fader drag in progress: the node, which fader widget owns it, and
    /// the live level. Every fader for that node shows it; only the owner ends it.
    dragging: std::collections::HashMap<String, (egui::Id, f64)>,
    /// Where each fader was drawn this frame (node id, rect): for tests and
    /// hit-testing from outside.
    pub(crate) fader_hits: Vec<(String, egui::Rect)>,
    /// The same for those in the tracks' headers.
    pub(crate) head_faders: Vec<(String, egui::Rect)>,
    /// The same for the mixer's strips.
    pub(crate) strip_hits: Vec<(String, egui::Rect)>,
    /// Latest meter readings by node id, and the master's; the shell sets
    /// them before each frame (the page has no engine, so none).
    meters: std::collections::HashMap<String, Reading>,
    master_meter: Option<Reading>,
    /// Which smart reading the strips' readouts show.
    pub readout: Readout,
    /// Which mixer sections are open (I/O, inserts, sends).
    pub mix_sections: MixSections,
    /// The strip the mixer last scrolled to, so it follows the selection.
    mix_followed: Option<String>,
    /// The user asked to reset every meter; the shell takes it.
    pub reset_meters: bool,
    /// Musical typing, and the notes it played this frame for the shell.
    pub live: crate::live::Live,
    /// This computer's MIDI inputs, and switches for the shell.
    pub midi: crate::midi::MidiInputs,
    /// Plugins found on this computer (the shell's scan), and the Plugins
    /// tab's search.
    installed_plugins: Vec<plugins::Installed>,
    plugin_search: String,
    /// The piano roll window: open, its drag, and where it looks.
    pub roll_open: bool,
    /// Low latency mode switched on, and whether it comes on by itself
    /// while a track is armed (kept with the preferences).
    pub low_latency: bool,
    pub low_latency_auto: bool,
    /// How much this computer plays live, in units (§2q): measured at the
    /// start, or set with `budget`.
    pub budget: f32,
    pub budget_set: bool,
    /// The engine's load while playing (None when stopped or unknown).
    live_load: Option<f32>,
    /// The machine notice put away for this session.
    budget_dismissed: bool,
    /// The one-time notice past 200 tracks, seen.
    pub big_song_seen: bool,
    /// The Settings window (§2s), the audio device as the shell reports
    /// it, and changes asked of it, oldest first.
    pub settings_open: bool,
    /// The explainer card that's open (`compressor.ratio`; empty for the
    /// list of everything explained).
    explaining: Option<String>,
    pub audio: AudioSetup,
    audio_requests: Vec<AudioRequest>,
    /// What the engine changed for it: latency before and after (ms) and
    /// the plugins it bypassed.
    pub low_latency_report: (f32, f32, Vec<String>),
    /// Sounds still being stretched in the background (ADR-0012).
    pub stretching: usize,
    /// How much of the song's export is done, in percent.
    pub exporting: Option<u8>,
    /// Compare by ear: how it's going, what's asked of the shell, and
    /// whether anything of this comparison was listened to.
    pub hearing: HearStatus,
    hear_asks: Vec<HearAsk>,
    hears: bool,
    /// The bounce or freeze being made, and what the shell is still to be
    /// asked for, oldest first.
    pub printing: Option<Printing>,
    print_asks: Vec<PrintAsk>,
    roll_state: crate::roll::RollState,
    roll_view: Option<RollView>,
    /// Set when the song changed and should be saved.
    pub dirty: bool,
    installed: bool,
    /// The edit window's tool, mode, grid, zoom and selection.
    pub edit: EditState,
    /// A track held by its header or its strip, to move it.
    order: Option<crate::order::Held>,
    left: Left,
    right: Right,
    /// The library, its previews and drags (the Loops tab).
    pub browser: crate::browser::Browser,
    alternates: alternates::Alternates,
    /// The two songs being compared, and what's new in each Version.
    comparing: Option<comparing::Comparing>,
    summaries: comparing::Summaries,
    /// The History lane, and the song as it was, while it's looked at.
    life: history::History,
    /// The wall clock, as of this frame.
    now_ms: i64,
    /// The start page, saved strips and patches, and recent songs.
    pub saved: Saved,
    /// In a window too narrow for both side panes, the one opened last
    /// shows: the right one if set.
    right_last: bool,
    /// A tempo being typed or dragged at the top.
    tempo_draft: Option<f64>,
    /// A note from the edit window (a key whose action lives elsewhere).
    note: Option<String>,
    /// The window's width, and the side pane (right?) shown over the song
    /// when there's no room beside it.
    width: f32,
    pane_over: Option<bool>,
    /// Playing and recording, and where the playhead is.
    pub transport: Transport,
    /// Tracks selected lately, newest first: Record on a stack looks here.
    recent_tracks: Vec<String>,
    /// Which panes are open (every pane folds away; kept between sessions).
    pub panes: Panes,
    /// Set when a window preference changed and should be saved.
    pub prefs_dirty: bool,
    /// How each track's pan knob pans and looks (by node id).
    pan_modes: std::collections::HashMap<String, PanMode>,
    /// Pan levels while a knob is being turned, by node id.
    /// A pan turn in progress: node, owning knob, live value (as `dragging`).
    turning: std::collections::HashMap<String, (egui::Id, f64)>,
    /// How busy the processor and memory are (§2q).
    pub usage: crate::usage::Usage,
    /// The insert whose settings the inspector shows (node id, slot).
    open_insert: Option<(String, usize)>,
    /// Plugin windows the shell should open: node id ("master") and slot
    /// (-1 the instrument), oldest first (ADR-0006).
    pub(crate) plugin_windows: Vec<(String, i32)>,
    /// Installed plugins whose settings didn't load.
    lost: lost::Lost,
    /// Latest gain reduction per node and slot, dB; the shell sets it.
    reductions: std::collections::HashMap<String, Vec<f32>>,
    /// Where modulated settings stand now; the shell sets it.
    modulation: modulators::Positions,
    /// Controls held in the last frame, and those that stand where a hand
    /// left them.
    held: Vec<hands::HeldNow>,
    standing: Vec<(String, bl_model::LaneTarget, f64)>,
    /// What was done, shown in the corner for whoever watches.
    pub(crate) shown: shown::Shown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Panes {
    pub left: bool,
    pub right: bool,
    pub command: bool,
}

impl Default for Panes {
    fn default() -> Self {
        Panes {
            left: true,
            right: true,
            command: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Left {
    Inspector,
    Plugins,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Right {
    Loops,
    Lyrics,
    /// Only there while something is compared.
    Compare,
}

impl App {
    /// A strip's fader with its meter. Returns the level shown: live while
    /// dragging, and where its lane has it while one moves it.
    #[allow(clippy::too_many_arguments)]
    fn level_fader(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        salt: &str,
        height: f32,
        labels: bool,
        out: &mut Vec<String>,
    ) -> f64 {
        let (db, rect) = self.level_by(ui, n, salt, out, |ui, t, id, db, reading| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut f = fader_with(ui, t, id, db, height, labels);
                f.response = f.response.explains("mixer.fader");
                meter(ui, t, height, reading).explains("mixer.meter");
                f
            })
            .inner
        });
        self.fader_hits.push((n.id.clone(), rect));
        db
    }

    /// The level in a track's header, as much as there's room for: the meter
    /// in a small fader, or by itself along the bottom of a low row.
    fn header_level(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        header: Rect,
        out: &mut Vec<String>,
    ) {
        if n.kind == "folder_stack" {
            return; // sound goes through none
        }
        // Switches' width, and the monitor switch under the last of them.
        let monitor = (n.armed || !n.monitor) && has_monitor(n);
        let left = header.right() - 6.0 - SWITCHES + if monitor { 28.0 } else { 0.0 };
        let word = n.frozen > 0 || n.away;
        if header.height() >= 54.0 && !word && left > header.left() + 30.0 {
            let from = egui::pos2(left, header.top() + 31.0);
            let at = Rect::from_min_max(from, egui::pos2(header.right() - 8.0, from.y + 24.0));
            let (_, rect) = self.level_by(ui, n, "head-fader", out, |ui, t, id, db, reading| {
                let mut f = crate::fader::across(ui, t, id, at, db, reading);
                f.response = f.response.explains("mixer.fader");
                f
            });
            self.head_faders.push((n.id.clone(), rect));
        } else if header.height() >= 16.0 {
            let foot = header.shrink2(vec2(6.0, 1.0));
            let line = Rect::from_min_max(egui::pos2(foot.left(), foot.bottom() - 3.0), foot.max);
            let reading = self.meters.get(&n.id).copied();
            crate::fader::lying_meter(ui, &self.theme, line, reading.as_ref());
        }
    }

    /// What every fader of a strip does, however it's `draw`n: the level
    /// shown, and where it is.
    fn level_by(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        salt: &str,
        out: &mut Vec<String>,
        draw: impl FnOnce(&mut egui::Ui, &Theme, egui::Id, &mut f64, Option<&Reading>) -> FaderOutput,
    ) -> (f64, Rect) {
        let t = self.theme.clone();
        let key = n.id.as_str();
        let id = ui.scope_id().with((salt, key));
        let fader = bl_model::LaneTarget::Fader;
        let stored_db = self.moved_to(n, &fader).unwrap_or(n.fader_db);
        let stored = if stored_db <= -144.0 {
            f64::NEG_INFINITY
        } else {
            stored_db
        };
        let mut db = self.dragging.get(key).map_or(stored, |d| d.1);
        let reading = if key == MASTER {
            self.master_meter
        } else {
            self.meters.get(key).copied()
        };
        let f = draw(ui, &t, id, &mut db, reading.as_ref());
        let rect = f.response.rect;
        if f.response.dragged() {
            self.dragging.insert(key.to_owned(), (id, db));
            hands::on(ui, n, &fader, db, stored_db);
        } else if self.dragging.get(key).is_some_and(|d| d.0 == id) {
            self.dragging.remove(key);
        }
        if f.committed {
            let v = if db.is_finite() {
                format!("{}", round_db(db))
            } else {
                "-inf".into()
            };
            out.push(match key {
                MASTER => format!("master.fader {v}"),
                _ => format!("fader.set {} {v}", quote(&n.path)),
            });
        }
        if n.takes_lanes() {
            f.response
                .context_menu(|ui| Self::automate_menu(ui, n, &fader, out));
        }
        (db, rect)
    }

    /// Give the GUI a node's latest meter reading (by node id).
    pub fn set_meter(&mut self, node_id: &str, r: Reading) {
        if let Some(m) = self.meters.get_mut(node_id) {
            *m = r;
        } else if self.meters.len() < 8192 {
            self.meters.insert(node_id.to_owned(), r);
        }
    }

    pub fn set_master_meter(&mut self, r: Option<Reading>) {
        self.master_meter = r;
    }

    /// Forget every reading (a new song, or the engine went away).
    pub fn clear_meters(&mut self) {
        self.meters.clear();
        self.master_meter = None;
    }

    pub fn master_meter(&self) -> Option<&Reading> {
        self.master_meter.as_ref()
    }

    /// The readout under a fader: click cycles what it shows, Alt-click
    /// resets every meter's peaks and loudness.
    fn readout_button(&mut self, ui: &mut egui::Ui, node_id: &str) {
        let t = &self.theme;
        let r = if node_id == MASTER {
            self.master_meter.as_ref()
        } else {
            self.meters.get(node_id)
        };
        let colour = if r.is_some_and(|r| r.clipped()) {
            t.clip
        } else {
            t.muted
        };
        let b = ui
            .add(
                egui::Label::new(
                    RichText::new(self.readout.text(r))
                        .monospace()
                        .size(t.size(0))
                        .color(colour),
                )
                .sense(Sense::click()),
            )
            .on_hover_text(format!(
                "{}\nClick: next reading · Alt-click: reset meters",
                self.readout.name()
            ))
            .explains("mixer.readout");
        if b.clicked() {
            if ui.input(|i| i.modifiers.alt) {
                self.reset_meters = true;
            } else {
                self.readout = self.readout.next();
            }
        }
    }

    /// A GUI for `song`; each frame gets the song again (see [`App::ui`]).
    pub fn new(song: &dyn Song) -> Self {
        let view = Arc::new(song.view());
        App {
            view,
            tab: View::Tracks,
            theme: Theme::from_tokens(),
            line: String::new(),
            history: Vec::new(),
            menu_lines: Vec::new(),
            new_track: None,
            dropped: Vec::new(),
            focus_line: false,
            answer: None,
            dragging: Default::default(),
            fader_hits: Vec::new(),
            head_faders: Vec::new(),
            strip_hits: Vec::new(),
            meters: Default::default(),
            master_meter: None,
            readout: Readout::default(),
            reset_meters: false,
            live: crate::live::Live::default(),
            midi: Default::default(),
            installed_plugins: Vec::new(),
            plugin_search: String::new(),
            roll_open: false,
            low_latency: false,
            low_latency_auto: false,
            recent_tracks: Vec::new(),
            budget: crate::budget::measure(256, f64::from(song.view().sample_rate)),
            budget_set: false,
            live_load: None,
            budget_dismissed: false,
            big_song_seen: false,
            settings_open: false,
            explaining: None,
            audio: AudioSetup::default(),
            audio_requests: Vec::new(),
            low_latency_report: (0.0, 0.0, Vec::new()),
            stretching: 0,
            exporting: None,
            hearing: HearStatus {
                matched: true,
                ..Default::default()
            },
            hear_asks: Vec::new(),
            hears: false,
            printing: None,
            print_asks: Vec::new(),
            roll_state: Default::default(),
            roll_view: None,
            mix_sections: MixSections::default(),
            mix_followed: None,
            dirty: false,
            installed: false,
            edit: EditState::default(),
            order: None,
            left: Left::Inspector,
            right: Right::Loops,
            browser: Default::default(),
            alternates: Default::default(),
            comparing: None,
            summaries: Default::default(),
            life: Default::default(),
            now_ms: 0,
            saved: Saved::default(),
            right_last: false,
            tempo_draft: None,
            note: None,
            width: 1280.0,
            pane_over: None,
            transport: Transport::default(),
            panes: Panes::default(),
            prefs_dirty: false,
            pan_modes: Default::default(),
            turning: Default::default(),
            usage: Default::default(),
            open_insert: None,
            plugin_windows: Vec::new(),
            lost: Default::default(),
            reductions: Default::default(),
            modulation: Default::default(),
            held: Vec::new(),
            standing: Vec::new(),
            shown: Default::default(),
        }
    }

    /// Run one command line (from a click, a drag or the command bar).
    pub fn run(&mut self, song: &mut dyn Song, line: &str, now_ms: i64) {
        if !self.wait_for_plugins(line) {
            self.run_now(song, line, now_ms);
        }
    }

    fn run_now(&mut self, song: &mut dyn Song, line: &str, now_ms: i64) {
        let (said, added) = (self.to_show(line), self.shown_so_far());
        self.run_it(song, line, now_ms);
        self.has_run(line, said, added);
    }

    fn run_it(&mut self, song: &mut dyn Song, line: &str, now_ms: i64) {
        self.note = None; // about what was done before this
                          // A range command with no range means the time selection.
        let filled = self.fill_range(line);
        let line = filled.as_deref().unwrap_or(line);
        let along = self.with_lanes(line);
        let line = along.as_deref().unwrap_or(line);
        let kept = match self.auto_stretch(line) {
            automation::Stretch::Not => None,
            automation::Stretch::Run(line) => Some(line),
            automation::Stretch::Said(said, refused) => {
                self.answer = Some((said, refused));
                return;
            }
        };
        let line = kept.as_deref().unwrap_or(line);
        if let Err(why) = self.may_run(song, line) {
            self.answer = Some((why, true));
            return;
        }
        // Window commands change this window, not the song.
        if let Some(r) = bl_commands::window_command(line) {
            self.answer = Some(match r {
                Ok(bl_commands::WindowChange::MusicalTyping(on)) => (self.live.set(on), false),
                Ok(bl_commands::WindowChange::MidiInputs) => (self.midi.list(), false),
                Ok(bl_commands::WindowChange::MidiInput { device, on }) => {
                    match self.midi.switch(device, on) {
                        Ok(m) => (m, false),
                        Err(e) => (e, true),
                    }
                }
                Ok(bl_commands::WindowChange::ChordPads {
                    on,
                    sevenths,
                    inversion,
                    octave,
                }) => (self.live.pads_set(on, sevenths, inversion, octave), false),
                Ok(bl_commands::WindowChange::OpenPlugin { track, slot }) => {
                    match self.open_plugin(&track, slot) {
                        Ok(m) => (m, false),
                        Err(e) => (e, true),
                    }
                }
                Ok(bl_commands::WindowChange::LostSettings { track, slot, keep }) => {
                    match self.lost_settings(&track, slot, keep) {
                        Ok(m) => (m, false),
                        Err(e) => (e, true),
                    }
                }
                Ok(bl_commands::WindowChange::StepInput { on, length }) => {
                    self.step_input(on, length)
                }
                Ok(bl_commands::WindowChange::Print) => match self.print_request(song, line) {
                    printing::Answer::Run(line) => return self.run(song, &line, now_ms),
                    printing::Answer::Say(m, refused) => (m, refused),
                },
                Ok(bl_commands::WindowChange::StopPrinting) => self.stop_printing(),
                Ok(bl_commands::WindowChange::HiddenTracks(on)) => self.show_hidden(on),
                Ok(bl_commands::WindowChange::History(on)) => self.show_history(song, on),
                Ok(bl_commands::WindowChange::HistoryAt(to)) => self.history_at(song, &to),
                Ok(bl_commands::WindowChange::HistoryComp(on)) => self.comp_sections(song, on),
                Ok(bl_commands::WindowChange::CompareClose) => self.stop_comparing(),
                Ok(bl_commands::WindowChange::CompareListen(what)) => self.compare_listen(what),
                Ok(bl_commands::WindowChange::CompareMatch(on)) => self.compare_match(on),
                Ok(bl_commands::WindowChange::CompareWithout(what)) => {
                    self.compare_without(song, &what)
                }
                Ok(bl_commands::WindowChange::Explain(topic)) => {
                    // With no topic, it closes, or lists everything.
                    self.explaining = match (topic, &self.explaining) {
                        (Some(t), _) => Some(t),
                        (None, None) => Some(explain::CONTENTS.to_owned()),
                        (None, Some(_)) => None,
                    };
                    let topic = self.explaining.as_deref().unwrap_or_default();
                    let short = bl_explain::card(topic).map(|c| c.short().to_owned());
                    (short.unwrap_or_default(), false)
                }
                Ok(bl_commands::WindowChange::Settings(on)) => {
                    self.settings_open = on.unwrap_or(!self.settings_open);
                    (
                        format!(
                            "Settings {}",
                            if self.settings_open { "open" } else { "closed" }
                        ),
                        false,
                    )
                }
                Ok(bl_commands::WindowChange::Audio(c)) => self.audio_change(c),
                Ok(bl_commands::WindowChange::Budget(units)) => {
                    match units {
                        Some(u) => {
                            self.budget = u as f32;
                            self.budget_set = true;
                        }
                        None => {
                            self.budget =
                                crate::budget::measure(256, f64::from(self.view.sample_rate));
                            self.budget_set = false;
                        }
                    }
                    self.budget_dismissed = false;
                    (
                        format!(
                            "this computer plays about {:.0} units live ({}); this song needs {:.0}",
                            self.budget,
                            if self.budget_set { "set by you" } else { "measured" },
                            self.song_cost()
                        ),
                        false,
                    )
                }
                Ok(bl_commands::WindowChange::LowLatency { on, auto }) => {
                    if let Some(a) = auto {
                        self.low_latency_auto = a;
                    }
                    if on.is_some() || auto.is_none() {
                        self.low_latency = on.unwrap_or(!self.low_latency);
                    }
                    let msg = format!(
                        "low latency mode {}{}",
                        if self.low_latency_now() { "on" } else { "off" },
                        if self.low_latency_auto {
                            " (on by itself while a track is armed)"
                        } else {
                            ""
                        }
                    );
                    (msg, false)
                }
                Ok(bl_commands::WindowChange::SectionRow(on)) => {
                    let row = &mut self.edit.section_row;
                    row.shown = on.unwrap_or(!row.shown);
                    let said = if row.shown { "shown" } else { "hidden" };
                    (format!("the section row is {said}"), false)
                }
                Ok(bl_commands::WindowChange::ShowActions(on)) => self.shown.switch(on),
                Ok(bl_commands::WindowChange::TempoRow(on)) => {
                    let row = &mut self.edit.tempo_row;
                    row.shown = on.unwrap_or(!row.shown);
                    let said = if row.shown { "shown" } else { "hidden" };
                    (format!("the tempo and meter row is {said}"), false)
                }
                Ok(bl_commands::WindowChange::PianoRoll(on)) => {
                    self.roll_open = on.unwrap_or(!self.roll_open);
                    let msg = if self.roll_open {
                        "Piano roll open: click adds, drag moves, drag the end to resize, right-click removes"
                    } else {
                        "Piano roll closed"
                    };
                    (msg.into(), false)
                }
                Ok(bl_commands::WindowChange::Start(on)) => {
                    let on = on.unwrap_or(!self.saved.open);
                    self.saved.show_start(on);
                    (
                        format!("start page {}", if on { "open" } else { "closed" }),
                        false,
                    )
                }
                Ok(bl_commands::WindowChange::NewSong(t)) => self.song_request(SongRequest::New(t)),
                Ok(bl_commands::WindowChange::OpenSong { path, version }) => {
                    self.song_request(SongRequest::Open { path, version })
                }
                Ok(bl_commands::WindowChange::ExportSong { path, replace }) => {
                    self.song_request(SongRequest::Export { path, replace })
                }
                Ok(bl_commands::WindowChange::StopExport) => {
                    self.song_request(SongRequest::StopExport)
                }
                Ok(bl_commands::WindowChange::ForgetSong(p)) => {
                    self.song_request(SongRequest::Forget(p))
                }
                Ok(bl_commands::WindowChange::PreviewPlay(path)) => {
                    let mut found = None;
                    song.with_library(&mut |lib| found = lib.sound(&path).ok().flatten());
                    match self.browser.play(found.unwrap_or_else(|| sound_at(&path))) {
                        Ok(m) => (m, false),
                        Err(e) => (e, true),
                    }
                }
                Ok(bl_commands::WindowChange::PreviewStop) => {
                    self.browser.stop();
                    ("preview stopped".into(), false)
                }
                Ok(bl_commands::WindowChange::PreviewLevel(tenths)) => {
                    self.browser.set_level(f64::from(tenths) / 10.0);
                    (
                        format!("preview at {:.1} dB", self.browser.level_db()),
                        false,
                    )
                }
                Ok(bl_commands::WindowChange::PreviewFollow { key, tempo }) => {
                    let f = &mut self.browser.follow;
                    f.key = key.unwrap_or(f.key);
                    f.tempo = tempo.unwrap_or(f.tempo);
                    let what = match (f.key, f.tempo) {
                        (true, true) => "the song's key and tempo",
                        (true, false) => "the song's key",
                        (false, true) => "the song's tempo",
                        (false, false) => "nothing: sounds play as recorded",
                    };
                    (format!("previews follow {what}"), false)
                }
                Ok(bl_commands::WindowChange::Capture) => {
                    match self.live.capture_line(&self.view.tempo, self.edit.cursor) {
                        Ok(line) => return self.run(song, &line, now_ms),
                        Err(e) => (e, true),
                    }
                }
                Ok(bl_commands::WindowChange::Transport(ask)) => {
                    let (said, refused) = match self.aim(&ask) {
                        Ok(aim) => self.transport.ask(ask, &self.grid(), aim),
                        Err(why) => (why, true),
                    };
                    if refused {
                        self.note = Some(said.clone());
                    }
                    (said, refused)
                }
                Ok(bl_commands::WindowChange::SelectTime { from, to, tracks }) => {
                    match self.select_time(&from, &to, tracks.as_deref()) {
                        Ok(m) => (m, false),
                        Err(e) => (e, true),
                    }
                }
                Ok(bl_commands::WindowChange::SelectNone) => {
                    self.edit.range = None;
                    ("nothing selected".into(), false)
                }
                Ok(bl_commands::WindowChange::Listen { track, take }) => {
                    self.listen(song, &track, take.as_deref())
                }
                Ok(bl_commands::WindowChange::TakeLanes { track, on }) => {
                    self.take_lanes(&track, on)
                }
                Ok(bl_commands::WindowChange::AutoMode { track, mode }) => {
                    self.set_mode(song, &track, mode, now_ms)
                }
                Ok(bl_commands::WindowChange::AutoFollow(on)) => self.follow_clips(on),
                Ok(bl_commands::WindowChange::Snapshot {
                    track,
                    setting,
                    rest,
                }) => match self.snapshot(track.as_deref(), setting.as_deref(), &rest) {
                    Ok(line) => {
                        self.run_now(song, &line, now_ms);
                        if self.answer.as_ref().is_some_and(|a| !a.1) {
                            // A new one starts.
                            self.edit.auto.moved.clear();
                        }
                        return;
                    }
                    Err(e) => (e, true),
                },
                Ok(bl_commands::WindowChange::AutoLanes { track, on }) => {
                    self.auto_lanes(&track, on)
                }
                Err(e) => (e.to_string(), true),
            });
            return;
        }
        // Here it's shown, not listed.
        if let Some(sides) = bl_commands::compare::asked(line) {
            self.answer = Some(match sides {
                Ok([a, b]) => self.compare(song, [&a, &b]),
                Err(e) => (e.to_string(), true),
            });
            return;
        }
        match song.run(line, now_ms) {
            // The library isn't part of the song: nothing to save or rebind.
            Ok(msg) if bl_commands::library::is_library_command(line) => {
                self.answer = Some((msg, false));
                self.browser.stale();
            }
            Ok(msg) if bl_commands::templates::is_store_command(line) => {
                self.answer = Some((msg, false));
                self.saved.stale();
            }
            Ok(msg) => {
                self.answer = Some((msg, false));
                self.see(song);
                self.note_moved(line);
                self.edit.waves.song_changed();
                self.dirty = true;
                if filled.is_some_and(|l| {
                    l.starts_with("range.duplicate") || l.starts_with("auto.duplicate")
                }) {
                    // On to the copy, so doing it again copies again.
                    if let Some(r) = &mut self.edit.range {
                        (r.from, r.to) = (r.to, r.to + (r.to - r.from));
                    }
                }
            }
            Err(e) => self.answer = Some((e, true)),
        }
    }

    /// Play a take in place of what's on its track, or stop doing so.
    fn listen(&mut self, song: &mut dyn Song, track: &str, take: Option<&str>) -> (String, bool) {
        let n = match self.track_called(track) {
            Ok(n) => n,
            Err(e) => return (e, true),
        };
        let (id, name) = (n.id.clone(), n.name.clone());
        let take = match take {
            None => None,
            Some(what) => match bl_commands::find_take(&n.path, &n.takes, what) {
                Ok(t) => Some((t.id.clone(), t.name.clone())),
                Err(e) => return (e.to_string(), true),
            },
        };
        song.listen(&id, take.as_ref().map(|t| &t.0));
        let said = match &take {
            Some((_, take)) => format!("listening to {take} on {name}"),
            None => format!("{name} plays what's on it"),
        };
        let nodes = &mut Arc::make_mut(&mut self.view).nodes;
        if let Some(n) = nodes.iter_mut().find(|n| n.id == id) {
            n.listening = take.map(|t| t.0);
        }
        self.dirty = true;
        (said, false)
    }

    fn take_lanes(&mut self, track: &str, on: Option<bool>) -> (String, bool) {
        let (id, name, takes) = match self.track_called(track) {
            Ok(n) => (n.id.clone(), n.name.clone(), n.takes.len()),
            Err(e) => return (e, true),
        };
        if takes == 0 {
            return (format!("{name} has no takes yet"), true);
        }
        let open = &mut self.edit.take_lanes.open;
        if on.unwrap_or(!open.contains(&id)) {
            open.insert(id);
            (format!("{name}'s takes are open"), false)
        } else {
            open.remove(&id);
            (format!("{name}'s takes are folded"), false)
        }
    }

    fn track_called(&self, what: &str) -> Result<&NodeView, String> {
        let nodes = &self.view.nodes;
        let known = |n: &&NodeView| n.id == what || n.path == what || n.name == what;
        let n = nodes.iter().find(known);
        n.ok_or_else(|| format!("there's no track \"{what}\""))
    }

    /// What Record goes onto: the track or stack typed, else the stack
    /// that's selected, else what's armed.
    fn aim(&self, ask: &bl_commands::TransportAsk) -> Result<crate::transport::Aim, String> {
        let nodes = &self.view.nodes;
        let on = match ask {
            bl_commands::TransportAsk::Record(Some(what)) => {
                let known = |n: &&NodeView| n.id == *what || n.path == *what || n.name == *what;
                let n = nodes.iter().find(known);
                Some(n.ok_or_else(|| format!("there's no track \"{what}\""))?)
            }
            _ => {
                let id = self.edit.selected_track.as_deref();
                let stack = |n: &&NodeView| Some(n.id.as_str()) == id && is_stack(n);
                nodes.iter().find(stack)
            }
        };
        Ok(crate::transport::Aim {
            on: on.map(|n| n.id.clone()),
            recent: self.recent_tracks.clone(),
        })
    }

    /// Keep the tracks selected lately, newest first.
    fn note_selected(&mut self) {
        let Some(id) = &self.edit.selected_track else {
            return;
        };
        if self.recent_tracks.first() != Some(id) {
            let id = id.clone();
            self.recent_tracks.retain(|r| *r != id);
            self.recent_tracks.insert(0, id);
            self.recent_tracks.truncate(RECENT_TRACKS);
        }
    }

    /// `range.*`, `cycle.set` and `punch.set` typed or pressed without
    /// `--from` and `--to`: the time selection's, if there is one.
    fn fill_range(&self, line: &str) -> Option<String> {
        let words = bl_commands::tokenize(line).ok()?;
        let name = bl_commands::find_command(words.first()?)?.name;
        let said = |f: &str| words.iter().any(|w| w == f);
        let place_only = matches!(name, "cycle.set" | "punch.set");
        let stretch = matches!(
            name,
            "auto.cut" | "auto.copy" | "auto.move" | "auto.duplicate" | "auto.fill"
        );
        // Unless it says what else to bring.
        let brings = name == "bring" && !said("--section") && !said("--track");
        let fills =
            place_only || stretch || brings || name == "comp.promote" || name.starts_with("range.");
        if !fills || said("--from") || said("--to") {
            return None;
        }
        let r = self.edit.range.as_ref()?;
        if stretch {
            let map = &self.view.tempo;
            let (from, to) = (map.grain_at(r.from), map.grain_at(r.to));
            return Some(format!("{line} --from {from}g --to {to}g"));
        }
        if r.first == MASTER && !place_only {
            return None; // a stretch of its automation: no track to edit
        }
        if name == "comp.promote" {
            // Only a selection on that very track.
            let on = self.track_called(words.get(1)?).ok()?;
            if r.first != on.id || r.last != on.id {
                return None;
            }
        }
        let mut full = format!("{line} --from {} --to {}", r.from, r.to);
        if name == "comp.promote" {
            return Some(full);
        }
        if !place_only && !said("--tracks") {
            let nodes = &self.view.nodes;
            let place = |id: &str| nodes.iter().position(|n| n.id == id);
            let across = place(&r.first).zip(place(&r.last));
            let across = across.and_then(|(a, b)| nodes.get(a..=b)).unwrap_or(&[]);
            // Hidden ones that show are selected as well: by name.
            full += &if self.edit.show_hidden && across.iter().any(|n| n.away) {
                let ids: Vec<&str> = across.iter().map(|n| n.id.as_str()).collect();
                format!(" --tracks {}", ids.join(","))
            } else {
                format!(" --tracks {}..{}", r.first, r.last)
            };
        }
        Some(full)
    }

    /// `select.range`: places and tracks as typed.
    fn select_time(
        &mut self,
        from: &str,
        to: &str,
        tracks: Option<&str>,
    ) -> Result<String, String> {
        let grid = self.grid();
        let place = |p: &str| {
            bl_commands::song_place(p, &grid)
                .ok_or_else(|| format!("there's no {p} in this song's meter"))
        };
        let (from, to) = (place(from)?, place(to)?);
        if to <= from {
            return Err("a time selection ends after it starts".into());
        }
        let nodes = &self.view.nodes;
        let find = |what: &str| {
            let what = what.trim();
            nodes
                .iter()
                .position(|n| n.id == what || n.path == what || n.name == what)
                .ok_or_else(|| format!("there's no track \"{what}\""))
        };
        // From the first to the last that shows: a hidden one is only chosen
        // by name.
        let shows = |n: &NodeView| !n.away || self.edit.show_hidden;
        let ends = (
            nodes.iter().position(shows).unwrap_or(0),
            nodes.iter().rposition(shows).unwrap_or(0),
        );
        let (a, b) = match tracks {
            _ if nodes.is_empty() => return Err("there are no tracks to select across".into()),
            None => ends,
            Some(t) => match (find(t), t.split_once("..")) {
                (Ok(i), _) => (i, i),
                (Err(_), Some((x, y))) => (find(x)?, find(y)?),
                (Err(_), None) if t.eq_ignore_ascii_case("all") => ends,
                (Err(e), None) => return Err(e),
            },
        };
        let (a, b) = (a.min(b), a.max(b));
        let said = format!(
            "selected {} to {}, {} to {}",
            grid.bar_beat(from),
            grid.bar_beat(to),
            nodes[a].path,
            nodes[b].path
        );
        self.edit.range = Some(edit::TimeRange {
            from,
            to,
            first: nodes[a].id.clone(),
            last: nodes[b].id.clone(),
        });
        self.edit.selected_clip = None;
        Ok(said)
    }

    /// What the engine is doing now, from the shell before each frame;
    /// `None` where there is no engine.
    pub fn set_transport(&mut self, state: Option<transport::State>) {
        self.transport.set(state);
    }

    /// What the page asks of the engine, for the shell after each frame.
    pub fn take_transport_requests(&mut self) -> Vec<transport::Request> {
        self.transport.take()
    }

    /// Something the shell has to say: why it couldn't play, a file it
    /// brought in.
    pub fn say(&mut self, text: &str, refused: bool) {
        self.answer = Some((text.to_owned(), refused));
        self.note = refused.then(|| text.to_owned());
    }

    /// The piano roll window for the selected MIDI clip, with a keyboard
    /// strip and other instrument tracks' notes as ghosts. The wheel
    /// scrolls pitch, Shift+wheel time, Cmd/Ctrl+wheel zooms.
    fn roll_window(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let found = self.edit.selected_clip.as_deref().and_then(|id| {
            self.view.nodes.iter().enumerate().find_map(|(i, n)| {
                let c = n.clips.iter().find(|c| c.id == id)?;
                (n.kind == "instrument_track").then(|| (i, n.name.clone(), c.clone()))
            })
        });
        // Ghosts: notes of other instrument tracks, in this clip's ticks.
        let ghosts: Vec<bl_edit::roll::RollNote> = match &found {
            Some((i, _, c)) => {
                let clock = edit::model(c).note_clock(&self.view.tempo);
                let window = clock.window();
                let (w0, w1) = (window.0 as i64, window.1 as i64);
                let mut g = Vec::new();
                for (j, n) in self.view.nodes.iter().enumerate() {
                    if j == *i || n.kind != "instrument_track" {
                        continue;
                    }
                    for oc in n.clips.iter() {
                        let left = crate::roll::MAX_GHOSTS.saturating_sub(g.len());
                        let theirs = edit::model(oc).note_clock(&self.view.tempo);
                        // As this clip counts, wherever the tempo changes.
                        let here = |t: i64| clock.tick(theirs.frame(t as f64)).round() as i64;
                        let mut notes = crate::roll::notes_of(oc);
                        for n in &mut notes {
                            let end = here(n.end());
                            n.start = here(n.start);
                            n.length = (end - n.start).max(1);
                        }
                        g.extend(bl_edit::roll::ghosts(&notes, 0, w0, w1, left));
                    }
                }
                g
            }
            None => Vec::new(),
        };
        let grid = bl_edit::timing::grid_ticks(self.edit.division);
        let lock = self.view.scale_lock;
        let mut open = true;
        let roll_view = &mut self.roll_view;
        let roll_state = &mut self.roll_state;
        egui::Window::new("Piano roll")
            .open(&mut open)
            .default_size([760.0, 440.0])
            .resizable(true)
            .show(ctx, |ui| {
                let Some((i, name, c)) = &found else {
                    ui.label(
                        RichText::new(
                            "Select a MIDI clip on an instrument track (clip.new makes one).",
                        )
                        .color(t.muted),
                    );
                    return;
                };
                ui.label(
                    RichText::new(format!(
                        "{name} · {} notes · grid {} · click adds, drag moves, drag the end resizes, right-click removes",
                        c.notes.len(),
                        self.edit.division.as_str()
                    ))
                    .color(t.muted),
                );
                let rect = ui.available_rect_before_wrap();
                if rect.width() < crate::roll::KEYS + 20.0 || rect.height() < 40.0 {
                    return;
                }
                // A looped clip's notes are edited in one pass.
                let pass = edit::model(c).note_clock(&self.view.tempo).first_pass();
                let (w0, w1) = (pass.0 as i64, pass.1 as i64);
                let v = roll_view.get_or_insert_with(|| RollView::fit(c, w0, w1, rect));
                if v.clip != c.id {
                    *v = RollView::fit(c, w0, w1, rect);
                }
                if ui.rect_contains_pointer(rect) {
                    let (d, m) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers));
                    if m.command {
                        v.ppt = (v.ppt * (d.y * 0.004).exp()).clamp(1e-4, 4.0);
                    } else if m.shift || d.x != 0.0 {
                        let dx = if m.shift { d.y } else { d.x };
                        v.left = (v.left - (dx / v.ppt) as f64).max(0.0);
                    } else if d.y != 0.0 {
                        let mut a = v.axes(rect);
                        a.scroll(d.y / v.row, rect.height() / v.row);
                        v.top = a.top;
                    }
                }
                let roll = crate::roll::PianoRoll {
                    clip: c,
                    clip_ref: quote(&c.id),
                    axes: v.axes(rect),
                    grid,
                    lock,
                    ghosts: &ghosts,
                    colour: t.track_colour(*i),
                    keyboard: true,
                    window: (w0, w1),
                };
                roll.show(ui, &t, rect, roll_state, out);
                ui.allocate_rect(rect, egui::Sense::hover());
            });
        if !open {
            self.roll_open = false;
        }
    }

    /// `step.input`: on in the selected MIDI clip, off, or a new length.
    fn step_input(&mut self, on: Option<bool>, length: Option<i64>) -> (String, bool) {
        // No on/off: a length alone changes it; nothing at all toggles.
        let on = on.unwrap_or(length.is_some() || !self.live.stepping());
        if !on {
            return (self.live.step_off(), false);
        }
        if self.live.stepping() {
            return match length.and_then(|l| self.live.step_length(l)) {
                Some(msg) => (msg, false),
                None => ("Step input is on".into(), false),
            };
        }
        let found = self.edit.selected_clip.as_deref().and_then(|id| {
            self.view
                .nodes
                .iter()
                .find_map(|n| n.clips.iter().find(|c| c.id == id).map(|c| (n, c)))
        });
        let Some((n, c)) = found else {
            return (
                "Select a MIDI clip first (clip.new makes one on an instrument track)".into(),
                true,
            );
        };
        if n.kind != "instrument_track" {
            return (
                "Step input writes into MIDI clips on instrument tracks".into(),
                true,
            );
        }
        let length = length.unwrap_or(bl_model::TICKS_PER_QUARTER / 4);
        // The edit cursor if it's inside the clip, else the clip's start;
        // on the step grid.
        let at = if (c.start..c.start + c.length).contains(&self.edit.cursor) {
            self.edit.cursor
        } else {
            c.start
        };
        // In a repeat, the same place in the loop.
        let clock = edit::model(c).note_clock(&self.view.tempo);
        // The last digits of a grid line don't put it a step early.
        let ticks = (clock.source_tick(clock.tick(at as f64)) + 1e-3).max(0.0) as i64;
        let ticks = ticks - ticks % length.max(1);
        let (clip, node) = (c.id.clone(), n.id.clone());
        self.edit.selected_track = Some(node.clone());
        (self.live.step_on(clip, node, ticks, length), false)
    }

    /// Window preferences as text (`key=value` lines), for the shell to keep.
    pub fn prefs(&self) -> String {
        let e = &self.edit;
        format!(
            "left={}\nright={}\ncommand={}\nrow_height={}\nkeys={}\nsingle_key={}\ngrid={}\ntempo_row={}\nsection_row={}\n",
            self.panes.left,
            self.panes.right,
            self.panes.command,
            e.row_height,
            e.keymap.preset.as_str(),
            e.keymap.single_key,
            e.division.as_str(),
            e.tempo_row.shown,
            e.section_row.shown
        ) + &format!("keep_fitting={}\nactions={}\n", e.keep_fitting, self.shown.on)
            + &format!(
                "low_latency_auto={}\nfollow={}\n",
                self.low_latency_auto, self.transport.follow
            )
            + &format!(
                "big_song_seen={}\nusage={}\n",
                self.big_song_seen, !self.usage.hidden
            )
            + &format!(
                "browser_width={}\npreview_level={}\npreview_key={}\npreview_tempo={}\n",
                self.browser.width.round(),
                self.browser.level_db(),
                self.browser.follow.key,
                self.browser.follow.tempo
            )
            + &if self.budget_set {
                format!("budget={}\n", self.budget)
            } else {
                String::new()
            }
            + &{
                let mut f: Vec<_> = e.folded.iter().map(String::as_str).collect();
                f.sort();
                format!("folded={}\n", f.join(","))
            }
            + &{
                let mut f: Vec<_> = e.take_lanes.open.iter().map(String::as_str).collect();
                f.sort();
                format!("take_lanes={}\n", f.join(","))
            }
            + &format!(
                "auto_lanes={}\nlanes_follow={}\n",
                self.open_autos(),
                self.edit.lanes_follow
            )
            + &{
                let mut hs: Vec<_> = e.heights.iter().collect();
                hs.sort_by(|a, b| a.0.cmp(b.0));
                hs.iter()
                    .map(|(id, h)| format!("height.{id}={h}\n"))
                    .collect::<String>()
            }
            + &format!("tall={}\n", e.tall)
            + &e.lane_heights.prefs()
    }

    /// Where the window is in this song: the view, zoom, scroll and cursor.
    /// Kept with the song's session, not with the preferences.
    pub fn place(&self) -> String {
        let e = &self.edit;
        format!(
            "tab={}\norigin={}\nzoom={}\nscroll={}\ncursor={}\n",
            if self.tab == View::Mixer {
                "mixer"
            } else {
                "tracks"
            },
            e.timeline.origin,
            e.timeline.samples_per_px,
            e.scroll_y,
            e.cursor
        )
    }

    /// One line of [`App::place`].
    fn apply_place(&mut self, key: &str, value: &str) {
        let number = value.parse::<f64>().ok().filter(|n| n.is_finite());
        let e = &mut self.edit;
        match (key, number) {
            ("tab", _) => {
                self.tab = if value == "mixer" {
                    View::Mixer
                } else {
                    View::Tracks
                }
            }
            ("origin", Some(n)) => {
                e.timeline = bl_edit::Timeline::new(n, e.timeline.samples_per_px);
                e.keep_view();
            }
            ("zoom", Some(n)) => {
                e.timeline = bl_edit::Timeline::new(e.timeline.origin, n);
                e.keep_view();
            }
            ("scroll", Some(n)) => e.scroll_y = n.clamp(0.0, 1e7) as f32,
            ("cursor", Some(n)) => e.cursor = n.clamp(0.0, 1e15) as i64,
            _ => {}
        }
    }

    /// Apply saved preferences; anything unknown or damaged is skipped.
    pub fn apply_prefs(&mut self, text: &str) {
        for line in text.lines().take(64 + 2 * edit::MAX_HEIGHTS) {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let flag = v.trim().parse::<bool>().ok();
            match (k.trim(), flag) {
                ("left", Some(b)) => self.panes.left = b,
                ("right", Some(b)) => self.panes.right = b,
                ("command", Some(b)) => self.panes.command = b,
                ("single_key", Some(b)) => self.edit.keymap.single_key = b,
                ("keep_fitting", Some(b)) => self.edit.keep_fitting = b,
                ("low_latency_auto", Some(b)) => self.low_latency_auto = b,
                ("actions", Some(b)) => self.shown.on = b,
                ("follow", Some(b)) => self.transport.follow = b,
                ("big_song_seen", Some(b)) => self.big_song_seen = b,
                ("usage", Some(b)) => self.usage.hidden = !b,
                ("preview_key", Some(b)) => self.browser.follow.key = b,
                ("preview_tempo", Some(b)) => self.browser.follow.tempo = b,
                ("preview_level", _) => {
                    if let Ok(db) = v.trim().parse::<f64>() {
                        self.browser.set_level(db);
                    }
                }
                ("browser_width", _) => {
                    if let Some(w) = v.trim().parse::<f32>().ok().filter(|w| w.is_finite()) {
                        self.browser.width =
                            w.clamp(crate::browser::WIDTH_MIN, crate::browser::WIDTH_MAX);
                    }
                }
                ("budget", _) => {
                    if let Some(u) = v
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|u| u.is_finite() && (16.0..=1.0e6).contains(u))
                    {
                        self.budget = u;
                        self.budget_set = true;
                    }
                }
                ("lanes_follow", Some(b)) => self.edit.lanes_follow = b,
                ("folded", _) => self.edit.folded = ids(v),
                ("take_lanes", _) => self.edit.take_lanes.open = ids(v),
                ("auto_lanes", _) => {
                    let mut open = ids(v);
                    if open.remove("master") {
                        open.insert(MASTER.into());
                    }
                    self.edit.auto.open = open;
                }
                (k, _) if k.starts_with("height.") => {
                    let id = &k["height.".len()..];
                    if let Ok(h) = v.trim().parse::<f32>() {
                        // As kept: before the zoom, which comes in a line
                        // of its own.
                        if h.is_finite() && !id.is_empty() && id.len() <= 64 {
                            self.edit.keep_height(id, h);
                        }
                    }
                }
                ("row_height", _) => {
                    if let Ok(h) = v.trim().parse::<f32>() {
                        if h.is_finite() {
                            self.edit.row_height = crate::heights::kept(h);
                        }
                    }
                }
                ("tall", _) => {
                    let fitting = self.edit.keep_fitting;
                    self.edit.set_tall(v.trim().parse().unwrap_or(1.0));
                    self.edit.keep_fitting = fitting;
                }
                ("lane_height", _) => self.edit.lane_heights.apply(v),
                ("section_row", _) => {
                    self.edit.section_row.shown = v.trim().parse().unwrap_or(true);
                }
                ("tempo_row", _) => {
                    self.edit.tempo_row.shown = v.trim().parse().unwrap_or(true);
                }
                ("keys", _) => {
                    if let Some(p) = bl_edit::Preset::parse(v) {
                        self.edit.keymap.preset = p;
                    }
                }
                ("grid", _) => {
                    if let Some(d) = bl_edit::Division::parse(v) {
                        self.edit.division = d;
                    }
                }
                (k @ ("tab" | "origin" | "zoom" | "scroll" | "cursor"), _) => {
                    self.apply_place(k, v.trim());
                }
                _ => {}
            }
        }
    }

    /// The instrument track live MIDI plays now: the selected track, if it
    /// is one and listens to MIDI.
    pub fn listen_node(&self) -> Option<String> {
        let sel = self.edit.selected_track.as_deref()?;
        let midi = bl_model::Input::Midi.to_string();
        self.view
            .nodes
            .iter()
            .find(|n| n.id == sel && n.kind == "instrument_track" && n.input == midi)
            .map(|n| n.id.clone())
    }

    /// The song changed outside the GUI (recording, the CLI, undo in the app).
    pub fn refresh(&mut self, song: &dyn Song) {
        self.see(song);
        self.edit.waves.song_changed();
    }

    /// Draw one frame of `song`. `now_ms` stamps any command the frame runs.
    pub fn ui(&mut self, root: &mut egui::Ui, now_ms: i64, song: &mut dyn Song) {
        let ctx = &root.ctx().clone();
        self.now_ms = now_ms;
        if !self.installed {
            self.theme.install(ctx);
            self.installed = true;
        }
        crate::knob::watch_wheel(ctx);
        self.note_selected();
        self.see_hands(song);
        self.fader_hits.clear();
        self.head_faders.clear();
        self.strip_hits.clear();
        self.width = ctx.content_rect().width();
        let mut commands: Vec<String> = std::mem::take(&mut self.menu_lines);
        let before = self.prefs();
        self.live
            .frame(ctx, &self.view, self.edit.selected_track.as_deref());
        commands.extend(self.live.take_commands());
        self.shortcuts(ctx, &mut commands);
        self.edit.pointer = None;
        self.saved_frame(ctx, song, now_ms);
        let now = ctx.input(|i| i.time);
        self.browser.cursor = self.edit.cursor;
        let playing = self.transport.playing();
        self.browser.playhead = playing.then(|| self.transport.position());
        self.browser.follow_song(&self.view, now);
        let start = self.saved.open;
        // Room beside the song again: the pane goes back there.
        if self.width >= LEFT.max(self.browser.width) + 480.0 {
            self.pane_over = None;
        }
        let over = self.pane_over.filter(|_| !start);
        let (left_shown, right_shown) = if start {
            (false, false)
        } else {
            self.sides(self.width)
        };
        if (right_shown || over == Some(true))
            && self.right == Right::Loops
            && self.browser.wants_library(&self.view, now)
        {
            let (browser, view) = (&mut self.browser, &self.view);
            song.with_library(&mut |lib| browser.ask(lib, view, now));
        }

        egui::Panel::top("transport")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(self.theme.raise)
                    .inner_margin(vec2(self.theme.gap(2), 4.0)),
            )
            .show(root, |ui| self.top_bar(ui, &mut commands));
        // A window too short for both keeps the song, not the command bar.
        let tall = ctx.content_rect().height() >= 260.0;
        if self.panes.command && tall {
            egui::Panel::bottom("command")
                .frame(
                    egui::Frame::new()
                        .fill(self.theme.bg)
                        .inner_margin(self.theme.gap(1)),
                )
                .show(root, |ui| self.command_bar(ui, &mut commands));
        }
        if self.live.pads().is_some() {
            let t = self.theme.clone();
            egui::Panel::bottom("pads")
                .frame(egui::Frame::new().fill(t.bg).inner_margin(t.gap(1)))
                .show(root, |ui| self.live.pad_strip(ui, &t, &self.view));
        }
        // A window lower than this has no room for them beside the song.
        if self.live.on() && ctx.content_rect().height() >= 420.0 {
            let t = self.theme.clone();
            egui::Panel::bottom("keys")
                .frame(egui::Frame::new().fill(t.panel).inner_margin(t.gap(1)))
                .show(root, |ui| self.live.key_strip(ui, &t));
        }
        let side = egui::Frame::new()
            .fill(self.theme.bg)
            .inner_margin(self.theme.gap(1));
        // Narrow windows fold a side pane so the edit window keeps room.
        if left_shown {
            egui::Panel::left("left")
                .exact_size(LEFT)
                .frame(side)
                .show(root, |ui| self.left_panel(ui, &mut commands));
        }
        if right_shown {
            let r = egui::Panel::right("right")
                .resizable(true)
                .default_size(self.browser.width)
                .size_range(crate::browser::WIDTH_MIN..=crate::browser::WIDTH_MAX)
                .frame(side)
                .show(root, |ui| self.right_panel(ui, &mut commands));
            // Kept with the preferences once the edge is let go.
            if !ctx.input(|i| i.pointer.any_down()) {
                self.browser.width = r
                    .response
                    .rect
                    .width()
                    .clamp(crate::browser::WIDTH_MIN, crate::browser::WIDTH_MAX);
            }
        }
        let middle = egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(self.theme.panel)
                    .inner_margin(self.theme.gap(1)),
            )
            .show(root, |ui| match self.tab {
                _ if start => self.start_page(ui, now_ms, &mut commands),
                _ if over == Some(false) => self.left_panel(ui, &mut commands),
                _ if over == Some(true) => self.right_panel(ui, &mut commands),
                View::Tracks => self.tracks(ui, &mut commands),
                View::Mixer => self.mixer(ui, &mut commands),
            })
            .response
            .rect;
        let t = self.theme.clone();
        self.edit.cheat_sheet_window(ctx, &t);
        self.naming_window(ctx, &mut commands);
        if self.tab == View::Tracks && !start {
            let (browser, rows) = (&mut self.browser, &self.edit.rows);
            browser.drag(ctx, &t, &self.view, &self.edit, rows, &mut commands);
        }
        if self.roll_open {
            self.roll_window(ctx, &mut commands);
        }
        if self.settings_open {
            self.settings_window(ctx, &mut commands);
        }
        if let Some(topic) = self.explaining.take() {
            let hear = self.hear_line(&topic);
            self.explaining = explain::window(ctx, &t, &topic, hear, &mut commands);
        }
        if self.prefs() != before {
            self.prefs_dirty = true;
        }
        // Let go where there's nowhere to put it.
        if !ctx.input(|i| i.pointer.any_down()) {
            self.order = None;
        }
        // A fader or knob that went while it was held isn't held any more.
        if !(self.dragging.is_empty() && self.turning.is_empty()) {
            let held = ctx.dragged_id().and_then(|id| ctx.read_response(id));
            if held.is_none() {
                self.dragging.clear();
                self.turning.clear();
            }
        }

        for c in self.follow_hands(ctx, song, commands, now_ms) {
            self.run(song, &c, now_ms);
        }
        // A new one is chosen, and scrolled to.
        if let Some(name) = self.new_track.take_if(|_| self.menu_lines.is_empty()) {
            if let Some(n) = self.view.nodes.iter().rfind(|n| n.name == name) {
                self.edit.selected_track = Some(n.id.clone());
                self.edit.show_track = Some(n.id.clone());
            }
        }
        // A track moved by key is scrolled to once it's where it goes.
        if let Some(id) = self.edit.show_track.take() {
            self.edit.reveal_now = Some(id);
            ctx.request_repaint();
        }
        self.bring_in(song, now_ms);
        self.say_what_is_new(ctx, song);
        self.follow_history(ctx, song);
        // Last, so what this frame did is in it.
        self.shown.show(ctx, &t, middle);
    }

    /// What the last command said, and whether it was an error.
    pub fn answer(&self) -> Option<&(String, bool)> {
        self.answer.as_ref()
    }

    /// The explainer card that's open, if any.
    pub fn explaining(&self) -> Option<&str> {
        self.explaining.as_deref()
    }

    /// Keys go through the keymap (bl-edit): Backline's own, editor-first
    /// or arranger-first, with single-key mode. Cmd/Ctrl+1 and +2 switch views.
    fn shortcuts(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        if self.order.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            // The track that's held goes back.
            self.order = None;
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let presses: Vec<(egui::Key, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } if !*repeat
                        || matches!(
                            key,
                            egui::Key::ArrowLeft
                                | egui::Key::ArrowRight
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                        ) =>
                    {
                        Some((*key, *modifiers))
                    }
                    // A window says these by themselves, not as keys.
                    egui::Event::Copy => Some((egui::Key::C, egui::Modifiers::COMMAND)),
                    egui::Event::Cut => Some((egui::Key::X, egui::Modifiers::COMMAND)),
                    egui::Event::Paste(_) => Some((egui::Key::V, egui::Modifiers::COMMAND)),
                    _ => None,
                })
                .collect()
        });
        for (key, m) in presses {
            if self.live.takes(key, m) {
                continue;
            }
            if self.saved.open {
                // The song's keys rest while the page covers it.
                if m.is_none() {
                    self.saved.key(key, out);
                }
                continue;
            }
            if m.is_none() && self.browser.key(key, &self.view, &self.edit, out) {
                continue;
            }
            if m.alt && m.shift && !m.command && key == egui::Key::F {
                // Fit every track to the window, and keep them fitting.
                self.edit.fit_now = true;
                self.edit.keep_fitting = !self.edit.keep_fitting;
                continue;
            }
            if m.command && key == egui::Key::Num1 {
                self.tab = View::Tracks;
                continue;
            }
            if m.command && key == egui::Key::Num2 {
                self.tab = View::Mixer;
                continue;
            }
            let chord = bl_edit::Chord {
                key: edit::key_name(key),
                cmd: m.command,
                shift: m.shift,
                alt: m.alt,
            };
            if key == egui::Key::Escape && self.explaining.is_none() && self.edit.range.is_some() {
                out.push("select.clear".into());
                continue;
            }
            if key == egui::Key::Escape && self.explaining.is_some() {
                self.explaining = None;
                continue;
            }
            // ? over a control explains it; anywhere else it shows the keys.
            if self.edit.keymap.action(chord) == Some(bl_edit::Action::CheatSheet) {
                if let Some(topic) = explain::over(ctx) {
                    out.push(if self.explaining.as_ref() == Some(&topic) {
                        "explain".into()
                    } else {
                        format!("explain {topic}")
                    });
                    continue;
                }
            }
            let had = out.len();
            let note = self.edit.key(chord, &self.view, out);
            if self.shown.on {
                let label = chord.label(ctx.os().is_mac());
                let action = self.edit.keymap.action(chord);
                match action.filter(|_| out.len() == had && note.is_none()) {
                    // It only changed what's seen, so there's no command.
                    Some(a) => self.shown.add(&a.describe(), &label),
                    None => self.shown.pressed(&out[had..], label),
                }
            }
            if note.is_some() {
                self.note = note;
            }
        }
    }

    /// The edit window: toolbar, then the ruler and one row per track.
    fn tracks(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let view = self.view.clone();
        self.edit.settle(&view, self.transport.state());
        self.edit.toolbar(ui, &t, &view, out);
        self.history_lane(ui, self.now_ms, out);
        self.edit.rows.clear();
        ui.add_space(t.gap(0));
        // Never wider than the middle pane, however wide its contents ask to be.
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        ui.allocate_rect(area, Sense::hover());
        if view.nodes.is_empty() {
            ui.painter().text(
                area.center() - vec2(0.0, 24.0),
                Align2::CENTER_CENTER,
                "No tracks yet. Add one, or drop audio files here.",
                FontId::proportional(t.size(2)),
                t.muted,
            );
            let room = Rect::from_center_size(area.center() + vec2(0.0, 8.0), vec2(60.0, 24.0));
            self.add_track_button(ui, &t, room);
            return;
        }
        // The master bus is pinned under the tracks, always in view, with a
        // lane for its automation (M3).
        let master_h = 40.0;
        let kind = crate::heights::LaneKind::Auto;
        let room = (area.height() * 0.4).max(kind.standard());
        let under = self.edit.lanes_height(&view.master, kind).min(room);
        let bottom = area.with_min_y(area.bottom() - master_h - under);
        let (master, under) = bottom.split_top_bottom_at_y(bottom.top() + master_h);
        let area = Rect::from_min_max(area.min, egui::pos2(area.right(), master.top() - 1.0));
        let shown = self.edit.shown_rows(&view);
        self.edit.window_height = (area.height() - self.edit.ruler).max(0.0);
        if self.edit.keep_fitting || std::mem::take(&mut self.edit.fit_now) {
            self.edit.fit_rows(&view, &shown);
        }
        // Headers give way in a narrow window, so there's always song to see.
        let header_w = edit::HEADER.min(area.width() * 0.5).max(0.0);
        let lanes_left = area.left() + header_w;
        let over = ui.rect_contains_pointer(area);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        self.edit.pointer = pointer.filter(|p| over && area.contains(*p));
        edit::wheel(ui, &view, &mut self.edit, area, lanes_left);
        let body = Rect::from_min_max(
            egui::pos2(area.left(), area.top() + self.edit.ruler),
            area.max,
        );
        self.scroll_with_track(ui, body);
        if let Some(id) = self.edit.reveal_now.take() {
            self.edit.reveal(&view, &shown, &id);
        }
        self.edit.keep_scroll(&view, &shown);
        let crate::take_lanes::Placed {
            rows,
            lanes: takes,
            mut autos,
        } = crate::take_lanes::place(&view, &mut self.edit, &shown, area, body);
        let lanes = Rect::from_min_max(egui::pos2(lanes_left, area.top()), area.max);
        if !self.edit.busy() && self.order.is_none() {
            // Not under someone's hand.
            let width = f64::from(lanes.width());
            self.transport.follow_in(&mut self.edit.timeline, width);
        }
        edit::lanes(ui, &t, &view, &mut self.edit, &rows, lanes, out);
        for (i, r) in rows
            .iter()
            .filter(|(i, _)| view.nodes[*i].listening.is_some())
        {
            let lane = Rect::from_x_y_ranges(lanes.x_range(), r.y_range()).intersect(body);
            crate::take_lanes::listening(ui, &t, &view.nodes[*i], lane, out);
        }
        let heads = Rect::from_min_max(body.min, egui::pos2(lanes_left - 1.0, body.bottom()));
        let panes = [heads, body.with_min_x(lanes_left)];
        crate::take_lanes::show(ui, &t, &view, &mut self.edit, takes, panes, out);
        let traced = crate::auto_lanes::begin(&self.edit);
        crate::auto_lanes::show(ui, &t, &view, &mut self.edit, &autos, panes, out);
        self.master_lanes(ui, &view, under, lanes_left, &mut autos, out);
        crate::auto_lanes::finish(ui, &mut self.edit, autos, traced);
        crate::compared::draw(ui, &t, &view, &self.edit, &rows, lanes);
        edit::marks(ui, &t, &view, &self.edit, &rows, lanes);
        self.edit.rows = rows
            .iter()
            .map(|(i, r)| (view.nodes[*i].id.clone(), *r))
            .collect();

        // Headers.
        let g = ui.painter_at(Rect::from_min_max(
            area.min,
            egui::pos2(lanes_left, area.bottom()),
        ));
        g.rect_filled(
            Rect::from_min_size(area.min, vec2(header_w, self.edit.ruler)),
            CornerRadius::ZERO,
            t.raise,
        );
        // The corner over the headers: the zoom controls, and how many
        // tracks there are where there's room to say so.
        let corner = Rect::from_min_max(
            area.min,
            egui::pos2(lanes_left - 4.0, area.top() + self.edit.ruler),
        );
        let mut left = corner.with_max_x(corner.right() - crate::zoom::WIDE - 4.0);
        if view.nodes.iter().any(|n| n.away) {
            let at = left.with_min_x(left.right() - 64.0).shrink2(vec2(0.0, 1.0));
            left.max.x = at.left() - 4.0;
            if self.hidden_count(ui, &t, at) {
                out.push("tracks.hidden".into());
            }
        }
        let shown = |n: &&NodeView| !is_stack(n) && (self.edit.show_hidden || !n.away);
        let count = view.nodes.iter().filter(shown).count();
        let set = |words: String| g.layout_no_wrap(words, FontId::proportional(t.size(0)), t.muted);
        left.min.x += 4.0;
        left.min.x = self.add_track_button(ui, &t, left) + 6.0;
        let words = [format!("{count} tracks"), count.to_string()].map(set);
        if let Some(w) = words.into_iter().find(|w| w.size().x <= left.width()) {
            let at = egui::pos2(left.left(), corner.center().y - w.size().y / 2.0);
            g.galley(at, w, t.muted);
        }
        crate::zoom::corner(ui, &t, &view, &mut self.edit, corner);
        for &(i, row) in &rows {
            let n = &view.nodes[i];
            let header = Rect::from_min_max(row.min, egui::pos2(lanes_left - 1.0, row.bottom()));
            let selected = self.edit.selected_track.as_deref() == Some(n.id.as_str());
            let mut clip_to = header.intersect(body);
            clip_to.max.x = lanes_left;
            ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
                ui.set_clip_rect(clip_to);
                let p = ui.painter();
                p.rect_filled(
                    header,
                    CornerRadius::ZERO,
                    if selected { t.raise } else { t.panel },
                );
                p.line_segment(
                    [header.left_bottom(), header.right_bottom()],
                    Stroke::new(1.0, t.line),
                );
                // Track colour as a chip (BL-MON-02); the accent marks selection.
                p.rect_filled(
                    Rect::from_min_size(
                        header.min + vec2(0.0, 2.0),
                        vec2(4.0, header.height() - 4.0),
                    ),
                    CornerRadius::same(2),
                    t.track_colour(i),
                );
                if selected {
                    p.rect_filled(
                        Rect::from_min_size(
                            header.min + vec2(5.0, 2.0),
                            vec2(2.0, header.height() - 4.0),
                        ),
                        CornerRadius::ZERO,
                        t.accent,
                    );
                }
                let r = ui.interact(
                    header,
                    ui.scope_id().with(("header", &n.id)),
                    Sense::click_and_drag(),
                );
                self.pick_up(&r, n);
                // Drag the bottom edge to size this track; it snaps to the
                // standard heights; double-click goes back to the shared one.
                let id = ui.scope_id().with(("height", &n.id));
                let hint =
                    "Drag to size this track (snaps to standard heights); double-click to reset";
                let e = crate::heights::edge(ui, header, id, hint);
                if e.dragged() {
                    let h = self.edit.height_of(&n.id) + e.drag_delta().y;
                    self.edit.drag_height(&n.id, h);
                }
                if e.drag_stopped() {
                    let h = self.edit.height_of(&n.id);
                    self.edit.set_height(&n.id, h);
                }
                if e.double_clicked() {
                    self.edit.heights.remove(&n.id);
                }
                {
                    let p = quote(&n.path);
                    r.context_menu(|ui| {
                        printing::menu(ui, &view, n, out);
                        if ui
                            .button(if n.active { "Turn off" } else { "Turn on" })
                            .clicked()
                        {
                            out.push(format!(
                                "track.active {p} {}",
                                if n.active { "off" } else { "on" }
                            ));
                            ui.close();
                        }
                        if n.takes_lanes() {
                            ui.menu_button("Automate", |ui| {
                                crate::auto_lanes::settings_menu(ui, &mut self.edit.auto, n, out);
                            });
                        }
                    });
                }
                // Frozen or hidden: a word, not colour alone (BL-ENC-01).
                let word = match (n.frozen, n.away) {
                    (1, _) => "FROZEN",
                    (2.., _) => "FROZEN · EDITED",
                    (0, true) => "HIDDEN",
                    (0, false) => "",
                };
                if !word.is_empty() {
                    ui.painter().text(
                        egui::pos2(header.right() - 8.0, header.bottom() - 4.0),
                        Align2::RIGHT_BOTTOM,
                        word,
                        FontId::monospace(t.size(0) - 2.0),
                        if n.frozen == 1 { t.accent } else { t.muted },
                    );
                }
                if r.clicked() {
                    self.edit.selected_track = Some(n.id.clone());
                }
                r.explains_when_asked("edit.order");
                let inner = header.shrink2(vec2(6.0, 0.0));
                let indent = 4.0 + n.depth as f32 * 12.0;
                // Stacks fold like Logic's: the triangle folds this one,
                // Alt-click folds or opens every stack.
                let stack = n.kind.ends_with("_stack");
                if stack {
                    let folded = self.edit.folded.contains(&n.id);
                    let tri = Rect::from_center_size(
                        egui::pos2(
                            inner.left() + indent + 4.0,
                            header.top() + 20.0_f32.min(header.height() / 2.0),
                        ),
                        vec2(14.0, 14.0),
                    );
                    let tr = ui
                        .interact(tri, ui.scope_id().with(("fold", &n.id)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Fold or open this stack; Alt-click for every stack")
                        .explains("mixer.stack");
                    ui.painter().text(
                        tri.center(),
                        Align2::CENTER_CENTER,
                        if folded { "▸" } else { "▾" },
                        FontId::proportional(t.size(0)),
                        if tr.hovered() { t.text } else { t.muted },
                    );
                    if tr.clicked() {
                        let alt = ui.input(|i| i.modifiers.alt);
                        if alt {
                            let stacks = view
                                .nodes
                                .iter()
                                .filter(|m| m.kind.ends_with("_stack"))
                                .map(|m| m.id.clone());
                            if folded {
                                self.edit.folded.clear();
                            } else {
                                self.edit.folded.extend(stacks);
                            }
                        } else if folded {
                            self.edit.folded.remove(&n.id);
                        } else {
                            self.edit.folded.insert(n.id.clone());
                        }
                    }
                }
                let indent = if stack { indent + 14.0 } else { indent };
                let inner = Rect::from_min_max(inner.min + vec2(indent, 0.0), inner.max);
                // A summing stack is a bus: its children mix into its strip.
                // Not where it would run into the name.
                let tight = header.height() < 40.0;
                if n.kind == "summing_stack" && !tight {
                    ui.painter().text(
                        egui::pos2(inner.left(), header.bottom() - 4.0),
                        Align2::LEFT_BOTTOM,
                        "BUS",
                        FontId::monospace(t.size(0) - 2.0),
                        t.muted,
                    );
                }
                // How many takes it has: opens and folds their lanes.
                let mut under = inner.left();
                let short = header.height() <= 34.0;
                let counts =
                    !n.takes.is_empty() || !n.lanes.is_empty() || self.edit.auto.is_open(n);
                if counts && !short {
                    let line = Rect::from_min_max(
                        egui::pos2(inner.left(), header.bottom() - 20.0),
                        egui::pos2(inner.right(), header.bottom() - 2.0),
                    );
                    let made = ui.scope_builder(egui::UiBuilder::new().max_rect(line), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            crate::take_lanes::count(
                                ui,
                                &t,
                                &view,
                                &mut self.edit.take_lanes,
                                n,
                                false,
                            );
                            crate::auto_lanes::count(ui, &t, &view, &mut self.edit.auto, n);
                        });
                    });
                    under = made.response.rect.right() + 8.0;
                }
                // An instrument track: what plays its notes (UX fix 7);
                // its record button records MIDI.
                if n.kind == "instrument_track" && !tight {
                    let what = n
                        .instrument
                        .as_ref()
                        .map_or("no instrument", |i| i.name.as_str());
                    let mut room = header;
                    room.set_right(header.right() - 8.0 - SWITCHES);
                    ui.painter()
                        .with_clip_rect(room.intersect(ui.clip_rect()))
                        .text(
                            egui::pos2(under, header.bottom() - 4.0),
                            Align2::LEFT_BOTTOM,
                            format!("INST {}", what.chars().take(24).collect::<String>()),
                            FontId::monospace(t.size(0) - 2.0),
                            t.muted,
                        );
                }
                self.header_level(ui, n, header, out);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(Rect::from_center_size(
                        egui::pos2(
                            inner.center().x,
                            header.top() + 20.0_f32.min(header.height() / 2.0),
                        ),
                        vec2(inner.width(), 24.0),
                    )),
                    |ui| {
                        ui.horizontal(|ui| {
                            let name = RichText::new(&n.name).color(if !n.on {
                                t.muted.gamma_multiply(0.5) // off: dimmed (§2m)
                            } else if selected {
                                t.text
                            } else {
                                t.muted
                            });
                            // The buttons first, so a long name is cut short
                            // rather than running under them.
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let below = header.height() >= 54.0;
                                self.header_switches(ui, n, below, out);
                                if short {
                                    crate::auto_lanes::count(ui, &t, &view, &mut self.edit.auto, n);
                                    crate::take_lanes::count(
                                        ui,
                                        &t,
                                        &view,
                                        &mut self.edit.take_lanes,
                                        n,
                                        true,
                                    );
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    // Not selectable: a selectable label takes the
                                    // click, and the header wouldn't select (UX fix 8).
                                    ui.add(
                                        egui::Label::new(if is_stack(n) {
                                            name.strong()
                                        } else {
                                            name
                                        })
                                        .truncate()
                                        .selectable(false),
                                    )
                                    .on_hover_text(&n.path);
                                });
                            });
                        });
                    },
                );
            });
        }
        let ends = rows.iter().skip(1).map(|r| r.1.top());
        let held: Vec<crate::order::Row> = rows
            .iter()
            .zip(ends.chain([f32::INFINITY]))
            .map(|(&(node, r), next)| crate::order::Row {
                node,
                from: r.top(),
                to: next.min(r.top() + self.edit.whole_height(&view.nodes[node])),
            })
            .collect();
        self.carry(
            ui,
            &view,
            &held,
            body,
            moving::Along::Down { split: lanes_left },
            out,
        );
        {
            let g = ui.painter_at(master);
            g.rect_filled(master, CornerRadius::ZERO, t.raise);
            g.line_segment(
                [master.left_top(), master.right_top()],
                Stroke::new(1.0, t.line),
            );
            g.text(
                egui::pos2(master.left() + 12.0, master.center().y),
                Align2::LEFT_CENTER,
                "Master",
                FontId::proportional(t.size(2)),
                t.text,
            );
            let count = Rect::from_min_max(
                egui::pos2(master.left() + 76.0, master.top()),
                egui::pos2(lanes_left - 6.0, master.bottom()),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(count), |ui| {
                ui.set_clip_rect(count);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    crate::auto_lanes::count(ui, &t, &view, &mut self.edit.auto, &view.master);
                });
            });
            let head = Rect::from_min_max(master.min, egui::pos2(count.left(), master.bottom()));
            let r = ui.interact(head, ui.scope_id().with("master header"), Sense::click());
            if r.clicked() {
                self.edit.selected_track = Some(MASTER.into());
            }
            r.explains("automation.lanes").context_menu(|ui| {
                ui.menu_button("Automate", |ui| {
                    let auto = &mut self.edit.auto;
                    crate::auto_lanes::settings_menu(ui, auto, &view.master, out);
                });
            });
            // The master's volume lane (UX fix 13): its level drawn as a line
            // on the fader's scale: where it is now, its lane moving it or not.
            let lane = Rect::from_min_max(
                egui::pos2(lanes_left, master.top() + 4.0),
                egui::pos2(master.right() - 4.0, master.bottom() - 4.0),
            );
            if lane.width() > 20.0 && lane.height() > 6.0 {
                let moved = self.moved_to(&view.master, &bl_model::LaneTarget::Fader);
                let db = moved.unwrap_or(view.master_fader_db);
                let pos = crate::taper::db_to_pos(if db <= -144.0 { f64::NEG_INFINITY } else { db })
                    as f32;
                let y = lane.bottom() - pos * lane.height();
                let zero = lane.bottom() - crate::taper::db_to_pos(0.0) as f32 * lane.height();
                g.line_segment(
                    [
                        egui::pos2(lane.left(), zero),
                        egui::pos2(lane.right(), zero),
                    ],
                    Stroke::new(1.0, t.line),
                );
                g.line_segment(
                    [egui::pos2(lane.left(), y), egui::pos2(lane.right(), y)],
                    Stroke::new(2.0, t.accent),
                );
                let mono = if self.view.master_mono {
                    " · ● mono check on"
                } else {
                    ""
                };
                // Above the line, or below it where it would be cut off.
                let (at, align) = if y - 3.0 - t.size(0) * 1.3 >= lane.top() {
                    (y - 3.0, Align2::LEFT_BOTTOM)
                } else {
                    (y + 3.0, Align2::LEFT_TOP)
                };
                g.text(
                    egui::pos2(lane.left() + 8.0, at),
                    align,
                    format!("Volume {} dB{mono}", db_text(db)),
                    FontId::proportional(t.size(0)),
                    t.muted,
                );
            }
        }
        // Once is enough: not over the tracks as well while the command bar
        // is there to say it.
        let bar = self.panes.command && ui.ctx().content_rect().height() >= 260.0;
        let said = self.answer.as_ref().filter(|_| bar).map(|a| &a.0);
        let note = self.note.as_ref().or(self.edit.note.as_ref());
        if let Some(note) = note.filter(|n| Some(*n) != said) {
            ui.painter().text(
                egui::pos2(area.right() - 8.0, area.bottom() - 6.0),
                Align2::RIGHT_BOTTOM,
                note,
                FontId::proportional(t.size(1)),
                t.muted,
            );
        }
    }

    /// A pan knob for a track: drawn by its pan mode (right-click to change).
    fn pan_knob(&mut self, ui: &mut egui::Ui, n: &NodeView, size: f32, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let mode = self.pan_modes.get(&n.id).copied().unwrap_or_default();
        let target = bl_model::LaneTarget::Pan;
        let stands = self.moved_to(n, &target).unwrap_or(n.pan);
        let mut v = self.turning.get(&n.id).map_or(stands, |d| d.1);
        let spec = Spec {
            min: -1.0,
            max: 1.0,
            default: 0.0,
            look: Look::Pan(mode),
            name: &format!("{} pan", n.name),
            text: None,
        };
        let id = ui.scope_id().with(("pan", &n.id));
        let mut k = knob(ui, &t, id, &mut v, &spec, size);
        k.response = k.response.explains("mixer.pan");
        if k.response.dragged() {
            self.turning.insert(n.id.clone(), (id, v));
            hands::on(ui, n, &target, v, stands);
        } else if self.turning.get(&n.id).is_some_and(|d| d.0 == id) {
            self.turning.remove(&n.id);
        }
        if k.committed {
            out.push(format!("pan.set {} {:.2}", quote(&n.path), v));
        }
        k.response.context_menu(|ui| {
            if n.takes_lanes() {
                Self::automate_menu(ui, n, &target, out);
                ui.separator();
            }
            ui.label(RichText::new("Pan mode").size(t.size(0)).color(t.muted));
            for m in PanMode::ALL {
                if ui.selectable_label(mode == m, m.name()).clicked() {
                    self.pan_modes.insert(n.id.clone(), m);
                    ui.close();
                }
            }
            ui.label(
                RichText::new("Width, dual and binaural sound arrive with the mixer (M3).")
                    .size(t.size(0))
                    .color(t.muted),
            );
        });
    }

    /// Busses this node may feed: every bus but itself (the model refuses loops).
    fn busses_for(&self, n: &NodeView) -> Vec<(String, String, String)> {
        self.view
            .nodes
            .iter()
            .filter(|b| b.is_bus && b.id != n.id)
            .map(|b| (b.id.clone(), b.name.clone(), b.path.clone()))
            .collect()
    }

    /// A name for a new aux bus that isn't taken yet.
    fn new_bus_name(&self) -> String {
        (1..)
            .map(|i| format!("Bus {i}"))
            .find(|name| !self.view.nodes.iter().any(|n| &n.name == name))
            .unwrap_or_else(|| "Bus".into())
    }

    /// Logic-style output: Main, or any bus.
    fn output_picker(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.label(RichText::new("OUTPUT").size(t.size(0) - 1.0).color(t.muted));
        let busses = self.busses_for(n);
        let new_bus = self.new_bus_name();
        ui.menu_button(
            RichText::new(&n.output_name).monospace().color(t.accent),
            |ui| {
                if ui.selectable_label(n.output.is_none(), "Main").clicked() {
                    out.push(format!("track.output {} main", quote(&n.path)));
                    ui.close();
                }
                ui.separator();
                for (id, name, path) in &busses {
                    if ui
                        .selectable_label(n.output.as_deref() == Some(id.as_str()), name)
                        .clicked()
                    {
                        out.push(format!("track.output {} {}", quote(&n.path), quote(path)));
                        ui.close();
                    }
                }
                if ui.button(format!("+ New bus ({new_bus})")).clicked() {
                    out.push(format!("track.add aux {}", quote(&new_bus)));
                    out.push(format!(
                        "track.output {} {}",
                        quote(&n.path),
                        quote(&new_bus)
                    ));
                    ui.close();
                }
            },
        )
        .response
        .explains("mixer.output");
    }

    /// Mono or stereo: a symbol and a word, not colour alone (BL-ENC-01).
    fn mono_switch(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let label = if n.mono { "● Mono" } else { "●● Stereo" };
        if ui
            .selectable_label(n.mono, label)
            .on_hover_text("Sum this track to mono, or back to stereo")
            .explains("mixer.mono")
            .clicked()
        {
            out.push(format!(
                "mono {} {}",
                quote(&n.path),
                if n.mono { "off" } else { "on" }
            ));
        }
    }

    /// The selected track, or the first track when none is selected.
    fn inspected(&self) -> Option<NodeView> {
        let id = self.edit.selected_track.as_ref();
        if id.is_some_and(|id| id == MASTER) {
            return Some(self.master_node());
        }
        id.and_then(|id| self.view.nodes.iter().find(|n| &n.id == id))
            .or_else(|| self.view.nodes.iter().find(|n| !is_stack(n)))
            .cloned()
    }

    fn left_panel(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.horizontal(|ui| {
            for (tab, name) in [(Left::Inspector, "Inspector"), (Left::Plugins, "Plugins")] {
                if ui.selectable_label(self.left == tab, name).clicked() {
                    self.left = tab;
                }
            }
        });
        ui.separator();
        match self.left {
            Left::Inspector => {
                let Some(n) = self.inspected() else {
                    ui.label(RichText::new("No track selected.").color(t.muted));
                    return;
                };
                let held = ui.ctx().dragged_id();
                let room = ui.available_height();
                // Under the tabs, which stay. What's held isn't scrolled away.
                let r = egui::ScrollArea::vertical()
                    .id_salt("inspector")
                    .auto_shrink([false, false])
                    .scroll_source(egui::scroll_area::ScrollSource {
                        mouse_wheel: held.is_none(),
                        ..Default::default()
                    })
                    .show(ui, |ui| self.inspector(ui, &n, room, out));
                hands::let_go_unseen(ui.ctx(), r.inner_rect, r.inner);
            }
            Left::Plugins => self.plugins_tab(ui, out),
        }
    }

    /// The selected track's pane, `room` points of it in view. Gives the
    /// controls in it that a hand can be on.
    fn inspector(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        room: f32,
        out: &mut Vec<String>,
    ) -> Rect {
        let t = self.theme.clone();
        let top = ui.cursor().top();
        ui.label(RichText::new(&n.name).strong().size(t.size(3)));
        ui.label(RichText::new(&n.path).size(t.size(0)).color(t.muted));
        if n.id != MASTER {
            self.patch_menu(ui, n, out);
        }
        ui.add_space(t.gap(1));
        self.instrument_sections(ui, n, out);
        section(ui, &t, "INSERTS").show(ui, |ui| {
            self.strip_menu(ui, n, out);
            self.inspector_inserts(ui, n, out);
        });
        if n.id == MASTER {
            // The master's fader, mono and loudness live on its strip.
            return ui.min_rect();
        }
        section(ui, &t, "SENDS").show(ui, |ui| self.sends(ui, n, out));
        section(ui, &t, "CHANNEL").show(ui, |ui| {
            // Input and output first, as in a channel strip (UX fix 12).
            ui.horizontal(|ui| {
                ui.vertical(|ui| self.input_picker(ui, n, out));
                ui.add_space(t.gap(2));
                ui.vertical(|ui| self.output_picker(ui, n, out));
            });
            ui.add_space(t.gap(1));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    // From the pane and what's above it, not from where
                    // it's scrolled to: it mustn't grow on the way.
                    let above = ui.cursor().top() - top;
                    let height = (room - above - 60.0).clamp(140.0, 300.0);
                    let db = self.level_fader(ui, n, "inspector-fader", height, true, out);
                    ui.label(RichText::new(db_text(db)).monospace().color(t.accent));
                    self.readout_button(ui, &n.id);
                    self.meter_point(ui, n, out);
                });
                ui.vertical(|ui| {
                    ui.horizontal(|ui| self.rms(ui, n, out));
                    self.monitor_row(ui, n, out);
                    ui.add_space(t.gap(1));
                    ui.label(RichText::new("PAN").size(t.size(0) - 1.0).color(t.muted));
                    self.pan_knob(ui, n, 44.0, out);
                    self.mono_switch(ui, n, out);
                });
            });
        });
        ui.min_rect()
    }

    fn right_panel(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.horizontal(|ui| {
            let mut tabs = vec![(Right::Loops, "Loops"), (Right::Lyrics, "Lyrics")];
            if self.comparing.is_some() {
                tabs.push((Right::Compare, "Compare"));
            }
            for (tab, name) in tabs {
                if ui.selectable_label(self.right == tab, name).clicked() {
                    self.right = tab;
                }
            }
        });
        ui.separator();
        match self.right {
            Right::Loops => self.browser.show(ui, &t, &self.view, &self.edit, out),
            Right::Compare => self.compare_pane(ui, &t, out),
            Right::Lyrics => {
                ui.label(RichText::new("The Lyrics pad arrives later: sections, syllable counts and a prompter while recording.").size(t.size(0)).color(t.muted));
            }
        }
    }

    /// The mix window (UX fixes 2-10): strips scroll sideways with the
    /// master pinned on the right; each strip runs input, inserts, sends,
    /// output, pan, mono, R/M/S, fader and meter, readouts, name. Sections
    /// fold, and fold by themselves when the window is short, so the fader
    /// keeps its long throw.
    fn mixer(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let nodes = self.view.nodes.clone();

        // Toolbar: which sections show, and the meters' readout.
        let short = ui.available_height() < 620.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("SHOW").size(t.size(0) - 1.0).color(t.muted));
            let m = &mut self.mix_sections;
            for (on, name, tip) in [
                (&mut m.io, "I/O", "Inputs and outputs"),
                (&mut m.inserts, "Inserts", "Insert slots"),
                (&mut m.sends, "Sends", "Sends to busses"),
            ] {
                let topic = match name {
                    "I/O" => "mixer.input",
                    "Inserts" => "mixer.inserts",
                    _ => "mixer.sends",
                };
                if ui
                    .selectable_label(*on, name)
                    .on_hover_text(tip)
                    .explains(topic)
                    .clicked()
                {
                    *on = !*on;
                }
            }
            if short && (m.inserts || m.sends) {
                ui.label(
                    RichText::new("short window: inserts and sends folded")
                        .size(t.size(0))
                        .color(t.muted),
                );
            }
            if nodes.iter().any(|n| n.away) {
                ui.separator();
                let at = ui
                    .allocate_space(vec2(64.0, ui.spacing().interact_size.y))
                    .1;
                if self.hidden_count(ui, &t, at) {
                    out.push("tracks.hidden".into());
                }
            }
            ui.separator();
            ui.label(
                RichText::new(format!("Readout: {}", self.readout.name()))
                    .size(t.size(0))
                    .color(t.muted),
            );
            if ui
                .button("Reset meters")
                .on_hover_text("Forget peaks, holds and integrated loudness")
                .clicked()
            {
                self.reset_meters = true;
            }
        });
        let mut sec = MixSections {
            instrument: self.mix_sections.inserts
                && !short
                && nodes.iter().any(|n| n.kind == "instrument_track"),
            io: self.mix_sections.io,
            inserts: self.mix_sections.inserts && !short,
            sends: self.mix_sections.sends && !short,
            slots: nodes
                .iter()
                .map(inserts::slots_for)
                .max()
                .unwrap_or(inserts::FIRST_SLOTS),
            sends_tall: 0.0,
        };

        // Fixed section heights, so every strip's fader lines up.
        let row = t.size(1) + 8.0;
        let top = if sec.io { 2.0 * row + 6.0 } else { 0.0 }
            + if sec.inserts {
                sec.slots as f32 * (row - 2.0) + 18.0
            } else {
                0.0
            }
            + if sec.instrument { row + 2.0 } else { 0.0 }
            + if sec.sends { 18.0 } else { 0.0 };
        // Output (with I/O), pan with its readout, mono, two rows of switches.
        let controls = if sec.io { 2.0 * row } else { 0.0 } + 40.0 + 16.0 + 3.0 * row + 12.0;
        // Level, readout, chip, name, BUS, frame margins.
        let below = 5.0 * row + 3.0 + 30.0;
        let left = ui.available_height() - top - controls - below - 12.0;
        if sec.sends {
            sec.sends_tall = sends::tall(&nodes, left);
        }
        let top = top + sec.sends_tall;
        let height = (left - sec.sends_tall).clamp(120.0, 900.0);

        let shown = self.edit.shown_rows(&self.view);
        // Each node's nearest stack, for the bracket over its strip.
        let mut parents: Vec<Option<usize>> = vec![None; nodes.len()];
        let mut open: Vec<usize> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            while open.last().is_some_and(|&p| nodes[p].depth >= n.depth) {
                open.pop();
            }
            parents[i] = open.last().copied();
            if is_stack(n) {
                open.push(i);
            }
        }

        let selected = self.edit.selected_track.clone();
        let follow = selected.is_some() && self.mix_followed != selected;
        let full = ui.available_rect_before_wrap();
        let master_w = 156.0;
        let strips_rect = Rect::from_min_max(
            full.min,
            egui::pos2(full.right() - master_w - 6.0, full.bottom()),
        );
        let master_rect =
            Rect::from_min_max(egui::pos2(full.right() - master_w, full.top()), full.max);
        ui.allocate_rect(full, Sense::hover());

        ui.scope_builder(egui::UiBuilder::new().max_rect(strips_rect), |ui| {
            ui.set_clip_rect(strips_rect.intersect(ui.clip_rect()));
            // Only the strips in view are laid out: a 300-track session costs
            // what the window shows, not what the song holds.
            let pad = 12.0; // the frame's inner margins
            let gap = 6.0;
            let width = |k: usize| if k == 0 { 104.0 } else { 86.0 } + pad;
            let mut xs = Vec::with_capacity(shown.len());
            let mut x = 0.0f32;
            for k in 0..shown.len() {
                xs.push(x);
                x += width(k) + gap;
            }
            let total = x;
            egui::ScrollArea::horizontal()
                .id_salt("mix-strips")
                .auto_shrink(false)
                .show_viewport(ui, |ui, view| {
                    let h = ui.available_height().max(view.height());
                    let (content, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
                    let origin = content.min;
                    for (k, &i) in shown.iter().enumerate() {
                        let n = &nodes[i];
                        let is_sel = selected.as_deref() == Some(n.id.as_str());
                        // Room above for the stack bracket.
                        let slot =
                            Rect::from_min_size(origin + vec2(xs[k], 6.0), vec2(width(k), h - 6.0));
                        if is_sel && follow {
                            ui.scroll_to_rect(slot, None);
                        }
                        if xs[k] + width(k) < view.left() || xs[k] > view.right() {
                            continue;
                        }
                        let colour = t.track_colour(i);
                        // Under everything on it, so the faders and knobs get
                        // their own clicks.
                        let under = ui.scope_id().with(("strip", &n.id));
                        let r = ui.interact(slot, under, Sense::click_and_drag());
                        self.strip_hits.push((n.id.clone(), slot));
                        self.pick_up(&r, n);
                        if r.clicked() {
                            self.edit.selected_track = Some(n.id.clone());
                        }
                        r.explains_when_asked("edit.order");
                        let frame = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
                                egui::Frame::new()
                                    .fill(if is_stack(n) { t.raise } else { t.panel })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if is_sel { t.accent } else { t.line },
                                    ))
                                    .corner_radius(CornerRadius::same(t.radius))
                                    .inner_margin(egui::Margin {
                                        left: 7,
                                        right: 5,
                                        top: 6,
                                        bottom: 6,
                                    })
                                    .show(ui, |ui| {
                                        ui.set_width(width(k) - pad);
                                        ui.vertical_centered(|ui| {
                                            self.strip(
                                                ui,
                                                n,
                                                &sec,
                                                top,
                                                controls,
                                                height,
                                                k == 0,
                                                colour,
                                                out,
                                            );
                                        });
                                    })
                            })
                            .inner;
                        let r = frame.response.rect;
                        // Selected: the accent rail used in the track headers (UX fix 7).
                        if is_sel {
                            ui.painter().rect_filled(
                                Rect::from_min_max(r.min, egui::pos2(r.left() + 3.0, r.bottom())),
                                CornerRadius::same(1),
                                t.accent,
                            );
                        }
                        // In a stack: a bracket in the stack's colour (UX fix 6).
                        if let Some(p) = parents[i] {
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    r.min + vec2(3.0, -4.0),
                                    egui::pos2(r.right() - 3.0, r.top() - 1.0),
                                ),
                                CornerRadius::same(1),
                                t.track_colour(p),
                            );
                        }
                    }
                    if self.order.is_some() {
                        let held: Vec<crate::order::Row> = shown
                            .iter()
                            .enumerate()
                            .map(|(k, &node)| crate::order::Row {
                                node,
                                from: origin.x + xs[k] - gap / 2.0,
                                to: origin.x + xs[k] + width(k) + gap / 2.0,
                            })
                            .filter(|r| r.to > strips_rect.left() && r.from < strips_rect.right())
                            .collect();
                        let along = moving::Along::Across;
                        let nudge = self.edge_pull(ui, strips_rect, false);
                        if nudge != 0.0 {
                            let by = vec2(-nudge, 0.0);
                            ui.scroll_with_delta_animation(
                                by,
                                egui::style::ScrollAnimation::none(),
                            );
                        }
                        let view = self.view.clone();
                        self.carry(ui, &view, &held, strips_rect, along, out);
                    }
                });
        });
        if follow {
            self.mix_followed = selected;
        }

        // The master, pinned on the right (UX fix 4).
        ui.scope_builder(egui::UiBuilder::new().max_rect(master_rect), |ui| {
            egui::Frame::new()
                .fill(t.raise)
                .stroke(Stroke::new(1.0, t.line))
                .corner_radius(CornerRadius::same(t.radius))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_width(master_w - 12.0);
                    ui.vertical_centered(|ui| {
                        self.master_strip(ui, &sec, top, controls, height, out)
                    });
                });
        });
    }

    /// One mixer strip, top to bottom (UX fix 5).
    #[allow(clippy::too_many_arguments)]
    fn strip(
        &mut self,
        ui: &mut egui::Ui,
        n: &NodeView,
        sec: &MixSections,
        top: f32,
        controls: f32,
        height: f32,
        labels: bool,
        colour: Color32,
        out: &mut Vec<String>,
    ) {
        let t = self.theme.clone();
        let w = ui.available_width();
        // A click on a name or a number selects the strip under it.
        ui.style_mut().interaction.selectable_labels = false;
        let small = |s: &str| RichText::new(s).size(t.size(0) - 1.0).color(t.muted);
        ui.allocate_ui_with_layout(
            vec2(w, top),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_min_height(top);
                ui.spacing_mut().item_spacing.y = 2.0;
                if sec.io {
                    self.input_picker(ui, n, out);
                }
                if sec.instrument {
                    // UX fix 10: what plays this track's notes; a click
                    // opens it in the inspector.
                    let (rect, r) = ui.allocate_exact_size(vec2(w - 8.0, t.size(1) + 8.0), Sense::click());
                    if n.kind == "instrument_track" {
                        let name = n.instrument.as_ref().map_or("—", |i| i.name.as_str());
                        let fx = if n.midi_fx.is_empty() {
                            String::new()
                        } else {
                            format!(" +{}", n.midi_fx.len())
                        };
                        let g = ui.painter_at(rect);
                        g.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
                        g.text(
                            rect.left_center() + vec2(5.0, 0.0),
                            Align2::LEFT_CENTER,
                            format!("INST {}{fx}", name.chars().take(14).collect::<String>()),
                            FontId::monospace(t.size(0) - 1.0),
                            if n.instrument.as_ref().is_some_and(|i| i.bypass) { t.muted } else { t.accent },
                        );
                        if r
                            .on_hover_text("This track's instrument and MIDI FX; click to see them in the inspector")
                            .clicked()
                        {
                            self.edit.selected_track = Some(n.id.clone());
                            self.left = Left::Inspector;
                        }
                    }
                }
                if sec.inserts {
                    ui.label(small("INSERTS"));
                    self.strip_inserts(ui, n, sec.slots, out);
                }
                if sec.sends {
                    ui.label(small("SENDS"));
                    self.strip_sends(ui, n, sec.sends_tall, out);
                }
            },
        );
        ui.allocate_ui_with_layout(
            vec2(w, controls),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_min_height(controls);
                ui.spacing_mut().item_spacing.y = 2.0;
                if sec.io {
                    self.output_picker(ui, n, out);
                }
                self.pan_knob(ui, n, 40.0, out);
                self.mono_switch(ui, n, out);
                self.strip_switches(ui, n, out);
            },
        );
        let db = self.level_fader(ui, n, "strip-fader", height, labels, out);
        ui.label(RichText::new(db_text(db)).monospace().color(t.accent));
        self.readout_button(ui, &n.id);
        self.meter_point(ui, n, out);
        let (chip, _) =
            ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 3.0), Sense::hover());
        ui.painter()
            .rect_filled(chip, CornerRadius::same(1), colour);
        ui.horizontal(|ui| {
            if is_stack(n) {
                let folded = self.edit.folded.contains(&n.id);
                if ui
                    .small_button(if folded { "▸" } else { "▾" })
                    .on_hover_text(if folded {
                        "Show this stack's strips"
                    } else {
                        "Fold this stack's strips"
                    })
                    .explains("mixer.stack")
                    .clicked()
                {
                    if folded {
                        self.edit.folded.remove(&n.id);
                    } else {
                        self.edit.folded.insert(n.id.clone());
                    }
                    self.prefs_dirty = true;
                }
            }
            let name = RichText::new(&n.name).size(t.size(1));
            let name = if n.on {
                name
            } else {
                name.color(t.muted.gamma_multiply(0.5))
            };
            ui.add(egui::Label::new(if is_stack(n) { name.strong() } else { name }).truncate())
                .on_hover_text(&n.path);
        });
        if n.is_bus {
            ui.label(
                RichText::new("BUS")
                    .monospace()
                    .size(t.size(0) - 2.0)
                    .color(t.muted),
            );
        }
    }

    /// The master strip: loudness panel, mono check, fader and meter.
    fn master_strip(
        &mut self,
        ui: &mut egui::Ui,
        sec: &MixSections,
        top: f32,
        controls: f32,
        height: f32,
        out: &mut Vec<String>,
    ) {
        let t = self.theme.clone();
        let r = self.master_meter;
        let w = ui.available_width();
        ui.allocate_ui_with_layout(
            vec2(w, top + controls),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(top + controls);
                ui.set_max_height(top + controls);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("LOUDNESS")
                        .size(t.size(0) - 1.0)
                        .color(t.muted),
                );
                let lufs = |v: Option<f64>| match v {
                    Some(v) if v.is_finite() && v > -90.0 => format!("{v:>6.1}"),
                    _ => "   -inf".into(),
                };
                let rows = [
                    (
                        "M",
                        lufs(r.map(|r| r.momentary_lufs)),
                        "LUFS",
                        "momentary, 400 ms",
                    ),
                    (
                        "S",
                        lufs(r.map(|r| r.short_term_lufs)),
                        "LUFS",
                        "short-term, 3 s",
                    ),
                    (
                        "I",
                        lufs(r.map(|r| r.integrated_lufs)),
                        "LUFS",
                        "integrated since reset",
                    ),
                    (
                        "LRA",
                        r.map_or("    --".into(), |r| format!("{:>6.1}", r.range_lu)),
                        "LU",
                        "loudness range",
                    ),
                    (
                        "TP",
                        lufs(r.map(|r| r.true_peak_max_db)),
                        "dBTP",
                        "highest true peak since reset",
                    ),
                ];
                for (tag, v, unit, tip) in rows {
                    let hot = tag == "TP" && r.is_some_and(|r| r.true_peak_max_db > -1.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{tag:<3}"))
                                .monospace()
                                .size(t.size(0))
                                .color(t.muted),
                        );
                        // Over -1 dBTP: the colour and a word (BL-ENC-01).
                        ui.label(RichText::new(v).monospace().color(if hot {
                            t.clip
                        } else {
                            t.text
                        }));
                        ui.label(
                            RichText::new(if hot { "OVER" } else { unit })
                                .size(t.size(0) - 1.0)
                                .color(if hot { t.clip } else { t.muted }),
                        );
                    })
                    .response
                    .on_hover_text(tip)
                    .explains(if tag == "TP" {
                        "mixer.truepeak"
                    } else {
                        "mixer.loudness"
                    });
                }
                // The target, and how far integrated loudness is from it.
                let target = self.view.loudness_target;
                let off = r
                    .map(|r| r.integrated_lufs)
                    .filter(|v| v.is_finite() && *v > -90.0)
                    .map_or(String::new(), |v| format!(" {:+.1}", v - target));
                ui.label(
                    RichText::new(format!("TGT {target:.0} LUFS{off}"))
                        .monospace()
                        .size(t.size(0))
                        .color(t.muted),
                )
                .on_hover_text("Loudness target (master.target); the number after it is how far integrated loudness is from it")
                .explains("mixer.target");
                if ui
                    .small_button("Reset")
                    .on_hover_text("Forget peaks, holds and integrated loudness")
                    .clicked()
                {
                    self.reset_meters = true;
                }
                ui.add_space(t.gap(1));
                let mono = self.view.master_mono;
                if ui
                    .selectable_label(mono, if mono { "● Mono" } else { "●● Stereo" })
                    .on_hover_text("Sum the master to mono to check how the mix holds up")
                    .explains("mixer.mastermono")
                    .clicked()
                {
                    out.push(format!("master.mono {}", if mono { "off" } else { "on" }));
                }
                // Folds with the track strips' inserts (short windows).
                if sec.inserts {
                    let m = self.master_node();
                    ui.label(RichText::new("INSERTS").size(t.size(0) - 1.0).color(t.muted));
                    self.strip_inserts(ui, &m, inserts::slots_for(&m).min(FIRST_MASTER_SLOTS), out);
                }
            },
        );
        let view = self.view.clone();
        let db = self.level_fader(ui, &view.master, "master-fader", height, true, out);
        ui.label(RichText::new(db_text(db)).monospace().color(t.accent));
        self.readout_button(ui, MASTER);
        ui.label(RichText::new("Master").strong().size(t.size(1)));
    }

    /// Where the meter reads, PRE or POST the fader: click to switch.
    fn meter_point(&self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = &self.theme;
        let (word, colour) = if n.meter_pre {
            ("PRE", t.accent)
        } else {
            ("POST", t.muted)
        };
        let r = ui
            .add(
                egui::Label::new(
                    RichText::new(word)
                        .monospace()
                        .size(t.size(0) - 1.0)
                        .color(colour),
                )
                .sense(Sense::click()),
            )
            .on_hover_text(
                "Meter reads before the fader (PRE) or after it (POST). Click to switch.",
            )
            .explains("mixer.meterpoint");
        if r.clicked() {
            out.push(format!(
                "track.meter {} {}",
                quote(&n.path),
                if n.meter_pre { "post" } else { "pre" }
            ));
        }
    }

    /// R (tracks only), M and S buttons for one row or strip.
    /// A mixer strip's switches in two rows: solo, mute and arm, which are
    /// reached for all the time, then power, with room beside it for the
    /// automation mode (M6 piece 8). In one row the last was cut in half
    /// (M6 UX 11).
    fn strip_switches(&self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let second = [Kind::Power, monitor_of(n)];
        for kinds in [&[Kind::Solo, Kind::Mute, Kind::Arm][..], &second] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.switches(ui, n, kinds, out);
                if kinds.contains(&Kind::Power) {
                    hands::mode_button(ui, &self.theme, n, &self.edit.auto, out);
                }
            });
        }
    }

    pub(crate) fn rms(&self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let all = [Kind::Power, Kind::Solo, Kind::Mute, Kind::Arm];
        self.switches(ui, n, &all, out);
    }

    /// The inspector's monitor switch, with its name.
    fn monitor_row(&self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        if !has_monitor(n) {
            return;
        }
        ui.horizontal(|ui| {
            self.switches(ui, n, &[monitor_of(n)], out);
            let t = &self.theme;
            ui.label(
                RichText::new("MONITOR")
                    .size(t.size(0) - 1.0)
                    .color(t.muted),
            );
        });
    }

    /// The same in a track's header, where the name needs the room: its
    /// monitor switch is there while it matters, armed or switched off, and
    /// under the others if the row is tall enough (`below`).
    fn header_switches(&self, ui: &mut egui::Ui, n: &NodeView, below: bool, out: &mut Vec<String>) {
        self.rms(ui, n, out);
        if (n.armed || !n.monitor) && has_monitor(n) {
            let own = [monitor_of(n)];
            if !below {
                return self.switches(ui, n, &own, out);
            }
            // Under the last of them, which belongs to it.
            let last = ui.min_rect().left_center();
            let at = Rect::from_min_size(last + vec2(0.0, 12.0), vec2(22.0, 22.0));
            let mut under = ui.new_child(egui::UiBuilder::new().max_rect(at));
            self.switches(&mut under, n, &own, out);
        }
    }

    fn switches(&self, ui: &mut egui::Ui, n: &NodeView, kinds: &[Kind], out: &mut Vec<String>) {
        let p = quote(&n.path);
        for &kind in kinds {
            let (on, command) = match kind {
                Kind::Power => (n.active, "track.active"),
                Kind::Solo => (n.solo, "solo"),
                Kind::Mute => {
                    let moved = self.moved_to(n, &bl_model::LaneTarget::Mute);
                    (moved.map_or(n.mute, |v| v >= 0.5), "mute")
                }
                // A stack has no input of its own to record.
                Kind::Arm if is_stack(n) => continue,
                Kind::Arm => (n.armed, "arm"),
                Kind::Monitor { .. } if !has_monitor(n) => continue,
                Kind::Monitor { .. } => (n.monitor, "monitor"),
            };
            let r = toggle(ui, &self.theme, kind, on, &n.name);
            if r.clicked() {
                out.push(format!("{command} {p} {}", on_off(!on)));
            }
            if kind == Kind::Mute && n.takes_lanes() {
                r.context_menu(|ui| Self::automate_menu(ui, n, &bl_model::LaneTarget::Mute, out));
            }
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
        if std::mem::take(&mut self.focus_line)
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K))
        {
            r.request_focus();
        }
        let _ = Align2::CENTER_CENTER;
    }
}

/// A section of a pane that folds away.
fn section(_ui: &egui::Ui, t: &Theme, title: &str) -> egui::CollapsingHeader<'static> {
    egui::CollapsingHeader::new(RichText::new(title).size(t.size(0)).color(t.muted).strong())
        .default_open(true)
}

/// A plugin or send slot: a grey row with its number.
/// The key the master's fader and meter go by (no node id looks like it).
pub(crate) use bl_web::MASTER;

/// What the switches in a header take.
const SWITCHES: f32 = 112.0;
/// The left pane's width.
const LEFT: f32 = 236.0;
/// Tracks remembered as selected lately.
const RECENT_TRACKS: usize = 256;

/// Master insert slots shown on its strip (the inspector shows them all).
const FIRST_MASTER_SLOTS: usize = 4;

/// Which mixer sections are open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixSections {
    pub io: bool,
    pub inserts: bool,
    pub sends: bool,
    /// Insert slots on every strip (the fullest strip's, so faders line up).
    pub slots: usize,
    /// A row for the instrument above the inserts (when any strip is an
    /// instrument track; the others leave it blank so faders line up).
    pub instrument: bool,
    /// How tall the sends are on every strip, in points; more of them
    /// scroll.
    pub sends_tall: f32,
}

impl Default for MixSections {
    fn default() -> Self {
        MixSections {
            io: true,
            inserts: true,
            sends: true,
            slots: inserts::FIRST_SLOTS,
            instrument: false,
            sends_tall: 0.0,
        }
    }
}

/// A sound the library doesn't have: what its name says about it.
fn sound_at(path: &str) -> bl_commands::library::Sound {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = file.rsplit_once('.').map_or(file, |(n, _)| n);
    bl_commands::library::Sound {
        path: path.to_owned(),
        name: name.to_owned(),
        facts: bl_loops::names::facts(name),
        ..Default::default()
    }
}

/// Stacks sum other tracks and hold no clips, so they have no arm button.
fn has_monitor(n: &NodeView) -> bool {
    is_stack(n) || n.kind == "audio_track"
}

/// Its monitor switch, as the stacks above it have left it.
fn monitor_of(n: &NodeView) -> Kind {
    Kind::Monitor {
        off_above: n.monitor && !n.monitored,
    }
}

/// Ids of tracks as the preferences keep them.
fn ids(line: &str) -> std::collections::HashSet<String> {
    line.split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty() && id.len() <= 64)
        .take(edit::MAX_HEIGHTS)
        .map(String::from)
        .collect()
}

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
/// Where the piano roll window looks: its clip, the top pitch, row height,
/// zoom (points per tick) and the tick at its left edge.
#[derive(Debug, Clone)]
struct RollView {
    clip: String,
    top: f32,
    row: f32,
    ppt: f32,
    left: f64,
}

impl RollView {
    /// The clip's window across the width, its notes in the middle.
    fn fit(c: &bl_web::ClipView, w0: i64, w1: i64, rect: egui::Rect) -> RollView {
        let width = (rect.width() - crate::roll::KEYS).max(40.0);
        let span = (w1 - w0).max(bl_model::TICKS_PER_QUARTER * 4) as f32;
        let row = 12.0;
        let mid = match (
            c.notes.iter().map(|n| n.pitch).min(),
            c.notes.iter().map(|n| n.pitch).max(),
        ) {
            (Some(lo), Some(hi)) => (f32::from(lo) + f32::from(hi)) / 2.0,
            _ => 66.0,
        };
        RollView {
            clip: c.id.clone(),
            top: (mid + rect.height() / row / 2.0).clamp((rect.height() / row).min(127.0), 127.0),
            row,
            ppt: (width / span).clamp(1e-4, 4.0),
            left: w0 as f64,
        }
    }

    fn axes(&self, rect: egui::Rect) -> bl_edit::roll::Axes<'static> {
        bl_edit::roll::Axes {
            x0: rect.left() + crate::roll::KEYS - (self.left as f32) * self.ppt,
            px_per_tick: self.ppt,
            y0: rect.top(),
            top: self.top,
            row: self.row,
            bent: None,
        }
    }
}

pub(crate) use bl_commands::quote;

#[cfg(test)]
mod around_tests;
#[cfg(test)]
mod auto_tests;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod cut_tests;
#[cfg(test)]
mod fade_tests;
#[cfg(test)]
mod head_tests;
#[cfg(test)]
mod inspector_tests;
#[cfg(test)]
mod more_tests;
#[cfg(test)]
mod newcomer_tests;
#[cfg(test)]
mod play_tests;
#[cfg(test)]
mod range_tests;
#[cfg(test)]
mod section_tests;
#[cfg(test)]
mod shown_tests;
#[cfg(test)]
mod slot_tests;
#[cfg(test)]
mod take_tests;
#[cfg(test)]
mod tempo_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typing_tests;
