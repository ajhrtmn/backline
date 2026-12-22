//! Audio import and the sample-rate conversion cache (ADR-0003).
//!
//! A project runs at one sample rate. Imported files are copied into
//! `Audio Files/` untouched, whatever their rate and format. When a file isn't
//! a WAV at the project's rate, the engine plays a converted copy kept in
//! `Project/Cache/<hash>-<rate>.wav`; the cache can be deleted at any time
//! and is rebuilt on demand. A clip at another speed or pitch plays a
//! stretched copy (`copies.rs`). Clip positions and lengths are in project
//! samples, counted in the sound as it plays.

use crate::copies::{Copies, Settings, Source, Want};
use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::{AssetKind, PROJECT_DIR};
use bl_model::{Clip, NodeId, Recorded, Stretch};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler, WindowFunction};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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

/// Read a WAV header (WAV, BWF and RF64). Other formats go through
/// `bl_assets::decode`; see [`read_audio`].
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

/// Whether a file starts like the WAV kinds Backline plays as they are.
fn is_wav(path: &Path) -> Result<bool> {
    use std::io::Read;
    let mut magic = [0u8; 4];
    let mut file = std::fs::File::open(path)
        .map_err(|e| ProjectError::Media(format!("{}: {e}", path.display())))?;
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(matches!(&magic, b"RIFF" | b"RF64" | b"BW64")),
        // Too short to be anything: the WAV reader says so.
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(true),
        Err(e) => Err(e.into()),
    }
}

/// Read a whole audio file of any kind Backline understands, as interleaved
/// f32. The length in the result is what was read, not what a header claims.
pub fn read_audio(src: &Path) -> Result<(AudioInfo, Vec<f32>)> {
    let bad = |e: String| ProjectError::Media(format!("{}: {e}", src.display()));
    if is_wav(src)? {
        // Compressed WAVs exist (ADPCM); the decoder has those.
        if let Ok(head) = probe(src) {
            if head.frames.saturating_mul(head.channels as u64) > MAX_CONVERT_SAMPLES {
                return Err(bad(
                    "it's too long to convert yet; convert it to a WAV at the song's rate first"
                        .into(),
                ));
            }
            return read_f32(src);
        }
    }
    let a = bl_assets::decode::read(src, None, MAX_CONVERT_SAMPLES).map_err(bad)?;
    Ok((
        AudioInfo {
            sample_rate: a.rate,
            channels: a.channels,
            frames: a.frames() as u64,
            bits: 32,
            float: true,
        },
        a.samples,
    ))
}

/// Read `src` at `rate`, `stretch`ed by the light stretcher: a preview, which
/// can't wait for the good one.
pub fn conform(src: &Path, rate: u32, stretch: Stretch) -> Result<(AudioInfo, Vec<f32>)> {
    let (info, input) = read_audio(src)?;
    shape(info, input, src, rate, stretch, &|| true)
}

/// [`conform`] for listening to a file in a browser: one longer than
/// `longest` seconds gives only its first `part` seconds, so a two-hour
/// recording answers as fast as a loop. Gives up with an error soon after
/// `go` says no.
pub fn conform_start(
    src: &Path,
    rate: u32,
    stretch: Stretch,
    (longest, part): (f64, f64),
    go: &dyn Fn() -> bool,
) -> Result<(AudioInfo, Vec<f32>)> {
    let head = bl_assets::decode::head(src).ok();
    let long = head.filter(|h| {
        h.frames
            .is_some_and(|f| f as f64 / f64::from(h.rate) > longest)
    });
    let Some(h) = long else {
        let (info, input) = read_audio(src)?;
        return shape(info, input, src, rate, stretch, go);
    };
    let frames = (part * f64::from(h.rate)) as u64;
    let a = bl_assets::decode::read(src, Some(frames), MAX_CONVERT_SAMPLES)
        .map_err(|e| ProjectError::Media(format!("{}: {e}", src.display())))?;
    let info = AudioInfo {
        sample_rate: a.rate,
        channels: a.channels,
        frames: a.frames() as u64,
        bits: 32,
        float: true,
    };
    shape(info, a.samples, src, rate, stretch, go)
}

