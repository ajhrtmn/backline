//! The grid: bars and note divisions from the song's tempo and meter.

use bl_model::Meter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Division {
    Bar,
    Half,
    #[default]
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    EighthTriplet,
    SixteenthTriplet,
}

impl Division {
    pub const ALL: [Division; 8] = [
        Division::Bar,
        Division::Half,
        Division::Quarter,
        Division::Eighth,
        Division::Sixteenth,
        Division::ThirtySecond,
        Division::EighthTriplet,
        Division::SixteenthTriplet,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Division::Bar => "bar",
            Division::Half => "1/2",
            Division::Quarter => "1/4",
            Division::Eighth => "1/8",
            Division::Sixteenth => "1/16",
            Division::ThirtySecond => "1/32",
            Division::EighthTriplet => "1/8t",
            Division::SixteenthTriplet => "1/16t",
        }
    }

    pub fn parse(s: &str) -> Option<Division> {
        let s = s.trim().to_ascii_lowercase();
        Division::ALL
            .into_iter()
            .find(|d| d.as_str() == s)
            .or(match s.as_str() {
                "bars" | "1" => Some(Division::Bar),
                "beat" | "quarter" => Some(Division::Quarter),
                _ => None,
            })
    }

    /// Length in quarter notes (bars use the meter).
    fn quarters(self, meter: Meter) -> f64 {
        match self {
            Division::Bar => meter.beats as f64 * 4.0 / meter.unit.max(1) as f64,
            Division::Half => 2.0,
            Division::Quarter => 1.0,
            Division::Eighth => 0.5,
            Division::Sixteenth => 0.25,
            Division::ThirtySecond => 0.125,
            Division::EighthTriplet => 1.0 / 3.0,
            Division::SixteenthTriplet => 1.0 / 6.0,
        }
    }

    /// One step finer (for zooming in), or itself at the finest.
    pub fn finer(self) -> Division {
        match self {
            Division::Bar => Division::Half,
            Division::Half => Division::Quarter,
            Division::Quarter => Division::Eighth,
            Division::Eighth => Division::Sixteenth,
            Division::EighthTriplet => Division::SixteenthTriplet,
            Division::Sixteenth | Division::ThirtySecond => Division::ThirtySecond,
            Division::SixteenthTriplet => Division::SixteenthTriplet,
        }
    }

    pub fn coarser(self) -> Division {
        match self {
            Division::ThirtySecond => Division::Sixteenth,
            Division::Sixteenth => Division::Eighth,
            Division::Eighth => Division::Quarter,
            Division::SixteenthTriplet => Division::EighthTriplet,
            Division::EighthTriplet => Division::Quarter,
            Division::Quarter => Division::Half,
            Division::Half | Division::Bar => Division::Bar,
        }
    }
}

/// The grid for a song: tempo (quarter notes per minute), meter and rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub division: Division,
    pub bpm: f64,
    pub meter: Meter,
    pub rate: u32,
}

impl Grid {
    pub fn new(division: Division, bpm: f64, meter: Meter, rate: u32) -> Self {
        let bpm = if bpm.is_finite() {
            bpm.clamp(5.0, 999.0)
        } else {
            120.0
        };
        Grid {
            division,
            bpm,
            meter,
            rate: rate.clamp(8_000, 384_000),
        }
    }

    /// Samples per quarter note.
    pub fn quarter(&self) -> f64 {
        self.rate as f64 * 60.0 / self.bpm
    }

    /// Samples per grid step.
    pub fn step(&self) -> f64 {
        self.quarter() * self.division.quarters(self.meter)
    }

    /// Samples per bar.
    pub fn bar(&self) -> f64 {
        self.quarter() * Division::Bar.quarters(self.meter)
    }

    /// The nearest grid line to `pos` (never before 0).
    pub fn snap(&self, pos: i64) -> i64 {
        let step = self.step();
        ((pos.max(0) as f64 / step).round() * step).round() as i64
    }

    /// The grid line `n` steps from `pos`'s nearest line.
    pub fn nudge(&self, pos: i64, steps: i64) -> i64 {
        let step = self.step();
        let line = (pos.max(0) as f64 / step).round();
        ((line + steps as f64) * step).round().max(0.0) as i64
    }

    /// Grid lines between `start` and `end` (samples), each with whether it
    /// starts a bar, at most `max` of them (coarser lines are dropped first by
    /// the caller choosing a coarser division).
    pub fn lines(&self, start: f64, end: f64, max: usize) -> Vec<(f64, bool)> {
        let step = self.step();
        let bar = self.bar();
        if !(start.is_finite() && end.is_finite()) || end <= start {
            return Vec::new();
        }
        let first = (start.max(0.0) / step).ceil() as i64;
        let mut out = Vec::new();
        let mut i = first;
        while out.len() < max {
            let at = i as f64 * step;
            if at > end {
                break;
            }
            let is_bar = ((at / bar) - (at / bar).round()).abs() < 1e-6;
            out.push((at, is_bar));
            i += 1;
        }
        out
    }

