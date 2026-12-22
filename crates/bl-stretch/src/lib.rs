//! Rubber Band (GPL-2.0-or-later) behind [`bl_dsp::stretcher::Stretcher`]:
//! its finer engine, in offline mode, along a map of key frames (ADR-0012).
//! Nothing of its own shows outside this crate.

use bl_dsp::hits::Hits;
use bl_dsp::stretcher::{Failed, Job, Light, Read, Stretcher, Write};
use bl_dsp::time_map::TimeMap;
use std::ffi::c_void;

/// Frames it is fed and gives at a time.
const BLOCK: usize = 4096;
/// How much around each hit stays at the recording's own speed, in seconds
/// before and after it: about what the engine's windows for the higher
/// notes cover.
const HELD: (f64, f64) = (0.015, 0.03);
/// The sample rates it is made for.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

/// The most it is asked to slow a sound down, or speed it up, anywhere.
/// Past some 500 times it writes outside its own buffers (4.0.0:
/// `synthesiseChannel` with a hop longer than its accumulator). A song can
/// ask for 200 at most: 20 against 999 BPM, two octaves up.
const FURTHEST: f64 = 256.0;

extern "C" {
    fn bl_rb_new(
        rate: usize,
        channels: usize,
        frames_in: usize,
        frames_out: usize,
        pitch: f64,
        points: *const usize,
        count: usize,
        block: usize,
    ) -> *mut c_void;
    fn bl_rb_free(s: *mut c_void);
    fn bl_rb_study(s: *mut c_void, x: *const *const f32, frames: usize, last: bool) -> bool;
    fn bl_rb_process(s: *mut c_void, x: *const *const f32, frames: usize, last: bool) -> bool;
    fn bl_rb_take(s: *mut c_void, y: *const *mut f32, frames: usize) -> usize;
}

/// One stretch under way. Only ever touched by the thread that made it.
struct Running(*mut c_void);

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: from bl_rb_new, freed once.
        unsafe { bl_rb_free(self.0) }
    }
}

fn gave_up() -> Failed {
    Failed::Because("the stretcher ran out of memory".into())
}

fn pitch(job: &Job) -> f64 {
    let most = bl_dsp::stretch::TRANSPOSE_MAX;
    2f64.powf(f64::from(job.semitones.clamp(-most, most)) / 12.0)
}

/// The key frames it gets: the map, with every hit held; see
/// [`bl_dsp::time_map::TimeMap::held`].
fn key_frames(job: &Job, hits: Hits) -> Vec<(u64, u64)> {
    let at: Vec<u64> = hits.all().iter().map(|h| h.attack as u64).collect();
    let frames = |s: f64| (s * f64::from(job.rate)) as u64;
    // A pitch change is a stretch and a change of speed after it, so a hit
    // is whole when the two cancel out.
    let mut keys = if job.map.is_plain() && job.semitones == 0 {
        job.map.points().to_vec()
    } else {
        let held = (frames(HELD.0), frames(HELD.1));
        job.map.held(&at, held, 1.0 / pitch(job))
    };
    // The engine knows both ends.
    keys.pop();
    keys.remove(0);
    keys
}

/// Whether it can do all of `job` safely; see [`FURTHEST`].
fn within_reach(job: &Job, keys: &[(u64, u64)]) -> bool {
    let end = (job.map.frames_in(), job.map.frames_out());
    let mut last = (0, 0);
    keys.iter().copied().chain([end]).all(|p| {
        let slower = (p.1 - last.1) as f64 / (p.0 - last.0) as f64 * pitch(job);
        last = p;
        (1.0 / FURTHEST..=FURTHEST).contains(&slower)
    })
}

impl Running {
    fn new(job: &Job, keys: &[(u64, u64)]) -> Result<Running, Failed> {
        let map = job.map;
        let keys: Vec<usize> = keys
            .iter()
            .flat_map(|k| [k.0 as usize, k.1 as usize])
            .collect();
        let rate = job.rate.clamp(*RATES.start(), *RATES.end());
        // SAFETY: `keys` holds that many pairs; it's only read in the call.
        let s = unsafe {
            bl_rb_new(
                rate as usize,
                job.channels,
                map.frames_in() as usize,
                map.frames_out() as usize,
                pitch(job),
                keys.as_ptr(),
                keys.len() / 2,
                BLOCK,
            )
        };
        if s.is_null() {
            return Err(gave_up());
        }
        Ok(Running(s))
    }
}

/// All of the recording, in order, to `f` a block at a time.
fn feed(
    job: &Job,
    read: &mut Read,
    go: &dyn Fn() -> bool,
    mut f: impl FnMut(&[Vec<f32>]) -> Result<(), Failed>,
) -> Result<(), Failed> {
    let n = job.map.frames_in();
    let mut x = vec![vec![0f32; BLOCK]; job.channels];
    let mut at = 0;
    while at < n {
        if !go() {
            return Err(Failed::Stopped);
        }
        let frames = (n - at).min(BLOCK as u64) as usize;
        for c in &mut x {
            c.resize(frames, 0.0);
        }
        read(at, &mut x)?;
        for v in x.iter_mut().flatten().filter(|v| !v.is_finite()) {
            *v = 0.0;
        }
        at += frames as u64;
        f(&x)?;
    }
    Ok(())
}

