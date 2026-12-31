//! The canvas GUI across the bridge (ADR-0005). `Canvas` lives on JUCE's
//! message thread and runs the GUI against the app's open `Project`;
//! `CanvasPainter` lives on the OpenGL thread and paints what it laid out.
//! Nothing here may panic into C++: a GUI failure costs one frame, not the app.

use crate::ffi::MeterReading;

fn reading(r: &MeterReading) -> bl_canvas::MeterReading {
    bl_canvas::MeterReading {
        peak_db: r.peak_db,
        peak_hold_db: r.peak_hold_db,
        rms_db: r.rms_db,
        true_peak_db: r.true_peak_db,
        true_peak_max_db: r.true_peak_max_db,
        momentary_lufs: r.momentary_lufs,
        short_term_lufs: r.short_term_lufs,
        integrated_lufs: r.integrated_lufs,
        range_lu: r.range_lu,
    }
}
use crate::ffi::{CanvasEvent, CanvasFrame};
use crate::Project;
use bl_canvas::{Input, Mods, PrintAsk, Printing};
use bl_edit::writing::WriteMode;
use bl_model::LaneTarget;
use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// How soon to look again for waveforms being read.
const WAVES_AGAIN_MS: u32 = 30;

pub struct Canvas(
    bl_canvas::Canvas,
    /// Where previews play, once the shell has handed it over.
    Option<Box<crate::Preview>>,
    /// The version of the stretched copies its count is from.
    u64,
    /// Which song the waveforms are of (0: none in a folder).
    u64,
    /// Where Compare plays, once the shell has handed it over.
    Option<Box<crate::Hearing>>,
    /// What the listening level is for, once the shell has handed it over.
    Option<Box<crate::Ears>>,
    /// The recording being drawn.
    bl_record::Drawing,
);
/// The painter, and how much of the window it painted last.
pub struct CanvasPainter(bl_canvas::Painter, f32);

/// The open project is the canvas GUI's song, so a command from the GUI
/// changes the same document the engine binder mirrors.
impl bl_web::Song for Project {
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        // Said on screen: paths and names are hidden in stream-safe mode.
        self.run_command(line, now_ms)
            .map(|said| bl_privacy::redact(&said))
            .map_err(|e| bl_privacy::redact(&e.to_string()))
    }

    fn view(&self) -> bl_web::SongView {
        let view = bl_web::SongView::of(self.model()).listening_to(&self.listening);
        match self.bundle() {
            Ok(b) => view.in_folder(b),
            Err(_) => view,
        }
    }

    fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String> {
        bl_commands::to_print(self.model(), line).map_err(|e| bl_privacy::redact(&e.to_string()))
    }

    fn listen(&mut self, track: &str, take: Option<&bl_model::TakeId>) {
        if let Ok(track) = track.parse() {
            self.listen_to(track, take.cloned());
        }
    }

    fn touch(&mut self, strip: &str, what: &LaneTarget, value: f64, base: f64) -> bool {
        self.touch_control(strip, what, value, base)
    }

    fn let_go(&mut self, strip: &str, what: &LaneTarget, now_ms: i64) -> Result<bool, String> {
        self.let_go_of(strip, what, now_ms)
    }

    fn tap(&mut self, strip: &str, what: &LaneTarget, value: f64, base: f64) -> bool {
        self.tap_control(strip, what, value, base)
    }

    fn write_modes(&self) -> Vec<(String, WriteMode)> {
        self.modes()
    }

    fn set_write_mode(&mut self, strip: &str, mode: WriteMode, now_ms: i64) -> Result<(), String> {
        self.set_mode_of(strip, mode, now_ms).map(|_| ())
    }

    fn standing(&self) -> Vec<(String, LaneTarget, f64)> {
        self.standing_controls()
    }

    fn with_library(
        &mut self,
        look: &mut dyn FnMut(&mut dyn bl_commands::library::SoundLibrary),
    ) -> bool {
        match &self.kept {
            Some(k) => {
                look(&mut *k.sounds.borrow_mut());
                true
            }
            None => false,
        }
    }

    fn with_templates(
        &mut self,
        look: &mut dyn FnMut(&mut dyn bl_templates::TemplateStore),
    ) -> bool {
        match &self.kept {
            Some(k) => {
                look(&mut k.templates.clone());
                true
            }
            None => false,
        }
    }

    fn now(&self) -> Option<bl_model::ProjectSnapshot> {
        Some(self.model().snapshot())
    }

    fn versions(&self) -> Vec<bl_model::Version> {
        self.model().versions()
    }

    fn compare_side(&self, what: &str) -> Result<(bl_commands::compare::Side, String), String> {
        bl_commands::compare::side(&self.session, what).map_err(|e| e.to_string())
    }

    fn compare_read(
        &mut self,
        side: &bl_commands::compare::Side,
    ) -> Result<bl_model::ProjectSnapshot, String> {
        bl_commands::compare::read(&mut self.session, side).map_err(|e| e.to_string())
    }

    fn history(&mut self) -> Vec<bl_commands::history::Row> {
        bl_commands::history::rows(&mut self.session)
    }

    fn past(&mut self, alternate: &str) -> Result<bl_project::history::Life, String> {
        bl_commands::history::past(&self.session, alternate).map_err(|e| e.to_string())
    }

    fn is_lost(&self, sound: &str) -> bool {
        bl_commands::why::gone(self.bundle().ok(), sound)
    }

    fn mending(&self, now_ms: i64) -> Option<bl_commands::mend::Sheet> {
        let b = self.bundle().ok()?;
        Some(bl_commands::mend::sheet(b, now_ms))
    }

    fn to_clean(&self) -> Result<bl_project::clean::Search, String> {
        let b = self.bundle().map_err(|e| e.to_string())?;
        b.to_search().map_err(|e| e.to_string())
    }

    fn expect_mend(&mut self, planned: bl_project::mend::Planned) {
        if let Some(b) = bl_commands::Workspace::bundle_mut(&mut self.session) {
            b.expect(planned);
        }
    }

    fn expect_clean(&mut self, found: bl_project::clean::Spares) {
        if let Some(b) = bl_commands::Workspace::bundle_mut(&mut self.session) {
            b.expect_clean(found);
        }
    }

    fn recent_songs(&mut self) -> Vec<bl_commands::start::RecentSong> {
        self.kept.as_ref().map_or(Vec::new(), |k| k.recents.list())
    }
}

