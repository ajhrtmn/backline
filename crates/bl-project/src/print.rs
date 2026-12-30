//! Prints: what the engine renders of tracks, for a bounce or a freeze, on
//! its way into the song. Which songs to render bl-model says
//! (`Project::plan_bounce`, `plan_freeze`); the engine plays them one after
//! the other on a thread of its own and hands over what it hears; each
//! becomes a 32-bit file. Until [`ProjectBundle::finish_printing`] nothing
//! has changed: a print that's dropped leaves no file and no trace.

use crate::made::{self, How, MadeFrom};
use crate::wav::Floats;
use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::hash_file_while;
use bl_model::{freezes_as, Bounce, NodeId, PrintJob, Printed, ProjectSnapshot};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// Quieter than this (-140 dB) is silence: left off a print's ends.
const SILENCE: f32 = 1e-7;
/// A freeze of silence is this long: a track can be frozen before it has
/// anything on it that sounds.
const SHORTEST: u64 = 512;

enum Plan {
    Bounce(Box<Bounce>),
    Freeze(Vec<(NodeId, ProjectSnapshot)>),
}

/// Gone again unless it was moved to its place.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A file being written.
struct Writing {
    out: Floats,
    file: Unfinished,
    /// Where its first sample goes in the song.
    start: i64,
    /// Its frames, up to the last that isn't silence.
    sounds: u64,
    frames: u64,
}

/// One that's written.
struct Written {
    file: Unfinished,
    hash: String,
    start: i64,
    frames: u64,
}

/// A bounce or a freeze under way. It holds nothing of the song's, so it can
/// be written from another thread.
pub struct Printing {
    plan: Plan,
    done: Vec<Option<Written>>,
    now: Option<Writing>,
    /// Frames of the song this print has heard, and of silence since.
    heard: u64,
    quiet: u64,
    dir: PathBuf,
    rate: u32,
    room: Option<u64>,
    stop: Arc<AtomicBool>,
}

fn next_name() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    format!("print-{}-{n}.wav", std::process::id())
}

/// Whether a file in the cache is one that's being written, or was when
/// Backline stopped.
pub(crate) fn is_unfinished(file: &Path) -> bool {
    let name = file.file_name().and_then(|n| n.to_str());
    let numbers = name
        .and_then(|n| n.strip_prefix("print-")?.strip_suffix(".wav"))
        .and_then(|n| n.split_once('-'));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    numbers.is_some_and(|(a, b)| digits(a) && digits(b))
}

/// Clear what a crash left, from a song only we have open.
pub(crate) fn clear_unfinished(cache: &Path) {
    let files = std::fs::read_dir(cache).into_iter().flatten().flatten();
    for f in files.map(|f| f.path()).filter(|f| is_unfinished(f)) {
        let _ = std::fs::remove_file(f); // or the next time
    }
}

impl Printing {
    /// The songs to render, one after the other: a file each.
    pub fn songs(&self) -> Vec<&ProjectSnapshot> {
        match &self.plan {
            Plan::Bounce(b) => b.songs().collect(),
            Plan::Freeze(all) => all.iter().map(|f| &f.1).collect(),
        }
    }

    pub fn is_freeze(&self) -> bool {
        matches!(self.plan, Plan::Freeze(_))
    }

    /// The next samples of the song that's rendered.
    pub fn add(&mut self, left: &[f32], right: &[f32]) -> Result<()> {
        let n = left.len().min(right.len());
        let (l, r) = (&left[..n], &right[..n]);
        // Not a number is no sound either: a plugin's mistake.
        let loud = |i: &usize| {
            let on = |x: f32| x.is_finite() && x.abs() > SILENCE;
            on(l[*i]) || on(r[*i])
        };
        let last = (0..n).rev().find(loud);
        if self.now.is_none() {
            // A freeze starts with the song; a bounce where it's first heard.
            let first = match (self.is_freeze(), last) {
                (true, _) => Some(0),
                (false, Some(_)) => (0..n).find(loud),
                (false, None) => None,
            };
            if let Some(first) = first {
                self.now = Some(self.begin(self.heard + first as u64)?);
            }
        }
        if let Some(w) = &mut self.now {
            let skip = (w.start as u64).saturating_sub(self.heard).min(n as u64) as usize;
            if let Some(last) = last {
                w.sounds = w.frames + (last + 1 - skip) as u64;
            }
            let fine = |x: &[f32]| x.iter().all(|v| v.is_finite());
            let mend = |x: &[f32]| -> Vec<f32> {
                x.iter()
                    .map(|v| if v.is_finite() { *v } else { 0.0 })
                    .collect()
            };
            let (l, r) = (&l[skip..], &r[skip..]);
            if fine(l) && fine(r) {
                w.out.write(&[l, r])?;
            } else {
                w.out.write(&[&mend(l), &mend(r)])?;
            }
            w.frames += (n - skip) as u64;
        }
        self.quiet = match last {
            Some(last) => (n - last - 1) as u64,
            None => self.quiet + n as u64,
        };
        self.heard += n as u64;
        Ok(())
    }

