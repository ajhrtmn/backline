//! Finds time the device lost, from a wall clock that may only tell whole
//! milliseconds.
//!
//! While sound is steady, the wall clock and the sound move on together. If
//! the page was late the device played silence instead, and the sound stays
//! behind for good. So: the smallest distance between the two in each half
//! second, and whether it has grown since the half second before.

/// Smaller growth than this is the clock's own roughness.
const ROUGH_MS: f64 = 4.0;
const WINDOW_MS: f64 = 500.0;
/// A device may shift a little in its first second; that's no dropout. And the
/// half second after it, to compare with.
const SETTLE_MS: f64 = 1_500.0;

pub struct Clock {
    rate: f64,
    start: Option<f64>,
    sound_ms: f64,
    last: f64,
    smallest: f64,
    before: Option<f64>,
    window_ms: f64,
    lost_ms: f64,
    gaps: u32,
    longest_ms: f64,
    allowed_ms: f64,
    late: u32,
    resting: bool,
}

impl Clock {
    pub fn new(rate: f64) -> Self {
        Clock {
            rate: if rate.is_finite() {
                rate.clamp(8_000.0, 192_000.0)
            } else {
                48_000.0
            },
            start: None,
            sound_ms: 0.0,
            last: 0.0,
            smallest: f64::MAX,
            before: None,
            window_ms: 0.0,
            lost_ms: 0.0,
            gaps: 0,
            longest_ms: 0.0,
            allowed_ms: f64::MAX,
            late: 0,
            resting: false,
        }
    }

    /// The sound is about to stop on purpose: nothing counts until `restart`.
    pub fn rest(&mut self) {
        self.resting = true;
    }

    /// Forget where we were, not what was counted: after a rest.
    pub fn restart(&mut self) {
        self.resting = false;
        self.start = None;
    }

    /// Start counting from nothing.
    pub fn clear(&mut self) {
        let allowed = self.allowed_ms;
        *self = Clock::new(self.rate);
        self.allowed_ms = allowed;
    }

    /// Pauses between two blocks longer than this count as late.
    pub fn allow(&mut self, ms: f64) {
        if ms > 0.0 {
            self.allowed_ms = ms;
        }
    }

    /// A block of `frames` is about to be made, at `wall_ms`. Audio thread.
    pub fn tick(&mut self, wall_ms: f64, frames: usize) {
        if self.resting || !(wall_ms.is_finite() && wall_ms.abs() < 1e15) || frames > 1 << 20 {
            return;
        }
        let start = match self.start {
            Some(s) if wall_ms >= self.last => s,
            // The first block, or the machine's clock was set back.
            _ => {
                self.start = Some(wall_ms);
                self.last = wall_ms;
                self.sound_ms = 0.0;
                self.before = None;
                self.smallest = f64::MAX;
                self.window_ms = 0.0;
                wall_ms
            }
        };
        let pause = wall_ms - self.last;
        self.last = wall_ms;
        self.longest_ms = self.longest_ms.max(pause);
        if pause > self.allowed_ms {
            self.late += 1;
        }
        self.smallest = self.smallest.min(wall_ms - start - self.sound_ms);
        let ms = frames as f64 / self.rate * 1000.0;
        self.sound_ms += ms;
        self.window_ms += ms;
        if self.window_ms >= WINDOW_MS {
            if let Some(before) = self.before {
                let grown = self.smallest - before;
                if grown >= ROUGH_MS {
                    self.lost_ms += grown;
                    self.gaps += 1;
                }
            }
            self.before = (self.sound_ms >= SETTLE_MS).then_some(self.smallest);
            self.smallest = f64::MAX;
            self.window_ms = 0.0;
        }
    }

    pub fn lost_ms(&self) -> f64 {
        self.lost_ms
    }
    /// Half seconds in which time was lost.
    pub fn gaps(&self) -> u32 {
        self.gaps
    }
    pub fn longest_ms(&self) -> f64 {
        self.longest_ms
    }
    pub fn late(&self) -> u32 {
        self.late
    }
}
