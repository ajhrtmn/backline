//! The GL half of the canvas: paints the latest frame [`crate::Canvas::run`]
//! laid out, on JUCE's OpenGL thread with `egui_glow`.

use egui::epaint::ClippedPrimitive;
use egui::TexturesDelta;
use std::ffi::{c_void, CStr};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// One laid-out frame waiting to be painted.
pub(crate) struct Job {
    pub prims: Vec<ClippedPrimitive>,
    pub textures: TexturesDelta,
    pub size: [u32; 2],
    pub pixels_per_point: f32,
    pub clear: [f32; 4],
}

impl Drop for Job {
    fn drop(&mut self) {
        // A frame never painted (no GL yet, or closed first) drops its
        // texture changes on purpose; egui asks that this be explicit.
        self.textures.clear();
    }
}

/// The hand-over between the two threads: the newest frame, not a queue.
/// Frames laid out faster than they're painted are skipped, but their
/// texture changes (font atlas growth) are kept and applied in order.
#[derive(Default)]
pub(crate) struct Shared {
    job: Option<Job>,
}

impl Shared {
    pub fn put(&mut self, mut job: Job) {
        if let Some(mut old) = self.job.take() {
            let mut textures = std::mem::take(&mut old.textures);
            textures.append(std::mem::take(&mut job.textures));
            job.textures = textures;
        }
        self.job = Some(job);
    }
}

pub type Handoff = Arc<Mutex<Shared>>;

/// What painting one frame cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Painted {
    pub ms: f32,
    pub size: [u32; 2],
}

pub struct Painter {
    shared: Handoff,
    gl: Option<egui_glow::Painter>,
    /// The last frame painted, kept to paint again when the window asks
    /// (exposed, resized by the system) with nothing new laid out.
    last: Option<Job>,
}

impl Painter {
    pub(crate) fn new(shared: Handoff) -> Self {
        Painter {
            shared,
            gl: None,
            last: None,
        }
    }

    /// Start painting with OpenGL. Call on the GL thread with the context
    /// current; `loader` finds a GL function by name.
    ///
    /// # Safety
    /// `loader` must return valid GL function pointers (or null) for the
    /// context that is current now and for every later [`Painter::paint`].
    pub unsafe fn attach_gl(
        &mut self,
        loader: impl FnMut(&CStr) -> *const c_void,
    ) -> Result<(), String> {
        self.detach_gl();
        let gl = Arc::new(unsafe { glow::Context::from_loader_function_cstr(loader) });
        self.gl = Some(egui_glow::Painter::new(gl, "", None, false).map_err(|e| e.to_string())?);
        // A new context has none of the old textures: lay out afresh.
        self.last = None;
        Ok(())
    }

    pub fn has_gl(&self) -> bool {
        self.gl.is_some()
    }

    /// Free the GL resources; call with the context still current.
    pub fn detach_gl(&mut self) {
        if let Some(mut p) = self.gl.take() {
            p.destroy();
        }
    }

    /// Paint the newest frame (or the last one again). `None` when there is
    /// nothing to paint yet or no GL.
    pub fn paint(&mut self) -> Option<Painted> {
        let gl = self.gl.as_mut()?;
        let t0 = Instant::now();
        let fresh = self.shared.lock().ok().and_then(|mut s| s.job.take());
        if let Some(job) = fresh {
            self.last = Some(job);
        }
        let job = self.last.as_mut()?;
        gl.clear(job.size, job.clear);
        // Texture changes apply once; a repaint of the same frame has none.
        let mut textures = std::mem::take(&mut job.textures);
        gl.paint_and_update_textures(job.size, job.pixels_per_point, &job.prims, &mut textures);
        Some(Painted {
            ms: t0.elapsed().as_secs_f32() * 1000.0,
            size: job.size,
        })
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        // The shell should have detached on its GL thread; if it didn't, leak
        // the GL objects rather than delete them without a context.
        if let Some(p) = self.gl.take() {
            std::mem::forget(p);
        }
    }
}

#[cfg(test)]
impl Shared {
    pub fn job_for_test(&self) -> Option<&Job> {
        self.job.as_ref()
    }
}
