//! Writing automation (ADR-0014 §6): what a hand did to a control while the
//! song played, made into points of its lane.
//!
//! A [`Ride`] takes the hand's places as the engine saw them, one after the
//! other, and keeps only the points a line needs to stay within what an ear
//! can tell (0.07 dB on a fader). It works as they come in, so ten minutes of
//! moves need no more memory than their points, and stopping has nothing left
//! to thin. Going over a stretch again, as cycling does, writes over it.
//!
//! [`Ride::spans`] then lays the ride into the lane as it is *now*: what's
//! outside the ride plays exactly as before, whatever happened to the lane
//! in the meantime. All of it is along the setting's travel, like the lane.

pub mod cuts;
pub mod moved;

use crate::lanes;
use bl_dsp::automation::{Curve, Shape, Travel};
use bl_dsp::taper::SILENT_DB;
use bl_model::{grain_quarters, to_grain, LanePoint, LineShape, TempoMap, MAX_LANE_PLACE};

/// What a strip's controls do to its lanes while the song plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WriteMode {
    /// Nothing.
    #[default]
    Read,
    /// Write while a hand is on it, then go back to the lane.
    Touch,
    /// Write from the first touch until the song stops.
    Latch,
    /// Write everything from play to stop, touched or not.
    Write,
    /// While a hand is on it, push the lane up or down.
    Trim,
}

impl WriteMode {
    pub const ALL: [WriteMode; 5] = [
        WriteMode::Read,
        WriteMode::Touch,
        WriteMode::Latch,
        WriteMode::Write,
        WriteMode::Trim,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            WriteMode::Read => "read",
            WriteMode::Touch => "touch",
            WriteMode::Latch => "latch",
            WriteMode::Write => "write",
            WriteMode::Trim => "trim",
        }
    }

    pub fn parse(s: &str) -> Option<WriteMode> {
        let named = |m: &WriteMode| m.as_str().eq_ignore_ascii_case(s.trim());
        WriteMode::ALL.into_iter().find(named)
    }

    /// Whether it goes on writing after the hand has let go.
    pub fn stays(self) -> bool {
        matches!(self, WriteMode::Latch | WriteMode::Write)
    }
}

/// After a ride the line is back where it was in this many seconds.
pub const RETURN: f64 = 0.1;

/// No song is this long, in samples.
const FAR: f64 = 1e12;

/// How far from what the hand did the line may be, along the travel. Half
/// again as far would still keep a fader within 0.1 dB.
fn near(travel: Travel, pos: f64, trim: bool) -> f64 {
    const DB: f64 = 0.07;
    match travel {
        // Added to a lane that can be anywhere: near enough at -60 dB.
        Travel::Level { .. } if trim => 1.5e-4,
        Travel::Level { top } => {
            let db = travel.from_pos(pos);
            if !db.is_finite() {
                // As near as anywhere at the bottom of the fader.
                return DB * travel.to_pos(SILENT_DB + 1.0);
            }
            let to = |db: f64| (travel.to_pos(db) - pos).abs();
            // At the top there's nowhere further up to go.
            let up = if db + DB > top {
                f64::INFINITY
            } else {
                to(db + DB)
            };
            up.min(to(db - DB)).max(1e-6)
        }
        _ => 5e-4,
    }
}

/// The lines from one point that go near enough to every place since.
#[derive(Debug, Clone, Copy)]
struct Cone {
    from: (f64, f64),
    last: (f64, f64),
    low: f64,
    high: f64,
}

impl Cone {
    fn new(from: (f64, f64)) -> Cone {
        Cone {
            from,
            last: from,
            low: f64::NEG_INFINITY,
            high: f64::INFINITY,
        }
    }

