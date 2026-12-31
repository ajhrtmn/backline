//! What's being recorded, drawn as it's played: a clip that grows with the
//! playhead, with the sound's shape or the notes in it. It isn't in the song
//! yet, so it can't be clicked. The finished take is drawn in its place.

use crate::edit::clip_body;
use crate::theme::Theme;
use bl_edit::note_take::Played;
use bl_edit::Timeline;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Rect, Shape, Stroke, StrokeKind,
};

/// A piece of sound in the song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    /// Song samples.
    pub from: f64,
    pub to: f64,
    /// Its first place in the shape, and how many samples one of those is.
    pub first: f64,
    pub grain: f64,
}

/// One track's sound so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    pub node: String,
    /// The time round before this one, then this one over it.
    pub pieces: Vec<Piece>,
    /// The loudest of each grain, 1 is full.
    pub shape: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct Taking {
    pub sounds: Vec<Sound>,
    /// The tracks whose notes are recorded: each has a clip before its first note.
    pub onto: Vec<String>,
    pub notes: Vec<Played>,
    /// Where the notes are recorded from, and the playhead.
    pub span: (i64, i64),
}

impl Taking {
    /// What's drawn on this track: from and to, in song samples.
    fn on(&self, node: &str) -> Option<(f64, f64)> {
        let sound = self.sounds.iter().filter(|s| s.node == node);
        let sound = sound.flat_map(|s| &s.pieces).map(|p| (p.from, p.to));
        let mine = self.notes.iter().filter(|n| n.node == node);
        let last = mine.filter_map(|n| n.to).max().unwrap_or(i64::MIN);
        let notes = self.onto.iter().any(|o| o == node);
        let notes = notes.then(|| (self.span.0 as f64, self.span.1.max(last) as f64));
        let both = sound
            .chain(notes)
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        (both.1 > both.0).then_some(both)
    }

    pub(crate) fn draw(
        &self,
        painter: &Painter,
        t: &Theme,
        tl: &Timeline,
        (node, colour): (&str, Color32),
        lane: Rect,
    ) {
        let Some((from, to)) = self.on(node) else {
            return;
        };
        let left = painter.clip_rect().left();
        let x = |s: f64| left + tl.x_of(s) as f32;
        let r = Rect::from_min_max(
            pos2(x(from), lane.top() + 2.0),
            pos2(x(to).max(x(from) + 1.0), lane.bottom() - 2.0),
        );
        let shown = r.intersect(painter.clip_rect());
        if shown.width() <= 0.0 || shown.height() <= 0.0 {
            return;
        }
        // Red all round (and the word): it's being made.
        let edge = Stroke::new(1.5, t.clip);
        painter.rect(
            r,
            CornerRadius::same(3),
            clip_body(t, colour),
            edge,
            StrokeKind::Inside,
        );
        let inside = painter.with_clip_rect(shown.shrink2(vec2(0.0, 2.0)));
        for s in self.sounds.iter().filter(|s| s.node == node) {
            for p in &s.pieces {
                draw_shape(&inside, t, s, p, &x, r);
            }
        }
        self.draw_notes(&inside, t, node, &x, r);
        if r.width() > 44.0 && r.height() > 18.0 {
            let at = pos2(shown.left() + 5.0, r.top() + 4.0);
            inside.text(at, Align2::LEFT_TOP, "REC", FontId::monospace(10.0), t.clip);
        }
    }

    fn draw_notes(
        &self,
        painter: &Painter,
        t: &Theme,
        node: &str,
        x: &dyn Fn(f64) -> f32,
        r: Rect,
    ) {
        let mine = || self.notes.iter().filter(|n| n.node == node);
        let (Some(low), Some(high)) =
            (mine().map(|n| n.pitch).min(), mine().map(|n| n.pitch).max())
        else {
            return;
        };
        // An octave at least, so one note isn't as tall as the track.
        let rows = f32::from(high - low).max(11.0) + 1.0;
        let row = (r.height() - 8.0).max(1.0) / rows;
        let shapes = mine().map(|n| {
            let to = n.to.unwrap_or(self.span.1).max(n.from);
            let y = r.bottom() - 4.0 - row * (f32::from(n.pitch - low) + 1.0);
            let (a, b) = (x(n.from as f64), x(to as f64));
            let bar = Rect::from_min_max(pos2(a, y), pos2(b.max(a + 1.5), y + row.max(1.5)));
            Shape::rect_filled(bar, CornerRadius::ZERO, t.text.gamma_multiply(0.8))
        });
        painter.extend(shapes.collect::<Vec<_>>());
    }
}

/// One line to a pixel, the loudest under it: never more than the lane is wide.
fn draw_shape(painter: &Painter, t: &Theme, s: &Sound, p: &Piece, x: &dyn Fn(f64) -> f32, r: Rect) {
    let (a, b) = (x(p.from), x(p.to));
    let shown = painter.clip_rect();
    let (first, last) = (a.max(shown.left()).floor(), b.min(shown.right()));
    if !(p.grain > 0.0 && b > a && last > first) {
        return;
    }
    let grains = (p.to - p.from) / p.grain;
    let at = |px: f32| p.first + f64::from((px - a) / (b - a)).clamp(0.0, 1.0) * grains;
    let (mid, tall) = (r.center().y, (r.height() / 2.0 - 3.0).max(0.5));
    let line = |k: usize| {
        let px = first + k as f32;
        let (i, j) = (
            at(px).max(0.0) as usize,
            at(px + 1.0).max(0.0).ceil() as usize,
        );
        let j = j
            .clamp(i.saturating_add(1), i.saturating_add(1 << 20))
            .min(s.shape.len());
        let loud = s.shape.get(i..j)?.iter().fold(0.0f32, |m, v| m.max(*v));
        let h = (if loud.is_finite() { loud.min(1.0) } else { 0.0 } * tall).max(0.5);
        Some(Shape::line_segment(
            [pos2(px + 0.5, mid - h), pos2(px + 0.5, mid + h)],
            Stroke::new(1.0, t.text.gamma_multiply(0.8)),
        ))
    };
    let wide = (last - first).min(16_384.0) as usize;
    // This time round over the last one: what it hides is cleared first.
    let under = Rect::from_x_y_ranges(first..=last, (mid - tall)..=(mid + tall));
    painter.rect_filled(under, CornerRadius::ZERO, t.raise);
    painter.extend((0..=wide).filter_map(line).collect::<Vec<_>>());
}

#[cfg(test)]
#[path = "taking_tests.rs"]
mod tests;
