//! The strip meter beside every fader (BL-ENC-04): ticks on the fader's own
//! scale, an RMS body, a thinner peak bar above it, a peak-hold tick, and a
//! held block at the top once anything clipped, so clipping changes the
//! shape, not only the colour. A readout under the fader shows one of the
//! smart readings (peak hold, true peak, LUFS); clicking it cycles.

use crate::taper::{db_to_pos, MARKS};
use crate::theme::Theme;
use egui::{pos2, vec2, CornerRadius, Rect, Sense, Stroke, Ui};

/// One meter's latest values, dB / LUFS / LU (from bl-meters via the shell).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub peak_db: f64,
    pub peak_hold_db: f64,
    pub rms_db: f64,
    pub true_peak_db: f64,
    pub true_peak_max_db: f64,
    pub momentary_lufs: f64,
    pub short_term_lufs: f64,
    pub integrated_lufs: f64,
    pub range_lu: f64,
}

impl Reading {
    /// Anything over 0 dBFS (sample or true peak) since the last reset.
    pub fn clipped(&self) -> bool {
        self.peak_hold_db > 0.0 || self.true_peak_max_db > 0.0
    }

    /// Still showing signal (so the GUI keeps animating while it falls).
    pub fn active(&self) -> bool {
        self.peak_hold_db > -90.0 || self.rms_db > -90.0
    }
}

/// Which smart reading the strips' readouts show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Readout {
    #[default]
    PeakHold,
    TruePeak,
    Momentary,
    ShortTerm,
    Integrated,
}

impl Readout {
    pub fn next(self) -> Self {
        match self {
            Readout::PeakHold => Readout::TruePeak,
            Readout::TruePeak => Readout::Momentary,
            Readout::Momentary => Readout::ShortTerm,
            Readout::ShortTerm => Readout::Integrated,
            Readout::Integrated => Readout::PeakHold,
        }
    }

    /// The short unit tag shown after the number.
    pub fn tag(self) -> &'static str {
        match self {
            Readout::PeakHold => "pk",
            Readout::TruePeak => "TP",
            Readout::Momentary => "M",
            Readout::ShortTerm => "S",
            Readout::Integrated => "I",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Readout::PeakHold => "peak hold (dBFS)",
            Readout::TruePeak => "highest true peak (dBTP)",
            Readout::Momentary => "momentary loudness, 400 ms (LUFS)",
            Readout::ShortTerm => "short-term loudness, 3 s (LUFS)",
            Readout::Integrated => "integrated loudness since reset (LUFS)",
        }
    }

    /// "-12.3 pk", "-inf S"; "--" when there's nothing to show.
    pub fn text(self, r: Option<&Reading>) -> String {
        let Some(r) = r else {
            return format!("-- {}", self.tag());
        };
        let v = match self {
            Readout::PeakHold => r.peak_hold_db,
            Readout::TruePeak => r.true_peak_max_db,
            Readout::Momentary => r.momentary_lufs,
            Readout::ShortTerm => r.short_term_lufs,
            Readout::Integrated => r.integrated_lufs,
        };
        if !v.is_finite() || v <= -90.0 {
            format!("-inf {}", self.tag())
        } else {
            format!("{:+.1} {}", v.clamp(-99.9, 99.9), self.tag()).replace("+0.0", "0.0")
        }
    }
}

/// Meter width in points.
pub const WIDTH: f32 = 9.0;

