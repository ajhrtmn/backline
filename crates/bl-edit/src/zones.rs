//! The smart tool: what a click does depends on where in a clip it lands.
//!
//! ```text
//!   ┌──┬──────┬───────────────────────────────┬──────┬──────┐
//!   │  │fade  │                               │ fade │      │
//!   │  │in  ◣ │      select (top half)        │ ◢ out│ loop │
//!   │t ├──────┘                               └──────┤      │
//!   │r │ ─ ─ ─ ─ ─ ─ gain line (±4 px) ─ ─ ─ ─ ─ ─ ─ ├──────┤
//!   │i │                                             │ trim │
//!   │m │             move (bottom half)              │ end  │
//!   └──┴─────────────────────────────────────────────┴──────┘
//! ```
//!
//! Nothing shares a spot. The right edge is loop above and trim below, right
//! into its corners; the left edge is all trim. Fades have handles of their
//! own along the top, each sitting where its fade ends, never closer to the
//! edge than the edge strip. Edge strips are 12 px wide, or a quarter of the
//! clip when it's narrower than 48 px, so short clips stay movable at every
//! zoom; below 48 px wide the fade handles step aside (zoom in for them).
//! Rows too thin to split (a folded stack's) only trim and move.
//! Alt/Option on a trim zone stretches instead of trimming; that's the
//! caller's choice, not a zone.

/// What the pointer will do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    FadeIn,
    FadeOut,
    TrimStart,
    TrimEnd,
    /// Drag to repeat the clip.
    Loop,
    Gain,
    Select,
    Move,
    /// Cut where you click.
    Cut,
    /// Draw on the wave itself.
    Wave,
}

impl Zone {
    /// The pointer shape the GUI shows for this zone (BL-ENC-01: never colour alone).
    pub fn cursor(self) -> &'static str {
        match self {
            Zone::FadeIn | Zone::FadeOut => "fade",
            Zone::TrimStart | Zone::TrimEnd => "trim",
            Zone::Loop => "loop",
            Zone::Gain => "gain",
            Zone::Select => "text",
            Zone::Move => "grab",
            Zone::Cut => "cut",
            Zone::Wave => "pencil",
        }
    }
}

/// The edit tool: the smart tool picks by zone; the others do one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tool {
    #[default]
    Smart,
    Trim,
    Select,
    Gain,
    Pencil,
    Scissors,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Smart,
        Tool::Trim,
        Tool::Select,
        Tool::Gain,
        Tool::Pencil,
        Tool::Scissors,
    ];

    /// The next tool (the T key).
    pub fn next(self) -> Tool {
        let i = Tool::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Tool::ALL[(i + 1) % Tool::ALL.len()]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Tool::Smart => "smart",
            Tool::Trim => "trim",
            Tool::Select => "select",
            Tool::Gain => "gain",
            Tool::Pencil => "pencil",
            Tool::Scissors => "scissors",
        }
    }

    pub fn parse(s: &str) -> Option<Tool> {
        Tool::ALL
            .into_iter()
            .find(|t| t.as_str().eq_ignore_ascii_case(s.trim()))
    }
}

/// A clip on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What a clip shows that its zones follow.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shown {
    /// The gain line's height under the pointer, when the clip shows one.
    pub gain_y: Option<f32>,
    /// How far (px) its fades reach in from the start and the end; `None`
    /// for a clip that can't fade (MIDI).
    pub fades: Option<(f32, f32)>,
    /// The height of the strip above an in-place piano roll: all of it moves
    /// the clip, since the roll takes the rest.
    pub header: Option<f32>,
    /// Its wave is so close that it's a line through its samples.
    pub samples: bool,
}

/// How near (px) the gain line must be to grab it.
pub const GAIN_REACH: f32 = 4.0;
/// Edge strip width (px) for clips 48 px wide or more.
pub const EDGE: f32 = 12.0;
/// A fade handle's width and most height (px).
pub const FADE_HANDLE: f32 = 14.0;
/// Clips narrower than this have no fade handles.
pub const FADE_MIN_WIDTH: f32 = 48.0;
/// Clips lower than this (a folded stack's rows) only trim and move.
pub const THIN: f32 = 16.0;

impl ClipBox {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn edge(&self) -> f32 {
        EDGE.min(self.w / 4.0)
    }

    /// The fade-in and fade-out handles, when the clip has room for them.
    /// Each is centred on where its fade ends, kept off the edge strips.
    pub fn fade_handles(&self, fades: (f32, f32)) -> Option<[ClipBox; 2]> {
        if self.w < FADE_MIN_WIDTH || self.h < THIN {
            return None;
        }
        let edge = self.edge();
        let w = FADE_HANDLE.min((self.w - edge * 2.0) / 4.0);
        let h = FADE_HANDLE.min(self.h * 0.45);
        let (near, far) = (edge + w / 2.0, self.w - edge - w / 2.0);
        // `max` first: a fade that isn't a number counts as none.
        let place = |centre: f32| ClipBox {
            x: self.x + centre - w / 2.0,
            y: self.y,
            w,
            h,
        };
        Some([
            place(fades.0.max(near).min(far)),
            place(self.w - fades.1.max(near).min(far)),
        ])
    }
}

