//! From the audio thread to the disk.
//!
//! [`Tape::rt_block`] takes each block of input on the audio thread: it
//! copies it into a ring made beforehand, and notes where the song was when
//! that changes otherwise than by going on. It never waits, allocates or
//! fails. A thread of the tape's own empties the ring into one file for each
//! track, with the channels that track hears, keeps the journal, and at the
//! end stamps and hashes the files, so
//! the window's thread only has to put clips on tracks.
//!
//! If the disk can't keep up for longer than the ring holds, the missing
//! part is silence of the same length: what comes after still lines up.

use crate::journal::{self, Entry, Head, Journal, Line, Story};
use crate::listener::Listener;
use crate::passes::{Did, Mark, Punch, Window};
use crate::wav::{put_24, GrowingWav, Store};
use crate::{Recording, Taken};
use bl_assets::flaws::{Fault, Flaw};
use std::cell::UnsafeCell;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long the disk may take without anything being lost.
const SECONDS: usize = 10;
const MARKS: usize = 4_096;
const MOST_CHANNELS: u16 = 64;
/// How often the thread looks, and how often headers are brought up to date.
const LOOK: Duration = Duration::from_millis(10);
const REFRESH: Duration = Duration::from_secs(1);
/// After Stop, the input still under way may take this long to come. With
/// the device gone, it never does.
const LAST_WAIT: Duration = Duration::from_millis(1_500);

/// Which of the input's channels a track hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hears {
    /// From 0.
    pub first: u16,
    pub channels: u16,
}

impl Default for Hears {
    fn default() -> Self {
        Hears {
            first: 0,
            channels: 1,
        }
    }
}

/// A track to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct For {
    pub node: String,
    /// "Lead Vox take 03".
    pub name: String,
    pub hears: Hears,
}

pub struct Plan {
    pub folder: PathBuf,
    pub rate: u32,
    /// Of the whole input.
    pub channels: u16,
    pub tracks: Vec<For>,
    /// Samples from what the engine plays to hearing it back.
    pub latency: i64,
    /// The part of that after the sound: from the input into the engine.
    pub input_latency: i64,
    pub date: String,
    pub time: String,
    /// The caller's own, kept in the journal and given back at the end.
    pub note: String,
}

/// Where the engine was when it had played the block before this one.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Heard {
    /// Its own count of samples, playing or not.
    pub clock: i64,
    /// The song's position, in samples.
    pub pos: i64,
    /// Beats played: goes up only while the song plays.
    pub beats: f64,
    /// The cycle, if it's on: where it goes back to, and from where.
    pub cycle: Option<(i64, i64)>,
}

/// How a recording is doing, for [`crate::watch`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    pub rate: u32,
    /// Frames that have reached the recorder's thread.
    pub heard: i64,
    pub bytes_per_second: u64,
    pub tracks: Vec<LiveTrack>,
    /// Frames the disk was too slow for.
    pub lost: u64,
    /// How often the computer or the device was late.
    pub dropouts: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveTrack {
    pub name: String,
    /// Its loudest sample since the recorder began to listen.
    pub loudest: f32,
    /// In how many places it was too loud.
    pub clipped: u32,
}

/// What so many channels take on the disk, in 24 bits.
pub(crate) fn bytes_a_second(rate: u32, channels: u64) -> u64 {
    u64::from(rate).saturating_mul(channels).saturating_mul(3)
}

/// The audio thread's own.
struct Ear {
    sound: rtrb::Producer<f32>,
    marks: rtrb::Producer<Noted>,
    /// Frames heard, silent ones for lost ones included.
    frames: i64,
    /// The last block: its first frame, and its length.
    open: Option<(i64, i64)>,
    was: Heard,
    moving: bool,
    /// Frames lost and not yet noted.
    lost: u64,
    /// A mark didn't fit: say where the song is as soon as one does.
    unsaid: bool,
}

#[derive(Debug, Clone, Copy)]
enum Noted {
    Mark(Mark),
    Lost { frame: i64, frames: u64 },
}

