//! Waveforms on the clips, Pro Tools-style: solid shapes in the clip's
//! colour, one above the other for stereo, as loud as the clip's gain, gain
//! line and fades make them. Zoomed out they're drawn from each file's
//! outline, closer in from its samples, and closest as a line through them.
//!
//! What's on screen and not here yet is asked for ([`Waves::asks`]); the
//! shell reads it in the background and hands it over ([`Waves::put`]). A
//! shape is worked out again only when its clip, its file or the view of it
//! changed.

use bl_edit::overview::{Ask, Made, Overview, PAIR, PIECE};
use bl_edit::{Peaks, Timeline};
use bl_model::{Clip, Patches, TempoMap};
use bl_web::{Fault, Flaws};
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{pos2, Color32, Pos2, Rect, Shape, Stroke};
use std::collections::HashMap;
use std::sync::Arc;

/// Samples kept for close looks, in bytes, beyond what's on screen.
const ROOM: usize = 256 << 20;
/// Lanes shorter than this show both channels as one.
const TWO_LANES: f32 = 40.0;
/// Closer than this many frames a pixel, a line through the samples.
const AS_LINE: f64 = 0.75;
/// Samples further apart than this many points get a dot each.
const DOTS: f64 = 6.0;
/// Columns whose place in the file is worked out together.
const TOGETHER: usize = 16;

struct Piece {
    lanes: Vec<Peaks>,
    used: u64,
}

#[derive(Default)]
struct File {
    outline: Option<Overview>,
    pieces: HashMap<u64, Piece>,
    failed: bool,
    /// The last frame it was wanted in.
    used: u64,
    /// Moves on when there's more of it.
    version: u64,
}

/// Where a clip's wave is on screen: one strip for both channels, or two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strips {
    body: Rect,
    two: bool,
}

/// One of them: the channel it is, if it isn't all of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub channel: Option<usize>,
    middle: f32,
    half: f32,
}

impl Strips {
    fn of(r: Rect, lanes: usize) -> Strips {
        Strips {
            body: Rect::from_min_max(
                pos2(r.left(), r.top() + 3.0),
                pos2(r.right(), r.bottom() - 1.0),
            ),
            two: lanes > 1 && r.height() >= TWO_LANES,
        }
    }

    fn strip(&self, k: usize) -> Strip {
        let h = self.body.height() / if self.two { 2.0 } else { 1.0 };
        Strip {
            channel: self.two.then_some(k),
            middle: self.body.top() + k as f32 * h + h / 2.0,
            half: (h / 2.0 - 0.5).max(0.5),
        }
    }

    /// The one at a height.
    pub fn at(&self, y: f32) -> Strip {
        self.strip(usize::from(self.two && y >= self.body.center().y))
    }
}

impl Strip {
    /// Louder than full scale stops at the edge.
    pub fn y(&self, v: f32) -> f32 {
        self.middle - v.clamp(-1.0, 1.0) * self.half
    }

    pub fn level(&self, y: f32) -> f32 {
        ((self.middle - y) / self.half).clamp(-1.0, 1.0)
    }
}

/// What a shape was made for: the same again needs no work.
#[derive(Clone, PartialEq)]
struct Key {
    r: Rect,
    /// The part of the screen it was cut to.
    from: f32,
    to: f32,
    start: i64,
    origin: f64,
    samples_per_px: f64,
    pixel: f32,
    colour: Color32,
    version: u64,
    whole: bool,
}

struct Drawn {
    key: Key,
    shapes: Vec<Shape>,
    used: u64,
}

/// A recording, as clips with these patches play it.
type Heard = (String, Patches);

#[derive(Default)]
pub struct Waves {
    files: HashMap<Heard, File>,
    drawn: HashMap<String, Drawn>,
    asks: Vec<Ask>,
    frame: u64,
    /// Shapes worked out since the start (for tests and Diagnostics).
    pub made: u64,
}

/// Where a clip is drawn.
pub(crate) struct Spot<'a> {
    /// Its body, and the part of the window that shows.
    pub r: Rect,
    pub shown: Rect,
    pub tl: &'a Timeline,
    /// The lanes' left edge.
    pub left: f32,
    pub colour: Color32,
    /// Where the recording was too loud or misses something, and the colour
    /// that says so.
    pub flaws: Option<&'a Flaws>,
    pub warning: Color32,
}

impl Waves {
    /// Another song: none of this is about it.
    pub fn clear(&mut self) {
        self.files.clear();
        self.drawn.clear();
        self.asks.clear();
    }

    /// Something in the song changed: any clip may look different, and a
    /// file that couldn't be read may be back.
    pub fn song_changed(&mut self) {
        self.drawn.clear();
        self.files.retain(|_, f| !f.failed);
    }

