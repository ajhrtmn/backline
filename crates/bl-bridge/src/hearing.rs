//! Compare by ear, across the bridge (ADR-0015, point 7): what's rendered of
//! the two sides and in which order, the thread that keeps the sound around
//! the playhead in memory, and the deck that plays it after the master.
//!
//! Each side is rendered whole, from the song's start, and kept
//! (`bl_project::mixes`). Where the playhead is far from what's there, that
//! part of both sides is rendered first. The engine does the rendering
//! (engine/src/SongHearing.h) and asks here what's next ([`Hearing::follow`],
//! [`Hearing::take_job`]).

use super::ffi::{BridgeHearAt, BridgeHeard};
use super::{engine_song_blank, song_from, EngineSong, Listening, Project};
use crate::apart::Apart;
use bl_canvas::{HearAsk, HearStatus, Missing};
use bl_dsp::deck::{Deck, Hear, Heard, Player, PART, PIECE, PIECES, WHOLE};
use bl_model::ProjectSnapshot;
use bl_project::mixes::{fingerprint, matched, Mix, Mixes, Writing, FIRST_S, MOST_KEPT};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// How much of the song is rendered around a playhead that's far from what
/// there is, in seconds; what of it is before the playhead; and what's
/// played before that, only to have the plugins in full swing.
const PART_S: i64 = 30;
const BEFORE_MS: i64 = 500;
const RUN_UP_MS: i64 = 2_500;
/// The engine's block: a part begins where the whole render has one, too.
const BLOCK: i64 = 512;
/// A playhead that was moved is followed once it has stayed there so long.
const SETTLED: Duration = Duration::from_millis(120);
/// The song is rendered again once it's been left alone so long.
const LEFT_ALONE: Duration = Duration::from_millis(500);

/// `[WHOLE or PART][A or B]`.
type Reels<T> = [[T; 2]; 2];

struct Shared {
    deck: Deck,
    /// Audio thread only, and only by whoever holds `busy`.
    player: UnsafeCell<Player>,
    busy: AtomicBool,
    /// The rate the device plays at; 0 before there is one.
    rate: AtomicU32,
    /// What the reels should hold.
    mixes: Mutex<Reels<Option<Arc<Mix>>>>,
    /// The playhead and the start of the cycle (or -1), in the device's
    /// frames.
    cue: [AtomicI64; 2],
    /// Something is being compared.
    awake: AtomicBool,
    /// Old renders to clear away, but for these.
    tidy: Mutex<Option<(Mixes, [String; 2])>>,
    filler: OnceLock<Thread>,
    work: Mutex<Work>,
}

// SAFETY: `player` is touched only in `rt_hear`, by one caller at a time
// (`busy`); everything else is atomic or behind a lock the audio thread
// never takes.
unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