    /// Take in one more place, if some line still goes near all of them. It
    /// stays between `floor` and 1: cut off there later, it would lean.
    fn takes(&mut self, (x, y): (f64, f64), near: f64, floor: f64) -> bool {
        let long = x - self.from.0;
        if long <= 0.0 {
            return false;
        }
        let low = self.low.max(((y - near).max(floor) - self.from.1) / long);
        let high = self.high.min(((y + near).min(1.0) - self.from.1) / long);
        if low > high {
            return false;
        }
        (self.low, self.high, self.last) = (low, high, (x, y));
        true
    }

    /// Where the best of those lines is at the last place.
    fn end(&self) -> (f64, f64) {
        let long = self.last.0 - self.from.0;
        if long <= 0.0 {
            return self.last;
        }
        let steep = ((self.last.1 - self.from.1) / long).clamp(self.low, self.high);
        (self.last.0, self.from.1 + steep * long)
    }
}

/// A stretch that was written: points along the travel (or how far off the
/// lane, for a trim), each later than the one before.
#[derive(Debug, Clone, PartialEq)]
struct Stretch {
    points: Vec<(i64, f64)>,
    /// Up to and with here.
    end: i64,
}

impl Stretch {
    fn from(&self) -> i64 {
        self.points.first().map_or(self.end, |p| p.0)
    }

    fn at(&self, place: i64, stepped: bool, map: &TempoMap) -> f64 {
        let after = self.points.partition_point(|p| p.0 <= place);
        let Some(&(x0, y0)) = after.checked_sub(1).and_then(|i| self.points.get(i)) else {
            return self.points.first().map_or(0.0, |p| p.1);
        };
        match self.points.get(after) {
            Some(&(x1, y1)) if !stepped => {
                let (x, x0, x1) = (frame(map, place), frame(map, x0), frame(map, x1));
                y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0)
            }
            _ => y0,
        }
    }

    /// What's before `place`, and what's after `to`, of one this long.
    fn without(self, (place, to): (i64, i64), stepped: bool, map: &TempoMap) -> [Option<Self>; 2] {
        let before = (self.from() < place).then(|| {
            let end = self.end.min(place - 1);
            let mut points: Vec<_> = self.points.clone();
            points.retain(|p| p.0 <= end);
            if points.last().is_some_and(|p| p.0 < end) && !stepped {
                points.push((end, self.at(end, stepped, map)));
            }
            Stretch { points, end }
        });
        let after = (self.end > to).then(|| {
            let start = self.from().max(to + 1);
            let mut points = vec![(start, self.at(start, stepped, map))];
            points.extend(self.points.iter().filter(|p| p.0 > start));
            Stretch {
                points,
                end: self.end,
            }
        });
        [before, after]
    }
}

fn frame(map: &TempoMap, grain: i64) -> f64 {
    map.frame(grain_quarters(grain))
}

fn grain(map: &TempoMap, frame: f64) -> i64 {
    to_grain(map.quarter(frame)).clamp(0, MAX_LANE_PLACE)
}

/// What a hand did to one control while the song played.
#[derive(Debug, Clone)]
pub struct Ride {
    travel: Travel,
    trim: bool,
    /// The run it's in: the song playing on without a jump.
    run: Option<u32>,
    cone: Option<Cone>,
    now: Vec<(i64, f64)>,
    /// Apart from each other, in order.
    done: Vec<Stretch>,
}

impl Ride {
    /// One that says where the control is, or with `trim` how far it is from
    /// its lane. A switch or a choice can't be pushed up or down.
    pub fn new(travel: Travel, trim: bool) -> Ride {
        Ride {
            travel,
            trim: trim && !travel.is_stepped(),
            run: None,
            cone: None,
            now: Vec::new(),
            done: Vec::new(),
        }
    }

    pub fn travel(&self) -> &Travel {
        &self.travel
    }

    pub fn is_trim(&self) -> bool {
        self.trim
    }

    /// Whether `run` is the one it was last seen in.
    pub fn is_in(&self, run: u32) -> bool {
        self.run == Some(run)
    }

    pub fn is_empty(&self) -> bool {
        self.now.is_empty() && self.done.is_empty()
    }

