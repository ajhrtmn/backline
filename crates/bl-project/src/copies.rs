//! The files that clips following the song play (ADR-0012). A recording
//! heard at another speed or pitch is stretched ahead of time, off the audio
//! thread, into a file of its own: the good copy, made by the stretcher this
//! was given and kept in `Project/Cache/Stretched`. Until it's there, quick
//! copies by our light stretcher stand in, made a few seconds at a time
//! ahead of the playhead; those never outlive the session.
//!
//! [`Copies::want`] says which sounds the song plays now, [`Copies::have`]
//! what there is of one. Whoever plays them looks again when
//! [`Copies::version`] has moved on. A sound nobody wants any more is
//! dropped where it is.

mod make;
mod next;
mod room;

use crate::media::AudioInfo;
use bl_dsp::stretcher::{Light, Stretcher};
use bl_dsp::time_map::TimeMap;
use bl_model::{Along, Repeat, Sound};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const STRETCHED_DIR: &str = "Stretched";
pub const QUICK_DIR: &str = "Quick";
/// The most the cache may hold on disk, not counting what the song plays
/// now: about 100 stereo tracks of four minutes.
pub const CACHE_LIMIT: u64 = 10 << 30;

/// Where a sound is heard: song samples `start..end`, from its own sample
/// `offset` on, or going round `repeat` of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Use {
    pub start: i64,
    pub end: i64,
    pub offset: i64,
    pub repeat: Repeat,
}

/// A sound the song plays that isn't simply a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    /// What the engine calls it: [`copy_id`].
    pub id: String,
    pub asset: String,
    pub sound: Sound,
    pub transpose: i8,
    pub uses: Vec<Use>,
}

/// What there is of a sound to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Have {
    /// The good copy.
    Whole,
    /// Quick copies of these of its samples, in order.
    Pieces(Vec<(i64, i64)>),
}

/// Where a recording is, and what it is.
#[derive(Debug, Clone)]
pub struct Source {
    pub file: PathBuf,
    pub hash: String,
}

/// Quick copies hold this much more at both ends, to fade one into the next.
pub fn quick_margin(rate: u32) -> i64 {
    i64::from(rate / 100).max(1)
}

/// Everything that decides how a sound turns out, but for its recording.
fn sound_key(h: &mut blake3::Hasher, sound: &Sound, transpose: i8, rate: u32) {
    let mut n = |v: u64| {
        h.update(&v.to_le_bytes());
    };
    n(u64::from(rate));
    n(transpose as u8 as u64);
    match sound {
        Sound::Recording => n(0),
        Sound::Even { speed, from, to } => {
            n(1);
            n(speed.to_bits());
            n(*from);
            n(*to);
        }
        // Not where in the song it starts: moved along with its tempo, it's
        // the same sound.
        Sound::Along(a) => {
            n(2);
            n(a.from as u64);
            n(a.repeat.from as u64);
            n(a.repeat.length as u64);
            for p in &a.points {
                n(p.0);
                n(p.1);
            }
        }
    }
}

/// One name for "this asset, heard like this": the asset's own id when it's
/// played as recorded. The engine keys its files by it.
pub fn copy_id(asset: &str, sound: &Sound, transpose: i8, rate: u32) -> String {
    if *sound == Sound::Recording || asset.is_empty() {
        return asset.to_string();
    }
    let mut h = blake3::Hasher::new();
    sound_key(&mut h, sound, transpose, rate);
    format!("{asset}@{}", &h.finalize().to_hex()[..24])
}

/// What the engine calls the quick copy starting at sample `from` of `id`.
pub fn piece_id(id: &str, from: i64) -> String {
    format!("{id}~{from}")
}

/// The asset an engine name is about.
pub fn asset_of(id: &str) -> &str {
    id.split_once('@').map_or(id, |(asset, _)| asset)
}