impl Drop for Shared {
    fn drop(&mut self) {
        // It finds nothing to keep filled, and ends.
        if let Some(t) = self.filler.get() {
            t.unpark();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Renders under way that nobody needs any more are told so by this.
type Alive = Arc<AtomicBool>;

/// One kind of render of both sides.
struct Pair {
    mixes: [Option<Arc<Mix>>; 2],
    alive: [Alive; 2],
}

impl Pair {
    fn new() -> Pair {
        Pair {
            mixes: [None, None],
            alive: [0, 1].map(|_| Arc::new(AtomicBool::new(true))),
        }
    }

    fn has(&self, frame: i64) -> bool {
        self.mixes.iter().flatten().filter(|m| m.has(frame)).count() == 2
    }

    fn loudness(&self) -> Option<[f64; 2]> {
        let [Some(a), Some(b)] = &self.mixes else {
            return None;
        };
        Mix::loudness_of([a, b])
    }

    fn drop_it(&self) {
        self.alive
            .iter()
            .for_each(|a| a.store(false, Ordering::Release));
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        self.drop_it();
    }
}

/// The two songs being compared.
struct Now {
    pair: Box<[ProjectSnapshot; 2]>,
    keys: [String; 2],
    /// The device's rate they're rendered at.
    rate: u32,
    apart: Apart,
    /// Its stretched sounds are all there.
    ready: bool,
    files: Mixes,
    whole: Pair,
    part: Option<(Pair, i64)>,
    /// What wasn't found, by side, and why a side can't be heard.
    missing: [Missing; 2],
    problem: Option<String>,
    /// The loudness was known once, so what's heard is what was asked for.
    begun: bool,
}

#[derive(Default)]
struct Work {
    hear: Hear,
    unmatched: bool,
    /// The newest songs asked for, and since when.
    wanted: Option<(Box<[ProjectSnapshot; 2]>, Instant)>,
    now: Option<Now>,
    /// Somebody has listened, so it's worth rendering.
    listened: bool,
    /// The playhead when last asked, and since when it's been about there.
    at: Option<(i64, Instant)>,
    said: String,
    status: HearStatus,
}

/// The deck, its thread and its work. Handles share one.
pub struct Hearing(Arc<Shared>);

pub fn hearing_new() -> Box<Hearing> {
    let shared = Arc::new(Shared {
        deck: Deck::default(),
        player: UnsafeCell::default(),
        busy: AtomicBool::new(false),
        rate: AtomicU32::new(0),
        mixes: Mutex::default(),
        cue: [0, -1].map(AtomicI64::new),
        awake: AtomicBool::new(false),
        tidy: Mutex::default(),
        filler: OnceLock::new(),
        work: Mutex::default(),
    });
    let made = std::thread::Builder::new().name("compare".into()).spawn({
        let shared = Arc::downgrade(&shared);
        move || keep_filled(&shared)
    });
    match made {
        Ok(t) => {
            let _ = shared.filler.set(t.thread().clone());
        }
        Err(e) => tracing::error!("nothing to compare by ear: its thread didn't start: {e}"),
    }
    Box::new(Hearing(shared))
}

/// The filler's thread: what's rendered around the playhead, into memory.
/// Asleep while nothing is compared.
fn keep_filled(shared: &Weak<Shared>) {
    let mut held: Reels<Option<Arc<Mix>>> = Default::default();
    let mut piece = Vec::new();
    loop {
        let Some(s) = shared.upgrade() else { return };
        if let Some((files, keep)) = lock(&s.tidy).take() {
            files.tidy(MOST_KEPT, &[&keep[0], &keep[1]]);
        }
        let more = s.fill(&mut held, &mut piece);
        let awake = s.awake.load(Ordering::Acquire);
        let playing = s.deck.at().is_some();
        drop(s);
        match (more, awake) {
            (true, _) => {}
            (_, true) if playing => std::thread::park_timeout(Duration::from_millis(4)),
            (_, true) => std::thread::park_timeout(Duration::from_millis(15)),
            _ => std::thread::park(),
        }
    }
}

/// The pieces to have in memory, the most urgent first: what's played next,
/// where the cycle goes back to, and a little of what was.
fn near(at: i64, cycle: i64) -> Vec<i64> {
    let piece = |frame: i64| frame.max(0) / PIECE as i64;
    let now = piece(at);
    let mut all: Vec<i64> = (now..now + 3).collect();
    if cycle >= 0 {
        all.extend([piece(cycle), piece(cycle) + 1]);
    }
    all.push(now - 1);
    all.extend(now + 3..now + PIECES as i64 - 6);
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| *p >= 0 && seen.insert(*p));
    all
}

/// The part of a render that's played: up to the last piece that's all
/// there, so that no piece has to be put in twice.
fn playable(m: &Mix) -> (i64, i64, Option<i64>) {
    let (from, until, end) = m.rendered();
    match end {
        Some(_) => (from, until, end),
        None => (from, (until / PIECE as i64 * PIECE as i64).max(from), None),
    }
}

impl Shared {
    fn wake(&self) {
        if let Some(t) = self.filler.get() {
            t.unpark();
        }
    }

    /// One piece for each reel that lacks one. True while there's more to do.
    fn fill(&self, held: &mut Reels<Option<Arc<Mix>>>, piece: &mut Vec<f32>) -> bool {
        let want = lock(&self.mixes).clone();
        let cue = |k: usize| self.cue[k].load(Ordering::Acquire);
        let at = self.deck.at().unwrap_or_else(|| cue(0));
        let near = near(at, cue(1));
        let mut more = false;
        let reels = self.deck.reels.iter().flatten();
        let sides = held.iter_mut().flatten().zip(want.into_iter().flatten());
        for (reel, (held, want)) in reels.zip(sides) {
            let same = match (&*held, &want) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => continue,
                _ => false,
            };
            if !same {
                reel.clear();
                *held = want;
            }
            let Some(mix) = held else { continue };
            let (from, until, end) = playable(mix);
            reel.rendered(from, until, end);
            let there = |p: &&i64| (**p + 1) * PIECE as i64 > from && **p * (PIECE as i64) < until;
            let Some(&p) = near.iter().filter(there).find(|p| !reel.holds(**p)) else {
                continue;
            };
            match mix.read(p, piece) {
                Ok(()) => more |= reel.fill(p, piece, &near),
                // Its file is gone or can't be read: the song is heard.
                Err(e) => {
                    tracing::warn!("a render to compare with can't be read: {e}");
                    reel.clear();
                    more = false;
                }
            }
        }
        more
    }
}

/// What the program is, for its renders' fingerprints: another build may
/// sound otherwise.
fn this_program() -> &'static str {
    static BY: OnceLock<String> = OnceLock::new();
    BY.get_or_init(|| {
        let exe = std::env::current_exe().and_then(std::fs::metadata);
        let made = exe.and_then(|m| m.modified()).ok();
        let made = made.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let made = made.map_or(0, |t| t.as_nanos());
        format!("{} {made}", env!("CARGO_PKG_VERSION"))
    })
}