/// Draw a meter `height` tall, its scale lined up with a fader of the same
/// height (the cap's half height is inset at each end, as the fader does).
/// `None` draws an idle meter: ticks and an empty slot.
pub fn meter(ui: &mut Ui, theme: &Theme, height: f32, reading: Option<&Reading>) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let g = ui.painter();
    let inset = theme.cap[1] / 2.0;
    let top = rect.top() + inset;
    let bottom = rect.bottom() - inset;
    let travel = (bottom - top).max(1.0);
    let y_of = |db: f64| {
        let p = if db.is_finite() { db_to_pos(db) } else { 0.0 };
        bottom - p as f32 * travel
    };
    let bar = Rect::from_min_max(pos2(rect.left() + 3.0, top), pos2(rect.right(), bottom));

    // Ticks on the left edge, on the fader's marks.
    for m in MARKS {
        let y = y_of(m).round() + 0.5;
        let colour = if m == 0.0 { theme.text } else { theme.line };
        g.line_segment(
            [pos2(rect.left(), y), pos2(rect.left() + 2.0, y)],
            Stroke::new(1.0, colour),
        );
    }
    g.rect_filled(bar, CornerRadius::same(1), theme.bg);
    g.rect_stroke(
        bar,
        CornerRadius::same(1),
        Stroke::new(1.0, theme.line),
        egui::StrokeKind::Outside,
    );

    if let Some(r) = reading {
        let level = |db: f64, from: f32| {
            Rect::from_min_max(
                pos2(bar.left(), y_of(db).min(from)),
                pos2(bar.right(), from),
            )
        };
        let zero = y_of(0.0);
        // RMS body: the solid part.
        let body = level(r.rms_db, bottom);
        g.rect_filled(body, CornerRadius::ZERO, theme.signal);
        // Peak: a narrower, brighter column above the body.
        if r.peak_db > r.rms_db {
            let p = Rect::from_min_max(
                pos2(bar.center().x - 1.5, y_of(r.peak_db)),
                pos2(bar.center().x + 1.5, body.top()),
            );
            g.rect_filled(p, CornerRadius::ZERO, theme.text);
        }
        // Over 0 dB the column turns the clip colour.
        if r.peak_db > 0.0 {
            g.rect_filled(level(r.peak_db, zero), CornerRadius::ZERO, theme.clip);
        }
        // Peak hold: a 2 px tick across the bar.
        if r.peak_hold_db.is_finite() && r.peak_hold_db > -90.0 {
            let y = y_of(r.peak_hold_db);
            g.rect_filled(
                Rect::from_min_max(pos2(bar.left(), y - 1.0), pos2(bar.right(), y + 1.0)),
                CornerRadius::ZERO,
                if r.peak_hold_db > 0.0 {
                    theme.clip
                } else {
                    theme.text
                },
            );
        }
        // Clipped since reset: a held block above the scale (shape, not only colour).
        if r.clipped() {
            let block =
                Rect::from_min_max(pos2(rect.left(), rect.top()), pos2(rect.right(), top - 1.0));
            g.rect_filled(block, CornerRadius::same(1), theme.clip);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(peak: f64) -> Reading {
        Reading {
            peak_db: peak,
            peak_hold_db: peak,
            rms_db: peak - 3.0,
            true_peak_db: peak,
            true_peak_max_db: peak,
            momentary_lufs: peak - 3.0,
            short_term_lufs: -14.04,
            integrated_lufs: f64::NEG_INFINITY,
            range_lu: 0.0,
        }
    }

    #[test]
    fn readouts_cycle_and_format() {
        let mut m = Readout::default();
        let mut seen = vec![];
        for _ in 0..5 {
            seen.push(m);
            m = m.next();
        }
        assert_eq!(m, Readout::default(), "five readouts, then round again");
        assert_eq!(seen.len(), 5);
        let x = r(-6.0);
        assert_eq!(Readout::PeakHold.text(Some(&x)), "-6.0 pk");
        assert_eq!(Readout::ShortTerm.text(Some(&x)), "-14.0 S");
        assert_eq!(Readout::Integrated.text(Some(&x)), "-inf I");
        assert_eq!(Readout::TruePeak.text(Some(&r(0.04))), "0.0 TP");
        assert_eq!(Readout::TruePeak.text(Some(&r(1.26))), "+1.3 TP");
        assert_eq!(Readout::TruePeak.text(None), "-- TP");
        assert_eq!(Readout::PeakHold.text(Some(&r(f64::NAN))), "-inf pk");
        assert_eq!(Readout::PeakHold.text(Some(&r(1e300))), "+99.9 pk");
    }

    #[test]
    fn clipping_and_activity() {
        assert!(r(0.5).clipped() && !r(-0.1).clipped());
        assert!(r(-20.0).active() && !r(-120.0).active());
    }

    #[test]
    fn any_reading_draws_without_panicking() {
        let theme = Theme::from_tokens();
        let ctx = egui::Context::default();
        for x in [
            None,
            Some(r(-12.0)),
            Some(r(3.0)),
            Some(r(f64::NAN)),
            Some(r(f64::INFINITY)),
            Some(r(-1e308)),
        ] {
            for h in [0.0, 1.0, 40.0, 600.0] {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    meter(ui, &theme, h, x.as_ref());
                });
                out.textures_delta.clear();
            }
        }
    }
}