struct Shared {
    /// Audio thread only, one caller at a time (`busy`).
    ear: UnsafeCell<Ear>,
    busy: AtomicBool,
    channels: usize,
    /// Frames handed over, and how many of them the marks cover.
    heard: AtomicI64,
    settled: AtomicI64,
    /// Where the recording ends, once that's known.
    end: AtomicI64,
    stop: AtomicBool,
    lost: AtomicU64,
    story: Mutex<Story>,
    /// The recorder's thread brings it up to date.
    live: Mutex<Live>,
    /// Dropouts it hasn't noted yet: the frame when each was noticed.
    dropped: Mutex<Vec<i64>>,
    problem: Mutex<Option<String>>,
}

// SAFETY: the `UnsafeCell` is touched only in `rt_block`, by one caller at a
// time (`busy`); the rest is atomic, or behind locks the audio thread never
// takes.
unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A recording that's running, or on its way to being done.
pub struct Tape {
    shared: Arc<Shared>,
    input_latency: i64,
    thread: Option<JoinHandle<Recording>>,
}

type Opener<'a> = &'a dyn Fn(&Path) -> io::Result<Box<dyn Store>>;

impl Store for Box<dyn Store> {
    fn cut(&mut self, len: u64) -> io::Result<()> {
        (**self).cut(len)
    }
    fn settle(&mut self) -> io::Result<()> {
        (**self).settle()
    }
}

impl Tape {
    /// Make the files and start listening. An error is in words.
    pub fn start(plan: Plan) -> Result<Tape, String> {
        Tape::start_on(plan, &|p| {
            let f = File::options().write(true).create_new(true).open(p)?;
            Ok(Box::new(f) as Box<dyn Store>)
        })
    }

