//! The GL half of the canvas: paints the latest frame [`crate::Canvas::run`]
//! laid out, on JUCE's OpenGL thread with `egui_glow`.
//!
//! The picture is kept, and only what changed in it is painted ([`changed`]):
//! without a graphics card every pixel costs processor time, which a song
//! that plays needs itself.

use crate::changed::{changed, Area, Changed};
use egui::epaint::{ClippedPrimitive, Primitive};
use egui::TexturesDelta;
use glow::HasContext as _;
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
    /// Pixels painted; the others were still right.
    pub pixels: u64,
}

/// The picture between frames: what the window gives us to paint on may hold
/// anything after it was shown.
struct Kept {
    picture: glow::Texture,
    target: glow::Framebuffer,
    size: [u32; 2],
}

impl Kept {
    /// `None` if this driver can't: then every frame is painted whole.
    unsafe fn new(gl: &glow::Context, size: [u32; 2]) -> Option<Self> {
        unsafe {
            let window = gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING);
            let picture = gl.create_texture().ok()?;
            let Ok(target) = gl.create_framebuffer() else {
                gl.delete_texture(picture);
                return None;
            };
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(picture));
            for how in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, how, glow::NEAREST as i32);
            }
            let [w, h] = size.map(|s| s as i32);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(picture),
                0,
            );
            let works =
                gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            gl.bind_framebuffer(glow::FRAMEBUFFER, window);
            gl.bind_texture(glow::TEXTURE_2D, None);
            let kept = Kept {
                picture,
                target,
                size,
            };
            if !works {
                kept.free(gl);
                return None;
            }
            Some(kept)
        }
    }

    unsafe fn free(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.target);
            gl.delete_texture(self.picture);
        }
    }
}

/// Gives the window back as what's painted on, also if painting panics (the
/// shell catches that and goes on with the next frame).
struct OnWindow<'a>(&'a glow::Context, Option<glow::Framebuffer>);

impl Drop for OnWindow<'_> {
    fn drop(&mut self) {
        // SAFETY: made and dropped within one `paint`, the context current.
        unsafe { self.0.bind_framebuffer(glow::FRAMEBUFFER, self.1) };
    }
}

pub struct Painter {
    shared: Handoff,
    gl: Option<egui_glow::Painter>,
    /// The last frame painted, kept to paint again when the window asks
    /// (exposed, resized by the system) with nothing new laid out.
    last: Option<Job>,
    /// `last` as it was painted.
    kept: Option<Kept>,
    whole: bool,
}

impl Painter {
    pub(crate) fn new(shared: Handoff) -> Self {
        Painter {
            shared,
            gl: None,
            last: None,
            kept: None,
            whole: false,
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

    /// The processor does the painting: there's no graphics card, or no
    /// driver for it. For the GL thread, with the context current.
    pub fn is_software(&self) -> bool {
        // SAFETY: a name asked for, with the context current.
        (self.gl.as_ref())
            .is_some_and(|p| software(&unsafe { p.gl().get_parameter_string(glow::RENDERER) }))
    }

    pub fn has_gl(&self) -> bool {
        self.gl.is_some()
    }

    /// Paint the last frame again, all of it. It gives the same picture; a
    /// test compares them.
    pub fn paint_whole(&mut self) -> Option<Painted> {
        self.whole = true;
        let painted = self.paint();
        self.whole = false;
        painted
    }

    /// Free the GL resources; call with the context still current.
    pub fn detach_gl(&mut self) {
        if let Some(mut p) = self.gl.take() {
            if let Some(kept) = self.kept.take() {
                // SAFETY: made with this context, which is current.
                unsafe { kept.free(p.gl()) };
            }
            p.destroy();
        }
    }

    /// Take the newest frame, and what of it isn't painted yet.
    fn next(&mut self) -> Changed {
        // The one before again, not one that came in since: to be compared.
        if self.whole {
            return Changed::All;
        }
        let fresh = self.shared.lock().ok().and_then(|mut s| s.job.take());
        let to_paint = match (&fresh, &self.last) {
            // The same frame again.
            (None, _) => Changed::Areas(Vec::new()),
            // Other textures change what the same shapes look like.
            (Some(new), Some(old))
                if new.size == old.size
                    && new.pixels_per_point == old.pixels_per_point
                    && new.clear == old.clear
                    && new.textures.set.is_empty() =>
            {
                changed(&old.prims, &new.prims, new.size, new.pixels_per_point)
            }
            _ => Changed::All,
        };
        if let Some(job) = fresh {
            self.last = Some(job);
        }
        to_paint
    }

    /// Take the newest frame as if it were painted: how much of the window
    /// it would have taken, 0 to 1. For measuring without a window.
    pub fn skip(&mut self) -> f64 {
        match (self.next(), &self.last) {
            (Changed::Areas(areas), Some(job)) => {
                areas.iter().map(Area::pixels).sum::<u64>() as f64
                    / (f64::from(job.size[0]) * f64::from(job.size[1]))
            }
            _ => 1.0,
        }
    }

    /// Paint the newest frame (or the last one again). `None` when there is
    /// nothing to paint yet or no GL.
    pub fn paint(&mut self) -> Option<Painted> {
        self.gl.as_ref()?;
        let t0 = Instant::now();
        let mut to_paint = self.next();
        let p = self.gl.as_mut()?;
        let gl = p.gl().clone();
        let job = self.last.as_mut()?;
        let size = job.size;

        // SAFETY (all of it): the caller has the context current, and what's
        // used was made with it.
        let window = unsafe { gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING) };
        // Taken until it's whole again: after a panic there's none, and the
        // next frame starts afresh.
        let mut kept = self.kept.take();
        if kept.as_ref().is_none_or(|k| k.size != size) {
            if let Some(old) = kept.take() {
                unsafe { old.free(&gl) };
            }
            kept = unsafe { Kept::new(&gl, size) };
            to_paint = Changed::All;
        }
        let back = OnWindow(&gl, window);
        if let Some(kept) = &kept {
            unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, Some(kept.target)) };
        }

