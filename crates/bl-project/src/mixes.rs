//! Renders to compare by ear (ADR-0015, point 7), as files in the cache. One
//! can be played while it's still being written: whoever plays it asks how
//! far it is. A whole one is kept under a fingerprint of the song's sound
//! ([`fingerprint`]), so comparing the same two again takes no time; one of
//! only the part around the playhead goes when nobody has it any more.
//!
//! Nothing here can lose anything of a song's: a file that's damaged, or cut
//! short by a crash, is cleared away and rendered again.

use crate::rf64::head;
use crate::wav::{Floats, HEAD};
use bl_assets::write_atomic;
use bl_dsp::deck::PIECE;
use bl_meters::Loudness;
use bl_model::ProjectSnapshot;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

const DIR: &str = "Compare";
/// What's kept beside what's being compared: about ten mixes of four minutes.
pub const MOST_KEPT: u64 = 1 << 30;
/// Left and right, 32 bits each.
const FRAME: u64 = 8;
/// Frames written before whoever plays it hears of them.
const TOLD: u64 = 8_192;
/// How much of a render its loudness is first known from, in seconds.
pub const FIRST_S: i64 = 10;
/// Quieter than this is silence.
const SILENCE: f32 = 1e-7;

/// A name for how the song sounds, played at `rate` by the program `by`:
/// the same for as long as nothing you'd hear has changed.
pub fn fingerprint(s: &ProjectSnapshot, rate: u32, by: &str) -> String {
    struct Into(blake3::Hasher);
    impl fmt::Write for Into {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0.update(s.as_bytes());
            Ok(())
        }
    }
    let mut h = Into(blake3::Hasher::new());
    let _ = fmt::Write::write_fmt(&mut h, format_args!("{by}|{rate}|"));
    let _ = bl_model::write_sound(s, &mut h);
    h.0.finalize().to_hex()[..32].to_owned()
}

