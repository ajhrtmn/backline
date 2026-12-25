//! Many points in few entries.
//!
//! A drawn point is an entry of its own in the lane's map. Written moves
//! come by the thousand, and an entry costs the document some 7 µs to put in
//! and again to undo, so they're kept in chunks: one entry holds up to
//! [`CHUNK`] points as bytes, under an id such as `p12@7`, and its points are
//! `p12@7.0`, `p12@7.1` and so on. Moving or deleting one of them later puts
//! an entry under that id, which goes before what the chunk says: a point,
//! or `false` for one that's gone. So two people changing different points
//! of one chunk both keep what they did.
//!
//! The bytes: a version, how many, and for each point a byte of flags, the
//! place as the difference from the one before, the value, and the bend, the
//! steps and the part of its shape if it has any. All of it is read as if anyone could have written it.

use super::{LanePoint, LineShape};

/// Points in a chunk. More make the song smaller, fewer lose less when a
/// chunk's points are changed one at a time.
pub(super) const CHUNK: usize = 64;
/// Read at most, in one entry.
const MOST: usize = 256;
const VERSION: u8 = 1;

const SHAPE: u8 = 0b111;
const BEND: u8 = 1 << 3;
/// The value, and the bend, need all of an f64.
const LONG_VALUE: u8 = 1 << 4;
const LONG_BEND: u8 = 1 << 5;
const STEPS: u8 = 1 << 6;
const PART: u8 = 1 << 7;

pub(super) fn put_whole(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

fn fits(x: f64) -> bool {
    f64::from(x as f32).to_bits() == x.to_bits()
}

fn put_number(out: &mut Vec<u8>, x: f64) {
    if fits(x) {
        out.extend((x as f32).to_le_bytes());
    } else {
        out.extend(x.to_le_bytes());
    }
}

pub(super) fn pack(points: &[LanePoint]) -> Vec<u8> {
    debug_assert!(points.len() <= MOST);
    let mut out = Vec::with_capacity(points.len() * 10 + 3);
    out.push(VERSION);
    put_whole(&mut out, points.len() as u64);
    let mut last = 0i64;
    for p in points {
        let shape = LineShape::ALL.iter().position(|s| *s == p.shape);
        let mut flags = shape.unwrap_or(0) as u8;
        let has = |yes: bool, flag: u8| if yes { flag } else { 0 };
        flags |= has(p.bend != 0.0, BEND);
        flags |= has(!fits(p.value), LONG_VALUE);
        flags |= has(p.bend != 0.0 && !fits(p.bend), LONG_BEND);
        flags |= has(p.steps != 0, STEPS);
        flags |= has(p.part.is_some(), PART);
        out.push(flags);
        // Usually later than the one before, but a moved point needn't be.
        let by = p.at.wrapping_sub(last);
        put_whole(&mut out, ((by << 1) ^ (by >> 63)) as u64);
        last = p.at;
        put_number(&mut out, p.value);
        if flags & BEND != 0 {
            put_number(&mut out, p.bend);
        }
        if flags & STEPS != 0 {
            out.push(p.steps);
        }
        for x in p.part.into_iter().flatten() {
            out.extend(x.to_le_bytes());
        }
    }
    out
}

pub(super) struct Bytes<'a>(pub(super) &'a [u8]);

impl Bytes<'_> {
    fn some<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }

    pub(super) fn whole(&mut self) -> Option<u64> {
        let mut n = 0u64;
        for shift in (0..64).step_by(7) {
            let [b] = self.some()?;
            n |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }

    fn number(&mut self, long: bool) -> Option<f64> {
        if long {
            self.some().map(f64::from_le_bytes)
        } else {
            self.some().map(|b| f64::from(f32::from_le_bytes(b)))
        }
    }

    fn point(&mut self, last: i64) -> Option<LanePoint> {
        let [flags] = self.some()?;
        let by = self.whole()?;
        let by = (by >> 1) as i64 ^ -((by & 1) as i64);
        let value = self.number(flags & LONG_VALUE != 0)?;
        let bend = match flags & BEND != 0 {
            true => self.number(flags & LONG_BEND != 0)?,
            false => 0.0,
        };
        let steps = match flags & STEPS != 0 {
            true => self.some::<1>()?[0],
            false => 0,
        };
        let part = match flags & PART != 0 {
            true => Some([self.number(true)?, self.number(true)?]),
            false => None,
        };
        let shape = LineShape::ALL.get(usize::from(flags & SHAPE)).copied();
        Some(LanePoint {
            at: last.wrapping_add(by),
            value,
            shape: shape.unwrap_or_default(),
            bend,
            steps,
            part,
            ..Default::default()
        })
    }
}

/// A chunk's points as they were, not yet checked and without ids. Of one
/// that breaks off, what's before the break.
pub(super) fn unpack(bytes: &[u8]) -> Option<Vec<LanePoint>> {
    let mut from = Bytes(bytes);
    if from.some()? != [VERSION] {
        return None;
    }
    let n = from.whole()?.min(MOST as u64) as usize;
    let mut out: Vec<LanePoint> = Vec::with_capacity(n);
    while out.len() < n {
        match from.point(out.last().map_or(0, |p| p.at)) {
            Some(p) => out.push(p),
            None => break,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn point() -> impl Strategy<Value = LanePoint> {
        let value = prop_oneof![any::<f64>(), any::<f32>().prop_map(f64::from)];
        let bend = prop_oneof![Just(0.0), -1.0..1.0f64, Just(0.5)];
        let steps = prop_oneof![Just(0u8), any::<u8>()];
        let part = prop::option::of([0.0..1.0f64, 0.0..1.0f64]);
        let all = (any::<i64>(), value, 0usize..6, bend, steps, part);
        all.prop_map(|(at, value, s, bend, steps, part)| LanePoint {
            part,
            at,
            value,
            shape: LineShape::ALL[s],
            bend,
            steps,
            ..Default::default()
        })
    }

    type Bits = (i64, u64, LineShape, u64, u8, Option<[u64; 2]>);

    fn bits(p: &LanePoint) -> Bits {
        let part = p.part.map(|p| p.map(f64::to_bits));
        (
            p.at,
            p.value.to_bits(),
            p.shape,
            p.bend.to_bits(),
            p.steps,
            part,
        )
    }

    proptest! {
        /// To the last bit, in any order.
        #[test]
        fn points_come_back_as_they_were(points in prop::collection::vec(point(), 0..=CHUNK)) {
            // A NaN's bits can change on the way through an f32.
            let points: Vec<_> = points.into_iter().filter(|p| !p.value.is_nan()).collect();
            let back = unpack(&pack(&points)).unwrap();
            prop_assert_eq!(
                back.iter().map(bits).collect::<Vec<_>>(),
                points.iter().map(bits).collect::<Vec<_>>()
            );
        }

        /// Any bytes at all, and a good chunk that's cut short or changed.
        #[test]
        fn any_bytes_are_read_without_harm(
            junk in prop::collection::vec(any::<u8>(), 0..200),
            points in prop::collection::vec(point(), 1..20),
            cut in any::<prop::sample::Index>(),
            put in any::<u8>(),
        ) {
            let _ = unpack(&junk);
            let mut b = pack(&points);
            let i = cut.index(b.len());
            prop_assert!(unpack(&b[..i]).is_none_or(|p| p.len() < points.len()));
            b[i] = put;
            prop_assert!(unpack(&b).is_none_or(|p| p.len() <= MOST));
        }
    }
}