/// Whether an engine name is a quick copy's.
pub fn is_quick(id: &str) -> bool {
    id.contains('~')
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Good {
    Missing,
    Making,
    Ready,
    Failed(String),
}

/// A quick copy: up to which sample it goes, and its file.
struct Piece {
    to: i64,
    file: PathBuf,
}

/// The recording at the song's rate, and how its frames are laid out.
struct Ready {
    file: PathBuf,
    info: AudioInfo,
    map: TimeMap,
}

struct Entry {
    want: Want,
    source: Result<Source, String>,
    /// Where the good copy is, or will be.
    file: PathBuf,
    good: Good,
    /// Quick copies by their first sample.
    pieces: std::collections::BTreeMap<i64, Piece>,
    /// One is being made.
    quick: bool,
    /// Why there are no more of them.
    quick_failed: bool,
    /// Someone waits for the good copy.
    urgent: bool,
    ready: Option<Arc<Ready>>,
    /// Cleared when nobody wants it any more.
    go: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    rate: u32,
    entries: HashMap<String, Entry>,
    /// Files the engine may still be reading, and older ones it no longer
    /// is: a quick copy goes once the engine has moved on.
    litter: Vec<PathBuf>,
    old_litter: Vec<PathBuf>,
    /// Never cleared from the cache.
    keep: HashSet<PathBuf>,
    /// The good copies other Alternates play, by the Alternate: never
    /// cleared either.
    away: HashMap<String, HashSet<PathBuf>>,
    /// Good copies asked for since there were last none to make.
    asked: usize,
    problems: Vec<String>,
    workers: Vec<JoinHandle<()>>,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    /// The song sample being played, or where playing would start.
    playhead: AtomicI64,
    /// Where it was when the workers last looked.
    seen: AtomicI64,
    version: AtomicU64,
    cache: PathBuf,
    settings: Settings,
}

/// How copies are made.
#[derive(Clone)]
pub struct Settings {
    pub stretcher: Arc<dyn Stretcher>,
    /// Threads making good or quick copies, and more for quick ones only.
    pub workers: (usize, usize),
    /// The most unused copies may take up on disk, in bytes.
    pub limit: u64,
    /// Bytes each file may have before the disk counts as full (tests).
    pub room: Option<u64>,
}

impl Default for Settings {
    /// Our light stretcher, on half the computer, with a quarter more for
    /// what's about to be heard.
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Settings {
            stretcher: Arc::new(Light),
            workers: ((cores / 2).max(1), (cores / 4).max(1)),
            limit: CACHE_LIMIT,
            room: None,
        }
    }
}

/// The copies of one open song. Clones are handles to the same ones; the
/// work ends with [`Copies::stop`].
#[derive(Clone)]
pub struct Copies(Arc<Shared>);

impl std::fmt::Debug for Copies {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (left, asked) = self.left();
        write!(f, "Copies({left} of {asked} left)")
    }
}

impl Copies {
    /// For the cache folder `cache`, which needn't be there yet.
    pub fn new(cache: PathBuf, settings: Settings) -> Copies {
        // A crash may have left some behind.
        let _ = std::fs::remove_dir_all(cache.join(QUICK_DIR));
        let made = std::fs::read_dir(cache.join(STRETCHED_DIR));
        for f in made.into_iter().flatten().flatten().map(|f| f.path()) {
            if f.extension().is_some_and(|e| e == "part") {
                let _ = std::fs::remove_file(f);
            }
        }
        Copies(Arc::new(Shared {
            state: Default::default(),
            wake: Condvar::new(),
            playhead: AtomicI64::new(0),
            seen: AtomicI64::new(0),
            version: AtomicU64::new(next_version()),
            cache,
            settings,
        }))
    }

    /// The song plays these from now on, at this sample rate, and nothing
    /// else. `source` finds an asset's file; `keep` are files of the cache
    /// it plays besides.
    pub fn want(
        &self,
        wants: Vec<Want>,
        rate: u32,
        source: &dyn Fn(&str) -> Result<Source, String>,
        keep: HashSet<PathBuf>,
    ) {
        let s = &self.0;
        let mut st = s.lock();
        if st.stop {
            return;
        }
        let mut old = std::mem::take(&mut st.entries);
        st.rate = rate;
        st.keep = keep;
        for w in wants {
            if let Some(e) = st.entries.get_mut(&w.id) {
                e.want.uses.extend(w.uses);
                continue;
            }
            if let Some(mut e) = old.remove(&w.id) {
                e.want = w;
                st.entries.insert(e.want.id.clone(), e);
                continue;
            }
            let source = source(&w.asset);
            let file = s.good_file(source.as_ref().map_or("", |s| &s.hash), &w, rate);
            let there = crate::media::probe(&file).is_ok();
            if there {
                // The oldest are cleared first: this one is in use.
                let now = std::time::SystemTime::now();
                let _ = std::fs::File::options()
                    .write(true)
                    .open(&file)
                    .and_then(|f| f.set_modified(now));
            }
            let good = match (&source, there) {
                (Err(e), _) => Good::Failed(e.clone()),
                (_, true) => Good::Ready,
                _ => Good::Missing,
            };
            let e = Entry {
                want: w,
                source,
                file,
                good,
                pieces: Default::default(),
                quick: false,
                quick_failed: false,
                urgent: false,
                ready: None,
                go: Arc::new(AtomicBool::new(true)),
            };
            st.entries.insert(e.want.id.clone(), e);
        }
        for (_, e) in old {
            e.go.store(false, Ordering::Relaxed);
            st.litter.extend(e.pieces.into_values().map(|p| p.file));
        }
        let left = st.left();
        st.asked = st.asked.max(left);
        if left > 0 {
            self.start(&mut st);
            s.wake.notify_all();
        }
    }

