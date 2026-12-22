//! Song positions as people type them: "2.5s", "1:02.5" (minutes:seconds),
//! or a whole number of samples ("96000").

/// Furthest position accepted: 24 hours.
pub(crate) const MAX_SECONDS: f64 = 24.0 * 3600.0;

/// A position in samples at `rate`, or `None` if it isn't one.
pub(crate) fn parse_position(s: &str, rate: u32) -> Option<i64> {
    let s = s.trim();
    let seconds = if let Some(secs) = s.strip_suffix('s') {
        crate::args::parse_number(secs)?
    } else if let Some((m, rest)) = s.split_once(':') {
        let m: u32 = m.parse().ok()?;
        let sec = crate::args::parse_number(rest)?;
        if !(0.0..60.0).contains(&sec) {
            return None;
        }
        m as f64 * 60.0 + sec
    } else {
        let samples: i64 = s.parse().ok()?;
        if samples < 0 || samples as f64 > MAX_SECONDS * rate as f64 {
            return None;
        }
        return Some(samples);
    };
    if !(0.0..=MAX_SECONDS).contains(&seconds) {
        return None;
    }
    Some((seconds * rate as f64).round() as i64)
}

/// A place in the song: a position as above, or a bar and beat ("5.1").
pub fn song_place(s: &str, grid: &bl_edit::Grid) -> Option<i64> {
    parse_position(s, grid.rate()).or_else(|| {
        grid.at_bar_beat(s)
            .filter(|at| *at as f64 <= MAX_SECONDS * f64::from(grid.rate()))
    })
}

/// "m:ss.mmm" for messages.
pub fn format_position(samples: i64, rate: u32) -> String {
    let ms = (samples.max(0) as i128 * 1000 / rate.max(1) as i128) as i64;
    format!("{}:{:02}.{:03}", ms / 60_000, (ms / 1000) % 60, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions() {
        assert_eq!(parse_position("2.5s", 48_000), Some(120_000));
        assert_eq!(parse_position("1:02.5", 48_000), Some(3_000_000));
        assert_eq!(parse_position("96000", 48_000), Some(96_000));
        assert_eq!(parse_position("0", 48_000), Some(0));
        for bad in [
            "-1",
            "-2s",
            "1:75",
            "nan",
            "infs",
            "",
            "1e400s",
            "25:00:00",
            "999999999999999999999",
        ] {
            assert_eq!(parse_position(bad, 48_000), None, "{bad}");
        }
        assert_eq!(format_position(3_000_000, 48_000), "1:02.500");
    }
}
