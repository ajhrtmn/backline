//! What an automation lane says at any moment (ADR-0014): the one place
//! that's worked out, for drawing it, for playing it and for the tests.
//!
//! A [`Curve`] is a lane made ready for that: its points at frames of the
//! song and at places along the setting's travel (its control law), so a
//! straight line is straight on the fader, not in dB or in Hz. What's
//! between two points follows the first one's [`Shape`] and bend. Making
//! one allocates; reading it doesn't, and can be done from the audio
//! thread.

use crate::hands::{Hand, Key, Table};
use crate::taper::{db_text, db_to_pos, pan_text, pos_to_db, value_text, SILENT_DB};
use crate::{Law, ParamSpec, MOD_STEP};
use std::sync::Arc;

/// Levels at or below this are silence when played, as they always were.
pub const SILENCE_DB: f64 = -100.0;

/// A setting's control law: where a value sits along its travel, 0 to 1.
/// Shared by its knob or fader, its lane and what plays.
#[derive(Debug, Clone, Copy)]
pub enum Travel {
    /// A level in dB along the fader's taper, up to this.
    Level { top: f64 },
    /// -1 to 1, with more room near the centre.
    Pan,
    /// Off below a half, on from there.
    Switch,
    /// A setting of a plugin we know.
    Setting(&'static ParamSpec),
    /// A setting of an installed plugin, which counts 0 to 1 itself.
    Share,
}

impl PartialEq for Travel {
    fn eq(&self, o: &Travel) -> bool {
        match (self, o) {
            (Travel::Level { top: a }, Travel::Level { top: b }) => a == b,
            (Travel::Setting(a), Travel::Setting(b)) => std::ptr::eq(*a, *b),
            (Travel::Pan, Travel::Pan)
            | (Travel::Switch, Travel::Switch)
            | (Travel::Share, Travel::Share) => true,
            _ => false,
        }
    }
}

fn unit(p: f64) -> f64 {
    if p.is_finite() {
        p.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Where a pan of -1 to 1 sits along the knob.
pub fn pan_to_pos(pan: f64) -> f64 {
    let p = if pan.is_nan() {
        0.0
    } else {
        pan.clamp(-1.0, 1.0)
    };
    0.5 + 0.5 * p.signum() * (p * p).cbrt()
}

pub fn pos_to_pan(pos: f64) -> f64 {
    let x = 2.0 * unit(pos) - 1.0;
    x * x.abs().sqrt()
}

impl Travel {
    pub fn to_pos(&self, v: f64) -> f64 {
        match self {
            Travel::Level { top } => unit(db_to_pos(v) / db_to_pos(*top)),
            Travel::Pan => pan_to_pos(v),
            Travel::Switch => f64::from(u8::from(v >= 0.5)),
            Travel::Setting(s) => f64::from(s.to_pos(v as f32)),
            Travel::Share => unit(v),
        }
    }

    pub fn from_pos(&self, pos: f64) -> f64 {
        let pos = unit(pos);
        match self {
            Travel::Level { top } => pos_to_db(pos * db_to_pos(*top)).min(*top),
            Travel::Pan => pos_to_pan(pos),
            Travel::Switch => f64::from(u8::from(pos >= 0.5)),
            Travel::Setting(s) => f64::from(s.from_pos(pos as f32)),
            Travel::Share => pos,
        }
    }

    /// The value as people read it: "-6.0 dB", "L30", "on", "Pink".
    pub fn text(&self, v: f64) -> String {
        let switch = |on| if on { "on" } else { "off" };
        match self {
            Travel::Level { .. } => format!("{} dB", db_text(v)),
            Travel::Pan => pan_text(v),
            Travel::Switch => switch(v >= 0.5).into(),
            Travel::Setting(s) => match s.law {
                Law::Switch => switch(v >= 0.5).into(),
                Law::Choice(names) => {
                    let name = names.get(v.max(0.0).round() as usize);
                    name.copied().unwrap_or("?").into()
                }
                _ => value_text(v, s.unit),
            },
            Travel::Share => format!("{:.1}%", unit(v) * 100.0),
        }
    }

    /// A value as people type it: a number in the setting's units, or
    /// "-inf", "L30", "C", "on", "Pink", "40%". Put in range. `None` if it
    /// isn't one.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        let number = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let switch = || match text.to_ascii_lowercase().as_str() {
            "on" => Some(1.0),
            "off" => Some(0.0),
            _ => number(text).map(|v| f64::from(u8::from(v >= 0.5))),
        };
        match self {
            Travel::Level { .. } if text.eq_ignore_ascii_case("-inf") => Some(SILENT_DB),
            Travel::Level { top } => number(text).map(|v| v.clamp(SILENT_DB, *top)),
            Travel::Pan => {
                let side = |s: &str| number(s).map(|v| v / 100.0);
                let v = match text.chars().next()? {
                    'c' | 'C' => (text.len() == 1).then_some(0.0),
                    'l' | 'L' => side(&text[1..]).map(|v| -v),
                    'r' | 'R' => side(&text[1..]),
                    _ => number(text),
                };
                v.map(|v| v.clamp(-1.0, 1.0))
            }
            Travel::Switch => switch(),
            Travel::Setting(s) => {
                let v = match s.law {
                    Law::Switch => switch(),
                    Law::Choice(names) => {
                        let named = names.iter().position(|n| n.eq_ignore_ascii_case(text));
                        named.map(|k| k as f64).or_else(|| number(text))
                    }
                    _ => number(text),
                };
                v.map(|v| f64::from(s.clamp(v.clamp(-1e30, 1e30) as f32)))
            }
            Travel::Share => match text.strip_suffix('%') {
                Some(p) => number(p).map(|v| unit(v / 100.0)),
                None => number(text).map(unit),
            },
        }
    }

    /// It has nothing between its values: a switch, or a choice. A lane of
    /// one jumps from value to value whatever its shapes say.
    pub fn is_stepped(&self) -> bool {
        match self {
            Travel::Switch => true,
            Travel::Setting(s) => matches!(s.law, Law::Switch | Law::Choice(_)),
            _ => false,
        }
    }
}

/// How a curve goes from a point to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Linear,
    /// Most of the way early, then levelling off.
    Fast,
    /// Little at first, then all at once.
    Slow,
    /// Slow at both ends.
    SCurve,
    /// Stays, and jumps at the next point.
    Hold,
    /// This many even steps. The last ends in a jump onto the next point.
    Stairs(u8),
}