    /// "bar.beat" for a position, counting from 1 (the readout above the grid).
    pub fn bar_beat(&self, pos: i64) -> String {
        let beat_len = self.quarter() * 4.0 / self.meter.unit.max(1) as f64;
        let beats = (pos.max(0) as f64 / beat_len).floor() as i64;
        let per_bar = self.meter.beats.max(1) as i64;
        format!("{}.{}", beats / per_bar + 1, beats % per_bar + 1)
    }

    /// Where a "bar.beat" starts, counting from 1: `bar_beat` backwards.
    /// `None` if it isn't one, the meter has no such beat, or it's past
    /// what a song can hold.
    pub fn at_bar_beat(&self, text: &str) -> Option<i64> {
        let (bar, beat) = text.trim().split_once('.')?;
        let (bar, beat): (i64, i64) = (bar.parse().ok()?, beat.parse().ok()?);
        let per_bar = self.meter.beats.max(1) as i64;
        if !(1..=10_000_000).contains(&bar) || !(1..=per_bar).contains(&beat) {
            return None;
        }
        let beats = (bar - 1) * per_bar + beat - 1;
        let beat_len = self.quarter() * 4.0 / self.meter.unit.max(1) as f64;
        // The first whole sample that counts as this beat.
        let at = (beats as f64 * beat_len).round() as i64;
        Some(if (at as f64 / beat_len).floor() < beats as f64 {
            at + 1
        } else {
            at
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(d: Division) -> Grid {
        Grid::new(d, 120.0, Meter { beats: 4, unit: 4 }, 48_000)
    }

    #[test]
    fn steps_follow_tempo_and_meter() {
        assert_eq!(g(Division::Quarter).step(), 24_000.0);
        assert_eq!(g(Division::Bar).step(), 96_000.0);
        assert_eq!(g(Division::Sixteenth).step(), 6_000.0);
        assert_eq!(g(Division::EighthTriplet).step(), 8_000.0);
        let six_eight = Grid::new(Division::Bar, 120.0, Meter { beats: 6, unit: 8 }, 48_000);
        assert_eq!(six_eight.step(), 72_000.0);
        assert_eq!(six_eight.bar_beat(72_000), "2.1");
        assert_eq!(six_eight.bar_beat(84_000), "2.2");
    }

    #[test]
    fn snapping_and_nudging() {
        let q = g(Division::Quarter);
        assert_eq!(q.snap(11_999), 0);
        assert_eq!(q.snap(12_000), 24_000);
        assert_eq!(q.snap(-500), 0);
        assert_eq!(q.nudge(25_000, 1), 48_000);
        assert_eq!(q.nudge(25_000, -5), 0, "never before the start");
        let lines = g(Division::Quarter).lines(0.0, 96_000.0, 100);
        assert_eq!(lines.len(), 5);
        assert!(lines[0].1 && !lines[1].1 && lines[4].1);
        assert!(
            g(Division::Quarter).lines(0.0, 1e12, 50).len() == 50,
            "capped"
        );
    }

    #[test]
    fn divisions_round_trip_and_step() {
        for d in Division::ALL {
            assert_eq!(Division::parse(d.as_str()), Some(d));
            assert!(g(d.finer()).step() <= g(d).step());
            assert!(g(d.coarser()).step() >= g(d).step());
        }
        let hostile = Grid::new(Division::Bar, f64::NAN, Meter { beats: 0, unit: 0 }, 0);
        assert!(hostile.step().is_finite() && hostile.step() >= 0.0);
    }

    #[test]
    fn a_bar_and_beat_reads_back_as_the_same_place() {
        let g = Grid::new(Division::Quarter, 97.3, Meter { beats: 7, unit: 8 }, 44_100);
        for bar in [1i64, 2, 9, 1000] {
            for beat in 1..=7 {
                let at = g.at_bar_beat(&format!("{bar}.{beat}")).unwrap();
                assert_eq!(g.bar_beat(at), format!("{bar}.{beat}"));
            }
        }
        assert_eq!(g.at_bar_beat("1.1"), Some(0));
        for bad in [
            "",
            "5",
            ".",
            "0.1",
            "1.0",
            "1.8",
            "-1.1",
            "1.-1",
            "1.1.1",
            "x.1",
            "nan.1",
            "99999999999999999999.1",
            "9223372036854775807.1",
            " 1 . 1",
        ] {
            assert_eq!(g.at_bar_beat(bad), None, "{bad}");
        }
    }
}
