//! A lane whose song is put in another order (M6 piece 10).
//!
//! Every stretch plays what it played, and the points in it keep their ids.
//! Where a line is cut two points hold it: one that arrives where the line
//! was, a grain before the edge, and one on the other side that goes on from
//! there. They're marked as an arrangement's own ([`PointId::seam`]), so
//! when both sides lie beside each other again, and nobody has changed
//! either, they go and the line is whole.
//!
//! [`super::cuts`] moves stretches of lanes too, under a clip. It lays them
//! in as new points, so what comes back isn't quite the lane that left: a
//! clip carried off and back by hand may do that, a section mustn't.

use super::Line;
use crate::lanes;
use bl_dsp::automation::Travel;
use bl_model::{Block, Landing, LanePoint, LineShape, PointId, TempoMap, GRAINS_PER_TICK};

/// The lane's points in the new order; one that's new has no id, or only
/// [`PointId::seam`]. `travel` is `None` for a lane that waits for its
/// plugin: nobody knows how its line goes, so its points move and that's all.
pub fn arranged(
    points: &[LanePoint],
    travel: Option<Travel>,
    old: &TempoMap,
    new: &TempoMap,
    landings: &[Landing],
) -> Vec<LanePoint> {
    if points.is_empty() {
        return Vec::new();
    }
    let line = travel.map(|t| Line::new(points, t, 0.0, old));
    let mut out = Vec::with_capacity(points.len() + 4 * landings.len());
    for l in landings {
        let Some((from, to)) = l.of else { continue };
        let grain = |t: i64| t.saturating_mul(GRAINS_PER_TICK);
        let (x, y) = (grain(from), grain(to));
        let by = grain(l.at) - x;
        let first = points.partition_point(|p| p.at < x);
        let last = points.partition_point(|p| p.at < y);
        let start = out.len();
        if let Some(line) = &line {
            if points.get(first).is_none_or(|p| p.at != x) {
                out.push(line.onward(x));
            }
        }
        for p in &points[first..last] {
            let id = match (l.copy, p.id.is_seam()) {
                (false, _) => p.id.clone(),
                (true, true) => PointId::seam(),
                (true, false) => PointId::default(),
            };
            out.push(LanePoint { id, ..p.clone() });
        }
        if let Some(line) = line.as_ref().filter(|_| to != Block::END) {
            if let Some(end) = out.last_mut() {
                let arrives = line.until(y, end);
                out.extend(arrives);
            }
        }
        for p in &mut out[start..] {
            p.at += by;
        }
    }
    if let Some(travel) = travel {
        heal(&mut out, travel, new);
    }
    out
}

fn u(p: &LanePoint) -> [f64; 2] {
    p.part.unwrap_or([0.0, 1.0])
}

fn bent(p: &LanePoint) -> bool {
    p.shape != LineShape::Hold && (p.shape != LineShape::Linear || p.bend != 0.0)
}

impl Line<'_> {
    /// Goes on from `x` as the lane does there.
    fn onward(&self, x: i64) -> LanePoint {
        let id = PointId::seam();
        let Some(i) = self.before(x) else {
            // Before its first point it is where that is.
            let value = self.points[0].value;
            return LanePoint {
                id,
                shape: LineShape::Hold,
                ..LanePoint::new(x, value)
            };
        };
        let p = &self.points[i];
        if self.held(Some(i)) || self.level(i) {
            return LanePoint {
                id,
                shape: LineShape::Hold,
                ..LanePoint::new(x, p.value)
            };
        }
        let next = self.points[i + 1].at;
        let rest = self.part_of(i, (x, next), self.pos(x));
        LanePoint {
            id,
            steps: p.steps,
            // To the very end it had.
            part: rest.part.map(|[from, _]| [from, u(p)[1]]),
            ..rest
        }
    }

    /// Whether it stays where the `i`th point is until the next, whatever
    /// its shape. One that's part of a shape is cut as that, level or not:
    /// it may belong to a part that isn't.
    fn level(&self, i: usize) -> bool {
        let (p, next) = (&self.points[i], self.points.get(i + 1));
        next.is_none_or(|n| p.part.is_none() && n.value as f32 == p.value as f32)
    }

    /// What ends a stretch that's cut at `y`, after its last point `end`: the
    /// line arrives and stays. Nothing if it stays anyway.
    fn until(&self, y: i64, end: &mut LanePoint) -> Option<LanePoint> {
        if self.travel.is_stepped() || end.shape == LineShape::Hold || end.at >= y - 1 {
            return None;
        }
        let i = self.before(y - 1)?;
        let value = match self.points.get(i + 1) {
            _ if self.level(i) => self.points[i].value,
            None => return None,
            // Up to the next point there's nothing to cut.
            Some(n) if n.at == y => n.value,
            Some(_) => {
                if bent(end) {
                    let [_, to] = u(&self.part_of(i, (self.points[i].at, y), 0.0));
                    end.part = Some([u(end)[0], to]);
                }
                self.point(y, self.pos(y), LineShape::Hold).value
            }
        };
        Some(LanePoint {
            id: PointId::seam(),
            shape: LineShape::Hold,
            ..LanePoint::new(y - 1, value)
        })
    }
}

