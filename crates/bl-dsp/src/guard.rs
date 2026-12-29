//! The guard for ears and speakers, and the listening level: the last things
//! before the device (alpha piece 2).
//!
//! [`Guard`] lets sound through untouched, to the bit, until a sample is past
//! its ceiling or isn't a number. Then nothing of that sample or what follows
//! is heard: what was heard last fades out over [`FADE_S`], and it stays quiet
//! until the sound has been fine for a while, when it fades in again. The same
//! at any block size.
//!
//! [`Listening`] turns down what you hear and nothing else.
//!
//! Real-time safe: neither ever allocates, also not when made.

/// The loudest a mix may be at the device: +18 dB over full scale. A device
/// clips at 0; music never comes near this, a plugin gone wrong goes past it
/// at once.
pub const DEVICE_CEILING: f32 = 8.0;
/// On one strip, before its fader: +60 dB. A track may be hot and turned down
/// after; this isn't sound any more.
pub const STRIP_CEILING: f32 = 1_000.0;

/// What was heard last goes to nothing in this long, in seconds.
pub const FADE_S: f64 = 0.003;
/// It has to be fine for this long before it's heard again. Twice as long each
/// time it goes wrong again soon, up to [`LONGEST_WAIT_S`].
const WAIT_S: f64 = 0.1;
const LONGEST_WAIT_S: f64 = 3.2;
/// "Soon": within this long of being heard again.
const SOON_S: f64 = 2.0;
/// Coming back.
const BACK_S: f64 = 0.02;
/// Channels it fades; any past these are cut.
pub const CHANNELS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Open,
    /// Frames of the fade still to come.
    Closing(u32),
    /// Frames that were fine since the last that wasn't.
    Shut(u32),
    /// Frames of the way back that are done.
    Opening(u32),
}

/// See the module.
pub struct Guard {
    ceiling: f32,
    fade: u32,
    back: u32,
    first_wait: u32,
    longest_wait: u32,
    wait: u32,
    soon: u32,
    /// Frames since it opened again, up to `soon`.
    open_for: u32,
    state: State,
    last: [f32; CHANNELS],
}

fn frames(seconds: f64, rate: f64) -> u32 {
    ((seconds * f64::from(crate::clamp_rate(rate))) as u32).max(1)
}

/// The shortest of the channels.
fn length(ch: &[&mut [f32]]) -> usize {
    ch.iter().map(|c| c.len()).min().unwrap_or(0)
}

impl Guard {
    pub fn new(rate: f64, ceiling: f32) -> Guard {
        let first_wait = frames(WAIT_S, rate);
        let soon = frames(SOON_S, rate);
        Guard {
            ceiling,
            fade: frames(FADE_S, rate),
            back: frames(BACK_S, rate),
            first_wait,
            longest_wait: frames(LONGEST_WAIT_S, rate),
            wait: first_wait,
            soon,
            open_for: soon,
            state: State::Open,
            last: [0.0; CHANNELS],
        }
    }

    /// Whether it keeps something from being heard.
    pub fn is_shut(&self) -> bool {
        matches!(self.state, State::Closing(_) | State::Shut(_))
    }

    /// One block, in place. True if it shut in it.
    pub fn process(&mut self, ch: &mut [&mut [f32]]) -> bool {
        let n = length(ch);
        if n == 0 {
            return false;
        }
        let ceiling = self.ceiling;
        // Not a number fails this too. Without a way out, so it's worked out
        // many at once.
        let fine = |x: &f32| x.abs() <= ceiling;
        if self.state == State::Open
            && ch
                .iter()
                .all(|c| c[..n].iter().fold(true, |all, x| all & fine(x)))
        {
            for (last, c) in self.last.iter_mut().zip(ch.iter()) {
                *last = c[n - 1];
            }
            let n = u32::try_from(n).unwrap_or(u32::MAX);
            self.open_for = self.open_for.saturating_add(n).min(self.soon);
            return false;
        }
        let mut shut = false;
        for i in 0..n {
            let fine = ch.iter().all(|c| fine(&c[i]));
            if !fine && matches!(self.state, State::Open | State::Opening(_)) {
                shut = true;
                let again = self.open_for < self.soon;
                self.wait = if again {
                    self.wait.saturating_mul(2).min(self.longest_wait)
                } else {
                    self.first_wait
                };
                // Never louder than a device can be.
                self.last.iter_mut().for_each(|l| *l = l.clamp(-1.0, 1.0));
                self.state = State::Closing(self.fade);
            }
            match self.state {
                State::Open => {
                    self.open_for = self.open_for.saturating_add(1).min(self.soon);
                    self.put(ch, i, 1.0);
                }
                State::Closing(left) => {
                    let left = left - 1;
                    let gain = left as f32 / self.fade as f32;
                    for (k, c) in ch.iter_mut().enumerate() {
                        c[i] = self.last.get(k).map_or(0.0, |l| l * gain);
                    }
                    self.state = if left == 0 {
                        self.last = [0.0; CHANNELS];
                        State::Shut(0)
                    } else {
                        State::Closing(left)
                    };
                }
                State::Shut(been) => {
                    ch.iter_mut().for_each(|c| c[i] = 0.0);
                    let been = if fine { been + 1 } else { 0 };
                    self.state = if been >= self.wait {
                        self.open_for = 0;
                        State::Opening(0)
                    } else {
                        State::Shut(been)
                    };
                }
                State::Opening(done) => {
                    let done = done + 1;
                    let gain = done as f32 / self.back as f32;
                    self.put(ch, i, gain);
                    self.state = if done >= self.back {
                        State::Open
                    } else {
                        State::Opening(done)
                    };
                }
            }
        }
        shut
    }

    /// Put a gain on a frame, and remember it as the last that was heard.
    fn put(&mut self, ch: &mut [&mut [f32]], i: usize, gain: f32) {
        for (k, c) in ch.iter_mut().enumerate() {
            c[i] *= gain;
            if let Some(l) = self.last.get_mut(k) {
                *l = c[i];
            }
        }
    }
}

/// Going from one listening level to another takes this long, in seconds.
pub const GLIDE_S: f64 = 0.02;

/// See the module.
pub struct Listening {
    now: f32,
    to: f32,
    step: f32,
    glide: u32,
    left: u32,
}

impl Listening {
    /// At `gain` from the first frame.
    pub fn new(rate: f64, gain: f32) -> Listening {
        let gain = safe(gain);
        Listening {
            now: gain,
            to: gain,
            step: 0.0,
            glide: frames(GLIDE_S, rate),
            left: 0,
        }
    }

    /// Go there, from wherever it is.
    pub fn set(&mut self, gain: f32) {
        let gain = safe(gain);
        if gain == self.to {
            return;
        }
        self.to = gain;
        self.left = self.glide;
        self.step = (gain - self.now) / self.glide as f32;
    }

    pub fn process(&mut self, ch: &mut [&mut [f32]]) {
        let n = length(ch);
        let gliding = (self.left as usize).min(n);
        for i in 0..gliding {
            self.left -= 1;
            self.now = if self.left == 0 {
                self.to
            } else {
                self.now + self.step
            };
            for c in ch.iter_mut() {
                c[i] *= self.now;
            }
        }
        // At 0 dB nothing is touched.
        if self.now == 1.0 {
            return;
        }
        for c in ch.iter_mut() {
            for x in &mut c[gliding..n] {
                *x *= self.now;
            }
        }
    }
}

/// It only turns down, and what isn't a number is silence.
fn safe(gain: f32) -> f32 {
    if gain.is_nan() {
        0.0
    } else {
        gain.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
