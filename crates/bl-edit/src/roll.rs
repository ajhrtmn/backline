//! The piano roll's rules (M4): where a tick and a pitch are on screen,
//! what the pointer is over, and what a gesture writes. One set of rules
//! for the editor window and the in-place view on tall tracks (M4-ux,
//! decision 6); drawing lives in bl-webui. Every edit is a `note.*`
//! command line, so it is one undo step, logged, and snapped by scale lock
//! like any other note edit.

use bl_model::{NoteClock, MAX_TICK, TICKS_PER_QUARTER};

/// How close to a note's right end (in points) the pointer changes its length.
pub const END_GRAB: f32 = 6.0;
/// Lowest and highest pitch a roll shows.
pub const LOW: u8 = 0;
pub const HIGH: u8 = 127;

/// A note as the roll sees it: id, pitch, start and length in ticks, velocity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollNote {
    pub id: String,
    pub pitch: u8,
    pub start: i64,
    pub length: i64,
    pub velocity: u8,
}

impl RollNote {
    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.length)
    }
}

/// Ticks across, pitches down. `x0` is where tick 0 (the clip's content
/// origin) is; `top` is the pitch whose row starts at `y0` (higher pitches
/// are above it, off the top).
#[derive(Debug, Clone, PartialEq)]
pub struct Axes<'a> {
    pub x0: f32,
    pub px_per_tick: f32,
    pub y0: f32,
    pub top: f32,
    pub row: f32,
    /// On the song's own timeline, where the tempo changes under the clip:
    /// ticks aren't evenly spaced.
    pub bent: Option<Bent<'a>>,
}

/// Ticks placed by the song's tempo map.
#[derive(Debug, Clone, PartialEq)]
pub struct Bent<'a> {
    pub clock: NoteClock<'a>,
    /// The song sample at x = 0, and samples to a point.
    pub zero: f64,
    pub samples_per_px: f64,
}

impl<'a> Axes<'a> {
    /// Axes that fit `pitches` (with a little room) into a height, for the
    /// in-place view; an empty clip shows the octave around middle C.
    pub fn fit(x0: f32, px_per_tick: f32, y0: f32, height: f32, pitches: &[u8]) -> Axes<'a> {
        let (lo, hi) = match (pitches.iter().min(), pitches.iter().max()) {
            (Some(&lo), Some(&hi)) => (lo, hi),
            _ => (60, 71),
        };
        let mut lo = i32::from(lo) - 2;
        let mut hi = i32::from(hi) + 2;
        while hi - lo + 1 < 12 {
            lo -= 1;
            hi += 1;
        }
        let lo = lo.max(i32::from(LOW));
        let hi = hi.min(i32::from(HIGH));
        let rows = (hi - lo + 1).max(1) as f32;
        Axes {
            x0,
            px_per_tick: sane(px_per_tick, 1e-3),
            y0,
            top: hi as f32,
            row: sane(height / rows, 1.0),
            bent: None,
        }
    }

    pub fn x(&self, tick: i64) -> f32 {
        self.x_at(tick as f64)
    }

    /// Between ticks too.
    pub fn x_at(&self, tick: f64) -> f32 {
        match &self.bent {
            None => self.x0 + tick as f32 * self.px_per_tick,
            Some(b) => ((b.clock.frame(tick) - b.zero) / b.samples_per_px) as f32,
        }
    }

    /// The tick at `x` (not snapped), never before the clip's origin.
    pub fn tick(&self, x: f32) -> i64 {
        let tick = match &self.bent {
            None => f64::from((x - self.x0) / self.px_per_tick),
            Some(b) => b.clock.tick(b.zero + f64::from(x) * b.samples_per_px),
        };
        (tick.round() as i64).clamp(0, MAX_TICK - 1)
    }

    /// The top of a pitch's row.
    pub fn y(&self, pitch: u8) -> f32 {
        self.y0 + (self.top - f32::from(pitch)) * self.row
    }

    /// The pitch whose row holds `y`.
    pub fn pitch(&self, y: f32) -> u8 {
        let p = (self.top - ((y - self.y0) / self.row).floor()).round();
        p.clamp(f32::from(LOW), f32::from(HIGH)) as u8
    }

    /// Scroll by `rows` (positive shows higher pitches), keeping the top in range.
    pub fn scroll(&mut self, rows: f32, visible_rows: f32) {
        let max = f32::from(HIGH);
        let min = (f32::from(LOW) + visible_rows - 1.0).min(max);
        self.top = (self.top + rows).clamp(min, max);
    }
}