impl Shape {
    /// How far it has come, 0 to 1, at `along` (0 to 1) the stretch. Bent
    /// by `bend`: up to 1 it gets there sooner, down to -1 later.
    pub fn at(self, along: f64, bend: f64) -> f64 {
        let a = unit(along);
        if a >= 1.0 {
            return 1.0;
        }
        let half_pi = std::f64::consts::FRAC_PI_2;
        let a = match self {
            Shape::Linear => a,
            Shape::Fast => (a * half_pi).sin(),
            Shape::Slow => 1.0 - (a * half_pi).cos(),
            Shape::SCurve => 0.5 - 0.5 * (a * 2.0 * half_pi).cos(),
            Shape::Hold => return 0.0,
            Shape::Stairs(n) => {
                let n = f64::from(n.max(1));
                (a * n).floor() / n
            }
        };
        if bend == 0.0 || !bend.is_finite() {
            return a;
        }
        // In single precision: less than a ten millionth of the way off, in
        // half the time. A song can have thousands of these in a block.
        let power = (-2.5 * bend.clamp(-1.0, 1.0) as f32).exp2();
        f64::from((a as f32).powf(power).min(1.0))
    }
}

/// The part of its shape a line goes along: what's left of one that was cut.
/// So a curve split in two is still those two curves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    from: f64,
    long: f64,
    /// How far the shape has come where the part starts, and what makes the
    /// rest of it a whole way.
    low: f64,
    per: f64,
}