/// What makes two sounds as loud as each other: linear, for each. The louder
/// one comes down, so nothing gets clipped that wasn't. Silence isn't
/// matched, and neither is the last of a very big difference.
pub fn matched(a: f64, b: f64) -> [f32; 2] {
    const MOST_DB: f64 = 24.0;
    let sounds = |x: f64| x.is_finite() && x > -70.0;
    if !sounds(a) || !sounds(b) {
        return [1.0; 2];
    }
    let gain = |db: f64| 10f64.powf(-db.clamp(0.0, MOST_DB) / 20.0) as f32;
    [gain(a - b), gain(b - a)]
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A render: a file, and what's known of it so far.
pub struct Mix {
    file: Mutex<(PathBuf, Option<File>)>,
    /// Kept in the cache, or gone with this.
    kept: std::sync::atomic::AtomicBool,
    from: i64,
    until: AtomicI64,
    /// Where the song is over; `i64::MAX` until that's known.
    end: AtomicI64,
    /// LUFS of its first seconds and of all of it, as bits; NaN until then.
    first: AtomicU64,
    all: AtomicU64,
}

impl Drop for Mix {
    fn drop(&mut self) {
        if !*self.kept.get_mut() {
            let (path, open) = &mut *lock(&self.file);
            *open = None;
            let _ = std::fs::remove_file(path); // or when the song is next compared
        }
    }
}

impl Mix {
    fn new(path: PathBuf, from: i64) -> Mix {
        let unknown = || AtomicU64::new(f64::NAN.to_bits());
        Mix {
            file: Mutex::new((path, None)),
            kept: false.into(),
            from,
            until: from.into(),
            end: i64::MAX.into(),
            first: unknown(),
            all: unknown(),
        }
    }

    /// The frames there are, and where the song is over if that's known.
    pub fn rendered(&self) -> (i64, i64, Option<i64>) {
        let end = self.end.load(Ordering::Acquire);
        let until = self.until.load(Ordering::Acquire);
        (self.from, until, (end != i64::MAX).then_some(end))
    }

    /// Whether what's heard at this frame is known.
    pub fn has(&self, frame: i64) -> bool {
        let (from, until, end) = self.rendered();
        frame >= from && (frame < until || end.is_some())
    }

    pub fn is_whole(&self) -> bool {
        self.rendered().2.is_some()
    }

    fn known(x: &AtomicU64) -> Option<f64> {
        Some(f64::from_bits(x.load(Ordering::Acquire))).filter(|x| !x.is_nan())
    }

    /// Its loudness in LUFS: of all of it once it's whole, and until then of
    /// its first [`FIRST_S`] seconds.
    pub fn loudness(&self) -> Option<f64> {
        Self::known(&self.all).or_else(|| Self::known(&self.first))
    }

    /// The loudness of two, measured over the same part of both.
    pub fn loudness_of(pair: [&Mix; 2]) -> Option<[f64; 2]> {
        let both = |of: fn(&Mix) -> &AtomicU64| {
            Some([Self::known(of(pair[0]))?, Self::known(of(pair[1]))?])
        };
        both(|m| &m.all).or_else(|| both(|m| &m.first))
    }

    /// One piece of it, left and right in turn: what there is, silence for
    /// the rest. `into` is the caller's, to use again.
    pub fn read(&self, piece: i64, into: &mut Vec<f32>) -> io::Result<()> {
        into.clear();
        into.resize(PIECE * 2, 0.0);
        let (from, until, _) = self.rendered();
        let start = piece.saturating_mul(PIECE as i64);
        let (a, b) = (
            start.max(from),
            start.saturating_add(PIECE as i64).min(until),
        );
        if a >= b {
            return Ok(());
        }
        let mut file = lock(&self.file);
        let (path, open) = &mut *file;
        if open.is_none() {
            *open = Some(File::open(&*path)?);
        }
        let Some(f) = open else { return Ok(()) };
        f.seek(SeekFrom::Start(HEAD + (a - from) as u64 * FRAME))?;
        let mut bytes = vec![0; (b - a) as usize * FRAME as usize];
        f.read_exact(&mut bytes)?;
        let to = &mut into[(a - start) as usize * 2..];
        for (x, b) in to.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *x = f32::from_le_bytes(*b);
        }
        Ok(())
    }
}

/// One that's being written, from the render's thread.
pub struct Writing {
    mix: Arc<Mix>,
    out: Option<Floats>,
    loud: Loudness,
    rate: u32,
    /// Frames to leave out first: what it plays only to be in full swing.
    skip: u64,
    frames: u64,
    told: u64,
    quiet: u64,
    /// Where it's kept once it's whole.
    keep: Option<(PathBuf, String)>,
    spare: [Vec<f32>; 2],
}

impl Writing {
    pub fn mix(&self) -> &Arc<Mix> {
        &self.mix
    }

    /// The next frames. An error ends the render, and says why in words.
    pub fn add(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        let n = left.len().min(right.len());
        let skip = self.skip.min(n as u64) as usize;
        self.skip -= skip as u64;
        let sides = [&left[skip..n], &right[skip..n]];
        // Not a number is no sound: a plugin's mistake.
        for (to, x) in self.spare.iter_mut().zip(sides) {
            to.clear();
            to.extend(x.iter().map(|v| if v.is_finite() { *v } else { 0.0 }));
        }
        let (l, r) = (&self.spare[0][..], &self.spare[1][..]);
        let loud = |i: &usize| l[*i].abs() > SILENCE || r[*i].abs() > SILENCE;
        self.quiet = match (0..l.len()).rev().find(loud) {
            Some(last) => (l.len() - last - 1) as u64,
            None => self.quiet + l.len() as u64,
        };
        let Some(out) = &mut self.out else {
            return Err("it's over already".into());
        };
        out.write(&[l, r]).map_err(|e| why(&e))?;
        // To the frame, so that two renders are measured over the same part.
        let first = (FIRST_S as u64 * u64::from(self.rate)).saturating_sub(self.frames);
        let k = first.min(l.len() as u64) as usize;
        self.loud.process(&[&l[..k], &r[..k]]);
        if k > 0 && k as u64 == first {
            let x = self.loud.integrated().to_bits();
            self.mix.first.store(x, Ordering::Release);
        }
        self.loud.process(&[&l[k..], &r[k..]]);
        self.frames += l.len() as u64;
        if self.frames - self.told >= TOLD {
            self.tell()?;
        }
        Ok(())
    }

