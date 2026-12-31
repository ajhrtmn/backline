//! The canvas GUI inside the desktop app (ADR-0005).
//!
//! JUCE owns the window, the main thread, audio and plugin windows. The work
//! is split across JUCE's two GUI threads:
//!
//! - [`Canvas`], on the message thread: takes input and runs the same
//!   `bl_webui::App` the page runs against the app's open song (any
//!   [`bl_web::Song`]), so commands land where the engine binder and the rest
//!   of the app already work.
//! - [`Painter`], on the OpenGL thread: paints the newest laid-out frame with
//!   `egui_glow` on JUCE's context.
//!
//! Without GL (tests, machines with no OpenGL 3.2) the canvas still runs the
//! GUI and reports what it would draw.

mod changed;
pub mod input;
mod painter;

pub use input::{Input, Mods};
pub use painter::{Painted, Painter};

use bl_web::Song;
pub use bl_webui::app::recording::Word as RecordingWord;
pub use bl_webui::app::{AudioSetup, LookFile, PrintAsk, Printing, SongRequest};
pub use bl_webui::app::{HearAsk, HearStatus, Missing};
pub use bl_webui::browser::{
    PreviewAsk, PreviewRequest, PreviewStatus, LEVEL_MAX as PREVIEW_LEVEL_MAX,
    LEVEL_MIN as PREVIEW_LEVEL_MIN,
};
pub use bl_webui::look;
pub use bl_webui::meter::Reading as MeterReading;
pub use bl_webui::taking;
pub use bl_webui::transport::{Aim, Request as TransportRequest, State as TransportState};
pub use bl_webui::App;
use egui::{CursorIcon, Pos2, Rect, Vec2, ViewportId};
use painter::{Handoff, Job};
use std::time::Instant;

/// More input than this between two frames is dropped (a stuck event source
/// must not grow memory without bound).
pub const MAX_QUEUED: usize = 4096;

/// The largest surface side, in pixels, the canvas will lay out (8K and a bit).
pub const MAX_SIDE_PX: u32 = 16_384;

/// What one frame produced for the shell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// The mouse cursor to show (see [`cursor_code`]).
    pub cursor: u8,
    /// Text to put on the system clipboard, if something was copied.
    pub copied: Option<String>,
    /// Lay out again after this many milliseconds even without input (an
    /// animation or a timer in the GUI); `None` means wait for input.
    pub repaint_after_ms: Option<u32>,
    /// Time spent laying out and tessellating this frame.
    pub cpu_ms: f32,
    /// Triangles in the frame.
    pub triangles: usize,
    /// Tracks and stacks in the song after this frame.
    pub song_nodes: usize,
    /// A command this frame changed the song: the shell rebinds the engine.
    pub song_changed: bool,
    /// The user asked to reset every meter (Alt-click on a readout).
    pub reset_meters: bool,
    /// Notes played from the keyboard this frame (musical typing), oldest
    /// first, for the shell to send to each track's instrument.
    pub live_notes: Vec<bl_webui::live::LiveNote>,
    /// The instrument track live MIDI input plays now, if any.
    pub listen_node: Option<String>,
    /// Installed plugins' windows to open: node id ("master") and slot
    /// (-1 the instrument).
    pub plugin_windows: Vec<(String, i32)>,
    /// Installed plugins whose settings the window needs the names of,
    /// said the same way.
    pub plugin_settings: Vec<(String, i32)>,
    /// Installed plugins whose settings didn't load, said the same way:
    /// look again, or (true) keep them as they are.
    pub lost_settings: Vec<(String, i32, bool)>,
    /// Plugins to switch off here, or (true) to give back: "VST3:Big Pad".
    pub plugin_turns: Vec<(String, bool)>,
    /// MIDI inputs to switch: (device 1-based, 0 = all; on).
    pub midi_requests: Vec<(u16, bool)>,
    /// Low latency mode should be on in the engine now.
    pub low_latency: bool,
    /// Bounces and freezes to make, or to give up, oldest first.
    pub prints: Vec<PrintAsk>,
    /// What Compare wants heard, oldest first.
    pub hearing: Vec<HearAsk>,
    /// Audio device changes (what, value), oldest first (§2s).
    pub audio_requests: Vec<(String, String)>,
    /// What the browser wants heard, oldest first.
    pub previews: Vec<PreviewAsk>,
    /// The user wants to pick a folder for the sound library.
    pub choose_folder: bool,
    /// Songs to begin, open or forget, oldest first.
    pub song_requests: Vec<SongRequest>,
    /// Play, stop, record and playhead moves, oldest first.
    pub transport: Vec<TransportRequest>,
}