impl Hearing {
    /// Another handle on the same deck.
    pub fn share(&self) -> Box<Hearing> {
        Box::new(Hearing(self.0.clone()))
    }

    /// The engine is about to play at this rate.
    pub fn play_at(&self, rate: f64) {
        if rate.is_finite() && (1_000.0..=768_000.0).contains(&rate) {
            self.0.rate.store(rate as u32, Ordering::Release);
        }
    }

    /// Do what the window asked. True if a song's sound is about to be
    /// rendered, so what's been turned in installed plugins should be in it.
    pub fn ask(&self, a: HearAsk) -> bool {
        let mut w = lock(&self.0.work);
        match a {
            HearAsk::Pair(p) => {
                let same = (w.wanted.as_ref().map(|w| &w.0)).or(w.now.as_ref().map(|n| &n.pair));
                if same != Some(&p) {
                    w.wanted = Some((p, Instant::now()));
                }
                w.listened
            }
            HearAsk::Hear(what) => {
                w.hear = what;
                w.said.clear();
                let first = what != Hear::Song && !w.listened;
                w.listened |= what != Hear::Song;
                w.status = w.told(w.status.playing);
                self.0
                    .deck
                    .hear(match w.now.as_ref().is_some_and(|n| n.begun) {
                        true => what,
                        false => Hear::Song,
                    });
                self.0.wake();
                first
            }
            HearAsk::Match(on) => {
                w.unmatched = !on;
                w.status = w.told(w.status.playing);
                false
            }
            HearAsk::Stop => {
                let unmatched = w.unmatched;
                *w = Work {
                    unmatched,
                    ..Work::default()
                };
                w.status = w.told(false);
                self.rest();
                false
            }
        }
    }

    /// Nothing can be rendered: why, as the end of a sentence.
    pub fn give_up(&self, why: &str) {
        let mut w = lock(&self.0.work);
        if let Some(n) = &mut w.now {
            n.problem = Some(format!("It couldn't be rendered: {why}."));
        }
        w.hear = Hear::Song;
        self.0.deck.hear(Hear::Song);
    }

    pub fn stop_hearing(&self) {
        self.ask(HearAsk::Stop);
    }

    /// Nothing is compared: the song is heard, and no memory of files kept.
    fn rest(&self) {
        self.0.deck.hear(Hear::Song);
        *lock(&self.0.mixes) = Default::default();
        self.0.awake.store(false, Ordering::Release);
        self.0.wake();
    }

    pub(crate) fn status(&self) -> HearStatus {
        let mut s = lock(&self.0.work).status.clone();
        s.lit = self.0.deck.heard() == Heard::It;
        s
    }

    pub fn how_heard(&self) -> BridgeHeard {
        let s = self.status();
        let [a, b] = s.missing;
        BridgeHeard {
            lit: s.lit,
            ready: s.ready,
            done: s.done,
            again: s.again,
            louder_db: s.louder_db.unwrap_or(0),
            missing: [a.sounds, a.plugins, b.sounds, b.plugins],
            said: s.said,
        }
    }

