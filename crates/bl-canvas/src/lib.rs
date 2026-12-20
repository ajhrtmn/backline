//! The canvas GUI inside the desktop app (ADR-0005).
//!
//! JUCE owns the window, the main thread, audio and plugin windows. Each frame
//! its `CanvasComponent` hands this crate the input it collected and the size
//! of its OpenGL surface; [`Canvas::frame`] runs the same `bl_webui::App` the
//! page runs and, once [`Canvas::attach_gl`] has been called on JUCE's GL
//! thread, paints it there with `egui_glow`. Without GL (tests, `--no-gl`
//! machines) it still runs the GUI and reports what it would draw.
//!
//! Thread: everything here runs on JUCE's OpenGL render thread, never the
//! audio thread.

pub mod input;

pub use input::{Input, Mods};

use bl_webui::App;
use egui::{CursorIcon, Pos2, Rect, Vec2, ViewportId};
use std::ffi::{c_void, CStr};
use std::sync::Arc;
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
    /// Draw again after this many milliseconds even without input (an
    /// animation or a timer in the GUI); `None` means wait for input.
    pub repaint_after_ms: Option<u32>,
    /// Time spent laying out, tessellating and painting this frame.
    pub cpu_ms: f32,
    /// Triangles drawn (0 when nothing was painted).
    pub triangles: usize,
    /// Tracks and stacks in the song after this frame (lets the shell's
    /// smoke test see that its input reached the GUI).
    pub song_nodes: usize,
}

pub struct Canvas {
    ctx: egui::Context,
    app: App,
    events: Vec<egui::Event>,
    mods: Mods,
    painter: Option<egui_glow::Painter>,
    started: Instant,
}

impl Canvas {
    pub fn new(app: App) -> Self {
        Canvas {
            ctx: egui::Context::default(),
            app,
            events: Vec::new(),
            mods: Mods::default(),
            painter: None,
            started: Instant::now(),
        }
    }

    /// The demo song, for the spike and tests.
    pub fn demo() -> Result<Self, String> {
        Ok(Canvas::new(App::new(bl_web::Session::demo()?)))
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut App {
        &mut self.app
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

    /// Start painting with OpenGL. Call on the GL thread with the context
    /// current; `loader` finds a GL function by name.
    ///
    /// # Safety
    /// `loader` must return valid GL function pointers (or null) for the
    /// context that is current now and for every later [`Canvas::frame`].
    pub unsafe fn attach_gl(
        &mut self,
        loader: impl FnMut(&CStr) -> *const c_void,
    ) -> Result<(), String> {
        self.detach_gl();
        let gl = Arc::new(unsafe { glow::Context::from_loader_function_cstr(loader) });
        let painter = egui_glow::Painter::new(gl, "", None, false).map_err(|e| e.to_string())?;
        self.painter = Some(painter);
        Ok(())
    }

    pub fn has_gl(&self) -> bool {
        self.painter.is_some()
    }

    /// Free the GL resources. Call on the GL thread with the context current,
    /// before the context goes away.
    pub fn detach_gl(&mut self) {
        if let Some(mut p) = self.painter.take() {
            p.destroy();
        }
    }

    /// Run the GUI for one frame on a surface of `width_px` × `height_px`
    /// at `scale` pixels per point, and paint it if GL is attached.
    pub fn frame(&mut self, width_px: u32, height_px: u32, scale: f32, now_ms: i64) -> Frame {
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
        let mut out = self.ctx.run_ui(raw, |ui| app.ui(ui, now_ms));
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

        if let Some(painter) = &mut self.painter {
            let bg = self
                .ctx
                .global_style()
                .visuals
                .panel_fill
                .to_normalized_gamma_f32();
            painter.clear([w, h], bg);
            painter.paint_and_update_textures(
                [w, h],
                out.pixels_per_point,
                &prims,
                &mut out.textures_delta,
            );
        } else {
            out.textures_delta.clear(); // nothing to upload them to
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
            triangles: if self.painter.is_some() { triangles } else { 0 },
            song_nodes: self.app.view.nodes.len(),
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // The shell should have detached on its GL thread; if it didn't, the
        // GL objects are leaked rather than deleted on a thread without a
        // context (egui_glow would warn, and GL calls there are undefined).
        if let Some(p) = self.painter.take() {
            std::mem::forget(p);
        }
    }
}

/// The shell's cursor codes: 0 normal, 1 hidden, 2 pointing hand, 3 text,
/// 4 crosshair, 5 move, 6 grab, 7 grabbing, 8 resize left-right,
/// 9 resize up-down, 10 wait, 11 not allowed, 12 resize ↖↘, 13 resize ↗↙.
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
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_runs_the_gui_without_gl() {
        let mut c = Canvas::demo().unwrap();
        assert!(!c.has_gl());
        let f = c.frame(1280, 800, 1.0, 0);
        assert!(f.cpu_ms > 0.0);
        assert_eq!(f.triangles, 0, "nothing painted without GL");
        // Hi-DPI: the same window at 2× still lays out.
        c.frame(2560, 1600, 2.0, 0);
    }

    #[test]
    fn input_reaches_the_gui() {
        let mut c = Canvas::demo().unwrap();
        c.frame(1280, 800, 1.0, 0);
        let before = c.app().view.nodes.len();
        // Type a command into the command bar: focus it with Ctrl/Cmd+K,
        // type, press Enter.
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
        c.frame(1280, 800, 1.0, 0);
        c.push(
            &Input::Text("track.add audio Canvas".into()),
            Mods::default(),
        );
        c.frame(1280, 800, 1.0, 0);
        c.push(
            &Input::Key {
                name: "Enter".into(),
                down: true,
            },
            Mods::default(),
        );
        c.frame(1280, 800, 1.0, 0);
        c.frame(1280, 800, 1.0, 0);
        assert_eq!(
            c.app().view.nodes.len(),
            before + 1,
            "the typed command ran"
        );
    }

    #[test]
    fn hostile_sizes_scales_and_floods_are_survived() {
        let mut c = Canvas::demo().unwrap();
        for (w, h, s) in [
            (0, 0, 1.0),
            (u32::MAX, u32::MAX, 1.0),
            (800, 600, f32::NAN),
            (800, 600, 0.0),
            (800, 600, 1.0e9),
            (1, 1, 8.0),
        ] {
            c.frame(w, h, s, 0);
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
        c.frame(800, 600, 1.0, 0);
        assert!(c.events.is_empty());
    }
}
