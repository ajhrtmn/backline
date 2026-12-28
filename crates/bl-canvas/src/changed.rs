//! What differs between two frames, so that only that is painted again.
//!
//! While a song plays, a playhead and some meters move in a picture that
//! otherwise stays. Painting all of it sixty times a second is nothing to a
//! graphics card, and four processor cores where there is none.
//!
//! Two frames are compared triangle by triangle, in the order they're
//! painted. A pixel outside every triangle that differs is covered by the
//! same triangles in the same order in both, so it's the same.

use egui::epaint::{ClippedPrimitive, Mesh, Primitive, Vertex};
use egui::{Pos2, Rect};

/// Side of the squares the surface is divided into, in pixels.
const TILE: u32 = 32;

/// More areas than this cost more to set up than they save.
const MOST_AREAS: usize = 32;

/// From this share of the surface on, all of it is painted.
const NEARLY_ALL: f32 = 0.6;

/// Part of the surface, in pixels from its top left; `right` and `bottom`
/// are just outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Area {
    pub fn pixels(&self) -> u64 {
        u64::from(self.right - self.left) * u64::from(self.bottom - self.top)
    }

    /// In points, for a clip rectangle.
    pub fn points(&self, pixels_per_point: f32) -> Rect {
        let at = |x: u32, y: u32| Pos2::new(x as f32, y as f32) / pixels_per_point;
        Rect::from_min_max(at(self.left, self.top), at(self.right, self.bottom))
    }
}

/// What to paint of a new frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changed {
    All,
    /// These areas, which don't overlap; none if the frames are the same.
    Areas(Vec<Area>),
}

/// What differs between two frames of the same size, scale and textures.
pub fn changed(
    old: &[ClippedPrimitive],
    new: &[ClippedPrimitive],
    size: [u32; 2],
    pixels_per_point: f32,
) -> Changed {
    let mut tiles = Tiles::new(size, pixels_per_point);
    // What's the same at both ends goes first: a window opened in between
    // then doesn't put everything after it out of step.
    let (old, new) = trim(old, new, same);
    if old.len() == new.len() {
        for (a, b) in old.iter().zip(new) {
            if !tiles.mark_difference(a, b) {
                return Changed::All;
            }
        }
    } else {
        for p in old.iter().chain(new) {
            if !tiles.mark_whole(p) {
                return Changed::All;
            }
        }
    }
    tiles.areas()
}

/// Both without what they begin and end with in common.
fn trim<'a, T>(a: &'a [T], b: &'a [T], same: impl Fn(&T, &T) -> bool) -> (&'a [T], &'a [T]) {
    let from = a.iter().zip(b).take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[from..], &b[from..]);
    let end = (a.iter().rev())
        .zip(b.iter().rev())
        .take_while(|(x, y)| same(x, y))
        .count();
    (&a[..a.len() - end], &b[..b.len() - end])
}

fn same(a: &ClippedPrimitive, b: &ClippedPrimitive) -> bool {
    a.clip_rect == b.clip_rect
        && match (&a.primitive, &b.primitive) {
            (Primitive::Mesh(a), Primitive::Mesh(b)) => {
                a.texture_id == b.texture_id
                    && a.indices == b.indices
                    && a.vertices.len() == b.vertices.len()
                    && a.vertices
                        .iter()
                        .zip(&b.vertices)
                        .all(|(a, b)| same_corner(a, b))
            }
            _ => false,
        }
}

/// To the bit: egui's own comparison panics on a place that's no number.
fn same_corner(a: &Vertex, b: &Vertex) -> bool {
    let bits = |v: &Vertex| [v.pos.x, v.pos.y, v.uv.x, v.uv.y].map(f32::to_bits);
    a.color == b.color && bits(a) == bits(b)
}

type Triangle = [Vertex; 3];

fn same_triangle(a: &Triangle, b: &Triangle) -> bool {
    a.iter().zip(b).all(|(a, b)| same_corner(a, b))
}