    /// Before the clips are drawn.
    pub(crate) fn begin(&mut self) {
        let last = self.frame;
        self.frame += 1;
        self.asks.clear();
        self.drawn.retain(|_, d| d.used == last);
    }

    /// What this frame could have used and didn't have, first things first.
    pub fn asks(&self) -> &[Ask] {
        &self.asks
    }

    pub fn put(&mut self, ask: Ask, made: Made) {
        // One patch more, and it's another sound: the ones before it go.
        let seen = self.frame.saturating_sub(1);
        self.files.retain(|(asset, patches), f| {
            patches.is_empty() || *asset != ask.asset || *patches == ask.patches || f.used >= seen
        });
        let f = self.files.entry((ask.asset, ask.patches)).or_default();
        f.used = f.used.max(self.frame);
        f.version += 1;
        match (ask.piece, made) {
            (None, Made::Outline(o)) => f.outline = Some(o),
            (Some(k), Made::Piece(lanes)) => {
                let used = self.frame;
                f.pieces.insert(k, Piece { lanes, used });
                self.make_room();
            }
            // The outline will have to do.
            (Some(k), _) => {
                let used = self.frame;
                f.pieces.insert(
                    k,
                    Piece {
                        lanes: Vec::new(),
                        used,
                    },
                );
            }
            _ => f.failed = true,
        }
    }

    /// Let the pieces go that were looked at longest ago, but for the ones
    /// on screen.
    fn make_room(&mut self) {
        let size = |p: &Piece| p.lanes.iter().map(|l| l.len() * 5).sum::<usize>();
        let pieces = self.files.values().flat_map(|f| f.pieces.values());
        let mut held: Vec<(u64, usize)> = pieces.map(|p| (p.used, size(p))).collect();
        held.sort_unstable();
        let mut over = held.iter().map(|h| h.1).sum::<usize>().saturating_sub(ROOM);
        let mut before = 0;
        for (used, size) in held {
            if over == 0 || used + 1 >= self.frame {
                break;
            }
            over = over.saturating_sub(size);
            before = used + 1;
        }
        for f in self.files.values_mut() {
            f.pieces.retain(|_, p| p.used >= before);
        }
    }

    /// Gives where it is, when it's close enough to draw on.
    pub(crate) fn draw(
        &mut self,
        painter: &egui::Painter,
        c: &Clip,
        asset: &str,
        map: &TempoMap,
        spot: &Spot,
    ) -> Option<Strips> {
        let (r, shown) = (spot.r, spot.shown);
        let (from, to) = (r.left().max(shown.left()), r.right().min(shown.right()));
        if asset.is_empty() || to <= from || !r.y_range().intersects(shown.y_range()) {
            return None;
        }
        let look = Look {
            c,
            map,
            spot,
            pixel: 1.0 / painter.pixels_per_point().max(0.25),
        };
        let per_px = c.stretch.speed.max(1e-6) * spot.tl.samples_per_px;
        let heard = (asset.to_string(), c.patches.clone());
        let file = self.files.entry(heard.clone()).or_default();
        file.used = self.frame;
        if file.failed {
            return None;
        }
        let whole = ask_for(
            file,
            &heard,
            &look,
            (from, to),
            per_px,
            self.frame,
            &mut self.asks,
        );
        // Until what was just drawn has been read, the wave as it was.
        let other = |f: &(&Heard, &File)| f.0 .0 == heard.0 && f.0 .1 != heard.1;
        let before = (!whole)
            .then(|| self.files.iter().filter(other).max_by_key(|f| f.1.used))
            .flatten()
            .map(|f| f.1)
            .filter(|f| f.outline.is_some());
        let file = before.or_else(|| self.files.get(&heard))?;
        let outline = file.outline.as_ref()?;
        let strips = look.is_line(per_px).then(|| Strips::of(r, outline.lanes()));
        let key = Key {
            r,
            from,
            to,
            start: c.start,
            origin: spot.tl.origin,
            samples_per_px: spot.tl.samples_per_px,
            pixel: look.pixel,
            colour: spot.colour,
            version: file.version,
            whole,
        };
        let used = self.frame;
        if let Some(d) = self.drawn.get_mut(&c.id.0).filter(|d| d.key == key) {
            d.used = used;
            painter.extend(d.shapes.iter().cloned());
            return strips;
        }
        self.made += 1;
        let shapes = look.shapes(file, outline, from, to, per_px);
        painter.extend(shapes.iter().cloned());
        self.drawn
            .insert(c.id.0.clone(), Drawn { key, shapes, used });
        strips
    }
}