    /// What's written can be played.
    fn tell(&mut self) -> Result<(), String> {
        if let Some(out) = &mut self.out {
            out.flush().map_err(|e| why(&e))?;
        }
        self.told = self.frames;
        let until = self.mix.from + self.frames as i64;
        self.mix.until.store(until, Ordering::Release);
        Ok(())
    }

    /// Frames of silence since the last sound.
    pub fn quiet_for(&self) -> u64 {
        self.quiet
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// That was all. `over`: the song ends here, and it isn't only a part.
    /// `good`: nothing was missing in it, so it's worth keeping.
    pub fn finish(&mut self, over: bool, good: bool) -> Result<(), String> {
        self.tell()?;
        let Some(out) = self.out.take() else {
            return Ok(());
        };
        out.finish().map_err(|e| why(&e))?;
        let all = self.loud.integrated();
        self.mix.all.store(all.to_bits(), Ordering::Release);
        if !over {
            return Ok(());
        }
        if let Some((dir, key)) = self.keep.take().filter(|_| good) {
            // Not being able to keep it is no reason not to hear it.
            if let Err(e) = self.put(&dir, &key, all) {
                tracing::info!("a render to compare with isn't kept: {e}");
            }
        }
        // Said last: whoever sees that it's whole may ask for it by its
        // fingerprint at once, and a disk can take a while over the above.
        let until = self.mix.from + self.frames as i64;
        self.mix.end.store(until, Ordering::Release);
        Ok(())
    }

    fn put(&self, dir: &Path, key: &str, all: f64) -> io::Result<()> {
        let (wav, note) = names(dir, key);
        let mut file = lock(&self.mix.file);
        // Windows doesn't rename what's open.
        file.1 = None;
        std::fs::rename(&file.0, &wav)?;
        file.0 = wav;
        let first = Mix::known(&self.mix.first);
        let known = Kept {
            frames: self.frames,
            rate: self.rate,
            first,
            all,
        };
        // Last: with this it's whole.
        write_atomic(&note, &serde_json::to_vec(&known)?).map_err(io::Error::other)?;
        self.mix.kept.store(true, Ordering::Release);
        Ok(())
    }
}

/// What went wrong, in words.
fn why(e: &io::Error) -> String {
    use io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem, StorageFull};
    match e.kind() {
        StorageFull => "the disk is full".into(),
        PermissionDenied | ReadOnlyFilesystem => "the song's folder can't be written to".into(),
        _ => format!("it couldn't be written: {e}"),
    }
}

/// Beside a whole render: what was measured of it, and that it is whole.
#[derive(Serialize, Deserialize)]
struct Kept {
    frames: u64,
    rate: u32,
    first: Option<f64>,
    all: f64,
}

fn names(dir: &Path, key: &str) -> (PathBuf, PathBuf) {
    (
        dir.join(format!("{key}.wav")),
        dir.join(format!("{key}.json")),
    )
}

/// A song's renders.
#[derive(Clone)]
pub struct Mixes {
    dir: PathBuf,
    room: Option<u64>,
}

impl Mixes {
    /// Those in this cache folder. `room`: bytes a file may have before the
    /// disk counts as full (tests).
    pub fn new(cache: &Path, room: Option<u64>) -> Mixes {
        Mixes {
            dir: cache.join(DIR),
            room,
        }
    }