impl Part {
    /// From `from` to `to` (0 to 1) of a shape. `None` when that's all of
    /// it, or nothing.
    pub fn new(shape: Shape, bend: f64, from: f64, to: f64) -> Option<Part> {
        let (from, to) = (unit(from), unit(to));
        if to <= from || (from == 0.0 && to == 1.0) {
            return None;
        }
        let low = shape.at(from, bend);
        let way = shape.at(to, bend) - low;
        (way > 1e-12).then_some(Part {
            from,
            long: to - from,
            low,
            per: 1.0 / way,
        })
    }
}

/// A point of a curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knot {
    /// Frames of the song.
    pub frame: f64,
    /// Along the setting's travel.
    pub pos: f64,
    pub shape: Shape,
    pub bend: f64,
    /// All of the shape without. Not for a hold.
    pub part: Option<Part>,
}

impl Knot {
    /// How far the line has come to the next point, 0 to 1, at `along` (0 to
    /// 1) the stretch between them.
    pub fn come(&self, along: f64) -> f64 {
        let Some(p) = self.part else {
            return self.shape.at(along, self.bend);
        };
        let a = unit(along);
        if a >= 1.0 {
            return 1.0;
        }
        unit((self.shape.at(p.from + p.long * a, self.bend) - p.low) * p.per)
    }

    /// Where each of its stairs ends, 0 to 1 along the stretch to the next
    /// point: all of them, or those in the part that's left. The last is 1.
    pub fn stairs(&self) -> impl Iterator<Item = f64> + '_ {
        let n = match self.shape {
            Shape::Stairs(n) => f64::from(n.max(1)),
            _ => 1.0,
        };
        let (from, long) = self.part.map_or((0.0, 1.0), |p| (p.from, p.long));
        let edge = move |k: f64| (k / n - from) / long;
        let first = (from * n).floor() as u16 + 1;
        // An edge that's a hair from an end is the end.
        (first..=n as u16)
            .map(move |k| edge(f64::from(k)))
            .filter(|x| *x > 1e-9 && *x < 1.0 - 1e-9)
            .chain([1.0])
    }
}

/// Tells whether a curve is still the one something was worked out for,
/// without comparing its points. It holds on to them: by address alone, a new
/// curve in an old one's place in memory would pass for it.
#[derive(Debug, Clone)]
pub struct Which(Arc<[Knot]>);

impl PartialEq for Which {
    fn eq(&self, other: &Which) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A lane ready to be read. Never empty.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    knots: Arc<[Knot]>,
    travel: Travel,
}

impl Curve {
    /// From points in the order of their places. Ones that aren't numbers
    /// are left out, and one that goes back in time is where the last was.
    /// `None` when nothing is left.
    pub fn new(travel: Travel, knots: impl IntoIterator<Item = Knot>) -> Option<Curve> {
        let mut last = f64::NEG_INFINITY;
        let sound = |k: &Knot| k.frame.is_finite() && k.pos.is_finite();
        let knots: Arc<[Knot]> = knots
            .into_iter()
            .filter(sound)
            .map(|mut k| {
                k.frame = k.frame.max(last);
                last = k.frame;
                k.pos = unit(k.pos);
                if travel.is_stepped() {
                    k.pos = travel.to_pos(travel.from_pos(k.pos));
                    k.shape = Shape::Hold;
                }
                if k.shape == Shape::Hold {
                    k.part = None;
                }
                k
            })
            .collect();
        (!knots.is_empty()).then_some(Curve { knots, travel })
    }

    pub fn travel(&self) -> &Travel {
        &self.travel
    }

    pub fn knots(&self) -> &[Knot] {
        &self.knots
    }

