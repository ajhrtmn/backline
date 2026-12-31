//! What was just played, though nobody pressed Record: the last minutes of
//! every armed input, in memory and never on a disk, until it's asked for or
//! let go of.
//!
//! It holds what a take's file would hold, bit for bit ([`crate::pack`] only
//! makes it smaller), and where the song was. Asked for, a stretch goes
//! through a [`Tape`] like anything recorded, so its delay, its times round
//! the cycle and what was missing come out as a recording's do.

use crate::ear::{FromEar, Hearing, Noted};
use crate::pack::{pack, unpack};
use crate::passes::{Did, Mark, Window};
use crate::tape::{Heard, Hears, Plan};
use crate::wav::to_24;
use crate::{Recording, Tape};
use bl_assets::flaws::{Fault, Flaw};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

/// Frames packed together; also how finely it knows where the sound is.
const CHUNK: usize = 4_096;
const LOOK: Duration = Duration::from_millis(20);
/// Quieter than this (-80 dB) nothing was played.
const NOTHING: f32 = 1e-4;
/// Next to the loudest that's kept: played, and still to be heard.
const PLAYED: f32 = 0.1;
const AUDIBLE: f32 = 0.01;
/// With the song standing still, so long (seconds) has to be played before
/// it's more than a knock on the guitar.
const MORE_THAN_A_KNOCK: f64 = 0.5;
/// What's kept of the quiet before and after (seconds).
const BEFORE: f64 = 0.25;
const AFTER: f64 = 1.0;
/// Nobody goes round a cycle, or loses sound, this often in the time that's kept.
const MOST_MARKS: usize = 65_536;

/// What to keep.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keeping {
    pub rate: u32,
    /// The device's inputs.
    pub channels: u16,
    /// Frames from what's played to what's heard of it, as in a [`Plan`].
    pub latency: i64,
    pub seconds: u32,
    /// Bytes: it goes less far back rather than over.
    pub most: usize,
}

impl Keeping {
    /// The most that one input can take, in bytes. Played sound takes about
    /// half of it.
    pub fn most_for(seconds: u32, rate: u32) -> u64 {
        crate::tape::bytes_a_second(rate, 1).saturating_mul(seconds.into())
    }
}

/// How much there is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Holding {
    pub seconds: f64,
    pub bytes: usize,
}

struct Lane {
    input: u16,
    peak: f32,
    packed: Box<[u8]>,
}

struct Chunk {
    from: i64,
    frames: usize,
    lanes: Vec<Lane>,
}

impl Chunk {
    fn end(&self) -> i64 {
        self.from + self.frames as i64
    }

    fn peak(&self, inputs: &[u16]) -> f32 {
        let mine = self.lanes.iter().filter(|l| inputs.contains(&l.input));
        mine.fold(0.0, |m, l| m.max(l.peak))
    }

    fn bytes(&self) -> usize {
        let each = self.lanes.iter();
        each.map(|l| l.packed.len() + size_of::<Lane>())
            .sum::<usize>()
            + size_of::<Chunk>()
    }
}

/// From here on, the sound of this place in the song (a mark moved to where
/// its sound is), or of none.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run {
    from: i64,
    to: i64,
    moving: bool,
}

struct Store {
    keeping: Keeping,
    /// The inputs that are armed.
    wanted: Vec<u16>,
    chunks: VecDeque<Arc<Chunk>>,
    bytes: usize,
    /// In frames of the sound: moved by the delay as they came.
    marks: VecDeque<Mark>,
    flaws: VecDeque<Flaw>,
    /// Where it didn't listen for a while.
    cuts: VecDeque<i64>,
    given: VecDeque<(i64, i64)>,
}

impl Store {
    fn add(&mut self, mut chunk: Chunk) {
        chunk.lanes.retain(|l| self.wanted.contains(&l.input));
        self.bytes += chunk.bytes();
        self.chunks.push_back(Arc::new(chunk));
        self.tidy();
    }

