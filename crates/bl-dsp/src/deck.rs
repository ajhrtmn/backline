//! Compare by ear (ADR-0015, point 7): a deck that plays one of two renders
//! of a song, or what's different between them, in place of the song itself
//! and from the very same frame.
//!
//! A [`Reel`] holds a render's sound around the playhead, in memory that's
//! made once. Another thread fills it ([`Reel::fill`]); the audio thread only
//! reads. A piece that's being replaced is seen to be (its number is looked
//! at before and after), so neither ever waits for the other.
//!
//! [`Player::render`] never allocates, locks or waits. What you hear is a sum
//! of the song and the reels, each with a weight, and only the weights move
//! when you switch: however fast that's done, there's no step in the sound.

use std::sync::atomic::{fence, AtomicI64, AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;

/// Frames in one piece of a reel.
pub const PIECE: usize = 1 << 15;
/// Pieces a reel holds: 16 s at 48 kHz.
pub const PIECES: usize = 24;
/// Frames a switch takes.
const FADE: u32 = 256;
/// Frames over which a jump of the playhead is made good.
const MEND: u32 = 128;
/// Frames worked out at a time.
const STEP: usize = 64;
/// How much of the way a new gain is gone in every [`STEP`]: a loudness that
/// was measured again is no jump.
const GLIDE: f32 = 0.004;
/// The latest a song can be: a minute, at any rate there is.
const MOST_LATE: i64 = 60 * 768_000;
const NONE: i64 = -1;

/// What's heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[repr(u8)]
pub enum Hear {
    /// The song itself.
    #[default]
    Song,
    A,
    B,
    /// A without B: silence where nothing changed.
    Difference,
}

impl Hear {
    fn of(n: u8) -> Hear {
        match n {
            1 => Hear::A,
            2 => Hear::B,
            3 => Hear::Difference,
            _ => Hear::Song,
        }
    }
}

/// What came out last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Heard {
    /// The song: nothing else was asked for, or it isn't rendered here yet.
    #[default]
    Song,
    /// What was asked for.
    It,
    /// Nothing: it's rendered here, and on its way into memory.
    Nothing,
}

struct Piece {
    /// Which one it is, or [`NONE`].
    number: AtomicI64,
    /// Left and right in turn, as bits.
    frames: Box<[AtomicU32]>,
}

/// One render's sound around the playhead.
pub struct Reel {
    /// Made when the first piece is put in.
    pieces: OnceLock<Box<[Piece]>>,
    /// The frames that are rendered. Past `end` the song is over: silence.
    from: AtomicI64,
    until: AtomicI64,
    end: AtomicI64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    Done,
    /// It's rendered, but not in memory yet.
    Soon,
    No,
}

impl Default for Reel {
    fn default() -> Self {
        Reel {
            pieces: OnceLock::new(),
            from: AtomicI64::new(0),
            until: AtomicI64::new(0),
            end: AtomicI64::new(i64::MAX),
        }
    }
}

impl Reel {
    /// Another render, or none: nothing of the last one is heard again.
    pub fn clear(&self) {
        self.until.store(0, Ordering::Release);
        self.end.store(i64::MAX, Ordering::Release);
        self.from.store(0, Ordering::Release);
        for p in self.pieces() {
            p.number.store(NONE, Ordering::Release);
        }
    }

    fn pieces(&self) -> &[Piece] {
        self.pieces.get().map_or(&[], |p| p)
    }

    /// What of it is rendered: these frames, and where the song is over if
    /// that's known.
    pub fn rendered(&self, from: i64, until: i64, end: Option<i64>) {
        self.from.store(from, Ordering::Release);
        self.end.store(end.unwrap_or(i64::MAX), Ordering::Release);
        self.until.store(until, Ordering::Release);
    }

    /// The pieces it holds. One thread at a time may ask and [`Self::fill`].
    pub fn holds(&self, piece: i64) -> bool {
        let is = |p: &Piece| p.number.load(Ordering::Acquire) == piece;
        self.pieces().iter().any(is)
    }

