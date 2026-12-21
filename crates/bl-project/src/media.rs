//! Audio import and the sample-rate conversion cache (ADR-0003).
//!
//! A project runs at one sample rate. Imported files are copied into
//! `Audio Files/` untouched, whatever their rate. When a file's rate differs
//! from the project's, the engine plays a converted copy kept in
//! `Project/Cache/<hash>-<rate>.wav`; the cache can be deleted at any time and
//! is rebuilt on demand. Clip positions and lengths are in project samples.

use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::{AssetKind, PROJECT_DIR};
use bl_model::{Clip, NodeId};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler, WindowFunction};
use std::path::{Path, PathBuf};

pub const CACHE_DIR: &str = "Cache";

// What an audio file may claim in its header. Anything outside is refused
// before reading, so a damaged or hostile file can't send the converter into
// a giant FFT or an out-of-range shift.
pub const MAX_CHANNELS: u16 = 64;
pub const MIN_FILE_RATE: u32 = 1_000;
pub const MAX_FILE_RATE: u32 = 768_000;
/// Conversion holds the whole file in memory for now (streaming comes with
/// the M2 decoder work): refuse files over 2 GiB of f32 rather than run out.
pub const MAX_CONVERT_SAMPLES: u64 = 512 * 1024 * 1024;

/// What a WAV file holds, from its header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub bits: u16,
    pub float: bool,
}

impl AudioInfo {
    /// Length in samples at `rate`, rounded to the nearest sample.
    pub fn frames_at(&self, rate: u32) -> u64 {
        if rate == self.sample_rate {
            return self.frames;
        }
        ((self.frames as u128 * rate as u128 + self.sample_rate as u128 / 2)
            / self.sample_rate as u128) as u64
    }
}

fn wav_err(path: &Path, e: hound::Error) -> ProjectError {
    ProjectError::Media(format!("{}: {e}", path.display()))
}

/// Read a WAV header. WAV and BWF only for now; other formats arrive with
/// the decoder work in M2.
pub fn probe(path: impl AsRef<Path>) -> Result<AudioInfo> {
    let path = path.as_ref();
    if crate::rf64::is_rf64(path) {
        return crate::rf64::head(path)
            .map(|h| h.info)
            .map_err(ProjectError::Media);
    }
    let r = hound::WavReader::open(path).map_err(|e| wav_err(path, e))?;
    let s = r.spec();
    let float = s.sample_format == hound::SampleFormat::Float;
    let why = if !(1..=MAX_CHANNELS).contains(&s.channels) {
        Some(format!("{} channels", s.channels))
    } else if !(MIN_FILE_RATE..=MAX_FILE_RATE).contains(&s.sample_rate) {
        Some(format!("a sample rate of {} Hz", s.sample_rate))
    } else if (float && s.bits_per_sample != 32)
        || (!float && !(8..=32).contains(&s.bits_per_sample))
    {
        Some(format!("{}-bit samples", s.bits_per_sample))
    } else {
        None
    };
    if let Some(why) = why {
        return Err(ProjectError::Media(format!(
            "{}: Backline can't use audio with {why}",
            path.display()
        )));
    }
    Ok(AudioInfo {
        sample_rate: s.sample_rate,
        channels: s.channels,
        frames: r.duration() as u64,
        bits: s.bits_per_sample,
        float,
    })
}

/// Read a whole WAV file as interleaved f32 in -1..1.
fn read_f32(path: &Path) -> Result<(AudioInfo, Vec<f32>)> {
    let info = probe(path)?;
    if crate::rf64::is_rf64(path) {
        let h = crate::rf64::head(path).map_err(ProjectError::Media)?;
        let mut v = Vec::new();
        crate::rf64::for_samples(path, &h, 0, h.info.frames, |s| v.push(s))
            .map_err(ProjectError::Media)?;
        return Ok((info, v));
    }
    let mut r = hound::WavReader::open(path).map_err(|e| wav_err(path, e))?;
    let samples: std::result::Result<Vec<f32>, _> = if info.float {
        r.samples::<f32>().collect()
    } else {
        let scale = 1.0 / (1u64 << (info.bits - 1)) as f32;
        r.samples::<i32>()
            .map(|s| s.map(|v| v as f32 * scale))
            .collect()
    };
    Ok((info, samples.map_err(|e| wav_err(path, e))?))
}