/// Ask for what isn't here yet of the wave between two places on screen: its
/// outline, and its samples where that's too coarse. Whether it all is.
fn ask_for(
    file: &mut File,
    heard: &Heard,
    look: &Look,
    (from, to): (f32, f32),
    per_px: f64,
    frame: u64,
    asks: &mut Vec<Ask>,
) -> bool {
    let mut add = |piece| {
        let ask = Ask {
            asset: heard.0.clone(),
            patches: heard.1.clone(),
            piece,
        };
        if !asks.contains(&ask) {
            asks.push(ask);
        }
    };
    let Some(outline) = &file.outline else {
        add(None);
        return false;
    };
    let (a, b) = (look.frame(from), look.frame(to));
    if per_px >= PAIR as f64 || !a.is_finite() || !b.is_finite() {
        return true;
    }
    let (a, b) = if look.c.is_looped() || b < a {
        // Every pass on screen, however many, reads the same frames.
        let (a, b) = look.c.recording_window(look.map);
        (a as f64, b as f64)
    } else {
        (a, b)
    };
    let last = outline.frames().saturating_sub(1) / PIECE;
    let k = |x: f64| ((x.max(0.0) as u64) / PIECE).min(last);
    let mut whole = true;
    // More than a wide screen could show is a loop of a long file:
    // the outline does for the rest.
    for k in (k(a - 1.0)..=k(b + 1.0)).take(16) {
        match file.pieces.get_mut(&k) {
            Some(p) => p.used = frame,
            None => {
                whole = false;
                add(Some(k));
            }
        }
    }
    whole
}

struct Look<'a> {
    c: &'a Clip,
    map: &'a TempoMap,
    spot: &'a Spot<'a>,
    /// A pixel of the screen, in points.
    pixel: f32,
}