/// Take out the points an arrangement put in that say nothing any more.
fn heal(points: &mut Vec<LanePoint>, travel: Travel, map: &TempoMap) {
    let same = |a: f64, b: f64| {
        a == b || a as f32 == b as f32 || (travel.to_pos(a) - travel.to_pos(b)).abs() < 1e-7
    };
    let held = |p: &LanePoint| travel.is_stepped() || p.shape == LineShape::Hold;
    // Whether the straight line between two goes through the third.
    let on = |l: &LanePoint, m: &LanePoint, n: &LanePoint| {
        let f = |p: &LanePoint| super::frame(map, p.at);
        let (a, b) = (travel.to_pos(l.value), travel.to_pos(n.value));
        let along = (f(m) - f(l)) / (f(n) - f(l)).max(1e-9);
        (a + (b - a) * along - travel.to_pos(m.value)).abs() < 2e-6
    };
    let mut rest = std::mem::take(points);
    loop {
        let had = rest.len();
        let mut out: Vec<LanePoint> = Vec::with_capacity(had);
        let mut i = 0;
        while let Some(p) = rest.get(i) {
            let (next, then) = (rest.get(i + 1), rest.get(i + 2));
            i += 1;
            if !p.id.is_seam() {
                out.push(p.clone());
                continue;
            }
            let Some(l) = out.last_mut() else {
                // Before the first point it's there anyway.
                let gone = p.part.is_none() && next.is_some_and(|n| same(n.value, p.value));
                if !gone {
                    out.push(p.clone());
                }
                continue;
            };
            if held(l) {
                if !(held(p) && same(l.value, p.value)) {
                    out.push(p.clone());
                }
                continue;
            }
            let Some(n) = next else {
                // Where a part of a curve ends has to stay: it may be cut again.
                if !(same(l.value, p.value) && l.part.or(p.part).is_none()) {
                    out.push(p.clone());
                }
                continue;
            };
            // It arrives, and what comes a grain later is there too.
            let arrives = held(p) && n.at == p.at + 1 && same(p.value, n.value);
            if arrives && !n.id.is_seam() {
                continue;
            }
            if arrives {
                let one = (l.shape, l.bend, l.steps) == (n.shape, n.bend, n.steps);
                let level = |t: &LanePoint| {
                    l.part.or(n.part).is_none() && same(l.value, n.value) && same(n.value, t.value)
                };
                let whole = match then {
                    Some(t) if level(t) => true,
                    _ if held(n) => then.is_none() && l.part.is_none() && same(l.value, n.value),
                    None => false,
                    Some(t) if bent(l) => {
                        let ([_, a], [b, _]) = (u(l), u(n));
                        one && (a - b).abs() < 1e-9 && t.at > n.at
                    }
                    Some(t) => one && on(l, n, t),
                };
                if whole {
                    if n.part.is_some() {
                        let part = [u(l)[0], u(n)[1]];
                        l.part = (part != [0.0, 1.0]).then_some(part);
                    }
                    i += 1;
                    continue;
                }
            }
            // Straight on, or level where a curve goes nowhere. Not after
            // part of a shape, even a level one: how long that is says how
            // much of the shape it has.
            let level = same(l.value, p.value) && same(p.value, n.value);
            let straight = !bent(l) && !held(p) && !bent(p) && on(l, p, n);
            if !(straight || (level && l.part.or(p.part).is_none())) {
                out.push(p.clone());
            }
        }
        rest = out;
        if rest.len() == had {
            break;
        }
    }
    *points = rest;
}

/// The law of a lane's setting, for [`arranged`].
pub fn law(n: Option<&bl_model::NodeSnapshot>, lane: &bl_model::Lane) -> Option<Travel> {
    match n {
        Some(n) => lanes::travel(&lane.target, lanes::plugins(n)),
        None => lanes::travel(&lane.target, std::iter::empty()),
    }
}

#[cfg(test)]
mod tests;