/// The good stretcher.
#[derive(Debug, Clone, Copy, Default)]
pub struct RubberBand;

impl Stretcher for RubberBand {
    fn name(&self) -> &'static str {
        // Engine 3 of 4.0.0. A change that alters its sound changes this.
        "rb400r3b"
    }

    fn stretch(
        &self,
        job: &Job,
        read: &mut Read,
        write: &mut Write,
        go: &dyn Fn() -> bool,
    ) -> Result<(), Failed> {
        if job.channels == 0 {
            return Ok(());
        }
        let Some(map) = led_in(job) else {
            return run(job, read, write, go);
        };
        // The same with silence before it, which isn't passed on.
        let lead = lead_of(job);
        let mut skip = lead;
        run(
            &Job { map: &map, ..*job },
            &mut |at, into| {
                let quiet = lead.saturating_sub(at).min(BLOCK as u64) as usize;
                let quiet = quiet.min(into.first().map_or(0, Vec::len));
                if quiet == 0 {
                    return read(at - lead, into);
                }
                let n = into[0].len();
                let mut rest = vec![vec![0.0; n - quiet]; into.len()];
                if quiet < n {
                    read(0, &mut rest)?;
                }
                for (y, x) in into.iter_mut().zip(rest) {
                    y[..quiet].fill(0.0);
                    y[quiet..].copy_from_slice(&x);
                }
                Ok(())
            },
            &mut |y| {
                let cut = skip.min(y[0].len() as u64) as usize;
                skip -= cut as u64;
                if cut == 0 {
                    return write(y);
                }
                let y: Vec<&[f32]> = y.iter().map(|c| &c[cut..]).collect();
                if y[0].is_empty() {
                    return Ok(());
                }
                write(&y)
            },
            go,
        )
    }
}

/// Silence it is given before the recording, in hundredths of a second. Its
/// first window would soften a hit on the very first frame, where a loop
/// nearly always has one.
const LEAD: u64 = 10;

fn lead_of(job: &Job) -> u64 {
    u64::from(job.rate) * LEAD / 100
}

/// The job's map after that silence; none if it wouldn't change the sound,
/// or can't be any longer.
fn led_in(job: &Job) -> Option<TimeMap> {
    if job.map.is_plain() && job.semitones == 0 {
        return None;
    }
    let lead = lead_of(job);
    let points = job.map.points().iter().map(|p| (p.0 + lead, p.1 + lead));
    TimeMap::new(std::iter::once((0, 0)).chain(points).collect())
}

/// [`Stretcher::stretch`], for one channel or more.
fn run(job: &Job, read: &mut Read, write: &mut Write, go: &dyn Fn() -> bool) -> Result<(), Failed> {
    let mut hits = Hits::new(job.rate);
    feed(job, read, go, |x| {
        let mono: Vec<f32> = (0..x[0].len())
            .map(|i| x.iter().map(|c| c[i]).sum::<f32>() / x.len() as f32)
            .collect();
        hits.hear(&mono);
        Ok(())
    })?;
    let keys = key_frames(job, hits);
    if !within_reach(job, &keys) {
        return Light.stretch(job, read, write, go);
    }
    let s = Running::new(job, &keys)?;
    // This engine only counts the frames it studies, so silence will do.
    // SAFETY (this and below): `job.channels` pointers to `frames`
    // samples each, used only during the call.
    let silence = vec![0f32; BLOCK];
    let p = vec![silence.as_ptr(); job.channels];
    let n = job.map.frames_in();
    let mut at = 0;
    while at < n {
        let frames = (n - at).min(BLOCK as u64) as usize;
        at += frames as u64;
        if !unsafe { bl_rb_study(s.0, p.as_ptr(), frames, at == n) } {
            return Err(gave_up());
        }
    }

    let mut left = job.map.frames_out();
    let mut y = vec![vec![0f32; BLOCK]; job.channels];
    let mut drain = |left: &mut u64, write: &mut Write| -> Result<(), Failed> {
        loop {
            let p: Vec<*mut f32> = y.iter_mut().map(|c| c.as_mut_ptr()).collect();
            let got = unsafe { bl_rb_take(s.0, p.as_ptr(), BLOCK) };
            if got == 0 {
                return Ok(());
            }
            // Never more than was asked for, whatever it has.
            let keep = (got as u64).min(*left) as usize;
            *left -= keep as u64;
            if keep > 0 {
                for v in y.iter_mut().flat_map(|c| &mut c[..keep]) {
                    if !v.is_finite() {
                        *v = 0.0;
                    }
                }
                let out: Vec<&[f32]> = y.iter().map(|c| &c[..keep]).collect();
                write(&out)?;
            }
        }
    };
    let mut fed = 0;
    feed(job, read, go, |x| {
        let p: Vec<*const f32> = x.iter().map(|c| c.as_ptr()).collect();
        fed += x[0].len() as u64;
        if !unsafe { bl_rb_process(s.0, p.as_ptr(), x[0].len(), fed == n) } {
            return Err(gave_up());
        }
        drain(&mut left, write)
    })?;
    // And never less.
    while left > 0 {
        let n = left.min(BLOCK as u64) as usize;
        write(&vec![&silence[..n]; job.channels])?;
        left -= n as u64;
    }
    Ok(())
}