/// What the start page asks, as the shell reads it. Forgetting a song is
/// done here: the list isn't the shell's.
fn song_requests(
    asked: Vec<bl_canvas::SongRequest>,
    project: &Project,
) -> Vec<crate::ffi::BridgeSongRequest> {
    use bl_canvas::SongRequest::*;
    let request = |what: &str, value: Option<String>, version: Option<String>| {
        Some(crate::ffi::BridgeSongRequest {
            what: what.into(),
            value: value.unwrap_or_default(),
            version: version.unwrap_or_default(),
        })
    };
    asked
        .into_iter()
        .filter_map(|r| match r {
            New(template) => request("new", template, None),
            Open { path, version } => request("open", path, version),
            KeepPlugins => request("keep_plugins", None, None),
            Export { path, replace } => request("export", path, replace.then(|| "replace".into())),
            StopExport => request("stop_export", None, None),
            LookIn => request("look_in", None, None),
            Forget(folder) => {
                if let Some(k) = &project.kept {
                    if let Err(e) = k.recents.forget(&folder) {
                        tracing::warn!("{e}");
                    }
                }
                None
            }
        })
        .collect()
}

/// Read and write the looks that were asked for with a file's name; the
/// others are the shell's to ask where.
fn look_files(app: &mut bl_canvas::App) -> Vec<crate::ffi::BridgeSongRequest> {
    use bl_canvas::LookFile::*;
    let mut ask = Vec::new();
    for f in app.take_look_files() {
        match f {
            Read(Some(path)) => open_look(app, &path),
            Write {
                text, to: Some(to), ..
            } => save_look(app, &to, &text, false),
            Read(None) => ask.push(("look_open", String::new(), String::new())),
            Write { name, text, .. } => {
                ask.push(("look_save", bl_canvas::look::file_name(&name), text));
            }
        }
    }
    ask.into_iter()
        .map(|(what, value, version)| crate::ffi::BridgeSongRequest {
            what: what.into(),
            value,
            version,
        })
        .collect()
}

fn open_look(app: &mut bl_canvas::App, path: &str) {
    match crate::looks::read(std::path::Path::new(path)) {
        Ok(bytes) => app.open_look(&bytes),
        Err(why) => app.say(&why, true),
    }
}

fn save_look(app: &mut bl_canvas::App, path: &str, text: &str, replace: bool) {
    match crate::looks::write(std::path::Path::new(path), text, replace) {
        Ok(name) => app.say(&format!("{name} is ready to pass on"), false),
        Err(why) => app.say(&why, true),
    }
}

