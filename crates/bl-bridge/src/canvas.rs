//! The canvas GUI across the bridge (ADR-0005): JUCE's `CanvasComponent`
//! hands over input and a surface size each frame; `bl-canvas` does the rest.
//! Nothing here may panic into C++: a GUI failure costs one frame, not the app.

use crate::ffi::{CanvasEvent, CanvasFrame};
use bl_canvas::{Input, Mods};
use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub struct Canvas(bl_canvas::Canvas);

pub fn canvas_demo() -> Result<Box<Canvas>, String> {
    Ok(Box::new(Canvas(bl_canvas::Canvas::demo()?)))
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

    pub fn has_gl(&self) -> bool {
        self.0.has_gl()
    }

    pub fn push_events(&mut self, events: &[CanvasEvent]) {
        for e in events {
            if let Some(i) = input_of(e) {
                self.0.push(&i, Mods::from_bits(e.mods));
            }
        }
    }

    pub fn frame(&mut self, width_px: u32, height_px: u32, scale: f32, now_ms: i64) -> CanvasFrame {
        match catch_unwind(AssertUnwindSafe(|| {
            self.0.frame(width_px, height_px, scale, now_ms)
        })) {
            Ok(f) => CanvasFrame {
                cursor: f.cursor,
                has_copied: f.copied.is_some(),
                copied: f.copied.unwrap_or_default(),
                repaint_after_ms: f
                    .repaint_after_ms
                    .map_or(-1, |ms| ms.min(i32::MAX as u32) as i32),
                cpu_ms: f.cpu_ms,
                triangles: f.triangles.min(u32::MAX as usize) as u32,
                song_nodes: f.song_nodes.min(u32::MAX as usize) as u32,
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
                }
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
        let mut c = canvas_demo().unwrap();
        let all: Vec<_> = (0..=255).map(ev).collect();
        c.push_events(&all);
        let f = c.frame(1280, 800, 1.0, 0);
        assert!(f.cpu_ms >= 0.0);
        assert!(!c.has_gl());
    }

    #[test]
    fn a_null_gl_loader_is_refused() {
        let mut c = canvas_demo().unwrap();
        assert!(unsafe { c.attach_gl(0) }.is_err());
    }
}
