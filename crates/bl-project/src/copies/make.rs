//! Making a copy, on a worker's thread.

use super::next::Job;
use super::{quick_margin, run_from, Good, Piece, Ready, Shared, Source, Want};
use crate::media::at_rate;
use crate::patched::Patched;
use crate::wav::{Floats, Frames};
use bl_dsp::stretcher::{Failed, Job as Stretch, Light, Read, Write};
use bl_dsp::time_map::TimeMap;
use bl_model::Sound;
use std::io::ErrorKind;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

fn because(e: impl std::fmt::Display) -> Failed {
    Failed::Because(e.to_string())
}

/// Why a file wasn't written.
enum Trouble {
    /// Because its sound couldn't be made.
    Making(Failed),
    Disk(std::io::Error),
}

impl From<std::io::Error> for Trouble {
    fn from(e: std::io::Error) -> Self {
        Trouble::Disk(e)
    }
}

impl From<Failed> for Trouble {
    fn from(e: Failed) -> Self {
        Trouble::Making(e)
    }
}

/// Times a copy is begun again after what the disk did to it.
const TRIES: usize = 3;

/// A file being written, gone again unless it's finished.
struct Part<'a>(&'a Path);

impl Drop for Part<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0);
    }
}

/// How a sound's own frames are laid out, as far as its recording goes.
fn map_of(sound: &Sound, frames: u64) -> Option<TimeMap> {
    match sound {
        Sound::Recording => TimeMap::even(frames, frames),
        Sound::Even { speed, from, to } => {
            let n = frames.min(*to).saturating_sub(*from);
            TimeMap::even(n, ((n as f64 / speed).round() as u64).max(1))
        }
        Sound::Along(a) => {
            let whole = TimeMap::new(a.points.clone())?;
            let last = frames.saturating_sub(a.from.max(0) as u64);
            if a.repeat.length > 0 || last >= whole.frames_in() {
                return Some(whole);
            }
            // The recording ends first: the rest would be silence.
            let end = (last, (whole.out_of(last as f64).round() as u64).max(1));
            let mut points = a.points.clone();
            points.retain(|p| p.0 < end.0 && p.1 < end.1);
            points.push(end);
            TimeMap::new(points)
        }
    }
}