pub fn canvas_new(project: &Project) -> Box<Canvas> {
    let mut c = bl_canvas::Canvas::new(project);
    c.app_mut().saved.desktop = true;
    Box::new(Canvas(c, None, 0, 0, None, None, Default::default()))
}

/// The bridge's plain event as a canvas input.
fn input_of(e: &CanvasEvent) -> Option<Input> {
    Some(match e.kind {
        0 => Input::Move { x: e.x, y: e.y },
        1 => Input::Button {
            x: e.x,
            y: e.y,
            button: e.button,
            down: e.down,
        },
        2 => Input::Wheel { dx: e.dx, dy: e.dy },
        3 => Input::Key {
            name: e.key.clone(),
            down: e.down,
        },
        4 => Input::Text(e.text.clone()),
        5 => Input::Leave,
        6 => Input::Focus(e.down),
        7 => Input::Copy,
        8 => Input::Cut,
        9 => Input::Paste(e.text.clone()),
        _ => return None,
    })
}

impl Canvas {
    pub fn painter(&self) -> Box<CanvasPainter> {
        Box::new(CanvasPainter(self.0.painter(), 0.0))
    }

    pub fn use_preview(&mut self, deck: &crate::Preview) {
        self.1 = Some(deck.share());
        self.0.app_mut().browser.audible = true;
    }

    pub fn use_hearing(&mut self, deck: &crate::Hearing) {
        self.4 = Some(deck.share());
    }

    pub fn use_ears(&mut self, ears: &crate::Ears) {
        self.5 = Some(ears.share());
        self.listen();
    }

    /// The listening level the window says, at the device.
    fn listen(&self) {
        if let Some(ears) = &self.5 {
            ears.set_level(self.0.app().listening.gain());
        }
    }

    /// Whether to hear yourself through the computer's own speakers too.
    pub fn hears_on_speakers(&self) -> bool {
        self.0.app().listening.on_speakers
    }

    pub fn refresh(&mut self, project: &Project) {
        let _ = catch_unwind(AssertUnwindSafe(|| self.0.refresh(project)));
    }

    pub fn push_events(&mut self, events: &[CanvasEvent]) {
        for e in events {
            if let Some(i) = input_of(e) {
                self.0.push(&i, Mods::from_bits(e.mods));
            }
        }
    }

    pub fn set_meter(&mut self, node_id: &str, r: &MeterReading) {
        if r.live {
            self.0.app_mut().set_meter(node_id, reading(r));
        }
    }

    pub fn set_master_meter(&mut self, r: &MeterReading) {
        self.0
            .app_mut()
            .set_master_meter(r.live.then(|| reading(r)));
    }

    pub fn set_low_latency_report(&mut self, before_ms: f32, after_ms: f32, changed: &[String]) {
        self.0.app_mut().set_low_latency_report(
            before_ms,
            after_ms,
            changed.iter().take(256).cloned().collect(),
        );
    }

    pub fn set_audio_setup(&mut self, s: &crate::ffi::BridgeAudioSetup) {
        let s = s.clone();
        self.0.app_mut().set_audio_setup(bl_canvas::AudioSetup {
            drivers: s.drivers,
            driver: s.driver,
            inputs: s.inputs,
            outputs: s.outputs,
            input: s.input,
            output: s.output,
            rates: s.rates,
            rate: s.rate,
            buffers: s.buffers,
            buffer: s.buffer,
            input_channels: s.input_channels,
            output_channels: s.output_channels,
            latency_ms: s.latency_ms,
            output_ms: s.output_ms,
            held_ms: s.held_ms,
            held_by: s.held_by,
            error: s.error,
        });
        // An output that's new here is turned down now, not at the next frame.
        self.listen();
    }

    pub fn look_over(&mut self, project: &Project, now_ms: i64) {
        self.0.app_mut().look_over(project, now_ms);
    }

    pub fn cant_open(&mut self, path: &str, why: &str) {
        self.0.app_mut().cant_open(std::path::Path::new(path), why);
    }

    pub fn mending_shows(&self) -> usize {
        self.0.app().mending_shows()
    }

    pub fn look_in(&mut self, folder: &str) {
        self.0.app_mut().look_in(std::path::Path::new(folder));
    }

    pub fn show_start(&mut self, on: bool) {
        self.0.app_mut().saved.show_start(on);
    }

    pub fn set_live_load(&mut self, load: f32, playing: bool) {
        self.0.app_mut().set_live_load(playing.then_some(load));
    }

