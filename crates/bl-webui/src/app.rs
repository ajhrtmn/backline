//! The page: transport bar on top; on the left the inspector (the selected
//! track's fader, buttons and plugin slots) or the plugin browser; on the
//! right loops and lyrics; in the middle the edit window or the mixer; the
//! command bar at the bottom (plan §2j, Dec 20, 2026).

use crate::edit::{self, EditState};
use crate::explain::{self, Explains};
use crate::fader::fader_with;
use crate::knob::{knob, law_knob, Look, PanMode, Spec, Travel};
use crate::meter::{meter, Reading, Readout};
use crate::taper::{db_text, db_to_pos, pos_to_db, round_db};
use crate::theme::{display, Theme};
use crate::toggle::{toggle, Kind};
use bl_web::{NodeView, Song, SongView};
use egui::Rect;

mod inserts;
mod modulators;
mod plugins;
mod saved;
mod settings;
use egui::{vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke};
pub use saved::{Saved, SongRequest};
pub use settings::{AudioRequest, AudioSetup};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Tracks,
    Mixer,
}

pub struct App {
    pub view: SongView,
    pub tab: View,
    theme: Theme,
    line: String,
    history: Vec<String>,
    /// The last command's answer, and whether it was refused.
    answer: Option<(String, bool)>,
    /// A fader drag in progress: the node, which fader widget owns it, and
    /// the live level. Every fader for that node shows it; only the owner ends it.
    dragging: std::collections::HashMap<String, (egui::Id, f64)>,
    /// Where each fader was drawn this frame (node id, rect): for tests and
    /// hit-testing from outside.
    pub(crate) fader_hits: Vec<(String, egui::Rect)>,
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
    /// Tracks the shell should freeze (node ids), oldest first.
    pub freeze_requests: Vec<String>,
    roll_state: crate::roll::RollState,
    roll_view: Option<RollView>,
    /// Set when the song changed and should be saved.
    pub dirty: bool,
    installed: bool,
    /// The edit window's tool, mode, grid, zoom and selection.
    pub edit: EditState,
    left: Left,
    right: Right,
    /// The library, its previews and drags (the Loops tab).
    pub browser: crate::browser::Browser,
    /// The start page, saved strips and patches, and recent songs.
    pub saved: Saved,
    /// In a window too narrow for both side panes, the one opened last
    /// shows: the right one if set.
    right_last: bool,
    /// A tempo being typed or dragged at the top.
    tempo_draft: Option<f64>,
    /// A note from the edit window (a key whose action lives elsewhere).
    note: Option<String>,
    /// Which panes are open (every pane folds away; kept between sessions).
    pub panes: Panes,
    /// Set when a window preference changed and should be saved.
    pub prefs_dirty: bool,
    /// Fit the rows to the window on the next frame (Alt+F).
    fit_now: bool,
    /// How each track's pan knob pans and looks (by node id).
    pan_modes: std::collections::HashMap<String, PanMode>,
    /// Pan levels while a knob is being turned, by node id.
    /// A pan turn in progress: node, owning knob, live value (as `dragging`).
    turning: std::collections::HashMap<String, (egui::Id, f64)>,
    /// The insert whose settings the inspector shows (node id, slot).
    open_insert: Option<(String, usize)>,
    /// Plugin windows the shell should open: node id ("master") and slot
    /// (-1 the instrument), oldest first (ADR-0006).
    pub(crate) plugin_windows: Vec<(String, i32)>,
    /// Latest gain reduction per node and slot, dB; the shell sets it.
    reductions: std::collections::HashMap<String, Vec<f32>>,
    /// Where modulated settings stand now; the shell sets it.
    modulation: modulators::Positions,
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
}