    /// Put a piece in, in place of one that isn't in `keep`. `frames`: left
    /// and right in turn; what's missing is silence. False if there's no
    /// room.
    pub fn fill(&self, piece: i64, frames: &[f32], keep: &[i64]) -> bool {
        let free = |p: &&Piece| {
            let n = p.number.load(Ordering::Acquire);
            n == piece || n == NONE || !keep.contains(&n)
        };
        // One that's empty before one that's of use to nobody now.
        let empty = |p: &&Piece| p.number.load(Ordering::Acquire) == NONE;
        let same = |p: &&Piece| p.number.load(Ordering::Acquire) == piece;
        let empty_one = |_| Piece {
            number: AtomicI64::new(NONE),
            frames: (0..PIECE * 2).map(|_| AtomicU32::new(0)).collect(),
        };
        let made = || (0..PIECES).map(empty_one).collect();
        let mut all = self.pieces.get_or_init(made).iter();
        let place = (all.clone().find(same))
            .or_else(|| all.clone().find(empty))
            .or_else(|| all.find(free));
        let Some(p) = place else { return false };
        p.number.store(NONE, Ordering::Release);
        fence(Ordering::SeqCst);
        let given = frames.iter().copied().chain(std::iter::repeat(0.0));
        for (to, x) in p.frames.iter().zip(given) {
            let x = if x.is_finite() { x } else { 0.0 };
            to.store(x.to_bits(), Ordering::Relaxed);
        }
        p.number.store(piece, Ordering::Release);
        true
    }

    /// Audio thread: the frames from `at` on.
    fn read(&self, at: i64, l: &mut [f32], r: &mut [f32]) -> Read {
        let n = l.len().min(r.len());
        let last = at.saturating_add(n as i64);
        let until = self.until.load(Ordering::Acquire);
        let end = self.end.load(Ordering::Acquire);
        let from = self.from.load(Ordering::Acquire);
        if at.max(0) < from || (last > until && until < end) {
            return Read::No;
        }
        // A song that comes out late (its plugins' delay) begins with nothing.
        let mut i = usize::try_from(-at).map_or(0, |before| before.min(n));
        l[..i].fill(0.0);
        r[..i].fill(0.0);
        while i < n {
            let frame = at + i as i64;
            if frame >= end {
                l[i..n].fill(0.0);
                r[i..n].fill(0.0);
                break;
            }
            let number = frame.div_euclid(PIECE as i64);
            let skip = frame.rem_euclid(PIECE as i64) as usize;
            let of = |p: &&Piece| p.number.load(Ordering::Acquire) == number;
            let Some(p) = self.pieces().iter().find(of) else {
                return Read::Soon;
            };
            let to_end = usize::try_from(end - frame).unwrap_or(usize::MAX);
            let many = (n - i).min(PIECE - skip).min(to_end);
            let frames = p.frames[skip * 2..(skip + many) * 2].as_chunks::<2>().0;
            for ((l, r), f) in l[i..].iter_mut().zip(&mut r[i..]).zip(frames) {
                *l = f32::from_bits(f[0].load(Ordering::Relaxed));
                *r = f32::from_bits(f[1].load(Ordering::Relaxed));
            }
            // Replaced while it was read?
            fence(Ordering::Acquire);
            if p.number.load(Ordering::Relaxed) != number {
                return Read::Soon;
            }
            i += many;
        }
        Read::Done
    }
}

/// Which renders are played: the whole song's, or those of the part around
/// the playhead, made first. A and B always from the same kind, so that what
/// a plugin still held of the sound before is the same in both.
pub const WHOLE: usize = 0;
pub const PART: usize = 1;

/// The two sides, each as a whole and in part, and what's asked for.
pub struct Deck {
    /// `[WHOLE or PART][A or B]`.
    pub reels: [[Reel; 2]; 2],
    hear: AtomicU8,
    /// Linear, f32 bits: what makes A and B as loud as each other.
    gains: [AtomicU32; 2],
    heard: AtomicU8,
    /// The song's frame that was played last, or -1 while it's stopped.
    at: AtomicI64,
}

impl Default for Deck {
    fn default() -> Self {
        Deck {
            reels: Default::default(),
            hear: AtomicU8::new(0),
            gains: [1f32.to_bits(), 1f32.to_bits()].map(AtomicU32::new),
            heard: AtomicU8::new(0),
            at: AtomicI64::new(NONE),
        }
    }
}

