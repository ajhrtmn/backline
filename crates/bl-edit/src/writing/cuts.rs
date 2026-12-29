//! Stretches of lanes taken elsewhere (plan §2v): a lane split at a place,
//! and a stretch of one cut out, copied or moved, along the song or to
//! another setting.
//!
//! What's outside the stretches plays as before, and what's laid in plays
//! what it did where it came from: a curve that's cut is still that part of
//! that curve. Between two settings a value keeps its place along the
//! control's travel.

use super::{stored, tidy, Line, Span};
use bl_dsp::automation::Travel;
use bl_model::{LanePoint, LineShape, TempoMap, MAX_LANE_PLACE};

/// A lane to take stretches from or to lay them in. `fixed` is the
/// setting's own value, for one with no points.
pub struct Laid<'a>(Line<'a>);

impl<'a> Laid<'a> {
    pub fn new(points: &'a [LanePoint], travel: Travel, fixed: f64, map: &'a TempoMap) -> Laid<'a> {
        Laid(Line::new(points, travel, fixed, map))
    }

    /// Whether it's the same everywhere.
    pub fn is_still(&self) -> bool {
        self.0.points.windows(2).all(|w| w[0].value == w[1].value)
    }

    /// What it's at there, as a value of a setting with the law `law`.
    pub fn value_for(&self, at: i64, law: &Travel) -> f64 {
        law.from_pos(self.0.pos(at))
    }
}

/// A stretch to be made anew, from `from` to just before `to` (grains).
#[derive(Clone, Copy)]
pub struct Patch<'a> {
    pub from: i64,
    pub to: i64,
    /// What plays there now: this stretch of that lane, as long or stretched
    /// to fit. Without, what was there is taken out and the line goes
    /// straight across.
    pub of: Option<(&'a Laid<'a>, i64, i64)>,
    /// What's laid in keeps its seconds, as under a clip that keeps its own
    /// time; otherwise its beats. The same unless the tempo changes.
    pub by_time: bool,
}

/// New points where the line is at these places already: nothing changes.
pub fn split(lane: &Laid, places: &[i64]) -> Vec<Span> {
    let line = &lane.0;
    let mut at: Vec<i64> = places
        .iter()
        .map(|a| (*a).clamp(0, MAX_LANE_PLACE))
        .collect();
    at.sort_unstable();
    at.dedup();
    at.retain(|a| line.points.binary_search_by_key(a, |p| p.at).is_err());
    let mut out = Vec::new();
    let mut rest = &at[..];
    while let Some(&first) = rest.first() {
        if !line.curved(first) {
            out.push(Span {
                from: first,
                to: first,
                points: vec![line.going_on(first)],
            });
            rest = &rest[1..];
            continue;
        }
        // The whole piece anew, in as many as there are places in it.
        let i = line.before(first).unwrap_or(0);
        let (a, b) = (line.points[i].at, line.points[i + 1].at);
        let inside = rest.partition_point(|x| *x < b);
        let mut points = Vec::new();
        let mut from = a;
        for to in rest[..inside].iter().copied().chain([b]) {
            line.again(from, to, &[], &mut points);
            from = to;
        }
        rest = &rest[inside..];
        let to = b - 1;
        out.push(Span {
            from: a,
            to,
            points,
        });
    }
    out
}

/// A stretch by itself for a setting with the law `law`, its places counted
/// from its start: what a lane with these points plays is what was there.
pub fn taken(lane: &Laid, (from, to): (i64, i64), law: &Travel) -> Vec<LanePoint> {
    let (from, to) = (from.clamp(0, MAX_LANE_PLACE), to.clamp(0, MAX_LANE_PLACE));
    if to <= from {
        return Vec::new();
    }
    let mut out = lane.0.part(from, to, law);
    out.iter_mut()
        .for_each(|p| p.at = (p.at - from).min(to - from - 1));
    let mut s = Span {
        from: 0,
        to: to - from,
        points: out,
    };
    tidy(&mut s);
    s.points
}

