//! What is played of a recording to follow the song (ADR-0012): which of its
//! frames is heard at each of the song's samples, and so which file the
//! engine reads and where in it.
//!
//! Where the tempo is even under a clip its sound is the recording at one
//! speed (of a long one, only the minutes around the clip), shared by every
//! clip at that speed; at the speed and pitch it was recorded, that's the
//! recording itself. Where the tempo isn't even, a stretch of the
//! recording is laid along the song's map. Clips cut from one take and still
//! where they were read one such file, so a cut in it is never heard; its
//! ends are at whole bars, so trimming a clip rarely needs a new one.

use crate::tempo::{grain_quarters, nearest};
use crate::{Clip, Recorded, Repeat, TempoMap, GRAINS_PER_QUARTER};
use std::collections::HashMap;
use std::sync::Arc;

/// Most points a sound's map is given.
const MAX_POINTS: usize = 60_000;
/// A file laid along the map starts and ends at a multiple of this.
const PIECE: i64 = 4 * GRAINS_PER_QUARTER;
/// A recording at another speed is made in as many of these, in seconds of
/// it, as its clips need: all of a song's take, not all of a day's.
const BLOCK: i64 = 300;
/// A loop the engine takes round itself may end up this far off the beat,
/// in seconds; one that would drift further is written out whole.
const DRIFT: f64 = 0.0005;
/// Two ways of counting the same frames may differ by this much.
const SAME: f64 = 0.25;

/// What the engine reads for a clip, and where in it the clip starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Course {
    pub sound: Sound,
    /// In samples of the sound.
    pub offset: i64,
    /// What the engine repeats of it, if anything.
    pub repeat: Repeat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    /// The recording itself.
    Recording,
    /// Its frames `from..to` (or to its end), `speed` times as fast.
    Even { speed: f64, from: u64, to: u64 },
    /// A stretch of it along the song's map.
    Along(Arc<Along>),
}

impl Sound {
    /// The recording's frames it's made of; more, if it isn't sure.
    pub fn window(&self) -> (i64, i64) {
        let whole = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        match self {
            Sound::Recording => (0, i64::MAX),
            Sound::Even { from, to, .. } => (whole(*from), whole(*to)),
            Sound::Along(a) if a.repeat.length > 0 => (a.repeat.from, a.repeat.end()),
            Sound::Along(a) => {
                let long = a.points.last().map_or(0, |p| whole(p.0));
                (a.from, a.from.saturating_add(long))
            }
        }
    }
}

/// A stretch of a recording laid along the song's map.
#[derive(Debug, Clone, PartialEq)]
pub struct Along {
    /// The song sample it starts at.
    pub starts: i64,
    /// The first of the recording's frames it plays; in a loop, counted from
    /// the loop's start.
    pub from: i64,
    /// The recording's frames that go round.
    pub repeat: Repeat,
    /// `(frames of the recording, samples of the song)` from its start on,
    /// both growing; between two points it plays evenly.
    pub points: Vec<(u64, u64)>,
}

impl Along {
    /// Which of the recording's frames is `frame` frames into it.
    pub fn frame(&self, frame: u64) -> i64 {
        let at = self.from.saturating_add_unsigned(frame);
        if self.repeat.length > 0 {
            self.repeat.from + at.rem_euclid(self.repeat.length)
        } else {
            at
        }
    }
}

/// A following clip's content against the song. Places in it (`u`) are in
/// grains; in a loop they count on through the passes from where its first
/// full one starts.
struct Reading<'a> {
    recorded: &'a Recorded,
    speed: f64,
    map: &'a TempoMap,
    /// The song's grain where `u` is 0.
    base: i64,
    repeat: Repeat,
    window: (i64, i64),
    transpose: i8,
}

