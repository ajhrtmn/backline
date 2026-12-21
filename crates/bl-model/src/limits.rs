//! Limits that keep every project, including a damaged or hostile one, safe
//! to open: values outside them are refused when set and clamped when read.

/// Deepest nesting of stacks (top level is depth 0).
pub const MAX_DEPTH: usize = 32;
/// Most tracks and stacks one song may hold. A hard ceiling so a hostile
/// or runaway project stays openable; the machine-scaled soft limit (plan
/// §2q) warns well before it. Kept under the meter bank's 4096 slots.
pub const MAX_NODES: usize = 4000;
pub const FADER_MIN_DB: f64 = -144.0;
pub const FADER_MAX_DB: f64 = 12.0;
pub const CLIP_GAIN_MAX_DB: f64 = 48.0;
pub const SAMPLE_RATE_MIN: u32 = 8_000;
pub const SAMPLE_RATE_MAX: u32 = 768_000;
pub const TEMPO_MIN: f64 = 20.0;
pub const TEMPO_MAX: f64 = 999.0;
pub const NAME_MAX_CHARS: usize = 256;

pub fn fader_db(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(FADER_MIN_DB, FADER_MAX_DB)
    } else {
        0.0
    }
}
pub fn pan(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}
pub fn clip_gain_db(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(-CLIP_GAIN_MAX_DB, CLIP_GAIN_MAX_DB)
    } else {
        0.0
    }
}
pub fn sample_rate(v: f64) -> u32 {
    if v.is_finite() && v >= SAMPLE_RATE_MIN as f64 && v <= SAMPLE_RATE_MAX as f64 {
        v as u32
    } else {
        48_000
    }
}
pub fn tempo(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(TEMPO_MIN, TEMPO_MAX)
    } else {
        120.0
    }
}
pub fn name(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(NAME_MAX_CHARS)
        .collect()
}

/// How much faster or slower a clip may play, and how far it may be
/// transposed (§2g: a loop follows the song's tempo and key).
pub const CLIP_SPEED_MIN: f64 = 0.25;
pub const CLIP_SPEED_MAX: f64 = 4.0;
pub const CLIP_TRANSPOSE_MAX: i8 = 24;

pub fn clip_speed(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v.clamp(CLIP_SPEED_MIN, CLIP_SPEED_MAX)
    } else {
        1.0
    }
}
pub fn clip_transpose(v: f64) -> i8 {
    if v.is_finite() {
        let max = f64::from(CLIP_TRANSPOSE_MAX);
        v.clamp(-max, max).round() as i8
    } else {
        0
    }
}
