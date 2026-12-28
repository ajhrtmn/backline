//! The song's time as what keeps time with it counts it.

use bl_dsp::Beats;
use bl_model::TempoMap;

/// A place read on a line is meant to be on it: this many samples cover the
/// last digits of the arithmetic, and are never heard.
pub const ON_THE_LINE: f64 = 1e-3;

/// A time in the song, in seconds, counted in quarter notes and in bars.
pub fn beats_at(m: &TempoMap, seconds: f64) -> Beats {
    if m.is_steady() || seconds < 0.0 {
        let quarters = seconds * m.start_bpm() / 60.0;
        return Beats {
            quarters,
            bars: quarters / m.start_meter().quarters(),
        };
    }
    let quarters = m.quarter(seconds * f64::from(m.rate()) + ON_THE_LINE);
    let b = m.bar_beat(quarters);
    let into = f64::from(b.beat as i32 - 1) + b.part;
    Beats {
        quarters,
        bars: (b.bar - 1) as f64 + into / f64::from(m.meter_of_bar(b.bar).beats),
    }
}