/// The lane with these stretches made anew, the later over the earlier:
/// what to draw, in order and apart. Nothing if it all stays as it is.
pub fn patched(lane: &Laid, patches: &[Patch]) -> Vec<Span> {
    let line = &lane.0;
    let mut runs: Vec<(i64, i64, usize)> = Vec::new();
    for (n, p) in patches.iter().enumerate() {
        let (a, b) = (
            p.from.clamp(0, MAX_LANE_PLACE),
            p.to.clamp(0, MAX_LANE_PLACE),
        );
        if a < b {
            paint(&mut runs, (a, b, n));
        }
    }
    if line.points.is_empty() && patches.iter().all(|p| p.of.is_none()) {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut now: Option<Span> = None;
    for (n, &(a, b, k)) in runs.iter().enumerate() {
        let first = !n.checked_sub(1).is_some_and(|n| runs[n].1 == a);
        let next = runs.get(n + 1).map(|r| r.0);
        let last = next != Some(b);
        let nothing_there = line.before(b - 1) == a.checked_sub(1).and_then(|a| line.before(a));
        if first && last && now.is_none() && nothing_there && patches[k].of.is_none() {
            continue; // no points to take out
        }
        let mut span = now.take().unwrap_or_else(|| line.begin(a));
        match patches[k].of {
            Some((from, x, y)) => {
                let p = &patches[k];
                let there = Fit {
                    from: (x, y),
                    to: (p.from, p.to),
                    time: p.by_time.then_some(line.map),
                };
                let (x, y) = (there.back(a), there.back(b));
                if x < y {
                    let mut new = from.0.part(x, y, &line.travel);
                    for p in &mut new {
                        p.at = there.on(p.at).clamp(a, b - 1);
                    }
                    span.points.extend(new);
                }
            }
            None => line.across((a, b), (first, last), &mut span),
        }
        span.to = b - 1;
        if !last {
            now = Some(span);
            continue;
        }
        if b >= MAX_LANE_PLACE {
            spans.push(span);
            continue;
        }
        // As far as the lane has to be made anew behind it.
        let after = match line.before(b) {
            Some(i) if line.curved(b) => line.points[i + 1].at,
            _ => b,
        };
        match next.filter(|n| n - 1 <= after) {
            Some(next) => {
                line.again(b, next - 1, &[], &mut span.points);
                let y = line.pos(next - 1);
                span.points.push(line.point(next - 1, y, LineShape::Linear));
                now = Some(span);
            }
            None => spans.push(line.end(span, b)),
        }
    }
    spans.iter_mut().for_each(tidy);
    for n in 0..spans.len() {
        spans[n].points = line.lean(&spans, n);
    }
    spans.retain(|s| !line.has(s));
    spans
}

/// Put a stretch over the ones before.
fn paint(all: &mut Vec<(i64, i64, usize)>, new: (i64, i64, usize)) {
    let first = all.partition_point(|s| s.1 <= new.0);
    let last = all.partition_point(|s| s.0 < new.1);
    let mut put = Vec::with_capacity(3);
    if first < last {
        let left = all[first];
        put.extend((left.0 < new.0).then_some((left.0, new.0, left.2)));
    }
    put.push(new);
    if first < last {
        let right = all[last - 1];
        put.extend((right.1 > new.1).then_some((new.1, right.1, right.2)));
    }
    all.splice(first..last.max(first), put);
}

/// Places of one stretch as those of another.
struct Fit<'a> {
    from: (i64, i64),
    to: (i64, i64),
    /// By seconds, and not by beats.
    time: Option<&'a TempoMap>,
}

impl Fit<'_> {
    fn go(&self, at: i64, from: (i64, i64), to: (i64, i64)) -> i64 {
        if let Some(map) = self.time {
            if at == from.0 || at == from.1 {
                return if at == from.0 { to.0 } else { to.1 };
            }
            let f = |at: i64| super::frame(map, at);
            let long = (f(from.1) - f(from.0)).max(1e-9);
            let by = (f(at) - f(from.0)) * (f(to.1) - f(to.0)) / long;
            return super::grain(map, f(to.0) + by);
        }
        let (long, new) = (from.1.saturating_sub(from.0), to.1.saturating_sub(to.0));
        let by = at.saturating_sub(from.0);
        if long == new {
            return to.0.saturating_add(by);
        }
        let by = by as f64 * (new as f64 / long.max(1) as f64);
        to.0.saturating_add(by.round() as i64)
    }

    fn on(&self, at: i64) -> i64 {
        self.go(at, self.from, self.to)
    }

    fn back(&self, at: i64) -> i64 {
        self.go(at, self.to, self.from).clamp(0, MAX_LANE_PLACE)
    }
}