    /// How many points it has so far.
    pub fn len(&self) -> usize {
        self.done.iter().map(|s| s.points.len()).sum::<usize>() + self.now.len()
    }

    /// The control was at `pos` when the song was at `at` (in samples).
    /// Another `run`, or going back, starts a new stretch.
    pub fn seen(&mut self, run: u32, at: f64, pos: f64, map: &TempoMap) {
        if !(0.0..=FAR).contains(&at) || !pos.is_finite() {
            return;
        }
        let floor = if self.trim { -1.0 } else { 0.0 };
        let pos = pos.clamp(floor, 1.0);
        if self.run != Some(run) || self.cone.is_some_and(|c| at < c.last.0) {
            self.rest(map);
            self.run = Some(run);
        }
        let Some(cone) = &mut self.cone else {
            self.now.push((grain(map, at), pos));
            self.cone = Some(Cone::new((at, pos)));
            return;
        };
        if at - cone.last.0 < 0.5 {
            return;
        }
        if self.travel.is_stepped() {
            let settled = |p| self.travel.from_pos(p);
            if settled(pos) != settled(cone.last.1) {
                push(&mut self.now, (grain(map, at), pos));
            }
            cone.last = (at, pos);
            return;
        }
        let near = near(self.travel, pos, self.trim);
        if !cone.takes((at, pos), near, floor) {
            let end = cone.end();
            push(&mut self.now, (grain(map, end.0), end.1));
            *cone = Cone::new(end);
            cone.takes((at, pos), near, floor);
        }
    }

    /// The stretch being written ends: the song stopped or jumped, or the
    /// tempo is about to change (`map` is the one that was in force).
    pub fn rest(&mut self, map: &TempoMap) {
        self.run = None;
        let Some(cone) = self.cone.take() else { return };
        let (at, pos) = cone.end();
        let end = grain(map, at);
        if !self.travel.is_stepped() {
            push(&mut self.now, (end, pos));
        }
        let points = std::mem::take(&mut self.now);
        // Never before its last point, even if `map` isn't the one that was
        // there when it started.
        let end = points.last().map_or(end, |p| p.0.max(end));
        let new = Stretch { points, end };
        self.paint(new, map);
    }

    /// Put a stretch over what was written before.
    fn paint(&mut self, new: Stretch, map: &TempoMap) {
        let over = (new.from(), new.end);
        let first = self.done.partition_point(|s| s.end < over.0);
        let last = self.done.partition_point(|s| s.from() <= over.1);
        let stepped = self.travel.is_stepped();
        let mut put = Vec::with_capacity(3);
        let mut after = None;
        for s in self.done.drain(first..last.max(first)) {
            let [b, a] = s.without(over, stepped, map);
            put.extend(b);
            after = a.or(after);
        }
        put.push(new);
        put.extend(after);
        self.done.splice(first..first, put);
    }

    /// The ride laid into the lane as it is now: stretches to draw anew, in
    /// order and apart. `fixed` is the setting's own value, for a lane with
    /// no points; `comes_back` is whether the line goes back to it then (it
    /// always goes back to a lane that has points). The lane ends up with at
    /// most `most` points.
    pub fn spans(
        &self,
        lane: &[LanePoint],
        fixed: f64,
        comes_back: bool,
        map: &TempoMap,
        most: usize,
    ) -> Vec<Span> {
        let mut whole = self.clone();
        whole.rest(map);
        let line = Line::new(lane, self.travel, fixed, map);
        let mut ride = whole.done;
        let written: usize = ride.iter().map(|s| s.points.len()).sum();
        // Usually all of it fits; if not, a looser line with fewer points.
        let under = |p: &&LanePoint| {
            let i = ride.partition_point(|s| s.end < p.at);
            ride.get(i).is_some_and(|s| s.from() <= p.at)
        };
        let outside = lane.len() - lane.iter().filter(under).count();
        let mut room = most.saturating_sub(outside + 4 * ride.len()).max(most / 20);
        for _ in 0..8 {
            if written > room {
                ride = looser(&ride, room, written, self.travel, map);
            }
            let spans = line.lay(&ride, self.trim, comes_back);
            let gone = |p: &&LanePoint| spans.iter().any(|s| (s.from..=s.to).contains(&p.at));
            let stay = lane.len() - lane.iter().filter(gone).count();
            let new: usize = spans.iter().map(|s| s.points.len()).sum();
            if stay + new <= most {
                return spans;
            }
            room = room.min(written) / 2;
        }
        Vec::new()
    }
}