    pub fn set_usage_load(&mut self, load: f32, worst: f32, dropouts: u64, playing: bool) -> bool {
        let usage = &mut self.0.app_mut().usage;
        usage.set_load(load, worst, dropouts, playing)
    }

    pub fn set_usage_memory(&mut self, used: u64, total: u64, is_short: bool) -> bool {
        self.0.app_mut().usage.set_memory(used, total, is_short)
    }

    #[allow(clippy::ptr_arg)] // the bridge hands over a vector
    pub fn set_recording_words(&mut self, words: &Vec<crate::ffi::BridgeWord>) -> bool {
        let one = |w: &crate::ffi::BridgeWord| bl_canvas::RecordingWord {
            says: w.says.clone(),
            tells: w.tells.clone(),
            label: w.label.clone(),
            line: w.line.clone(),
        };
        let words = words.iter().map(one).collect();
        self.0.app_mut().set_recording_words(words)
    }

    pub fn set_recording_room(&mut self, room: &str) {
        self.0.app_mut().set_recording_room(room.into());
    }

    pub fn usage_hidden(&self) -> bool {
        self.0.app().usage.hidden()
    }

    pub fn set_modulation(&mut self, node_id: &str, slot: i32, positions: &[f32]) {
        self.0.app_mut().set_modulation(node_id, slot, positions);
    }

    pub fn set_reduction(&mut self, node_id: &str, slot: u32, db: f32) {
        self.0.app_mut().set_reduction(node_id, slot as usize, db);
    }

    pub fn set_plugin_settings(
        &mut self,
        node_id: &str,
        slot: i32,
        ids: &[String],
        names: &[String],
    ) {
        let list = ids.iter().cloned().zip(names.iter().cloned());
        self.0.app_mut().set_plugin_settings(node_id, slot, list);
    }

    /// The plugins whose settings couldn't be loaded (equal lengths).
    pub fn set_lost_settings(&mut self, node_ids: &[String], slots: &[i32]) {
        let list = node_ids.iter().cloned().zip(slots.iter().copied());
        self.0.app_mut().set_lost_settings(list);
    }

    pub fn set_plugins_off(&mut self, off: &[crate::ffi::BridgeOff], safe: bool, shows: bool) {
        let list = off.iter().map(|o| (o.host.clone(), o.says.clone()));
        self.0.app_mut().set_plugins_off(list, safe, shows);
    }

    pub fn note_touched(&mut self, node_id: &str, slot: i32, setting: &str, value: f64) {
        self.0.app_mut().note_touched(node_id, slot, setting, value);
    }

    /// Plugins found on this computer by the scan: names, formats and
    /// whether each is an instrument (equal lengths; extra entries ignored).
    pub fn set_installed_plugins(
        &mut self,
        names: &[String],
        formats: &[String],
        instrument: &[bool],
    ) {
        let list = names
            .iter()
            .zip(formats)
            .zip(instrument)
            .map(|((n, f), i)| (n.clone(), f.clone(), *i));
        self.0.app_mut().set_installed_plugins(list);
    }

    /// This computer's MIDI inputs and which are on (from the engine).
    pub fn set_midi_inputs(&mut self, names: &[String], on: &[bool]) {
        let devices = names
            .iter()
            .zip(on.iter().copied().chain(std::iter::repeat(false)))
            .map(|(n, o)| (n.clone(), o));
        self.0.app_mut().midi.set_devices(devices);
    }

    pub fn set_transport(&mut self, position: i64, playing: bool, recording: bool, by_hand: bool) {
        self.0
            .app_mut()
            .set_transport(Some(bl_canvas::TransportState {
                position,
                playing,
                recording,
                by_hand,
            }));
    }

    pub fn set_recorded(&mut self, from: i64, to: i64, counting_in: bool) {
        let to = if to < 0 { i64::MAX } else { to };
        self.0.app_mut().set_recorded((from, to), counting_in);
    }

    pub fn will_record_notes(&mut self, onto: Vec<String>) {
        self.0.app_mut().will_record_notes(onto);
    }

    pub fn is_recording_notes(&self) -> bool {
        self.0.app().is_recording_notes()
    }

    pub fn heard_key(&mut self, node: &str, pitch: u8, velocity: u8, ago: f64) {
        self.0.heard_key(node, (pitch, velocity), ago);
    }

    pub fn set_kept(&mut self, seconds: f64, bytes: u64) {
        self.0.app_mut().set_kept(seconds, bytes);
    }

