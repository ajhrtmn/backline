//! Sound held back, so that what comes through a plugin that's late and what
//! doesn't arrive together.

use crate::buffer::{add, Buffer, BLOCK};

/// Holds sound back by a fixed number of frames.
pub(crate) struct Delay {
    /// Left and right, a power of two long.
    ring: [Box<[f32]>; 2],
    /// Frames heard so far, wrapping.
    at: usize,
    late: usize,
    /// How many of the frames to come may not be silent.
    sounding: usize,
}

impl Delay {
    /// `late` frames, one at least.
    pub fn new(late: usize) -> Delay {
        let ring = vec![0.0; (late + BLOCK).next_power_of_two()].into_boxed_slice();
        Delay {
            ring: [ring.clone(), ring],
            at: 0,
            late: late.max(1),
            sounding: 0,
        }
    }

    /// Add what went in `late` frames ago to `to`, and take in `from`.
    pub fn add(&mut self, from: &Buffer, to: &mut Buffer, n: usize) {
        self.hear(from, n);
        if self.starts(n) {
            let out = to.open(n);
            for (ring, out) in self.ring.iter().zip(out) {
                let (a, b) = stretch(ring, self.at.wrapping_sub(self.late + n), n);
                let (first, second) = out.split_at_mut(a.len());
                add(first, a);
                add(second, b);
            }
        }
    }

    /// Hold the buffer itself back.
    pub fn hold(&mut self, buffer: &mut Buffer, n: usize) {
        self.hear(buffer, n);
        if !self.starts(n) {
            buffer.quiet = true;
            return;
        }
        for (ring, out) in self.ring.iter().zip(buffer.open(n)) {
            let (a, b) = stretch(ring, self.at.wrapping_sub(self.late + n), n);
            out[..a.len()].copy_from_slice(a);
            out[a.len()..].copy_from_slice(b);
        }
    }

    fn hear(&mut self, from: &Buffer, n: usize) {
        // Silence after silence: there's nothing in the ring to write over.
        if !from.quiet || self.sounding > 0 {
            for (side, ring) in self.ring.iter_mut().enumerate() {
                let at = self.at & (ring.len() - 1);
                let first = n.min(ring.len() - at);
                if from.quiet {
                    ring[at..at + first].fill(0.0);
                    ring[..n - first].fill(0.0);
                } else {
                    let from = from.sides(n)[side];
                    ring[at..at + first].copy_from_slice(&from[..first]);
                    ring[..n - first].copy_from_slice(&from[first..]);
                }
            }
        }
        self.at = self.at.wrapping_add(n);
        if !from.quiet {
            // Until all that's in the ring has been written over.
            self.sounding = self.ring[0].len() + n;
        }
    }

    /// Whether anything can come out of it in this block.
    fn starts(&mut self, n: usize) -> bool {
        let sounds = self.sounding > 0;
        self.sounding = self.sounding.saturating_sub(n);
        sounds
    }
}

/// `n` frames of a ring from `at` on, in two parts where it comes round.
fn stretch(ring: &[f32], at: usize, n: usize) -> (&[f32], &[f32]) {
    let at = at & (ring.len() - 1);
    let first = n.min(ring.len() - at);
    (&ring[at..at + first], &ring[..n - first])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_comes_out_as_it_went_in_and_as_late_as_it_should() {
        for late in [1, 78, 511, 512, 5_000] {
            let (mut d, mut h) = (Delay::new(late), Delay::new(late));
            let x = |i: usize| {
                if i / 3_000 % 3 == 1 {
                    0.0
                } else {
                    (i % 97) as f32 - 48.0
                }
            };
            let (mut at, mut quiet) = (0, 0);
            for n in [512, 1, 77, 300, 512, 512].into_iter().cycle().take(200) {
                let mut from = Buffer::new();
                if (at..at + n).any(|i| x(i) != 0.0) {
                    let [l, r] = from.open(n);
                    for i in 0..n {
                        (l[i], r[i]) = (x(at + i), -x(at + i));
                    }
                }
                let mut to = Buffer::new();
                to.open(n)[0].fill(1.0);
                d.add(&from, &mut to, n);
                h.hold(&mut from, n);
                quiet += usize::from(from.quiet);
                let held = from.open(n);
                for i in 0..n {
                    let want = (at + i).checked_sub(late).map_or(0.0, x);
                    assert_eq!(
                        to.sides(n).map(|s| s[i]),
                        [1.0 + want, -want],
                        "{late} at {}",
                        at + i
                    );
                    assert_eq!([held[0][i], held[1][i]], [want, -want]);
                }
                at += n;
            }
            assert!(late > 1_000 || quiet > 0, "silence costs nothing");
        }
    }
}
