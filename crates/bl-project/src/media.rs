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
    let r = hound::WavReader::open(path).map_err(|e| wav_err(path, e))?;
    let s = r.spec();
    if s.channels == 0 || s.sample_rate == 0 {
        return Err(ProjectError::Media(format!(
            "{}: empty format",
            path.display()
        )));
    }
    Ok(AudioInfo {
        sample_rate: s.sample_rate,
        channels: s.channels,
        frames: r.duration() as u64,
        bits: s.bits_per_sample,
        float: s.sample_format == hound::SampleFormat::Float,
    })
}

/// Read a whole WAV file as interleaved f32 in -1..1.
fn read_f32(path: &Path) -> Result<(AudioInfo, Vec<f32>)> {
    let info = probe(path)?;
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

    /// The file the engine should play for `asset_id`: the original when its
    /// rate matches the project's, otherwise a cached conversion (built now
    /// if missing — call this off the audio thread).
    pub fn playable_path(&self, asset_id: &str) -> Result<PathBuf> {
        let asset = self
            .folder()
            .get(asset_id)
            .ok_or_else(|| ProjectError::Media(format!("no asset {asset_id}")))?;
        let original = self.folder().abs_path(asset);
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
