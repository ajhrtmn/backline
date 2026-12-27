//! What's heard of a track's clips: which stretch of which clip, and how it
//! comes in and goes out. The engine plays these and a join writes them down,
//! so both sound the same.

use crate::clips::db_to_gain;
use crate::layout::lay_out;
use crate::{Clip, Fade, FadeShape};

/// A stretch of one clip as it's heard, reaching under its neighbours for a
/// crossfade.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Which of the clips.
    pub clip: usize,
    /// Song samples.
    pub start: i64,
    pub end: i64,
    /// The clip's own fades where its ends are heard, or a join's.
    pub fade_in: Fade,
    pub fade_out: Fade,
}

impl Part {
    pub fn length(&self) -> i64 {
        self.end - self.start
    }

    /// The fades' gain at a song sample inside it, counted as the engine
    /// counts: a fade begins at the very start of its curve.
    pub fn fades_at(&self, at: i64) -> f64 {
        let (into, left) = (at - self.start, self.end - at);
        let mut g = 1.0;
        if into < self.fade_in.length {
            g *= self.fade_in.gain(into as f64 / self.fade_in.length as f64);
        }
        if left <= self.fade_out.length && self.fade_out.length > 0 {
            g *= self
                .fade_out
                .gain(left as f64 / self.fade_out.length as f64);
        }
        g
    }
}

/// Entries at most (a longer clip gets a coarser step).
const TABLE_MAX: i64 = 1 << 20;
/// The finest step, in samples.
const TABLE_STEP: i64 = 64;

/// A clip's gain line as it's played: a table read without working out the
/// curve, straight from one entry to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct GainTable {
    /// Empty without a line.
    pub gains: Vec<f32>,
    /// Song samples from one to the next, and where the first is: on the same
    /// places for every clip, so a cut one plays as it did whole.
    pub step: i64,
    pub origin: i64,
}

impl GainTable {
    /// The gain at a song sample.
    pub fn at(&self, at: i64) -> f64 {
        let Some(last) = self.gains.len().checked_sub(1) else {
            return 1.0;
        };
        let k = ((at - self.origin) as f64 / self.step as f64).clamp(0.0, last as f64);
        let i = k as usize;
        let (x, y) = (
            f64::from(self.gains[i]),
            f64::from(self.gains[(i + 1).min(last)]),
        );
        x + (y - x) * (k - i as f64)
    }
}

impl Clip {
    /// Its gain line, ready to play.
    pub fn gain_table(&self) -> GainTable {
        if self.gain_points.is_empty() || self.length <= 0 {
            return GainTable {
                gains: Vec::new(),
                step: TABLE_STEP,
                origin: self.start,
            };
        }
        let step = TABLE_STEP.max((self.length + TABLE_MAX - 1) / TABLE_MAX);
        let origin = self.start.div_euclid(step) * step;
        let n = (self.end() - origin) / step + 2;
        let gain = |k: i64| {
            let db = self.line_db_at(origin + k * step - self.start);
            db_to_gain(db.clamp(-96.0, 24.0)) as f32
        };
        GainTable {
            gains: (0..n).map(gain).collect(),
            step,
            origin,
        }
    }
}

/// What's left of a fade-in over `length` samples of a run from `from` on.
fn fade_in_from(f: Fade, from: i64, length: i64) -> Fade {
    let len = (f.length - from).clamp(0, length);
    part_of(f, from, from + len)
}

/// Samples `from..to` of a crossfade, along its curve.
fn part_of(f: Fade, from: i64, to: i64) -> Fade {
    if to <= from {
        return Fade::default();
    }
    let along = |k: i64| k as f64 / f.length as f64;
    Fade {
        length: to - from,
        part: (from > 0 || to < f.length).then(|| [along(from), along(to)]),
        ..f
    }
}