    /// Now and then, on the message thread: go on with it. Gives whether the
    /// window would show something else.
    pub(crate) fn follow(&self, project: &Project, at: &BridgeHearAt) -> bool {
        let mut w = lock(&self.0.work);
        if !w.listened {
            return false;
        }
        if at.recording && w.hear != Hear::Song {
            // What's played to is the song itself.
            w.hear = Hear::Song;
            self.0.deck.hear(Hear::Song);
            w.said = "While you record you hear the song itself.".into();
        }
        if let Err(e) = self.go_on(&mut w, project, at) {
            w.said = e;
            w.now = None;
            w.wanted = None;
            w.hear = Hear::Song;
            self.rest();
        }
        let mut now = w.told(self.0.deck.at().is_some() || at.playing);
        now.lit = self.0.deck.heard() == Heard::It;
        std::mem::replace(&mut w.status, now.clone()) != now
    }

    fn go_on(&self, w: &mut Work, project: &Project, at: &BridgeHearAt) -> Result<(), String> {
        let rate = self.0.rate.load(Ordering::Acquire);
        if rate == 0 {
            return Err("There's nothing to hear it on: the audio isn't running.".into());
        }
        let again = w.now.as_ref().is_some_and(|n| n.rate != rate);
        if let (true, None, Some(n)) = (again, &w.wanted, &w.now) {
            w.wanted = Some((n.pair.clone(), Instant::now() - LEFT_ALONE));
        }
        let due = |since: &Instant| w.now.is_none() || since.elapsed() >= LEFT_ALONE;
        if w.wanted.as_ref().is_some_and(|x| due(&x.1)) {
            if let Some((pair, _)) = w.wanted.take() {
                w.now = Some(Now::begin(project, pair, rate, w.now.take())?);
            }
        }
        let Some(now) = &mut w.now else { return Ok(()) };
        if !now.ready {
            now.ready = now.apart.ready(project)?;
        }
        let frames = |sample: i64| {
            let song = i128::from(at.song_rate.max(1));
            i64::try_from(i128::from(sample) * i128::from(rate) / song).unwrap_or(i64::MAX / 4)
        };
        let here = frames(at.position.max(0));
        let cycle = if at.cycle >= 0 { frames(at.cycle) } else { -1 };
        self.0.cue[0].store(here, Ordering::Release);
        self.0.cue[1].store(cycle, Ordering::Release);
        let second = i64::from(rate);
        let settled = match w.at {
            Some((was, since)) if (was..=was + second).contains(&here) => {
                w.at = Some((here, since));
                since.elapsed() >= SETTLED
            }
            was => {
                w.at = Some((here, Instant::now()));
                was.is_none()
            }
        };
        if now.wants_part(here) && settled {
            let from = (here - second * BEFORE_MS / 1_000).max(0);
            now.part = Some((Pair::new(), from));
        }
        if now
            .whole
            .mixes
            .iter()
            .flatten()
            .filter(|m| m.is_whole())
            .count()
            == 2
        {
            now.part = None;
        }
        let loud = now.whole.loudness();
        let loud = loud.or_else(|| now.part.as_ref().and_then(|p| p.0.loudness()));
        now.begun |= loud.is_some();
        // While one side is measured again, the other stays as loud as it was.
        match loud {
            _ if w.unmatched => self.0.deck.set_gains([1.0; 2]),
            Some([a, b]) => self.0.deck.set_gains(matched(a, b)),
            None if !now.begun => self.0.deck.set_gains([1.0; 2]),
            None => {}
        }
        self.0
            .deck
            .hear(if now.begun { w.hear } else { Hear::Song });
        let part = now.part.as_ref().map(|p| p.0.mixes.clone());
        let mut mixes: Reels<_> = Default::default();
        mixes[WHOLE] = now.whole.mixes.clone();
        mixes[PART] = part.unwrap_or_default();
        *lock(&self.0.mixes) = mixes;
        if !self.0.awake.swap(true, Ordering::AcqRel) {
            *lock(&self.0.tidy) = Some((now.files.clone(), now.keys.clone()));
            self.0.wake();
        }
        Ok(())
    }

