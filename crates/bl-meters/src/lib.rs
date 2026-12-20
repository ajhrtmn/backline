//! Smart meters (plan §2l): what a strip or the master shows, measured the
//! way broadcast and streaming loudness is specified.
//!
//! | Measure | How | Module |
//! |---|---|---|
//! | Sample peak, with hold | the largest sample, held for a while, then falling | [`level`] |
//! | True peak | 4× oversampled peak (ITU-R BS.1770-4 Annex 2), in dBTP | [`truepeak`] |
//! | RMS | a 300 ms window, sine-referenced (a full-scale sine reads 0 dB) | [`level`] |
//! | Loudness | K-weighted, gated LUFS: momentary 400 ms, short-term 3 s, integrated (EBU R128) | [`loudness`] |
//!
//! Every meter is made for one sample rate and channel count, allocates only
//! when it's made, and then never allocates, locks or panics: [`Meter::process`]
//! is safe on the audio thread. Readings come out as plain numbers for the GUI.

pub mod bank;
pub mod level;
pub mod loudness;
pub mod truepeak;

pub use bank::MeterBank;
pub use level::Level;
pub use loudness::Loudness;
pub use truepeak::TruePeak;

/// Silence, in dB: what a meter reads with no signal.
pub const FLOOR_DB: f64 = -150.0;

/// Linear gain to dB, floored at [`FLOOR_DB`] (never -inf or NaN).
pub fn to_db(gain: f64) -> f64 {
    if gain.is_finite() && gain > 0.0 {
        (20.0 * gain.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

/// One strip's meter: everything at once.
pub struct Meter {
    pub level: Level,
    pub true_peak: TruePeak,
    pub loudness: Loudness,
    /// True peak costs the most; strips show it when you switch it on, the
    /// master always does.
    pub true_peak_on: bool,
}

/// What the GUI draws, all in dB (LU-scaled LUFS for loudness).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub peak_db: f64,
    pub peak_hold_db: f64,
    pub rms_db: f64,
    pub true_peak_db: f64,
    /// The highest true peak since the last reset.
    pub true_peak_max_db: f64,
    pub momentary_lufs: f64,
    pub short_term_lufs: f64,
    pub integrated_lufs: f64,
    /// Loudness range (EBU Tech 3342), in LU.
    pub range_lu: f64,
}

impl Meter {
    /// A meter for `channels` channels (1–8) at `rate` Hz (8 kHz–384 kHz).
    pub fn new(rate: f64, channels: usize) -> Self {
        Meter {
            level: Level::new(rate, channels),
            true_peak: TruePeak::new(channels),
            loudness: Loudness::new(rate, channels),
            true_peak_on: true,
        }
    }

    /// A strip's meter: peak, RMS and loudness; true peak off until asked for.
    pub fn strip(rate: f64, channels: usize) -> Self {
        Meter {
            true_peak_on: false,
            ..Meter::new(rate, channels)
        }
    }

    /// Feed one block; `channels[c]` holds channel c's samples (all the same
    /// length). Extra or missing channels are ignored.
    pub fn process(&mut self, channels: &[&[f32]]) {
        self.level.process(channels);
        if self.true_peak_on {
            self.true_peak.process(channels);
        }
        self.loudness.process(channels);
    }

    pub fn reading(&self) -> Reading {
        Reading {
            peak_db: self.level.peak_db(),
            peak_hold_db: self.level.hold_db(),
            rms_db: self.level.rms_db(),
            true_peak_db: self.true_peak.recent_db(),
            true_peak_max_db: self.true_peak.max_db(),
            momentary_lufs: self.loudness.momentary(),
            short_term_lufs: self.loudness.short_term(),
            integrated_lufs: self.loudness.integrated(),
            range_lu: self.loudness.range(),
        }
    }

    /// Forget peaks, holds and the integrated loudness (the meter's reset button).
    pub fn reset(&mut self) {
        self.level.reset();
        self.true_peak.reset();
        self.loudness.reset();
    }
}

/// The rate and channel limits every meter clamps to.
pub(crate) fn clamp_setup(rate: f64, channels: usize) -> (f64, usize) {
    let rate = if rate.is_finite() {
        rate.clamp(8_000.0, 384_000.0)
    } else {
        48_000.0
    };
    (rate, channels.clamp(1, 8))
}
