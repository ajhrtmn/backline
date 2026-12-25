//! What was written into lanes at once, and as one word of a command, so
//! that a log can play it back: the bytes of [`super::packed`], stretch by
//! stretch. As much as anyone's word it's read with care.

use super::packed::{self, Bytes};
use super::{LanePoint, LaneTarget, MAX_LANE_POINTS};
use crate::{Project, Result, Strip};

/// Most stretches read from one word.
const MOST_SPANS: u64 = 100_000;

/// A stretch of a lane, both ends in it, and all the points it has now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WrittenSpan {
    pub from: i64,
    pub to: i64,
    pub points: Vec<LanePoint>,
}

/// What was written for one setting.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub strip: Strip,
    pub target: LaneTarget,
    pub spans: Vec<WrittenSpan>,
}

impl Written {
    pub fn points(&self) -> usize {
        self.spans.iter().map(|s| s.points.len()).sum()
    }
}

pub fn spans_to_bytes(spans: &[WrittenSpan]) -> Vec<u8> {
    let mut out = Vec::new();
    packed::put_whole(&mut out, spans.len() as u64);
    for s in spans {
        packed::put_whole(&mut out, s.from.max(0) as u64);
        packed::put_whole(&mut out, (s.to - s.from).max(0) as u64);
        packed::put_whole(&mut out, s.points.chunks(packed::CHUNK).len() as u64);
        for c in s.points.chunks(packed::CHUNK) {
            let bytes = packed::pack(c);
            packed::put_whole(&mut out, bytes.len() as u64);
            out.extend(bytes);
        }
    }
    out
}

/// `None` unless every byte of it makes sense.
pub fn spans_from_bytes(bytes: &[u8]) -> Option<Vec<WrittenSpan>> {
    let mut b = Bytes(bytes);
    let n = b.whole().filter(|n| *n <= MOST_SPANS)?;
    let mut out = Vec::new();
    let mut all = 0;
    for _ in 0..n {
        let from = i64::try_from(b.whole()?).ok()?;
        let to = from.checked_add_unsigned(b.whole()?)?;
        let mut points = Vec::new();
        for _ in 0..b.whole()? {
            let len = usize::try_from(b.whole()?).ok()?;
            let (chunk, rest) = b.0.split_at_checked(len)?;
            b.0 = rest;
            points.extend(packed::unpack(chunk)?);
            if all + points.len() > MAX_LANE_POINTS {
                return None;
            }
        }
        all += points.len();
        out.push(WrittenSpan { from, to, points });
    }
    b.0.is_empty().then_some(out)
}

impl Project {
    /// Put what was written into its lanes, as one undo step: all of it, or
    /// if any can't go in, none.
    pub fn write_lanes(&mut self, all: &[Written]) -> Result<()> {
        self.together(|p| {
            for w in all {
                for s in &w.spans {
                    p.draw_lane(w.strip, &w.target, (s.from, s.to), &s.points)?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LineShape;
    use proptest::prelude::*;

    fn point() -> impl Strategy<Value = LanePoint> {
        let value = prop_oneof![-150.0..150.0f64, Just(-6.0), Just(0.1)];
        let part = prop::option::of([0.0..1.0f64, 0.0..1.0f64]);
        let all = (0..i64::MAX / 4, value, 0..6usize, 0u8..9, part);
        all.prop_map(|(at, value, shape, steps, part)| LanePoint {
            at,
            value,
            shape: LineShape::ALL[shape],
            bend: f64::from(steps) / 9.0,
            steps,
            part,
            ..Default::default()
        })
    }

    fn spans(points: usize) -> impl Strategy<Value = Vec<WrittenSpan>> {
        let points = prop::collection::vec(point(), 0..points);
        let span = (0..i64::MAX / 4, 0..i64::MAX / 4, points);
        let span = span.prop_map(|(from, len, points)| WrittenSpan {
            from,
            to: from + len,
            points,
        });
        prop::collection::vec(span, 0..6)
    }

    proptest! {
        #[test]
        fn what_was_written_reads_back_the_same(
            spans in spans(200),
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 8),
        ) {
            let bytes = spans_to_bytes(&spans);
            prop_assert_eq!(spans_from_bytes(&bytes), Some(spans));
            for n in cuts {
                prop_assert_eq!(spans_from_bytes(&bytes[..n.index(bytes.len())]), None);
            }
        }

        /// Cut off anywhere at all, it's nothing.
        #[test]
        fn a_word_cut_short_is_refused(spans in spans(5)) {
            let bytes = spans_to_bytes(&spans);
            for n in 0..bytes.len() {
                prop_assert_eq!(spans_from_bytes(&bytes[..n]), None);
            }
        }

        #[test]
        fn any_bytes_are_read_with_care(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
            let _ = spans_from_bytes(&bytes);
        }
    }
}