    /// Whether there's something to render now.
    pub fn has_job(&self) -> bool {
        let w = lock(&self.0.work);
        w.now.as_ref().is_some_and(|n| n.next().is_some())
    }

    /// The next song to render, and what it's written with.
    pub fn take_job(&self) -> Result<Box<HearJob>, String> {
        let mut w = lock(&self.0.work);
        let now = w.now.as_mut().ok_or("nothing is being compared")?;
        let (whole, side) = now.next().ok_or("there's nothing to render")?;
        let rate = now.rate;
        let (from, skip, most) = match (whole, &now.part) {
            (false, Some((_, from))) => {
                let run_up = i64::from(rate) * RUN_UP_MS / 1_000;
                let start = ((from - run_up).max(0) / BLOCK) * BLOCK;
                (*from, from - start, i64::from(rate) * PART_S)
            }
            _ => (0, 0, 0),
        };
        let key = whole.then(|| now.keys[side].as_str());
        let writing = now.files.begin(rate, from, skip as u64, key)?;
        let song = now.apart.songs[side].clone();
        let pair = match (whole, &mut now.part) {
            (false, Some((p, _))) => p,
            _ => &mut now.whole,
        };
        pair.mixes[side] = Some(writing.mix().clone());
        if now.keys[0] == now.keys[1] {
            // The same sound: one render is both.
            pair.mixes[1] = pair.mixes[0].clone();
        }
        Ok(Box::new(HearJob {
            song,
            writing,
            start: from - skip,
            most: if most > 0 { most + skip } else { 0 },
            rate,
            side,
            whole,
            alive: pair.alive[side].clone(),
            missing: Missing::default(),
            of: self.0.clone(),
        }))
    }

    /// Audio thread: put what's asked for in place of the song in this
    /// block. `song` is the song's position in frames while it plays, or
    /// below 0 when it's stopped.
    ///
    /// # Safety
    /// `left` (and `right`, unless null) must point at `frames` samples that
    /// can be read and written during the call, and not at the same ones.
    pub unsafe fn rt_hear(
        &self,
        left: *mut f32,
        right: *mut f32,
        frames: u32,
        song: i64,
        playing: bool,
    ) {
        const MOST: u32 = 1 << 16;
        let s = &*self.0;
        if left.is_null() || frames == 0 || frames > MOST || s.busy.swap(true, Ordering::Acquire) {
            return;
        }
        // SAFETY: `busy` makes this the only user of the player.
        let player = unsafe { &mut *s.player.get() };
        let n = frames as usize;
        // SAFETY: the caller promises `frames` samples behind each pointer.
        let l = unsafe { std::slice::from_raw_parts_mut(left, n) };
        let r = (!right.is_null() && right != left)
            .then(|| unsafe { std::slice::from_raw_parts_mut(right, n) });
        player.render(&s.deck, l, r, playing.then_some(song));
        s.busy.store(false, Ordering::Release);
    }
}