    pub fn kept_minutes(&self) -> u32 {
        self.0.app().kept_minutes()
    }

    pub fn show_capture(&mut self, c: &crate::Capture) {
        if c.draw(&mut self.6) {
            let app = self.0.app_mut();
            let rate = app.view.tempo.rate();
            super::capture::drawn(&self.6, rate, app.taking_sounds());
        }
    }

    pub fn hide_capture(&mut self) {
        self.6 = Default::default();
        self.0.app_mut().taking_sounds().clear();
    }

    pub fn menu_items(&self, mac: bool) -> Vec<crate::ffi::BridgeMenuItem> {
        let items = self.0.app().menu_items(mac).into_iter();
        items
            .map(|i| crate::ffi::BridgeMenuItem {
                menu: i.menu.into(),
                name: i.name.into(),
                key: i.key,
                lit: i.lit,
                why_not: i.why_not.into(),
            })
            .collect()
    }

    pub fn choose_item(&mut self, index: usize) -> bool {
        self.0.app_mut().choose_item(index)
    }

    pub fn drop_files(&mut self, files: &[String], x: f32, y: f32) {
        self.0.app_mut().drop_files(files.to_vec(), x, y);
    }

    pub fn open_look_file(&mut self, path: &str) {
        open_look(self.0.app_mut(), path);
    }

    pub fn save_look_file(&mut self, path: &str, text: &str) {
        save_look(self.0.app_mut(), path, text, true);
    }

    pub fn say(&mut self, text: &str, refused: bool) {
        self.0.app_mut().say(text, refused);
    }

    pub fn show_action(&mut self, what: &str, key: &str) {
        self.0.app_mut().show_action(what, key);
    }

    pub fn last_said(&self) -> String {
        self.0.app().answer().map_or(String::new(), |a| a.0.clone())
    }

    pub fn prefs(&self) -> String {
        let app = self.0.app();
        app.prefs() + &app.place()
    }

    pub fn apply_prefs(&mut self, text: &str) {
        self.0.app_mut().apply_prefs(text);
        self.listen();
    }

    /// The same for another song than they were written in: not where the
    /// window was in it.
    pub fn apply_prefs_elsewhere(&mut self, text: &str) {
        self.0.app_mut().apply_prefs_elsewhere(text);
        self.listen();
    }

    pub fn clear_meters(&mut self) {
        self.0.app_mut().clear_meters();
    }

    /// How much of the export is done, in percent; -1 when there's none.
    pub fn set_exporting(&mut self, percent: i32) {
        self.0.app_mut().exporting = u8::try_from(percent.min(100)).ok();
    }

    /// The bounce or freeze being made: how much of it is done, in percent
    /// (-1 while it waits), and how many more come after it.
    pub fn set_printing(&mut self, freeze: bool, percent: i32, waiting: u32) {
        self.0.app_mut().printing = Some(Printing {
            freeze,
            percent: u8::try_from(percent.min(100)).ok(),
            waiting,
        });
    }

    pub fn clear_printing(&mut self) {
        self.0.app_mut().printing = None;
    }

    /// How many sounds are still being stretched, when that has changed.
    fn show_copies(&mut self, project: &Project) {
        let version = project.copies_version();
        if version != self.2 {
            self.2 = version;
            self.0.app_mut().stretching = project.copies_left();
        }
    }

    /// Hand over the waveforms read since the last frame.
    fn show_waves(&mut self, project: &Project) {
        let waves = &mut self.0.app_mut().edit.waves;
        let from = project.bundle().ok().map(|b| b.waves());
        let id = from.map_or(0, |w| w.id);
        if id != self.3 {
            self.3 = id;
            waves.clear();
        }
        for (ask, made) in from.map(|w| w.take()).unwrap_or_default() {
            waves.put(ask, made);
        }
    }

    /// Ask for the ones it couldn't draw. True while any are to come.
    fn ask_waves(&self, project: &Project) -> bool {
        let Ok(bundle) = project.bundle() else {
            return false;
        };
        let asks = self.0.app().edit.waves.asks();
        if !asks.is_empty() || bundle.waves().busy() {
            bundle.want_waves(asks.to_vec());
        }
        bundle.waves().busy()
    }