/// Samples as read, to samples as the song plays them.
fn shape(
    info: AudioInfo,
    input: Vec<f32>,
    src: &Path,
    rate: u32,
    stretch: Stretch,
    go: &dyn Fn() -> bool,
) -> Result<(AudioInfo, Vec<f32>)> {
    let stopped = || ProjectError::Media(format!("{}: no longer wanted", src.display()));
    if !go() {
        return Err(stopped());
    }
    let (info, samples) = resample(info, input, rate, src)?;
    let stretch = Stretch::new(stretch.speed, stretch.transpose);
    if stretch.is_none() {
        return Ok((info, samples));
    }
    if stretch
        .frames(info.frames)
        .saturating_mul(info.channels as u64)
        > MAX_CONVERT_SAMPLES
    {
        return Err(ProjectError::Media(format!(
            "{} is too long to slow down that much",
            src.display()
        )));
    }
    let ch = info.channels as usize;
    let planes: Vec<Vec<f32>> = (0..ch)
        .map(|c| samples.iter().skip(c).step_by(ch).copied().collect())
        .collect();
    drop(samples);
    let played = bl_dsp::stretch::stretch_while(
        &planes,
        rate,
        stretch.speed,
        i32::from(stretch.transpose),
        go,
    )
    .ok_or_else(stopped)?;
    let frames = played.first().map_or(0, Vec::len);
    let mut out = Vec::with_capacity(frames * ch);
    for i in 0..frames {
        out.extend(played.iter().map(|p| p[i]));
    }
    Ok((
        AudioInfo {
            frames: frames as u64,
            ..info
        },
        out,
    ))
}

/// Convert `src` to `rate` into a 32-bit float WAV at `dst`, written beside
/// it and then renamed, so a crash never leaves half a file under its name
/// and two threads making the same one don't trip over each other.
pub fn resample_file(src: &Path, dst: &Path, rate: u32) -> Result<AudioInfo> {
    static PART: AtomicU64 = AtomicU64::new(0);
    let (info, output) = conform(src, rate, Stretch::NONE)?;
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = dst.with_extension(format!(
        "{}-{}.part",
        std::process::id(),
        PART.fetch_add(1, Ordering::Relaxed)
    ));
    let written = write_wav(&part, info.channels, rate, &output)
        .and_then(|()| std::fs::rename(&part, dst).map_err(Into::into));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        // Another thread finished the same file and it is being played
        // (Windows won't replace an open file): theirs is as good.
        if !dst.exists() {
            return Err(e);
        }
    }
    Ok(info)
}

fn write_wav(path: &Path, channels: u16, rate: u32, samples: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| wav_err(path, e))?;
    for s in samples {
        w.write_sample(*s).map_err(|e| wav_err(path, e))?;
    }
    w.finalize().map_err(|e| wav_err(path, e))
}