impl App {
    /// A fader with its meter, for a node (`key` its id) or the master
    /// (`key` [`MASTER`]). `set` is the command the new level is appended
    /// to. Returns the level shown (live while dragging).
    #[allow(clippy::too_many_arguments)]
    fn level_fader(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        salt: &str,
        stored_db: f64,
        set: &str,
        height: f32,
        labels: bool,
        out: &mut Vec<String>,
    ) -> f64 {
        let t = self.theme.clone();
        let id = ui.scope_id().with((salt, key));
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
        let f = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut f = fader_with(ui, &t, id, &mut db, height, labels);
                f.response = f.response.explains("mixer.fader");
                meter(ui, &t, height, reading.as_ref()).explains("mixer.meter");
                f
            })
            .inner;
        self.fader_hits.push((key.to_owned(), f.response.rect));
        if f.response.dragged() {
            self.dragging.insert(key.to_owned(), (id, db));
        } else if self.dragging.get(key).is_some_and(|d| d.0 == id) {
            self.dragging.remove(key);
        }
        if f.committed {
            let v = if db.is_finite() {
                format!("{}", round_db(db))
            } else {
                "-inf".into()
            };
            out.push(format!("{set} {v}"));
        }
        db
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
        let view = song.view();
        App {
            view,
            tab: View::Tracks,
            theme: Theme::from_tokens(),
            line: String::new(),
            history: Vec::new(),
            answer: None,
            dragging: Default::default(),
            fader_hits: Vec::new(),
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
            freeze_requests: Vec::new(),
            roll_state: Default::default(),
            roll_view: None,
            mix_sections: MixSections::default(),
            mix_followed: None,
            dirty: false,
            installed: false,
            edit: EditState::default(),
            left: Left::Inspector,
            right: Right::Loops,
            browser: Default::default(),
            saved: Saved::default(),
            right_last: false,
            tempo_draft: None,
            note: None,
            panes: Panes::default(),
            prefs_dirty: false,
            fit_now: false,
            pan_modes: Default::default(),
            turning: Default::default(),
            open_insert: None,
            plugin_windows: Vec::new(),
            reductions: Default::default(),
            modulation: Default::default(),
        }
    }

    /// Run one command line (from a click, a drag or the command bar).
    pub fn run(&mut self, song: &mut dyn Song, line: &str, now_ms: i64) {
        if !self.wait_for_plugins(line) {
            self.run_now(song, line, now_ms);
        }
    }

    fn run_now(&mut self, song: &mut dyn Song, line: &str, now_ms: i64) {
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
                Ok(bl_commands::WindowChange::StepInput { on, length }) => {
                    self.step_input(on, length)
                }
                Ok(bl_commands::WindowChange::Freeze { track, on }) => {
                    match self.freeze(&track, on) {
                        Ok(plugins::FreezeStep::Run(line)) => return self.run(song, &line, now_ms),
                        Ok(plugins::FreezeStep::Said(m)) => (m, false),
                        Err(e) => (e, true),
                    }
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
                    match self
                        .live
                        .capture_line(self.view.tempo_bpm, self.edit.cursor)
                    {
                        Ok(line) => return self.run(song, &line, now_ms),
                        Err(e) => (e, true),
                    }
                }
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
                self.view = song.view();
                self.dirty = true;
            }
            Err(e) => self.answer = Some((e, true)),
        }
    }

    /// The piano roll window for the selected MIDI clip, with a keyboard
    /// strip and other instrument tracks' notes as ghosts. The wheel
    /// scrolls pitch, Shift+wheel time, Cmd/Ctrl+wheel zooms.
    fn roll_window(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let tps = bl_model::ticks_per_sample(self.view.tempo_bpm, self.view.sample_rate);
        let found = self.edit.selected_clip.as_deref().and_then(|id| {
            self.view.nodes.iter().enumerate().find_map(|(i, n)| {
                let c = n.clips.iter().find(|c| c.id == id)?;
                (n.kind == "instrument_track").then(|| (i, n.name.clone(), c.clone()))
            })
        });
        // Ghosts: notes of other instrument tracks, in this clip's ticks.
        let ghosts: Vec<bl_edit::roll::RollNote> = match &found {
            Some((i, _, c)) => {
                let origin = c.start - c.offset;
                let (w0, w1) = (
                    (c.offset as f64 * tps) as i64,
                    ((c.offset + c.length) as f64 * tps) as i64,
                );
                let mut g = Vec::new();
                for (j, n) in self.view.nodes.iter().enumerate() {
                    if j == *i || n.kind != "instrument_track" {
                        continue;
                    }
                    for oc in n.clips.iter() {
                        let off = ((oc.start - oc.offset - origin) as f64 * tps).round() as i64;
                        let left = crate::roll::MAX_GHOSTS.saturating_sub(g.len());
                        g.extend(bl_edit::roll::ghosts(
                            &crate::roll::notes_of(oc),
                            off,
                            w0,
                            w1,
                            left,
                        ));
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
                let w0 = (c.offset as f64 * tps) as i64;
                // A looped clip's notes are edited in one pass.
                let first = edit::model(c).first_pass();
                let w1 = ((c.offset + first) as f64 * tps) as i64;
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
        let tps = bl_model::ticks_per_sample(self.view.tempo_bpm, self.view.sample_rate);
        // The edit cursor if it's inside the clip, else the clip's start;
        // on the step grid.
        let at = if (c.start..c.start + c.length).contains(&self.edit.cursor) {
            self.edit.cursor
        } else {
            c.start
        };
        // In a repeat, the same place in the loop.
        let into = edit::model(c).source_at(at - c.start);
        let ticks = (into as f64 * tps).max(0.0) as i64;
        let ticks = ticks - ticks % length.max(1);
        let (clip, node) = (c.id.clone(), n.id.clone());
        self.edit.selected_track = Some(node.clone());
        (self.live.step_on(clip, node, ticks, length), false)
    }

    /// Window preferences as text (`key=value` lines), for the shell to keep.
    pub fn prefs(&self) -> String {
        let e = &self.edit;
        format!(
            "left={}\nright={}\ncommand={}\nrow_height={}\nkeys={}\nsingle_key={}\ngrid={}\n",
            self.panes.left,
            self.panes.right,
            self.panes.command,
            e.row_height,
            e.keymap.preset.as_str(),
            e.keymap.single_key,
            e.division.as_str()
        ) + &format!("keep_fitting={}\n", e.keep_fitting)
            + &format!("low_latency_auto={}\n", self.low_latency_auto)
            + &format!("big_song_seen={}\n", self.big_song_seen)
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
                let mut hs: Vec<_> = e.heights.iter().collect();
                hs.sort_by(|a, b| a.0.cmp(b.0));
                hs.iter()
                    .map(|(id, h)| format!("height.{id}={h}\n"))
                    .collect::<String>()
            }
    }

    /// Apply saved preferences; anything unknown or damaged is skipped.
    pub fn apply_prefs(&mut self, text: &str) {
        for line in text.lines().take(64 + edit::MAX_HEIGHTS) {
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
                ("big_song_seen", Some(b)) => self.big_song_seen = b,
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
                ("folded", _) => {
                    self.edit.folded = v
                        .split(',')
                        .map(str::trim)
                        .filter(|id| !id.is_empty() && id.len() <= 64)
                        .take(edit::MAX_HEIGHTS)
                        .map(String::from)
                        .collect();
                }
                (k, _) if k.starts_with("height.") => {
                    let id = &k["height.".len()..];
                    if let Ok(h) = v.trim().parse::<f32>() {
                        if h.is_finite() && !id.is_empty() && id.len() <= 64 {
                            self.edit.set_height(id, h);
                        }
                    }
                }
                ("row_height", _) => {
                    if let Ok(h) = v.trim().parse::<f32>() {
                        if h.is_finite() {
                            self.edit.row_height = h.clamp(edit::ROW_MIN, edit::ROW_MAX);
                        }
                    }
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
        self.view = song.view();
    }

    /// Draw one frame of `song`. `now_ms` stamps any command the frame runs.
    pub fn ui(&mut self, root: &mut egui::Ui, now_ms: i64, song: &mut dyn Song) {
        let ctx = &root.ctx().clone();
        if !self.installed {
            self.theme.install(ctx);
            self.installed = true;
        }
        self.fader_hits.clear();
        let mut commands: Vec<String> = Vec::new();
        let before = self.prefs();
        self.live
            .frame(ctx, &self.view, self.edit.selected_track.as_deref());
        commands.extend(self.live.take_commands());
        self.shortcuts(ctx, &mut commands);
        self.saved_frame(ctx, song, now_ms);
        let now = ctx.input(|i| i.time);
        self.browser.follow_song(&self.view, now);
        let start = self.saved.open;
        let (left_shown, right_shown) = if start {
            (false, false)
        } else {
            self.sides(ctx.content_rect().width())
        };
        if right_shown && self.right == Right::Loops && self.browser.wants_library(&self.view, now)
        {
            let (browser, view) = (&mut self.browser, &self.view);
            song.with_library(&mut |lib| browser.ask(lib, view, now));
        }

        // Narrow windows wrap the transport onto a second line rather than cut it off.
        let wide = ctx.content_rect().width() >= 1180.0;
        egui::Panel::top("transport")
            .exact_size(if wide { 44.0 } else { 84.0 })
            .frame(
                egui::Frame::new()
                    .fill(self.theme.raise)
                    .inner_margin(vec2(self.theme.gap(2), 6.0)),
            )
            .show(root, |ui| self.transport(ui, &mut commands));
        if self.panes.command {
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
        let side = egui::Frame::new()
            .fill(self.theme.bg)
            .inner_margin(self.theme.gap(1));
        // Narrow windows fold a side pane so the edit window keeps room.
        if left_shown {
            egui::Panel::left("left")
                .exact_size(236.0)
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
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(self.theme.panel)
                    .inner_margin(self.theme.gap(1)),
            )
            .show(root, |ui| match self.tab {
                _ if start => self.start_page(ui, now_ms, &mut commands),
                View::Tracks => self.tracks(ui, &mut commands),
                View::Mixer => self.mixer(ui, &mut commands),
            });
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
            self.explaining = explain::window(ctx, &t, &topic);
        }
        if self.prefs() != before {
            self.prefs_dirty = true;
        }

        for c in commands {
            self.run(song, &c, now_ms);
        }
    }

    /// Which side panes there's room for: both, or the one opened last.
    fn sides(&self, width: f32) -> (bool, bool) {
        let Panes { left, right, .. } = self.panes;
        if width >= 1180.0 {
            (left, right)
        } else if width >= 900.0 {
            let right = right && (self.right_last || !left);
            (left && !right, right)
        } else {
            (false, false)
        }
    }

    /// What the last command said, and whether it was an error.
    pub fn answer(&self) -> Option<&(String, bool)> {
        self.answer.as_ref()
    }

    /// The explainer card that's open, if any.
    pub fn explaining(&self) -> Option<&str> {
        self.explaining.as_deref()
    }

    /// TEMPO: drag it, or click and type. One command when you let go.
    fn tempo_readout(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let mut bpm = self.tempo_draft.unwrap_or(self.view.tempo_bpm);
        let r = readout_box(ui, t, "TEMPO", |ui| {
            ui.visuals_mut().override_text_color = Some(t.accent);
            ui.spacing_mut().button_padding.y = 0.0;
            ui.spacing_mut().interact_size.y = 0.0;
            ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
            ui.add(
                egui::DragValue::new(&mut bpm)
                    .speed(0.25)
                    .range(20.0..=999.0)
                    .fixed_decimals(1),
            )
        })
        .on_hover_text("Drag to change the tempo, or click and type it")
        .explains("song.tempo");
        if r.changed() || r.dragged() {
            self.tempo_draft = Some(bpm);
        }
        if !r.dragged() && !r.has_focus() {
            if let Some(b) = self.tempo_draft.take() {
                let b = (b * 100.0).round() / 100.0;
                if b != self.view.tempo_bpm {
                    out.push(format!("song.tempo {b}"));
                }
            }
        }
    }

    /// KEY: a menu of every key.
    fn key_readout(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let shown = if self.view.key.is_empty() {
            "—"
        } else {
            &self.view.key
        };
        readout_box(ui, t, "KEY", |ui| {
            ui.spacing_mut().button_padding = vec2(2.0, 0.0);
            ui.spacing_mut().interact_size.y = 0.0;
            // On one line however narrow the window: the box moves to the
            // next row instead.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.menu_button(RichText::new(shown).monospace().color(t.accent), |ui| {
                ui.set_width(190.0);
                if ui
                    .selectable_label(self.view.key.is_empty(), "No key")
                    .clicked()
                {
                    out.push("song.key none".into());
                    ui.close();
                }
                ui.columns(2, |cols| {
                    for (ui, minor) in cols.iter_mut().zip([false, true]) {
                        for tonic in 0..12u8 {
                            let k = bl_model::Key { tonic, minor }.to_string();
                            if ui.selectable_label(self.view.key == k, &k).clicked() {
                                out.push(format!("song.key {k}"));
                                ui.close();
                            }
                        }
                    }
                });
            })
            .response
        })
        .on_hover_text("The song's key: previews and dropped sounds follow it")
        .explains("song.key");
    }

    /// Keys go through the keymap (bl-edit): Backline's own, editor-first
    /// or arranger-first, with single-key mode. Cmd/Ctrl+1 and +2 switch views.
    fn shortcuts(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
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
                        || matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight) =>
                    {
                        Some((*key, *modifiers))
                    }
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
            if m.alt && !m.command && key == egui::Key::F {
                // Fit every track to the window; with Shift, keep fitting.
                self.fit_now = true;
                if m.shift {
                    self.edit.keep_fitting = !self.edit.keep_fitting;
                }
                continue;
            }
            if m.alt && !m.command && key == egui::Key::Num0 {
                self.edit.heights.clear();
                self.edit.row_height = 56.0;
                self.edit.keep_fitting = false;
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
            if let Some(note) = self.edit.key(chord, &self.view, out) {
                self.note = Some(note);
            }
        }
    }

    fn transport(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("BACKLINE")
                    .font(FontId::new(t.size(5), display()))
                    .color(t.accent_bright),
            );
            ui.add_space(t.gap(3));
            ui.label(RichText::new(&self.view.title).strong());
            if let Some(s) = self.live.status() {
                ui.label(RichText::new(s).color(t.accent_bright))
                    .on_hover_text(
                        "Musical typing: Z/X octave, C/V velocity; keys.musical off to stop",
                    );
                if ui
                    .small_button("Capture")
                    .on_hover_text(
                        "Keep the last minute you played as a MIDI clip at the edit cursor (capture)",
                    )
                    .clicked()
                {
                    out.push("capture".into());
                }
            }
            ui.add_space(t.gap(2));
            // Views come first, so a narrow window never hides them.
            let start = self.saved.open;
            if ui
                .selectable_label(start, "Start")
                .on_hover_text("Templates, recent songs and their Versions (start)")
                .explains("song.start")
                .clicked()
            {
                out.push(if start { "start off" } else { "start on" }.into());
            }
            for (tab, name) in [(View::Tracks, "Tracks"), (View::Mixer, "Mixer")] {
                if ui
                    .selectable_label(!start && self.tab == tab, name)
                    .on_hover_text("X switches views")
                    .clicked()
                {
                    self.saved.open = false;
                    self.tab = tab;
                }
            }
            ui.add_space(t.gap(3));
            // The song's numbers, as readouts.
            self.tempo_readout(ui, &t, out);
            readout(ui, &t, "METER", &self.view.meter, "song.meter");
            self.key_readout(ui, &t, out);
            ui.add_space(t.gap(1));
            self.low_latency_badge(ui, &t, out);
            self.budget_notice(ui, &t, out);
            let click_on = self.view.click != "off";
            let label = match self.view.click {
                "always" => "Click: always",
                "recording" => "Click: rec only",
                _ => "Click: off",
            };
            if ui
                .selectable_label(click_on, label)
                .on_hover_text("Metronome: off, while recording, or always")
                .explains("song.click")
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
                .explains("song.countin")
                .clicked()
            {
                out.push(format!("countin {}", (self.view.count_in_bars + 1) % 3));
            }
            let master = if self.view.master_mono {
                "Master ● Mono"
            } else {
                "Master ●● Stereo"
            };
            if ui
                .selectable_label(self.view.master_mono, master)
                .on_hover_text("Sum the master to mono to check the mix (master.mono)")
                .explains("mixer.mastermono")
                .clicked()
            {
                out.push(format!(
                    "master.mono {}",
                    if self.view.master_mono { "off" } else { "on" }
                ));
            }
            ui.separator();
            // Lit means shown. In a window too narrow for both side panes, the
            // one you open takes the other's place.
            let (left, right) = self.sides(ui.ctx().content_rect().width());
            if ui
                .selectable_label(left, "▌")
                .on_hover_text("Show or hide the left pane (inspector, plugins)")
                .clicked()
            {
                self.panes.left = !left;
                self.right_last = left;
            }
            if ui
                .selectable_label(self.panes.command, "▁")
                .on_hover_text("Show or hide the command bar")
                .clicked()
            {
                self.panes.command = !self.panes.command;
            }
            if ui
                .selectable_label(right, "▐")
                .on_hover_text("Show or hide the right pane (loops, lyrics)")
                .clicked()
            {
                self.panes.right = !right;
                self.right_last = !right;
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

    /// The edit window: toolbar, then the ruler and one row per track.
    fn tracks(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let view = self.view.clone();
        self.edit.toolbar(ui, &t, &view);
        self.edit.rows.clear();
        ui.add_space(t.gap(0));
        // Never wider than the middle pane, however wide its contents ask to be.
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        ui.allocate_rect(area, Sense::hover());
        if view.nodes.is_empty() {
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                "No tracks yet. Try “track.add audio Vox” below.",
                FontId::proportional(t.size(2)),
                t.muted,
            );
            return;
        }
        // The master bus is pinned under the tracks, always in view, with a
        // lane for its automation (M3).
        let master_h = 40.0;
        let master =
            Rect::from_min_max(egui::pos2(area.left(), area.bottom() - master_h), area.max);
        let area = Rect::from_min_max(area.min, egui::pos2(area.right(), master.top() - 1.0));
        let tree: Vec<(&str, usize)> = view
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.depth))
            .collect();
        let shown = edit::visible_rows(&tree, &self.edit.folded);
        let ids: Vec<&str> = shown.iter().map(|&i| view.nodes[i].id.as_str()).collect();
        if self.edit.keep_fitting || std::mem::take(&mut self.fit_now) {
            self.edit.fit_rows(&ids, area.height() - edit::RULER);
        }
        // Each track's own height (Logic-style), laid out top to bottom.
        let heights: Vec<f32> = ids.iter().map(|id| self.edit.height_of(id)).collect();
        let content: f32 = heights.iter().sum();
        let lanes_left = area.left() + edit::HEADER;
        edit::wheel(ui, &mut self.edit, area, lanes_left, content);
        let top = area.top() + edit::RULER - self.edit.scroll_y;
        let body = Rect::from_min_max(egui::pos2(area.left(), area.top() + edit::RULER), area.max);
        let mut y = top;
        let rows: Vec<(usize, Rect)> = heights
            .iter()
            .zip(&shown)
            .map(|(h, &i)| {
                let r =
                    Rect::from_min_max(egui::pos2(area.left(), y), egui::pos2(area.right(), y + h));
                y += h;
                (i, r)
            })
            .filter(|(_, r)| r.bottom() >= body.top() && r.top() <= body.bottom())
            .collect();
        let lanes = Rect::from_min_max(egui::pos2(lanes_left, area.top()), area.max);
        edit::lanes(ui, &t, &view, &mut self.edit, &rows, lanes, out);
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
            Rect::from_min_size(area.min, vec2(edit::HEADER, edit::RULER)),
            CornerRadius::ZERO,
            t.raise,
        );
        g.text(
            egui::pos2(area.left() + 8.0, area.top() + edit::RULER / 2.0),
            Align2::LEFT_CENTER,
            format!(
                "{} tracks",
                view.nodes.iter().filter(|n| !is_stack(n)).count()
            ),
            FontId::proportional(t.size(0)),
            t.muted,
        );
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
                // Drag the bottom edge to size this track; it snaps to the
                // standard heights; double-click goes back to the shared one.
                let edge = Rect::from_min_max(
                    egui::pos2(header.left(), header.bottom() - 3.0),
                    egui::pos2(header.right(), header.bottom() + 3.0),
                );
                let e = ui
                    .interact(edge, ui.scope_id().with(("height", &n.id)), Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeRow)
                    .on_hover_text("Drag to size this track (snaps to standard heights); double-click to reset");
                if e.dragged() {
                    let h = self.edit.height_of(&n.id) + e.drag_delta().y;
                    self.edit.heights.insert(n.id.clone(), h.clamp(edit::ROW_MIN, edit::ROW_MAX));
                    self.edit.keep_fitting = false;
                }
                if e.drag_stopped() {
                    let h = self.edit.height_of(&n.id);
                    self.edit.set_height(&n.id, h);
                }
                if e.double_clicked() {
                    self.edit.heights.remove(&n.id);
                }
                let r = ui.interact(
                    header,
                    ui.scope_id().with(("header", &n.id)),
                    Sense::click(),
                );
                {
                    let p = quote(&n.path);
                    r.context_menu(|ui| {
                        if n.kind == "audio_track" || n.kind == "instrument_track" {
                            let (label, line) = match n.frozen {
                                1 => ("Unfreeze", format!("track.freeze {p} off")),
                                2 => ("Freeze again (edited since)", format!("track.freeze {p} on")),
                                _ => ("Freeze", format!("track.freeze {p} on")),
                            };
                            if ui.button(label).clicked() {
                                out.push(line);
                                ui.close();
                            }
                        }
                        if ui.button(if n.active { "Turn off" } else { "Turn on" }).clicked() {
                            out.push(format!("track.active {p} {}", if n.active { "off" } else { "on" }));
                            ui.close();
                        }
                    });
                }
                // Frozen: a word, not colour alone (BL-ENC-01).
                if n.frozen != 0 {
                    ui.painter().text(
                        egui::pos2(header.right() - 8.0, header.bottom() - 4.0),
                        Align2::RIGHT_BOTTOM,
                        if n.frozen == 1 { "FROZEN" } else { "FROZEN · EDITED" },
                        FontId::monospace(t.size(0) - 2.0),
                        if n.frozen == 1 { t.accent } else { t.muted },
                    );
                }
                if r.clicked() {
                    self.edit.selected_track = Some(n.id.clone());
                }
                let inner = header.shrink2(vec2(6.0, 0.0));
                let indent = 4.0 + n.depth as f32 * 12.0;
                // Stacks fold like Logic's: the triangle folds this one,
                // Alt-click folds or opens every stack.
                let stack = n.kind.ends_with("_stack");
                if stack {
                    let folded = self.edit.folded.contains(&n.id);
                    let tri = Rect::from_center_size(
                        egui::pos2(inner.left() + indent + 4.0, header.top() + 20.0_f32.min(header.height() / 2.0)),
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
                            let stacks = view.nodes.iter().filter(|m| m.kind.ends_with("_stack")).map(|m| m.id.clone());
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
                if n.kind == "summing_stack" {
                    ui.painter().text(
                        egui::pos2(inner.left(), header.bottom() - 4.0),
                        Align2::LEFT_BOTTOM,
                        "BUS",
                        FontId::monospace(t.size(0) - 2.0),
                        t.muted,
                    );
                }
                // An instrument track: what plays its notes (UX fix 7);
                // its record button records MIDI.
                if n.kind == "instrument_track" && header.height() > 34.0 {
                    let what = n.instrument.as_ref().map_or("no instrument", |i| i.name.as_str());
                    ui.painter().text(
                        egui::pos2(inner.left(), header.bottom() - 4.0),
                        Align2::LEFT_BOTTOM,
                        format!("INST {}", what.chars().take(24).collect::<String>()),
                        FontId::monospace(t.size(0) - 2.0),
                        t.muted,
                    );
                }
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
                                self.rms(ui, n, out);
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
            // The master's volume lane (UX fix 13): its level drawn as a line
            // on the fader's scale. Editing automation arrives in M6.
            let lane = Rect::from_min_max(
                egui::pos2(lanes_left, master.top() + 4.0),
                egui::pos2(master.right() - 4.0, master.bottom() - 4.0),
            );
            if lane.width() > 20.0 && lane.height() > 6.0 {
                let db = self.view.master_fader_db;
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
        if let Some(note) = self.note.as_ref().or(self.edit.note.as_ref()) {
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
        let mut v = self.turning.get(&n.id).map_or(n.pan, |d| d.1);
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
        } else if self.turning.get(&n.id).is_some_and(|d| d.0 == id) {
            self.turning.remove(&n.id);
        }
        if k.committed {
            out.push(format!("pan.set {} {:.2}", quote(&n.path), v));
        }
        k.response.context_menu(|ui| {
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

    /// Logic-style input: one click, a list of inputs and pairs.
    fn input_picker(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.label(RichText::new("INPUT").size(t.size(0) - 1.0).color(t.muted));
        if is_stack(n) || n.input.is_empty() {
            ui.label(RichText::new("—").monospace().color(t.muted));
            return;
        }
        ui.menu_button(RichText::new(&n.input).monospace().color(t.accent), |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    let mut pick = |ui: &mut egui::Ui, label: String, arg: String| {
                        if ui.selectable_label(n.input == label, &label).clicked() {
                            out.push(format!("track.input {} {arg}", quote(&n.path)));
                            ui.close();
                        }
                    };
                    pick(ui, "No input".into(), "none".into());
                    ui.separator();
                    ui.label(RichText::new("Mono").size(t.size(0)).color(t.muted));
                    for i in 1..=16 {
                        pick(ui, format!("In {i}"), i.to_string());
                    }
                    ui.separator();
                    ui.label(RichText::new("Stereo").size(t.size(0)).color(t.muted));
                    for i in (1..=15).step_by(2) {
                        pick(
                            ui,
                            format!("In {}-{}", i, i + 1),
                            format!("{}-{}", i, i + 1),
                        );
                    }
                });
            ui.label(
                RichText::new("Your interface's own channel names arrive with the mixer (M3).")
                    .size(t.size(0))
                    .color(t.muted),
            );
        })
        .response
        .explains("mixer.input");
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

    /// Sends: each with a level knob, pre/post, and a way to remove it; then
    /// one click to add a send to any bus, or to a new one.
    fn sends(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = self.theme.clone();
        for s in &n.sends {
            ui.horizontal(|ui| {
                let travel = Travel {
                    to_pos: &|db| db_to_pos(db.min(6.0)),
                    from_pos: &|p| round_db(pos_to_db(p).min(6.0)),
                    text: &db_text,
                };
                let got = law_knob(
                    ui,
                    &t,
                    ui.scope_id().with(("send", &n.id, &s.to)),
                    s.level_db,
                    0.0,
                    &format!("send to {}", s.name),
                    Look::Plain,
                    &travel,
                    30.0,
                );
                got.response.explains("mixer.sends");
                let pre = if s.pre { " --pre" } else { "" };
                if let Some(v) = got.value {
                    out.push(format!("send.set {} {} {v:.1}{pre}", quote(&n.path), s.to));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(&s.name).color(t.text));
                    ui.horizontal(|ui| {
                        // Pre or post the fader, by word (BL-ENC-01).
                        let label = if s.pre { "PRE" } else { "POST" };
                        if ui
                            .selectable_label(s.pre, label)
                            .on_hover_text("Take the send before or after the fader")
                            .explains("mixer.prepost")
                            .clicked()
                        {
                            let flip = if s.pre { "" } else { " --pre" };
                            out.push(format!(
                                "send.set {} {} {:.1}{flip}",
                                quote(&n.path),
                                s.to,
                                s.level_db
                            ));
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text("Remove this send")
                            .clicked()
                        {
                            out.push(format!("send.remove {} {}", quote(&n.path), s.to));
                        }
                    });
                });
            });
        }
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
                ui.label(RichText::new(&n.name).strong().size(t.size(3)));
                ui.label(RichText::new(&n.path).size(t.size(0)).color(t.muted));
                if n.id != MASTER {
                    self.patch_menu(ui, &n, out);
                }
                ui.add_space(t.gap(1));
                self.instrument_sections(ui, &n, out);
                section(ui, &t, "INSERTS").show(ui, |ui| {
                    self.strip_menu(ui, &n, out);
                    self.inspector_inserts(ui, &n, out);
                });
                if n.id == MASTER {
                    // The master's fader, mono and loudness live on its strip.
                    return;
                }
                section(ui, &t, "SENDS").show(ui, |ui| self.sends(ui, &n, out));
                section(ui, &t, "CHANNEL").show(ui, |ui| {
                    // Input and output first, as in a channel strip (UX fix 12).
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| self.input_picker(ui, &n, out));
                        ui.add_space(t.gap(2));
                        ui.vertical(|ui| self.output_picker(ui, &n, out));
                    });
                    ui.add_space(t.gap(1));
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            let height = (ui.available_height() - 60.0).clamp(140.0, 300.0);
                            let set = format!("fader.set {}", quote(&n.path));
                            let db = self.level_fader(
                                ui,
                                &n.id,
                                "inspector-fader",
                                n.fader_db,
                                &set,
                                height,
                                true,
                                out,
                            );
                            ui.label(RichText::new(db_text(db)).monospace().color(t.accent));
                            self.readout_button(ui, &n.id);
                            self.meter_point(ui, &n, out);
                        });
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| self.rms(ui, &n, out));
                            ui.add_space(t.gap(1));
                            ui.label(RichText::new("PAN").size(t.size(0) - 1.0).color(t.muted));
                            self.pan_knob(ui, &n, 44.0, out);
                            self.mono_switch(ui, &n, out);
                        });
                    });
                });
            }
            Left::Plugins => self.plugins_tab(ui, out),
        }
    }

    fn right_panel(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.horizontal(|ui| {
            for (tab, name) in [(Right::Loops, "Loops"), (Right::Lyrics, "Lyrics")] {
                if ui.selectable_label(self.right == tab, name).clicked() {
                    self.right = tab;
                }
            }
        });
        ui.separator();
        match self.right {
            Right::Loops => self.browser.show(ui, &t, &self.view, &self.edit, out),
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
        let sec = MixSections {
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
            + if sec.sends {
                3.0 * (row - 2.0) + 18.0
            } else {
                0.0
            };
        // Output (with I/O), pan with its readout, mono, R/M/S.
        let controls = if sec.io { 2.0 * row } else { 0.0 } + 40.0 + 16.0 + 2.0 * row + 10.0;
        // Level, readout, chip, name, BUS, frame margins.
        let below = 4.0 * row + 3.0 + 30.0;
        let height = (ui.available_height() - top - controls - below - 12.0).clamp(120.0, 900.0);

        let tree: Vec<(&str, usize)> = nodes.iter().map(|n| (n.id.as_str(), n.depth)).collect();
        let shown = edit::visible_rows(&tree, &self.edit.folded);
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
                        if frame.response.interact(Sense::click()).clicked() {
                            self.edit.selected_track = Some(n.id.clone());
                        }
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
                    for s in n.sends.iter().take(3) {
                        let pre = if s.pre { "pre" } else { "" };
                        ui.label(
                            RichText::new(format!("{} {:+.0}{pre}", s.name, s.level_db))
                                .size(t.size(0))
                                .color(t.text),
                        )
                        .on_hover_text(format!(
                            "send to {}: {:+.1} dB {}",
                            s.name,
                            s.level_db,
                            if s.pre { "pre-fader" } else { "post-fader" }
                        ));
                    }
                    if n.sends.len() > 3 {
                        ui.label(small(&format!("+{} more", n.sends.len() - 3)));
                    }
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
                ui.horizontal(|ui| self.rms(ui, n, out));
            },
        );
        let set = format!("fader.set {}", quote(&n.path));
        let db = self.level_fader(
            ui,
            &n.id,
            "strip-fader",
            n.fader_db,
            &set,
            height,
            labels,
            out,
        );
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
        let db = self.level_fader(
            ui,
            MASTER,
            "master-fader",
            self.view.master_fader_db,
            "master.fader",
            height,
            true,
            out,
        );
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
    pub(crate) fn rms(&self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = &self.theme;
        let p = quote(&n.path);
        if toggle(ui, t, Kind::Power, n.active, &n.name) {
            out.push(format!("track.active {p} {}", on_off(!n.active)));
        }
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

/// A section of a pane that folds away.
fn section(_ui: &egui::Ui, t: &Theme, title: &str) -> egui::CollapsingHeader<'static> {
    egui::CollapsingHeader::new(RichText::new(title).size(t.size(0)).color(t.muted).strong())
        .default_open(true)
}

/// A plugin or send slot: a grey row with its number.
/// The key the master's fader and meter go by (no node id looks like it).
pub(crate) const MASTER: &str = "\u{0}master";

/// Master insert slots shown on its strip (the inspector shows them all).
const FIRST_MASTER_SLOTS: usize = 4;

/// Which mixer sections are open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MixSections {
    pub io: bool,
    pub inserts: bool,
    pub sends: bool,
    /// Insert slots on every strip (the fullest strip's, so faders line up).
    pub slots: usize,
    /// A row for the instrument above the inserts (when any strip is an
    /// instrument track; the others leave it blank so faders line up).
    pub instrument: bool,
}