    /// Set, it ends what [`Self::end_song`] is in the middle of: a long
    /// file takes a while to go through.
    pub fn stopped(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Frames of silence since the last sound.
    pub fn quiet_for(&self) -> u64 {
        self.quiet
    }

    fn begin(&self, start: u64) -> Result<Writing> {
        std::fs::create_dir_all(&self.dir)?;
        let file = Unfinished(self.dir.join(next_name()));
        Ok(Writing {
            out: Floats::create(&file.0, 2, self.rate, self.room)?,
            file,
            start: start as i64,
            sounds: 0,
            frames: 0,
        })
    }

    /// The song that was rendered is over: close its file. The next samples
    /// are the next song's.
    pub fn end_song(&mut self) -> Result<()> {
        if self.is_freeze() && self.now.is_none() {
            self.now = Some(self.begin(0)?);
        }
        let short = if self.is_freeze() { SHORTEST } else { 0 };
        let done = match self.now.take() {
            None => None,
            Some(mut w) => {
                let frames = w.sounds.max(short);
                if w.frames < frames {
                    let fill = vec![0.0; (frames - w.frames) as usize];
                    w.out.write(&[&fill, &fill])?;
                }
                w.out.finish_at(frames)?;
                Some(Written {
                    hash: hash_file_while(&w.file.0, &|| !self.stop.load(Ordering::Relaxed))?,
                    file: w.file,
                    start: w.start,
                    frames,
                })
            }
        };
        self.done.push(done);
        (self.heard, self.quiet) = (0, 0);
        Ok(())
    }
}

impl ProjectBundle {
    /// Begin a bounce or a freeze. An error says why it can't be done;
    /// nothing is changed or written yet.
    pub fn start_printing(&self, job: &PrintJob) -> Result<Printing> {
        let p = self.project();
        let plan = match job {
            PrintJob::Bounce(of) => Plan::Bounce(Box::new(p.plan_bounce(of)?)),
            PrintJob::Freeze(id) => {
                let all = freezes_as(&p.snapshot(), *id);
                if all.is_empty() {
                    let why = "there's nothing in it to freeze: only tracks and stacks of tracks";
                    return Err(bl_model::ModelError::Invalid(why.into()).into());
                }
                let song = |id: NodeId| Ok((id, p.plan_freeze(id)?));
                Plan::Freeze(all.into_iter().map(song).collect::<Result<_>>()?)
            }
        };
        Ok(Printing {
            plan,
            done: Vec::new(),
            now: None,
            heard: 0,
            quiet: 0,
            dir: self.cache_dir(),
            rate: p.tempo_map().rate(),
            room: self.copies().room(),
            stop: Arc::default(),
        })
    }

    /// Put what was rendered into the song: one undo step. If what it's made
    /// of has changed since, nothing is, and the error says so. Gives the
    /// bounce's new track, or the frozen ones. `now_ms` is wall-clock time.
    pub fn finish_printing(&mut self, p: Printing, now_ms: i64) -> Result<Vec<NodeId>> {
        let no = |why: &str| ProjectError::from(bl_model::ModelError::Invalid(why.into()));
        if p.done.len() != p.songs().len() || p.now.is_some() {
            return Err(no("it wasn't finished"));
        }
        let changed = no("it was changed meanwhile, so it's left as it is: do it again");
        let song = self.project().snapshot();
        // Asked before any file is brought in.
        let (current, names) = match &p.plan {
            Plan::Bounce(b) => {
                let now = self.project().plan_bounce(&b.of);
                (now.is_ok_and(|now| now == **b), b.names(&song))
            }
            Plan::Freeze(all) => {
                let as_it_was = |(id, was): &(NodeId, ProjectSnapshot)| {
                    self.project().plan_freeze(*id).is_ok_and(|now| now == *was)
                };
                let name = |id| song.find(id).map_or("Track", |n| n.name.as_str());
                let names = all.iter().map(|f| format!("{} (frozen)", name(f.0)));
                (all.iter().all(as_it_was), names.collect())
            }
        };
        if !current {
            return Err(changed);
        }
        if p.done.iter().all(Option::is_none) {
            return Err(no("it's silent, so there's nothing to bounce"));
        }
        let made = p.done.iter().zip(&names);
        let files: Vec<_> = made
            .filter_map(|(w, name)| {
                let w = w.as_ref()?;
                Some(bl_assets::Recorded {
                    path: &w.file.0,
                    name,
                    hash: &w.hash,
                    flaws: Default::default(),
                })
            })
            .collect();
        let mut assets = self.folder_mut().adopt_recorded(&files)?.into_iter();
        let printed: Vec<Option<Printed>> = p
            .done
            .iter()
            .map(|w| {
                let (w, asset) = (w.as_ref()?, assets.next()?);
                Some(Printed {
                    asset: asset.id,
                    start: w.start,
                    length: w.frames as i64,
                })
            })
            .collect();
        let how = if p.is_freeze() {
            How::Freeze
        } else {
            How::Bounce
        };
        let moment = self.project().mark().to_hex();
        let made = p.songs().into_iter().zip(&printed);
        let made = made.filter_map(|(song, f)| {
            let nodes = song.walk();
            Some(MadeFrom {
                made: f.as_ref()?.asset.clone(),
                how,
                start: f.as_ref()?.start,
                rate: song.sample_rate,
                moment: moment.clone(),
                of: made::pieces(nodes.iter().flat_map(|(_, n)| n.clips.iter())),
            })
        });
        made::note(self.root(), &made.collect::<Vec<_>>());
        match &p.plan {
            Plan::Bounce(b) => Ok(vec![self.project_mut().bounce(b, &printed, now_ms)?]),
            Plan::Freeze(all) => {
                self.project_mut().together(|m| {
                    for ((id, _), f) in all.iter().zip(printed.iter().flatten()) {
                        m.set_frozen(*id, Some((&f.asset, f.length)))?;
                    }
                    Ok(())
                })?;
                Ok(all.iter().map(|f| f.0).collect())
            }
        }
    }
}

#[cfg(test)]
mod tests;
