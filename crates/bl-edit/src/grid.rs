//! The grid: bars and note divisions on the song's tempo map.

use bl_model::{Meter, TempoMap};
use std::sync::Arc;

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
            Division::Bar => meter.quarters(),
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

/// The grid for a song: a division of its bars, on its tempo map. Lines
/// start again at every bar, so a bar line is always a grid line whatever
/// the meter.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub division: Division,
    map: Arc<TempoMap>,
}

/// One line of the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// In samples and parts of one.
    pub at: f64,
    /// The bar that starts here (the first is 1), when one does.
    pub bar: Option<i64>,
}

/// Quarter notes closer than this are the same place: the last digits of
/// the arithmetic, far less than a sample.
const SAME: f64 = 1e-7;
/// Most grid steps one nudge goes.
const MAX_NUDGE: i64 = 100_000;

impl Grid {
    pub fn new(division: Division, map: Arc<TempoMap>) -> Self {
        Grid { division, map }
    }

    /// A grid for a song of one tempo and meter.
    pub fn steady(division: Division, bpm: f64, meter: Meter, rate: u32) -> Self {
        Grid::new(division, Arc::new(TempoMap::steady(bpm, meter, rate)))
    }

    pub fn map(&self) -> &Arc<TempoMap> {
        &self.map
    }

    pub fn rate(&self) -> u32 {
        self.map.rate()
    }

    /// The bar a place in quarter notes is in: where it starts, and how far
    /// apart its lines are, in quarter notes.
    fn bar_of(&self, quarter: f64) -> (i64, f64, f64) {
        let bar = self.map.bar_beat(quarter.max(0.0)).bar;
        let start = self.map.bar_quarter(bar);
        (
            bar,
            start,
            self.division.quarters(self.map.meter_of_bar(bar)),
        )
    }

    /// The grid line at or before a place, in quarter notes.
    fn line_before(&self, quarter: f64) -> f64 {
        let (_, start, step) = self.bar_of(quarter);
        start + ((quarter.max(0.0) - start + SAME) / step).floor().max(0.0) * step
    }

    /// The first grid line after a line, in quarter notes.
    fn line_after(&self, line: f64) -> f64 {
        let (bar, start, step) = self.bar_of(line + SAME);
        // Counted from the bar, so nothing adds up along the way.
        let k = ((line - start) / step).round() + 1.0;
        let next = self.map.bar_quarter(bar + 1);
        (start + k * step).min(next)
    }

    /// The nearest line to a sample, in quarter notes.
    fn nearest(&self, pos: i64) -> f64 {
        let pos = pos.max(0) as f64;
        let before = self.line_before(self.map.quarter(pos));
        let after = self.line_after(before);
        if pos - self.map.frame(before) < self.map.frame(after) - pos {
            before
        } else {
            after
        }
    }

    /// The nearest grid line to `pos` (never before 0).
    pub fn snap(&self, pos: i64) -> i64 {
        self.map.sample(self.nearest(pos))
    }

    /// The grid line `n` steps from `pos`'s nearest line.
    pub fn nudge(&self, pos: i64, steps: i64) -> i64 {
        let mut line = self.nearest(pos);
        for _ in 0..steps.unsigned_abs().min(MAX_NUDGE as u64) {
            if steps > 0 {
                line = self.line_after(line);
            } else if line <= SAME {
                return 0;
            } else {
                line = self.line_before(line - 3.0 * SAME);
            }
        }
        self.map.sample(line)
    }

    /// `pos` moved by `n` steps, as long as they are where it is, without
    /// going onto a line; and how far that is in quarter notes.
    pub fn slide(&self, pos: i64, steps: i64) -> (i64, f64) {
        let quarter = self.map.quarter(pos.max(0) as f64);
        let step = self.bar_of(quarter).2;
        let by = steps.clamp(-MAX_NUDGE, MAX_NUDGE) as f64 * step;
        let to = (quarter + by).max(0.0);
        (self.map.sample(to), to - quarter)
    }