fn sane(v: f32, min: f32) -> f32 {
    if v.is_finite() && v >= min {
        v
    } else {
        min
    }
}

/// What the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The note's body: drag to move it.
    Body(usize),
    /// Its right end: drag to change its length.
    End(usize),
}

/// The note under a point, topmost (last drawn) first.
pub fn hit(notes: &[RollNote], a: &Axes, x: f32, y: f32) -> Option<Part> {
    let p = a.pitch(y);
    notes.iter().enumerate().rev().find_map(|(i, n)| {
        if n.pitch != p {
            return None;
        }
        let (x0, x1) = (a.x(n.start), a.x(n.end()).max(a.x(n.start) + 3.0));
        if x < x0 || x > x1 {
            return None;
        }
        Some(if x1 - x <= END_GRAB.min((x1 - x0) / 2.0) {
            Part::End(i)
        } else {
            Part::Body(i)
        })
    })
}

/// Snap a tick to `grid` ticks (no snapping when `grid` is below 2).
pub fn snap(tick: i64, grid: i64) -> i64 {
    if grid < 2 {
        return tick.clamp(0, MAX_TICK - 1);
    }
    let down = tick.div_euclid(grid) * grid;
    let t = if tick - down >= grid / 2 {
        down + grid
    } else {
        down
    };
    t.clamp(0, MAX_TICK - 1)
}

/// A gesture's result, before it's a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Add {
        pitch: u8,
        start: i64,
        length: i64,
        velocity: u8,
    },
    Move {
        id: String,
        pitch: u8,
        start: i64,
    },
    Resize {
        id: String,
        length: i64,
    },
    Remove {
        id: String,
    },
}

impl Edit {
    /// The command line for this edit in `clip` (already quoted).
    pub fn command(&self, clip: &str) -> String {
        match self {
            Edit::Add {
                pitch,
                start,
                length,
                velocity,
            } => format!("note.add {clip} {pitch} {start}t {length}t --vel {velocity}"),
            Edit::Move { id, pitch, start } => {
                format!("note.edit {clip} {id} --pitch {pitch} --at {start}t")
            }
            Edit::Resize { id, length } => format!("note.edit {clip} {id} --length {length}t"),
            Edit::Remove { id } => format!("note.remove {clip} {id}"),
        }
    }
}

/// A click on empty space: a note of `length` at the snapped tick.
pub fn add_at(a: &Axes, x: f32, y: f32, grid: i64, length: i64) -> Edit {
    let start = if grid >= 2 {
        // A click lands in the cell it's in, not the nearest line.
        a.tick(x).div_euclid(grid) * grid
    } else {
        a.tick(x)
    };
    let start = start.clamp(0, MAX_TICK - 1);
    Edit::Add {
        pitch: a.pitch(y),
        start,
        length: length.clamp(1, MAX_TICK - start),
        velocity: 100,
    }
}

/// A drag of a note's body from `from` to `to`: it moves by whole grid
/// steps in time and whole rows in pitch. `None` if it didn't move.
pub fn moved(n: &RollNote, a: &Axes, from: (f32, f32), to: (f32, f32), grid: i64) -> Option<Edit> {
    let dt = ((to.0 - from.0) / a.px_per_tick).round() as i64;
    let start = if grid >= 2 {
        snap(n.start + dt, grid)
    } else {
        n.start + dt
    };
    let start = start.clamp(0, MAX_TICK - n.length.clamp(1, MAX_TICK));
    let dp = i32::from(a.pitch(to.1)) - i32::from(a.pitch(from.1));
    let pitch = (i32::from(n.pitch) + dp).clamp(i32::from(LOW), i32::from(HIGH)) as u8;
    (start != n.start || pitch != n.pitch).then(|| Edit::Move {
        id: n.id.clone(),
        pitch,
        start,
    })
}

