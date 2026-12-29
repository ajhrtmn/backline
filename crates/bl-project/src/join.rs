//! Writing joined clips down (M6 piece 8b): what's heard of them, worked out
//! from the song and their recordings, becomes one 32-bit file. It isn't
//! rendered: the track's plugins, fader and lanes aren't in it, and it needs
//! no engine. What is heard and how loud bl-model's parts say, as for the
//! engine, so the joined clip plays as they did.

use crate::copies::{copy_id, Source, Want};
use crate::made::{self, How, MadeFrom};
use crate::patched::Patched;
use crate::wav::Floats;
use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::AssetKind;
use bl_model::{courses, db_to_gain, Clip, ClipId, Course, GainTable, Join, Part, Patches, Sound};
use std::path::{Path, PathBuf};

/// Frames worked out at a time.
const BLOCK: usize = 1 << 14;

/// One part and the file its sound is in.
struct Voice<'a> {
    part: &'a Part,
    clip: &'a Clip,
    course: &'a Course,
    line: GainTable,
    file: Patched,
    channels: usize,
}

impl Voice<'_> {
    /// Add what's heard of it from song sample `at` on.
    fn add(&mut self, at: i64, out: &mut [Vec<f32>], x: &mut [Vec<f32>]) -> Result<()> {
        let frames = out.first().map_or(0, Vec::len) as i64;
        let from = self.part.start.max(at);
        let to = self.part.end.min(at.saturating_add(frames));
        if from >= to {
            return Ok(());
        }
        let n = (to - from) as usize;
        self.read(from - self.clip.start, &mut x[..self.channels], n)?;
        let (skip, last) = ((from - at) as usize, self.channels - 1);
        let gain = db_to_gain(self.clip.gain_db);
        for i in 0..n {
            let at = from + i as i64;
            let g = gain * self.line.at(at) * self.part.fades_at(at);
            for (k, y) in out.iter_mut().enumerate() {
                y[skip + i] += (f64::from(x[k.min(last)][i]) * g) as f32;
            }
        }
        Ok(())
    }

    /// `n` samples of its sound, from `into` the clip on, going round if it
    /// does.
    fn read(&mut self, into: i64, x: &mut [Vec<f32>], n: usize) -> Result<()> {
        let round = self.course.repeat;
        let mut done = 0;
        while done < n {
            let mut from = self.course.offset + into + done as i64;
            let mut run = n - done;
            if round.length > 0 {
                let in_loop = (from - round.from).rem_euclid(round.length);
                from = round.from + in_loop;
                run = run.min((round.length - in_loop) as usize);
            }
            if from < 0 {
                run = run.min(from.unsigned_abs() as usize);
                x.iter_mut().for_each(|c| c[done..done + run].fill(0.0));
            } else {
                let mut part: Vec<&mut [f32]> =
                    x.iter_mut().map(|c| &mut c[done..done + run]).collect();
                let read = self.file.read(from as u64, &mut part);
                read.map_err(ProjectError::Media)?;
            }
            done += run;
        }
        Ok(())
    }
}

/// Gone again unless it was moved to its place.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl ProjectBundle {
    /// Join clips of one track into one (`Project::plan_join`): audio into a
    /// new file beside the others, which stay as they are; notes into one
    /// clip. One undo step.
    pub fn join_clips(&mut self, ids: &[ClipId]) -> Result<ClipId> {
        let plan = self.project().plan_join(ids)?;
        if plan.is_midi() {
            return Ok(self.project_mut().join(&plan, None)?);
        }
        std::fs::create_dir_all(self.cache_dir())?;
        let file = Unfinished(
            self.cache_dir()
                .join(format!("join-{}.wav", std::process::id())),
        );
        self.write_joined(&plan, &file.0)?;
        let track = self.project().snapshot();
        let track = track.find(plan.track).map_or("Audio", |n| n.name.as_str());
        let name = format!("{track} (joined)");
        let asset = self.folder_mut().adopt(&file.0, AssetKind::Audio, &name)?;
        self.folder().save()?;
        tracing::info!("joined {} clips into {}", ids.len(), asset.path);
        let from = MadeFrom {
            made: asset.id.clone(),
            how: How::Join,
            start: plan.start,
            rate: self.project().tempo_map().rate(),
            moment: self.project().mark().to_hex(),
            of: made::pieces(plan.clips.iter()),
        };
        made::note(self.root(), &[from]);
        Ok(self.project_mut().join(&plan, Some(&asset.id))?)
    }

    fn write_joined(&self, plan: &Join, to: &Path) -> Result<()> {
        let failed = ProjectError::Media;
        let map = self.project().tempo_map();
        let heard = courses(&plan.clips, &map);
        let mut voices = Vec::with_capacity(plan.parts.len());
        for part in &plan.parts {
            let (clip, course) = (&plan.clips[part.clip], &heard[part.clip]);
            let file = self.sound_file(clip, course, map.rate())?;
            // What was made of the recording has its patches in it already.
            let patches = match course.sound {
                Sound::Recording => clip.patches.clone(),
                _ => Patches::default(),
            };
            let all = (0, i64::MAX);
            let file = Patched::open(&file, self.root(), &patches, all).map_err(failed)?;
            voices.push(Voice {
                part,
                clip,
                course,
                line: clip.gain_table(),
                channels: usize::from(file.info().channels).max(1),
                file,
            });
        }
        // One channel is heard on both sides, two each on its own.
        let widest = voices.iter().map(|v| v.channels).max().unwrap_or(1);
        let channels = widest.min(2);
        let mut w = Floats::create(to, channels as u16, map.rate(), self.copies().room())?;
        let mut x = vec![vec![0f32; BLOCK]; widest];
        let mut at = plan.start;
        while at < plan.end {
            let n = (plan.end - at).min(BLOCK as i64) as usize;
            let mut y = vec![vec![0f32; n]; channels];
            for v in &mut voices {
                v.add(at, &mut y, &mut x)?;
            }
            w.write(&y.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
            at += n as i64;
        }
        w.finish()?;
        Ok(())
    }

    /// The file of what a clip plays: its recording at the song's rate, or
    /// the good stretched copy, made now if it has to be.
    fn sound_file(&self, clip: &Clip, course: &Course, rate: u32) -> Result<PathBuf> {
        let transpose = clip.stretch.transpose;
        let (from, to) = course.sound.window();
        let patches = clip.patches.around(from, to);
        let id = copy_id(&clip.asset, &course.sound, transpose, &patches, rate);
        if id == clip.asset {
            return self.playable(&clip.asset);
        }
        let source: Source = self.source(&clip.asset).map_err(ProjectError::Media)?;
        let want = Want {
            id,
            asset: clip.asset.clone(),
            sound: course.sound.clone(),
            transpose,
            patches,
            uses: Vec::new(),
        };
        let made = self.copies().made(&want, rate, &source);
        made.map_err(ProjectError::Media)
    }
}

#[cfg(test)]
mod tests;