/// An input FFT size for converting `from` to `rate`: a whole number of
/// rate-ratio periods, with both the input and output FFT sizes even (an odd
/// size delays the output by half a sample, which `process_all` does not remove) and at least 1024.
fn even_fft_size(from: u32, rate: u32) -> usize {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    let g = gcd(from, rate);
    let (period_in, period_out) = ((from / g) as usize, (rate / g) as usize);
    let mut m = 1024usize.div_ceil(period_in).max(1);
    // Both the input and output FFT sizes must be even.
    if (period_in * m) % 2 == 1 || (period_out * m) % 2 == 1 {
        m += m % 2;
    }
    period_in * m
}

/// Convert `src` to `rate`, writing 32-bit float WAV to `dst` (atomically).
/// Uses rubato's FFT resampler; the result is trimmed so that it lines up
/// with the source sample for sample (no added delay) and has exactly
/// `AudioInfo::frames_at(rate)` frames.
pub fn resample_file(src: &Path, dst: &Path, rate: u32) -> Result<AudioInfo> {
    let head = probe(src)?;
    if head.frames.saturating_mul(head.channels as u64) > MAX_CONVERT_SAMPLES {
        return Err(ProjectError::Media(format!(
            "{} is too long to convert to {rate} Hz yet; convert it to the project's rate first",
            src.display()
        )));
    }
    if !(MIN_FILE_RATE..=MAX_FILE_RATE).contains(&rate) {
        return Err(ProjectError::Media(format!("can't convert to {rate} Hz")));
    }
    let (info, input) = read_f32(src)?;
    let ch = info.channels as usize;
    let frames_in = info.frames as usize;
    let frames_out = info.frames_at(rate) as usize;

    let output: Vec<f32> = if frames_in == 0 {
        Vec::new()
    } else {
        let mut rs = Fft::<f32>::new_custom(
            info.sample_rate as usize,
            rate as usize,
            even_fft_size(info.sample_rate, rate),
            1,
            ch,
            WindowFunction::BlackmanHarris2,
            FixedSync::Both,
        )
        .map_err(|e| ProjectError::Media(format!("resampler: {e}")))?;
        let adapter = InterleavedSlice::new(&input, ch, frames_in)
            .map_err(|e| ProjectError::Media(format!("resampler input: {e}")))?;
        let out = rs
            .process_all(&adapter, frames_in, None)
            .map_err(|e| ProjectError::Media(format!("resampling {}: {e}", src.display())))?;
        let mut v = out.take_data();
        v.resize(frames_out * ch, 0.0);
        v
    };

    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = dst.with_extension("wav.part");
    {
        let spec = hound::WavSpec {
            channels: info.channels,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&part, spec).map_err(|e| wav_err(&part, e))?;
        for s in &output {
            w.write_sample(*s).map_err(|e| wav_err(&part, e))?;
        }
        w.finalize().map_err(|e| wav_err(&part, e))?;
    }
    std::fs::rename(&part, dst)?;
    Ok(AudioInfo {
        sample_rate: rate,
        frames: frames_out as u64,
        bits: 32,
        float: true,
        ..info
    })
}

/// The result of importing one audio file onto a track.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub asset_id: String,
    pub info: AudioInfo,
    pub clip: Clip,
    /// The file was already in the project (same bytes), so nothing was copied.
    pub reused: bool,
}

impl ProjectBundle {
    pub fn cache_dir(&self) -> PathBuf {
        self.root().join(PROJECT_DIR).join(CACHE_DIR)
    }

    /// Copy `src` into `Audio Files/` (or reuse an identical file already
    /// there) and place it on `track` at `start` (project samples). Saves the
    /// manifest; the song itself is saved by the next save or autosave.
    pub fn import_audio(
        &mut self,
        src: impl AsRef<Path>,
        track: NodeId,
        start: i64,
    ) -> Result<Imported> {
        let src = src.as_ref();
        let info = probe(src)?;
        let rate = self.project().snapshot().sample_rate;
        let name = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Audio".into());

        let before = self.folder().manifest().assets.len();
        let asset = self.folder_mut().import(src, AssetKind::Audio, &name)?;
        let reused = self.folder().manifest().assets.len() == before;
        self.folder().save()?;

        let clip = Clip {
            asset: asset.id.clone(),
            start,
            length: info.frames_at(rate) as i64,
            offset: 0,
            gain_db: 0.0,
            ..Default::default()
        };
        self.project_mut().add_clip(track, &clip)?;
        tracing::info!(
            "imported {} ({} Hz, {} ch, {} frames){}",
            asset.path,
            info.sample_rate,
            info.channels,
            info.frames,
            if reused { ", reused existing file" } else { "" }
        );
        Ok(Imported {
            asset_id: asset.id,
            info,
            clip,
            reused,
        })
    }