    /// Begin one from this frame on, after `skip` frames that aren't kept.
    /// With a fingerprint it's kept when it's whole.
    pub fn begin(
        &self,
        rate: u32,
        from: i64,
        skip: u64,
        keep: Option<&str>,
    ) -> Result<Writing, String> {
        static N: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(&self.dir).map_err(|e| why(&e))?;
        let n = N.fetch_add(1, Ordering::Relaxed);
        let path = self
            .dir
            .join(format!("part-{}-{n}.wav", std::process::id()));
        let out = Floats::create(&path, 2, rate, self.room).map_err(|e| why(&e))?;
        Ok(Writing {
            mix: Arc::new(Mix::new(path, from)),
            out: Some(out),
            loud: Loudness::new(f64::from(rate), 2),
            rate,
            skip,
            frames: 0,
            told: 0,
            quiet: 0,
            keep: keep.map(|k| (self.dir.clone(), k.to_owned())),
            spare: Default::default(),
        })
    }

    /// The whole render kept under this fingerprint. One that isn't what its
    /// note says is cleared away.
    pub fn kept(&self, key: &str, rate: u32) -> Option<Arc<Mix>> {
        let (wav, note) = names(&self.dir, key);
        let text = std::fs::read(&note).ok()?;
        let read = || -> Option<Mix> {
            let k: Kept = serde_json::from_slice(&text).ok()?;
            let info = head(&wav).ok()?.info;
            let loud = |x: f64| (-200.0..=100.0).contains(&x);
            let right = info.frames == k.frames
                && (info.channels, info.sample_rate, info.float) == (2, rate, true)
                && k.rate == rate
                && loud(k.all)
                && k.first.is_none_or(loud);
            let end = i64::try_from(k.frames).ok().filter(|_| right)?;
            let mut m = Mix::new(wav.clone(), 0);
            m.kept = true.into();
            m.until = end.into();
            m.end = end.into();
            m.first = k.first.unwrap_or(f64::NAN).to_bits().into();
            m.all = k.all.to_bits().into();
            Some(m)
        };
        let found = read();
        if found.is_none() {
            tracing::info!("a render to compare with was damaged and is made again");
            let _ = std::fs::remove_file(&note);
            let _ = std::fs::remove_file(&wav);
        } else if let Ok(f) = File::options().append(true).open(&note) {
            let _ = f.set_modified(SystemTime::now()); // used last
        }
        found.map(Arc::new)
    }

    /// Clear what a crash left, and the longest unused until the rest is at
    /// most `limit` bytes. Those in `keep` stay. Gives how many went.
    pub fn tidy(&self, limit: u64, keep: &[&str]) -> usize {
        let ours = format!("part-{}-", std::process::id());
        let mut old: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut gone = 0;
        let files = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        for f in files {
            let path = f.path();
            let name = f.file_name().to_string_lossy().into_owned();
            let Some((stem, kind)) = name.rsplit_once('.') else {
                continue;
            };
            // Only what we'd have made: anything else isn't ours to clear.
            let whole = stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_hexdigit());
            let part = stem.starts_with("part-") && !stem.starts_with(&ours);
            if kind != "wav" || !(whole || part) || keep.contains(&stem) {
                continue;
            }
            let note = std::fs::metadata(path.with_extension("json"));
            let used = note.ok().filter(|_| whole).and_then(|m| m.modified().ok());
            match (used, f.metadata()) {
                (Some(at), Ok(m)) => old.push((at, m.len(), path)),
                _ => gone += usize::from(std::fs::remove_file(&path).is_ok()),
            }
        }
        old.sort();
        let mut size: u64 = old.iter().map(|o| o.1).sum();
        for (_, bytes, path) in old {
            if size <= limit {
                break;
            }
            let _ = std::fs::remove_file(path.with_extension("json"));
            if std::fs::remove_file(&path).is_ok() {
                size -= bytes;
                gone += 1;
            }
        }
        gone
    }
}

impl crate::ProjectBundle {
    /// The renders this song keeps to compare by ear.
    pub fn mixes(&self) -> Mixes {
        Mixes::new(&self.cache_dir(), self.copies().room())
    }
}

#[cfg(test)]
mod tests;
