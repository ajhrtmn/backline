//! The audio thread's half of everything that listens: [`crate::Tape`], which
//! writes to the disk, and [`crate::Kept`], which only remembers.
//!
//! [`Hearing::rt_block`] copies each block of input into a ring made
//! beforehand, and notes where the song was when that changes otherwise than
//! by going on. It never waits, allocates or fails. Whoever has the
//! [`FromEar`] half empties it on a thread of its own.

use crate::passes::{Did, Mark};
use bl_assets::flaws::Flaw;
use std::cell::UnsafeCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};

pub(crate) const MARKS: usize = 4_096;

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
pub(crate) enum Noted {
    Mark(Mark),
    Lost {
        frame: i64,
        frames: u64,
    },
    /// Kept sound only: something was missing when it was heard.
    Missing(Flaw),
}

impl Noted {
    pub fn frame(&self) -> i64 {
        match self {
            Noted::Mark(m) => m.frame,
            Noted::Lost { frame, .. } => *frame,
            Noted::Missing(f) => f.from,
        }
    }
}

/// What the audio thread hands its blocks to.
pub(crate) struct Hearing {
    /// Audio thread only, one caller at a time (`busy`).
    ear: UnsafeCell<Ear>,
    busy: AtomicBool,
    pub channels: usize,
    /// Frames handed over, and how many of them the marks cover.
    pub heard: AtomicI64,
    pub settled: AtomicI64,
    /// Frames there was no room for.
    pub lost: AtomicU64,
}

/// The other end of the two rings.
pub(crate) struct FromEar {
    /// Whole frames, their channels side by side.
    pub sound: rtrb::Consumer<f32>,
    pub noted: rtrb::Consumer<Noted>,
}

// SAFETY: the `UnsafeCell` is touched only in `rt_block`, by one caller at a
// time (`busy`); the rest is atomic.
unsafe impl Sync for Hearing {}
unsafe impl Send for Hearing {}

impl Hearing {
    /// With room for so many frames until somebody comes for them.
    pub fn new(channels: u16, frames: usize) -> (Hearing, FromEar) {
        let channels = usize::from(channels.max(1));
        let (sound, from_ear) = ring(frames * channels);
        let (marks, noted) = rtrb::RingBuffer::new(MARKS);
        let ear = Ear {
            sound,
            marks,
            frames: 0,
            open: None,
            was: Heard::default(),
            moving: false,
            lost: 0,
            unsaid: false,
        };
        let hearing = Hearing {
            ear: UnsafeCell::new(ear),
            busy: AtomicBool::new(false),
            channels,
            heard: AtomicI64::new(0),
            settled: AtomicI64::new(0),
            lost: AtomicU64::new(0),
        };
        (
            hearing,
            FromEar {
                sound: from_ear,
                noted,
            },
        )
    }

    /// Audio thread: a block of input, and where the engine was after the
    /// block before it.
    ///
    /// # Safety
    /// `input` holds `channels` pointers, each null or to `frames` samples.
    #[cfg_attr(feature = "rtsan", rtsan_standalone::nonblocking)]
    pub unsafe fn rt_block(
        &self,
        input: *const *const f32,
        channels: usize,
        frames: usize,
        was: Heard,
    ) {
        if self.busy.swap(true, Ordering::Acquire) {
            return;
        }
        // SAFETY: `busy` lets one caller in at a time.
        let ear = unsafe { &mut *self.ear.get() };
        ear.follow(was);
        self.settled.store(ear.frames, Ordering::Release);
        // SAFETY: as promised by the caller.
        unsafe { ear.take(input, channels, frames, self.channels) };
        self.lost.fetch_add(ear.note_lost(), Ordering::Relaxed);
        self.heard.store(ear.frames, Ordering::Release);
        self.busy.store(false, Ordering::Release);
    }

    /// Room for so many more samples.
    #[cfg(test)]
    pub fn room(&self) -> usize {
        while self.busy.swap(true, Ordering::Acquire) {}
        // SAFETY: `busy` lets one caller in at a time.
        let room = unsafe { &*self.ear.get() }.sound.slots();
        self.busy.store(false, Ordering::Release);
        room
    }

    /// Instead of an input, never beside one, and on any thread but the audio
    /// thread: whole frames that were heard before, and what's known of them,
    /// in order. How many frames there was room for.
    pub fn pour(&self, noted: &mut VecDeque<Noted>, sound: &[f32]) -> usize {
        if self.busy.swap(true, Ordering::Acquire) {
            return 0;
        }
        // SAFETY: `busy` lets one caller in at a time.
        let ear = unsafe { &mut *self.ear.get() };
        let mut n = (sound.len() / self.channels).min(ear.sound.slots() / self.channels);
        while let Some(next) = noted.front().map(|x| x.frame() - ear.frames) {
            if next >= n as i64 {
                break;
            }
            if noted.front().is_some_and(|x| ear.marks.push(*x).is_err()) {
                // As far as the first that doesn't fit.
                n = next.max(0) as usize;
                break;
            }
            noted.pop_front();
        }
        let some = sound.get(..n * self.channels).unwrap_or(&[]);
        if let Ok(chunk) = ear.sound.write_chunk_uninit(some.len()) {
            chunk.fill_from_iter(some.iter().copied());
        }
        ear.frames += n as i64;
        self.settled.store(ear.frames, Ordering::Release);
        self.heard.store(ear.frames, Ordering::Release);
        self.busy.store(false, Ordering::Release);
        n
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
