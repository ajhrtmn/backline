//! Fader taper: where a level sits along the fader's travel. Most of the
//! travel goes to the range people mix in (-24 to +6 dB); the bottom is
//! silence. Every fader, send and automation lane of a level uses it.

/// (dB, position) pairs, bottom (0) to top (1).
const POINTS: [(f64, f64); 10] = [
    (-60.0, 0.03),
    (-48.0, 0.08),
    (-36.0, 0.16),
    (-24.0, 0.28),
    (-18.0, 0.37),
    (-12.0, 0.48),
    (-6.0, 0.61),
    (0.0, 0.75),
    (6.0, 0.88),
    (12.0, 1.0),
];

/// Scale marks drawn beside a fader.
pub const MARKS: [f64; 10] = [
    12.0, 6.0, 0.0, -6.0, -12.0, -18.0, -24.0, -36.0, -48.0, -60.0,
];

/// Levels at or below this are silence (shown as -inf).
pub const SILENT_DB: f64 = -144.0;

pub fn db_to_pos(db: f64) -> f64 {
    if db.is_nan() || db <= SILENT_DB {
        return 0.0;
    }
    let (lo_db, lo_pos) = POINTS[0];
    if db <= lo_db {
        // -144..-60 dB shares the bottom sliver.
        return lo_pos * (db - SILENT_DB) / (lo_db - SILENT_DB);
    }
    for w in POINTS.windows(2) {
        let ((d1, p1), (d2, p2)) = (w[0], w[1]);
        if db <= d2 {
            return p1 + (db - d1) / (d2 - d1) * (p2 - p1);
        }
    }
    1.0
}

pub fn pos_to_db(pos: f64) -> f64 {
    let pos = if pos.is_nan() {
        0.0
    } else {
        pos.clamp(0.0, 1.0)
    };
    if pos <= 0.004 {
        return f64::NEG_INFINITY;
    }
    let (lo_db, lo_pos) = POINTS[0];
    if pos <= lo_pos {
        return SILENT_DB + pos / lo_pos * (lo_db - SILENT_DB);
    }
    for w in POINTS.windows(2) {
        let ((d1, p1), (d2, p2)) = (w[0], w[1]);
        if pos <= p2 {
            return d1 + (pos - p1) / (p2 - p1) * (d2 - d1);
        }
    }
    12.0
}

/// One decimal place, the way levels are shown and stored by the fader.
pub fn round_db(db: f64) -> f64 {
    if db.is_finite() {
        (db * 10.0).round() / 10.0
    } else {
        db
    }
}

/// "+3.5", "0.0", "-12.0", "-inf"
pub fn db_text(db: f64) -> String {
    if !db.is_finite() || db <= SILENT_DB {
        "-inf".into()
    } else if db > 0.0 {
        format!("+{db:.1}")
    } else {
        format!("{db:.1}")
    }
}

/// A value as a readout: few digits, its unit, kHz above 1000 Hz.
pub fn value_text(v: f64, unit: &str) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let (v, unit) = if unit == "Hz" && v.abs() >= 1000.0 {
        (v / 1000.0, "kHz")
    } else {
        (v, unit)
    };
    let digits = match v.abs() {
        a if a >= 100.0 => 0,
        a if a >= 10.0 => 1,
        _ => 2,
    };
    let num = format!("{v:.digits$}");
    if unit.is_empty() {
        num
    } else if unit.starts_with(':') {
        format!("{num}{unit}")
    } else {
        format!("{num} {unit}")
    }
}

/// Pan as written on strips: C, L30, R100.
pub fn pan_text(v: f64) -> String {
    let p = (v * 100.0).round() as i64;
    match p {
        0 => "C".into(),
        p if p < 0 => format!("L{}", -p),
        p => format!("R{p}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taper_round_trips_and_is_monotonic() {
        let mut last = -1.0;
        for i in 0..=1000 {
            let p = i as f64 / 1000.0;
            let db = pos_to_db(p);
            if p > 0.004 {
                assert!((db_to_pos(db) - p).abs() < 1e-9, "p {p} -> {db} dB");
            }
            let back = db_to_pos(db);
            assert!(back >= last, "monotonic at {p}");
            last = back;
        }
        assert_eq!(db_to_pos(0.0), 0.75);
        assert_eq!(db_to_pos(12.0), 1.0);
        assert_eq!(db_to_pos(99.0), 1.0);
        assert_eq!(db_to_pos(f64::NEG_INFINITY), 0.0);
        assert_eq!(db_to_pos(f64::NAN), 0.0);
        assert_eq!(pos_to_db(f64::NAN), f64::NEG_INFINITY);
        assert_eq!(db_text(-200.0), "-inf");
        assert_eq!(db_text(3.25), "+3.2");
    }
}