/// The value of a place on the travel, as a point holds it. The last bit of
/// a fader's travel reads as silence, but a line through it goes on.
fn stored(travel: Travel, pos: f64) -> f64 {
    let value = travel.from_pos(pos);
    if value.is_finite() || !matches!(travel, Travel::Level { .. }) {
        return value;
    }
    let per_db = travel.to_pos(SILENT_DB + 1.0);
    SILENT_DB + pos.clamp(0.0, 1.0) / per_db
}

/// Later than the last, or in its place.
fn push(points: &mut Vec<(i64, f64)>, p: (i64, f64)) {
    while points.last().is_some_and(|l| l.0 >= p.0) {
        points.pop();
    }
    points.push(p);
}

fn looser(
    ride: &[Stretch],
    room: usize,
    written: usize,
    travel: Travel,
    map: &TempoMap,
) -> Vec<Stretch> {
    let share = |n: usize| (n * room / written.max(1)).max(2);
    ride.iter()
        .map(|s| {
            let line: Vec<(f64, f64)> = s.points.iter().map(|p| (frame(map, p.0), p.1)).collect();
            let keep = lanes::thinned(&line, near(travel, 0.7, false), share(line.len()));
            Stretch {
                points: keep.into_iter().map(|i| s.points[i]).collect(),
                end: s.end,
            }
        })
        .collect()
}

pub use bl_model::WrittenSpan as Span;

/// How a line gets to a value and back again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    pub shape: LineShape,
    /// For stairs.
    pub steps: u8,
    /// How long it takes, in grains; not at all for a jump.
    pub over: i64,
}

impl Transition {
    /// As quick as a line goes back after a ride, from a place on.
    pub fn quick(at: i64, map: &TempoMap) -> Transition {
        let by = RETURN * f64::from(map.rate());
        Transition {
            shape: LineShape::Linear,
            steps: 0,
            over: (grain(map, frame(map, at) + by) - at).max(1),
        }
    }
}

/// A stretch of a lane set to one value, from `from` to `to` or, without,
/// to the lane's next point. The transitions are inside it, so nothing
/// outside changes. `fixed` is the setting's own value, for a lane with no
/// points.
pub fn fill(
    lane: &[LanePoint],
    travel: Travel,
    fixed: f64,
    (from, to): (i64, Option<i64>),
    value: f64,
    by: Transition,
    map: &TempoMap,
) -> Span {
    let line = Line::new(lane, travel, fixed, map);
    let from = from.clamp(0, MAX_LANE_PLACE - 1);
    let next = || lane.iter().map(|p| p.at).find(|at| *at > from);
    let to = to.or_else(next).map(|t| t.clamp(from + 1, MAX_LANE_PLACE));
    let jump = travel.is_stepped() || by.shape == LineShape::Hold || by.over <= 0;
    let pos = travel.to_pos(value);
    let most = to.map_or(MAX_LANE_PLACE - from, |t| (t - from) / 2);
    let over = if jump { 0 } else { by.over.min(most) };
    let turn = |at: i64, pos: f64| LanePoint {
        shape: by.shape,
        steps: by.steps,
        ..line.point(at, pos, by.shape)
    };
    let mut span = line.begin(from);
    if over > 0 {
        span.points.push(turn(from, line.pos(from)));
    }
    let there = from + over;
    span.points.push(line.point(there, pos, LineShape::Linear));
    span.to = there;
    if let Some(to) = to {
        if over > 0 {
            span.points.push(turn(to - over, pos));
        } else if to - 1 > from {
            span.points.push(line.point(to - 1, pos, LineShape::Hold));
        }
        span = line.end(span, to);
    }
    tidy(&mut span);
    span
}