    /// Let go of what's too old, or more than there's room for.
    fn tidy(&mut self) {
        let end = self.chunks.back().map_or(0, |c| c.end());
        let long = i64::from(self.keeping.seconds) * i64::from(self.keeping.rate);
        while let Some(c) = self.chunks.front() {
            if end - c.end() < long && self.bytes <= self.keeping.most {
                break;
            }
            self.bytes -= c.bytes();
            self.chunks.pop_front();
        }
        let start = self.chunks.front().map_or(end, |c| c.from);
        // The last one before the start still says where the song is there.
        while self.marks.get(1).is_some_and(|m| m.frame <= start) {
            self.marks.pop_front();
        }
        self.flaws.retain(|f| f.from + f.frames > start);
        self.cuts.retain(|c| *c > start);
        self.given.retain(|g| g.1 > start);
    }

    /// Each time the song played, and each time it stood still, oldest first.
    fn runs(&self) -> Vec<Run> {
        let (Some(first), Some(last)) = (self.chunks.front(), self.chunks.back()) else {
            return Vec::new();
        };
        let (start, end) = (first.from, last.end());
        let mut turns: Vec<(i64, Option<bool>)> = (self.marks.iter())
            .map(|m| (m.frame, Some(m.did != Did::Stop)))
            .chain(self.cuts.iter().map(|c| (*c, None)))
            .collect();
        turns.sort_by_key(|t| t.0);
        let mut runs: Vec<Run> = Vec::new();
        let mut now = Run {
            from: start,
            to: end,
            moving: false,
        };
        for (at, moving) in turns {
            // The song may go on over a cut; the sound didn't.
            let (cut, moving) = (moving.is_none(), moving.unwrap_or(now.moving));
            if at <= start {
                now.moving = moving;
            } else if at < end && (cut || moving != now.moving) {
                runs.push(Run { to: at, ..now });
                now = Run {
                    from: at,
                    to: end,
                    moving,
                };
            }
        }
        runs.push(now);
        runs
    }

    /// The last thing played on these inputs that hasn't been given yet.
    fn find(&self, inputs: &[u16]) -> Option<Run> {
        let peaks: Vec<_> = (self.chunks.iter())
            .map(|c| (c.from, c.end(), c.peak(inputs)))
            .collect();
        let rate = f64::from(self.keeping.rate);
        let enough = (MORE_THAN_A_KNOCK * rate) as i64;
        let loudest = peaks.iter().fold(0.0f32, |m, p| m.max(p.2));
        self.runs().into_iter().rev().find_map(|mut run| {
            for g in &self.given {
                if g.0 < run.to && g.1 > run.from {
                    run.from = g.1.min(run.to);
                }
            }
            let within = |p: &&(i64, i64, f32)| p.0 < run.to && p.1 > run.from;
            let over = |by: f32| {
                let least = (loudest * by).max(NOTHING);
                peaks.iter().filter(within).filter(move |p| p.2 >= least)
            };
            let played = over(PLAYED).map(|p| p.1 - p.0).sum::<i64>();
            if played == 0 || (!run.moving && played < enough) {
                return None;
            }
            let (first, last) = (over(AUDIBLE).next()?, over(AUDIBLE).next_back()?);
            let some = Run {
                from: run.from.max(first.0 - (BEFORE * rate) as i64),
                to: run.to.min(last.1 + (AFTER * rate) as i64),
                ..run
            };
            (some.to > some.from).then_some(some)
        })
    }

    /// The engine can play a block where it was before it jumps to where it
    /// should start: that isn't a take of its own.
    fn settled(&self, mut run: Run) -> Run {
        let blink = i64::from(self.keeping.rate / 10);
        let jumps = self.marks.iter().filter(|m| m.did == Did::Go);
        for m in jumps.filter(|_| run.moving) {
            if m.frame > run.from && m.frame - run.from < blink && m.frame < run.to {
                run.from = m.frame;
            }
        }
        run
    }