impl Default for MixSections {
    fn default() -> Self {
        MixSections {
            io: true,
            inserts: true,
            sends: true,
            slots: inserts::FIRST_SLOTS,
            instrument: false,
        }
    }
}

/// One of the song's numbers with its caption; `value` draws and answers for it.
fn readout_box(
    ui: &mut egui::Ui,
    t: &Theme,
    caption: &str,
    value: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    egui::Frame::new()
        .fill(t.bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(vec2(8.0, 2.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(caption).size(t.size(0) - 1.0).color(t.muted));
                value(ui)
            })
            .inner
        })
        .inner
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

fn readout(ui: &mut egui::Ui, t: &Theme, caption: &str, value: &str, topic: &str) {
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
        })
        .response
        .explains(topic);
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

    fn axes(&self, rect: egui::Rect) -> bl_edit::roll::Axes {
        bl_edit::roll::Axes {
            x0: rect.left() + crate::roll::KEYS - (self.left as f32) * self.ppt,
            px_per_tick: self.ppt,
            y0: rect.top(),
            top: self.top,
            row: self.row,
        }
    }
}

pub(crate) fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_web::Session;

    fn frame(app: &mut App, song: &mut Session, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1280.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
        assert!(!out.shapes.is_empty(), "the frame drew something");
        out.textures_delta.clear();
    }

    #[test]
    fn settings_show_the_audio_device_and_ask_the_shell_for_changes() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        // Ctrl+, and the command open it; drawn with nothing reported yet.
        app.run(&mut song, "settings", 0);
        assert!(app.settings_open);
        frame(&mut app, &mut song, &ctx, vec![]);
        app.set_audio_setup(AudioSetup {
            drivers: vec!["ALSA".into(), "JACK".into()],
            driver: "ALSA".into(),
            inputs: vec!["Built-in".into(), "Interface 2x2".into()],
            outputs: vec!["Built-in".into(), "Interface 2x2".into()],
            input: "Built-in".into(),
            output: "Built-in".into(),
            rates: vec![96_000, 44_100, 48_000, 48_000, 0, u32::MAX],
            rate: 48_000,
            buffers: vec![128, 256, 512],
            buffer: 256,
            input_channels: vec!["In 1".into(), "In 2".into()],
            output_channels: vec!["Out 1".into(), "Out 2\u{0}".into()],
            latency_ms: f32::NAN,
            error: String::new(),
        });
        assert_eq!(app.audio.rates, vec![44_100, 48_000, 96_000]);
        assert_eq!(app.audio.latency_ms, 0.0);
        assert_eq!(app.audio.output_channels[1], "Out 2");
        frame(&mut app, &mut song, &ctx, vec![]);
        // Changes are checked against what the device offers, then queued.
        app.run(
            &mut song,
            "audio --output \"interface 2x2\" --rate 96000 --buffer 128 --tone",
            0,
        );
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        assert_eq!(
            app.take_audio_requests(),
            vec![
                ("output".to_owned(), "Interface 2x2".to_owned()),
                ("rate".into(), "96000".into()),
                ("buffer".into(), "128".into()),
                ("tone".into(), String::new()),
            ]
        );
        for bad in [
            "audio --output Nowhere",
            "audio --rate 22050",
            "audio --buffer 100",
            "audio --rate 5",
            "audio --rate fast",
            "audio --driver \"\"",
            "audio --driver CoreAudio",
            "audio extra",
        ] {
            app.run(&mut song, bad, 0);
            assert!(app.answer.as_ref().unwrap().1, "{bad} should be refused");
        }
        assert!(app.take_audio_requests().is_empty());
        // A new driver's devices are the shell's to check.
        app.run(
            &mut song,
            "audio --driver jack --output \"Some JACK port\"",
            0,
        );
        assert_eq!(app.take_audio_requests().len(), 2);
        // A flood is bounded.
        for _ in 0..100 {
            app.run(&mut song, "audio --tone", 0);
        }
        assert!(app.take_audio_requests().len() <= 64);
        // A hostile report stays bounded; an error shows.
        app.set_audio_setup(AudioSetup {
            outputs: vec!["x".repeat(10_000); 5_000],
            error: "device busy".into(),
            ..Default::default()
        });
        assert!(app.audio.outputs.len() <= 256 && app.audio.outputs[0].len() <= 120);
        frame(&mut app, &mut song, &ctx, vec![]);
        // No flags: just opens the page.
        app.run(&mut song, "settings off", 0);
        app.run(&mut song, "audio", 0);
        assert!(app.settings_open);
        app.open_settings(false);
        assert!(!app.settings_open);
        assert_eq!(
            app.edit.keymap.action(bl_edit::Chord::cmd("Comma")),
            Some(bl_edit::Action::Settings)
        );
    }

    #[test]
    fn the_machine_budget_is_measured_set_kept_and_warns_calmly() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        assert!(app.budget >= 16.0 && !app.budget_set);
        // Set it below what the song needs: the notice shows, nothing is refused.
        app.run(&mut song, "budget 16", 0);
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        assert_eq!(app.budget, 16.0);
        assert!(app.song_cost() > 14.4);
        frame(&mut app, &mut song, &ctx, vec![]);
        app.run(&mut song, "track.add audio More", 0);
        assert!(!app.answer.as_ref().unwrap().1);
        // While it plays comfortably it says nothing; a strained engine says so.
        app.set_live_load(Some(0.2));
        assert_eq!(
            crate::budget::advice(app.song_cost(), app.budget, app.live_load),
            crate::budget::Advice::Fine
        );
        app.set_live_load(Some(f32::NAN));
        assert_eq!(app.live_load, None);
        app.set_live_load(Some(9.0));
        assert_eq!(app.live_load, Some(1.0));
        frame(&mut app, &mut song, &ctx, vec![]);
        // Kept across a restart; bad values are refused or skipped.
        let prefs = app.prefs();
        let mut again = App::new(&song);
        again.apply_prefs(&prefs);
        assert!(again.budget_set && again.budget == 16.0);
        for bad in ["budget 0", "budget -5", "budget lots", "budget 99999999999"] {
            app.run(&mut song, bad, 0);
            assert!(app.answer.as_ref().unwrap().1, "{bad} should be refused");
        }
        again.apply_prefs("budget=NaN\nbudget=1e30\nbudget=3\n");
        assert_eq!(again.budget, 16.0);
        // Measured again on request, and then not saved.
        app.run(&mut song, "budget auto", 0);
        assert!(!app.budget_set && !app.prefs().contains("budget="));
    }

    #[test]
    fn overlapping_clips_draw_on_top_with_their_crossfade_and_undo() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let find = |app: &App| {
            app.view
                .nodes
                .iter()
                .find(|n| n.name == "Kick In")
                .unwrap()
                .clone()
        };
        let kick = find(&app).clips[0].clone();
        assert!(find(&app).crossfades.is_empty() || find(&app).clips.len() > 1);
        // A copy laid over the second half of it: it goes on top, and the
        // join gets a crossfade.
        app.run(&mut song, &format!("clip.duplicate {}", kick.id), 0);
        let dup = find(&app)
            .clips
            .iter()
            .find(|c| c.id != kick.id)
            .unwrap()
            .id
            .clone();
        app.run(
            &mut song,
            &format!("clip.move {dup} {}", kick.start + kick.length / 2),
            0,
        );
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        let n = find(&app);
        let top = n.clips.iter().find(|c| c.id == dup).unwrap();
        let under = n.clips.iter().find(|c| c.id == kick.id).unwrap();
        assert!(top.layer > under.layer);
        let x = n
            .crossfades
            .iter()
            .find(|x| x.in_clip == dup)
            .expect("a crossfade at the join");
        assert_eq!(x.out_clip, kick.id);
        assert_eq!(x.start, top.start);
        assert_eq!(
            x.length,
            (f64::from(app.view.sample_rate) * bl_model::JOIN_CROSSFADE_MS / 1000.0).round() as i64
        );
        // Drawn, with the pointer over the zone and away.
        frame(&mut app, &mut song, &ctx, vec![]);
        frame(
            &mut app,
            &mut song,
            &ctx,
            vec![egui::Event::PointerMoved(egui::pos2(640.0, 300.0))],
        );
        // Moving the original puts it on top: the crossfade moves to its end.
        app.run(
            &mut song,
            &format!("clip.move {} {}", kick.id, kick.start),
            0,
        );
        let n = find(&app);
        let x = n
            .crossfades
            .iter()
            .find(|x| x.out_clip == kick.id)
            .expect("a crossfade before the join");
        assert_eq!(x.start + x.length, kick.end());
        app.run(&mut song, "undo", 0);
        app.run(&mut song, "undo", 0);
        app.run(&mut song, "undo", 0);
        assert_eq!(find(&app).clips.len(), 1);
        assert!(find(&app).crossfades.is_empty());
        frame(&mut app, &mut song, &ctx, vec![]);
    }

    #[test]
    fn a_folded_stack_shows_its_clips_and_moves_those_in_range_together() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let find = |app: &App, name: &str| {
            app.view
                .nodes
                .iter()
                .find(|n| n.name == name)
                .unwrap()
                .clone()
        };
        let kick = find(&app, "Kick In").clips[0].id.clone();
        // A second clip, on the snare, over the kick's range.
        app.run(&mut song, &format!("clip.duplicate {kick}"), 0);
        let dup = find(&app, "Kick In").clips[1].id.clone();
        app.run(
            &mut song,
            &format!("clip.move {dup} 0 --to \"Drums/Snare Top\""),
            0,
        );
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        let drums = find(&app, "Drums").id;
        app.edit.folded.insert(drums);
        frame(&mut app, &mut song, &ctx, vec![]);
        let hit = app
            .edit
            .hits
            .iter()
            .find(|h| h.clip.id == kick)
            .expect("the kick's clip is on the folded lane");
        assert_eq!(hit.group, std::slice::from_ref(&dup));
        // A muted, coloured clip still draws there.
        app.run(&mut song, &format!("clip.mute {dup} on"), 0);
        app.run(&mut song, &format!("clip.colour {dup} green"), 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        // Moving them together: one command, both move, one undo.
        app.run(&mut song, &format!("clip.move {kick},{dup} 48000"), 0);
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        assert_eq!(find(&app, "Kick In").clips[0].start, 48_000);
        assert_eq!(find(&app, "Snare Top").clips[0].start, 48_000);
        app.run(&mut song, "undo", 0);
        assert_eq!(find(&app, "Snare Top").clips[0].start, 0);
        assert_eq!(find(&app, "Kick In").clips[0].start, 0);
    }

    #[test]
    fn low_latency_switches_comes_on_when_armed_and_shows_what_changed() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        assert!(!app.low_latency_now());
        app.run(&mut song, "lowlatency", 0);
        assert!(app.low_latency_now());
        app.run(&mut song, "ll off", 0);
        assert!(!app.low_latency_now());
        // Auto: on by itself while a track is armed, kept in the preferences.
        app.run(&mut song, "lowlatency --auto on", 0);
        assert!(!app.low_latency_now(), "auto alone doesn't switch it on");
        app.run(&mut song, "arm \"Vox Lead\" on", 0);
        assert!(app.low_latency_now());
        let mut again = App::new(&song);
        again.apply_prefs(&app.prefs());
        assert!(again.low_latency_auto);
        app.run(&mut song, "lowlatency maybe", 0);
        assert!(app.answer.as_ref().unwrap().1, "a bad word is refused");
        // The engine's report, hostile values included, draws.
        app.set_low_latency_report(f32::NAN, 1e30, vec!["Vox: Limiter".into(); 10_000]);
        assert_eq!(app.low_latency_report.0, 0.0);
        assert!(app.low_latency_report.1 <= 10_000.0 && app.low_latency_report.2.len() <= 256);
        frame(&mut app, &mut song, &ctx, vec![]);
        // Alt+L from the keymap.
        assert_eq!(
            bl_edit::Keymap::default().action(bl_edit::Chord::alt("L")),
            Some(bl_edit::Action::LowLatency)
        );
    }

    #[test]
    fn freezing_asks_the_shell_and_unfreezing_is_an_edit() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.run(&mut song, "track.freeze \"Vox Lead\"", 0);
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        app.run(&mut song, "freeze \"Vox Lead\" on", 0);
        let vox = app
            .view
            .nodes
            .iter()
            .find(|n| n.name == "Vox Lead")
            .unwrap()
            .id
            .clone();
        assert_eq!(
            app.take_freeze_requests(),
            std::slice::from_ref(&vox),
            "asked once"
        );
        for bad in [
            "track.freeze Drums",
            "track.freeze Nobody",
            "track.freeze \"Vox Lead\" off",
            "track.unfreeze \"Vox Lead\"",
            "track.freeze \"Vox Lead\" maybe",
        ] {
            app.run(&mut song, bad, 0);
            assert!(app.answer.as_ref().unwrap().1, "{bad} is refused");
        }
        assert!(app.take_freeze_requests().is_empty());
        // As the shell would record it: frozen, then edited (out of date), then unfrozen.
        let mut p = bl_model::Project::load(&song.save().unwrap(), None).unwrap();
        p.set_frozen(vox.parse().unwrap(), Some(("frozen-a", 48_000)))
            .unwrap();
        song = Session::load(&p.save().unwrap()).unwrap();
        app = App::new(&song);
        app.run(&mut song, "fader.set \"Vox Lead\" -3", 0);
        let state = |app: &App| {
            app.view
                .nodes
                .iter()
                .find(|n| n.name == "Vox Lead")
                .unwrap()
                .frozen
        };
        assert_eq!(state(&app), 1);
        frame(&mut app, &mut song, &ctx, vec![]);
        app.run(&mut song, "insert.add \"Vox Lead\" eq", 0);
        assert_eq!(state(&app), 2);
        frame(&mut app, &mut song, &ctx, vec![]);
        app.run(&mut song, "track.freeze \"Vox Lead\" off", 0);
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        assert_eq!(state(&app), 0);
        app.run(&mut song, "undo", 0);
        assert_eq!(state(&app), 2);
    }

    #[test]
    fn draws_both_views_and_runs_commands() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        frame(&mut app, &mut song, &ctx, vec![]);
        app.tab = View::Mixer;
        frame(&mut app, &mut song, &ctx, vec![]);
        let i = app
            .view
            .nodes
            .iter()
            .position(|n| !is_stack(n))
            .expect("the demo has a track");
        let path = app.view.nodes[i].path.clone();
        app.run(&mut song, &format!("arm {} on", quote(&path)), 0);
        assert!(app.view.nodes[i].armed, "{:?}", app.answer);
        let stack = app
            .view
            .nodes
            .iter()
            .position(is_stack)
            .expect("the demo has a stack");
        app.run(
            &mut song,
            &format!("arm {} on", quote(&app.view.nodes[stack].path.clone())),
            0,
        );
        assert!(app.answer.as_ref().unwrap().1, "stacks cannot be armed");
        app.run(&mut song, "click always", 0);
        assert_eq!(app.view.click, "always");
        app.run(&mut song, "not a command", 0);
        assert!(
            app.answer.as_ref().unwrap().1,
            "refused commands are shown as refused"
        );
        frame(&mut app, &mut song, &ctx, vec![]);
    }

    #[test]
    fn piano_roll_in_place_on_tall_tracks_and_in_its_window() {
        let mut song = Session::empty().unwrap();
        song.run("track.add instrument Keys", 0).unwrap();
        song.run("clip.new Keys 0 4s", 0).unwrap();
        for l in ["note.add Keys#1 C4 0 1", "note.add Keys#1 G4 1 1/2"] {
            song.run(l, 0).unwrap();
        }
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        let keys = app.view.nodes[0].id.clone();
        let clip = app.view.nodes[0].clips[0].id.clone();
        app.edit.heights.insert(keys.clone(), 240.0);
        frame(&mut app, &mut song, &ctx, vec![]);
        frame(&mut app, &mut song, &ctx, vec![]);
        // The roll window needs a selected MIDI clip; without one it says so.
        app.run(&mut song, "roll", 0);
        assert!(app.roll_open);
        frame(&mut app, &mut song, &ctx, vec![]);
        app.edit.selected_clip = Some(clip);
        frame(&mut app, &mut song, &ctx, vec![]);
        app.run(&mut song, "roll off", 0);
        assert!(!app.roll_open);
        app.run(&mut song, "step.input", 0);
        assert!(app.live.stepping(), "{:?}", app.answer);
        app.run(&mut song, "step.input --length 1/8", 0);
        assert_eq!(app.answer.as_ref().unwrap().0, "Step length 1/32");
        app.run(&mut song, "step.input off", 0);
        assert!(!app.live.stepping());
    }

    #[test]
    fn hostile_track_names_quote_safely() {
        assert_eq!(quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        let mut song = Session::empty().unwrap();
        let mut app = App::new(&song);
        app.run(&mut song, r#"track.add audio "we\"ird \\ name""#, 0);
        let p = app.view.nodes[0].path.clone();
        app.run(&mut song, &format!("mute {} on", quote(&p)), 0);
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

    fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key(k: egui::Key) -> egui::Event {
        egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn clip_now(app: &App, id: &str) -> Option<bl_web::ClipView> {
        app.view
            .nodes
            .iter()
            .flat_map(|n| n.clips.iter())
            .find(|c| c.id == id)
            .cloned()
    }

    /// Drag from `from` to `to` over several frames, as a hand would.
    fn drag(
        app: &mut App,
        song: &mut Session,
        ctx: &egui::Context,
        from: egui::Pos2,
        to: egui::Pos2,
    ) {
        frame(app, song, ctx, vec![egui::Event::PointerMoved(from)]);
        frame(app, song, ctx, vec![press(from, true)]);
        for k in 1..=4 {
            let p = from + (to - from) * (k as f32 / 4.0);
            frame(app, song, ctx, vec![egui::Event::PointerMoved(p)]);
        }
        frame(app, song, ctx, vec![press(to, false)]);
        frame(app, song, ctx, vec![]);
    }

    /// Where `text` was drawn in the last frame, if anywhere.
    fn drawn_at(
        app: &mut App,
        song: &mut Session,
        ctx: &egui::Context,
        text: &str,
    ) -> Option<egui::Rect> {
        fn find(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
        out.textures_delta.clear();
        out.shapes.iter().find_map(|c| find(&c.shape, text))
    }

    #[test]
    fn clicking_a_track_name_selects_the_track() {
        // UX fix 8: the name label used to take the click.
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        for name in ["Gtr L", "Bass Synth", "Snare Top"] {
            let at = drawn_at(&mut app, &mut song, &ctx, name)
                .expect(name)
                .center();
            frame(
                &mut app,
                &mut song,
                &ctx,
                vec![egui::Event::PointerMoved(at)],
            );
            frame(&mut app, &mut song, &ctx, vec![press(at, true)]);
            frame(&mut app, &mut song, &ctx, vec![press(at, false)]);
            frame(&mut app, &mut song, &ctx, vec![]);
            let sel = app.edit.selected_track.clone();
            let picked = app
                .view
                .nodes
                .iter()
                .find(|n| Some(&n.id) == sel.as_ref())
                .map(|n| n.name.clone());
            assert_eq!(picked.as_deref(), Some(name));
        }
    }

    #[test]
    fn the_selected_tracks_fader_moves_in_the_mixer_and_the_inspector() {
        // Both faders show the selected track; dragging one must not be
        // undone each frame by the other (they share the live level).
        for inspector in [false, true] {
            let mut song = Session::demo().unwrap();
            let mut app = App::new(&song);
            let ctx = egui::Context::default();
            app.tab = View::Mixer;
            let n = app
                .view
                .nodes
                .iter()
                .find(|n| !is_stack(n))
                .unwrap()
                .clone();
            app.edit.selected_track = Some(n.id.clone());
            frame(&mut app, &mut song, &ctx, vec![]);
            frame(&mut app, &mut song, &ctx, vec![]);
            let rects: Vec<egui::Rect> = app
                .fader_hits
                .iter()
                .filter(|h| h.0 == n.id)
                .map(|h| h.1)
                .collect();
            assert_eq!(
                rects.len(),
                2,
                "mixer and inspector both show it: {:?}",
                app.fader_hits
            );
            // The inspector is drawn first (it's on the left).
            let r = if inspector { rects[0] } else { rects[1] };
            let cap = egui::pos2(
                r.right() - 8.0,
                r.bottom() - 8.0 - (r.height() - 16.0) * crate::taper::db_to_pos(n.fader_db) as f32,
            );
            drag(&mut app, &mut song, &ctx, cap, cap - vec2(0.0, 80.0));
            let after = app
                .view
                .nodes
                .iter()
                .find(|x| x.id == n.id)
                .unwrap()
                .fader_db;
            assert!(
                after > n.fader_db + 3.0,
                "dragging the {} fader up 80 px raised it ({} -> {after} dB)",
                if inspector { "inspector" } else { "mixer" },
                n.fader_db
            );
        }
    }

    #[test]
    fn the_master_strip_sets_the_master_fader() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.tab = View::Mixer;
        frame(&mut app, &mut song, &ctx, vec![]);
        frame(&mut app, &mut song, &ctx, vec![]);
        let r = app
            .fader_hits
            .iter()
            .find(|h| h.0 == MASTER)
            .expect("the master strip has a fader")
            .1;
        let cap = egui::pos2(
            r.right() - 8.0,
            r.bottom() - 8.0 - (r.height() - 16.0) * crate::taper::db_to_pos(0.0) as f32,
        );
        drag(&mut app, &mut song, &ctx, cap, cap + vec2(0.0, 60.0));
        assert!(
            app.view.master_fader_db < -3.0,
            "dragged down: {}",
            app.view.master_fader_db
        );
    }

    #[test]
    fn the_mixer_survives_many_strips_and_any_window() {
        let mut song = Session::empty().unwrap();
        let mut app = App::new(&song);
        for i in 0..300 {
            app.run(&mut song, &format!("track.add audio T{i}"), 0);
        }
        app.tab = View::Mixer;
        let ctx = egui::Context::default();
        for (w, h) in [
            (1280.0, 800.0),
            (320.0, 200.0),
            (4000.0, 2400.0),
            (1.0, 1.0),
        ] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
            out.textures_delta.clear();
        }
        // Folding every section and resetting meters is just state.
        app.mix_sections = MixSections {
            io: false,
            inserts: false,
            sends: false,
            slots: 5,
            instrument: false,
        };
        frame(&mut app, &mut song, &ctx, vec![]);
    }

    #[test]
    fn dragging_clips_moves_and_trims_them() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        // The whole width for the edit window, and short rows, so clips are big enough to grab.
        app.panes = Panes {
            left: false,
            right: false,
            command: true,
        };
        app.edit.row_height = 44.0;
        frame(&mut app, &mut song, &ctx, vec![]);
        frame(&mut app, &mut song, &ctx, vec![]);
        let hit = app
            .edit
            .hits
            .iter()
            .find(|h| {
                h.rect.width() > 80.0
                    && h.rect.height() > 30.0
                    && app.edit.lanes.contains_rect(h.rect)
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "no grabbable clip; lanes {:?}, hits {:?}",
                    app.edit.lanes,
                    app.edit.hits.iter().map(|h| h.rect).collect::<Vec<_>>()
                )
            });
        let spp = app.edit.timeline.samples_per_px;
        // Bottom half, away from the edges: move.
        let from = egui::pos2(hit.rect.center().x, hit.rect.bottom() - 6.0);
        drag(&mut app, &mut song, &ctx, from, from + vec2(40.0, 0.0));
        let moved = clip_now(&app, &hit.clip.id).expect("still there");
        let expected = hit.clip.start as f64 + 40.0 * spp;
        assert!(
            (moved.start as f64 - expected).abs() <= 2.0 * spp,
            "moved to {} not about {expected} ({:?})",
            moved.start,
            app.answer
        );
        assert_eq!(moved.length, hit.clip.length, "a move keeps the length");

        // Right edge, lower part: trim the end back.
        frame(&mut app, &mut song, &ctx, vec![]);
        let hit = app
            .edit
            .hits
            .iter()
            .find(|h| h.clip.id == moved.id)
            .cloned()
            .unwrap();
        let edge = egui::pos2(hit.rect.right() - 2.0, hit.rect.bottom() - 6.0);
        drag(&mut app, &mut song, &ctx, edge, edge - vec2(30.0, 0.0));
        let trimmed = clip_now(&app, &hit.clip.id).unwrap();
        assert_eq!(
            trimmed.start, moved.start,
            "trimming the end keeps the start"
        );
        assert!(trimmed.length < moved.length, "{:?}", app.answer);
        // One undo per gesture.
        app.run(&mut song, "undo", 0);
        assert_eq!(clip_now(&app, &hit.clip.id).unwrap().length, moved.length);
    }

    /// A clip wide enough to grab, in full view, on a track of `kind`.
    fn grabbable(app: &App, kind: &str) -> crate::edit::ClipHit {
        app.edit
            .hits
            .iter()
            .find(|h| {
                h.rect.width() > 100.0
                    && h.rect.right() + 200.0 < app.edit.lanes.right()
                    && app.edit.lanes.contains_rect(h.rect)
                    && app
                        .view
                        .nodes
                        .iter()
                        .any(|n| n.id == h.track && n.kind == kind)
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "no {kind} clip to grab; lanes {:?}, scroll {}, clips {:?}",
                    app.edit.lanes,
                    app.edit.scroll_y,
                    app.edit.hits.iter().map(|h| h.rect).collect::<Vec<_>>()
                )
            })
    }

    /// The edit window at `row` high, zoomed out so there's room to drag.
    fn edit_window(row: f32) -> (Session, App, egui::Context) {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.panes = Panes {
            left: false,
            right: false,
            command: true,
        };
        app.edit.row_height = row;
        for _ in 0..2 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        app.edit.timeline.samples_per_px *= 1.6;
        frame(&mut app, &mut song, &ctx, vec![]);
        (song, app, ctx)
    }

    #[test]
    fn dragging_the_top_right_corner_loops_a_clip_even_on_the_shortest_track() {
        for row in [crate::edit::ROW_MIN, 44.0] {
            let (mut song, mut app, ctx) = edit_window(row);
            let hit = grabbable(&app, "audio_track");
            let spp = app.edit.timeline.samples_per_px;
            // The very corner, where a fade used to be. Nearly one more
            // time round: it lands on the whole repeat.
            let corner = hit.rect.right_top() + vec2(-2.0, 2.0);
            let by = hit.clip.length as f64 / spp - 5.0;
            drag(
                &mut app,
                &mut song,
                &ctx,
                corner,
                corner + vec2(by as f32, 0.0),
            );
            let now = clip_now(&app, &hit.clip.id).unwrap();
            assert_eq!(
                (now.length, now.repeat_length),
                (hit.clip.length * 2, hit.clip.length),
                "row {row}: {:?}",
                app.answer
            );
            assert_eq!(
                (now.fade_out, now.start),
                (hit.clip.fade_out, hit.clip.start)
            );
            // Its times and notches are drawn, and back again plays it once.
            frame(&mut app, &mut song, &ctx, vec![]);
            let r = app
                .edit
                .hits
                .iter()
                .find(|h| h.clip.id == now.id)
                .unwrap()
                .rect;
            let corner = r.right_top() + vec2(-2.0, 2.0);
            drag(
                &mut app,
                &mut song,
                &ctx,
                corner,
                corner - vec2(by as f32 + 60.0, 0.0),
            );
            let back = clip_now(&app, &hit.clip.id).unwrap();
            assert_eq!((back.length, back.repeat_length), (hit.clip.length, 0));
            // One undo per drag.
            app.run(&mut song, "undo", 0);
            assert_eq!(clip_now(&app, &hit.clip.id).unwrap().length, now.length);
        }
    }

    #[test]
    fn every_tool_on_a_clips_edge_can_be_grabbed_and_names_itself() {
        let (mut song, mut app, ctx) = edit_window(44.0);
        let hit = grabbable(&app, "audio_track");
        let r = hit.rect;
        let fades = bl_edit::zones::ClipBox {
            x: r.left(),
            y: r.top(),
            w: r.width(),
            h: r.height(),
        };
        let spp = app.edit.timeline.samples_per_px;
        let px = |s: i64| (s as f64 / spp) as f32;
        let [_, out] = fades
            .fade_handles((px(hit.clip.fade_in), px(hit.clip.fade_out)))
            .unwrap();
        let fade = egui::pos2(out.x + out.w / 2.0, out.y + out.h / 2.0);
        for (at, name) in [
            (r.right_top() + vec2(-3.0, 3.0), "Loop"),
            (r.right_bottom() + vec2(-3.0, -3.0), "Trim"),
            (r.left_top() + vec2(3.0, 3.0), "Trim"),
            (fade, "Fade out"),
        ] {
            frame(
                &mut app,
                &mut song,
                &ctx,
                vec![egui::Event::PointerMoved(at)],
            );
            assert!(
                drawn_at_pointer(&mut app, &mut song, &ctx, name),
                "{name} at {at:?}"
            );
        }
        // Dragging the fade handle in 40 px makes the fade 40 px longer.
        drag(&mut app, &mut song, &ctx, fade, fade - vec2(40.0, 0.0));
        let now = clip_now(&app, &hit.clip.id).unwrap();
        assert_eq!((now.length, now.repeat_length), (hit.clip.length, 0));
        let grew = (now.fade_out - hit.clip.fade_out) as f64 / spp;
        assert!((grew - 40.0).abs() < 2.0, "{grew} px: {:?}", app.answer);
    }

    /// `text` is drawn with the pointer left where it is.
    fn drawn_at_pointer(
        app: &mut App,
        song: &mut Session,
        ctx: &egui::Context,
        text: &str,
    ) -> bool {
        drawn_at(app, song, ctx, text).is_some()
    }

    #[test]
    fn a_midi_clip_with_an_open_roll_loops_from_its_corner_and_moves_by_its_top() {
        let (mut song, mut app, ctx) = edit_window(150.0);
        for line in [
            "track.add instrument Keys",
            "clip.new Keys 1s 8s",
            "note.add Keys#1 A4 1 1",
        ] {
            app.run(&mut song, line, 0);
        }
        // Bring it into view: the last track. The view settles its scroll
        // with the pointer over it.
        frame(&mut app, &mut song, &ctx, vec![]);
        let over = vec![egui::Event::PointerMoved(app.edit.lanes.center())];
        app.edit.scroll_y = 1e9;
        frame(&mut app, &mut song, &ctx, over);
        for _ in 0..2 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        let hit = grabbable(&app, "instrument_track");
        assert!(hit.rolled);
        let corner = hit.rect.right_top() + vec2(-3.0, 30.0);
        drag(&mut app, &mut song, &ctx, corner, corner + vec2(90.0, 0.0));
        let now = clip_now(&app, &hit.clip.id).unwrap();
        assert!(now.repeat_length > 0, "{:?}", app.answer);
        assert_eq!(now.notes, hit.clip.notes, "the notes are untouched");
        let top = egui::pos2(hit.rect.center().x, hit.rect.top() + 6.0);
        drag(&mut app, &mut song, &ctx, top, top + vec2(30.0, 0.0));
        let moved = clip_now(&app, &hit.clip.id).unwrap();
        assert!(moved.start > now.start, "{:?}", app.answer);
        assert_eq!(moved.length, now.length);
    }

    #[test]
    fn keys_edit_the_selected_clip() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        frame(&mut app, &mut song, &ctx, vec![]);
        let c = app
            .view
            .nodes
            .iter()
            .flat_map(|n| n.clips.iter())
            .next()
            .cloned()
            .unwrap();
        let count = |app: &App| app.view.nodes.iter().map(|n| n.clips.len()).sum::<usize>();
        let before = count(&app);
        app.edit.selected_clip = Some(c.id.clone());
        app.edit.cursor = c.start + c.length / 2;
        frame(&mut app, &mut song, &ctx, vec![key(egui::Key::X)]);
        assert_eq!(
            count(&app),
            before + 1,
            "X splits at the cursor: {:?}",
            app.answer
        );
        // Single-key mode off: letters do nothing.
        app.edit.keymap.single_key = false;
        frame(&mut app, &mut song, &ctx, vec![key(egui::Key::X)]);
        assert_eq!(count(&app), before + 1);
        app.edit.keymap.single_key = true;
        // T cycles the tool, E the mode; ? opens the keys.
        frame(
            &mut app,
            &mut song,
            &ctx,
            vec![
                key(egui::Key::T),
                key(egui::Key::E),
                key(egui::Key::Questionmark),
            ],
        );
        assert_eq!(app.edit.tool, bl_edit::Tool::Trim);
        assert_eq!(app.edit.mode, bl_edit::EditMode::Grid);
        assert!(app.edit.cheat_sheet);
        frame(&mut app, &mut song, &ctx, vec![]);
        // Q nudges right by the grid.
        app.edit.selected_clip = Some(c.id.clone());
        let was = clip_now(&app, &c.id).unwrap().start;
        frame(&mut app, &mut song, &ctx, vec![key(egui::Key::Q)]);
        assert!(
            clip_now(&app, &c.id).unwrap().start > was,
            "{:?}",
            app.answer
        );
        // Space: playback lives in the desktop app; says so, changes nothing.
        let snap = app.view.nodes.clone();
        frame(&mut app, &mut song, &ctx, vec![key(egui::Key::Space)]);
        assert_eq!(app.view.nodes.len(), snap.len());
    }

    #[test]
    fn panes_fold_and_preferences_survive_damage() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.panes = Panes {
            left: false,
            right: false,
            command: false,
        };
        app.edit.row_height = 120.0;
        app.edit.keymap.preset = bl_edit::Preset::ArrangerFirst;
        frame(&mut app, &mut song, &ctx, vec![]);
        let saved = app.prefs();
        let mut other = App::new(&Session::demo().unwrap());
        other.apply_prefs(&saved);
        assert_eq!(other.panes, app.panes);
        assert_eq!(other.edit.row_height, 120.0);
        assert_eq!(other.edit.keymap.preset, bl_edit::Preset::ArrangerFirst);
        // Folded stacks: Drums folded hides its five tracks' clips from the edit window.
        let drums = app.view.nodes[0].id.clone();
        app.panes = Panes::default();
        frame(&mut app, &mut song, &ctx, vec![]);
        let open = app.edit.hits.len();
        app.edit.folded.insert(drums.clone());
        frame(&mut app, &mut song, &ctx, vec![]);
        // Their clips show on the stack's own lane (§2p), each once.
        let mut ids: Vec<&str> = app.edit.hits.iter().map(|h| h.clip.id.as_str()).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "a folded stack's clip is hit once");
        assert!(app.edit.hits.len() <= open);
        let mut again = App::new(&Session::demo().unwrap());
        again.apply_prefs(&app.prefs());
        assert!(again.edit.folded.contains(&drums));
        again.apply_prefs("folded=,,\u{0},");
        assert!(again.edit.folded.iter().all(|id| !id.is_empty()));
        other.apply_prefs(
            "row_height=NaN\nrow_height=1e30\nleft=maybe\nkeys=nope\n=\n\u{0}\ngrid=1/7",
        );
        assert_eq!(other.edit.row_height, crate::edit::ROW_MAX);
        assert!(!other.panes.left);
        frame(&mut other, &mut song, &ctx, vec![]);
    }

    /// An app with a shell that can play sounds, after its first frames.
    fn browsing() -> (Session, App, egui::Context) {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        app.browser.audible = true;
        let ctx = egui::Context::default();
        app.run(&mut song, "song.key C minor", 0);
        app.run(&mut song, "song.tempo 120", 0);
        for _ in 0..3 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        app.browser.take_asks();
        app.dirty = false;
        (song, app, ctx)
    }

    fn click(app: &mut App, song: &mut Session, ctx: &egui::Context, at: egui::Pos2) {
        frame(app, song, ctx, vec![egui::Event::PointerMoved(at)]);
        frame(app, song, ctx, vec![press(at, true)]);
        frame(app, song, ctx, vec![press(at, false)]);
        frame(app, song, ctx, vec![]);
    }

    use crate::browser::{PreviewAsk, PreviewRequest, PreviewStatus};

    #[test]
    fn clicking_a_sound_plays_it_in_the_songs_key_and_tempo_and_follows_changes() {
        let (mut song, mut app, ctx) = browsing();
        // 128 BPM, F# minor.
        let row = drawn_at(&mut app, &mut song, &ctx, "Glass Bells_128_F#m").expect("it's listed");
        click(&mut app, &mut song, &ctx, row.center());
        let playing = |app: &mut App| match app.browser.take_asks().pop() {
            Some(PreviewAsk::Play(PreviewRequest { stretch, once, .. })) => {
                assert!(!once);
                Some((stretch.speed, stretch.transpose))
            }
            _ => None,
        };
        assert_eq!(playing(&mut app), Some((0.9375, 6)));
        assert!(!app.dirty, "hearing a sound doesn't change the song");
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(playing(&mut app), None, "asked once");
        app.run(&mut song, "song.tempo 110", 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(playing(&mut app), Some((0.859375, 6)));
        app.run(&mut song, "song.key D minor", 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(playing(&mut app), Some((0.859375, -4)));
        app.run(&mut song, "loop.follow tempo off", 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(playing(&mut app), Some((1.0, -4)));
        // The next one down with the arrow keys; Escape stops.
        frame(&mut app, &mut song, &ctx, vec![key(egui::Key::ArrowUp)]);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert!(app.browser.previewing().unwrap().contains("Fuzz Bass"));
        app.browser.take_asks();
        frame(&mut app, &mut song, &ctx, vec![key(egui::Key::Escape)]);
        assert_eq!(app.browser.take_asks(), vec![PreviewAsk::Stop]);
        assert_eq!(app.browser.previewing(), None);
    }

    #[test]
    fn a_one_shot_plays_once_and_the_bar_forgets_it() {
        let (mut song, mut app, ctx) = browsing();
        let path = "Demo sounds (names only)/Drums/Hits/Clap Room.wav";
        app.run(&mut song, &format!("loop.play {}", quote(path)), 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        let asks = app.browser.take_asks();
        assert!(matches!(&asks[..], [PreviewAsk::Play(r)] if r.once && r.stretch.is_none()));
        app.browser.set_status(PreviewStatus {
            path: path.into(),
            ..Default::default()
        });
        for t in 1..80 {
            let input = egui::RawInput {
                time: Some(10.0 + f64::from(t) * 0.02),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
            out.textures_delta.clear();
        }
        assert_eq!(app.browser.previewing(), None);
        assert!(app.browser.take_asks().is_empty(), "nothing to stop");
        // A file the library doesn't have goes by its name.
        app.run(&mut song, "loop.play \"/x/Groove_60_Gm.wav\"", 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        let asks = app.browser.take_asks();
        assert!(
            matches!(&asks[..], [PreviewAsk::Play(r)] if r.stretch.transpose == 5),
            "{asks:?}"
        );
        // No audio here: it says so rather than doing nothing.
        app.browser.audible = false;
        app.run(&mut song, "loop.play x.wav", 0);
        assert!(app.answer.as_ref().unwrap().1);
    }

    #[test]
    fn dragging_a_sound_to_a_track_imports_what_was_heard_on_the_grid() {
        let (mut song, mut app, ctx) = browsing();
        let row = drawn_at(&mut app, &mut song, &ctx, "Glass Bells_128_F#m").unwrap();
        let audio = |app: &App, kind: &str| {
            app.edit.rows.iter().find_map(|(id, r)| {
                let n = app.view.nodes.iter().find(|n| n.id == *id)?;
                (n.kind == kind).then(|| (n.path.clone(), r.center().y))
            })
        };
        let (_, y) = audio(&app, "audio_track").unwrap();
        let x = app.edit.lanes.left() + 203.0;
        // The page can't keep audio, so the import is refused, by name, and
        // the song stays as it was.
        let before = song.view();
        drag(&mut app, &mut song, &ctx, row.center(), egui::pos2(x, y));
        let (said, bad) = app.answer.clone().unwrap();
        assert!(bad && said.contains("project folder"), "{said}");
        assert_eq!(song.view().nodes.len(), before.nodes.len());
        let snapped = app.edit.drop_at(&app.view, x, false);
        let beat = i64::from(app.view.sample_rate) / 2;
        assert_eq!(snapped % beat, 0);
        assert_ne!(app.edit.drop_at(&app.view, x, true) % beat, 0);
        // Dropped somewhere that isn't a track: nothing happens.
        app.answer = None;
        drag(
            &mut app,
            &mut song,
            &ctx,
            row.center(),
            egui::pos2(60.0, 300.0),
        );
        assert_eq!(app.answer, None);
    }

    #[test]
    fn a_narrow_window_shows_the_side_pane_opened_last() {
        let song = Session::demo().unwrap();
        let mut app = App::new(&song);
        assert_eq!(app.sides(1280.0), (true, true));
        assert_eq!(app.sides(1000.0), (true, false));
        app.right_last = true;
        assert_eq!(app.sides(1000.0), (false, true));
        app.panes.right = false;
        assert_eq!(app.sides(1000.0), (true, false));
        assert_eq!(app.sides(600.0), (false, false));
    }

    #[test]
    fn searching_filters_and_stars_narrow_the_list() {
        let (mut song, mut app, ctx) = browsing();
        let at = drawn_at(&mut app, &mut song, &ctx, "Search sounds").unwrap();
        click(&mut app, &mut song, &ctx, at.center());
        frame(
            &mut app,
            &mut song,
            &ctx,
            vec![egui::Event::Text("kick".into())],
        );
        for _ in 0..2 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        assert!(drawn_at(&mut app, &mut song, &ctx, "2 sounds").is_some());
        assert!(drawn_at(&mut app, &mut song, &ctx, "Kick Deep").is_some());
        assert!(drawn_at(&mut app, &mut song, &ctx, "Glass Bells_128_F#m").is_none());
        // Starring isn't a change to the song.
        app.run(
            &mut song,
            "library.favourite \"Demo sounds (names only)/Drums/Hits/Kick Deep.wav\"",
            0,
        );
        assert!(!app.dirty);
        let at = drawn_at(&mut app, &mut song, &ctx, "★ Favourites").unwrap();
        click(&mut app, &mut song, &ctx, at.center());
        frame(&mut app, &mut song, &ctx, vec![]);
        assert!(drawn_at(&mut app, &mut song, &ctx, "1 sound").is_some());
    }
}