impl Deck {
    pub fn hear(&self, what: Hear) {
        self.hear.store(what as u8, Ordering::Release);
    }

    pub fn asked(&self) -> Hear {
        Hear::of(self.hear.load(Ordering::Acquire))
    }

    /// Linear, for A and for B. The difference is never matched: a change of
    /// level is a change.
    pub fn set_gains(&self, gains: [f32; 2]) {
        for (to, g) in self.gains.iter().zip(gains) {
            let g = if g.is_finite() {
                g.clamp(0.0, 4.0)
            } else {
                1.0
            };
            to.store(g.to_bits(), Ordering::Release);
        }
    }

    pub fn heard(&self) -> Heard {
        match self.heard.load(Ordering::Acquire) {
            1 => Heard::It,
            2 => Heard::Nothing,
            _ => Heard::Song,
        }
    }

    /// The song's frame that was played last, if it's playing.
    pub fn at(&self) -> Option<i64> {
        Some(self.at.load(Ordering::Acquire)).filter(|&a| a >= 0)
    }
}

/// The song, then the reels in order: whole A, whole B, part A, part B.
type Weights = [f32; 5];
const SONG: Weights = [1.0, 0.0, 0.0, 0.0, 0.0];

/// The audio thread's own.
pub struct Player {
    now: Weights,
    goal: Weights,
    /// Frames until `now` is `goal`.
    left: u32,
    gains: [f32; 2],
    /// The frame that comes next if nobody moves the playhead.
    next: Option<i64>,
    /// What the reels gave last, and what's still added after a jump.
    last: [f32; 2],
    mend: [f32; 2],
    mending: u32,
}

impl Default for Player {
    fn default() -> Self {
        Player {
            now: SONG,
            goal: SONG,
            left: 0,
            gains: [1.0; 2],
            next: None,
            last: [0.0; 2],
            mend: [0.0; 2],
            mending: 0,
        }
    }
}

impl Player {
    /// Put this block's sound in place of the song's in `left` and `right`.
    /// `song` is the song's place in frames, or `None` while it's stopped.
    pub fn render(
        &mut self,
        deck: &Deck,
        left: &mut [f32],
        mut right: Option<&mut [f32]>,
        song: Option<i64>,
    ) {
        let n = left
            .len()
            .min(right.as_ref().map_or(usize::MAX, |r| r.len()));
        let song = song.filter(|&s| (-MOST_LATE..i64::MAX / 2).contains(&s));
        let hear = deck.asked();
        // As ever: nothing to do.
        let idle = self.now == SONG && self.goal == SONG && self.mending == 0;
        if n == 0 || (idle && hear == Hear::Song) {
            self.next = song.map(|s| s + n as i64);
            self.last = [0.0; 2];
            deck.heard.store(0, Ordering::Release);
            deck.at
                .store(song.map_or(NONE, |s| s.max(0)), Ordering::Release);
            return;
        }
        let mut heard = Heard::Song;
        for i in (0..n).step_by(STEP) {
            let many = (n - i).min(STEP);
            let l = &mut left[i..i + many];
            let r = right.as_mut().map(|r| &mut r[i..i + many]);
            heard = self.step(deck, hear, l, r, song.map(|s| s + i as i64));
        }
        let code = match heard {
            Heard::Song => 0,
            Heard::It => 1,
            Heard::Nothing => 2,
        };
        deck.heard.store(code, Ordering::Release);
        deck.at
            .store(song.map_or(NONE, |s| s.max(0)), Ordering::Release);
    }

