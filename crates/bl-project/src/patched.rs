//! Clicks drawn out of a clip (M6 piece 16): the samples drawn go into a
//! small file of their own (`Clip Patches/<hash>.wav`), the clip says where
//! in its recording they're heard (`bl_model::patches`), and everything that
//! reads the recording for it reads through them ([`Patched`]). The
//! recording's own file is never written to.
//!
//! A patch whose file is gone or damaged isn't heard: the recording is.

use crate::media::AudioInfo;
use crate::rf64::{for_samples, head};
use crate::wav::{self, Frames};
use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::kept::PATCHES;
use bl_dsp::mend;
use bl_model::{Clip, ClipId, Patch, Patches};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The most all of a song's patches may take up, in bytes.
pub const MOST_BYTES: u64 = 10 << 20;
/// The loudest a drawn sample may be: a recording above full scale is mended
/// as well as any.
pub const LOUDEST: f32 = 4.0;

/// Which part of a recording is heard from which samples.
struct Laid {
    from: i64,
    to: i64,
    /// Where in `samples` frame `from` is.
    skip: usize,
    samples: usize,
}

/// The patches over a stretch of a recording, read and ready.
#[derive(Default)]
pub(crate) struct Over {
    laid: Vec<Laid>,
    /// Channel by channel.
    samples: Vec<Vec<Vec<f32>>>,
}

impl Over {
    /// Those over frames `from..to` of a recording of `channels`.
    pub fn read(root: &Path, patches: &Patches, (from, to): (i64, i64), channels: u16) -> Over {
        let mut over = Over::default();
        let mut read: HashMap<usize, Option<usize>> = HashMap::new();
        for (h, p) in patches.heard_in(from, to) {
            let samples =
                *read
                    .entry(h.patch)
                    .or_insert_with(|| match samples_of(root, p, channels) {
                        Ok(x) => {
                            over.samples.push(x);
                            Some(over.samples.len() - 1)
                        }
                        Err(e) => {
                            tracing::warn!("a patch isn't played: {e}");
                            None
                        }
                    });
            if let Some(samples) = samples {
                over.laid.push(Laid {
                    from: h.from,
                    to: h.to,
                    skip: (h.from - p.from) as usize,
                    samples,
                });
            }
        }
        over
    }

    /// Put them over what was read of the recording from frame `at` on.
    pub fn lay(&self, at: u64, into: &mut [&mut [f32]]) {
        let at = i64::try_from(at).unwrap_or(i64::MAX);
        let long = into.first().map_or(0, |c| c.len());
        let end = at.saturating_add(long as i64);
        let first = self.laid.partition_point(|l| l.to <= at);
        for l in self.laid[first..].iter().take_while(|l| l.from < end) {
            let (from, to) = (l.from.max(at), l.to.min(end));
            let skip = l.skip + (from - l.from) as usize;
            let n = (to - from) as usize;
            for (c, x) in into.iter_mut().zip(&self.samples[l.samples]) {
                c[(from - at) as usize..][..n].copy_from_slice(&x[skip..][..n]);
            }
        }
    }

    /// The parts of `from..to` where the recording itself is heard.
    fn between(&self, from: i64, to: i64) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        let mut at = from;
        for l in &self.laid {
            if l.from > at {
                out.push((at, l.from.min(to)));
            }
            at = at.max(l.to);
        }
        if at < to {
            out.push((at, to));
        }
        out.retain(|(a, b)| a < b);
        out
    }
}

/// A patch's samples, channel by channel, if they're what the song says.
fn samples_of(root: &Path, p: &Patch, channels: u16) -> std::result::Result<Vec<Vec<f32>>, String> {
    PATCHES.read(root, &p.file).map_err(|e| e.to_string())?;
    let file = PATCHES.path(root, &p.file).map_err(|e| e.to_string())?;
    let mut f = Frames::open(&file)?;
    let info = f.info();
    if (info.channels, info.frames) != (channels, p.length as u64) {
        return Err(format!("patch {} doesn't fit its recording", p.file));
    }
    let mut x = vec![vec![0.0; p.length as usize]; usize::from(channels)];
    f.read(0, &mut x.iter_mut().map(|c| &mut c[..]).collect::<Vec<_>>())?;
    Ok(x)
}