/// What's heard of a track's audio clips, in time order. Muted ones aren't
/// left out: don't pass them.
pub fn parts(clips: &[Clip], rate: u32) -> Vec<Part> {
    let laid = lay_out(clips, rate);
    let mut out = Vec::with_capacity(laid.spans.len());
    for (k, &(r, mut start, mut end)) in laid.spans.iter().enumerate() {
        let run = &laid.runs[r];
        let join = |j: Option<usize>| laid.joins.get(j?).copied().flatten();
        let (into, onto) = (join(k.checked_sub(1)), join(Some(k)));
        let fade = |x: Option<(i64, i64, FadeShape)>| x.map(|x| Fade::new(x.1, x.2));
        let (mut came, mut goes) = (fade(into), fade(onto));
        // Before a join it reaches back under the other, or plays on under
        // it after; never outside its own audio (the layout keeps it inside).
        if let Some((from, ..)) = into {
            start = start.min(from).max(run.start);
        }
        if let Some((from, length, _)) = onto {
            end = end.max(from.saturating_add(length)).min(run.end);
        }
        if end <= start {
            continue;
        }
        // Its own fade at an end that's its own; a fade there's no room for
        // beside the one at the other end is shorter, as a whole.
        let own = |f: Fade, here: bool| if here { f } else { Fade::default() };
        let (own_in, own_out) = (
            own(run.fade_in, start == run.start),
            own(run.fade_out, end == run.end),
        );
        let fit = |own: Fade, room: i64| {
            (own.length > room).then_some(Fade {
                length: room,
                ..own
            })
        };
        goes = match goes {
            Some(f) => Some(Fade {
                length: f.length.min(end - start),
                ..f
            }),
            None => fit(own_out, end - start),
        };
        let room = end - start - goes.unwrap_or(own_out).length;
        came = match came {
            Some(f) => Some(Fade {
                length: f.length.min(room),
                ..f
            }),
            None => fit(own_in, room),
        };
        for &at in &run.clips {
            let c = &clips[at];
            let (from, to) = (start.max(c.start), end.min(c.end()));
            if from >= to {
                continue;
            }
            let (mut fade_in, mut fade_out) = (Fade::default(), Fade::default());
            match came {
                Some(f) => fade_in = fade_in_from(f, from - start, to - from),
                None if from == c.start => fade_in = c.fade_in,
                None => {}
            }
            match goes {
                Some(f) => {
                    // The same, seen from its end.
                    fade_out = fade_in_from(f, end - to, to - from);
                }
                None if to == c.end() => fade_out = c.fade_out,
                None => {}
            }
            fade_out.length = fade_out.length.clamp(0, to - from);
            fade_in.length = fade_in.length.clamp(0, to - from - fade_out.length);
            out.push(Part {
                clip: at,
                start: from,
                end: to,
                fade_in,
                fade_out,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClipId, Edge, NodeId, NodeKind, Project};
    use proptest::prelude::*;

    const RATE: u32 = 8_000;

    fn clip(asset: &str, start: i64, length: i64, offset: i64) -> Clip {
        Clip {
            asset: asset.into(),
            start,
            length,
            offset,
            ..Clip::default()
        }
    }

    fn song(clips: &[Clip]) -> (Project, NodeId, Vec<ClipId>) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        let ids = clips.iter().map(|c| p.add_clip(t, c).unwrap()).collect();
        (p, t, ids)
    }

    /// How loud each recording is at each sample, and which sample of it.
    fn heard(p: &Project) -> Vec<Vec<(String, i64, f64)>> {
        let clips = p.snapshot().roots[0].clips.to_vec();
        let end = clips.iter().map(|c| c.end()).max().unwrap_or(0);
        let mut out = vec![Vec::new(); end as usize];
        for part in parts(&clips, RATE) {
            let c = &clips[part.clip];
            for at in part.start..part.end {
                let from = c.source_at(at - c.start);
                out[at as usize].push((c.asset.clone(), from, part.fades_at(at)));
            }
        }
        for v in &mut out {
            v.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)).then(a.2.total_cmp(&b.2)));
        }
        out
    }

    fn same(a: &Project, b: &Project) {
        let (a, b) = (heard(a), heard(b));
        assert_eq!(a.len(), b.len());
        for (at, (x, y)) in a.iter().zip(&b).enumerate() {
            assert_eq!(x.len(), y.len(), "at {at}: {x:?} {y:?}");
            for (x, y) in x.iter().zip(y) {
                let near = (x.2 - y.2).abs() < 1e-9;
                assert!((&x.0, x.1) == (&y.0, y.1) && near, "at {at}: {x:?} {y:?}");
            }
        }
    }

    fn copy(p: &Project) -> Project {
        Project::load(&p.save().unwrap(), Some(2)).unwrap()
    }

    #[test]
    fn a_cut_inside_a_crossfade_changes_nothing() {
        for b_on_top in [true, false] {
            let mut two = [clip("a", 0, 6_000, 0), clip("b", 4_000, 6_000, 500)];
            two[usize::from(b_on_top)].fade_in = Fade::new(2_000, FadeShape::SCurve);
            two[usize::from(b_on_top)].fade_out = Fade::new(2_000, FadeShape::SCurve);
            if !b_on_top {
                two.swap(0, 1);
            }
            let (whole, ..) = song(&two);
            assert_eq!(whole.snapshot().roots[0].clips.len(), 2);
            let mut cut = copy(&whole);
            for at in [4_100, 5_000, 5_001, 5_900, 2_000, 8_000] {
                let c = cut.snapshot().roots[0].clips.to_vec();
                let over = c.iter().filter(|c| c.start < at && at < c.end());
                let cuts: Vec<_> = over.map(|c| (c.id.clone(), at)).collect();
                cut.split_clips(&cuts).unwrap();
                same(&whole, &cut);
            }
        }
    }

    #[test]
    fn a_part_that_moved_away_is_a_clip_of_its_own() {
        let (mut p, _, ids) = song(&[clip("a", 0, 6_000, 0), clip("b", 4_000, 6_000, 0)]);
        let right = p.split_clip(&ids[1], 7_000).unwrap();
        p.move_clip(&right, 7_100, None).unwrap();
        let heard = heard(&p);
        assert!(heard[7_050].is_empty(), "a gap");
        p.set_fade(&ids[1], Edge::End, 100, FadeShape::Linear)
            .unwrap();
        p.move_clip(&right, 7_000, None).unwrap();
        assert!(self::heard(&p)[6_999][0].2 < 0.02, "its new fade is played");
    }

    proptest! {
        #[test]
        fn cuts_anywhere_in_a_pile_of_clips_change_nothing(
            clips in proptest::collection::vec((0i64..4_000, 200i64..3_000, 0i64..900, 0i64..700, 0i64..700), 1..5),
            cuts in proptest::collection::vec(1i64..7_000, 1..6),
            alike in any::<bool>(),
        ) {
            let clips: Vec<Clip> = clips.iter().enumerate().map(|(k, &(start, length, offset, i, o))| Clip {
                fade_in: Fade::new(i.min(length), FadeShape::Convex),
                fade_out: Fade::new(o.min(length - i.min(length)), FadeShape::Concave),
                // One recording along itself, or different ones.
                ..clip(&if alike { 0 } else { k }.to_string(), start, length, if alike { start } else { offset })
            }).collect();
            let (whole, ..) = song(&clips);
            let mut cut = copy(&whole);
            for at in cuts {
                let c = cut.snapshot().roots[0].clips.to_vec();
                let over = c.iter().filter(|c| c.start < at && at < c.end());
                let here: Vec<_> = over.map(|c| (c.id.clone(), at)).collect();
                if !here.is_empty() {
                    cut.split_clips(&here).unwrap();
                }
            }
            same(&whole, &cut);
        }
    }
}