    /// The Alternate the song plays now is left: its copies stay, for when
    /// it's opened again.
    pub fn leave(&self, alternate: &str) {
        let mut st = self.0.lock();
        let files = st.entries.values().map(|e| e.file.clone()).collect();
        st.away.insert(alternate.to_owned(), files);
    }

    /// It's open again, or gone.
    pub fn come_to(&self, alternate: &str) {
        self.0.lock().away.remove(alternate);
    }

    /// Another rate or song state is in the engine: quick copies it stopped
    /// reading a turn ago can go.
    pub fn tidy(&self) {
        let mut st = self.0.lock();
        let old = std::mem::take(&mut st.old_litter);
        // One still open can't be removed on Windows: next time.
        let stuck = old.into_iter().filter(|f| {
            let gone = std::fs::remove_file(f);
            gone.is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        });
        let mut now: Vec<PathBuf> = stuck.collect();
        now.append(&mut st.litter);
        st.old_litter = now;
    }

    fn start(&self, st: &mut State) {
        if !st.workers.is_empty() {
            return;
        }
        let (any, quick) = self.0.settings.workers;
        for i in 0..any.max(1) + quick {
            let s = self.0.clone();
            let quick_only = i >= any.max(1);
            let made = std::thread::Builder::new()
                .name("stretching".into())
                .spawn(move || s.work(quick_only));
            match made {
                Ok(t) => st.workers.push(t),
                Err(e) => tracing::warn!("no thread to stretch on: {e}"),
            }
        }
    }

    /// Stop all work and forget the quick copies. Nothing is written after
    /// this returns.
    pub fn stop(&self) {
        let workers = {
            let mut st = self.0.lock();
            st.stop = true;
            for e in st.entries.values() {
                e.go.store(false, Ordering::Relaxed);
            }
            std::mem::take(&mut st.workers)
        };
        self.0.wake.notify_all();
        for t in workers {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(self.0.cache.join(QUICK_DIR));
    }

    /// Bytes each file may have before the disk counts as full (tests).
    pub(crate) fn room(&self) -> Option<u64> {
        self.0.settings.room
    }

    /// Moves on whenever there's more, or less, to play than before.
    pub fn version(&self) -> u64 {
        self.0.version.load(Ordering::Acquire)
    }

    /// What there is of `id` now; `Whole` for a recording itself.
    pub fn have(&self, id: &str) -> Have {
        let st = self.0.lock();
        match st.entries.get(id) {
            Some(e) if e.good != Good::Ready => {
                Have::Pieces(e.pieces.iter().map(|(&from, p)| (from, p.to)).collect())
            }
            _ => Have::Whole,
        }
    }

    /// The file of an engine name, if it's there.
    pub fn path(&self, id: &str) -> Result<PathBuf, String> {
        let mut st = self.0.lock();
        let (whole, piece) = match id.split_once('~') {
            Some((w, from)) => (w, from.parse::<i64>().ok()),
            None => (id, None),
        };
        let e = st
            .entries
            .get_mut(whole)
            .ok_or_else(|| format!("the song doesn't play {id}"))?;
        if let Some(from) = piece {
            let p = e.pieces.get(&from).filter(|p| p.file.is_file());
            return p
                .map(|p| p.file.clone())
                .ok_or_else(|| format!("{id} is gone"));
        }
        match &e.good {
            Good::Ready if e.file.is_file() => Ok(e.file.clone()),
            Good::Ready => {
                // Someone cleared the cache: make it again.
                e.good = Good::Missing;
                self.0.moved_on();
                self.start(&mut st);
                self.0.wake.notify_all();
                Err(format!("{id} was cleared from the cache; making it again"))
            }
            Good::Failed(why) => Err(why.clone()),
            _ => Err(format!("{id} is still being stretched")),
        }
    }

    /// The good copy of a sound the song needn't be playing, made here and
    /// now if it isn't there: for writing files, never for playing.
    pub(crate) fn made(&self, want: &Want, rate: u32, source: &Source) -> Result<PathBuf, String> {
        let file = self.0.good_file(&source.hash, want, rate);
        if crate::media::probe(&file).is_err() {
            self.0.make(source, want, rate, &file)?;
        }
        Ok(file)
    }

    /// Good copies still to make, and how many there were to make when this
    /// last started counting.
    pub fn left(&self) -> (usize, usize) {
        let mut st = self.0.lock();
        let left = st.left();
        if left == 0 {
            st.asked = 0;
        }
        (left, st.asked)
    }

    /// What went wrong since the last time this was asked, in words.
    pub fn problems(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().problems)
    }