    fn stretch(&self, run: Run, standing_at: i64) -> Stretch {
        let run = self.settled(run);
        let within = |from: i64, to: i64| from < run.to && to > run.from;
        let go = |pos| Mark {
            frame: 0,
            pos,
            did: Did::Go,
        };
        let mut marks = vec![go(standing_at.max(0))];
        if run.moving {
            let before = self.marks.iter().rfind(|m| m.frame <= run.from);
            marks.clear();
            marks.extend(before.map(|m| go(m.pos + (run.from - m.frame))));
            let inside = self.marks.iter();
            let inside = inside.filter(|m| m.frame > run.from && m.frame < run.to);
            marks.extend(inside.map(|m| Mark {
                frame: m.frame - run.from,
                ..*m
            }));
        }
        let flaws = self
            .flaws
            .iter()
            .filter(|f| within(f.from, f.from + f.frames));
        let flaws = flaws.map(|f| {
            let from = f.from.max(run.from);
            Flaw {
                from: from - run.from,
                frames: (f.from + f.frames).min(run.to) - from,
                ..*f
            }
        });
        let mut noted: Vec<_> = (marks.into_iter().map(Noted::Mark))
            .chain(flaws.map(Noted::Missing))
            .collect();
        noted.sort_by_key(Noted::frame);
        Stretch {
            rate: self.keeping.rate,
            run,
            noted: noted.into(),
            chunks: (self.chunks.iter())
                .filter(|c| within(c.from, c.end()))
                .cloned()
                .collect(),
        }
    }
}

/// Something that was played, on its way to being a recording.
pub struct Stretch {
    rate: u32,
    run: Run,
    noted: VecDeque<Noted>,
    chunks: Vec<Arc<Chunk>>,
}

impl Stretch {
    pub fn seconds(&self) -> f64 {
        (self.run.to - self.run.from) as f64 / f64::from(self.rate.max(1))
    }

    /// The song was playing: it goes back to where it was played.
    pub fn was_playing(&self) -> bool {
        self.run.moving
    }

    fn record(mut self, tape: Tape, inputs: &[u16]) -> Option<Recording> {
        tape.record(Window::ALL);
        let wide = inputs.len();
        let mut sound = Vec::new();
        let mut lane = Vec::new();
        let mut at = self.run.from;
        for c in &self.chunks {
            // Not heard between two chunks: silence of the same length.
            let mut hole = (c.from - at).max(0) as usize;
            while hole > 0 {
                let n = hole.min(CHUNK);
                sound.clear();
                sound.resize(n * wide, 0.0);
                if !tape.pour(&mut self.noted, &sound) {
                    return tape.finish();
                }
                (at, hole) = (at + n as i64, hole - n);
            }
            sound.clear();
            sound.resize(c.frames * wide, 0.0);
            for (k, input) in inputs.iter().enumerate() {
                let Some(l) = c.lanes.iter().find(|l| l.input == *input) else {
                    continue; // armed later than this
                };
                lane.clear();
                unpack(&l.packed, c.frames, &mut lane);
                for (to, v) in sound.iter_mut().skip(k).step_by(wide).zip(&lane) {
                    *to = *v as f32 / 8_388_608.0;
                }
            }
            let from = (at - c.from).max(0) as usize * wide;
            let to = ((self.run.to - c.from).max(0) as usize * wide).min(sound.len());
            let some = sound.get(from..to).unwrap_or(&[]);
            if !tape.pour(&mut self.noted, some) {
                return tape.finish();
            }
            at += (some.len() / wide) as i64;
        }
        tape.finish()
    }
}

struct Shared {
    hearing: Hearing,
    store: Mutex<Store>,
    stop: AtomicBool,
}

impl Shared {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Listening, and remembering. Dropped, it's all gone.
pub struct Kept {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Kept {
    pub fn start(keeping: Keeping) -> Result<Kept, String> {
        let rate = keeping.rate.clamp(1, 1_000_000);
        let keeping = Keeping {
            rate,
            channels: keeping.channels.clamp(1, 64),
            ..keeping
        };
        // A second: its thread only has to be woken, never waits for a disk.
        let (hearing, from) = Hearing::new(keeping.channels, rate as usize);
        let shared = Arc::new(Shared {
            hearing,
            store: Mutex::new(Store {
                keeping,
                wanted: Vec::new(),
                chunks: VecDeque::new(),
                bytes: 0,
                marks: VecDeque::new(),
                flaws: VecDeque::new(),
                cuts: VecDeque::new(),
                given: VecDeque::new(),
            }),
            stop: AtomicBool::new(false),
        });
        let packer = Packer {
            shared: shared.clone(),
            from,
            holes: VecDeque::new(),
            taken: 0,
            open: Vec::new(),
        };
        let thread = std::thread::Builder::new()
            .name("kept sound".into())
            .spawn(move || packer.run())
            .map_err(|e| format!("Couldn't keep what's played: {e}."))?;
        Ok(Kept {
            shared,
            thread: Some(thread),
        })
    }

