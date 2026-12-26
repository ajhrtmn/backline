//! The fader, pan and mute of a strip, or the level of a send, as one gain
//! that follows its automation lanes (ADR-0014).
//!
//! The lanes are read every [`MOD_STEP`] frames, in steps lined up with the
//! song, and the gain goes straight from each step to the next. So it's the
//! same at any buffer size, after a jump, in a freeze and in a bounce.
//!
//! Nothing clicks: at each step the gain is the mean of what the lanes say
//! over the next 5 ms, so a jump in a lane becomes a short fade that is over
//! when the jump comes (to within a step). What starts on it is heard whole. A fader moved by
//! hand glides there in 50 ms, as it always did, and a jump of the playhead
//! in 5 ms. While a hand is on a control that's written, or heard as it moves
//! (see [`crate::hands`]), its place counts as the lane's.

use crate::automation::{Curve, SILENCE_DB};
use crate::hands::{Hand, Key, Table};
use crate::MOD_STEP;
use std::sync::Arc;

/// Seconds a jump in a lane, or of the playhead, takes.
const JUMP: f64 = 0.005;
/// Seconds a setting moved by hand takes.
const GLIDE: f64 = 0.05;
/// The most steps looked ahead: 5 ms at 768 kHz.
const MOST: usize = 128;
/// Left, right, and any other channel (which isn't panned).
type Gains = [f32; 3];

/// What a gain stage is to do: fixed values, and the lanes that take their
/// place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StripGains {
    pub level_db: f64,
    pub pan: f64,
    pub level: Option<Arc<Curve>>,
    pub pan_lane: Option<Arc<Curve>>,
    pub mute: Option<Arc<Curve>>,
    /// The rate the lanes' frames are counted at.
    pub rate: f64,
    /// Where the hands on the level, the pan and the mute are found.
    pub hands: Table,
    pub keys: [Key; 3],
}

/// The hands on the level, the pan and the mute.
type Held = [Option<Hand>; 3];

fn gain(db: f64) -> f32 {
    if db > SILENCE_DB {
        (10.0f64).powf(db / 20.0) as f32
    } else {
        0.0
    }
}

impl StripGains {
    pub fn fixed(level_db: f64, pan: f64) -> StripGains {
        StripGains {
            level_db,
            pan,
            ..Default::default()
        }
    }

    pub fn moves(&self) -> bool {
        self.level.is_some() || self.pan_lane.is_some() || self.mute.is_some()
    }

    /// Whose hands are on it, for a block from `frame`.
    fn held(&self, frame: f64) -> Held {
        match &self.hands.0 {
            Some(h) if h.rt_count() > 0 => self.keys.map(|k| h.rt_on(k, frame)),
            _ => [None; 3],
        }
    }

    fn at(&self, frame: f64, held: &Held, hints: &mut [usize; 3]) -> Gains {
        let [level, pan, mute] = hints;
        let read = |c: &Option<Arc<Curve>>, held: Option<Hand>, fixed: f64, hint: &mut usize| match (
            held, c,
        ) {
            (Some(Hand::At(v)), _) => f64::from(v),
            (Some(Hand::Off(by)), Some(c)) => {
                c.travel().from_pos(c.pos(frame, hint) + f64::from(by))
            }
            (_, Some(c)) => c.value(frame, hint),
            (_, None) => fixed,
        };
        if read(&self.mute, held[2], 0.0, mute) >= 0.5 {
            return [0.0; 3];
        }
        let g = gain(read(&self.level, held[0], self.level_db, level));
        let p = read(&self.pan_lane, held[1], self.pan, pan);
        // Too little to hear is the centre, as on the knob.
        let p = if p.abs() <= 0.005 || p.is_nan() {
            0.0
        } else {
            p.clamp(-1.0, 1.0) as f32
        };
        [g - p * g, g + p * g, g]
    }
}

/// See the module. One for each strip and send.
pub struct GainStage {
    rate: f64,
    /// Steps looked ahead, and how much each counts.
    ahead: usize,
    weights: [f32; MOST],
    /// What the lanes say at steps `step..=step + ahead`, round from `first`.
    said: [Gains; MOST + 1],
    first: usize,
    step: Option<i64>,
    /// The last block followed the lanes.
    moved: bool,
    hints: [usize; 3],
    held: Held,
    /// The gain at this step and the next.
    from: Gains,
    to: Gains,
    /// What was put on the last frame, and which should come next.
    last: Option<Gains>,
    next: Option<i64>,
    /// The gain when something changed. It gives way evenly to what's asked
    /// for over `glide` frames, of which `left` are to come: a blend of the
    /// two, so it's never louder than both, also when a lane rises meanwhile.
    came: Gains,
    glide: u32,
    left: u32,
}

impl GainStage {
    pub fn new(rate: f64) -> GainStage {
        let rate = if rate.is_finite() && rate > 0.0 {
            rate
        } else {
            48_000.0
        };
        let ahead = (JUMP * rate / MOD_STEP as f64).ceil();
        let ahead = (ahead as usize).clamp(2, MOST);
        let mut weights = [0.0; MOST];
        // A fade that starts and ends softly.
        let mut sum = 0.0;
        for (i, w) in weights.iter_mut().take(ahead).enumerate() {
            let x = (i as f32 + 0.5) / ahead as f32;
            *w = (x * std::f32::consts::PI).sin();
            sum += *w;
        }
        weights.iter_mut().for_each(|w| *w /= sum);
        GainStage {
            rate,
            ahead,
            weights,
            said: [[0.0; 3]; MOST + 1],
            first: 0,
            step: None,
            moved: false,
            hints: [0; 3],
            held: [None; 3],
            from: [0.0; 3],
            to: [0.0; 3],
            last: None,
            next: None,
            came: [0.0; 3],
            glide: 1,
            left: 0,
        }
    }