/// What to do to the values of some points, along the setting's travel, so
/// that a fader's go as far as a hand would push them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reshape {
    /// How far from `around` they are, times this.
    pub scale: f64,
    pub around: f64,
    /// All up by this.
    pub offset: f64,
    /// The first down by this and the last up by it, those between in
    /// proportion.
    pub tilt: f64,
}

impl Default for Reshape {
    fn default() -> Self {
        Reshape {
            scale: 1.0,
            around: 0.0,
            offset: 0.0,
            tilt: 0.0,
        }
    }
}

impl Reshape {
    /// Where a point goes that's this far along them all (0 to 1).
    pub fn pos(&self, pos: f64, along: f64) -> f64 {
        let y = self.around + (pos - self.around) * self.scale;
        let y = y + self.offset + self.tilt * (2.0 * along - 1.0);
        if y.is_nan() {
            pos
        } else {
            y.clamp(0.0, 1.0)
        }
    }

    /// Points in order; their places, shapes and ids stay.
    pub fn apply(&self, points: &mut [LanePoint], travel: Travel, map: &TempoMap) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let (a, b) = (frame(map, first.at), frame(map, last.at));
        for p in points {
            let along = if b > a {
                (frame(map, p.at) - a) / (b - a)
            } else {
                0.5
            };
            let was = travel.to_pos(p.value);
            let pos = self.pos(was, along);
            if (pos - was).abs() > 1e-9 {
                p.value = f64::from(stored(travel, pos) as f32);
            }
        }
    }
}

/// A lane as it is, to be laid into.
struct Line<'a> {
    points: &'a [LanePoint],
    curve: Option<Curve>,
    travel: Travel,
    /// Along the travel, where there's no lane.
    fixed: f64,
    map: &'a TempoMap,
}

/// The line between two of a lane's points.
#[derive(Debug, Clone, Copy)]
enum Piece {
    /// Nothing changes: before the first point, after the last.
    Flat(f64),
    /// From this knot to the next.
    From(usize),
}