impl Look<'_> {
    fn sample(&self, x: f32) -> f64 {
        self.spot.tl.sample_at(f64::from(x - self.spot.left))
    }

    /// The recording's frame heard at a place on screen.
    fn frame(&self, x: f32) -> f64 {
        self.c.recording_frame(self.sample(x), self.map)
    }

    /// The frames at the edges of `n` columns from `from`: worked out at a
    /// few and filled in evenly between, unless something bends or a loop
    /// comes round there.
    fn frames(&self, from: f32, n: usize) -> Vec<f64> {
        let at = |i: usize| self.frame(from + i as f32 * self.pixel);
        let mut out = Vec::with_capacity(n + 1);
        let mut i = 0;
        let mut a = at(0);
        while i < n {
            let wide = TOGETHER.min(n - i);
            let (mid, b) = (at(i + wide / 2), at(i + wide));
            let step = (b - a) / wide as f64;
            let straight = (a + step * (wide / 2) as f64 - mid).abs() <= step.abs() * 0.5 + 1e-3;
            for k in 0..wide {
                out.push(if straight && b >= a {
                    a + step * k as f64
                } else {
                    at(i + k)
                });
            }
            (i, a) = (i + wide, b);
        }
        out.push(a);
        out
    }

    fn shapes(
        &self,
        file: &File,
        outline: &Overview,
        from: f32,
        to: f32,
        per_px: f64,
    ) -> Vec<Shape> {
        let r = self.spot.r;
        // On whole pixels, so a wave doesn't shimmer as it's scrolled.
        let from = (from / self.pixel).floor() * self.pixel;
        let n = (((to - from) / self.pixel).ceil() as usize).clamp(1, 1 << 15);
        let frames = self.frames(from, n);
        let gains = self.gains(from, n);
        let strips = Strips::of(r, outline.lanes());
        let mut out = Vec::new();
        for lane in 0..if strips.two { 2 } else { 1 } {
            let strip = strips.strip(lane);
            let place = Lane {
                heard: strip.channel.map_or(0..outline.lanes(), |k| k..k + 1),
                strip,
            };
            let line = self
                .is_line(per_px)
                .then(|| self.line(file, &place, from, &frames, &gains));
            match line.flatten() {
                Some(shapes) => out.extend(shapes),
                None => out.push(self.solid(file, outline, &place, from, &frames, &gains)),
            }
        }
        self.marks(&frames, from, &mut out);
        self.flaws(&frames, from, &mut out);
        out
    }

    /// So close that a line is drawn through the samples.
    fn is_line(&self, per_px: f64) -> bool {
        per_px * f64::from(self.pixel) < AS_LINE
    }

    /// A line along the clip's foot where a patch plays, at least as wide as
    /// can be seen.
    fn marks(&self, frames: &[f64], from: f32, out: &mut Vec<Shape>) {
        if self.c.patches.is_empty() {
            return;
        }
        let r = self.spot.r;
        let here = |a, b| self.c.patches.heard_in(a, b).next().is_some();
        self.where_heard(frames, from, 3.0, here, |a, b| {
            let foot = Rect::from_min_max(pos2(a, r.bottom() - 3.0), pos2(b, r.bottom()));
            out.push(Shape::rect_filled(foot, 0.0, self.spot.colour));
        });
    }

    /// Too loud: a solid bar along the top. Something missing: a box from top
    /// to bottom, so the two differ also without their colour (BL-ENC-01).
    fn flaws(&self, frames: &[f64], from: f32, out: &mut Vec<Shape>) {
        let Some(all) = self.spot.flaws.filter(|f| !f.is_empty()) else {
            return;
        };
        // The frames here are counted at the song's rate.
        let by = f64::from(self.map.rate()) / f64::from(all.rate.max(1));
        let places = |loud: bool| -> Vec<(i64, i64)> {
            let these = all
                .places
                .iter()
                .filter(|f| (f.what == Fault::Clipped) == loud);
            let at = |x: i64| (x as f64 * by) as i64;
            these.map(|f| (at(f.from), at(f.end()) + 1)).collect()
        };
        let (r, colour) = (self.spot.r, self.spot.warning);
        for loud in [true, false] {
            let places = places(loud);
            let here = |a, b| places.iter().any(|p| p.0 < b && p.1 > a);
            self.where_heard(frames, from, 5.0, here, |a, b| {
                let foot = if loud { r.top() + 5.0 } else { r.bottom() };
                let mark = Rect::from_min_max(pos2(a, r.top()), pos2(b, foot));
                out.push(match loud {
                    true => Shape::rect_filled(mark, 0.0, colour),
                    false => Shape::rect_stroke(
                        mark,
                        0.0,
                        Stroke::new(1.0, colour),
                        egui::StrokeKind::Inside,
                    ),
                });
            });
        }
    }

    /// Every stretch of the screen in which one of these frames is heard, at
    /// least `least` wide.
    fn where_heard(
        &self,
        frames: &[f64],
        from: f32,
        least: f32,
        here: impl Fn(i64, i64) -> bool,
        mut draw: impl FnMut(f32, f32),
    ) {
        let r = self.spot.r;
        let x = |i: usize| (from + i as f32 * self.pixel).clamp(r.left(), r.right());
        let mut began = None;
        for i in 0..frames.len() {
            let here = frames.get(i + 1).is_some_and(|b| {
                let (a, b) = (frames[i].floor() as i64, b.ceil() as i64);
                here(a, b.max(a + 1))
            });
            match (began, here) {
                (None, true) => began = Some(i),
                (Some(k), false) => {
                    draw(x(k), x(i).max(x(k) + least).min(r.right()));
                    began = None;
                }
                _ => {}
            }
        }
    }

    /// The clip's level at each column's middle.
    fn gains(&self, from: f32, n: usize) -> Vec<f32> {
        let c = self.c;
        let flat = bl_model::db_to_gain(c.gain_db) as f32;
        let (fi, fo) = c.fade_lengths();
        (0..n)
            .map(|i| {
                let at = self.sample(from + (i as f32 + 0.5) * self.pixel) as i64 - c.start;
                let at = at.clamp(0, (c.length - 1).max(0));
                if c.gain_points.is_empty() && at >= fi && at < c.length - fo {
                    flat
                } else {
                    c.gain_at(at) as f32
                }
            })
            .collect()
    }

    /// A filled shape, one step a pixel, joined up from each to the next.
    fn solid(
        &self,
        file: &File,
        outline: &Overview,
        lane: &Lane,
        from: f32,
        frames: &[f64],
        gains: &[f32],
    ) -> Shape {
        let mut mesh = Mesh::default();
        mesh.vertices.reserve(gains.len() * 4);
        mesh.indices.reserve(gains.len() * 6);
        let mut last: Option<(f32, f32)> = None;
        for (i, g) in gains.iter().enumerate() {
            let (a, mut b) = (frames[i], frames[i + 1]);
            if b <= a {
                // Round a loop: as wide as the one before.
                b = a + (a - frames[i.saturating_sub(1)]).max(1.0);
            }
            let Some((lo, hi)) = range(file, outline, lane, a, b) else {
                last = None;
                continue;
            };
            let (mut y0, mut y1) = (lane.y(hi * g), lane.y(lo * g));
            // Reach the last column, so a steep wave has no gaps in it.
            if let Some((p0, p1)) = last {
                (y0, y1) = (y0.min(p1), y1.max(p0));
            }
            last = Some((lane.y(hi * g), lane.y(lo * g)));
            if y1 - y0 < self.pixel {
                let mid = (y0 + y1) / 2.0;
                (y0, y1) = (mid - self.pixel / 2.0, mid + self.pixel / 2.0);
            }
            let x = (from + i as f32 * self.pixel).max(self.spot.r.left());
            let end = (from + (i + 1) as f32 * self.pixel).min(self.spot.r.right());
            if end > x {
                block(
                    &mut mesh,
                    Rect::from_min_max(pos2(x, y0), pos2(end, y1)),
                    self.spot.colour,
                );
            }
        }
        Shape::Mesh(Arc::new(mesh))
    }

    /// A line through the samples, with a dot on each when there's room.
    /// `None` while they're still to come.
    fn line(
        &self,
        file: &File,
        lane: &Lane,
        from: f32,
        frames: &[f64],
        gains: &[f32],
    ) -> Option<Vec<Shape>> {
        let x_of = |i: f64| from + i as f32 * self.pixel;
        let mut out = Vec::new();
        let mut line: Vec<Pos2> = Vec::new();
        let mut dots = Vec::new();
        let mut end = |line: &mut Vec<Pos2>| {
            if line.len() > 1 {
                let stroke = Stroke::new(1.25, self.spot.colour);
                out.push(Shape::line(std::mem::take(line), stroke));
            }
            line.clear();
        };
        for (i, g) in gains.iter().enumerate() {
            let (a, b) = (frames[i], frames[i + 1]);
            if a < 0.0 || b <= a {
                end(&mut line);
                continue;
            }
            let Some(v) = between(file, lane, a)? else {
                end(&mut line);
                continue;
            };
            line.push(pos2(x_of(i as f64), lane.y(v * g)));
            // The samples in this column, at their own places.
            let first = a.ceil();
            if first < b {
                if let Some(v) = between(file, lane, first)? {
                    let p = pos2(x_of(i as f64 + (first - a) / (b - a)), lane.y(v * g));
                    line.push(p);
                    if (1.0 / (b - a)) * f64::from(self.pixel) >= DOTS {
                        dots.push(Shape::circle_filled(p, 2.0, self.spot.colour));
                    }
                }
            }
        }
        end(&mut line);
        out.extend(dots);
        Some(out)
    }
}