pub struct Canvas {
    ctx: egui::Context,
    app: App,
    events: Vec<egui::Event>,
    mods: Mods,
    started: Instant,
    handoff: Handoff,
}

impl Canvas {
    /// A canvas GUI for `song`.
    pub fn new(song: &dyn Song) -> Self {
        Canvas {
            ctx: egui::Context::default(),
            app: App::new(song),
            events: Vec::new(),
            mods: Mods::default(),
            started: Instant::now(),
            handoff: Default::default(),
        }
    }

    /// The painter for this canvas, to move to the GL thread.
    pub fn painter(&self) -> Painter {
        Painter::new(self.handoff.clone())
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    /// A key of a MIDI keyboard (velocity 0: let go), so many seconds ago.
    pub fn heard_key(&mut self, node: &str, key: (u8, u8), ago: f64) {
        let now = self.started.elapsed().as_secs_f64();
        self.app.heard_key(node, key, now, ago);
    }

    pub fn app_mut(&mut self) -> &mut App {
        &mut self.app
    }

    /// The song changed outside the canvas (undo in the app, recording,
    /// another project opened): show it as it is now.
    pub fn refresh(&mut self, song: &dyn Song) {
        self.app.refresh(song);
    }

    /// Queue one input for the next frame.
    pub fn push(&mut self, input: &Input, mods: Mods) {
        if mods != self.mods {
            self.mods = mods;
            self.queue(egui::Event::ModifiersChanged(mods.to_egui()));
        }
        if let Some(e) = input::translate(input, mods) {
            self.queue(e);
        }
    }

    fn queue(&mut self, e: egui::Event) {
        if self.events.len() < MAX_QUEUED {
            self.events.push(e);
        }
    }

    /// Lay out one frame of `song` on a `width_px` × `height_px` surface at
    /// `scale` pixels per point, and hand it to the painter.
    pub fn run(
        &mut self,
        song: &mut dyn Song,
        width_px: u32,
        height_px: u32,
        scale: f32,
        now_ms: i64,
    ) -> Frame {
        let t0 = Instant::now();
        let scale = if scale.is_finite() && (0.25..=8.0).contains(&scale) {
            scale
        } else {
            1.0
        };
        let (w, h) = (
            width_px.clamp(1, MAX_SIDE_PX),
            height_px.clamp(1, MAX_SIDE_PX),
        );

        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(w as f32, h as f32) / scale,
            )),
            time: Some(self.started.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            focused: true,
            ..Default::default()
        };
        raw.viewports
            .entry(raw.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(scale);

        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| app.ui(ui, now_ms, song));
        let prims = self
            .ctx
            .tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let triangles = prims
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.indices.len() / 3,
                _ => 0,
            })
            .sum();
        let clear = self
            .ctx
            .global_style()
            .visuals
            .panel_fill
            .to_normalized_gamma_f32();
        if let Ok(mut shared) = self.handoff.lock() {
            shared.put(Job {
                prims,
                textures: std::mem::take(&mut out.textures_delta),
                size: [w, h],
                pixels_per_point: out.pixels_per_point,
                clear,
            });
        }

        let copied = out
            .platform_output
            .commands
            .iter()
            .rev()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            });
        let repaint_after_ms = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .filter(|d| d.as_secs() < 3600)
            .map(|d| d.as_millis().min(u32::MAX as u128) as u32);

        Frame {
            cursor: cursor_code(out.platform_output.cursor_icon),
            copied,
            repaint_after_ms,
            cpu_ms: t0.elapsed().as_secs_f32() * 1000.0,
            triangles,
            song_nodes: self.app.view.nodes.len(),
            song_changed: std::mem::take(&mut self.app.dirty),
            reset_meters: std::mem::take(&mut self.app.reset_meters),
            live_notes: self.app.live.take(),
            listen_node: self.app.listen_node(),
            midi_requests: self.app.midi.take_requests(),
            plugin_windows: self.app.take_plugin_windows(),
            plugin_settings: self.app.take_setting_asks(),
            lost_settings: self.app.take_lost_asks(),
            plugin_turns: self.app.take_plugin_turns(),
            low_latency: self.app.low_latency_now(),
            prints: self.app.take_print_asks(),
            hearing: self.app.take_hear_asks(),
            audio_requests: self.app.take_audio_requests(),
            previews: self.app.browser.take_asks(),
            choose_folder: self.app.browser.take_choose_folder(),
            song_requests: self.app.saved.take_requests(),
            transport: self.app.take_transport_requests(),
        }
    }
}