    /// The song sample being played, or where playing would start. Cheap
    /// enough for every frame.
    pub fn playhead(&self, at: i64) {
        self.0.playhead.store(at, Ordering::Relaxed);
        let rate = 48_000; // near enough: it's only how often to look
        if (at - self.0.seen.load(Ordering::Relaxed)).abs() > rate / 4 {
            self.0.seen.store(at, Ordering::Relaxed);
            // Under the lock, or a worker about to sleep would miss it.
            let _st = self.0.lock();
            self.0.wake.notify_all();
        }
    }

    pub fn playhead_at(&self) -> i64 {
        self.0.playhead.load(Ordering::Relaxed)
    }

    /// Whether one of these sounds is heard at the playhead, or within the
    /// next quarter second, and has no copy at all yet, though one is on
    /// its way.
    pub fn waits<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> bool {
        let st = self.0.lock();
        let at = self.playhead_at();
        ids.into_iter()
            .filter_map(|id| st.entries.get(id))
            .any(|e| {
                e.good != Good::Ready && !e.quick_failed && e.lacks(at, i64::from(st.rate) / 4)
            })
    }

    /// Of these sounds, how many good copies are missing: they're made
    /// first from now on, and one that failed is tried again. An error says
    /// why one can't be made at all.
    pub fn hurry(&self, ids: &[&str]) -> Result<usize, String> {
        let mut st = self.0.lock();
        let mut missing = 0;
        let mut why = None;
        for id in ids {
            let Some(e) = st.entries.get_mut(*id) else {
                continue;
            };
            if e.good == Good::Ready && !e.file.is_file() {
                e.good = Good::Missing;
            }
            match &e.good {
                Good::Ready => continue,
                Good::Failed(w) if e.urgent => why = Some(w.clone()),
                Good::Failed(_) if e.source.is_ok() => e.good = Good::Missing,
                Good::Failed(w) => why = Some(w.clone()),
                _ => {}
            }
            e.urgent = why.is_none();
            missing += 1;
        }
        if let Some(why) = why {
            return Err(why);
        }
        if missing > 0 {
            self.start(&mut st);
            self.0.wake.notify_all();
        }
        Ok(missing)
    }

    /// Wait until every good copy is made, or it's clear one won't be. For
    /// tests and the command line; the app looks at [`Self::version`].
    pub fn wait(&self, most: Duration) -> Result<(), String> {
        let until = Instant::now() + most;
        loop {
            {
                let st = self.0.lock();
                if let Some(Good::Failed(why)) = st
                    .entries
                    .values()
                    .map(|e| &e.good)
                    .find(|g| matches!(g, Good::Failed(_)))
                {
                    return Err(why.clone());
                }
                if st.left() == 0 {
                    return Ok(());
                }
            }
            if Instant::now() > until {
                return Err("stretching took too long".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl State {
    fn left(&self) -> usize {
        let making = |e: &&Entry| matches!(e.good, Good::Missing | Good::Making);
        self.entries.values().filter(making).count()
    }
}

/// Never the same for two songs, so opening another counts as a change.
fn next_version() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Shared {
    fn moved_on(&self) {
        self.version.store(next_version(), Ordering::Release);
    }

    /// A worker that panicked was caught before it could leave this half
    /// done, so a poisoned lock is as good as any.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Named by everything that decides what's in it (ADR-0012, point 5).
    fn good_file(&self, hash: &str, w: &Want, rate: u32) -> PathBuf {
        let mut h = blake3::Hasher::new();
        h.update(self.settings.stretcher.name().as_bytes());
        h.update(&[0]);
        h.update(hash.as_bytes());
        sound_key(&mut h, &w.sound, w.transpose, rate);
        let name = format!("{}.wav", &h.finalize().to_hex()[..32]);
        self.cache.join(STRETCHED_DIR).join(name)
    }

    fn quick_file(&self, id: &str, from: i64) -> PathBuf {
        let h = blake3::hash(id.as_bytes()).to_hex();
        let name = format!("{}-{from}.wav", &h[..32]);
        self.cache.join(QUICK_DIR).join(name)
    }
}

/// Which frame of the recording is frame `at` of a sound's source, and how
/// many follow it there without a jump.
fn run_from(sound: &Sound, at: u64) -> (i64, u64) {
    match sound {
        Sound::Recording => (at as i64, u64::MAX),
        Sound::Even { from, .. } => ((from + at) as i64, u64::MAX),
        Sound::Along(a) => (a.frame(at), run_in(a, at)),
    }
}

fn run_in(a: &Along, at: u64) -> u64 {
    if a.repeat.length <= 0 {
        return u64::MAX;
    }
    let into = a.from.saturating_add_unsigned(at);
    (a.repeat.length - into.rem_euclid(a.repeat.length)) as u64
}

#[cfg(test)]
mod tests;