/// A strip of the clip one channel is drawn in, or both.
struct Lane {
    heard: std::ops::Range<usize>,
    strip: Strip,
}

impl Lane {
    fn y(&self, v: f32) -> f32 {
        self.strip.y(v)
    }
}

/// The lowest and highest in some frames: of the samples where they're
/// here, else the outline.
fn range(file: &File, outline: &Overview, lane: &Lane, a: f64, b: f64) -> Option<(f32, f32)> {
    let mut all: Option<(f32, f32)> = None;
    let mut add = |p: Option<(f32, f32)>| {
        if let Some((lo, hi)) = p {
            all = Some(all.map_or((lo, hi), |(l, h)| (l.min(lo), h.max(hi))));
        }
    };
    for l in lane.heard.clone() {
        if b - a >= PAIR as f64 || file.pieces.is_empty() {
            add(outline.range(l, a, b));
            continue;
        }
        // Two pieces at most: a column is far narrower than one.
        let (first, last) = (a.max(0.0) as u64 / PIECE, b.max(0.0) as u64 / PIECE);
        for k in first..=last {
            let zero = (k * PIECE) as f64;
            let (from, to) = (a.max(zero), b.min(zero + PIECE as f64));
            match file.pieces.get(&k).and_then(|p| p.lanes.get(l)) {
                Some(p) => add(p.range(from - zero, to - zero)),
                None => add(outline.range(l, from, to)),
            }
        }
    }
    all
}

/// The level between two samples. The outer `None`: not read yet; the inner:
/// past the end.
fn between(file: &File, lane: &Lane, at: f64) -> Option<Option<f32>> {
    let (i, part) = (at.floor() as u64, at.fract() as f32);
    let mut sum = 0.0;
    for l in lane.heard.clone() {
        let one = |i: u64| {
            let p = file.pieces.get(&(i / PIECE))?;
            let p = p.lanes.get(l)?;
            let i = (i % PIECE) as usize;
            Some((i < p.len()).then(|| p.sample(i as i64)))
        };
        let Some(v) = one(i)? else {
            return Some(None);
        };
        // The next one may be in a piece that isn't here or isn't at all.
        let next = if part > 0.0 {
            one(i + 1).flatten().unwrap_or(v)
        } else {
            v
        };
        sum += v + (next - v) * part;
    }
    Some(Some(sum / lane.heard.len().max(1) as f32))
}

