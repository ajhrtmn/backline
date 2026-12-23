//! Which moment of a recording is heard when: what a stretcher follows
//! (ADR-0012). A clip on a tempo ramp has many points, one on a steady
//! tempo only its two ends.

/// Most points one map may hold.
pub const MAX_POINTS: usize = 65_536;
/// The longest sound a map covers, in frames either way (over a day at
/// 192 kHz), so no later sum can overflow.
pub const MAX_FRAMES: u64 = 1 << 34;

/// Pairs of (frame of the recording, frame as it plays), joined by straight
/// lines. Both only ever go up, from (0, 0) to the two lengths.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TimeMap {
    points: Vec<(u64, u64)>,
}

/// Part of a map, for making one piece of the result by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The first frame of the recording it needs.
    pub source: u64,
    /// The frame of the whole result its own frame 0 is.
    pub out: u64,
    pub map: TimeMap,
}

impl TimeMap {
    /// From points in order. `None` if they don't start at (0, 0), don't
    /// both go up each time, or are too many or too far.
    pub fn new(points: Vec<(u64, u64)>) -> Option<Self> {
        let up = points
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1);
        let last = *points.last()?;
        let fits = (2..=MAX_POINTS).contains(&points.len())
            && points[0] == (0, 0)
            && last.0 <= MAX_FRAMES
            && last.1 <= MAX_FRAMES;
        (up && fits).then_some(TimeMap { points })
    }

    /// All of it at one speed: `frames` of the recording over `out` frames.
    pub fn even(frames: u64, out: u64) -> Option<Self> {
        TimeMap::new(vec![(0, 0), (frames, out)])
    }

    pub fn points(&self) -> &[(u64, u64)] {
        &self.points
    }

    /// Length of the recording.
    pub fn frames_in(&self) -> u64 {
        self.points[self.points.len() - 1].0
    }

    /// Length as it plays.
    pub fn frames_out(&self) -> u64 {
        self.points[self.points.len() - 1].1
    }

    /// Whether it changes nothing.
    pub fn is_plain(&self) -> bool {
        self.points.iter().all(|p| p.0 == p.1)
    }

    /// Where frame `x` of the recording is heard.
    pub fn out_of(&self, x: f64) -> f64 {
        let i = self.points.partition_point(|p| p.0 as f64 <= x);
        let (a, b) = self.around(i);
        a.1 as f64 + (x - a.0 as f64) * ((b.1 - a.1) as f64 / (b.0 - a.0) as f64)
    }

    /// What is heard at frame `y`.
    pub fn source_of(&self, y: f64) -> f64 {
        let i = self.points.partition_point(|p| p.1 as f64 <= y);
        let (a, b) = self.around(i);
        a.0 as f64 + (y - a.1 as f64) * ((b.0 - a.0) as f64 / (b.1 - a.1) as f64)
    }

    fn around(&self, i: usize) -> ((u64, u64), (u64, u64)) {
        let i = i.clamp(1, self.points.len() - 1);
        (self.points[i - 1], self.points[i])
    }

    /// The points of this map with the recording at `slope` (1 is its own
    /// speed) for up to `before` frames ahead of each of `moments` and
    /// `after` past it, and the rest making up for it. Each moment stays where it was heard. A
    /// stretcher moves the sound a window at a time: what it does within
    /// one lands on time only at the recording's own speed (or, moved in pitch too, at one over
    /// that). `moments` go up.
    pub fn held(
        &self,
        moments: &[u64],
        (before, after): (u64, u64),
        slope: f64,
    ) -> Vec<(u64, u64)> {
        let end = (self.frames_in(), self.frames_out());
        let mut at: Vec<(u64, u64)> = Vec::with_capacity(moments.len());
        for &x in moments {
            let p = (x, self.out_of(x as f64).round() as u64);
            let last = at.last().copied().unwrap_or((0, 0));
            if p.0 > last.0 && p.1 > last.1 && p.0 < end.0 && p.1 < end.1 {
                at.push(p);
            }
        }
        let mut keys = vec![(0, 0)];
        let mut inside = self.points[1..self.points.len() - 1].iter().peekable();
        // From the last key to `to`, keeping the shape of the map between, or
        // in a straight line.
        let mut on = |keys: &mut Vec<(u64, u64)>, to: (u64, u64), straight: bool| {
            let from = keys[keys.len() - 1];
            let (a, b) = (self.out_of(from.0 as f64), self.out_of(to.0 as f64));
            let k = (to.1 - from.1) as f64 / (b - a).max(1e-9);
            while let Some(p) = inside.next_if(|p| p.0 < to.0) {
                let q = (p.0, (from.1 as f64 + (p.1 as f64 - a) * k).round() as u64);
                let last = keys[keys.len() - 1];
                if !straight && p.0 > from.0 && q.1 > last.1 && q.1 < to.1 {
                    keys.push(q);
                }
            }
            keys.push(to);
        };
        for (i, p) in at.iter().enumerate() {
            // At most half of what lies between two moments is held.
            let room = |most: u64, a: (u64, u64), b: (u64, u64)| {
                let fits = ((b.1 - a.1) / 4) as f64 / slope;
                let x = most.min((b.0 - a.0) / 4).min(fits as u64);
                let y = (x as f64 * slope).round() as u64;
                // So short that it's no time at all: the moment itself would
                // be left out for the point before it.
                if y == 0 {
                    (0, 0)
                } else {
                    (x, y)
                }
            };
            let last = if i == 0 { (0, 0) } else { at[i - 1] };
            let next = at.get(i + 1).copied().unwrap_or(end);
            let (b, a) = (room(before, last, *p), room(after, *p, next));
            on(&mut keys, (p.0 - b.0, p.1 - b.1), false);
            for q in [*p, (p.0 + a.0, p.1 + a.1)] {
                let last = keys[keys.len() - 1];
                if q.0 > last.0 && q.1 > last.1 {
                    on(&mut keys, q, true);
                }
            }
        }
        on(&mut keys, end, false);
        keys
    }

    /// What it takes to make frames `from..to` of the result on their own,
    /// with about `margin` more frames of the recording at each side.
    /// `None` for an empty stretch.
    pub fn part(&self, from: u64, to: u64, margin: u64) -> Option<Part> {
        let to = to.min(self.frames_out());
        if from >= to {
            return None;
        }
        // Whole frames on both sides of the pair, so nothing shifts.
        let near = |x: u64| (x, self.out_of(x as f64).round().max(0.0) as u64);
        let first = self.source_of(from as f64).floor().max(0.0) as u64;
        let last = self.source_of(to as f64).ceil().max(0.0) as u64;
        let mut a = near(first.saturating_sub(margin));
        if a.1 > from {
            a = (0, 0);
        }
        let mut b = near(last.saturating_add(margin).min(self.frames_in()));
        if b.1 < to {
            b = (self.frames_in(), self.frames_out());
        }
        // A point heard at the same frame as a cut end is that end: what
        // comes next to it may be far slower.
        for &p in &self.points {
            if p.0 > a.0 && p.1 == a.1 {
                a = p;
            }
            if p.0 < b.0 && p.1 == b.1 {
                b = p;
            }
        }
        let inside = self
            .points
            .iter()
            .filter(|p| p.0 > a.0 && p.1 > a.1 && p.0 < b.0 && p.1 < b.1);
        let points = std::iter::once(&a)
            .chain(inside)
            .chain(std::iter::once(&b))
            .map(|p| (p.0 - a.0, p.1 - a.1))
            .collect();
        Some(Part {
            source: a.0,
            out: a.1,
            map: TimeMap::new(points)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn only_maps_that_go_up_are_maps() {
        assert!(TimeMap::new(vec![]).is_none());
        assert!(TimeMap::new(vec![(0, 0)]).is_none());
        assert!(TimeMap::new(vec![(1, 0), (2, 2)]).is_none());
        assert!(TimeMap::new(vec![(0, 0), (5, 5), (5, 6)]).is_none());
        assert!(TimeMap::new(vec![(0, 0), (5, 5), (6, 5)]).is_none());
        assert!(TimeMap::even(0, 10).is_none());
        assert!(TimeMap::even(10, 0).is_none());
        assert!(TimeMap::even(u64::MAX, 4).is_none());
        assert!(TimeMap::even(10, 10).unwrap().is_plain());
    }

    /// Found by the test below: the room before the first moment was one
    /// frame of the recording and none of the result.
    #[test]
    fn a_moment_with_next_to_no_room_before_it_stays_where_it_was() {
        let m = TimeMap::new(vec![(0, 0), (46, 60)]).unwrap();
        let held = TimeMap::new(m.held(&[4, 5, 23, 41], (700, 1_400), 0.25)).unwrap();
        for x in [4.0, 5.0, 23.0, 41.0] {
            assert!((m.out_of(x) - held.out_of(x)).abs() <= 0.501, "{x}");
        }
    }

    proptest! {
        #[test]
        fn there_and_back_is_the_same_place_and_a_part_agrees_with_the_whole(
            steps in prop::collection::vec((1u64..20_000, 1u64..20_000), 1..40),
            cut in (0.0f64..1.0, 0.0f64..1.0),
            margin in 0u64..5_000,
            slope in 0.25f64..4.0,
        ) {
            let mut points = vec![(0, 0)];
            for (a, b) in steps {
                let p = points[points.len() - 1];
                points.push((p.0 + a, p.1 + b));
            }
            let m = TimeMap::new(points).unwrap();
            let ms = [0.1, 0.11, 0.5, 0.9].map(|k| (k * m.frames_in() as f64) as u64);
            let held = TimeMap::new(m.held(&ms, (700, 1_400), slope)).unwrap();
            prop_assert_eq!(held.frames_out(), m.frames_out());
            let mut last = 0.0;
            for x in ms {
                let (was, is) = (m.out_of(x as f64), held.out_of(x as f64));
                // Those heard at the same frame as the one before, or as
                // an end, are left out.
                if was.round() > last && was.round() < m.frames_out() as f64 {
                    prop_assert!((was - is).abs() <= 0.501, "{} moved to {}", was, is);
                    last = was.round();
                }
            }
            let y = cut.0 * m.frames_out() as f64;
            prop_assert!((m.out_of(m.source_of(y)) - y).abs() < 1e-3);
            let from = (cut.0.min(cut.1) * m.frames_out() as f64) as u64;
            let to = (cut.0.max(cut.1) * m.frames_out() as f64) as u64;
            if let Some(p) = m.part(from, to, margin) {
                prop_assert!(p.out <= from && p.out + p.map.frames_out() >= to);
                prop_assert!(p.source + p.map.frames_in() <= m.frames_in());
                let x = m.source_of((from + to) as f64 / 2.0) - p.source as f64;
                let there = p.map.out_of(x) + p.out as f64;
                // The two cut ends are rounded to whole frames.
                prop_assert!((there - (from + to) as f64 / 2.0).abs() <= 1.0);
            }
        }
    }
}