    /// Start again: the next block has its gain from its first frame on.
    pub fn reset(&mut self) {
        self.last = None;
        self.next = None;
        self.step = None;
        self.left = 0;
    }

    /// The gain at a step line, with what's ahead of it mixed in.
    fn mean(&self) -> Gains {
        let base = self.said[self.first];
        let mut out = base;
        let (early, late) = self.said[..=self.ahead].split_at(self.first);
        let weights = &self.weights[..self.ahead];
        for (w, s) in weights.iter().zip(late.iter().chain(early)) {
            for c in 0..3 {
                // As distances, so a gain that stays is exact.
                out[c] += w * (s[c] - base[c]);
            }
        }
        out
    }

    fn read(&mut self, g: &StripGains, step: i64) -> Gains {
        let scale = if g.rate > 0.0 {
            g.rate / self.rate
        } else {
            1.0
        };
        let frame = (step * MOD_STEP as i64) as f64 * scale;
        g.at(frame, &self.held, &mut self.hints)
    }

    /// Be at `step`, with the gains on either side of it.
    fn go_to(&mut self, g: &StripGains, step: i64) {
        if self.step == Some(step) {
            return;
        }
        if self.step == Some(step - 1) {
            self.from = self.to;
        } else {
            self.first = 0;
            for i in 0..=self.ahead {
                self.said[i] = self.read(g, step + i as i64);
            }
            self.from = self.mean();
        }
        // The one that's done makes room for the one furthest ahead.
        let newest = self.read(g, step + self.ahead as i64 + 1);
        self.said[self.first] = newest;
        self.first = (self.first + 1) % (self.ahead + 1);
        self.to = self.mean();
        self.step = Some(step);
    }

    /// Put the gain on a block. `at` is the song frame it starts on, at the
    /// stage's own rate; `rolls` whether the song moves on with it (else it
    /// stays where it is). `changed` says `g` isn't what it was last time.
    /// On the audio thread.
    pub fn process(
        &mut self,
        g: &StripGains,
        at: i64,
        rolls: bool,
        changed: bool,
        channels: &mut [&mut [f32]],
    ) {
        let frames = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        if frames == 0 {
            return;
        }
        let at = at.clamp(-(1 << 48), 1 << 48);
        if changed {
            self.step = None;
        }
        let scale = if g.rate > 0.0 {
            g.rate / self.rate
        } else {
            1.0
        };
        self.held = g.held(at as f64 * scale);
        let moves = rolls && (g.moves() || self.held != [None; 3]);
        let start = if moves {
            self.go_to(g, at.div_euclid(MOD_STEP as i64));
            self.along(at.rem_euclid(MOD_STEP as i64) as f32)
        } else {
            self.step = None;
            g.at(at as f64 * scale, &self.held, &mut self.hints)
        };
        // Go on from what was heard last, wherever that was.
        if let Some(last) = self.last {
            let went_on = !changed && self.next == Some(at) && moves == self.moved;
            let target_moved = !moves && self.from != start;
            if !went_on || target_moved {
                let time = if changed { GLIDE } else { JUMP };
                self.came = last;
                self.glide = ((time * self.rate) as u32).max(1);
                let any = last.iter().zip(&start).any(|(l, s)| (l - s).abs() > 1e-7);
                self.left = if any { self.glide } else { 0 };
            }
        } else {
            self.left = 0;
        }
        self.moved = moves;
        if !moves {
            self.from = start;
            self.to = start;
        }

        let mut done = 0;
        while done < frames {
            let (mut n, mut into) = (frames - done, 0);
            if moves {
                let here = at + done as i64;
                self.go_to(g, here.div_euclid(MOD_STEP as i64));
                into = here.rem_euclid(MOD_STEP as i64) as usize;
                n = n.min(MOD_STEP - into);
            }
            for (c, ch) in channels.iter_mut().enumerate() {
                let c = c.min(2);
                let part = &mut ch[done..done + n];
                let (a, b) = (self.from[c], self.to[c]);
                if self.left == 0 && a == b {
                    if a != 1.0 {
                        part.iter_mut().for_each(|x| *x *= a);
                    }
                    continue;
                }
                let slope = (b - a) / MOD_STEP as f32;
                if self.left == 0 {
                    // Nearly always. Apart, so it's worked out many at once.
                    for (i, x) in part.iter_mut().enumerate() {
                        *x *= a + slope * (into + i) as f32;
                    }
                    continue;
                }
                let (came, share) = (self.came[c], 1.0 / self.glide as f32);
                for (i, x) in part.iter_mut().enumerate() {
                    let still = self.left.saturating_sub(i as u32 + 1) as f32;
                    let asked = a + slope * (into + i) as f32;
                    *x *= asked + (came - asked) * share * still;
                }
            }
            self.left = self.left.saturating_sub(n as u32);
            done += n;
        }
        let end = if moves {
            self.along(((at + frames as i64 - 1).rem_euclid(MOD_STEP as i64)) as f32)
        } else {
            start
        };
        let still = self.left as f32 / self.glide as f32;
        let came = &self.came;
        self.last = Some(std::array::from_fn(|c| end[c] + (came[c] - end[c]) * still));
        self.next = Some(if rolls { at + frames as i64 } else { at });
    }

    fn along(&self, into: f32) -> Gains {
        let x = into / MOD_STEP as f32;
        std::array::from_fn(|c| self.from[c] + (self.to[c] - self.from[c]) * x)
    }
}

#[cfg(test)]
mod tests;