    /// Which line it is, for what's kept about it.
    pub fn which(&self) -> Which {
        Which(self.knots.clone())
    }

    /// Where along the setting's travel it is. `hint` is where the last
    /// look was, kept by whoever looks: going on from there costs nothing.
    pub fn pos(&self, frame: f64, hint: &mut usize) -> f64 {
        let k = &*self.knots;
        // The last point at or before the frame.
        let holds = |i: usize| {
            k.get(i).is_some_and(|a| a.frame <= frame)
                && k.get(i + 1).is_none_or(|b| b.frame > frame)
        };
        let i = if holds(*hint) {
            *hint
        } else if holds(hint.saturating_add(1)) {
            *hint + 1
        } else {
            let after = k.partition_point(|a| a.frame <= frame);
            if after == 0 {
                *hint = 0;
                return k.first().map_or(0.0, |a| a.pos);
            }
            after - 1
        };
        *hint = i;
        let Some(a) = k.get(i) else { return 0.0 };
        let Some(b) = k.get(i + 1) else { return a.pos };
        if a.pos == b.pos {
            return a.pos;
        }
        let along = (frame - a.frame) / (b.frame - a.frame);
        a.pos + (b.pos - a.pos) * a.come(along)
    }

    /// The frame from which it may not be where it is at `frame`:
    /// between the two it stays. `hint` as for [`pos`](Self::pos).
    pub fn still_until(&self, frame: f64, hint: &mut usize) -> f64 {
        let here = self.pos(frame, hint);
        let k = &*self.knots;
        let Some(a) = k.get(*hint) else {
            return f64::INFINITY;
        };
        if a.frame > frame {
            return a.frame;
        }
        let Some(b) = k.get(*hint + 1) else {
            return f64::INFINITY;
        };
        match a.shape {
            _ if a.pos == b.pos => b.frame,
            Shape::Hold => b.frame,
            Shape::Stairs(_) => {
                // The next stair up, or this one still: the sums that say
                // where it starts can be a hair off.
                let long = b.frame - a.frame;
                let along = (frame - a.frame) / long;
                let next = a.stairs().find(|x| *x > along).unwrap_or(1.0);
                let at = a.frame + long * next;
                if at > frame && self.pos(at - 1e-6 * long, &mut { *hint }) == here {
                    at.min(b.frame)
                } else {
                    frame
                }
            }
            _ => frame,
        }
    }

    /// The setting's value there, in its own units.
    pub fn value(&self, frame: f64, hint: &mut usize) -> f64 {
        self.travel.from_pos(self.pos(frame, hint))
    }

    /// The same moves as straight lines between values, for a host that
    /// knows only those: never further off than `off` of the travel (but no
    /// closer together than 1/512 of the way between two points), and at
    /// every jump two points at one frame.
    pub fn lines(&self, off: f64) -> Vec<(f64, f64)> {
        let off = off.max(1e-4);
        let mut out = Vec::with_capacity(self.knots.len() * 2);
        let mut put = |frame: f64, pos: f64| {
            let p = (frame, self.travel.from_pos(pos));
            if out.last() != Some(&p) {
                out.push(p);
            }
        };
        for w in self.knots.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            put(a.frame, a.pos);
            let span = b.pos - a.pos;
            if span == 0.0 {
                continue;
            }
            let at = |x: f64| a.pos + span * a.come(x);
            let frame = |x: f64| a.frame + (b.frame - a.frame) * x;
            match a.shape {
                Shape::Hold => put(b.frame, a.pos),
                Shape::Stairs(_) => {
                    let mut from = 0.0;
                    for x in a.stairs() {
                        put(frame(from), at(0.5 * (from + x)));
                        put(frame(x), at(0.5 * (from + x)));
                        from = x;
                    }
                }
                _ => self.halve((0.0, 1.0), &at, off, 9, &mut |x| put(frame(x), at(x))),
            }
        }
        if let Some(k) = self.knots.last() {
            put(k.frame, k.pos);
        }
        out
    }

    /// Say where between `a` and `b` points are needed for lines to be
    /// close enough, in order.
    fn halve(
        &self,
        (a, b): (f64, f64),
        at: &impl Fn(f64) -> f64,
        off: f64,
        deep: u8,
        put: &mut impl FnMut(f64),
    ) {
        let (va, vb) = (self.travel.from_pos(at(a)), self.travel.from_pos(at(b)));
        // From or to silence a line in dB says nothing: go on to the end.
        let near = |x: f64| {
            let on_line = va + (vb - va) * x;
            on_line.is_finite() && (self.travel.to_pos(on_line) - at(a + (b - a) * x)).abs() <= off
        };
        if deep == 0 || [0.25, 0.5, 0.75].into_iter().all(near) {
            return;
        }
        let mid = 0.5 * (a + b);
        self.halve((a, mid), at, off, deep - 1, put);
        put(mid);
        self.halve((mid, b), at, off, deep - 1, put);
    }
}