    /// As [`Tape::start`], on whatever `open` gives (tests: a full disk).
    pub fn start_on(plan: Plan, open: Opener) -> Result<Tape, String> {
        let channels = plan.channels;
        if !(1..=MOST_CHANNELS).contains(&channels) {
            return Err(format!(
                "At most {MOST_CHANNELS} inputs can be recorded at once."
            ));
        }
        let there = |h: Hears| h.channels > 0 && h.first.saturating_add(h.channels) <= channels;
        if let Some(t) = plan.tracks.iter().find(|t| !there(t.hears)) {
            return Err(format!("\"{}\" has an input that isn't there.", t.name));
        }
        let rate = plan.rate.clamp(1, 1_000_000);
        let why = |e: io::Error| match full(&e) {
            true => "The disk is full, so there's no room to record.".to_string(),
            false => format!("Couldn't make a file to record into: {e}."),
        };
        std::fs::create_dir_all(&plan.folder).map_err(why)?;
        let stem = free_stem(&plan.folder);
        let named = |(i, t): (usize, &For)| Entry {
            node: t.node.clone(),
            name: t.name.clone(),
            file: format!("{stem} {:02}.wav", i + 1),
            channels: t.hears.channels,
        };
        let head = Head {
            version: journal::VERSION,
            rate,
            channels,
            latency: plan.latency,
            date: plan.date,
            time: plan.time,
            note: plan.note,
            files: plan.tracks.iter().enumerate().map(named).collect(),
        };
        let journal = Journal::start(&plan.folder, &stem, &head).map_err(why)?;
        // Tracks that hear the same share one copy of it.
        let mut parts: Vec<Part> = Vec::new();
        for t in &plan.tracks {
            if !parts.iter().any(|p| p.hears == t.hears) {
                parts.push(Part {
                    hears: t.hears,
                    bytes: Vec::new(),
                    listener: Listener::new(t.hears.channels, rate),
                });
            }
        }
        let made: io::Result<Vec<_>> = (head.files.iter().zip(&plan.tracks))
            .map(|(f, t)| {
                let info = journal::info(&f.name, &head, &Story::default());
                let store = open(&plan.folder.join(&f.file))?;
                let wav = GrowingWav::start(store, rate, t.hears.channels, &info)?;
                let part = parts.iter().position(|p| p.hears == t.hears).unwrap_or(0);
                Ok(Track {
                    wav,
                    part,
                    failed: false,
                })
            })
            .collect();
        let files = made.map_err(|e| {
            for f in &head.files {
                let _ = std::fs::remove_file(plan.folder.join(&f.file));
            }
            let _ = std::fs::remove_file(&journal.path);
            why(e)
        })?;

        let wide = (plan.tracks.iter())
            .map(|t| u64::from(t.hears.channels))
            .sum();
        let (sound, from_ear) = ring(rate as usize * SECONDS * channels as usize);
        let (marks, noted) = rtrb::RingBuffer::new(MARKS);
        let shared = Arc::new(Shared {
            ear: UnsafeCell::new(Ear {
                sound,
                marks,
                frames: 0,
                open: None,
                was: Heard::default(),
                moving: false,
                lost: 0,
                unsaid: false,
            }),
            busy: AtomicBool::new(false),
            channels: channels as usize,
            heard: AtomicI64::new(0),
            settled: AtomicI64::new(0),
            end: AtomicI64::new(i64::MAX),
            stop: AtomicBool::new(false),
            lost: AtomicU64::new(0),
            story: Mutex::new(Story::default()),
            live: Mutex::new(Live {
                rate,
                bytes_per_second: bytes_a_second(rate, wide),
                tracks: (plan.tracks.iter())
                    .map(|t| LiveTrack {
                        name: named_for(&t.name).to_owned(),
                        ..LiveTrack::default()
                    })
                    .collect(),
                ..Live::default()
            }),
            dropped: Mutex::new(Vec::new()),
            problem: Mutex::new(None),
        });
        let writer = Writer {
            shared: shared.clone(),
            sound: from_ear,
            noted,
            folder: plan.folder,
            files,
            parts,
            head,
            journal,
            waiting: Vec::new(),
            told_punches: 0,
            taken: 0,
        };
        let thread = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || writer.run())
            .map_err(|e| format!("The recorder couldn't start: {e}."))?;
        Ok(Tape {
            shared,
            input_latency: plan.input_latency,
            thread: Some(thread),
        })
    }

    /// Audio thread: a block of input, and where the engine was after the
    /// block before it.
    ///
    /// # Safety
    /// `input` holds `channels` pointers, each null or to `frames` samples.
    pub unsafe fn rt_block(
        &self,
        input: *const *const f32,
        channels: usize,
        frames: usize,
        was: Heard,
    ) {
        let s = &*self.shared;
        if s.busy.swap(true, Ordering::Acquire) {
            return;
        }
        // SAFETY: `busy` lets one caller in at a time.
        let ear = unsafe { &mut *s.ear.get() };
        ear.follow(was);
        s.settled.store(ear.frames, Ordering::Release);
        // SAFETY: as promised by the caller.
        unsafe { ear.take(input, channels, frames, s.channels) };
        s.lost.fetch_add(ear.note_lost(), Ordering::Relaxed);
        s.heard.store(ear.frames, Ordering::Release);
        s.busy.store(false, Ordering::Release);
    }

    /// The frame of what the player plays to what they hear now.
    fn now(&self) -> i64 {
        self.shared.heard.load(Ordering::Acquire) + self.input_latency
    }

    /// Record from the first frame on, within `window`.
    pub fn record(&self, window: Window) {
        lock(&self.shared.story).punches.push(Punch {
            from: 0,
            to: None,
            window,
        });
    }

    /// Punch in, here and now.
    pub fn punch_in(&self, window: Window) {
        let from = self.now();
        let mut story = lock(&self.shared.story);
        if story.punches.last().is_none_or(|p| p.to.is_some()) {
            story.punches.push(Punch {
                from,
                to: None,
                window,
            });
        }
    }

    /// Punch out, here and now.
    pub fn punch_out(&self) {
        let to = self.now();
        if let Some(p) = lock(&self.shared.story).punches.last_mut() {
            p.to = p.to.or(Some(to.max(p.from)));
        }
    }

    /// Anything punched in at all?
    pub fn is_wanted(&self) -> bool {
        !lock(&self.shared.story).punches.is_empty()
    }

    /// Why it can't go on, if it can't: the disk is full, or it's gone.
    pub fn problem(&self) -> Option<String> {
        lock(&self.shared.problem).clone()
    }

    /// Samples lost so far because the disk was too slow.
    pub fn lost(&self) -> u64 {
        self.shared.lost.load(Ordering::Relaxed)
    }

    /// How it's doing. The names are shared by all the calls, so a few times
    /// a second is no work.
    pub fn live(&self) -> Live {
        lock(&self.shared.live).clone()
    }

    /// The computer or the device was late a moment ago: something may be
    /// missing there.
    pub fn dropout(&self) {
        let mut all = lock(&self.shared.dropped);
        if all.len() < MARKS {
            all.push(self.shared.heard.load(Ordering::Acquire));
        }
    }

    /// The recording ends here. What was played but isn't heard yet still
    /// comes: leave the input on until [`Tape::is_done`].
    pub fn stop(&self) {
        let s = &self.shared;
        s.end.fetch_min(self.now(), Ordering::AcqRel);
        s.stop.store(true, Ordering::Release);
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    /// Everything is on the disk.
    pub fn is_done(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Stop, wait for the disk, and give what was recorded.
    pub fn finish(mut self) -> Option<Recording> {
        self.stop();
        self.thread.take()?.join().ok()
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        // Whoever let go of it didn't want its takes now: the files and the
        // journal stay, as after a crash.
        self.stop();
    }
}

impl Ear {
    /// The block before this one has been played: did the song go on?
    fn follow(&mut self, now: Heard) {
        let was = std::mem::replace(&mut self.was, now);
        let Some((frame, n)) = self.open.take() else {
            return;
        };
        let ran = now.clock.wrapping_sub(was.clock) == n && now.beats != was.beats;
        if !ran {
            if self.moving || self.unsaid {
                self.moving = !self.say(frame, was.pos, Did::Stop);
            }
            return;
        }
        let went = now.pos.wrapping_sub(was.pos);
        if went == n {
            if !self.moving || self.unsaid {
                self.moving = self.say(frame, was.pos, Did::Go) || self.moving;
            }
            return;
        }
        if let Some((a, b)) = now.cycle {
            let first = b.wrapping_sub(was.pos);
            if (0..n).contains(&first) && now.pos.wrapping_sub(a) == n - first {
                if first > 0 && (!self.moving || self.unsaid) {
                    self.say(frame, was.pos, Did::Go);
                }
                self.say(frame + first, a, Did::Wrap);
                self.moving = true;
                return;
            }
        }
        self.say(frame, now.pos.wrapping_sub(n), Did::Go);
        self.moving = true;
    }

    fn say(&mut self, frame: i64, pos: i64, did: Did) -> bool {
        let ok = self
            .marks
            .push(Noted::Mark(Mark { frame, pos, did }))
            .is_ok();
        self.unsaid = !ok;
        ok
    }

    fn note_lost(&mut self) -> u64 {
        if self.lost > 0 {
            let l = Noted::Lost {
                frame: self.frames - self.lost as i64,
                frames: self.lost,
            };
            // With no room for the note either, it's kept for the next block:
            // nothing more is taken until it's said.
            if self.marks.push(l).is_ok() {
                return std::mem::take(&mut self.lost);
            }
        }
        0
    }

    unsafe fn take(&mut self, input: *const *const f32, have: usize, n: usize, want: usize) {
        self.open = Some((self.frames, n as i64));
        self.frames += n as i64;
        // Sound after a hole that isn't noted yet would land in the hole.
        let room = match self.lost {
            0 => self.sound.write_chunk_uninit(n * want).ok(),
            _ => None,
        };
        let Some(mut chunk) = room else {
            self.lost += n as u64;
            return;
        };
        let (one, two) = chunk.as_mut_slices();
        let split = one.len();
        for c in 0..want {
            // SAFETY: `input` holds `have` pointers.
            let from = if c < have && !input.is_null() {
                unsafe { *input.add(c) }
            } else {
                std::ptr::null()
            };
            for i in 0..n {
                // SAFETY: each pointer is null or to `n` samples.
                let v = if from.is_null() {
                    0.0
                } else {
                    unsafe { *from.add(i) }
                };
                let k = i * want + c;
                let slot = if k < split {
                    one.get_mut(k)
                } else {
                    two.get_mut(k - split)
                };
                if let Some(slot) = slot {
                    slot.write(v);
                }
            }
        }
        // SAFETY: every slot was written: `n * want` of them.
        unsafe { chunk.commit_all() };
    }
}

/// A ring whose memory has been touched, so the audio thread never waits for
/// the system to find it a page.
fn ring(size: usize) -> (rtrb::Producer<f32>, rtrb::Consumer<f32>) {
    let (mut p, mut c) = rtrb::RingBuffer::new(size.max(1));
    if let Ok(chunk) = p.write_chunk_uninit(size) {
        chunk.fill_from_iter(std::iter::repeat_n(0.0, size));
    }
    if let Ok(chunk) = c.read_chunk(size) {
        chunk.commit_all();
    }
    (p, c)
}

pub(crate) fn full(e: &io::Error) -> bool {
    use io::ErrorKind::{FileTooLarge, QuotaExceeded, StorageFull, WriteZero};
    matches!(
        e.kind(),
        StorageFull | QuotaExceeded | FileTooLarge | WriteZero
    )
}

/// A drive that was pulled out, as each system says it.
fn gone(e: &io::Error) -> bool {
    let codes: &[i32] = match cfg!(windows) {
        // Not ready, no such device (two of them), the media changed, not
        // connected, removed.
        true => &[21, 55, 433, 1110, 1167, 1617],
        // EIO, ENXIO, ENODEV.
        false => &[5, 6, 19],
    };
    e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// A name for this recording's files that nothing there has yet. They sort
/// in the order they were made.
fn free_stem(folder: &Path) -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut n = ms;
    loop {
        let stem = format!("{n:015}");
        if !folder.join(format!("{stem}.recording")).exists() {
            return stem;
        }
        n += 1;
    }
}

/// One track's file. Once a write has failed it takes no more: what came
/// after wouldn't line up.
struct Track {
    wav: GrowingWav<Box<dyn Store>>,
    /// Which of the writer's parts goes into it.
    part: usize,
    failed: bool,
}

/// What's next for the files whose tracks hear these channels.
struct Part {
    hears: Hears,
    bytes: Vec<u8>,
    listener: Listener,
}

impl Part {
    /// Its channels of whole frames of `of` channels each, the first heard
    /// at `at`.
    fn pick(&mut self, sound: &[f32], of: usize, at: i64) {
        let (first, n) = (
            usize::from(self.hears.first),
            usize::from(self.hears.channels),
        );
        self.listener.hear(sound, of, first, at);
        if n == of {
            return put_24(sound, &mut self.bytes);
        }
        for frame in sound.chunks_exact(of) {
            put_24(frame.get(first..first + n).unwrap_or(&[]), &mut self.bytes);
        }
    }

    fn frame(&self) -> usize {
        usize::from(self.hears.channels) * 3
    }
}

struct Writer {
    shared: Arc<Shared>,
    sound: rtrb::Consumer<f32>,
    noted: rtrb::Consumer<Noted>,
    folder: PathBuf,
    /// In the order of the journal's.
    files: Vec<Track>,
    parts: Vec<Part>,
    head: Head,
    journal: Journal,
    /// Holes further on than what's written.
    waiting: Vec<(i64, u64)>,
    told_punches: usize,
    /// Frames taken off the ring, holes included.
    taken: i64,
}

impl Writer {
    fn run(mut self) -> Recording {
        let mut refreshed = Instant::now();
        let mut stopping: Option<Instant> = None;
        loop {
            self.empty();
            if self.shared.stop.load(Ordering::Acquire) {
                let since = *stopping.get_or_insert_with(Instant::now);
                let end = self.shared.end.load(Ordering::Acquire);
                if self.settled() >= end || since.elapsed() > LAST_WAIT || self.given_up() {
                    self.empty();
                    break;
                }
            } else if refreshed.elapsed() >= REFRESH {
                refreshed = Instant::now();
                self.each(|f| f.wav.sizes());
            }
            std::thread::park_timeout(LOOK);
        }
        self.close()
    }

    /// Frames that are on the files' side of the ring, with known places.
    fn settled(&self) -> i64 {
        let s = &self.shared;
        let late = self.head.latency.min(0);
        self.taken.min(s.settled.load(Ordering::Acquire) - late)
    }

    fn given_up(&self) -> bool {
        self.files.iter().all(|f| f.failed)
    }

    /// Everything that's in the rings, into the files.
    fn empty(&mut self) {
        // The sound first, then the notes: a note is made before the sound
        // after it, so what's counted here has all its notes there.
        let channels = self.shared.channels;
        let settled = self.shared.settled.load(Ordering::Acquire);
        let ready = self.sound.slots() / channels;
        let mut lines = Vec::new();
        let mut gaps = self.dropouts();
        {
            let mut story = lock(&self.shared.story);
            while let Ok(n) = self.noted.pop() {
                match n {
                    Noted::Mark(m) => {
                        story.marks.push(m);
                        lines.push(Line::Mark(m));
                    }
                    Noted::Lost { frame, frames } => {
                        self.waiting.push((frame, frames));
                        story.lost += frames;
                        lines.push(Line::Lost(frames));
                        gaps.push(Flaw {
                            what: Fault::Gap,
                            from: frame,
                            frames: i64::try_from(frames).unwrap_or(i64::MAX),
                        });
                    }
                }
            }
            for g in gaps.drain(..) {
                story.missing(g, self.head.rate);
                lines.push(Line::Flaw(g));
            }
            let open = story.punches.last().is_some_and(|p| p.to.is_none());
            let told = story.punches.len() * 2 - usize::from(open);
            if told != self.told_punches {
                self.told_punches = told;
                lines.push(Line::Punches(story.punches.clone()));
            }
        }
        let mut ready = ready;
        while ready > 0 {
            // Up to the next hole, then the hole.
            let hole = self.waiting.first().copied();
            let until = hole.map_or(i64::MAX, |h| h.0 - self.taken).max(0) as usize;
            let n = ready.min(until).min(16_384);
            if n == 0 {
                self.waiting.remove(0);
                self.silence(hole.map_or(0, |h| h.1), &mut lines);
                continue;
            }
            // Until the song has started it isn't known what to keep.
            let first = lock(&self.shared.story).first;
            if first.is_none() && self.taken - self.head.latency >= settled {
                break;
            }
            let n = match first {
                Some(_) => n,
                None => n.min((settled + self.head.latency - self.taken).max(1) as usize),
            };
            let Ok(chunk) = self.sound.read_chunk(n * channels) else {
                break;
            };
            let (a, b) = chunk.as_slices();
            // The ring holds whole frames, so neither slice ends inside one.
            for p in &mut self.parts {
                p.bytes.clear();
                p.pick(a, channels, self.taken);
                p.pick(b, channels, self.taken + (a.len() / channels) as i64);
            }
            chunk.commit_all();
            self.write(n as i64, &mut lines);
            ready -= n;
        }
        self.tell();
        if !lines.is_empty() {
            // A full disk is found out by the files; without its journal a
            // recording still ends as it should, unless Backline crashes too.
            if let Err(e) = self.journal.say(&lines) {
                tracing::warn!("the recording's journal: {e}");
            }
        }
    }

    /// Where the sound dropped out since the last look. It's noticed a tenth
    /// of a second late at most.
    fn dropouts(&mut self) -> Vec<Flaw> {
        let new = std::mem::take(&mut *lock(&self.shared.dropped));
        if new.is_empty() {
            return Vec::new();
        }
        let late = i64::from(self.head.rate / 10).max(1);
        let mut live = lock(&self.shared.live);
        live.dropouts = live.dropouts.saturating_add(new.len() as u32);
        let place = |at: i64| Flaw {
            what: Fault::Dropout,
            from: (at - late).max(0),
            frames: late,
        };
        new.into_iter().map(place).collect()
    }

    /// How it's doing, for whoever asks.
    fn tell(&self) {
        let mut live = lock(&self.shared.live);
        live.heard = self.shared.heard.load(Ordering::Acquire);
        live.lost = self.shared.lost.load(Ordering::Relaxed);
        for (t, f) in live.tracks.iter_mut().zip(&self.files) {
            if let Some(p) = self.parts.get(f.part) {
                t.loudest = p.listener.loudest;
                t.clipped = p.listener.clipped;
            }
        }
    }

    fn silence(&mut self, mut frames: u64, lines: &mut Vec<Line>) {
        while frames > 0 {
            let n = frames.min(16_384);
            for p in &mut self.parts {
                p.bytes.clear();
                p.bytes.resize(n as usize * p.frame(), 0);
            }
            self.write(n as i64, lines);
            frames -= n;
        }
    }

    /// `n` frames from `self.taken` on are in `self.parts`. What was heard
    /// before the song's start, or before it played, is left out.
    fn write(&mut self, n: i64, lines: &mut Vec<Line>) {
        let at = self.taken;
        self.taken += n;
        let first = {
            let mut story = lock(&self.shared.story);
            if story.first.is_none() {
                story.first = first_kept(&story.marks, self.head.latency, at, at + n);
                if let Some(f) = story.first {
                    lines.push(Line::First(f));
                }
            }
            story.first
        };
        let Some(first) = first else { return };
        let skip = (first - at).clamp(0, n);
        // Nothing past the end is kept.
        let end = self.shared.end.load(Ordering::Acquire);
        let keep = (end - at).clamp(skip, n);
        let parts = std::mem::take(&mut self.parts);
        self.each(|f| {
            let Some(p) = parts.get(f.part) else {
                return Ok(());
            };
            let (from, to) = (skip as usize * p.frame(), keep as usize * p.frame());
            f.wav.add(p.bytes.get(from..to).unwrap_or(&[]))
        });
        self.parts = parts;
    }

    /// Do this with every file that's still good.
    fn each(&mut self, mut what: impl FnMut(&mut Track) -> io::Result<()>) {
        for f in self.files.iter_mut().filter(|f| !f.failed) {
            if let Err(e) = what(f) {
                f.failed = true;
                say_problem(&self.shared, &e);
            }
        }
    }

    fn close(mut self) -> Recording {
        let story = lock(&self.shared.story).clone();
        let _ = self.journal.say(&[Line::Punches(story.punches.clone())]);
        let first = story.first.unwrap_or(0);
        let mut files = Vec::new();
        let mut frames = 0;
        for (f, e) in std::mem::take(&mut self.files)
            .into_iter()
            .zip(&self.head.files)
        {
            let loud = (self.parts.get(f.part)).map_or(&[][..], |p| &p.listener.flaws);
            let flaws = story.flaws(loud, f.wav.frames());
            let f = f.wav;
            let path = self.folder.join(&e.file);
            let n = f.frames();
            let info = journal::info(&e.name, &self.head, &story);
            // Not worth a hash if it's about to be thrown away.
            let hash = f.finish(&info).and_then(|()| match story.punches.len() {
                0 => Ok(String::new()),
                _ => journal::hash(&path),
            });
            match hash {
                Ok(hash) => {
                    frames = frames.max(n as i64);
                    files.push(Taken {
                        node: e.node.clone(),
                        name: e.name.clone(),
                        path,
                        frames: n,
                        hash,
                        flaws,
                    });
                }
                Err(e) => say_problem(&self.shared, &e),
            }
        }
        let end = self.shared.end.load(Ordering::Acquire);
        let problem = lock(&self.shared.problem).clone();
        Recording {
            rate: self.head.rate,
            date: self.head.date,
            time: self.head.time,
            note: self.head.note,
            files,
            passes: story.passes(self.head.latency, end.min(first.saturating_add(frames))),
            lost: story.lost,
            problem,
            journal: self.journal.path,
            held: Some(self.journal.held.into()),
        }
    }
}

/// The track of "Lead Vox take 03".
fn named_for(take: &str) -> &str {
    let track = take.rsplit_once(" take ").map(|t| t.0);
    track.unwrap_or(take)
}

/// The first thing that goes wrong is said; what's written stays.
fn say_problem(shared: &Shared, e: &io::Error) {
    let mut problem = lock(&shared.problem);
    if problem.is_none() {
        tracing::error!("recording: {e}");
        *problem = Some(if full(e) {
            "The disk is full".to_string()
        } else if gone(e) {
            "The song's drive went away. Plug it in again and open the song".to_string()
        } else {
            format!("The disk stopped taking the recording ({e})")
        });
    }
}

/// The first frame in `[from, to)` heard while the song played at or after
/// its start.
fn first_kept(marks: &[Mark], latency: i64, from: i64, to: i64) -> Option<i64> {
    marks.iter().enumerate().find_map(|(i, m)| {
        if m.did == Did::Stop {
            return None;
        }
        let next = marks.get(i + 1).map_or(i64::MAX, |n| n.frame + latency);
        let a = (m.frame + latency - m.pos.min(0)).max(from);
        (a < to.min(next)).then_some(a)
    })
}

#[cfg(test)]
mod tests;