fn block(mesh: &mut Mesh, r: Rect, color: Color32) {
    let n = mesh.vertices.len() as u32;
    for pos in [
        r.left_top(),
        r.right_top(),
        r.left_bottom(),
        r.right_bottom(),
    ] {
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color,
        });
    }
    mesh.indices.extend([n, n + 1, n + 2, n + 2, n + 1, n + 3]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_edit::overview::Outliner;
    use proptest::prelude::*;

    const LANE: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(1_000.0, 60.0),
    };

    fn clip(length: i64) -> Clip {
        Clip {
            id: bl_model::ClipId("c".into()),
            length,
            ..Default::default()
        }
    }

    fn outline(x: &[f32], channels: usize) -> Made {
        let mut o = Outliner::new(channels);
        x.iter().for_each(|v| o.add(*v));
        Made::Outline(o.finish().unwrap())
    }

    fn ask(piece: Option<u64>) -> Ask {
        Ask {
            asset: "a".into(),
            patches: Patches::default(),
            piece,
        }
    }

    fn put_all(w: &mut Waves, x: &[f32]) {
        w.put(ask(None), outline(x, 1));
        for (k, p) in x.chunks(PIECE as usize).enumerate() {
            w.put(ask(Some(k as u64)), Made::Piece(vec![Peaks::new(p.into())]));
        }
    }

    /// One frame; the shapes drawn.
    fn draw(w: &mut Waves, c: &Clip, tl: &Timeline) -> Vec<Shape> {
        let x = |s: i64| tl.x_of(s as f64) as f32;
        let r = Rect::from_x_y_ranges(x(c.start)..=x(c.end()), LANE.y_range());
        let ctx = egui::Context::default();
        let map = TempoMap::steady(120.0, bl_model::Meter::default(), 48_000);
        let input = egui::RawInput {
            screen_rect: Some(LANE),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let painter = ui.ctx().layer_painter(egui::LayerId::background());
            w.begin();
            let spot = Spot {
                r,
                shown: LANE,
                tl,
                left: 0.0,
                colour: Color32::WHITE,
                flaws: None,
                warning: Color32::RED,
            };
            w.draw(&painter, c, "a", &map, &spot);
        });
        let shapes = std::mem::take(&mut out.shapes);
        out.textures_delta.clear();
        shapes.into_iter().map(|s| s.shape).collect()
    }

    #[test]
    fn a_shout_and_a_hole_are_marked_where_they_are_and_told_apart_by_shape() {
        let flaw = |what, from| bl_web::Flaw {
            what,
            from,
            frames: 10,
        };
        // Counted at half the song's rate, so twice as far in.
        let all = Flaws {
            rate: 24_000,
            places: vec![flaw(Fault::Clipped, 4_800), flaw(Fault::Gap, 12_000)],
        };
        let look = Look {
            c: &Clip {
                length: 48_000,
                ..Clip::default()
            },
            map: &TempoMap::steady(120.0, bl_model::Meter::default(), 48_000),
            spot: &Spot {
                r: LANE,
                shown: LANE,
                tl: &Timeline::default(),
                left: 0.0,
                colour: Color32::WHITE,
                flaws: Some(&all),
                warning: Color32::RED,
            },
            pixel: 1.0,
        };
        // A hundred frames a column, 480 columns.
        let frames: Vec<f64> = (0..=480).map(|k| f64::from(k) * 100.0).collect();
        let mut out = Vec::new();
        look.flaws(&frames, 0.0, &mut out);
        let rects: Vec<_> = out
            .iter()
            .map(|s| match s {
                Shape::Rect(r) => (r.rect, r.fill == Color32::RED),
                _ => panic!("{s:?}"),
            })
            .collect();
        assert_eq!(rects.len(), 2);
        assert!(rects[0].0.contains(pos2(97.0, LANE.top() + 1.0)) && rects[0].1);
        assert!(rects[1].0.contains(pos2(241.0, LANE.center().y)) && !rects[1].1);
        assert!(rects.iter().all(|r| r.0.width() >= 3.0), "{rects:?}");
        // Two hundred of them across a screen are quick to place.
        let many = Flaws {
            rate: 48_000,
            places: (0..200).map(|k| flaw(Fault::Clipped, k * 240)).collect(),
        };
        let look = Look {
            spot: &Spot {
                flaws: Some(&many),
                ..*look.spot
            },
            ..look
        };
        out.clear();
        look.flaws(&frames, 0.0, &mut out);
        assert!((1..=200).contains(&out.len()));
    }

    /// The top and bottom drawn at a place, over every shape there.
    fn at(shapes: &[Shape], x: f32) -> Option<(f32, f32)> {
        let mut all: Option<(f32, f32)> = None;
        for s in shapes {
            let Shape::Mesh(m) = s else { continue };
            for v in m.vertices.chunks(4) {
                if (v[0].pos.x..v[1].pos.x).contains(&x) {
                    let (lo, hi) = (v[0].pos.y, v[2].pos.y);
                    all = Some(all.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
                }
            }
        }
        all
    }

    fn tall(shapes: &[Shape], x: f32) -> f32 {
        at(shapes, x).map_or(0.0, |(a, b)| b - a)
    }

    fn square(n: usize, level: f32) -> Vec<f32> {
        (0..n)
            .map(|i| if i % 2 == 0 { level } else { -level })
            .collect()
    }

    #[test]
    fn a_wave_is_as_tall_as_it_is_loud_and_sits_where_it_sounds() {
        // Quiet, then loud from the middle on.
        let mut x = square(480_000, 0.25);
        square(240_000, 0.5)
            .iter()
            .enumerate()
            .for_each(|(i, v)| x[240_000 + i] = *v);
        let mut w = Waves::default();
        put_all(&mut w, &x);
        for (spp, origin) in [(480.0, 0.0), (20.0, 230_000.0)] {
            let tl = Timeline::new(origin, spp);
            let s = draw(&mut w, &clip(480_000), &tl);
            let turn = tl.x_of(240_000.0) as f32;
            let (before, after) = (tall(&s, turn - 3.0), tall(&s, turn + 3.0));
            assert!((after / before - 2.0).abs() < 0.12, "{before} {after}");
        }
    }

    #[test]
    fn gain_and_fades_shape_it() {
        let mut w = Waves::default();
        put_all(&mut w, &square(480_000, 0.5));
        let tl = Timeline::new(0.0, 480.0);
        let mut c = clip(480_000);
        let plain = tall(&draw(&mut w, &c, &tl), 500.0);
        c.gain_db = -6.0206;
        c.fade_in.length = 240_000;
        w.song_changed();
        let s = draw(&mut w, &c, &tl);
        assert!((tall(&s, 900.0) / plain - 0.5).abs() < 0.03);
        assert!(tall(&s, 5.0) < plain * 0.05);
        assert!(tall(&s, 60.0) < tall(&s, 200.0));
        // Far too loud: to the clip's edge and no further.
        c.gain_db = 60.0;
        w.song_changed();
        let (top, bottom) = at(&draw(&mut w, &c, &tl), 900.0).unwrap();
        assert!(top >= LANE.top() && bottom <= LANE.bottom());
    }

    #[test]
    fn stereo_is_two_lanes_and_one_on_a_low_track() {
        // Only the right channel sounds.
        let x: Vec<f32> = square(96_000, 0.8).iter().flat_map(|v| [0.0, *v]).collect();
        let mut w = Waves::default();
        w.put(ask(None), outline(&x, 2));
        let s = draw(&mut w, &clip(96_000), &Timeline::new(0.0, 960.0));
        let lanes: Vec<_> = s.iter().filter(|s| matches!(s, Shape::Mesh(_))).collect();
        assert_eq!(lanes.len(), 2);
        assert!(tall(&s[..1], 50.0) < 2.0, "left is silent");
        assert!(tall(&s[1..2], 50.0) > 15.0, "right isn't");
    }

    #[test]
    fn a_looped_clip_shows_its_pass_again_and_a_stretched_one_is_stretched() {
        // A hit at the start of 48,000 frames.
        let mut x = vec![0.0; 480_000];
        square(4_800, 0.8)
            .iter()
            .enumerate()
            .for_each(|(i, v)| x[i] = *v);
        let mut w = Waves::default();
        put_all(&mut w, &x);
        let tl = Timeline::new(0.0, 480.0);
        let mut c = clip(240_000);
        c.repeat = bl_model::Repeat {
            from: 0,
            length: 48_000,
        };
        let s = draw(&mut w, &c, &tl);
        for pass in 0..5 {
            let x0 = pass as f32 * 100.0;
            assert!(tall(&s, x0 + 5.0) > 40.0, "the hit in pass {pass}");
            assert!(tall(&s, x0 + 50.0) < 2.0, "silence in pass {pass}");
        }
        let mut c = clip(240_000);
        c.stretch = bl_model::Stretch::new(0.5, 0);
        w.song_changed();
        let s = draw(&mut w, &c, &tl);
        assert!(tall(&s, 17.0) > 40.0, "twice as long");
        assert!(tall(&s, 25.0) < 2.0);
    }

    #[test]
    fn close_in_it_asks_for_samples_and_draws_each() {
        let x: Vec<f32> = (0..96_000).map(|i| (i as f32 * 0.3).sin() * 0.5).collect();
        let mut w = Waves::default();
        let c = clip(96_000);
        assert!(draw(&mut w, &c, &Timeline::new(0.0, 0.05)).is_empty());
        assert_eq!(w.asks(), [ask(None)]);
        w.put(ask(None), outline(&x, 1));
        let s = draw(&mut w, &c, &Timeline::new(0.0, 0.05));
        assert_eq!(w.asks(), [ask(Some(0))]);
        assert!(!s.is_empty(), "the outline till then");
        w.put(
            ask(Some(0)),
            Made::Piece(vec![Peaks::new(x.clone().into())]),
        );
        let s = draw(&mut w, &c, &Timeline::new(0.0, 0.05));
        assert!(w.asks().is_empty());
        let dots: Vec<Pos2> = s
            .iter()
            .filter_map(|s| match s {
                Shape::Circle(c) => Some(c.center),
                _ => None,
            })
            .collect();
        assert_eq!(dots.len(), 50, "one every 20 points");
        for (i, p) in dots.iter().enumerate() {
            assert!((p.x - i as f32 * 20.0).abs() < 0.1, "{p:?}");
            let lane = (LANE.height() - 4.0) / 2.0 - 0.5;
            let y = 3.0 + (LANE.height() - 4.0) / 2.0 - x[i] * lane;
            assert!((p.y - y).abs() < 0.6, "sample {i}: {} not {y}", p.y);
        }
    }

    #[test]
    fn nothing_is_worked_out_twice_while_nothing_changes() {
        let mut w = Waves::default();
        put_all(&mut w, &square(96_000, 0.5));
        let (c, tl) = (clip(96_000), Timeline::new(0.0, 96.0));
        for _ in 0..20 {
            draw(&mut w, &c, &tl);
        }
        assert_eq!(w.made, 1);
        draw(&mut w, &c, &Timeline::new(10.0, 96.0));
        assert_eq!(w.made, 2);
        w.song_changed();
        draw(&mut w, &c, &tl);
        assert_eq!(w.made, 3);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_asked_for_again_when_the_song_changes() {
        let mut w = Waves::default();
        let (c, tl) = (clip(96_000), Timeline::new(0.0, 96.0));
        draw(&mut w, &c, &tl);
        w.put(ask(None), Made::Failed("gone".into()));
        draw(&mut w, &c, &tl);
        assert!(w.asks().is_empty(), "not every frame");
        w.song_changed();
        draw(&mut w, &c, &tl);
        assert_eq!(w.asks(), [ask(None)]);
        // A piece that can't be read leaves the outline showing.
        w.put(ask(None), outline(&square(96_000, 0.5), 1));
        w.put(ask(Some(0)), Made::Failed("gone".into()));
        assert!(!draw(&mut w, &c, &Timeline::new(0.0, 0.05)).is_empty());
        assert!(w.asks().is_empty());
    }

    #[test]
    fn samples_out_of_sight_make_room() {
        let mut w = Waves::default();
        for k in 0..600 {
            w.begin();
            w.put(
                ask(Some(k)),
                Made::Piece(vec![Peaks::new(vec![0.0; PIECE as usize].into())]),
            );
        }
        let held = w.files[&("a".into(), Patches::default())].pieces.len();
        assert!((300..=420).contains(&held), "{held}");
        assert!(w.files[&("a".into(), Patches::default())]
            .pieces
            .contains_key(&599));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(400))]
        /// Any clip on any view of any file: nothing panics, nothing is
        /// drawn outside the clip, and nothing isn't a number.
        #[test]
        fn anything_draws_inside_its_clip(
            start in -1_000_000i64..1_000_000,
            length in 1i64..2_000_000,
            offset in -500_000i64..3_000_000,
            (from, round) in (0i64..300_000, 0i64..50_000),
            speed in 0.05f64..20.0,
            (gain, fade_in, fade_out) in (-80.0f64..80.0, 0i64..3_000_000, 0i64..3_000_000),
            origin in -2_000_000f64..3_000_000.0,
            zoom in -7f64..18.0,
            frames in 0usize..200_000,
            pieces in any::<bool>(),
        ) {
            let x: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.7).sin() * 3.0).collect();
            let mut w = Waves::default();
            if pieces {
                put_all(&mut w, &x);
            } else {
                w.put(ask(None), outline(&x, 1));
            }
            let mut c = clip(length);
            (c.start, c.offset, c.gain_db) = (start, offset, gain);
            (c.fade_in.length, c.fade_out.length) = (fade_in, fade_out);
            c.repeat = bl_model::Repeat { from, length: round };
            c.stretch = bl_model::Stretch::new(speed, 0);
            let tl = Timeline::new(origin, zoom.exp2());
            let left = tl.x_of(c.start as f64) as f32;
            let right = tl.x_of(c.end() as f64) as f32;
            for s in draw(&mut w, &c, &tl) {
                let b = s.visual_bounding_rect();
                if !b.is_positive() {
                    continue;
                }
                prop_assert!(b.is_finite(), "{b:?}");
                prop_assert!(b.top() >= -3.0 && b.bottom() <= LANE.bottom() + 3.0, "{b:?}");
                prop_assert!(b.left() >= left.max(0.0) - 4.0, "{b:?} {left}");
                prop_assert!(b.right() <= right.min(LANE.right()) + 4.0, "{b:?} {right}");
            }
        }
    }
}