    /// Audio thread: as [`Tape::rt_block`].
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
        // SAFETY: the caller's promise is the same.
        unsafe { self.shared.hearing.rt_block(input, channels, frames, was) }
    }

    /// These inputs are armed now. What the others had is gone at once.
    pub fn want(&self, inputs: &[u16]) {
        let mut s = self.shared.store();
        if s.wanted == inputs {
            return;
        }
        s.wanted = inputs.to_vec();
        for c in std::mem::take(&mut s.chunks) {
            let lanes = c.lanes.iter().filter(|l| inputs.contains(&l.input));
            let kept = Chunk {
                lanes: lanes
                    .map(|l| Lane {
                        packed: l.packed.clone(),
                        ..*l
                    })
                    .collect(),
                ..*c
            };
            s.chunks.push_back(if kept.lanes.len() == c.lanes.len() {
                c
            } else {
                Arc::new(kept)
            });
        }
        s.bytes = s.chunks.iter().map(|c| c.bytes()).sum();
    }

    /// The delay, how far back and how much changed; not the rate or the inputs.
    pub fn keep(&self, new: Keeping) {
        let mut s = self.shared.store();
        s.keeping = Keeping {
            rate: s.keeping.rate,
            channels: s.keeping.channels,
            ..new
        };
        s.tidy();
    }

    /// It didn't listen for a while up to now (a recording did).
    pub fn cut(&self) {
        let at = self.shared.hearing.heard.load(Ordering::Acquire);
        self.shared.store().cuts.push_back(at);
    }

    pub fn holding(&self) -> Holding {
        let s = self.shared.store();
        let ends = s.chunks.front().zip(s.chunks.back());
        let frames = ends.map_or(0, |(a, b)| b.end() - a.from);
        Holding {
            seconds: frames as f64 / f64::from(s.keeping.rate),
            bytes: s.bytes,
        }
    }

    /// The last thing played on these inputs that hasn't been given yet, and
    /// where it goes if the song stood still.
    pub fn find(&self, inputs: &[u16], standing_at: i64) -> Option<Stretch> {
        let s = self.shared.store();
        let run = s.find(inputs)?;
        Some(s.stretch(run, standing_at))
    }

    /// Record it, on a thread of its own, onto the plan's tracks, whose
    /// [`Hears`] are the device's inputs. Once it's on the disk it isn't
    /// found again; if that fails it still is.
    pub fn give(
        &self,
        stretch: Stretch,
        mut plan: Plan,
    ) -> Result<JoinHandle<Option<Recording>>, String> {
        let mut inputs: Vec<u16> = Vec::new();
        for t in &mut plan.tracks {
            let theirs: Vec<u16> =
                (t.hears.first..t.hears.first.saturating_add(t.hears.channels)).collect();
            let there = inputs
                .windows(theirs.len().max(1))
                .position(|w| w == theirs);
            let first = there.unwrap_or_else(|| {
                inputs.extend(&theirs);
                inputs.len() - theirs.len()
            });
            t.hears = Hears {
                first: u16::try_from(first).unwrap_or(u16::MAX),
                ..t.hears
            };
        }
        plan.channels = u16::try_from(inputs.len()).unwrap_or(u16::MAX);
        plan.rate = stretch.rate;
        // Its marks are where its sound is already.
        (plan.latency, plan.input_latency) = (0, 0);
        let tape = Tape::start(plan)?;
        let shared = self.shared.clone();
        let run = stretch.run;
        std::thread::Builder::new()
            .name("giving back".into())
            .spawn(move || {
                let r = stretch.record(tape, &inputs)?;
                if r.problem.is_none() {
                    shared.store().given.push_back((run.from, run.to));
                }
                Some(r)
            })
            .map_err(|e| format!("Couldn't write what was played: {e}."))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
        // A recording under way holds its own part.
        self.shared.store().chunks.clear();
    }
}

/// Empties the ring, and packs what's wanted.
struct Packer {
    shared: Arc<Shared>,
    from: FromEar,
    holes: VecDeque<(i64, u64)>,
    taken: i64,
    /// The chunk being filled, a lane for each input that's wanted.
    open: Vec<(u16, f32, Vec<i32>)>,
}

impl Packer {
    fn run(mut self) {
        while !self.shared.stop.load(Ordering::Acquire) {
            self.empty();
            std::thread::park_timeout(LOOK);
        }
    }