/// A mesh's triangles, or `None` if it points outside its corners.
fn triangles(m: &Mesh) -> Option<Vec<Triangle>> {
    m.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let corner = |i: u32| m.vertices.get(i as usize).copied();
            Some([corner(t[0])?, corner(t[1])?, corner(t[2])?])
        })
        .collect()
}

struct Tiles {
    size: [u32; 2],
    scale: f32,
    across: usize,
    marked: Vec<bool>,
}

impl Tiles {
    fn new(size: [u32; 2], scale: f32) -> Self {
        let [across, down] = size.map(|s| s.div_ceil(TILE) as usize);
        Tiles {
            size,
            scale,
            across,
            marked: vec![false; across * down],
        }
    }

    /// Mark what differs. False: it can't be told.
    fn mark_difference(&mut self, a: &ClippedPrimitive, b: &ClippedPrimitive) -> bool {
        if same(a, b) {
            return true;
        }
        let (Primitive::Mesh(m), Primitive::Mesh(n)) = (&a.primitive, &b.primitive) else {
            return false;
        };
        if a.clip_rect != b.clip_rect || m.texture_id != n.texture_id {
            return self.mark_whole(a) && self.mark_whole(b);
        }
        let (Some(m), Some(n)) = (triangles(m), triangles(n)) else {
            return false;
        };
        let (m, n) = trim(&m, &n, same_triangle);
        if m.len() == n.len() {
            for (x, y) in m.iter().zip(n).filter(|(x, y)| !same_triangle(x, y)) {
                self.mark(x, a.clip_rect);
                self.mark(y, a.clip_rect);
            }
        } else {
            for t in m.iter().chain(n) {
                self.mark(t, a.clip_rect);
            }
        }
        true
    }

    /// Mark everything a primitive covers. False: it can't be told.
    fn mark_whole(&mut self, p: &ClippedPrimitive) -> bool {
        let Primitive::Mesh(m) = &p.primitive else {
            return false;
        };
        let Some(all) = triangles(m) else {
            return false;
        };
        all.iter().for_each(|t| self.mark(t, p.clip_rect));
        true
    }

    fn mark(&mut self, t: &Triangle, clip: Rect) {
        // A corner that's no number paints nothing we could predict: all of
        // what it may be clipped to.
        let covers = if t.iter().all(|v| v.pos.is_finite()) {
            Rect::from_points(&t.map(|v| v.pos)).intersect(clip)
        } else {
            clip
        };
        if !(covers.min.x <= covers.max.x && covers.min.y <= covers.max.y) {
            return;
        }
        // One pixel more on every side, for however a driver rounds.
        let tile = |at: f32, more: f32, side: u32| {
            let px = (at * self.scale + more).clamp(0.0, side.saturating_sub(1) as f32);
            px as usize / TILE as usize
        };
        let [w, h] = self.size;
        let (left, right) = (tile(covers.min.x, -1.0, w), tile(covers.max.x, 1.0, w));
        let (top, bottom) = (tile(covers.min.y, -1.0, h), tile(covers.max.y, 1.0, h));
        for row in top..=bottom {
            let row = row * self.across;
            if let Some(tiles) = self.marked.get_mut(row + left..=row + right) {
                tiles.fill(true);
            }
        }
    }

    /// The marked tiles as few areas: runs along each row, joined with the
    /// same run in the row above.
    fn areas(&self) -> Changed {
        let mut areas: Vec<Area> = Vec::new();
        let [w, h] = self.size;
        for (row, tiles) in self.marked.chunks(self.across.max(1)).enumerate() {
            let top = row as u32 * TILE;
            let mut x = 0;
            while x < tiles.len() {
                if !tiles[x] {
                    x += 1;
                    continue;
                }
                let from = x;
                while x < tiles.len() && tiles[x] {
                    x += 1;
                }
                let (left, right) = (from as u32 * TILE, (x as u32 * TILE).min(w));
                let bottom = (top + TILE).min(h);
                let above = (areas.iter())
                    .position(|a| a.bottom == top && a.left == left && a.right == right);
                match above {
                    Some(above) => areas[above].bottom = bottom,
                    None if areas.len() == MOST_AREAS => return Changed::All,
                    None => areas.push(Area {
                        left,
                        top,
                        right,
                        bottom,
                    }),
                }
            }
        }
        let share = areas.iter().map(Area::pixels).sum::<u64>() as f32;
        if share > NEARLY_ALL * w as f32 * h as f32 {
            return Changed::All;
        }
        Changed::Areas(areas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, TextureId, Vec2};
    use proptest::prelude::*;

    const SIZE: [u32; 2] = [640, 400];

    fn everywhere() -> Rect {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(640.0, 400.0))
    }