        let mut pixels = u64::from(size[0]) * u64::from(size[1]);
        // Texture changes apply once; a repaint of the same frame has none.
        let mut textures = std::mem::take(&mut job.textures);
        match to_paint {
            Changed::All => {
                p.clear(size, job.clear);
                p.paint_and_update_textures(size, job.pixels_per_point, &job.prims, &mut textures);
            }
            Changed::Areas(areas) => {
                pixels = areas.iter().map(Area::pixels).sum();
                for area in areas {
                    clear_area(&gl, area, size, job.clear);
                    paint_area(p, job, area);
                }
                // Nothing to set, or all of it would be painted.
                p.paint_and_update_textures(size, job.pixels_per_point, &[], &mut textures);
            }
        }

        if let Some(kept) = &kept {
            let [w, h] = size.map(|s| s as i32);
            unsafe {
                gl.disable(glow::SCISSOR_TEST);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(kept.target));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, window);
                gl.blit_framebuffer(
                    0,
                    0,
                    w,
                    h,
                    0,
                    0,
                    w,
                    h,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
                // For whoever reads the window's picture back.
                gl.viewport(0, 0, w, h);
            }
        }
        drop(back);
        self.kept = kept;
        Some(Painted {
            ms: t0.elapsed().as_secs_f32() * 1000.0,
            size,
            pixels,
        })
    }
}

/// Whether a driver that calls itself this paints with the processor.
fn software(renderer: &str) -> bool {
    let name = renderer.to_lowercase();
    [
        "llvmpipe",
        "softpipe",
        "swrast",
        "swiftshader",
        "software",
        "basic render",
        "gdi generic",
    ]
    .iter()
    .any(|s| name.contains(s))
}

fn clear_area(gl: &glow::Context, area: Area, size: [u32; 2], to: [f32; 4]) {
    // SAFETY: plain state and a clear, with the context current.
    unsafe {
        gl.enable(glow::SCISSOR_TEST);
        gl.color_mask(true, true, true, true);
        gl.scissor(
            area.left as i32,
            (size[1] - area.bottom) as i32,
            (area.right - area.left) as i32,
            (area.bottom - area.top) as i32,
        );
        gl.clear_color(to[0], to[1], to[2], to[3]);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// Paint what of the frame touches `area`, and only inside it.
fn paint_area(p: &mut egui_glow::Painter, job: &mut Job, area: Area) {
    let inside = area.points(job.pixels_per_point);
    // Lent, not copied: the shapes go back where they were.
    let mut lent = Vec::new();
    let mut from = Vec::new();
    for (i, c) in job.prims.iter_mut().enumerate() {
        let clip = c.clip_rect.intersect(inside);
        let Primitive::Mesh(mesh) = &mut c.primitive else {
            continue;
        };
        if clip.is_positive() && mesh.calc_bounds().intersects(clip) {
            lent.push(ClippedPrimitive {
                clip_rect: clip,
                primitive: Primitive::Mesh(std::mem::take(mesh)),
            });
            from.push(i);
        }
    }
    p.paint_primitives(job.size, job.pixels_per_point, &lent);
    for (i, c) in from.into_iter().zip(lent) {
        job.prims[i].primitive = c.primitive;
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

#[cfg(test)]
mod tests {
    use super::software;

    #[test]
    fn painting_by_the_processor_is_known_by_its_name() {
        for name in [
            "llvmpipe (LLVM 22.1.2, 256 bits)",
            "softpipe",
            "Apple Software Renderer",
            "Google SwiftShader",
            "D3D12 (Microsoft Basic Render Driver)",
            "GDI Generic",
        ] {
            assert!(software(name), "{name}");
        }
        for name in [
            "",
            "Apple M2",
            "Intel(R) UHD Graphics 630",
            "Mesa Intel(R) UHD Graphics (TGL GT1)",
            "D3D12 (Intel(R) Arc(TM) 130V GPU (8GB))",
            "NVIDIA GeForce RTX 3060/PCIe/SSE2",
            "AMD Radeon Pro 5300M OpenGL Engine",
            "ANGLE (Intel, Intel(R) HD Graphics Direct3D11)",
        ] {
            assert!(!software(name), "{name}");
        }
    }
}
