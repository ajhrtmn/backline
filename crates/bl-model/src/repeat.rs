//! Looped clips (§2m): drag a clip's loop handle and its sound repeats.
//!
//! The clip's `length` is everything it covers, repeats included. `repeat`
//! says which stretch of the source goes round; `offset` is where in that
//! stretch the clip starts, so a looped clip can be trimmed or split
//! anywhere and every part still plays exactly what it played before. A
//! clip cut down to a single pass is an ordinary clip again.

use crate::clips::shift_points;
use crate::{Clip, Edge};
use serde::{Deserialize, Serialize};

/// Most times one clip's sound plays, first pass included.
pub const MAX_PASSES: i64 = 1_000;

/// The stretch of a clip's source that repeats, in the same samples as its
/// offset. A length of 0 is no repeating.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub from: i64,
    pub length: i64,
}

/// One time round: `at` samples into the clip it plays `length` samples of
/// the source from `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    pub at: i64,
    pub length: i64,
    pub offset: i64,
}

const TOO_MANY: &str = "a clip repeats at most 1,000 times";

impl Repeat {
    pub(crate) fn end(&self) -> i64 {
        self.from.saturating_add(self.length)
    }
}

impl Clip {
    /// It plays its sound more than once.
    pub fn is_looped(&self) -> bool {
        self.repeat.length > 0
    }

    /// How long one time round is: the loop's length, or the whole clip.
    pub fn loop_length(&self) -> i64 {
        if self.is_looped() {
            self.repeat.length
        } else {
            self.length
        }
    }

    /// How long the first pass is (shorter when the clip starts partway in).
    pub fn first_pass(&self) -> i64 {
        if self.is_looped() {
            self.repeat.end() - self.offset
        } else {
            self.length
        }
    }

    /// How many times its sound plays, in full passes: 2.5 is twice and a half.
    pub fn times(&self) -> f64 {
        match self.place {
            Some(p) if self.is_midi() && p.repeat.length > 0 => {
                p.length as f64 / p.repeat.length as f64
            }
            _ => self.length as f64 / self.loop_length().max(1) as f64,
        }
    }