    pub fn run_frame(
        &mut self,
        project: &mut Project,
        width_px: u32,
        height_px: u32,
        scale: f32,
        now_ms: i64,
    ) -> CanvasFrame {
        if let Some(deck) = &self.1 {
            self.0.app_mut().browser.set_status(deck.poll());
        }
        if let Some(deck) = &self.4 {
            self.0.app_mut().set_hearing(deck.status());
        }
        self.show_copies(project);
        self.show_waves(project);
        let ran = catch_unwind(AssertUnwindSafe(|| {
            self.0.run(project, width_px, height_px, scale, now_ms)
        }));
        self.listen();
        let waves_to_come = self.ask_waves(project);
        let looks = look_files(self.0.app_mut());
        // A look that was read is on the next frame.
        let look_came = self.0.app().look_waits();
        let deck = &self.1;
        match ran {
            Ok(f) => CanvasFrame {
                choose_folder: {
                    for a in f.previews {
                        if let Some(d) = deck {
                            d.ask(a);
                        }
                    }
                    f.choose_folder
                },
                song_requests: {
                    let mut asked = song_requests(f.song_requests, project);
                    asked.extend(looks);
                    asked
                },
                cursor: f.cursor,
                has_copied: f.copied.is_some(),
                copied: f.copied.unwrap_or_default(),
                repaint_after_ms: f
                    .repaint_after_ms
                    .into_iter()
                    .chain(waves_to_come.then_some(WAVES_AGAIN_MS))
                    .chain(look_came.then_some(0))
                    .min()
                    .map_or(-1, |ms| ms.min(i32::MAX as u32) as i32),
                cpu_ms: f.cpu_ms,
                triangles: f.triangles.min(u32::MAX as usize) as u32,
                song_nodes: f.song_nodes.min(u32::MAX as usize) as u32,
                song_changed: f.song_changed,
                reset_meters: f.reset_meters,
                live_notes: f
                    .live_notes
                    .into_iter()
                    .map(|n| crate::ffi::BridgeLiveNote {
                        node_id: n.node,
                        pitch: n.pitch,
                        velocity: n.velocity,
                    })
                    .collect(),
                listen_node: f.listen_node.unwrap_or_default(),
                midi_requests: f
                    .midi_requests
                    .into_iter()
                    .map(|(device, on)| crate::ffi::BridgeMidiRequest { device, on })
                    .collect(),
                plugin_windows: f
                    .plugin_windows
                    .into_iter()
                    .map(|(node_id, slot)| crate::ffi::BridgePluginWindow { node_id, slot })
                    .collect(),
                plugin_settings: f
                    .plugin_settings
                    .into_iter()
                    .map(|(node_id, slot)| crate::ffi::BridgePluginWindow { node_id, slot })
                    .collect(),
                lost_settings: f
                    .lost_settings
                    .into_iter()
                    .map(|(node_id, slot, keep)| crate::ffi::BridgeLostSettings {
                        node_id,
                        slot,
                        keep,
                    })
                    .collect(),
                plugin_turns: f
                    .plugin_turns
                    .into_iter()
                    .map(|(host, on)| crate::ffi::BridgeTurn { host, on })
                    .collect(),
                low_latency: f.low_latency,
                hear_begins: {
                    let deck = self.4.as_ref();
                    let begins = f
                        .hearing
                        .into_iter()
                        .map(|a| deck.is_some_and(|d| d.ask(a)));
                    begins.fold(false, |any, b| any | b)
                },
                stop_printing: f.prints.contains(&PrintAsk::Stop),
                prints: f
                    .prints
                    .iter()
                    .filter_map(|p| match p {
                        PrintAsk::Make(job) => {
                            Some(crate::printing::job_out(job, project.alternate()))
                        }
                        PrintAsk::Stop => None,
                    })
                    .collect(),
                transport: f
                    .transport
                    .into_iter()
                    .map(|r| {
                        use crate::ffi::TransportAsk as Ask;
                        use bl_canvas::TransportRequest::*;
                        let (what, position, aim) = match r {
                            Play(aim) => (Ask::Play, 0, aim),
                            Stop => (Ask::Stop, 0, Default::default()),
                            Record(aim) => (Ask::Record, 0, aim),
                            Goto(at) => (Ask::Goto, at, Default::default()),
                            Capture(at) => (Ask::Capture, at, Default::default()),
                        };
                        crate::ffi::BridgeTransportRequest {
                            what,
                            position,
                            on: aim.on.unwrap_or_default(),
                            recent: aim.recent,
                        }
                    })
                    .collect(),
                audio_requests: f
                    .audio_requests
                    .into_iter()
                    .map(|(what, value)| crate::ffi::BridgeAudioRequest { what, value })
                    .collect(),
            },
            Err(_) => {
                tracing::error!("the canvas GUI panicked; skipping this frame");
                CanvasFrame {
                    cursor: 0,
                    has_copied: false,
                    copied: String::new(),
                    repaint_after_ms: 100,
                    cpu_ms: -1.0,
                    triangles: 0,
                    song_nodes: 0,
                    // A command may have run before the panic: rebind to be safe.
                    song_changed: true,
                    reset_meters: false,
                    live_notes: Vec::new(),
                    listen_node: String::new(),
                    midi_requests: Vec::new(),
                    plugin_windows: Vec::new(),
                    plugin_settings: Vec::new(),
                    lost_settings: Vec::new(),
                    plugin_turns: Vec::new(),
                    transport: Vec::new(),
                    low_latency: false,
                    hear_begins: false,
                    stop_printing: false,
                    prints: Vec::new(),
                    audio_requests: Vec::new(),
                    choose_folder: false,
                    song_requests: Vec::new(),
                }
            }
        }
    }
}