    fn empty(&mut self) {
        let channels = self.shared.hearing.channels;
        // The sound first, then the notes, as the tape's writer does.
        let mut ready = self.from.sound.slots() / channels;
        {
            let mut s = self.shared.store();
            let late = s.keeping.latency;
            while let Ok(n) = self.from.noted.pop() {
                match n {
                    Noted::Mark(m) => s.marks.push_back(Mark {
                        frame: m.frame + late,
                        ..m
                    }),
                    Noted::Lost { frame, frames } => {
                        self.holes.push_back((frame, frames));
                        s.flaws.push_back(Flaw {
                            what: Fault::Gap,
                            from: frame,
                            frames: i64::try_from(frames).unwrap_or(i64::MAX),
                        });
                    }
                    Noted::Missing(f) => s.flaws.push_back(f),
                }
            }
            let too_many = s.marks.len().saturating_sub(MOST_MARKS);
            s.marks.drain(..too_many);
            let too_many = s.flaws.len().saturating_sub(MOST_MARKS);
            s.flaws.drain(..too_many);
            let same = |open: &[(u16, f32, Vec<i32>)]| {
                open.iter().map(|o| o.0).eq(s.wanted.iter().copied())
            };
            if !same(&self.open) {
                let wanted = s.wanted.clone();
                drop(s);
                self.close();
                self.open = wanted
                    .into_iter()
                    .map(|w| (w, 0.0, Vec::with_capacity(CHUNK)))
                    .collect();
            }
        }
        while ready > 0 {
            if let Some((at, frames)) = self.holes.front().copied().filter(|h| h.0 <= self.taken) {
                self.holes.pop_front();
                self.close();
                self.taken = at.saturating_add_unsigned(frames);
                continue;
            }
            let hole = self
                .holes
                .front()
                .map_or(usize::MAX, |h| (h.0 - self.taken) as usize);
            let full = self.open.first().map_or(0, |o| o.2.len());
            let n = ready.min(hole).min(CHUNK - full.min(CHUNK - 1));
            let Ok(chunk) = self.from.sound.read_chunk(n * channels) else {
                return;
            };
            let (a, b) = chunk.as_slices();
            for (input, peak, lane) in &mut self.open {
                for part in [a, b] {
                    for v in part.iter().skip(usize::from(*input)).step_by(channels) {
                        *peak = peak.max(v.abs()); // what isn't a number isn't loud
                        lane.push(to_24(*v));
                    }
                }
                // An input the device doesn't have (any more).
                lane.resize(full + n, 0);
            }
            chunk.commit_all();
            self.taken += n as i64;
            ready -= n;
            if full + n >= CHUNK {
                self.close();
            }
        }
    }

    /// Pack the chunk as far as it is.
    fn close(&mut self) {
        let frames = self.open.first().map_or(0, |o| o.2.len());
        if frames == 0 {
            return;
        }
        let lanes = self.open.iter_mut().map(|(input, peak, lane)| {
            let packed = pack(lane);
            lane.clear();
            Lane {
                input: *input,
                peak: std::mem::take(peak),
                packed,
            }
        });
        let chunk = Chunk {
            from: self.taken - frames as i64,
            frames,
            lanes: lanes.collect(),
        };
        self.shared.store().add(chunk);
    }
}

#[cfg(test)]
mod tests;