    /// The passes that play between `from` and `to` (samples from the clip's
    /// start), in order and touching; nothing for an empty stretch.
    pub fn passes(&self, from: i64, to: i64) -> impl Iterator<Item = Pass> + '_ {
        let (mut at, to) = (from.max(0), to.min(self.length));
        std::iter::from_fn(move || {
            if at >= to {
                return None;
            }
            let (offset, left) = if self.is_looped() {
                let into = (self.offset - self.repeat.from + at) % self.repeat.length;
                (self.repeat.from + into, self.repeat.length - into)
            } else {
                (self.offset + at, to - at)
            };
            let pass = Pass {
                at,
                length: left.min(to - at),
                offset,
            };
            at += pass.length;
            Some(pass)
        })
    }

    /// Where in the source the sound `at` samples into the clip comes from.
    pub fn source_at(&self, at: i64) -> i64 {
        if self.is_looped() {
            let into = self.offset - self.repeat.from + at;
            self.repeat.from + into.rem_euclid(self.repeat.length)
        } else {
            self.offset.saturating_add(at)
        }
    }

    /// Whether the loop makes sense: the clip starts inside the stretch that
    /// repeats, and it goes round a bounded number of times.
    pub(crate) fn loop_ok(&self) -> bool {
        if self.repeat == Repeat::default() {
            return true;
        }
        let r = self.repeat;
        r.from >= 0
            && r.length > 0
            && r.from.checked_add(r.length).is_some()
            && (r.from..r.end()).contains(&self.offset)
            && (self.offset - r.from)
                .checked_add(self.length)
                .is_some_and(|n| (n - 1) / r.length < MAX_PASSES)
    }

    /// One pass or less: an ordinary clip again.
    pub(crate) fn settle(&mut self) {
        if self.is_looped() && self.length <= self.first_pass() {
            self.repeat = Repeat::default();
        }
    }

    /// Repeat the clip up to `end` (a song position). The first time, the
    /// whole clip as it is becomes the loop. Never cuts into the first pass:
    /// dragged all the way back, it stops repeating.
    pub(crate) fn loop_to(&mut self, end: i64) -> Result<(), &'static str> {
        if !self.is_looped() {
            self.repeat = Repeat {
                from: self.offset,
                length: self.length,
            };
        }
        self.length = end.saturating_sub(self.start).max(self.first_pass());
        if !self.loop_ok() {
            return Err(TOO_MANY);
        }
        self.settle();
        shift_points(&mut self.gain_points, 0, self.length);
        Ok(())
    }

    /// Move one edge to `at` (a song position). Trimming the start keeps the
    /// sound where it was in time; a looped clip can be pulled out either
    /// way, and goes on repeating.
    pub(crate) fn trim(&mut self, edge: Edge, at: i64) -> Result<(), &'static str> {
        const NOTHING: &str = "that trim would leave nothing of the clip";
        match edge {
            Edge::Start => {
                if at >= self.end() {
                    return Err(NOTHING);
                }
                let delta = at - self.start;
                if !self.is_looped() && self.offset + delta < 0 {
                    return Err("the clip's audio starts later than that");
                }
                self.offset = self.source_at(delta);
                self.length -= delta;
                self.start = at;
                shift_points(&mut self.gain_points, -delta, self.length);
            }
            Edge::End => {
                if at <= self.start {
                    return Err(NOTHING);
                }
                self.length = at - self.start;
                shift_points(&mut self.gain_points, 0, self.length);
            }
        }
        if !self.loop_ok() {
            return Err(TOO_MANY);
        }
        self.settle();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeKind, Project};
    use proptest::prelude::*;

    fn clip(start: i64, length: i64, offset: i64) -> Clip {
        Clip {
            asset: "a".into(),
            start,
            length,
            offset,
            ..Default::default()
        }
    }

    /// What the clip plays at every song sample it covers.
    fn heard(c: &Clip) -> Vec<(i64, i64)> {
        c.passes(0, c.length)
            .flat_map(|p| (0..p.length).map(move |k| (c.start + p.at + k, p.offset + k)))
            .collect()
    }

    fn song(c: &Clip) -> (Project, crate::ClipId) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        let id = p.add_clip(t, c).unwrap();
        (p, id)
    }

    #[test]
    fn dragging_the_loop_out_repeats_the_clip_and_back_undoes_it() {
        let mut c = clip(100, 40, 7);
        c.loop_to(100 + 100).unwrap();
        assert!(c.is_looped());
        assert_eq!((c.length, c.times()), (100, 2.5));
        let p: Vec<_> = c
            .passes(0, c.length)
            .map(|p| (p.at, p.length, p.offset))
            .collect();
        assert_eq!(p, [(0, 40, 7), (40, 40, 7), (80, 20, 7)]);
        // Longer, then all the way back past the start.
        c.loop_to(100 + 400).unwrap();
        assert_eq!(c.times(), 10.0);
        c.loop_to(0).unwrap();
        assert_eq!(c, clip(100, 40, 7), "one pass is the clip it was");
    }

    #[test]
    fn a_looped_clip_is_one_undo_step_and_survives_saving() {
        let (mut p, id) = song(&clip(100, 40, 7));
        p.loop_clip(&id, 260).unwrap();
        let c = p.clip(&id).unwrap().1;
        assert_eq!(
            (c.length, c.repeat),
            (
                160,
                Repeat {
                    from: 7,
                    length: 40
                }
            )
        );
        let back = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(back.clip(&id).unwrap().1, c);
        p.undo().unwrap();
        assert_eq!(p.clip(&id).unwrap().1.repeat, Repeat::default());
        assert_eq!(p.clip(&id).unwrap().1.length, 40);
    }

    #[test]
    fn endless_and_nonsense_loops_are_refused() {
        let (mut p, id) = song(&clip(0, 10, 0));
        assert!(p.loop_clip(&id, 10 * MAX_PASSES).is_ok());
        assert!(p.loop_clip(&id, 10 * MAX_PASSES + 1).is_err());
        assert!(p.loop_clip(&id, i64::MAX).is_err());
        assert!(p.trim_clip(&id, Edge::End, i64::MAX).is_err());
        for repeat in [
            Repeat {
                from: 5,
                length: 10,
            },
            Repeat {
                from: 0,
                length: -1,
            },
            Repeat {
                from: -4,
                length: 10,
            },
            Repeat {
                from: 0,
                length: i64::MAX,
            },
            Repeat {
                from: i64::MAX,
                length: i64::MAX,
            },
        ] {
            let c = Clip {
                repeat,
                ..clip(0, 5_000, 0)
            };
            let bad = !matches!(
                repeat,
                Repeat {
                    from: 0,
                    length: i64::MAX
                }
            );
            assert_eq!(!c.loop_ok(), bad, "{repeat:?}");
        }
    }

    #[test]
    fn a_clip_that_does_not_repeat_reads_as_it_always_did() {
        // A freeze's fingerprint is made from this text.
        assert!(!format!("{:?}", clip(0, 10, 0)).contains("repeat"));
        let mut c = clip(0, 10, 0);
        c.loop_to(20).unwrap();
        assert!(format!("{c:?}").contains("repeat"));
    }

    proptest! {
        /// Trimming, pulling out and splitting a looped clip never changes
        /// what is heard where both the old and new clip play.
        #[test]
        fn edits_keep_every_repeat_where_it_was(
            offset in 0i64..50, length in 1i64..60, out in 1i64..500,
            at in 300i64..1_200, end in any::<bool>(),
        ) {
            let mut c = clip(500, length, offset);
            c.loop_to(500 + out).unwrap();
            let before = heard(&c);
            prop_assert_eq!(before.len() as i64, c.length);
            let (mut p, id) = song(&c);
            let edge = if end { Edge::End } else { Edge::Start };
            let mut t = c.clone();
            if t.trim(edge, at).is_ok() {
                p.trim_clip(&id, edge, at).unwrap();
                let now = p.clip(&id).unwrap().1;
                prop_assert_eq!((now.start, now.length, now.offset, now.repeat), (t.start, t.length, t.offset, t.repeat));
                let after: std::collections::HashMap<_, _> = heard(&t).into_iter().collect();
                prop_assert_eq!(after.len() as i64, t.length);
                for (pos, src) in &before {
                    if let Some(s) = after.get(pos) {
                        prop_assert_eq!(s, src);
                    }
                }
                p.undo().unwrap();
            }
            if at > c.start && at < c.end() {
                let right = p.split_clip(&id, at).unwrap();
                let mut both = heard(&p.clip(&id).unwrap().1);
                both.extend(heard(&p.clip(&right).unwrap().1));
                prop_assert_eq!(both, before);
            }
        }
    }
}
