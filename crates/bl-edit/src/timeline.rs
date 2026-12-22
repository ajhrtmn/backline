//! Song positions (samples) ↔ screen positions (pixels).

/// Closest zoom: 64 pixels per sample, so single samples are easy to see.
pub const MIN_SAMPLES_PER_PX: f64 = 1.0 / 64.0;
/// Farthest zoom: 24 hours across 100 pixels at 384 kHz.
pub const MAX_SAMPLES_PER_PX: f64 = 384_000.0 * 86_400.0 / 100.0;

/// The visible stretch of the song: which sample is at the left edge and how
/// many samples each pixel covers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timeline {
    /// The sample at x = 0 (may be fractional when zoomed in).
    pub origin: f64,
    pub samples_per_px: f64,
}

impl Default for Timeline {
    fn default() -> Self {
        // About 10 seconds across 1,000 pixels at 48 kHz.
        Timeline {
            origin: 0.0,
            samples_per_px: 480.0,
        }
    }
}

impl Timeline {
    pub fn new(origin: f64, samples_per_px: f64) -> Self {
        let mut t = Timeline {
            origin: 0.0,
            samples_per_px: 1.0,
        };
        t.set_zoom(samples_per_px);
        t.set_origin(origin);
        t
    }

    fn set_zoom(&mut self, spp: f64) {
        self.samples_per_px = if spp.is_finite() {
            spp.clamp(MIN_SAMPLES_PER_PX, MAX_SAMPLES_PER_PX)
        } else {
            480.0
        };
    }

    fn set_origin(&mut self, origin: f64) {
        self.origin = if origin.is_finite() {
            origin.max(0.0)
        } else {
            0.0
        };
    }

    /// The x position of a sample (may be off screen).
    pub fn x_of(&self, sample: f64) -> f64 {
        (sample - self.origin) / self.samples_per_px
    }

    /// The song position under x.
    pub fn sample_at(&self, x: f64) -> f64 {
        self.origin + x * self.samples_per_px
    }

    /// The whole sample under x (never before the song's start).
    pub fn sample_index_at(&self, x: f64) -> i64 {
        let s = self.sample_at(x).floor();
        if s.is_finite() {
            s.clamp(0.0, i64::MAX as f64 / 4.0) as i64
        } else {
            0
        }
    }

    /// Zoom by `factor` (2 = twice as close) keeping the sample under
    /// `anchor_x` where it is.
    pub fn zoom_at(&mut self, anchor_x: f64, factor: f64) {
        if !(factor.is_finite() && factor > 0.0 && anchor_x.is_finite()) {
            return;
        }
        let anchor = self.sample_at(anchor_x);
        self.set_zoom(self.samples_per_px / factor);
        self.set_origin(anchor - anchor_x * self.samples_per_px);
    }

    /// Scroll by `dx` pixels (positive moves later in the song).
    pub fn scroll(&mut self, dx: f64) {
        if dx.is_finite() {
            self.set_origin(self.origin + dx * self.samples_per_px);
        }
    }

    /// Show `start..end` across `width` pixels, with a little room either side.
    pub fn fit(&mut self, start: i64, end: i64, width: f64) {
        let width = if width.is_finite() && width >= 16.0 {
            width
        } else {
            16.0
        };
        let start = start.max(0) as f64;
        let end = (end as f64).max(start + 1.0);
        let span = (end - start) * 1.05;
        self.set_zoom(span / width);
        self.set_origin(start - (end - start) * 0.025);
    }

    /// The playhead went from `before` to `now` with `width` pixels of song
    /// in view: turn the page if it was in view and now isn't. Someone who
    /// scrolled away from it is left where they are. True if the view moved.
    pub fn follow(&mut self, before: i64, now: i64, width: f64) -> bool {
        self.shows(before, width) && self.reveal(now, width)
    }

