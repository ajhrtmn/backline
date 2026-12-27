//! A whole recording's outline, small enough to keep for every file in a
//! song: the lowest and highest sample of every [`PAIR`] frames, and of
//! twice as many again and again, so a column costs the same at any zoom.
//! Closer in than that, the samples themselves are read a piece at a time
//! ([`PIECE`] frames, as [`Peaks`]) for what is on screen.

use crate::Peaks;
use bl_model::Patches;

/// Frames in a pair at the finest level.
pub const PAIR: usize = 256;
/// Frames in a piece read for a close look.
pub const PIECE: u64 = 1 << 17;
/// A pair's unit: 1.0 is this, so four times full scale still fits.
const ONE: f32 = 8_191.0;
/// Pairs kept of one channel at most: twelve hours at 192 kHz.
pub const MOST_PAIRS: usize = 1 << 25;

pub type Pair = [i16; 2];

fn unit(v: f32) -> i16 {
    // Not a number is silence; a cast takes the rest to the nearest end.
    (v * ONE).round() as i16
}

/// What the edit window would like to draw with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ask {
    pub asset: String,
    /// What the clip that's drawn plays in place of some of it.
    pub patches: Patches,
    /// The outline, or a piece's samples.
    pub piece: Option<u64>,
}

/// An answer to an [`Ask`]: one entry a lane, left above right.
#[derive(Debug, Clone)]
pub enum Made {
    Outline(Overview),
    Piece(Vec<Peaks>),
    /// It can't be read, in words.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    frames: u64,
    /// Per lane, per level: one pair per `PAIR << level` frames.
    lanes: Vec<Vec<Vec<Pair>>>,
}

impl Overview {
    /// From each lane's finest level. `None` if they don't fit the length.
    pub fn new(frames: u64, finest: Vec<Vec<Pair>>) -> Option<Overview> {
        let want = frames.div_ceil(PAIR as u64);
        let fits = !finest.is_empty()
            && want <= MOST_PAIRS as u64
            && finest.iter().all(|l| l.len() as u64 == want);
        fits.then(|| Overview {
            frames,
            lanes: finest.into_iter().map(levels).collect(),
        })
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn lanes(&self) -> usize {
        self.lanes.len()
    }

    /// The finest level of a lane, to keep on disk.
    pub fn finest(&self, lane: usize) -> &[Pair] {
        self.lanes[lane].first().map_or(&[], |l| l)
    }

    /// Roughly what it takes in memory.
    pub fn bytes(&self) -> usize {
        self.lanes.iter().flatten().map(|l| l.len() * 4).sum()
    }

    /// The lowest and highest of frames `start..end`, to the nearest pair.
    pub fn range(&self, lane: usize, start: f64, end: f64) -> Option<(f32, f32)> {
        let levels = self.lanes.get(lane)?;
        let (s, e) = (start.max(0.0), end.min(self.frames as f64));
        if !(start.is_finite() && end.is_finite()) || e <= s {
            return None;
        }
        // Pairs no wider than a quarter of it, so a hit isn't drawn early or
        // late: at most about nine to read.
        let k = ((e - s) / 4.0 / PAIR as f64).log2().floor().max(0.0) as usize;
        let k = k.min(levels.len() - 1);
        let (width, level) = ((PAIR << k) as f64, &levels[k]);
        let a = ((s / width) as usize).min(level.len() - 1);
        let b = ((e / width).ceil() as usize).clamp(a + 1, level.len());
        let (mut lo, mut hi) = (i16::MAX, i16::MIN);
        for p in &level[a..b] {
            lo = lo.min(p[0]);
            hi = hi.max(p[1]);
        }
        Some((f32::from(lo) / ONE, f32::from(hi) / ONE))
    }
}

fn levels(finest: Vec<Pair>) -> Vec<Vec<Pair>> {
    let mut out = vec![finest];
    while out[out.len() - 1].len() > 1 {
        let next = out[out.len() - 1]
            .chunks(2)
            .map(|p| p.iter().fold(p[0], |a, b| [a[0].min(b[0]), a[1].max(b[1])]))
            .collect();
        out.push(next);
    }
    out
}

/// One pair: the lowest and highest of some samples.
pub fn pair_of(x: &[f32]) -> Pair {
    let mut p = [i16::MAX, i16::MIN];
    for v in x {
        let v = unit(*v);
        p = [p[0].min(v), p[1].max(v)];
    }
    p
}

/// Makes an outline from samples as they are read.
#[derive(Debug)]
pub struct Outliner {
    channels: usize,
    channel: usize,
    frames: u64,
    /// The pair being filled, per lane.
    open: Vec<(f32, f32)>,
    done: Vec<Vec<Pair>>,
}

impl Outliner {
    /// For interleaved samples of so many channels. The odd ones are drawn
    /// in the first lane and the even in the second.
    pub fn new(channels: usize) -> Outliner {
        let lanes = channels.clamp(1, 2);
        Outliner {
            channels: channels.max(1),
            channel: 0,
            frames: 0,
            open: vec![(f32::MAX, f32::MIN); lanes],
            done: vec![Vec::new(); lanes],
        }
    }