/// What `tool` does at (`x`, `y`) on clip `b`, or `None` off the clip.
pub fn hit(tool: Tool, b: ClipBox, shown: Shown, x: f32, y: f32) -> Option<Zone> {
    if !(x.is_finite() && y.is_finite()) || !(b.w > 0.0 && b.h > 0.0) || !b.contains(x, y) {
        return None;
    }
    let (left, right) = (x - b.x, b.x + b.w - x);
    let edge = b.edge();
    let near_left = left < edge;
    let near_right = right <= edge && !near_left;
    let top_half = y < b.y + b.h / 2.0;
    let on_line = shown
        .gain_y
        .is_some_and(|g| g.is_finite() && (y - g).abs() <= GAIN_REACH);
    Some(match tool {
        Tool::Select => Zone::Select,
        Tool::Pencil if shown.samples => Zone::Wave,
        Tool::Gain | Tool::Pencil => Zone::Gain,
        Tool::Scissors => Zone::Cut,
        Tool::Trim => {
            if left <= right {
                Zone::TrimStart
            } else {
                Zone::TrimEnd
            }
        }
        Tool::Smart => {
            if near_left {
                Zone::TrimStart
            } else if near_right && top_half && b.h >= THIN {
                Zone::Loop
            } else if near_right {
                Zone::TrimEnd
            } else if let Some(fade) = fade_at(b, shown, x, y) {
                fade
            } else if shown.header.is_some_and(|h| y < b.y + h) {
                Zone::Move
            } else if on_line {
                Zone::Gain
            } else if top_half {
                Zone::Select
            } else {
                Zone::Move
            }
        }
    })
}