    /// Keep a freeze of `track` rendered to `src` (plan §2: freeze): the
    /// file joins the song's audio and the track plays it from now on.
    /// One undo step (undo unfreezes); the file stays in the folder.
    pub fn freeze_from(&mut self, src: impl AsRef<Path>, track: NodeId) -> Result<String> {
        let src = src.as_ref();
        let info = probe(src)?;
        let rate = self.project().snapshot().sample_rate;
        let name = self
            .project()
            .snapshot()
            .find(track)
            .map(|n| format!("{} (frozen)", n.name))
            .unwrap_or_else(|| "Frozen".into());
        let asset = self.folder_mut().import(src, AssetKind::Audio, &name)?;
        self.folder().save()?;
        let length = info.frames_at(rate) as i64;
        self.project_mut()
            .set_frozen(track, Some((asset.id.as_str(), length)))?;
        tracing::info!("froze a track to {} ({length} samples)", asset.path);
        Ok(asset.id)
    }

    /// The file the engine should play for `asset_id`: the original when its
    /// rate matches the project's, otherwise a cached conversion (built now
    /// if missing — call this off the audio thread).
    /// The loudest sample (linear, any channel) in `frames` frames of an
    /// asset from `offset`, as it plays (at the song's rate): what clip
    /// normalize aims at. Reads only that stretch, a block at a time;
    /// non-finite samples count as silence; past the file's end is silence.
    pub fn peak_of(&self, asset_id: &str, offset: u64, frames: u64) -> Result<f32> {
        let path = self.playable_path(asset_id)?;
        let info = probe(&path)?;
        let start = offset.min(info.frames);
        let end = offset.saturating_add(frames).min(info.frames);
        if end <= start {
            return Ok(0.0);
        }
        let mut peak = 0f32;
        let keep = |peak: &mut f32, v: f32| {
            if v.is_finite() {
                *peak = peak.max(v.abs());
            }
        };
        if crate::rf64::is_rf64(&path) {
            let h = crate::rf64::head(&path).map_err(ProjectError::Media)?;
            crate::rf64::for_samples(&path, &h, start, end - start, |s| keep(&mut peak, s))
                .map_err(ProjectError::Media)?;
            return Ok(peak);
        }
        let mut r = hound::WavReader::open(&path).map_err(|e| wav_err(&path, e))?;
        let start32 = u32::try_from(start)
            .map_err(|_| ProjectError::Media(format!("{}: too long to seek", path.display())))?;
        r.seek(start32)
            .map_err(|e| ProjectError::Media(format!("{}: {e}", path.display())))?;
        let want = (end - start) * info.channels as u64;
        if info.float {
            for s in r.samples::<f32>().take(want as usize) {
                keep(&mut peak, s.map_err(|e| wav_err(&path, e))?);
            }
        } else {
            let scale = 1.0 / (1u64 << (info.bits - 1)) as f32;
            for s in r.samples::<i32>().take(want as usize) {
                keep(&mut peak, s.map_err(|e| wav_err(&path, e))? as f32 * scale);
            }
        }
        Ok(peak)
    }

    pub fn playable_path(&self, asset_id: &str) -> Result<PathBuf> {
        let asset = self
            .folder()
            .get(asset_id)
            .ok_or_else(|| ProjectError::Media(format!("no asset {asset_id}")))?;
        let original = self.folder().resolve(asset)?;
        let rate = self.project().snapshot().sample_rate;
        let info = probe(&original)?;
        if info.sample_rate == rate {
            return Ok(original);
        }
        let cached = self.cache_dir().join(format!(
            "{}-{rate}.wav",
            &asset.hash[..16.min(asset.hash.len())]
        ));
        if !cached.exists() {
            tracing::info!(
                "converting {} from {} Hz to {rate} Hz",
                asset.path,
                info.sample_rate
            );
            resample_file(&original, &cached, rate)?;
        }
        Ok(cached)
    }