impl CanvasPainter {
    /// # Safety
    /// `gl_loader` must be the address of a C function
    /// `void* (const char*)` returning GL function pointers for the context
    /// that is current now, and stay valid while GL stays attached.
    pub unsafe fn attach_gl(&mut self, gl_loader: usize) -> Result<(), String> {
        if gl_loader == 0 {
            return Err("no GL loader".into());
        }
        type Loader = unsafe extern "C" fn(*const c_char) -> *const c_void;
        // SAFETY: the caller promises the address is such a function.
        let load: Loader = unsafe { std::mem::transmute::<usize, Loader>(gl_loader) };
        catch_unwind(AssertUnwindSafe(|| unsafe {
            self.0.attach_gl(|name| load(name.as_ptr()))
        }))
        .unwrap_or_else(|_| Err("the GL painter panicked while starting".into()))
    }

    pub fn detach_gl(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| self.0.detach_gl()));
    }

    #[cfg(test)]
    pub fn has_gl(&self) -> bool {
        self.0.has_gl()
    }

    pub fn is_software(&self) -> bool {
        self.0.is_software()
    }

    /// Paint the newest frame; the milliseconds it took, or -1 if nothing
    /// was painted (no frame yet, no GL, or a failure).
    pub fn paint(&mut self) -> f32 {
        self.painted(bl_canvas::Painter::paint)
    }

    pub fn paint_whole(&mut self) -> f32 {
        self.painted(bl_canvas::Painter::paint_whole)
    }

    pub fn painted_share(&self) -> f32 {
        self.1
    }

    fn painted(
        &mut self,
        paint: impl FnOnce(&mut bl_canvas::Painter) -> Option<bl_canvas::Painted>,
    ) -> f32 {
        match catch_unwind(AssertUnwindSafe(|| paint(&mut self.0))) {
            Ok(Some(p)) => {
                self.1 = (p.pixels as f64 / (f64::from(p.size[0]) * f64::from(p.size[1]))) as f32;
                p.ms
            }
            Ok(None) => -1.0,
            Err(_) => {
                tracing::error!("the canvas painter panicked; skipping this frame");
                -1.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: u8) -> CanvasEvent {
        CanvasEvent {
            kind,
            x: 5.0,
            y: 5.0,
            button: 0,
            down: true,
            dx: 0.0,
            dy: 0.0,
            key: "Enter".into(),
            text: "x".into(),
            mods: 0,
        }
    }

    #[test]
    fn every_event_kind_and_unknown_ones_are_taken_safely() {
        let mut project = crate::project_demo().unwrap();
        let mut c = canvas_new(&project);
        let all: Vec<_> = (0..=255).map(ev).collect();
        c.push_events(&all);
        let f = c.run_frame(&mut project, 1280, 800, 1.0, 0);
        assert!(f.cpu_ms >= 0.0);
        assert_eq!(f.song_nodes as usize, project.nodes().len());
        let mut p = c.painter();
        assert!(!p.has_gl());
        assert_eq!(p.paint(), -1.0);
    }

    #[test]
    fn the_canvas_changes_the_apps_own_project() {
        let mut project = crate::project_demo().unwrap();
        let before = project.nodes().len();
        let mut c = canvas_new(&project);
        // A command run as the GUI runs it lands in the project the engine
        // binder reads, and the next frame says so.
        c.0.app_mut()
            .run(&mut *project, "track.add audio FromCanvas", 0);
        assert_eq!(project.nodes().len(), before + 1);
        let f = c.run_frame(&mut project, 800, 600, 1.0, 0);
        assert!(f.song_changed);
        assert_eq!(f.song_nodes as usize, before + 1);
    }

    #[test]
    fn a_null_gl_loader_is_refused() {
        let project = crate::project_demo().unwrap();
        let mut p = canvas_new(&project).painter();
        assert!(unsafe { p.attach_gl(0) }.is_err());
    }

    /// The whole way through: a folder added, a loop found, heard in the
    /// song's key and tempo, and dropped as the very same audio.
    #[test]
    fn a_loop_goes_from_the_library_to_the_deck_to_a_new_track() {
        let d = tempfile::tempdir().unwrap();
        let sounds = d.path().join("Sounds");
        std::fs::create_dir_all(&sounds).unwrap();
        let wav = sounds.join("Riff_100_Am.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..44_100 * 24 / 10 {
            let since = (i % 26_460) as f32 / 44_100.0;
            let v = (-since * 9.0).exp() * (since * 220.0 * std::f32::consts::TAU).sin();
            w.write_sample((v * 16_000.0) as i16).unwrap();
        }
        w.finalize().unwrap();

        let song = d.path().join("Song.backline");
        let mut project = crate::project_new().unwrap();
        project.save_as(song.to_str().unwrap()).unwrap();
        let shelf = crate::library_open(d.path().join("App").to_str().unwrap(), "").unwrap();
        project.use_library(&shelf);
        let clock = crate::clock::song_clock_new();
        let deck = crate::preview_new(&clock);
        deck.prepare(48_000.0);
        let mut c = canvas_new(&project);
        c.use_preview(&deck);
        let q = |p: &std::path::Path| bl_commands::quote(p.to_str().unwrap());
        for line in [
            "song.tempo 125".to_owned(),
            "song.key C minor".to_owned(),
            "loop.level 0".to_owned(),
            format!("library.add {}", q(&sounds)),
            format!("loop.play {}", q(&wav)),
        ] {
            c.0.app_mut().run(&mut *project, &line, 0);
            let (said, bad) = c.0.app().answer().cloned().unwrap();
            assert!(!bad, "{line}: {said}");
        }
        clock.set(bl_model::TempoMap::steady(125.0, Default::default(), 48_000).into());
        let t = std::time::Instant::now();
        while deck.poll().path.is_empty() || deck.poll().loading {
            c.run_frame(&mut project, 1280, 800, 1.0, 0);
            assert!(t.elapsed().as_secs() < 30, "{:?}", deck.poll());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(deck.poll().error, None);
        let n = 96_000 * 4 / 5; // 4 beats at 125
        let mut heard = vec![0.0f32; 92_160];
        for b in heard.chunks_mut(512) {
            unsafe { deck.rt_preview(b.as_mut_ptr(), std::ptr::null_mut(), b.len() as u32, -1) };
        }
        let line = format!("track.import {} --speed 125 --transpose 3", q(&wav));
        assert!(project
            .run_command(&line, 0)
            .unwrap()
            .contains("+3 st · 125 %"));
        let clip = project.clips().into_iter().next_back().unwrap();
        assert!(clip.asset.contains('@'), "{}", clip.asset);
        // The clip plays a better copy of the same length.
        let song = project.engine_song(&crate::engine_song_blank());
        project.engine_has(&song);
        project.wait_for_copies();
        let made = project.playable_path(&clip.asset).unwrap();
        let mut r = hound::WavReader::open(made).unwrap();
        let ch = usize::from(r.spec().channels);
        let song_rate = f64::from(r.spec().sample_rate);
        let dropped: Vec<f32> = r.samples::<f32>().step_by(ch).map(Result::unwrap).collect();
        assert!((dropped.len() as f64 / song_rate - 1.92).abs() < 0.001);
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let (was, is) = (rms(&heard[..n]), rms(&dropped));
        assert!((was - is).abs() < 0.2 * was, "{was} heard, {is} dropped");
        // One undo takes the track and its clip away together.
        let tracks = project.nodes().len();
        project.run_command("undo", 0).unwrap();
        assert_eq!(project.nodes().len(), tracks - 1);
        assert!(project
            .run_command(&format!("track.import {}", q(&d.path().join("no.wav"))), 0)
            .is_err());
        assert_eq!(
            project.nodes().len(),
            tracks - 1,
            "no empty track left behind"
        );
    }
}