/// Clip `c` playing its recording evenly from frame `at` (between frames,
/// as recorded), its loop's ends `repeat`, where the clips sharing its file
/// need the frames `window`.
fn evenly(
    (speed, transpose): (f64, i8),
    at: f64,
    repeat: Option<(f64, f64)>,
    window: (f64, f64),
    rate: u32,
) -> Course {
    let as_it_is = speed == 1.0 && transpose == 0;
    let block = BLOCK as f64 * f64::from(rate);
    let from = if as_it_is {
        0.0
    } else {
        (window.0.max(0.0) / block).floor() * block
    };
    let sound = if as_it_is {
        Sound::Recording
    } else {
        Sound::Even {
            speed,
            from: from as u64,
            to: ((window.1 / block).ceil().max(1.0) * block).max(from + block) as u64,
        }
    };
    let place = |x: f64| nearest((x - from) / speed);
    let mut course = Course {
        sound,
        offset: place(at).max(0),
        repeat: Repeat::default(),
    };
    if let Some((from, end)) = repeat {
        let r = &mut course.repeat;
        r.from = place(from).max(0);
        r.length = nearest((end - from) / speed).max(1);
        course.offset = course.offset.clamp(r.from, r.from + r.length - 1);
    }
    course
}

impl<'a> Reading<'a> {
    fn of(c: &'a Clip, map: &'a TempoMap) -> Option<Reading<'a>> {
        let (p, recorded) = (c.place?, c.recorded.as_ref()?);
        let first = if p.repeat.length > 0 {
            p.offset - p.repeat.from
        } else {
            p.offset
        };
        Some(Reading {
            recorded,
            speed: c.stretch.speed,
            map,
            base: p.at - first,
            repeat: p.repeat,
            window: (first, first.saturating_add(p.length)),
            transpose: c.stretch.transpose,
        })
    }

    fn looped(&self) -> bool {
        self.repeat.length > 0
    }

    /// Which pass a place is in, and where in the content.
    fn content(&self, u: i64) -> (i64, i64) {
        if self.looped() {
            let r = self.repeat;
            (u.div_euclid(r.length), r.from + u.rem_euclid(r.length))
        } else {
            (0, u)
        }
    }

    /// The recording's frame at a place in its content.
    fn frame(&self, content: f64) -> f64 {
        self.speed * self.recorded.frames(content)
    }

    fn whole(&self, content: i64) -> i64 {
        nearest(self.frame(content as f64))
    }

    /// The recording's frames counted on through the passes.
    fn count(&self, u: i64) -> i64 {
        let (pass, content) = self.content(u);
        if !self.looped() {
            return self.whole(content);
        }
        let from = self.whole(self.repeat.from);
        let round = (self.whole(self.repeat.end()) - from).max(1);
        pass.saturating_mul(round) + self.whole(content) - from
    }

    /// The song's sample at a place, and parts of one.
    fn sample(&self, u: i64) -> f64 {
        self.map.frame(grain_quarters(self.base + u))
    }

    /// Where the speed changes between two places, or a pass begins.
    fn breaks(&self, from: i64, to: i64) -> Vec<i64> {
        let song = self.map.changes_between(self.base + from, self.base + to);
        let mut out: Vec<i64> = song.map(|g| g - self.base).collect();
        if self.looped() {
            let r = self.repeat;
            let inside: Vec<i64> = self.recorded.changes(r.from, r.end()).collect();
            // However many passes there are, no more points than are kept.
            let (first, last) = (from.div_euclid(r.length), to.div_euclid(r.length));
            let room = MAX_POINTS as i64 / (last - first + 1);
            let each = (inside.len() as i64 / room.max(1) + 1) as usize;
            for pass in first..=last {
                let at = pass * r.length;
                out.push(at);
                out.extend(inside.iter().step_by(each).map(|x| at + x - r.from));
            }
            out.retain(|u| *u > from && *u < to);
        } else {
            out.extend(self.recorded.changes(from, to));
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// How fast it plays just after a place.
    fn speed_at(&self, u: i64) -> f64 {
        let (_, content) = self.content(u);
        let song = self.map.bpm_from(self.base + u);
        self.speed * (song / self.recorded.bpm_at(content))
    }

    /// The one speed it plays at between two places, if it does.
    fn even(&self, from: i64, to: i64) -> Option<f64> {
        let breaks = self.breaks(from, to);
        let speed = self.speed_at(from);
        let round = if self.looped() {
            self.frame(self.repeat.end() as f64) - self.frame(self.repeat.from as f64)
        } else {
            0.0
        };
        let steady = |speed: f64| {
            let pass = round / speed;
            let passes = (to - from) as f64 / self.repeat.length.max(1) as f64;
            let adrift = (pass - pass.round()).abs() * passes;
            !self.looped() || (pass >= 1.0 && adrift <= DRIFT * f64::from(self.map.rate()))
        };
        if breaks.iter().all(|&u| self.speed_at(u) == speed) {
            return steady(speed).then_some(speed);
        }
        if self.looped() {
            return None;
        }
        // Recorded along this very stretch of the song: as it is.
        let ahead = |u: i64| self.frame(u as f64) / self.speed - self.sample(u);
        let first = ahead(from);
        let same = breaks.iter().chain([&to]);
        let same = same.into_iter().all(|&u| (ahead(u) - first).abs() <= SAME);
        same.then_some(self.speed)
    }

    /// Clip `c` at one speed, sharing its file with what else plays between
    /// two places.
    fn evenly(&self, c: &Clip, speed: f64, (from, to): (i64, i64)) -> Course {
        let (_, content) = self.content(self.window.0);
        // From the clip's own sample, which is a whole one.
        let late = c.start as f64 - self.sample(self.window.0);
        let at = self.frame(content as f64) + late * speed;
        let f = |g: i64| self.frame(g as f64);
        let round = self
            .looped()
            .then(|| (f(self.repeat.from), f(self.repeat.end())));
        let window = round.unwrap_or((f(from), f(to)));
        let how = (speed, self.transpose);
        evenly(how, at, round, window, self.map.rate())
    }

    /// What's between two places, laid along the song's map.
    fn along(&self, from: i64, to: i64) -> Along {
        let (first, starts) = (self.count(from), nearest(self.sample(from)));
        let mut points = vec![(0u64, 0u64)];
        let breaks = self.breaks(from, to);
        let every = breaks.len() / MAX_POINTS + 1;
        let kept = breaks.iter().step_by(every).chain([&to]);
        for &u in kept {
            let point = (
                (self.count(u) - first).max(0) as u64,
                (nearest(self.sample(u)) - starts).max(0) as u64,
            );
            let last = points[points.len() - 1];
            if point.0 > last.0 && point.1 > last.1 {
                points.push(point);
            }
        }
        let mut repeat = Repeat::default();
        if self.looped() {
            repeat.from = self.whole(self.repeat.from);
            repeat.length = (self.whole(self.repeat.end()) - repeat.from).max(1);
        }
        Along {
            starts,
            from: first,
            repeat,
            points,
        }
    }
}

impl Clip {
    /// Which of its recording's frames is heard at a song sample (between
    /// frames, for drawing).
    pub fn recording_frame(&self, sample: f64, map: &TempoMap) -> f64 {
        let Some(r) = Reading::of(self, map) else {
            let into = sample - self.start as f64;
            let whole = into.floor();
            return (self.source_at(whole as i64) as f64 + into - whole) * self.stretch.speed;
        };
        let u = map.quarter(sample) * GRAINS_PER_QUARTER as f64 - r.base as f64;
        let content = if r.looped() {
            r.repeat.from as f64 + u.rem_euclid(r.repeat.length as f64)
        } else {
            u
        };
        r.frame(content)
    }

    /// The stretch of its recording it plays, in frames: every pass of a
    /// loop together.
    pub fn recording_window(&self, map: &TempoMap) -> (i64, i64) {
        let Some(r) = Reading::of(self, map) else {
            let (from, to) = if self.is_looped() {
                (self.repeat.from, self.repeat.end())
            } else {
                (self.offset, self.offset.saturating_add(self.length))
            };
            let frame = |s: i64| nearest(s as f64 * self.stretch.speed);
            return (frame(from), frame(to));
        };
        if r.looped() {
            (r.whole(r.repeat.from), r.whole(r.repeat.end()))
        } else {
            (r.whole(r.window.0), r.whole(r.window.1))
        }
    }

    /// How its speed compares with its recording's between its start and
    /// its end: the slowest and the fastest it goes.
    pub fn speeds(&self, map: &TempoMap) -> (f64, f64) {
        let Some(r) = Reading::of(self, map) else {
            return (self.stretch.speed, self.stretch.speed);
        };
        let first = r.speed_at(r.window.0);
        let breaks = r.breaks(r.window.0, r.window.1);
        let all = breaks.into_iter().map(|u| r.speed_at(u));
        all.fold((first, first), |(a, b), s| (a.min(s), b.max(s)))
    }
}

/// What the engine reads for each of a track's clips, in their order.
pub fn courses(clips: &[Clip], map: &TempoMap) -> Vec<Course> {
    // Those that don't follow, as they were placed: in samples at their speed.
    let plain = |c: &Clip| {
        let speed = c.stretch.speed;
        let frames = |from: i64, to: i64| (from as f64 * speed, to as f64 * speed);
        let (at, end) = frames(c.offset, c.offset.saturating_add(c.length));
        let round = c.is_looped().then(|| frames(c.repeat.from, c.repeat.end()));
        let how = (speed, c.stretch.transpose);
        evenly(how, at, round, round.unwrap_or((at, end)), map.rate())
    };
    let mut out: Vec<Course> = clips.iter().map(plain).collect();
    // Clips that play the same recording at the same place in the song.
    type Take<'a> = (&'a str, i64, u64, i8);
    let mut takes: HashMap<Take, Vec<(usize, Reading)>> = HashMap::new();
    for (i, c) in clips.iter().enumerate().filter(|(_, c)| !c.is_midi()) {
        let Some(r) = Reading::of(c, map) else {
            continue;
        };
        let (from, to) = r.window;
        if r.looped() {
            out[i] = match r.even(from, to) {
                Some(speed) => r.evenly(c, speed, (from, to)),
                None => on(c, &Arc::new(r.along(from, to))),
            };
            continue;
        }
        let take = (
            c.asset.as_str(),
            r.base,
            r.speed.to_bits(),
            c.stretch.transpose,
        );
        takes.entry(take).or_default().push((i, r));
    }
    for (_, mut parts) in takes {
        parts.sort_by_key(|(i, r)| (r.window, *i));
        let mut k = 0;
        while k < parts.len() {
            // Those that touch or lie over each other are one stretch.
            let (from, mut to) = parts[k].1.window;
            let mut end = k + 1;
            while let Some((_, r)) = parts.get(end) {
                if r.window.0 > to || r.recorded != parts[k].1.recorded {
                    break;
                }
                to = to.max(r.window.1);
                end += 1;
            }
            let r = &parts[k].1;
            match r.even(from, to) {
                Some(speed) => {
                    for (i, r) in &parts[k..end] {
                        out[*i] = r.evenly(&clips[*i], speed, (from, to));
                    }
                }
                None => {
                    let whole = |g: i64| g.div_euclid(PIECE) * PIECE;
                    let first = whole(from - GRAINS_PER_QUARTER).max(0);
                    let last = whole(to + GRAINS_PER_QUARTER) + PIECE;
                    let along = Arc::new(r.along(first, last));
                    for (i, _) in &parts[k..end] {
                        out[*i] = on(&clips[*i], &along);
                    }
                }
            }
            k = end;
        }
    }
    out
}

/// Where clip `c` starts in a file laid along the song.
fn on(c: &Clip, along: &Arc<Along>) -> Course {
    Course {
        sound: Sound::Along(along.clone()),
        offset: (c.start - along.starts).max(0),
        repeat: Repeat::default(),
    }
}

#[cfg(test)]
mod tests;