    /// Delete every cached conversion. Safe at any time when nothing is playing.
    pub fn clear_cache(&self) -> Result<()> {
        match std::fs::remove_dir_all(self.cache_dir()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// A finished recording, now part of the project.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedTake {
    pub asset_id: String,
    /// 1-based take number on this track ("Vox Lead take 03").
    pub take: u32,
    /// Path relative to the project folder.
    pub path: String,
    pub clip: Clip,
}

impl ProjectBundle {
    /// Bring a just-recorded WAV into the project: name it "<track> take NN",
    /// stamp its timeline position into the BWF `bext` chunk (so other DAWs
    /// place it at the right time), move it into `Audio Files`, and put it on
    /// `track` at `start` (project samples). `date` and `time` are the
    /// recording's wall-clock start ("yyyy-mm-dd", "hh:mm:ss"), supplied by
    /// the caller. The recorded file is moved (renamed when on the same drive).
    pub fn add_recorded_take(
        &mut self,
        recorded: impl AsRef<Path>,
        track: NodeId,
        start: i64,
        date: &str,
        time: &str,
    ) -> Result<RecordedTake> {
        let recorded = recorded.as_ref();
        let snap = self.project().snapshot();
        let project_rate = snap.sample_rate;
        let track_name = snap
            .walk()
            .into_iter()
            .find(|(_, n)| n.id == track)
            .map(|(_, n)| n.name.clone())
            .ok_or(bl_model::ModelError::NoSuchNode(track))?;
        let kind = self.project().kind(track)?;
        if !kind.holds_clips() {
            return Err(bl_model::ModelError::NotATrack(track, kind).into());
        }

        // Next take number: one more than the highest already in the project.
        let prefix = format!("{} take ", bl_assets::safe_file_name(&track_name));
        let take = self
            .folder()
            .manifest()
            .assets
            .values()
            .filter_map(|a| {
                let stem = Path::new(&a.path).file_stem()?.to_str()?.to_string();
                stem.strip_prefix(&prefix)?.parse::<u32>().ok()
            })
            .max()
            .unwrap_or(0)
            + 1;
        let name = format!("{track_name} take {take:02}");

        let info = probe(recorded)?;
        let start_at_file_rate =
            (start.max(0) as u128 * info.sample_rate as u128 / project_rate.max(1) as u128) as u64;
        bl_assets::bwf::write_bext(
            recorded,
            &bl_assets::bwf::BextInfo {
                description: name.clone(),
                originator: "Backline".into(),
                originator_reference: String::new(),
                origination_date: date.into(),
                origination_time: time.into(),
                time_reference: start_at_file_rate,
            },
        )
        .map_err(|e| ProjectError::Media(format!("{}: {e}", recorded.display())))?;

        let asset = self.folder_mut().adopt(recorded, AssetKind::Audio, &name)?;
        self.folder().save()?;
        let clip = Clip {
            asset: asset.id.clone(),
            start,
            length: info.frames_at(project_rate) as i64,
            offset: 0,
            gain_db: 0.0,
            ..Default::default()
        };
        self.project_mut().add_clip(track, &clip)?;
        tracing::info!("recorded {} at sample {start}", asset.path);
        Ok(RecordedTake {
            asset_id: asset.id,
            take,
            path: asset.path,
            clip,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::NodeKind;

    fn write_sine(path: &Path, rate: u32, channels: u16, frames: u32, hz: f32) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..frames {
            let v = (i as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * 0.5;
            for _ in 0..channels {
                w.write_sample((v * 8_388_607.0) as i32).unwrap();
            }
        }
        w.finalize().unwrap();
    }

    fn bundle(d: &Path) -> (ProjectBundle, NodeId) {
        let mut b = ProjectBundle::create(d.join("S.backline"), "S", None).unwrap();
        let t = b
            .project_mut()
            .add_node(None, NodeKind::AudioTrack, "Gtr")
            .unwrap();
        (b, t)
    }

    #[test]
    fn recorded_takes_are_named_stamped_and_placed() {
        let d = tempfile::tempdir().unwrap();
        let (mut b, t) = bundle(d.path()); // track "Gtr", project at 48 kHz

        let rec1 = d.path().join("rec-0001.wav");
        write_sine(&rec1, 48_000, 1, 48_000, 440.0);
        let a = b
            .add_recorded_take(&rec1, t, 96_000, "2026-12-19", "20:15:00")
            .unwrap();
        assert_eq!(
            (a.take, a.path.as_str()),
            (1, "Audio Files/Gtr take 01.wav")
        );
        assert_eq!((a.clip.start, a.clip.length), (96_000, 48_000));
        assert!(!rec1.exists(), "the recording is moved into the project");
        let stored = b.root().join(&a.path);
        let bext = bl_assets::bwf::read_bext(&stored).unwrap().unwrap();
        assert_eq!(bext.time_reference, 96_000);
        assert_eq!(bext.description, "Gtr take 01");
        assert_eq!(bext.originator, "Backline");
        assert_eq!(bext.origination_date, "2026-12-19");
        assert!(
            b.folder().verify().is_empty(),
            "manifest hash matches the stamped file"
        );

        // A second take, recorded at 44.1 kHz: numbered 02, stamped at the
        // file's own rate, placed in project samples.
        let rec2 = d.path().join("rec-0002.wav");
        write_sine(&rec2, 44_100, 2, 44_100, 440.0);
        let b2 = b
            .add_recorded_take(&rec2, t, 48_000, "2026-12-19", "20:16:00")
            .unwrap();
        assert_eq!(b2.take, 2);
        assert_eq!((b2.clip.start, b2.clip.length), (48_000, 48_000));
        let bext2 = bl_assets::bwf::read_time_reference(b.root().join(&b2.path)).unwrap();
        assert_eq!(bext2, Some(44_100));

        // Not onto a stack, and a failed take leaves the recording in place.
        let s = b
            .project_mut()
            .add_node(None, NodeKind::SummingStack, "Sum")
            .unwrap();
        let rec3 = d.path().join("rec-0003.wav");
        write_sine(&rec3, 48_000, 1, 100, 440.0);
        assert!(b.add_recorded_take(&rec3, s, 0, "", "").is_err());
        assert!(rec3.exists());
    }

    #[test]
    fn probe_reads_header() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.wav");
        write_sine(&p, 44_100, 2, 44_100, 440.0);
        let i = probe(&p).unwrap();
        assert_eq!(
            (i.sample_rate, i.channels, i.frames, i.bits, i.float),
            (44_100, 2, 44_100, 24, false)
        );
        assert_eq!(i.frames_at(48_000), 48_000);
        assert!(probe(d.path().join("missing.wav")).is_err());
        std::fs::write(d.path().join("junk.wav"), b"not a wave").unwrap();
        assert!(probe(d.path().join("junk.wav")).is_err());
    }

    #[test]
    fn rf64_recordings_import_play_and_normalize() {
        let d = tempfile::tempdir().unwrap();
        let (mut b, t) = bundle(d.path());
        // At the project's rate: played as it is.
        let src = d.path().join("Long take.wav");
        crate::rf64::tests::write_rf64(&src, 48_000, 2, &[0, 0, 8_192, -16_384, 4_096, 0], 0);
        let a = b.import_audio(&src, t, 0).unwrap();
        assert_eq!(a.clip.length, 3);
        assert_eq!(b.peak_of(&a.clip.asset, 0, 3).unwrap(), 0.5);
        assert_eq!(b.peak_of(&a.clip.asset, 2, 1).unwrap(), 0.125);
        assert_eq!(
            b.playable_path(&a.clip.asset).unwrap(),
            b.root().join("Audio Files").join("Long take.wav")
        );
        // At another rate: converted from RF64 to the cache.
        let other = d.path().join("Other rate.wav");
        let tone: Vec<i16> = (0..4_410)
            .map(|i| ((i as f32 * 0.05).sin() * 16_000.0) as i16)
            .collect();
        crate::rf64::tests::write_rf64(&other, 44_100, 1, &tone, 0);
        let a = b.import_audio(&other, t, 0).unwrap();
        assert_eq!(a.clip.length, 4_800);
        let cached = b.playable_path(&a.clip.asset).unwrap();
        assert_eq!(probe(&cached).unwrap().frames, 4_800);
        assert!((b.peak_of(&a.clip.asset, 0, 4_800).unwrap() - 0.488).abs() < 0.02);
    }

    #[test]
    fn import_places_clip_in_project_samples_and_dedupes() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("Riff.wav");
        write_sine(&src, 44_100, 1, 22_050, 220.0); // half a second
        let (mut b, t) = bundle(d.path());

        let a = b.import_audio(&src, t, 1_000).unwrap();
        assert!(!a.reused);
        assert_eq!(a.clip.start, 1_000);
        assert_eq!(
            a.clip.length, 24_000,
            "half a second at the project's 48 kHz"
        );
        assert!(b.root().join("Audio Files").join("Riff.wav").exists());

        let again = b.import_audio(&src, t, 50_000).unwrap();
        assert!(again.reused);
        assert_eq!(again.asset_id, a.asset_id);
        let snap = b.project().snapshot();
        let (_, track) = snap.walk().into_iter().find(|(_, n)| n.id == t).unwrap();
        assert_eq!(track.clips.len(), 2);

        // Importing onto a stack is refused and copies nothing new.
        let s = b
            .project_mut()
            .add_node(None, NodeKind::SummingStack, "Sum")
            .unwrap();
        assert!(b.import_audio(&src, s, 0).is_err());
    }

    #[test]
    fn matching_rate_plays_original_mismatch_builds_cache() {
        let d = tempfile::tempdir().unwrap();
        let same = d.path().join("same.wav");
        let other = d.path().join("other.wav");
        write_sine(&same, 48_000, 1, 4_800, 1_000.0);
        write_sine(&other, 44_100, 2, 44_100, 1_000.0);
        let (mut b, t) = bundle(d.path());
        let s = b.import_audio(&same, t, 0).unwrap();
        let o = b.import_audio(&other, t, 0).unwrap();

        let p = b.playable_path(&s.asset_id).unwrap();
        assert!(p.starts_with(b.root().join("Audio Files")));

        let c = b.playable_path(&o.asset_id).unwrap();
        assert!(c.starts_with(b.cache_dir()));
        let ci = probe(&c).unwrap();
        assert_eq!(
            (ci.sample_rate, ci.channels, ci.frames),
            (48_000, 2, 48_000)
        );
        assert_eq!(
            ci.frames as i64, o.clip.length,
            "cache length matches the clip"
        );

        // Content check: a 1 kHz sine stays a 1 kHz sine at the same level and
        // phase (no added delay). Compare against an ideal sine mid-file.
        let (_, data) = read_f32(&c).unwrap();
        let mut err = 0.0f32;
        for i in 10_000..38_000usize {
            let want = (i as f32 / 48_000.0 * 1_000.0 * std::f32::consts::TAU).sin() * 0.5;
            err = err
                .max((data[i * 2] - want).abs())
                .max((data[i * 2 + 1] - want).abs());
        }
        assert!(err < 1e-3, "resampled sine deviates by {err}");

        // Second call reuses the cache; clearing it is harmless.
        let modified = std::fs::metadata(&c).unwrap().modified().unwrap();
        assert_eq!(b.playable_path(&o.asset_id).unwrap(), c);
        assert_eq!(std::fs::metadata(&c).unwrap().modified().unwrap(), modified);
        b.clear_cache().unwrap();
        b.clear_cache().unwrap();
        assert!(!c.exists());
        assert!(b.playable_path(&o.asset_id).unwrap().exists());
    }

    #[test]
    fn conversions_keep_level_and_phase_across_rate_pairs() {
        let d = tempfile::tempdir().unwrap();
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (22_050, 48_000),
            (88_200, 96_000),
            (32_000, 44_100),
        ] {
            let src = d.path().join(format!("{from}.wav"));
            let dst = d.path().join(format!("{from}-{to}.wav"));
            write_sine(&src, from, 1, from, 997.0);
            let i = resample_file(&src, &dst, to).unwrap();
            assert_eq!(i.frames, to as u64, "{from}->{to} length");
            let (_, data) = read_f32(&dst).unwrap();
            let mut err = 0.0f32;
            for (n, v) in data
                .iter()
                .enumerate()
                .take(to as usize * 4 / 5)
                .skip(to as usize / 5)
            {
                let want = (n as f32 / to as f32 * 997.0 * std::f32::consts::TAU).sin() * 0.5;
                err = err.max((v - want).abs());
            }
            assert!(err < 2e-3, "{from}->{to}: deviates by {err}");
        }
    }

    #[test]
    fn empty_file_converts_to_empty_file() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("empty.wav");
        write_sine(&src, 96_000, 1, 0, 1.0);
        let out = d.path().join("out.wav");
        let i = resample_file(&src, &out, 48_000).unwrap();
        assert_eq!(i.frames, 0);
        assert_eq!(probe(&out).unwrap().frames, 0);
    }
}