impl Line<'_> {
    /// A point where the line is, that goes on as it does. Not where it's
    /// curved.
    fn going_on(&self, at: i64) -> LanePoint {
        let shape = if self.held(self.before(at)) {
            LineShape::Hold
        } else {
            LineShape::Linear
        };
        self.point(at, self.pos(at), shape)
    }

    /// What plays from `a` to just before `b`, as points for a setting with
    /// the law `to`. The last is at `b` if the line moves until there.
    fn part(&self, a: i64, b: i64, to: &Travel) -> Vec<LanePoint> {
        let mut out = Vec::new();
        self.again(a, b, &[], &mut out);
        if self.travel.is_stepped() {
            out.iter_mut().for_each(|p| p.shape = LineShape::Hold);
        }
        if out.last().is_some_and(|p| p.shape != LineShape::Hold) {
            out.push(self.point(b, self.pos(b), LineShape::Linear));
        }
        if self.travel == *to {
            return out;
        }
        if to.is_stepped() && !self.travel.is_stepped() {
            return self.switched((a, b), &out, to);
        }
        for p in &mut out {
            p.value = f64::from(stored(*to, self.travel.to_pos(p.value)) as f32);
        }
        out
    }

    /// The same for a switch or a choice: a point wherever the line has come
    /// to another of what it can be.
    fn switched(&self, (a, b): (i64, i64), line: &[LanePoint], to: &Travel) -> Vec<LanePoint> {
        const PARTS: i64 = 32;
        let is = |x: i64| to.from_pos(self.pos(x));
        let mut now = is(a);
        let point = |at: i64, value: f64| LanePoint {
            shape: LineShape::Hold,
            ..LanePoint::new(at, f64::from(value as f32))
        };
        let mut out = vec![point(a, now)];
        for w in line.windows(2) {
            let (mut x, end) = (w[0].at, w[1].at.min(b - 1));
            let step = ((end - x) / PARTS).max(1);
            while x < end {
                let y = (x + step).min(end);
                if is(y) == now {
                    x = y;
                    continue;
                }
                // The first place it's no longer what it was.
                let (mut low, mut high) = (x, y);
                while high - low > 1 {
                    let mid = low + (high - low) / 2;
                    if is(mid) == now {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                now = is(high);
                out.push(point(high, now));
                x = high;
            }
        }
        out
    }

    /// Straight over a stretch that's taken out, from what was just before
    /// it to what comes after. Next to something laid in it stays where the
    /// lane was on its other side.
    fn across(&self, (a, b): (i64, i64), (first, last): (bool, bool), span: &mut Span) {
        let right = self.pos(b);
        let left = match a.checked_sub(1).filter(|a| *a >= 0) {
            Some(a) => self.pos(a),
            None if last => right,
            None => self.pos(0),
        };
        let from = if last && !first { right } else { left };
        let there = first && span.points.last().is_some_and(|p| p.at == a - 1);
        if !there {
            span.points.push(self.point(a, from, LineShape::Linear));
        }
        if !last && !self.travel.is_stepped() && b - 1 > a {
            // The next may be a jump away.
            span.points.push(self.point(b - 1, from, LineShape::Linear));
        }
    }

    /// The point after a span, in the lane as it will be: a later span's, if
    /// that comes first.
    fn next_after<'b>(&'b self, spans: &'b [Span], n: usize) -> Option<&'b LanePoint> {
        let after = |to: i64| self.points.get(self.points.partition_point(|p| p.at <= to));
        let mut next = after(spans[n].to);
        for s in &spans[n + 1..] {
            if next.is_some_and(|p| p.at < s.from) {
                break;
            }
            if let Some(first) = s.points.first() {
                return Some(first);
            }
            next = after(s.to);
        }
        next
    }

    /// The point before a span, likewise.
    fn last_before<'b>(&'b self, spans: &'b [Span], n: usize) -> Option<&'b LanePoint> {
        let before = |from: i64| {
            let i = self.points.partition_point(|p| p.at < from);
            i.checked_sub(1).map(|i| &self.points[i])
        };
        let mut last = before(spans[n].from);
        for s in spans[..n].iter().rev() {
            if last.is_some_and(|p| p.at > s.to) {
                break;
            }
            if let Some(end) = s.points.last() {
                return Some(end);
            }
            last = before(s.from);
        }
        last
    }

    /// A span's points without those that say nothing: between two of the
    /// same value, holding what's held already, or last and where the line
    /// stays anyway.
    fn lean(&self, spans: &[Span], n: usize) -> Vec<LanePoint> {
        let s = &spans[n];
        let same = |a: &LanePoint, b: &LanePoint| a.value as f32 == b.value as f32;
        let mut last = self.last_before(spans, n).cloned();
        let next = self.next_after(spans, n);
        let mut out: Vec<LanePoint> = Vec::with_capacity(s.points.len());
        let hold = |p: &LanePoint| p.shape == LineShape::Hold || self.travel.is_stepped();
        for (n, p) in s.points.iter().enumerate() {
            let follows = s.points.get(n + 1).or(next);
            let says = match (&last, follows) {
                (Some(l), Some(f)) => !(same(l, p) && (same(p, f) || (hold(l) && hold(p)))),
                (Some(l), None) => !same(l, p),
                (None, _) => true,
            };
            if says {
                last = Some(p.clone());
                out.push(p.clone());
            }
        }
        out
    }

    /// Whether the lane is that already.
    fn has(&self, s: &Span) -> bool {
        let a = self.points.partition_point(|p| p.at < s.from);
        let b = self.points.partition_point(|p| p.at <= s.to);
        let have = &self.points[a..b];
        have.len() == s.points.len()
            && have.iter().zip(&s.points).all(|(h, p)| {
                (h.at, h.value as f32, h.shape) == (p.at, p.value as f32, p.shape)
                    && (h.steps, h.bend, h.part) == (p.steps, p.bend, p.part)
            })
    }
}

#[cfg(test)]
mod tests;