    /// Rectangles in one colour each, as one primitive.
    fn boxes(clip: Rect, all: &[(f32, f32, f32, f32, u8)]) -> ClippedPrimitive {
        let mut m = Mesh::default();
        for &(x, y, w, h, c) in all {
            m.add_colored_rect(
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
                Color32::from_gray(c),
            );
        }
        ClippedPrimitive {
            clip_rect: clip,
            primitive: Primitive::Mesh(m),
        }
    }

    /// Each pixel's colour: the last box over its middle.
    fn painted(frame: &[ClippedPrimitive], scale: f32) -> Vec<u8> {
        let mut out = vec![0; (SIZE[0] * SIZE[1]) as usize];
        for p in frame {
            let Primitive::Mesh(m) = &p.primitive else {
                unreachable!()
            };
            for v in m.vertices.as_chunks::<4>().0 {
                let r = Rect::from_points(&[v[0].pos, v[1].pos, v[2].pos, v[3].pos])
                    .intersect(p.clip_rect);
                for y in 0..SIZE[1] {
                    for x in 0..SIZE[0] {
                        let at = Pos2::new(x as f32 + 0.5, y as f32 + 0.5) / scale;
                        if at.x >= r.min.x && at.x < r.max.x && at.y >= r.min.y && at.y < r.max.y {
                            out[(y * SIZE[0] + x) as usize] = v[0].color.r();
                        }
                    }
                }
            }
        }
        out
    }

    fn areas(c: Changed) -> Vec<Area> {
        match c {
            Changed::Areas(a) => a,
            Changed::All => panic!("all of it"),
        }
    }

    #[test]
    fn the_same_frame_needs_nothing_painted() {
        let f = [boxes(
            everywhere(),
            &[(0.0, 0.0, 640.0, 400.0, 9), (50.0, 0.0, 1.0, 400.0, 200)],
        )];
        assert_eq!(changed(&f, &f.clone(), SIZE, 1.0), Changed::Areas(vec![]));
        assert_eq!(changed(&[], &[], SIZE, 1.0), Changed::Areas(vec![]));
    }

    #[test]
    fn a_playhead_that_moves_costs_a_strip() {
        let at = |x| {
            [boxes(
                everywhere(),
                &[
                    (0.0, 0.0, 640.0, 400.0, 9),
                    (x, 0.0, 1.0, 400.0, 200),
                    (9.0, 9.0, 80.0, 9.0, 50),
                ],
            )]
        };
        let a = areas(changed(&at(301.0), &at(302.5), SIZE, 1.0));
        let px: u64 = a.iter().map(Area::pixels).sum();
        assert!(px <= 64 * 400, "{px} pixels: {a:?}");
        assert!(a.iter().any(|a| a.left <= 301 && a.right >= 304));
    }

    #[test]
    fn a_window_that_opens_leaves_what_is_beside_it() {
        let (under, over) = (
            boxes(everywhere(), &[(0.0, 0.0, 640.0, 400.0, 9)]),
            boxes(everywhere(), &[(600.0, 380.0, 9.0, 9.0, 80)]),
        );
        let window = boxes(everywhere(), &[(100.0, 100.0, 60.0, 60.0, 255)]);
        let a = areas(changed(
            &[under.clone(), over.clone()],
            &[under, window, over],
            SIZE,
            1.0,
        ));
        assert_eq!(
            a,
            [Area {
                left: 96,
                top: 96,
                right: 192,
                bottom: 192
            }]
        );
    }