impl<'a> Line<'a> {
    fn new(points: &'a [LanePoint], travel: Travel, fixed: f64, map: &'a TempoMap) -> Line<'a> {
        Line {
            points,
            curve: lanes::curve(points, travel, map),
            travel,
            fixed: travel.to_pos(fixed),
            map,
        }
    }

    fn pos(&self, place: i64) -> f64 {
        let at = frame(self.map, place);
        self.curve
            .as_ref()
            .map_or(self.fixed, |c| c.pos(at, &mut 0))
    }

    /// The last point at or before a place.
    fn before(&self, place: i64) -> Option<usize> {
        self.points
            .partition_point(|p| p.at <= place)
            .checked_sub(1)
    }

    fn piece(&self, place: i64) -> Piece {
        match self.before(place) {
            Some(i) if i + 1 < self.points.len() && self.curve.is_some() => Piece::From(i),
            _ => Piece::Flat(self.pos(place)),
        }
    }

    /// The shape and bend from a point on, as played.
    fn shape(&self, i: usize) -> (Shape, f64) {
        if self.travel.is_stepped() {
            return (Shape::Hold, 0.0);
        }
        let p = &self.points[i];
        (lanes::shape(p), p.bend)
    }

    /// Whether what's left of a piece that's cut at `place` needs more than
    /// a point there to go on as it did.
    fn curved(&self, place: i64) -> bool {
        let Piece::From(i) = self.piece(place) else {
            return false;
        };
        let (shape, bend) = self.shape(i);
        let straight = shape == Shape::Hold || (shape == Shape::Linear && bend == 0.0);
        !straight && self.pos(self.points[i].at) != self.end_of(i)
    }

    fn end_of(&self, i: usize) -> f64 {
        self.travel.to_pos(self.points[i + 1].value)
    }

    fn held(&self, i: Option<usize>) -> bool {
        i.is_some_and(|i| self.shape(i).0 == Shape::Hold)
    }

    fn point(&self, at: i64, pos: f64, shape: LineShape) -> LanePoint {
        let shape = if self.travel.is_stepped() {
            LineShape::Hold
        } else {
            shape
        };
        // Finer than an f32 nobody hears, and it takes twice the room.
        let value = stored(self.travel, pos) as f32;
        LanePoint {
            shape,
            ..LanePoint::new(at, f64::from(value))
        }
    }

    /// Points that go on as the lane does from `a` to just before `b`, with
    /// `off` added along the travel. `off` has points at both.
    fn again(&self, a: i64, b: i64, off: &[(i64, f64)], out: &mut Vec<LanePoint>) {
        let still = off.windows(2).all(|w| w[0].1 == w[1].1);
        let by = off.first().map_or(0.0, |o| o.1);
        let mut x = a;
        while x < b {
            let piece = self.piece(x);
            let i = self.before(x);
            // To the next point of the lane.
            let next = i.map_or(0, |i| i + 1);
            let end = self.points.get(next).map_or(b, |p| p.at.clamp(x, b));
            let end = if end <= x { b } else { end };
            if let Piece::From(i) = piece {
                let p = &self.points[i];
                let (from, to) = (self.travel.to_pos(p.value) + by, self.end_of(i) + by);
                let inside = |y: f64| (0.0..=1.0).contains(&y);
                if p.at == x && end == self.points[i + 1].at && still && inside(from) && inside(to)
                {
                    let mut p = p.clone();
                    p.id = Default::default();
                    if by != 0.0 {
                        p.value = self.point(x, from, p.shape).value;
                    }
                    out.push(p);
                    x = end;
                    continue;
                }
            }
            self.pieces(piece, (x, end), off, out);
            x = end;
        }
    }

    /// Part of one piece, cut at the stairs' edges and where `off` turns.
    fn pieces(
        &self,
        piece: Piece,
        (a, b): (i64, i64),
        off: &[(i64, f64)],
        out: &mut Vec<LanePoint>,
    ) {
        let (fa, fb) = (frame(self.map, a), frame(self.map, b));
        let mut cuts = vec![a];
        cuts.extend(off.iter().map(|o| o.0).filter(|&x| x > a && x < b));
        let level: Box<dyn Fn(f64) -> f64> = match piece {
            Piece::Flat(y) => Box::new(move |_| y),
            Piece::From(i) => {
                let (shape, _) = self.shape(i);
                let (f0, f1) = (
                    frame(self.map, self.points[i].at),
                    frame(self.map, self.points[i + 1].at),
                );
                if matches!(shape, Shape::Stairs(_)) {
                    let way = lanes::way(&self.points[i]);
                    let edges = way.stairs().filter(|x| *x < 1.0);
                    // A grain on, so the sums agree it's the next stair.
                    let edges = edges.map(|x| grain(self.map, f0 + (f1 - f0) * x) + 1);
                    cuts.extend(edges.filter(|&x| x > a && x < b));
                }
                let y0 = self.travel.to_pos(self.points[i].value);
                let by = self.end_of(i) - y0;
                let mut way = lanes::way(&self.points[i]);
                way.shape = shape; // a switch only ever holds
                Box::new(move |f| y0 + by * way.come((f - f0) / (f1 - f0)))
            }
        };
        cuts.push(b);
        cuts.sort_unstable();
        cuts.dedup();
        let flat = match piece {
            Piece::Flat(_) => true,
            Piece::From(i) => matches!(self.shape(i).0, Shape::Hold | Shape::Stairs(_)),
        };
        let at = |x: i64| off_at(off, x, self.map);
        for w in cuts.windows(2) {
            let (x, y) = (w[0], w[1]);
            let (fx, fy) = (frame(self.map, x), frame(self.map, y));
            let (ox, oy) = (at(x), at(y));
            let start = level(fx);
            let line = |f: f64| {
                let along = if fy > fx { (f - fx) / (fy - fx) } else { 0.0 };
                let base = if flat {
                    start
                } else {
                    level(f.min(fb).max(fa))
                };
                (base + ox + (oy - ox) * along).clamp(0.0, 1.0)
            };
            if flat && ox == oy {
                out.push(self.point(x, line(fx), LineShape::Hold));
                continue;
            }
            if let (Piece::From(i), true) = (piece, ox == 0.0 && oy == 0.0) {
                out.push(self.part_of(i, (x, y), line(fx)));
                continue;
            }
            out.push(self.point(x, line(fx), LineShape::Linear));
            let mut put = |f: f64| {
                let g = grain(self.map, f);
                if g > x && g < y {
                    out.push(self.point(g, line(f), LineShape::Linear));
                }
            };
            halve((fx, fy), &line, self.travel, 14, &mut put);
            if flat && y - 1 > x {
                // The next may be a jump away.
                out.push(self.point(y - 1, line(fy), LineShape::Linear));
            }
        }
    }

    /// What's left from `x` to `y` of the line from the lane's `i`th point to
    /// the next: the same shape, but only that part of it.
    fn part_of(&self, i: usize, (x, y): (i64, i64), pos: f64) -> LanePoint {
        let p = &self.points[i];
        let (f0, f1) = (
            frame(self.map, p.at),
            frame(self.map, self.points[i + 1].at),
        );
        let [a, b] = p.part.unwrap_or([0.0, 1.0]);
        let u = |g: i64| (a + (b - a) * (frame(self.map, g) - f0) / (f1 - f0)).clamp(a, b);
        let bent = p.shape != LineShape::Linear || p.bend != 0.0;
        LanePoint {
            bend: p.bend,
            part: bent.then(|| [u(x), u(y)]),
            ..self.point(x, pos, p.shape)
        }
    }

    fn lay(&self, ride: &[Stretch], trim: bool, comes_back: bool) -> Vec<Span> {
        let stepped = self.travel.is_stepped();
        let empty = self.points.is_empty() || self.curve.is_none();
        let mut spans: Vec<Span> = Vec::new();
        let mut now: Option<Span> = None;
        for (n, s) in ride.iter().enumerate() {
            let (first, end) = (s.from(), s.end);
            let mut span = match now.take() {
                Some(s) => s,
                None => self.begin(first),
            };
            let out = &mut span.points;
            if trim {
                self.again(first, end, &s.points, out);
                let y = self.pos(end) + s.points.last().map_or(0.0, |p| p.1);
                out.push(self.point(end, y, LineShape::Linear));
            } else {
                let line = s.points.iter();
                out.extend(line.map(|p| self.point(p.0, p.1, LineShape::Linear)));
            }
            span.to = end;
            let next = ride.get(n + 1).map(Stretch::from);
            if empty && !comes_back {
                // It stays, until the next.
                if let Some(next) = next.filter(|n| *n - 1 > end) {
                    let y = s.points.last().map_or(0.0, |p| p.1);
                    span.points.push(self.point(next - 1, y, LineShape::Linear));
                }
                if next.is_some() {
                    now = Some(span);
                } else {
                    spans.push(span);
                }
                continue;
            }
            let back = if stepped {
                end
            } else {
                let by = RETURN * f64::from(self.map.rate());
                grain(self.map, frame(self.map, end) + by).max(end + 1)
            };
            let back = back.min(MAX_LANE_PLACE);
            if next.is_some_and(|n| n <= back + 1) {
                now = Some(span);
                continue;
            }
            if !self.curved(back) {
                spans.push(self.end(span, back));
                continue;
            }
            let after = self.before(back).map_or(back, |i| self.points[i + 1].at);
            if let Some(next) = next.filter(|n| *n <= after) {
                self.again(back, next - 1, &[], &mut span.points);
                let y = self.pos(next - 1);
                span.points.push(self.point(next - 1, y, LineShape::Linear));
                now = Some(span);
                continue;
            }
            spans.push(self.end(span, back));
        }
        spans.extend(now);
        for s in &mut spans {
            tidy(s);
        }
        spans
    }

    /// The end of a span: from `back` the lane goes on as it did.
    fn end(&self, mut span: Span, back: i64) -> Span {
        let before = self.before(back);
        if self.curved(back) {
            let after = before.map_or(back, |i| self.points[i + 1].at);
            self.again(back, after, &[], &mut span.points);
            span.to = after - 1;
            return span;
        }
        let shape = if self.held(before) {
            LineShape::Hold
        } else {
            LineShape::Linear
        };
        span.points.push(self.point(back, self.pos(back), shape));
        span.to = back;
        span
    }

    /// The start of a span whose ride starts at `first`: what the lane did
    /// just before it, kept.
    fn begin(&self, first: i64) -> Span {
        let mut span = Span {
            from: first,
            to: first,
            points: Vec::new(),
        };
        let Some(a) = first.checked_sub(1).filter(|a| *a >= 0) else {
            return span;
        };
        let i = self.before(a);
        if self.held(i) && i.is_some_and(|i| i + 1 < self.points.len()) {
            return span;
        }
        span.from = a;
        if self.curved(a) {
            let start = i.map_or(a, |i| self.points[i].at);
            span.from = start;
            self.again(start, a, &[], &mut span.points);
        }
        span.points
            .push(self.point(a, self.pos(a), LineShape::Linear));
        span
    }
}