/// How long a patch's file is, if the engine can be given it: whole, a WAV,
/// and every sample a number.
pub(crate) fn frames_in(root: &Path, file: &str) -> std::result::Result<i64, String> {
    PATCHES.read(root, file).map_err(|e| e.to_string())?;
    let path = PATCHES.path(root, file).map_err(|e| e.to_string())?;
    let head = head(&path)?;
    let frames = head.info.frames;
    let mut fine = true;
    for_samples(&path, &head, 0, frames, |v| fine &= v.is_finite())?;
    match fine {
        true => i64::try_from(frames).map_err(|e| e.to_string()),
        false => Err(format!("patch {file} has samples that aren't numbers")),
    }
}

/// A recording at the song's rate, as a clip with patches plays it.
pub(crate) struct Patched {
    file: Frames,
    over: Over,
}

impl Patched {
    /// Read through the patches over its frames `within`.
    pub fn open(
        file: &Path,
        root: &Path,
        patches: &Patches,
        within: (i64, i64),
    ) -> std::result::Result<Patched, String> {
        let file = Frames::open(file)?;
        let over = Over::read(root, patches, within, file.info().channels);
        Ok(Patched { file, over })
    }

    pub fn info(&self) -> AudioInfo {
        self.file.info()
    }

    /// As [`Frames::read`].
    pub fn read(&mut self, at: u64, into: &mut [&mut [f32]]) -> std::result::Result<(), String> {
        self.file.read(at, into)?;
        self.over.lay(at, into);
        Ok(())
    }
}

/// A place in a recording and how loud it is there.
pub type Point = (i64, f32);