impl Now {
    /// Take up two songs. Of the ones before, what sounds the same is kept.
    fn begin(
        project: &Project,
        pair: Box<[ProjectSnapshot; 2]>,
        rate: u32,
        was: Option<Now>,
    ) -> Result<Now, String> {
        let bundle = project.bundle();
        let bundle =
            bundle.map_err(|_| "Save the song to a folder first: its renders are kept there.")?;
        let files = bundle.mixes();
        let keys = [0, 1].map(|s| fingerprint(&pair[s], rate, this_program()));
        let mut whole = Pair::new();
        for s in 0..2 {
            let before = was.as_ref().and_then(|w| {
                let k = w.keys.iter().position(|k| *k == keys[s])?;
                let m = w.whole.mixes[k].clone()?;
                // The render that's under way goes on, for this one now.
                Some((m, w.whole.alive[k].clone()))
            });
            if let Some((m, alive)) = before {
                whole.mixes[s] = Some(m);
                whole.alive[s] = alive;
            } else {
                whole.mixes[s] = files.kept(&keys[s], rate);
            }
        }
        // The side that's as it was is heard without a break: also its part
        // around the playhead, and as loud as it is.
        let same = |w: &Now, s: usize| w.rate == rate && w.keys[s] == keys[s];
        let mut missing: [Missing; 2] = Default::default();
        let (mut part, mut begun) = (None, false);
        if let Some(mut w) = was {
            for s in (0..2).filter(|s| same(&w, *s)) {
                missing[s] = w.missing[s];
                begun |= w.begun;
                let Some((p, from)) = &w.part else { continue };
                if let Some(m) = &p.mixes[s] {
                    let (kept, _) = part.get_or_insert_with(|| (Pair::new(), *from));
                    kept.mixes[s] = Some(m.clone());
                    kept.alive[s] = p.alive[s].clone();
                }
            }
            // Letting go of the old pair ends its renders: not the ones that
            // were taken over.
            let kept = |p: Option<&Pair>| p.map(|p| p.alive.clone()).into_iter().flatten();
            let kept: Vec<Alive> = kept(Some(&whole))
                .chain(kept(part.as_ref().map(|p| &p.0)))
                .collect();
            let olds = w.whole.alive.iter_mut();
            for old in olds.chain(w.part.iter_mut().flat_map(|p| &mut p.0.alive)) {
                if kept.iter().any(|a| Arc::ptr_eq(a, old)) {
                    *old = Arc::default();
                }
            }
        }
        let (blank, none) = (engine_song_blank(), Listening::new());
        let engine = |s: &ProjectSnapshot| song_from(s, &s.master_inserts, &none, &blank);
        let songs = pair.iter().map(engine).collect();
        Ok(Now {
            pair,
            keys,
            rate,
            apart: Apart::new(project, songs),
            ready: false,
            files,
            whole,
            part,
            missing,
            problem: None,
            begun,
        })
    }

    /// Whether the part around the playhead has to be rendered by itself:
    /// neither there nor about to be.
    fn wants_part(&self, here: i64) -> bool {
        let second = i64::from(self.rate);
        let soon = |m: &Option<Arc<Mix>>| {
            let until = m.as_ref().map_or(0, |m| m.rendered().1);
            m.as_ref().is_some_and(|m| m.has(here)) || until + second * FIRST_S > here
        };
        let part = |from: i64| (from..from + second * (PART_S - 2)).contains(&here);
        !self.whole.mixes.iter().all(soon) && !self.part.as_ref().is_some_and(|p| part(p.1))
    }

    /// What to render next: whole or a part, and which side.
    fn next(&self) -> Option<(bool, usize)> {
        if !self.ready || self.problem.is_some() {
            return None;
        }
        let lacks = |p: &Pair| p.mixes.iter().position(Option::is_none);
        let part = self.part.as_ref().and_then(|p| lacks(&p.0));
        part.map(|s| (false, s))
            .or_else(|| lacks(&self.whole).map(|s| (true, s)))
    }
}

impl Work {
    fn told(&self, playing: bool) -> HearStatus {
        let mut s = HearStatus {
            asked: self.hear,
            matched: !self.unmatched,
            said: self.said.clone(),
            playing,
            ..HearStatus::default()
        };
        let Some(n) = &self.now else { return s };
        let here = self.at.map_or(0, |a| a.0);
        s.ready = n.begun && (n.whole.has(here) || n.part.as_ref().is_some_and(|p| p.0.has(here)));
        s.done = n
            .whole
            .mixes
            .iter()
            .flatten()
            .filter(|m| m.is_whole())
            .count()
            == 2;
        s.again = self.wanted.is_some();
        let loud = n.whole.loudness();
        let loud = loud.or_else(|| n.part.as_ref().and_then(|p| p.0.loudness()));
        s.louder_db = loud.map(|[a, b]| ((b - a) * 10.0).round() as i32);
        s.missing = n.missing;
        if let Some(p) = &n.problem {
            s.said = p.clone();
        }
        s
    }
}

/// One render, on its way from the engine to its file.
pub struct HearJob {
    song: EngineSong,
    writing: Writing,
    /// The first frame that's played, in the device's frames.
    start: i64,
    /// Frames until it's over, or 0 for all there are.
    most: i64,
    rate: u32,
    side: usize,
    whole: bool,
    alive: Alive,
    missing: Missing,
    of: Arc<Shared>,
}

impl HearJob {
    pub fn song(&self) -> Box<EngineSong> {
        Box::new(self.song.clone())
    }

    pub fn start(&self) -> i64 {
        self.start
    }

    pub fn most(&self) -> i64 {
        self.most
    }