/// In order, one to a place (the later one), none outside.
fn tidy(s: &mut Span) {
    let mut out: Vec<LanePoint> = Vec::with_capacity(s.points.len());
    for p in s.points.drain(..) {
        while out.last().is_some_and(|l| l.at >= p.at) {
            out.pop();
        }
        out.push(p);
    }
    s.points = out;
}

fn off_at(off: &[(i64, f64)], place: i64, map: &TempoMap) -> f64 {
    let after = off.partition_point(|o| o.0 <= place);
    match (after.checked_sub(1).map(|i| off[i]), off.get(after)) {
        (Some((x0, y0)), Some(&(x1, y1))) if y0 != y1 => {
            let (x, x0, x1) = (frame(map, place), frame(map, x0), frame(map, x1));
            y0 + (y1 - y0) * (x - x0) / (x1 - x0)
        }
        (Some((_, y)), _) | (None, Some(&(_, y))) => y,
        (None, None) => 0.0,
    }
}

/// Where to look between two points: more at the start, where a bend can be
/// steepest.
const LOOK: [f64; 9] = [0.004, 0.02, 0.06, 0.125, 0.25, 0.375, 0.5, 0.7, 0.85];

/// Say where between `a` and `b` points are needed for straight lines to stay
/// near `line`, in order.
fn halve(
    (a, b): (f64, f64),
    line: &impl Fn(f64) -> f64,
    travel: Travel,
    deep: u8,
    put: &mut impl FnMut(f64),
) {
    let (ya, yb) = (line(a), line(b));
    let off = |x: f64| (ya + (yb - ya) * x - line(a + (b - a) * x)).abs();
    // As near as anywhere between them: the fader's law has corners.
    let tight = near(travel, ya, false).min(near(travel, yb, false));
    let fine = |x: f64| off(x) <= near(travel, line(a + (b - a) * x), false).min(tight);
    // Closer together than a step nothing is heard.
    if deep == 0 || b - a <= 32.0 || LOOK.into_iter().all(fine) {
        return;
    }
    let mid = 0.5 * (a + b);
    halve((a, mid), line, travel, deep - 1, put);
    put(mid);
    halve((mid, b), line, travel, deep - 1, put);
}

#[cfg(test)]
mod tests;