/// The lanes that hold some of a plugin's settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneSet {
    /// The rate the lanes' frames are counted at.
    pub rate: f64,
    /// Which setting each holds, in the plugin's own numbering.
    pub lanes: Vec<(usize, Arc<Curve>)>,
    /// Where the hands on its settings are found, and by which keys: each
    /// plugin's, the number of its first setting here, and how many it has.
    pub hands: Table,
    pub plugins: Vec<(Key, usize, usize)>,
}

/// The most of one plugin's settings held at once.
const MAX_HELD: usize = 32;

/// The most lanes read for one plugin.
pub const MAX_READ: usize = 256;

/// Reads a [`LaneSet`] on the audio thread, in steps of [`MOD_STEP`]
/// frames lined up with the song, so the settings are the same at any
/// buffer size.
pub struct LaneReader {
    rate: f64,
    hints: [usize; MAX_READ],
    values: [f32; MAX_READ],
    /// The settings a hand is on in this block, and the last value said of
    /// each.
    held: [(usize, Hand, f32); MAX_HELD],
    hands: usize,
}

impl LaneReader {
    pub fn new(rate: f64) -> LaneReader {
        LaneReader {
            rate: f64::from(crate::clamp_rate(rate)),
            hints: [0; MAX_READ],
            values: [f32::NAN; MAX_READ],
            held: [(0, Hand::Off(0.0), f32::NAN); MAX_HELD],
            hands: 0,
        }
    }

    /// First in a block that starts at `at`: see whose hands are on what.
    /// `gone` gets the settings that were let go and that no lane holds:
    /// they're back at their own value.
    pub fn hold(&mut self, set: &LaneSet, at: i64, mut gone: impl FnMut(usize)) {
        let count = set.hands.0.as_ref().map_or(0, |h| h.rt_count());
        if count == 0 && self.hands == 0 {
            return;
        }
        let had = self.held;
        let had = &had[..self.hands];
        self.hands = 0;
        if let Some(h) = set.hands.0.as_ref().filter(|_| count > 0) {
            // Where it's heard from, not the step line before it.
            let at = at as f64 * self.scale(set);
            for (key, first, many) in &set.plugins {
                h.rt_on_plugin(*key, *many, at, |n, hand| {
                    let i = first + n;
                    let lane = set.lanes.iter().take(MAX_READ).any(|l| l.0 == i);
                    if self.hands < MAX_HELD && (lane || matches!(hand, Hand::At(_))) {
                        let said = had.iter().find(|x| x.0 == i).map_or(f32::NAN, |x| x.2);
                        self.held[self.hands] = (i, hand, said);
                        self.hands += 1;
                    }
                });
            }
        }
        for (i, ..) in had {
            if self.held[..self.hands].iter().any(|x| x.0 == *i) {
                continue;
            }
            match set.lanes.iter().take(MAX_READ).position(|l| l.0 == *i) {
                // The lane says it again.
                Some(k) => self.values[k] = f32::NAN,
                None => gone(*i),
            }
        }
    }