    fn step(
        &mut self,
        deck: &Deck,
        hear: Hear,
        left: &mut [f32],
        mut right: Option<&mut [f32]>,
        song: Option<i64>,
    ) -> Heard {
        let n = left.len();
        // Moved, or started: what's new begins at once, at its full level.
        let jumped = song.is_some() && song != self.next;
        // Once it's stopped, what still sounds goes on for its fade.
        let at = song.or(self.next).unwrap_or(0);
        let mut sound = [[[0.0f32; STEP]; 2]; 4];
        let mut there = [Read::No; 4];
        let wants = hear != Hear::Song && song.is_some();
        for (k, reel) in deck.reels.iter().flatten().enumerate() {
            if wants || (self.now[k + 1] != 0.0 && !jumped) {
                let [l, r] = &mut sound[k];
                there[k] = reel.read(at, &mut l[..n], &mut r[..n]);
            }
        }
        let both = |kind: usize, what: Read| (0..2).all(|s| there[kind * 2 + s] == what);
        let here = |kind: usize| (0..2).all(|s| there[kind * 2 + s] != Read::No);
        let goal_gains = [0, 1].map(|s| f32::from_bits(deck.gains[s].load(Ordering::Acquire)));
        let silent = self.now[1..].iter().all(|w| *w == 0.0);
        for (g, to) in self.gains.iter_mut().zip(goal_gains) {
            let far = to - *g;
            // At the end of the way it's exactly there.
            *g = if silent || jumped || far.abs() < 1e-4 {
                to
            } else {
                *g + far * GLIDE
            };
        }
        let alone = match hear {
            Hear::A => Some(0),
            Hear::B => Some(1),
            _ => None,
        };
        let (goal, heard) = if !wants {
            (SONG, Heard::Song)
        } else if let Some(kind) = [WHOLE, PART].into_iter().find(|&k| both(k, Read::Done)) {
            let mut w = [0.0; 5];
            let (a, b) = match hear {
                Hear::A => (self.gains[0], 0.0),
                Hear::B => (0.0, self.gains[1]),
                _ => (1.0, -1.0),
            };
            (w[1 + kind * 2], w[2 + kind * 2]) = (a, b);
            (w, Heard::It)
        } else if let Some((k, g)) = alone.and_then(|s| {
            let kind = (0..2).find(|k| there[k * 2 + s] == Read::Done)?;
            Some((kind * 2 + s, self.gains[s]))
        }) {
            // The other one is being rendered again: this one plays on.
            let mut w = [0.0; 5];
            w[1 + k] = g;
            (w, Heard::It)
        } else if here(WHOLE) || here(PART) {
            ([0.0; 5], Heard::Nothing)
        } else {
            (SONG, Heard::Song)
        };
        if goal != self.goal {
            self.goal = goal;
            self.left = FADE;
        }
        let mut cut = jumped;
        if jumped {
            (self.now, self.left) = (goal, 0);
        }
        // One that's gone can't fade.
        for k in 0..4 {
            if self.now[k + 1] != 0.0 && there[k] != Read::Done {
                self.now[k + 1] = 0.0;
                cut = true;
            }
        }
        for i in 0..n {
            let mut out = [0.0f32; 2];
            for (k, s) in sound.iter().enumerate() {
                let w = self.now[k + 1];
                if w != 0.0 {
                    out[0] += w * s[0][i];
                    out[1] += w * s[1][i];
                }
            }
            if i == 0 && cut {
                // From where the sound was, not from where it is now.
                for c in 0..2 {
                    self.mend[c] = self.last[c] - out[c];
                }
                self.mending = if self.mend == [0.0; 2] { 0 } else { MEND };
            }
            if self.mending > 0 {
                let g = self.mending as f32 / MEND as f32;
                for c in 0..2 {
                    out[c] += self.mend[c] * g;
                }
                self.mending -= 1;
            }
            self.last = out;
            let live = self.now[0];
            match &mut right {
                Some(r) => {
                    left[i] = left[i] * live + out[0];
                    r[i] = r[i] * live + out[1];
                }
                None => left[i] = left[i] * live + 0.5 * (out[0] + out[1]),
            }
            if self.left > 0 {
                let part = 1.0 / self.left as f32;
                self.left -= 1;
                for (w, to) in self.now.iter_mut().zip(self.goal) {
                    *w = if self.left == 0 {
                        to
                    } else {
                        *w + (to - *w) * part
                    };
                }
            }
        }
        let going = song.is_some() || self.now[1..].iter().any(|w| *w != 0.0);
        self.next = going.then(|| at + n as i64);
        heard
    }
}

#[cfg(test)]
mod tests;