/// The shell's cursor codes: 0 normal, 1 hidden, 2 pointing hand, 3 text,
/// 4 crosshair, 5 move, 6 grab, 7 grabbing, 8 resize left-right,
/// 9 resize up-down, 10 wait, 11 not allowed, 12 resize ↖↘, 13 resize ↗↙,
/// 14 copy (repeat a clip).
pub fn cursor_code(c: CursorIcon) -> u8 {
    use CursorIcon::*;
    match c {
        None => 1,
        PointingHand => 2,
        Text | VerticalText => 3,
        Crosshair | Cell => 4,
        Move | AllScroll => 5,
        Grab => 6,
        Grabbing => 7,
        ResizeHorizontal | ResizeEast | ResizeWest | ResizeColumn => 8,
        ResizeVertical | ResizeNorth | ResizeSouth | ResizeRow => 9,
        Wait | Progress => 10,
        NotAllowed | NoDrop => 11,
        ResizeNwSe | ResizeNorthWest | ResizeSouthEast => 12,
        ResizeNeSw | ResizeNorthEast | ResizeSouthWest => 13,
        Copy => 14,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_web::Session;

    #[test]
    fn a_frame_runs_the_gui_without_gl() {
        let mut song = Session::demo().unwrap();
        let mut c = Canvas::new(&song);
        let mut p = c.painter();
        let f = c.run(&mut song, 1280, 800, 1.0, 0);
        assert!(f.cpu_ms > 0.0 && f.triangles > 0);
        assert!(!f.song_changed);
        assert_eq!(p.paint(), None, "nothing painted without GL");
        // Hi-DPI: the same window at 2× still lays out.
        c.run(&mut song, 2560, 1600, 2.0, 0);
    }

    #[test]
    fn input_reaches_the_song_it_was_given() {
        let mut song = Session::demo().unwrap();
        let mut c = Canvas::new(&song);
        c.run(&mut song, 1280, 800, 1.0, 0);
        let before = song.view().nodes.len();
        // Ctrl/Cmd+K, type, Enter: one frame each, as a hand would.
        let cmd = Mods {
            command: true,
            ..Default::default()
        };
        c.push(
            &Input::Key {
                name: "K".into(),
                down: true,
            },
            cmd,
        );
        c.push(
            &Input::Key {
                name: "K".into(),
                down: false,
            },
            cmd,
        );
        c.run(&mut song, 1280, 800, 1.0, 0);
        c.push(
            &Input::Text("track.add audio Canvas".into()),
            Mods::default(),
        );
        c.run(&mut song, 1280, 800, 1.0, 0);
        c.push(
            &Input::Key {
                name: "Enter".into(),
                down: true,
            },
            Mods::default(),
        );
        let f = c.run(&mut song, 1280, 800, 1.0, 0);
        assert!(f.song_changed, "the shell is told to rebind");
        assert_eq!(
            song.view().nodes.len(),
            before + 1,
            "the command ran on the song the shell owns"
        );
        assert_eq!(f.song_nodes, before + 1);
        // A change made elsewhere shows after a refresh.
        song.run("track.add audio Elsewhere", 0).unwrap();
        c.refresh(&song);
        assert_eq!(c.run(&mut song, 1280, 800, 1.0, 0).song_nodes, before + 2);
    }

    #[test]
    fn hostile_sizes_scales_and_floods_are_survived() {
        let mut song = Session::demo().unwrap();
        let mut c = Canvas::new(&song);
        for (w, h, s) in [
            (0, 0, 1.0),
            (u32::MAX, u32::MAX, 1.0),
            (800, 600, f32::NAN),
            (800, 600, 0.0),
            (800, 600, 1.0e9),
            (1, 1, 8.0),
        ] {
            c.run(&mut song, w, h, s, 0);
        }
        for i in 0..(MAX_QUEUED * 3) {
            c.push(
                &Input::Move {
                    x: i as f32,
                    y: 1.0,
                },
                Mods::default(),
            );
        }
        assert!(c.events.len() <= MAX_QUEUED);
        c.run(&mut song, 800, 600, 1.0, 0);
        assert!(c.events.is_empty());
    }

    #[test]
    fn frames_laid_out_faster_than_painted_keep_their_texture_changes() {
        let mut song = Session::demo().unwrap();
        let mut c = Canvas::new(&song);
        // The first frame uploads the font atlas; later ones may not.
        c.run(&mut song, 800, 600, 1.0, 0);
        c.run(&mut song, 800, 600, 1.0, 0);
        let shared = c.handoff.lock().unwrap();
        let job = shared.job_for_test().expect("a frame is waiting");
        assert!(
            !job.textures.set.is_empty(),
            "the first frame's atlas upload survived the second frame"
        );
    }
}