/// The fade handle at a point. Where the two meet, the nearer one; dead on
/// the middle of both, the side of it the pointer is on.
fn fade_at(b: ClipBox, shown: Shown, x: f32, y: f32) -> Option<Zone> {
    let [a, z] = b.fade_handles(shown.fades?)?;
    let middle = (a.x + z.x + a.w) / 2.0;
    match (a.contains(x, y), z.contains(x, y)) {
        (true, true) if x < middle => Some(Zone::FadeIn),
        (true, false) => Some(Zone::FadeIn),
        (_, true) => Some(Zone::FadeOut),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const B: ClipBox = ClipBox {
        x: 100.0,
        y: 20.0,
        w: 400.0,
        h: 80.0,
    };

    fn shown(gain_y: Option<f32>, fades: Option<(f32, f32)>) -> Shown {
        Shown {
            gain_y,
            fades,
            header: None,
            samples: false,
        }
    }

    #[test]
    fn each_zone_where_drawn() {
        let h = |x, y| hit(Tool::Smart, B, shown(Some(60.0), Some((0.0, 0.0))), x, y);
        assert_eq!(h(499.0, 20.0), Some(Zone::Loop), "right in the corner");
        assert_eq!(h(490.0, 45.0), Some(Zone::Loop));
        assert_eq!(h(497.0, 70.0), Some(Zone::TrimEnd));
        assert_eq!(h(499.0, 99.0), Some(Zone::TrimEnd), "the lower corner");
        assert_eq!(h(100.0, 20.0), Some(Zone::TrimStart), "the left corner");
        assert_eq!(h(102.0, 70.0), Some(Zone::TrimStart));
        assert_eq!(h(118.0, 25.0), Some(Zone::FadeIn));
        assert_eq!(h(481.0, 25.0), Some(Zone::FadeOut));
        assert_eq!(h(300.0, 62.0), Some(Zone::Gain));
        assert_eq!(h(300.0, 30.0), Some(Zone::Select));
        assert_eq!(h(300.0, 90.0), Some(Zone::Move));
        assert_eq!(h(99.9, 50.0), None);
        assert_eq!(h(500.0, 50.0), None, "the right edge is exclusive");
        assert_eq!(h(f32::NAN, 50.0), None);
        let plain = Shown::default();
        assert_eq!(
            hit(Tool::Smart, B, plain, 300.0, 62.0),
            Some(Zone::Move),
            "no line, no gain zone"
        );
        assert_eq!(
            hit(Tool::Trim, B, plain, 250.0, 50.0),
            Some(Zone::TrimStart)
        );
        assert_eq!(hit(Tool::Trim, B, plain, 350.0, 50.0), Some(Zone::TrimEnd));
        assert_eq!(hit(Tool::Pencil, B, plain, 350.0, 90.0), Some(Zone::Gain));
        let close = Shown {
            samples: true,
            ..plain
        };
        assert_eq!(hit(Tool::Pencil, B, close, 350.0, 90.0), Some(Zone::Wave));
        assert_eq!(hit(Tool::Gain, B, close, 350.0, 90.0), Some(Zone::Gain));
        for (x, y) in [(100.0, 20.0), (300.0, 60.0), (499.0, 99.0)] {
            assert_eq!(hit(Tool::Scissors, B, plain, x, y), Some(Zone::Cut));
        }
        let mut t = Tool::Smart;
        for _ in Tool::ALL {
            t = t.next();
        }
        assert_eq!(t, Tool::Smart);
    }

    #[test]
    fn a_fade_is_grabbed_where_it_ends() {
        let h = |fades, x| hit(Tool::Smart, B, shown(None, Some(fades)), x, 25.0);
        assert_eq!(h((100.0, 60.0), 200.0), Some(Zone::FadeIn));
        assert_eq!(h((100.0, 60.0), 440.0), Some(Zone::FadeOut));
        assert_eq!(h((100.0, 60.0), 118.0), Some(Zone::Select), "it moved");
        // Fades that meet can both be grabbed, from their own sides.
        assert_eq!(h((200.0, 200.0), 296.0), Some(Zone::FadeIn));
        assert_eq!(h((200.0, 200.0), 304.0), Some(Zone::FadeOut));
        // Nonsense stays on the clip.
        for bad in [f32::NAN, f32::INFINITY, -5.0] {
            let [a, z] = B.fade_handles((bad, bad)).unwrap();
            for r in [a, z] {
                assert!(r.x >= B.x + EDGE && r.x + r.w <= B.x + B.w - EDGE, "{r:?}");
            }
        }
    }

    #[test]
    fn midi_clips_and_thin_rows_have_no_fades_and_a_roll_leaves_a_strip_to_move_by() {
        let midi = Shown {
            header: Some(14.0),
            ..Default::default()
        };
        assert_eq!(hit(Tool::Smart, B, midi, 118.0, 25.0), Some(Zone::Move));
        assert_eq!(hit(Tool::Smart, B, midi, 498.0, 25.0), Some(Zone::Loop));
        let thin = ClipBox { h: 5.0, ..B };
        let s = shown(None, Some((0.0, 0.0)));
        assert_eq!(hit(Tool::Smart, thin, s, 498.0, 21.0), Some(Zone::TrimEnd));
        assert_eq!(hit(Tool::Smart, thin, s, 118.0, 21.0), Some(Zone::Select));
    }

    proptest! {
        /// M2 exit test: every zone hit-tests correctly at all zoom levels.
        /// A clip of any on-screen width (a single pixel up to 100,000) has
        /// every zone where the layout says, each reachable, and every point
        /// inside lands in exactly one.
        #[test]
        fn zones_hold_at_every_width(
            w in 1.0f32..100_000.0, h in 16.0f32..400.0,
            fx in 0.0f32..1.0, fy in 0.0f32..1.0,
            fade_in in 0.0f32..1.0, fade_out in 0.0f32..1.0,
        ) {
            let b = ClipBox { x: -37.5, y: 10.0, w, h };
            let fades = (fade_in * w, fade_out * (1.0 - fade_in) * w);
            let s = shown(None, Some(fades));
            let (x, y) = (b.x + fx * w * 0.9999, b.y + fy * h * 0.9999);
            let z = hit(Tool::Smart, b, s, x, y).unwrap();
            let edge = b.edge();
            let left = x - b.x;
            let right = b.x + w - x;
            let upper = y < b.y + h / 2.0;
            let on_fade = b.fade_handles(fades).is_some_and(|f| f.iter().any(|r| r.contains(x, y)));
            if left < edge {
                prop_assert_eq!(z, Zone::TrimStart);
            } else if right <= edge {
                prop_assert_eq!(z, if upper { Zone::Loop } else { Zone::TrimEnd });
            } else if on_fade {
                prop_assert!(matches!(z, Zone::FadeIn | Zone::FadeOut));
            } else {
                prop_assert_eq!(z, if upper { Zone::Select } else { Zone::Move });
            }
            // Edge strips never cover more than half the clip, so the middle
            // is always there to grab, and loop and trim each get half of
            // the right edge.
            prop_assert!(edge * 2.0 <= w * 0.5 + 1e-3);
            let mid = b.x + w / 2.0;
            let end = b.x + w - edge / 2.0;
            prop_assert_eq!(hit(Tool::Smart, b, s, mid, b.y + h * 0.75), Some(Zone::Move));
            prop_assert_eq!(hit(Tool::Smart, b, s, end, b.y + h * 0.25), Some(Zone::Loop));
            prop_assert_eq!(hit(Tool::Smart, b, s, end, b.y + h * 0.75), Some(Zone::TrimEnd));
            prop_assert_eq!(hit(Tool::Smart, b, s, b.x, b.y + h - 1.0), Some(Zone::TrimStart));
        }
    }
}