impl Shared {
    pub(super) fn work(self: Arc<Self>, quick_only: bool) {
        let mut st = self.lock();
        while !st.stop {
            let at = self.playhead.load(Ordering::Relaxed);
            let Some(job) = st.next(at, quick_only) else {
                st = self.wake.wait(st).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            let id = match &job {
                Job::Quick(id, ..) | Job::Good(id) => id,
            };
            let Some(e) = st.entries.get_mut(id) else {
                continue;
            };
            let quick = matches!(job, Job::Quick(..));
            if quick {
                e.quick = true;
            } else {
                e.good = Good::Making;
            }
            let (want, source) = (e.want.clone(), e.source.clone());
            let (go, file, ready) = (e.go.clone(), e.file.clone(), e.ready.clone());
            let rate = st.rate;
            drop(st);

            // A fault in a stretcher costs one copy, not the worker.
            let made = catch_unwind(AssertUnwindSafe(|| {
                let source = source.map_err(Failed::Because)?;
                let ready = match ready {
                    Some(r) => r,
                    None => Arc::new(self.ready(&source, &want, rate)?),
                };
                let file = match &job {
                    Job::Quick(id, from, to) => {
                        let file = self.quick_file(id, *from);
                        self.quickly(&ready, &want, (*from, *to), &file, &go)?;
                        file
                    }
                    Job::Good(_) => {
                        self.well(&ready, &want, &file, &go)?;
                        file
                    }
                };
                Ok((ready, file))
            }))
            .unwrap_or_else(|_| Err(because("the stretcher stopped unexpectedly")));

            st = self.lock();
            // Only if it's still the one that was asked for.
            let e = st.entries.get_mut(&want.id);
            let e = e.filter(|e| Arc::ptr_eq(&e.go, &go));
            match (made, e) {
                (Ok((ready, file)), Some(e)) => {
                    e.ready = Some(ready);
                    if let Job::Quick(_, from, to) = job {
                        e.quick = false;
                        e.pieces.insert(from, Piece { to, file });
                    } else {
                        e.good = Good::Ready;
                        let pieces = std::mem::take(&mut e.pieces);
                        st.litter.extend(pieces.into_values().map(|p| p.file));
                    }
                }
                (Ok((_, file)), None) if quick => st.litter.push(file),
                (Err(Failed::Because(why)), Some(e)) => {
                    let why = format!("couldn't stretch {}: {why}", want.asset);
                    tracing::warn!("{why}");
                    if quick {
                        e.quick = false;
                        e.quick_failed = true;
                    } else {
                        e.good = Good::Failed(why.clone());
                        if !st.problems.contains(&why) {
                            st.problems.push(why);
                        }
                    }
                }
                (Err(Failed::Stopped), Some(e)) => {
                    // Closing: nothing more happens here.
                    e.quick &= !quick;
                }
                _ => {}
            }
            self.moved_on();
            self.wake.notify_all();
        }
    }

    /// Make one good copy on this thread.
    pub(super) fn make(
        &self,
        source: &Source,
        want: &Want,
        rate: u32,
        file: &Path,
    ) -> Result<(), String> {
        let go = AtomicBool::new(true);
        let made = catch_unwind(AssertUnwindSafe(|| {
            self.well(&self.ready(source, want, rate)?, want, file, &go)
        }));
        let made = made.unwrap_or_else(|_| Err(because("the stretcher stopped unexpectedly")));
        made.map_err(|e| match e {
            Failed::Because(why) => format!("couldn't stretch {}: {why}", want.asset),
            Failed::Stopped => "it was stopped".into(),
        })
    }

    /// The recording at the song's rate, converted first if it has to be.
    fn ready(&self, source: &Source, want: &Want, rate: u32) -> Result<Ready, Failed> {
        let file = at_rate(&source.file, &source.hash, &self.cache, rate).map_err(because)?;
        let info = Frames::open(&file).map_err(Failed::Because)?.info();
        let map = map_of(&want.sound, info.frames)
            .or_else(|| TimeMap::even(1, 1)) // nothing of it is heard
            .ok_or_else(|| because("it has no length"))?;
        let root = source.root.clone();
        Ok(Ready {
            file,
            root,
            info,
            map,
        })
    }

    /// Samples `from..to` by the light stretcher, and a margin at both ends.
    fn quickly(
        &self,
        r: &Ready,
        want: &Want,
        (from, to): (i64, i64),
        file: &Path,
        go: &AtomicBool,
    ) -> Result<(), Failed> {
        let margin = quick_margin(r.info.sample_rate);
        let end = r.map.frames_out();
        let part = (
            (from.saturating_sub(margin).max(0) as u64).min(end),
            (to.saturating_add(margin).max(0) as u64).min(end),
        );
        let job = Stretch {
            rate: r.info.sample_rate,
            channels: usize::from(r.info.channels),
            map: &r.map,
            semitones: i32::from(want.transpose),
        };
        let mut from = Reader::open(r, want)?;
        let mut y = if as_it_is(want) {
            let mut y = vec![vec![0.0; (part.1 - part.0) as usize]; job.channels];
            from.read(part.0, &mut y)?;
            y
        } else {
            let go = || go.load(Ordering::Relaxed);
            Light.piece(&job, part, &mut |at, x| from.read(at, x), &go)?
        };
        if y.first().is_none_or(|c| c.is_empty()) {
            y = vec![vec![0.0]; job.channels]; // past the recording's end
        }
        let y: Vec<&[f32]> = y.iter().map(Vec::as_slice).collect();
        self.write(file, r, &mut |w| Ok(w.write(&y)?))
    }

    /// The whole of it by the stretcher we were given.
    fn well(&self, r: &Ready, want: &Want, file: &Path, go: &AtomicBool) -> Result<(), Failed> {
        let job = Stretch {
            rate: r.info.sample_rate,
            channels: usize::from(r.info.channels),
            map: &r.map,
            semitones: i32::from(want.transpose),
        };
        self.write(file, r, &mut |w| {
            // What the disk says goes round the stretcher, which has no
            // words for it.
            let mut disk = None;
            let mut write = |y: &[&[f32]]| {
                w.write(y).map_err(|e| {
                    let why = because(&e);
                    disk = Some(e);
                    why
                })
            };
            let go = || go.load(Ordering::Relaxed);
            let s = &self.settings.stretcher;
            let mut from = Reader::open(r, want)?;
            let mut read = |at: u64, x: &mut [Vec<f32>]| from.read(at, x);
            let made = match as_it_is(want) {
                true => copy(&job, &mut read, &mut write, &go),
                false => s.stretch(&job, &mut read, &mut write, &go),
            };
            match disk {
                Some(e) => Err(e.into()),
                None => Ok(made?),
            }
        })?;
        self.make_room(self.settings.limit);
        Ok(())
    }

    /// Write a file beside its place, and move it there once it's whole. A
    /// full disk is given room once, from copies the song doesn't play; a
    /// cache cleared under it is begun again, however often that happens.
    fn write(
        &self,
        file: &Path,
        r: &Ready,
        fill: &mut dyn FnMut(&mut Floats) -> Result<(), Trouble>,
    ) -> Result<(), Failed> {
        // One given up a moment ago may still be writing to the same place.
        static PART: AtomicU64 = AtomicU64::new(0);
        let mut last = None;
        let mut tries = 0;
        while tries < TRIES {
            let clears = self.clears.load(Ordering::Acquire);
            let n = PART.fetch_add(1, Ordering::Relaxed);
            let part = file.with_extension(format!("{}-{n}.part", std::process::id()));
            let gone = Part(&part);
            let made = || -> Result<(), Trouble> {
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let room = self.settings.room;
                let info = r.info;
                let mut w = Floats::create(&part, info.channels, info.sample_rate, room)?;
                fill(&mut w)?;
                w.finish()?;
                Ok(std::fs::rename(&part, file)?)
            };
            let e = match { made }() {
                Ok(()) => return Ok(()),
                Err(Trouble::Making(e)) => return Err(e),
                Err(Trouble::Disk(e)) => e,
            };
            drop(gone);
            let again = match e.kind() {
                ErrorKind::StorageFull => last.is_none() && self.make_room(0) > 0,
                ErrorKind::NotFound => true,
                _ => false,
            };
            let cleared = clears != self.clears.load(Ordering::Acquire);
            if !(cleared && e.kind() == ErrorKind::NotFound) {
                tries += 1;
            }
            last = Some(e);
            if !again {
                break;
            }
        }
        Err(last.map_or_else(|| because("it kept being cleared"), because))
    }
}

/// Neither faster nor higher: a loop with patches in it. It's copied to the
/// last bit, which no stretcher promises.
fn as_it_is(want: &Want) -> bool {
    matches!(want.sound, Sound::Even { speed, .. } if speed == 1.0) && want.transpose == 0
}

fn copy(
    job: &Stretch,
    read: &mut Read,
    write: &mut Write,
    go: &dyn Fn() -> bool,
) -> Result<(), Failed> {
    const PIECE: u64 = 1 << 16;
    let end = job.map.frames_out();
    let mut at = 0;
    while at < end {
        if !go() {
            return Err(Failed::Stopped);
        }
        let mut x = vec![vec![0.0; PIECE.min(end - at) as usize]; job.channels];
        read(at, &mut x)?;
        write(&x.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
        at += PIECE;
    }
    Ok(())
}

/// A sound's source frames, from its recording, going round if it does.
struct Reader<'a> {
    file: Patched,
    sound: &'a Sound,
}

impl<'a> Reader<'a> {
    fn open(r: &Ready, want: &'a Want) -> Result<Self, Failed> {
        Ok(Reader {
            file: Patched::open(&r.file, &r.root, &want.patches, want.sound.window())
                .map_err(Failed::Because)?,
            sound: &want.sound,
        })
    }

    fn read(&mut self, at: u64, into: &mut [Vec<f32>]) -> Result<(), Failed> {
        let frames = into.first().map_or(0, Vec::len);
        let mut done = 0;
        while done < frames {
            let (from, run) = run_from(self.sound, at + done as u64);
            let n = run.min((frames - done) as u64) as usize;
            let mut part: Vec<&mut [f32]> =
                into.iter_mut().map(|c| &mut c[done..done + n]).collect();
            self.file
                .read(from.max(0) as u64, &mut part)
                .map_err(Failed::Because)?;
            done += n;
        }
        Ok(())
    }
}