    pub fn add(&mut self, v: f32) {
        let v = if v.is_finite() { v } else { 0.0 };
        let p = &mut self.open[self.channel % 2];
        *p = (p.0.min(v), p.1.max(v));
        self.channel += 1;
        if self.channel == self.channels {
            self.channel = 0;
            self.frames += 1;
            if self.frames.is_multiple_of(PAIR as u64) {
                self.close();
            }
        }
    }

    fn close(&mut self) {
        for (p, done) in self.open.iter_mut().zip(&mut self.done) {
            done.push([unit(p.0), unit(p.1)]);
            *p = (f32::MAX, f32::MIN);
        }
    }

    /// The outline of every whole frame so far.
    pub fn finish(mut self) -> Option<Overview> {
        if !self.frames.is_multiple_of(PAIR as u64) {
            self.close();
        }
        Overview::new(self.frames, self.done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn outline(channels: usize, x: &[f32]) -> Overview {
        let mut o = Outliner::new(channels);
        x.iter().for_each(|v| o.add(*v));
        o.finish().unwrap()
    }

    #[test]
    fn left_and_right_have_a_lane_each() {
        let x: Vec<f32> = (0..2_000).flat_map(|_| [0.5, -0.25]).collect();
        let o = outline(2, &x);
        assert_eq!((o.frames(), o.lanes()), (2_000, 2));
        let near = |r: Option<(f32, f32)>, v: f32| {
            let (lo, hi) = r.unwrap();
            assert!((lo - v).abs() < 1e-3 && (hi - v).abs() < 1e-3, "{lo} {hi}");
        };
        near(o.range(0, 0.0, 2_000.0), 0.5);
        near(o.range(1, 1_999.0, 2_000.0), -0.25);
        assert_eq!(o.range(0, 2_000.0, 2_100.0), None);
        assert_eq!(o.range(2, 0.0, 10.0), None);
    }

    #[test]
    fn nonsense_samples_and_an_empty_file_are_drawn_as_silence() {
        let o = outline(1, &[f32::NAN, f32::INFINITY, 1e30, -1e30, 0.0]);
        let (lo, hi) = o.range(0, 0.0, 5.0).unwrap();
        assert!((-4.1..=-4.0).contains(&lo) && (4.0..=4.1).contains(&hi));
        let empty = outline(1, &[]);
        assert_eq!(empty.range(0, 0.0, 10.0), None);
        assert_eq!(empty.range(0, f64::NAN, 10.0), None);
        assert!(Overview::new(1_000, vec![vec![[0, 0]; 3]]).is_none());
        assert!(Overview::new(0, vec![]).is_none());
    }

    proptest! {
        /// Whatever the zoom, a column never hides a peak inside it, and
        /// shows none from further away than its own width and a pair.
        #[test]
        fn a_column_holds_every_peak_in_it(
            x in prop::collection::vec(-1.0f32..1.0, 1..6_000),
            from in 0.0f64..6_000.0,
            wide in 1.0f64..6_000.0,
        ) {
            let o = outline(1, &x);
            let to = (from + wide).min(x.len() as f64);
            let Some((lo, hi)) = o.range(0, from, from + wide) else {
                prop_assert!(from >= x.len() as f64);
                return Ok(());
            };
            let ends = |a: f64, b: f64| {
                let s = &x[a.max(0.0) as usize..(b.ceil() as usize).min(x.len())];
                s.iter().fold((9.0f32, -9.0f32), |p, v| (p.0.min(*v), p.1.max(*v)))
            };
            let inner = ends(from.ceil(), to.floor().max(from.ceil()));
            prop_assert!(lo <= inner.0 + 1e-3 && hi >= inner.1 - 1e-3);
            let reach = wide / 4.0 + PAIR as f64;
            let outer = ends((from - reach).floor(), to + reach);
            prop_assert!(lo >= outer.0 - 1e-3 && hi <= outer.1 + 1e-3);
        }
    }
}