impl ProjectBundle {
    /// Play a clip through these levels, straight from one to the next,
    /// where it played its recording: all channels alike, or only one.
    /// Places are frames of the recording at the song's rate. One undo step;
    /// gives how many frames it is.
    pub fn draw_patch(
        &mut self,
        id: &ClipId,
        points: &[Point],
        channel: Option<usize>,
    ) -> Result<i64> {
        let mut points = points.to_vec();
        if points.iter().any(|p| p.0 < 0 || !p.1.is_finite()) {
            return Err(wrong("a drawing needs places in the recording and levels"));
        }
        points.sort_by_key(|p| p.0);
        // Two at one place: the last one drawn.
        points.reverse();
        points.dedup_by_key(|p| p.0);
        points.reverse();
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Err(wrong("nothing was drawn"));
        };
        let (from, to) = (first.0, last.0 + 1);
        let (_, mut x) = self.around(id, (from, to), 0)?;
        if channel.is_some_and(|c| c >= x.len()) {
            return Err(wrong("the recording has no such channel"));
        }
        for (k, x) in x.iter_mut().enumerate() {
            if channel.is_some_and(|c| c != k) {
                continue;
            }
            for w in points.windows(2) {
                let ((a, va), (b, vb)) = (w[0], w[1]);
                for at in a..b {
                    let t = (at - a) as f32 / (b - a) as f32;
                    x[(at - from) as usize] = va + (vb - va) * t;
                }
            }
            x[(last.0 - from) as usize] = last.1;
        }
        self.put_patch(id, from, x)
    }

    /// Fill frames `from..to` of a clip's recording in from what's heard
    /// around them ([`bl_dsp::mend`]). As [`Self::draw_patch`].
    pub fn smooth(&mut self, id: &ClipId, from: i64, to: i64) -> Result<i64> {
        let (before, x) = self.around(id, (from, to), mend::AROUND as i64)?;
        let n = (to - from) as usize;
        let mended = x
            .iter()
            .map(|x| mend::mend(&x[..before], &x[before + n..], n));
        let mended = mended.collect();
        self.put_patch(id, from, mended)
    }

    /// What a clip plays of frames `from..to` of its recording, and as much
    /// as `more` on both sides as far as it goes: how much came before, and
    /// each channel.
    fn around(
        &self,
        id: &ClipId,
        (from, to): (i64, i64),
        more: i64,
    ) -> Result<(usize, Vec<Vec<f32>>)> {
        let (_, c) = self.project().clip(id)?;
        if c.is_midi() || c.asset.is_empty() {
            return Err(wrong("notes have no wave to draw on: only audio clips do"));
        }
        if from < 0 || to <= from {
            return Err(wrong("that isn't a stretch of the recording"));
        }
        let rate = self.project().tempo_map().rate();
        if to - from > i64::from(rate) {
            return Err(wrong(
                "at most a second at a time: cut out anything longer and fade over it",
            ));
        }
        let failed = ProjectError::Media;
        let file = self.playable(&c.asset)?;
        let around = (from.saturating_sub(more).max(0), to.saturating_add(more));
        let mut f = Patched::open(&file, self.root(), &c.patches, around).map_err(failed)?;
        let long = i64::try_from(f.info().frames).unwrap_or(i64::MAX);
        if to > long {
            return Err(wrong("the recording ends before that"));
        }
        let (a, b) = (around.0, around.1.min(long));
        let mut x = vec![vec![0.0; (b - a) as usize]; usize::from(f.info().channels)];
        f.read(
            a as u64,
            &mut x.iter_mut().map(|c| &mut c[..]).collect::<Vec<_>>(),
        )
        .map_err(failed)?;
        Ok(((from - a) as usize, x))
    }

    fn put_patch(&mut self, id: &ClipId, from: i64, mut x: Vec<Vec<f32>>) -> Result<i64> {
        for v in x.iter_mut().flatten() {
            *v = if v.is_finite() {
                v.clamp(-LOUDEST, LOUDEST)
            } else {
                0.0
            };
        }
        let rate = self.project().tempo_map().rate();
        let bytes = wav::floats(&x, rate);
        if self.patch_bytes() + bytes.len() as u64 > MOST_BYTES {
            return Err(wrong(
                "this song's patches are full (10 MB): join a clip with many of them into a new recording",
            ));
        }
        let long = x.first().map_or(0, Vec::len) as i64;
        let file = PATCHES.write(self.root(), &bytes)?;
        self.copies().patch_written(&file, long);
        self.project_mut().patch_clip(id, from, long, &file)?;
        Ok(long)
    }

    /// What the song's patches take up on disk, each file once: those of
    /// takes too.
    pub fn patch_bytes(&self) -> u64 {
        let s = self.project().snapshot();
        let clips = s.walk().into_iter().flat_map(|(_, n)| n.every_clip());
        let files: HashSet<String> = clips
            .flat_map(|c| c.patches.all())
            .map(|p| p.file.clone())
            .collect();
        let size = |f: &String| {
            let path = PATCHES.path(self.root(), f).ok()?;
            Some(std::fs::metadata(path).ok()?.len())
        };
        files.iter().filter_map(size).sum()
    }

    /// The highest level a clip's recording reaches in frames `from..to` as
    /// the clip plays it, patches and all.
    pub fn peak_heard(&self, c: &Clip, from: i64, to: i64) -> Result<f32> {
        let part = |a: i64, b: i64| {
            let long = u64::try_from(b.saturating_sub(a)).unwrap_or(0);
            self.peak_of(&c.asset, u64::try_from(a).unwrap_or(0), long)
        };
        if c.patches.around(from, to).is_empty() {
            return part(from, to);
        }
        let channels = Frames::open(&self.playable(&c.asset)?).map_err(ProjectError::Media)?;
        let channels = channels.info().channels;
        let over = Over::read(self.root(), &c.patches, (from, to), channels);
        let mut peak = 0f32;
        for (a, b) in over.between(from, to) {
            peak = peak.max(part(a, b)?);
        }
        for l in &over.laid {
            for x in &over.samples[l.samples] {
                let x = &x[l.skip..][..(l.to - l.from) as usize];
                peak = x.iter().fold(peak, |p, v| p.max(v.abs()));
            }
        }
        Ok(peak)
    }
}

fn wrong(why: &str) -> ProjectError {
    ProjectError::Media(why.into())
}

#[cfg(test)]
mod tests;