    /// Bring `at` into view, a little in from the left; nothing moves if
    /// it's in view already. True if the view moved.
    pub fn reveal(&mut self, at: i64, width: f64) -> bool {
        if !(width.is_finite() && width > 0.0) || self.shows(at, width) {
            return false;
        }
        self.set_origin(at.max(0) as f64 - width * 0.05 * self.samples_per_px);
        true
    }

    /// Whether `at` is within the `width` pixels in view.
    pub fn shows(&self, at: i64, width: f64) -> bool {
        (0.0..width).contains(&self.x_of(at.max(0) as f64))
    }

    /// True when single samples are far enough apart to draw as points.
    pub fn shows_samples(&self) -> bool {
        self.samples_per_px <= 0.25
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_anchor_still() {
        let mut t = Timeline::new(48_000.0, 100.0);
        let under = t.sample_at(300.0);
        for _ in 0..40 {
            t.zoom_at(300.0, 1.7);
            assert!((t.sample_at(300.0) - under).abs() < 1e-3 * t.samples_per_px.max(1.0));
        }
        assert_eq!(
            t.samples_per_px, MIN_SAMPLES_PER_PX,
            "stops at 64 px per sample"
        );
        for _ in 0..200 {
            t.zoom_at(300.0, 0.5);
        }
        assert_eq!(t.samples_per_px, MAX_SAMPLES_PER_PX);
        assert!(t.origin >= 0.0);
    }

    #[test]
    fn hostile_numbers_leave_a_usable_view() {
        let mut t = Timeline::new(f64::NAN, f64::INFINITY);
        assert!(t.origin == 0.0 && t.samples_per_px.is_finite());
        t.zoom_at(f64::NAN, 2.0);
        t.zoom_at(10.0, 0.0);
        t.zoom_at(10.0, -3.0);
        t.scroll(f64::NEG_INFINITY);
        t.fit(i64::MAX, i64::MIN, f64::NAN);
        assert!(t.origin.is_finite() && t.samples_per_px.is_finite() && t.samples_per_px > 0.0);
        assert_eq!(t.sample_index_at(f64::INFINITY), 0);
    }

    #[test]
    fn fit_shows_the_whole_range() {
        let mut t = Timeline::default();
        t.fit(48_000, 480_000, 1000.0);
        assert!(t.x_of(48_000.0) > 0.0 && t.x_of(480_000.0) < 1000.0);
    }

    #[test]
    fn the_view_turns_the_page_when_the_playhead_leaves_it() {
        // 1,000 px at 100 samples each: 0 to 100,000 is in view.
        let mut t = Timeline::new(0.0, 100.0);
        assert!(!t.follow(10_000, 20_000, 1000.0), "still in view");
        assert_eq!(t.origin, 0.0);
        assert!(t.follow(99_000, 101_000, 1000.0), "it crossed the edge");
        let x = t.x_of(101_000.0);
        assert!((0.0..200.0).contains(&x), "near the left with room: {x}");
        // Scrolled away by hand: it wasn't in view, so the view stays.
        let mut t = Timeline::new(500_000.0, 100.0);
        assert!(!t.follow(10_000, 11_000, 1000.0));
        assert_eq!(t.origin, 500_000.0);
        // Back to the start while playing: it was in view, so go with it.
        let mut t = Timeline::new(500_000.0, 100.0);
        assert!(t.follow(550_000, 0, 1000.0));
        assert_eq!(t.origin, 0.0);
    }

    #[test]
    fn revealing_moves_the_view_only_when_it_has_to() {
        let mut t = Timeline::new(0.0, 100.0);
        assert!(!t.reveal(50_000, 1000.0));
        assert!(t.reveal(5_000_000, 1000.0));
        assert!((0.0..1000.0).contains(&t.x_of(5_000_000.0)));
        for (at, width) in [
            (i64::MIN, 1000.0),
            (i64::MAX, 0.0),
            (5, f64::NAN),
            (5, -1.0),
        ] {
            t.reveal(at, width);
            t.follow(at, at, width);
            assert!(t.origin.is_finite() && t.origin >= 0.0);
        }
    }
}