    /// The closest two lines get between two places (samples), in samples.
    pub fn tightest(&self, start: f64, end: f64) -> f64 {
        let (a, b) = (self.map.quarter(start), self.map.quarter(end));
        let step = self.division.quarters(self.map.meter_at(a));
        let steps = self.map.meters().iter().zip(1..);
        // The shortest step of any meter seen, at the fastest tempo seen.
        let least = steps
            .filter(|(m, _)| (a..b).contains(&self.map.bar_quarter(m.bar)))
            .map(|(m, _)| self.division.quarters(m.meter))
            .fold(step, f64::min);
        least * self.map.fastest(a, b)
    }

    /// Grid lines between `start` and `end` (samples), at most `max` of
    /// them (the caller chooses a coarser division before it comes to that).
    pub fn lines(&self, start: f64, end: f64, max: usize) -> Vec<Line> {
        if !(start.is_finite() && end.is_finite()) || end <= start {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut line = self.line_before(self.map.quarter(start.max(0.0)));
        while out.len() < max {
            let at = self.map.frame(line);
            if at > end {
                break;
            }
            if at >= start {
                let (bar, from, _) = self.bar_of(line + SAME);
                let bar = ((line - from).abs() < 2.0 * SAME).then_some(bar);
                out.push(Line { at, bar });
            }
            line = self.line_after(line);
        }
        out
    }

    /// "bar.beat" for a position, counting from 1 (the readout above the
    /// grid). A beat starts on the sample its grid line is on.
    pub fn bar_beat(&self, pos: i64) -> String {
        // Half a sample on (short of the half that rounds up): a line's
        // sample may be just before the line itself.
        let b = self
            .map
            .bar_beat(self.map.quarter(pos.max(0) as f64 + 0.499_99));
        format!("{}.{}", b.bar, b.beat)
    }

    /// Where a "bar.beat" starts, counting from 1: `bar_beat` backwards.
    /// `None` if it isn't one, that bar has no such beat, or it's past
    /// what a song can hold.
    pub fn at_bar_beat(&self, text: &str) -> Option<i64> {
        self.bar_beat_quarter(text).map(|q| self.map.sample(q))
    }

    /// The same place in quarter notes.
    pub fn bar_beat_quarter(&self, text: &str) -> Option<f64> {
        let (bar, beat) = text.trim().split_once('.')?;
        let (bar, beat): (i64, i64) = (bar.parse().ok()?, beat.parse().ok()?);
        if !(1..=10_000_000).contains(&bar) {
            return None;
        }
        let meter = self.map.meter_of_bar(bar);
        (1..=i64::from(meter.beats))
            .contains(&beat)
            .then(|| self.map.bar_quarter(bar) + (beat - 1) as f64 * meter.beat_quarters())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{MeterChange, TempoChange, TempoId};

    fn g(d: Division) -> Grid {
        Grid::steady(d, 120.0, Meter { beats: 4, unit: 4 }, 48_000)
    }

    /// Samples between a grid's first two lines.
    fn step(g: &Grid) -> f64 {
        let l = g.lines(0.0, 1e7, 2);
        l[1].at - l[0].at
    }

    #[test]
    fn steps_follow_tempo_and_meter() {
        assert_eq!(step(&g(Division::Quarter)), 24_000.0);
        assert_eq!(step(&g(Division::Bar)), 96_000.0);
        assert_eq!(step(&g(Division::Sixteenth)), 6_000.0);
        assert_eq!(step(&g(Division::EighthTriplet)), 8_000.0);
        let six_eight = Grid::steady(Division::Bar, 120.0, Meter { beats: 6, unit: 8 }, 48_000);
        assert_eq!(step(&six_eight), 72_000.0);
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
        assert_eq!(q.slide(25_000, 1).0, 49_000);
        let lines = q.lines(0.0, 96_000.0, 100);
        let bars: Vec<Option<i64>> = lines.iter().map(|l| l.bar).collect();
        assert_eq!(bars, [Some(1), None, None, None, Some(2)]);
        assert_eq!(q.lines(0.0, 1e12, 50).len(), 50, "capped");
    }

    #[test]
    fn divisions_round_trip_and_step() {
        for d in Division::ALL {
            assert_eq!(Division::parse(d.as_str()), Some(d));
            assert!(step(&g(d.finer())) <= step(&g(d)));
            assert!(step(&g(d.coarser())) >= step(&g(d)));
        }
        let hostile = Grid::steady(Division::Bar, f64::NAN, Meter { beats: 0, unit: 0 }, 0);
        assert!(step(&hostile).is_finite() && step(&hostile) > 0.0);
    }

    /// The song in `tests/golden/reference_song.py`.
    fn reference(d: Division) -> Grid {
        let t = |id: &str, at: i64, bpm, ramp| TempoChange {
            id: TempoId(id.into()),
            at: at * 480,
            bpm,
            ramp,
        };
        let m = |bar, beats, unit| MeterChange {
            bar,
            meter: Meter { beats, unit },
        };
        let tempos = vec![
            t("start", 0, 120.0, false),
            t("a", 32, 90.0, false),
            t("b", 46, 140.0, true),
            t("c", 72, 72.5, false),
            t("d", 81, 200.0, false),
        ];
        let meters = vec![m(1, 4, 4), m(5, 7, 8), m(9, 3, 4)];
        Grid::new(d, Arc::new(TempoMap::new(48_000, tempos, meters)))
    }

    #[test]
    fn the_grid_of_the_reference_song_is_on_its_written_out_samples() {
        let text = include_str!("../../../tests/golden/reference_song.txt");
        let g = reference(Division::Eighth);
        let (mut beats, mut last) = (0, 0);
        for line in text.lines() {
            let Some(rest) = line.strip_prefix("beat ") else {
                continue;
            };
            let f: Vec<&str> = rest.split(" | ").collect();
            let at: i64 = f[2].parse().unwrap();
            assert_eq!(g.at_bar_beat(f[0]), Some(at), "{line}");
            assert_eq!(g.bar_beat(at), f[0], "{line}");
            assert_eq!(g.snap(at + 40), at, "{line}");
            assert_eq!(g.snap(at - 40), at.max(0), "{line}");
            if beats > 0 {
                assert_ne!(g.bar_beat(at - 1), f[0], "{line}");
            }
            (beats, last) = (beats + 1, at);
        }
        assert_eq!(beats, 4 * 4 + 4 * 7 + 12 * 3);
        // Walking there line by line, and back, lands on the same lines.
        let lines = g.lines(0.0, last as f64 + 1.0, 10_000);
        let there: Vec<i64> = (0..lines.len() as i64).map(|k| g.nudge(0, k)).collect();
        let back: Vec<i64> = (0..lines.len() as i64).map(|k| g.nudge(last, -k)).collect();
        assert_eq!(there, back.into_iter().rev().collect::<Vec<_>>());
        for (l, at) in lines.iter().zip(&there) {
            assert!((l.at - *at as f64).abs() <= 0.500_01);
        }
        let bars: Vec<i64> = lines.iter().filter_map(|l| l.bar).collect();
        assert_eq!(bars, (1..=20).collect::<Vec<_>>());
    }

    #[test]
    fn a_line_starts_every_bar_whatever_the_meter() {
        // Half notes in 7/8: from the bar on, and again at the next one.
        let g = Grid::steady(Division::Half, 120.0, Meter { beats: 7, unit: 8 }, 48_000);
        let at: Vec<f64> = g.lines(0.0, 170_000.0, 10).iter().map(|l| l.at).collect();
        assert_eq!(at, [0.0, 48_000.0, 84_000.0, 132_000.0, 168_000.0]);
        assert_eq!(g.snap(80_000), 84_000);
    }

    #[test]
    fn a_bar_and_beat_reads_back_as_the_same_place() {
        let g = Grid::steady(Division::Quarter, 97.3, Meter { beats: 7, unit: 8 }, 44_100);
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