    #[test]
    fn what_cannot_be_told_is_painted_whole() {
        let mut bad = boxes(everywhere(), &[(5.0, 5.0, 5.0, 5.0, 1)]);
        let good = bad.clone();
        if let Primitive::Mesh(m) = &mut bad.primitive {
            m.indices[1] = 4_000_000_000;
        }
        assert_eq!(
            changed(std::slice::from_ref(&good), &[bad], SIZE, 1.0),
            Changed::All
        );
        // No number for a corner, in a small clip: that clip.
        let clip = Rect::from_min_max(Pos2::new(40.0, 40.0), Pos2::new(50.0, 50.0));
        let nan = boxes(clip, &[(f32::NAN, 5.0, 5.0, 5.0, 1)]);
        let a = areas(changed(
            &[boxes(clip, &[(41.0, 41.0, 2.0, 2.0, 1)])],
            &[nan],
            SIZE,
            1.0,
        ));
        assert_eq!(
            a,
            [Area {
                left: 32,
                top: 32,
                right: 64,
                bottom: 64
            }]
        );
        // Another texture is another picture, wherever it's the same shape.
        let mut other = good.clone();
        if let Primitive::Mesh(m) = &mut other.primitive {
            m.texture_id = TextureId::Managed(7);
        }
        assert_eq!(areas(changed(&[good], &[other], SIZE, 1.0)).len(), 1);
    }

    #[test]
    fn odd_surfaces_are_fine() {
        let f = [boxes(everywhere(), &[(5.0, 5.0, 500.0, 5.0, 1)])];
        for size in [[0, 0], [1, 1], [0, 50], [33, 31], [16_384, 16_384]] {
            for scale in [0.25, 1.0, 1.5, 8.0] {
                changed(&f, &[], size, scale);
            }
        }
    }

    fn some_boxes() -> impl Strategy<Value = Vec<(f32, f32, f32, f32, u8)>> {
        prop::collection::vec(
            (-20f32..660.0, -20f32..420.0, 0f32..200.0, 0f32..90.0, 1u8..),
            0..7,
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
        /// The promise: outside the areas, the two frames are the same.
        #[test]
        fn nothing_that_changed_is_missed(
            (old, kept, new) in (some_boxes(), some_boxes(), some_boxes()),
            (split, scale) in (0usize..7, prop::sample::select(vec![1.0f32, 1.25, 2.0])),
            clip in (0f32..300.0, 0f32..200.0, 50f32..400.0, 50f32..300.0),
        ) {
            let clip = Rect::from_min_size(Pos2::new(clip.0, clip.1), Vec2::new(clip.2, clip.3));
            // Some boxes in both, before and after those of one.
            let at = split.min(kept.len());
            let mix = |own: &Vec<_>| [&kept[..at], own, &kept[at..]].concat();
            let old = [boxes(everywhere(), &kept), boxes(clip, &mix(&old))];
            let new = [boxes(everywhere(), &kept), boxes(clip, &mix(&new))];
            if let Changed::Areas(areas) = changed(&old, &new, SIZE, scale) {
                let (a, b) = (painted(&old, scale), painted(&new, scale));
                for (i, (a, b)) in a.iter().zip(&b).enumerate().filter(|(_, (a, b))| a != b) {
                    let (x, y) = (i as u32 % SIZE[0], i as u32 / SIZE[0]);
                    prop_assert!(
                        areas.iter().any(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)),
                        "{x},{y} went from {a} to {b}, outside {areas:?}"
                    );
                }
                for (i, a) in areas.iter().enumerate() {
                    prop_assert!(a.left < a.right && a.right <= SIZE[0] && a.top < a.bottom && a.bottom <= SIZE[1]);
                    for b in &areas[i + 1..] {
                        prop_assert!(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top);
                    }
                }
            }
        }
    }
}