    pub fn rate(&self) -> f64 {
        f64::from(self.rate)
    }

    /// Whether anybody still wants it.
    pub fn wanted(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Whether it lets others go first: a whole song while the part around
    /// the playhead isn't there yet.
    pub fn waits(&self) -> bool {
        let w = lock(&self.of.work);
        let part = w.now.as_ref().and_then(|n| n.part.as_ref());
        let far = |(p, from): &(Pair, i64)| {
            let to = from + i64::from(self.rate) * FIRST_S;
            !p.has(to)
        };
        self.whole && part.is_some_and(far)
    }

    pub fn add(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        self.writing.add(left, right)
    }

    pub fn quiet_for(&self) -> u64 {
        self.writing.quiet_for()
    }

    /// That was all: the song is over, or (`cut`) only the part that was
    /// asked for.
    pub fn over(&mut self, cut: bool) -> Result<(), String> {
        let all_there = self.missing == Missing::default();
        self.writing.finish(!cut, all_there)
    }

    /// What it's played without, before the first of it: sounds whose files
    /// weren't found, and plugins that aren't on this computer. Such a
    /// render isn't kept: next time they may be there.
    pub fn lacks(&mut self, sounds: u32, plugins: u32) {
        self.missing = Missing { sounds, plugins };
        let mut w = lock(&self.of.work);
        if let (true, Some(n)) = (self.alive.load(Ordering::Acquire), &mut w.now) {
            n.missing[self.side] = self.missing;
        }
    }

    /// It couldn't be rendered: why, as the end of a sentence.
    pub fn failed(&self, why: &str) {
        let mut w = lock(&self.of.work);
        if !self.wanted() {
            return;
        }
        let side = ["A", "B"][self.side.min(1)];
        if let Some(n) = &mut w.now {
            n.problem = Some(format!("{side} couldn't be rendered: {why}."));
        }
        w.hear = Hear::Song;
        self.of.deck.hear(Hear::Song);
    }
}

pub fn loudness_of(left: &[f32], right: &[f32], rate: u32) -> f64 {
    let n = left.len().min(right.len());
    let mut m = bl_meters::Loudness::new(f64::from(rate.max(1)), 2);
    m.process(&[&left[..n], &right[..n]]);
    m.integrated()
}

impl Project {
    pub(super) fn follow_hearing(&self, hearing: &Hearing, at: &BridgeHearAt) -> bool {
        hearing.follow(self, at)
    }

    /// Compare by ear without a window, by the same commands: `compare
    /// "Mix 1"`, `ab b`, `compare.match off`, `compare.without Bass 1`.
    pub(super) fn hear(&mut self, hearing: &Hearing, line: &str) -> Result<(), String> {
        use bl_commands::{compare, window_command, WindowChange};
        let wrong = |e: bl_commands::CommandError| e.to_string();
        let pair = match window_command(line).transpose().map_err(wrong)? {
            Some(WindowChange::CompareListen(what)) => {
                let flipped = match hearing.status().asked {
                    Hear::A => Hear::B,
                    _ => Hear::A,
                };
                hearing.ask(HearAsk::Hear(what.unwrap_or(flipped)));
                return Ok(());
            }
            Some(WindowChange::CompareMatch(on)) => {
                let on = on.unwrap_or(!hearing.status().matched);
                hearing.ask(HearAsk::Match(on));
                return Ok(());
            }
            Some(WindowChange::CompareClose) => {
                hearing.stop_hearing();
                return Ok(());
            }
            Some(WindowChange::CompareWithout(what)) => [what, "now".into()],
            _ => match compare::asked(line) {
                Some(asked) => asked.map_err(wrong)?,
                None => return Err(format!("nothing to compare by ear: {line}")),
            },
        };
        let songs = self.with_desk(|desk| {
            let [a, b] = [0, 1].map(|k| compare::side(desk, &pair[k]));
            let (a, b) = (a?.0, b?.0);
            let songs = [compare::read(desk, &a)?, compare::read(desk, &b)?];
            Ok(compare::heard([&a, &b], [&songs[0], &songs[1]]))
        });
        hearing.ask(HearAsk::Pair(Box::new(songs.map_err(wrong)?)));
        Ok(())
    }
}

#[cfg(test)]
#[path = "hearing_tests.rs"]
mod tests;