    /// Whether there's anything to follow: lanes, or hands.
    pub fn follows(&self, set: &LaneSet) -> bool {
        self.hands > 0 || !set.lanes.is_empty()
    }

    fn scale(&self, set: &LaneSet) -> f64 {
        if set.rate > 0.0 {
            set.rate / self.rate
        } else {
            1.0
        }
    }

    /// Everything is said again at the next step.
    pub fn forget(&mut self) {
        self.values = [f32::NAN; MAX_READ];
        self.held.iter_mut().for_each(|h| h.2 = f32::NAN);
    }

    /// The frame of the song, in the lanes' own, that counts for `at` (one
    /// of the reader's): the step line it's on or after.
    fn line(&self, set: &LaneSet, at: i64) -> f64 {
        let line = at - at.rem_euclid(MOD_STEP as i64);
        line as f64 * self.scale(set)
    }

    /// Be at a frame of the song. `set` gets the settings that aren't what
    /// they were.
    pub fn step(&mut self, set: &LaneSet, at: i64, mut put: impl FnMut(usize, f32)) {
        let frame = self.line(set, at);
        let held = &mut self.held[..self.hands];
        for h in held.iter_mut() {
            if let (i, Hand::At(v), said) = h {
                if v != said {
                    *said = *v;
                    put(*i, *v);
                }
            }
        }
        for (k, (i, c)) in set.lanes.iter().take(MAX_READ).enumerate() {
            if let Some((_, hand, said)) = held.iter_mut().find(|h| h.0 == *i) {
                if let Hand::Off(by) = hand {
                    let pos = c.pos(frame, &mut self.hints[k]) + f64::from(*by);
                    let v = c.travel().from_pos(pos).max(-1e9) as f32;
                    if v != *said {
                        *said = v;
                        put(*i, v);
                    }
                }
                continue;
            }
            // Silence is a level like any other to a plugin.
            let v = c.value(frame, &mut self.hints[k]).max(-1e9) as f32;
            if v != self.values[k] {
                self.values[k] = v;
                put(*i, v);
            }
        }
    }

    /// How many of the next `left` frames can be played before a setting
    /// moves again. At least 1 when `left` is.
    pub fn run(&mut self, set: &LaneSet, at: i64, left: usize) -> usize {
        let into = at.rem_euclid(MOD_STEP as i64);
        let next = MOD_STEP as i64 - into;
        if next as usize >= left {
            return left;
        }
        let frame = self.line(set, at);
        let still = set
            .lanes
            .iter()
            .take(MAX_READ)
            .zip(&mut self.hints)
            .map(|((_, c), h)| c.still_until(frame, h))
            .fold(f64::INFINITY, f64::min);
        // The first line on or after it.
        let scale = if set.rate > 0.0 {
            self.rate / set.rate
        } else {
            1.0
        };
        let lines = ((still - frame) * scale / MOD_STEP as f64 - 1e-6).ceil();
        let frames = lines.clamp(1.0, 1e9) as i64 * MOD_STEP as i64 - into;
        left.min(frames as usize)
    }

    /// What a setting was last said to be; `None` if neither a hand nor a
    /// lane holds it.
    pub fn value(&self, set: &LaneSet, setting: usize) -> Option<f32> {
        let held = self.held[..self.hands].iter().find(|h| h.0 == setting);
        if let Some((_, hand, said)) = held {
            return Some(match hand {
                Hand::At(v) => *v,
                Hand::Off(_) => *said,
            })
            .filter(|v| !v.is_nan());
        }
        let k = set
            .lanes
            .iter()
            .take(MAX_READ)
            .position(|l| l.0 == setting)?;
        Some(self.values[k]).filter(|v| !v.is_nan())
    }
}

#[cfg(test)]
mod tests;