/// A drag of a note's end to `x`: its end snaps to the grid, and it keeps
/// at least one grid step (one tick without a grid). `None` if unchanged.
pub fn resized(n: &RollNote, a: &Axes, x: f32, grid: i64) -> Option<Edit> {
    let end = a.tick(x);
    let end = if grid >= 2 { snap(end, grid) } else { end };
    let max = (MAX_TICK - n.start).max(1);
    let length = (end - n.start).clamp(grid.max(1).min(max), max);
    (length != n.length).then(|| Edit::Resize {
        id: n.id.clone(),
        length,
    })
}

/// Notes of other clips that overlap this one's time, moved into its ticks
/// (ghost notes, plan §2d). `offset` is the other clip's origin minus this
/// one's, in ticks. At most `cap` come back.
pub fn ghosts(other: &[RollNote], offset: i64, from: i64, to: i64, cap: usize) -> Vec<RollNote> {
    other
        .iter()
        .filter_map(|n| {
            let start = n.start.checked_add(offset)?;
            let end = start.checked_add(n.length)?;
            (end > from && start < to && start >= 0).then(|| RollNote { start, ..n.clone() })
        })
        .take(cap)
        .collect()
}

/// The default length for new notes: one grid step, a 16th at least.
pub fn new_length(grid: i64) -> i64 {
    grid.max(TICKS_PER_QUARTER / 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const Q: i64 = TICKS_PER_QUARTER;

    fn axes() -> Axes<'static> {
        // A quarter note is 40 points; rows are 10 points, C5 (72) on top.
        Axes {
            x0: 100.0,
            px_per_tick: 40.0 / Q as f32,
            y0: 0.0,
            top: 72.0,
            row: 10.0,
            bent: None,
        }
    }

    #[test]
    fn notes_under_a_tempo_change_are_drawn_where_they_sound() {
        use bl_model::{Clip, NodeKind, Project};
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let note = bl_model::Note {
            pitch: 60,
            start: 0,
            length: Q,
            velocity: 100,
            id: Default::default(),
        };
        let clip = Clip {
            length: 192_000,
            notes: vec![note].into(),
            ..Default::default()
        };
        p.add_clip(t, &clip).unwrap();
        p.add_tempo(2 * Q, 60.0, false).unwrap(); // half speed from beat 3
        let s = p.snapshot();
        let clock = s.roots[0].clips[0].note_clock(&s.tempo);
        let mut a = axes();
        a.bent = Some(Bent {
            clock,
            zero: 0.0,
            samples_per_px: 1_000.0,
        });
        // 24,000 samples a quarter, then 48,000.
        let xs: Vec<f32> = (0..5).map(|q| a.x(q * Q)).collect();
        assert_eq!(xs, [0.0, 24.0, 48.0, 96.0, 144.0]);
        for tick in [0, 1, Q, 2 * Q - 1, 2 * Q, 3 * Q + 7] {
            let back = a.tick(a.x(tick));
            assert!((back - tick).abs() <= 1, "{tick} came back as {back}");
        }
        assert_eq!(a.tick(-50.0), 0);
        assert!(a.tick(f32::NAN) >= 0 && a.tick(f32::INFINITY) < MAX_TICK);
    }

    fn note(id: &str, pitch: u8, start: i64, length: i64) -> RollNote {
        RollNote {
            id: id.into(),
            pitch,
            start,
            length,
            velocity: 100,
        }
    }

    #[test]
    fn ticks_and_pitches_round_trip() {
        let a = axes();
        assert_eq!(a.x(Q), 140.0);
        assert_eq!(a.tick(140.0), Q);
        assert_eq!(a.tick(-1000.0), 0, "never before the origin");
        assert_eq!(a.y(72), 0.0);
        assert_eq!(a.pitch(5.0), 72);
        assert_eq!(a.pitch(15.0), 71);
        assert_eq!(a.pitch(1e9), LOW);
        assert_eq!(a.pitch(-1e9), HIGH);
    }

    #[test]
    fn the_pointer_finds_bodies_and_ends() {
        let a = axes();
        let n = [note("a", 71, 0, Q), note("b", 71, Q, Q)];
        assert_eq!(hit(&n, &a, 110.0, 15.0), Some(Part::Body(0)));
        assert_eq!(hit(&n, &a, 137.0, 15.0), Some(Part::End(0)));
        assert_eq!(hit(&n, &a, 150.0, 15.0), Some(Part::Body(1)));
        assert_eq!(hit(&n, &a, 110.0, 25.0), None, "another row");
        assert_eq!(hit(&n, &a, 300.0, 15.0), None);
    }

    #[test]
    fn gestures_write_note_commands() {
        let a = axes();
        let n = note("n1@p", 71, Q, Q / 2);
        let grid = Q / 4;
        // Click in the middle of the second 16th of beat 2, row 70.
        let e = add_at(&a, 100.0 + 40.0 * 1.3, 25.0, grid, Q / 4);
        assert_eq!(e.command("c"), "note.add c 70 1200t 240t --vel 100");
        // Drag right by a quarter and up a row.
        let e = moved(&n, &a, (150.0, 15.0), (190.0, 5.0), grid).unwrap();
        assert_eq!(e.command("c"), "note.edit c n1@p --pitch 72 --at 1920t");
        assert_eq!(moved(&n, &a, (150.0, 15.0), (152.0, 16.0), grid), None);
        // Drag the end to beat 3.
        let e = resized(&n, &a, 100.0 + 80.0, grid).unwrap();
        assert_eq!(e.command("c"), "note.edit c n1@p --length 960t");
        // Drag the end before the start: one grid step remains.
        let e = resized(&n, &a, 0.0, grid).unwrap();
        assert_eq!(
            e,
            Edit::Resize {
                id: "n1@p".into(),
                length: grid
            }
        );
        assert_eq!(
            Edit::Remove { id: "x".into() }.command("c"),
            "note.remove c x"
        );
    }

    #[test]
    fn fitting_shows_every_note_with_room() {
        let a = Axes::fit(0.0, 0.1, 0.0, 120.0, &[60, 64]);
        assert!(a.y(64) >= 0.0 && a.y(58) + a.row <= 120.0 + 0.01);
        let a = Axes::fit(0.0, f32::NAN, 0.0, f32::NAN, &[]);
        assert!(a.px_per_tick > 0.0 && a.row >= 1.0);
        let a = Axes::fit(0.0, 0.1, 0.0, 100.0, &[0, 127]);
        assert_eq!(a.top, 127.0);
        let mut a = axes();
        a.scroll(1e6, 20.0);
        assert_eq!(a.top, 127.0);
        a.scroll(-1e6, 20.0);
        assert_eq!(a.top, 19.0);
    }

    #[test]
    fn ghosts_move_into_this_clips_time() {
        let other = [note("g", 40, 0, Q), note("h", 41, 10 * Q, Q)];
        let g = ghosts(&other, 2 * Q, 0, 4 * Q, 100);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].start, 2 * Q);
        assert!(ghosts(&other, i64::MAX, 0, 4 * Q, 100).is_empty());
        assert!(
            ghosts(&other, -5 * Q, 0, 4 * Q, 100).is_empty(),
            "before the origin"
        );
    }

    proptest! {
        /// Any gesture anywhere: the command it writes keeps the note in a clip.
        #[test]
        fn gestures_never_leave_the_clip(
            x in -1e7f32..1e7, y in -1e5f32..1e5, x2 in -1e7f32..1e7, y2 in -1e5f32..1e5,
            start in 0i64..MAX_TICK - 1, len in 1i64..100_000, grid in 0i64..4000,
            ppt in 1e-6f32..10.0,
        ) {
            let a = Axes { px_per_tick: ppt, ..axes() };
            let n = note("n", 60, start, len.min(MAX_TICK - start));
            if let Edit::Add { start, length, pitch, .. } = add_at(&a, x, y, grid, new_length(grid)) {
                prop_assert!(start >= 0 && length >= 1 && start + length <= MAX_TICK && pitch <= 127);
            }
            if let Some(Edit::Move { start, pitch, .. }) = moved(&n, &a, (x, y), (x2, y2), grid) {
                prop_assert!(start >= 0 && start + n.length <= MAX_TICK && pitch <= 127);
            }
            if let Some(Edit::Resize { length, .. }) = resized(&n, &a, x2, grid) {
                prop_assert!(length >= 1 && n.start + length <= MAX_TICK);
            }
        }
    }
}