/// Bring `input` to `rate` with rubato's FFT resampler. The result lines up
/// with the source sample for sample (no added delay) and has exactly
/// `AudioInfo::frames_at(rate)` frames.
fn resample(
    info: AudioInfo,
    input: Vec<f32>,
    rate: u32,
    src: &Path,
) -> Result<(AudioInfo, Vec<f32>)> {
    if !(MIN_FILE_RATE..=MAX_FILE_RATE).contains(&rate) {
        return Err(ProjectError::Media(format!("can't convert to {rate} Hz")));
    }
    if info.sample_rate == rate {
        return Ok((info, input));
    }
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

    Ok((
        AudioInfo {
            sample_rate: rate,
            frames: frames_out as u64,
            bits: 32,
            float: true,
            ..info
        },
        output,
    ))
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
        self.import_stretched(src, track, start, Stretch::NONE)
    }

    /// [`Self::import_audio`], played at another speed or pitch: how a loop
    /// lands on a track following the song.
    pub fn import_stretched(
        &mut self,
        src: impl AsRef<Path>,
        track: NodeId,
        start: i64,
        stretch: Stretch,
    ) -> Result<Imported> {
        // Refused before anything is copied.
        let kind = self.project().kind(track)?;
        if !kind.holds_clips() {
            return Err(bl_model::ModelError::NotATrack(track, kind).into());
        }
        let got = self.bring_in(src.as_ref(), start, stretch)?;
        self.project_mut().add_clip(track, &got.clip)?;
        Ok(got)
    }

    /// Copy a file into the project and make the clip that plays it, not
    /// yet on any track.
    fn bring_in(&mut self, src: &Path, start: i64, stretch: Stretch) -> Result<Imported> {
        let stretch = Stretch::new(stretch.speed, stretch.transpose);
        let info = info_of(src)?;
        let rate = self.project().snapshot().sample_rate;
        let name = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Audio".into());

        let before = self.folder().manifest().assets.len();
        let asset = self.folder_mut().import(src, AssetKind::Audio, &name)?;
        let reused = self.folder().manifest().assets.len() == before;
        self.folder().save()?;

        // Fitted to the song where it lands, it's as if it was recorded there:
        // along a ramp it follows from that tempo on.
        let map = self.project().tempo_map();
        let bpm = map.bpm_at(map.quarter(start as f64));
        let clip = Clip {
            recorded: (stretch.speed != 1.0).then(|| Recorded::steady(bpm, rate)),
            asset: asset.id.clone(),
            start,
            length: stretch.frames(info.frames_at(rate)) as i64,
            offset: 0,
            gain_db: 0.0,
            stretch,
            ..Default::default()
        };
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

    /// Import `src` onto a new audio track called `name`, set up by `setup`:
    /// one undo step, and no track at all if the file can't be read.
    pub fn import_on_new_track(
        &mut self,
        src: impl AsRef<Path>,
        name: &str,
        start: i64,
        stretch: Stretch,
        setup: impl FnOnce(&mut bl_model::Project, NodeId) -> bl_model::Result<()>,
    ) -> Result<(NodeId, Clip)> {
        let clip = self.bring_in(src.as_ref(), start, stretch)?.clip;
        let id = self.project_mut().together(|p| {
            let id = p.add_node(None, bl_model::NodeKind::AudioTrack, name)?;
            setup(p, id)?;
            p.add_clip(id, &clip)?;
            Ok(id)
        })?;
        Ok((id, clip))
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

    /// The loudest sample (linear, any channel) in `frames` frames of an
    /// asset from `offset`, counted at the song's rate: what clip normalize
    /// aims at. Of the recording itself: a stretched copy is as loud but for
    /// the odd peak, and needn't be there yet. Reads only that part, a block
    /// at a time; non-finite samples count as silence; past the file's end
    /// is silence.
    pub fn peak_of(&self, asset_id: &str, offset: u64, frames: u64) -> Result<f32> {
        let path = self.playable(asset_id)?;
        let info = probe(&path)?;
        let start = offset.min(info.frames);
        let end = offset.saturating_add(frames).min(info.frames);
        let mut peak = 0f32;
        let h = crate::rf64::head(&path).map_err(ProjectError::Media)?;
        crate::rf64::for_samples(&path, &h, start, end.saturating_sub(start), |v| {
            if v.is_finite() {
                peak = peak.max(v.abs());
            }
        })
        .map_err(ProjectError::Media)?;
        Ok(peak)
    }

    /// The file behind a name the engine knows: an asset's
    /// ([`Self::playable`]), or a stretched copy's (`copies.rs`), which is an
    /// error until it's made.
    pub fn playable_path(&self, id: &str) -> Result<PathBuf> {
        if id.contains('@') {
            return self.copies().path(id).map_err(ProjectError::Media);
        }
        self.playable(id)
    }

    /// The file the engine should play for an asset as it was recorded: the
    /// original when it is a WAV at the project's rate, otherwise a cached
    /// conversion (built now if missing: call this off the audio thread).
    pub fn playable(&self, asset_id: &str) -> Result<PathBuf> {
        let s = self.source(asset_id).map_err(ProjectError::Media)?;
        let rate = self.project().snapshot().sample_rate;
        at_rate(&s.file, &s.hash, &self.cache_dir(), rate)
    }

    fn source(&self, asset_id: &str) -> std::result::Result<Source, String> {
        let asset = self.folder().get(asset_id);
        let asset = asset.ok_or_else(|| format!("no asset {asset_id}"))?;
        let file = self.folder().resolve(asset).map_err(|e| e.to_string())?;
        Ok(Source {
            file,
            hash: asset.hash.clone(),
        })
    }

    /// The song's stretched copies.
    pub fn copies(&self) -> &Copies {
        &self.copies.0
    }

    /// Make them this way from now on. What was made another way has another
    /// name in the cache, so it is never mistaken for these.
    pub fn stretch_with(&mut self, settings: Settings) {
        self.copies.0.stop();
        self.copies.0 = Copies::new(self.cache_dir(), settings);
    }

    /// The song plays these stretched sounds now, and no others.
    pub fn want_copies(&self, wants: Vec<Want>) {
        let rate = self.project().snapshot().sample_rate;
        let dir = self.cache_dir();
        let assets = &self.folder().manifest().assets;
        let keep = assets.values().map(|a| dir.join(rate_name(&a.hash, rate)));
        self.copies()
            .want(wants, rate, &|id| self.source(id), keep.collect());
    }

    /// Delete every cached conversion and stretched copy. Safe at any time:
    /// what the song needs is made again.
    pub fn clear_cache(&self) -> Result<()> {
        // File by file: one may be being written just now.
        let mut dirs = vec![self.cache_dir()];
        while let Some(dir) = dirs.pop() {
            let files = match std::fs::read_dir(&dir) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                files => files?,
            };
            for f in files.flatten() {
                if f.file_type().is_ok_and(|t| t.is_dir()) {
                    dirs.push(f.path());
                    continue;
                }
                match std::fs::remove_file(f.path()) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

fn rate_name(hash: &str, rate: u32) -> String {
    format!("{}-{rate}.wav", &hash[..16.min(hash.len())])
}

/// `original` as a WAV at `rate`: itself, or a conversion kept in `cache`
/// under its hash, made now if it isn't there.
pub(crate) fn at_rate(original: &Path, hash: &str, cache: &Path, rate: u32) -> Result<PathBuf> {
    if is_wav(original)? {
        match probe(original) {
            Ok(info) if info.sample_rate == rate => return Ok(original.into()),
            Ok(_) => {}
            // Not one of the engine's own WAV kinds: the decoder may know it.
            Err(e) => tracing::debug!("{e}"),
        }
    }
    let cached = cache.join(rate_name(hash, rate));
    if !cached.exists() {
        tracing::info!("converting {} to {rate} Hz", original.display());
        resample_file(original, &cached, rate)?;
    }
    Ok(cached)
}

/// What an audio file of any kind holds. Compressed formats are read to the
/// end to know their length, because their headers only estimate it.
pub fn info_of(src: &Path) -> Result<AudioInfo> {
    if is_wav(src)? {
        if let Ok(i) = probe(src) {
            return Ok(i);
        }
    }
    let bad = |e: String| ProjectError::Media(format!("{}: {e}", src.display()));
    let a = bl_assets::decode::read(src, None, MAX_CONVERT_SAMPLES).map_err(bad)?;
    Ok(AudioInfo {
        sample_rate: a.rate,
        channels: a.channels,
        frames: a.frames() as u64,
        bits: 32,
        float: true,
    })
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
    use crate::copies::copy_id;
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
    fn a_loop_dropped_at_another_speed_plays_a_stretched_copy() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("Loop.wav");
        write_sine(&src, 44_100, 2, 88_200, 440.0); // two seconds
        let (mut b, t) = bundle(d.path());
        let how = Stretch::new(1.25, 3);
        let a = b.import_stretched(&src, t, 100, how).unwrap();
        assert_eq!(
            (a.clip.start, a.clip.length),
            (100, 76_800),
            "1.6 s at 48 kHz"
        );
        assert_eq!(a.clip.stretch, how);
        // The original is untouched, and its level is read from it.
        assert_eq!(
            std::fs::read(b.root().join("Audio Files/Loop.wav")).unwrap(),
            std::fs::read(&src).unwrap()
        );
        assert!((b.peak_of(&a.asset_id, 10_000, 50_000).unwrap() - 0.5).abs() < 0.05);
        // The engine's name for how the clip is heard leads to a stretched
        // copy of exactly the clip's length.
        let (track, map) = (b.project().snapshot(), b.project().tempo_map());
        let clips = track.find(t).unwrap().clips.clone();
        let sound = bl_model::courses(&clips, &map).remove(0).sound;
        let id = copy_id(&a.asset_id, &sound, 3, 48_000);
        assert!(b.playable_path(&id).is_err(), "nobody asked for it yet");
        b.want_copies(vec![Want {
            id: id.clone(),
            asset: a.asset_id.clone(),
            sound,
            transpose: 3,
            uses: Vec::new(),
        }]);
        b.copies().wait(std::time::Duration::from_secs(60)).unwrap();
        let p = b.playable_path(&id).unwrap();
        assert!(p.starts_with(b.cache_dir()));
        let i = probe(&p).unwrap();
        assert_eq!((i.sample_rate, i.channels, i.frames), (48_000, 2, 76_800));
        // The same file as recorded is a different file to the engine.
        let plain = b.import_audio(&src, t, 0).unwrap();
        assert!(plain.reused);
        assert_ne!(b.playable_path(&plain.asset_id).unwrap(), p);
    }

    #[test]
    fn a_loop_that_is_not_a_wav_plays_from_the_cache_at_its_true_length() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("Keys.caf");
        let mut f = b"caff\0\x01\0\0desc".to_vec();
        f.extend(32u64.to_be_bytes());
        f.extend(48_000f64.to_be_bytes());
        f.extend(b"lpcm");
        for v in [0u32, 2, 1, 1, 16] {
            f.extend(v.to_be_bytes());
        }
        f.extend(b"data");
        f.extend((4 + 9_600u64).to_be_bytes());
        f.extend([0; 4]);
        f.extend((0..4_800).flat_map(|i| ((i * 6) as i16).to_be_bytes()));
        std::fs::write(&src, f).unwrap();
        let (mut b, t) = bundle(d.path());
        let a = b.import_audio(&src, t, 0).unwrap();
        assert_eq!(a.clip.length, 4_800);
        assert!(b.root().join("Audio Files/Keys.caf").exists());
        // Even at the song's rate: the engine only reads WAV.
        let p = b.playable_path(&a.asset_id).unwrap();
        assert!(p.starts_with(b.cache_dir()));
        assert_eq!(probe(&p).unwrap().frames, 4_800);
        assert!(b.import_audio(d.path().join("no.caf"), t, 0).is_err());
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
