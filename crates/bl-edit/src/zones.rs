//! The smart tool: what a click does depends on where in a clip it lands.
//!
//! ```text
//!   ┌fade in┬──────────── select (top half) ───────────┬fade out┐
//!   │       │                                          │        │
//!   trim    ├ ─ ─ ─ ─ ─ ─ gain line (±4 px) ─ ─ ─ ─ ─ ─ ┤   loop
//!   start   │                                          ├────────┤
//!   │       │                                          │   trim
//!   │       │          move (bottom half)              │        │
//!   └───────┴──────────────────────────────────────────┴────────┘
//! ```
//!
//! Edge strips are 8 px wide, or a quarter of the clip when it's narrower
//! than 32 px, so short clips stay movable at every zoom. Fade corners are
//! the top quarter of the edge strips (at most 12 px tall). The loop handle is
//! the rest of the right edge's top half (as in Logic), so looping never takes
//! space from fades, trims or selection. Alt/Option on a trim zone stretches
//! instead of trimming; that's the caller's choice, not a zone.

/// What the pointer will do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    FadeIn,
    FadeOut,
    TrimStart,
    TrimEnd,
    /// Drag to repeat the clip (M6).
    Loop,
    Gain,
    Select,
    Move,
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
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Smart,
        Tool::Trim,
        Tool::Select,
        Tool::Gain,
        Tool::Pencil,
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

/// How near (px) the gain line must be to grab it.
pub const GAIN_REACH: f32 = 4.0;
/// Edge strip width (px) for clips 32 px wide or more.
pub const EDGE: f32 = 8.0;

impl ClipBox {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn edge(&self) -> f32 {
        EDGE.min(self.w / 4.0)
    }

    pub fn corner_height(&self) -> f32 {
        (self.h / 4.0).min(12.0)
    }
}

/// What `tool` does at (`x`, `y`) on clip `b`, or `None` off the clip.
/// `gain_y` is the gain line's height at `x`, when the clip shows one.
pub fn hit(tool: Tool, b: ClipBox, gain_y: Option<f32>, x: f32, y: f32) -> Option<Zone> {
    if !(x.is_finite() && y.is_finite()) || !(b.w > 0.0 && b.h > 0.0) || !b.contains(x, y) {
        return None;
    }
    let (left, right) = (x - b.x, b.x + b.w - x);
    let edge = b.edge();
    let near_left = left < edge;
    let near_right = right <= edge && !near_left;
    let top = y - b.y < b.corner_height();
    let on_line = gain_y.is_some_and(|g| g.is_finite() && (y - g).abs() <= GAIN_REACH);
    Some(match tool {
        Tool::Select => Zone::Select,
        Tool::Gain | Tool::Pencil => Zone::Gain,
        Tool::Trim => {
            if left <= right {
                Zone::TrimStart
            } else {
                Zone::TrimEnd
            }
        }
        Tool::Smart => {
            if near_left && top {
                Zone::FadeIn
            } else if near_right && top {
                Zone::FadeOut
            } else if near_left {
                Zone::TrimStart
            } else if near_right && y < b.y + b.h / 2.0 {
                Zone::Loop
            } else if near_right {
                Zone::TrimEnd
            } else if on_line {
                Zone::Gain
            } else if y < b.y + b.h / 2.0 {
                Zone::Select
            } else {
                Zone::Move
            }
        }
    })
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

    #[test]
    fn each_zone_where_drawn() {
        let h = |x, y| hit(Tool::Smart, B, Some(60.0), x, y);
        assert_eq!(h(102.0, 22.0), Some(Zone::FadeIn));
        assert_eq!(h(497.0, 22.0), Some(Zone::FadeOut));
        assert_eq!(h(102.0, 70.0), Some(Zone::TrimStart));
        assert_eq!(h(497.0, 70.0), Some(Zone::TrimEnd));
        assert_eq!(h(497.0, 45.0), Some(Zone::Loop));
        assert_eq!(h(300.0, 62.0), Some(Zone::Gain));
        assert_eq!(h(300.0, 30.0), Some(Zone::Select));
        assert_eq!(h(300.0, 90.0), Some(Zone::Move));
        assert_eq!(h(99.9, 50.0), None);
        assert_eq!(h(500.0, 50.0), None, "the right edge is exclusive");
        assert_eq!(h(f32::NAN, 50.0), None);
        assert_eq!(
            hit(Tool::Smart, B, None, 300.0, 62.0),
            Some(Zone::Move),
            "no line, no gain zone"
        );
        assert_eq!(hit(Tool::Trim, B, None, 250.0, 50.0), Some(Zone::TrimStart));
        assert_eq!(hit(Tool::Trim, B, None, 350.0, 50.0), Some(Zone::TrimEnd));
        assert_eq!(hit(Tool::Pencil, B, None, 350.0, 90.0), Some(Zone::Gain));
        let mut t = Tool::Smart;
        for _ in 0..5 {
            t = t.next();
        }
        assert_eq!(t, Tool::Smart);
    }

    proptest! {
        /// M2 exit test: every zone hit-tests correctly at all zoom levels.
        /// A clip of any on-screen width (a single pixel up to 100,000) has
        /// every zone where the layout says, each reachable, and every point
        /// inside lands in exactly one.
        #[test]
        fn zones_hold_at_every_width(w in 1.0f32..100_000.0, h in 16.0f32..400.0, fx in 0.0f32..1.0, fy in 0.0f32..1.0) {
            let b = ClipBox { x: -37.5, y: 10.0, w, h };
            let (x, y) = (b.x + fx * w * 0.9999, b.y + fy * h * 0.9999);
            let z = hit(Tool::Smart, b, None, x, y).unwrap();
            let edge = b.edge();
            let left = x - b.x;
            let right = b.x + w - x;
            let top = y - b.y < b.corner_height();
            let expected = if left < edge {
                if top { Zone::FadeIn } else { Zone::TrimStart }
            } else if right <= edge {
                if top { Zone::FadeOut } else if y < b.y + h / 2.0 { Zone::Loop } else { Zone::TrimEnd }
            } else if y < b.y + h / 2.0 { Zone::Select } else { Zone::Move };
            prop_assert_eq!(z, expected);
            // Edge strips never cover more than half the clip, so the middle
            // (select and move) is always there to grab.
            prop_assert!(edge * 2.0 <= w * 0.5 + 1e-3);
            let mid = b.x + w / 2.0;
            prop_assert_eq!(hit(Tool::Smart, b, None, mid, b.y + h * 0.75), Some(Zone::Move));
            prop_assert_eq!(hit(Tool::Smart, b, None, mid, b.y + h * 0.25), Some(Zone::Select));
            prop_assert_eq!(hit(Tool::Smart, b, None, b.x, b.y + h - 1.0), Some(Zone::TrimStart));
        }
    }
}
