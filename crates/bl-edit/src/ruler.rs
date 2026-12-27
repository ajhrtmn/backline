//! What the ruler says: the bars, their beats once there's room, and the time
//! once even a beat is wider than half the window. However close or far you
//! look, something on it says where you are.

use crate::grid::{Division, Grid};
use bl_model::TempoMap;
use std::sync::Arc;

/// Points between two labels: at least this much for a number, for a beat
/// ("112.4") and for a time ("12:03.0125").
const BAR: f64 = 60.0;
const BEAT: f64 = 70.0;
const TIME: f64 = 100.0;
/// No window has room for more.
const MOST: usize = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// In samples and parts of one.
    pub at: f64,
    pub says: String,
    /// A bar starts here.
    pub bar: bool,
}

/// The labels from one sample to another, in order, in a window that shows
/// `per_point` samples a point.
pub fn labels(map: &Arc<TempoMap>, from: f64, to: f64, per_point: f64) -> Vec<Label> {
    let good = [from, to, per_point].iter().all(|v| v.is_finite());
    let from = from.max(0.0);
    if !good || to <= from || per_point <= 0.0 {
        return Vec::new();
    }
    let bar = Grid::new(Division::Bar, map.clone()).tightest(from, to);
    let every = (BAR * per_point / bar).ceil().max(1.0) as i64;
    let first = map.bar_beat(map.quarter(from)).bar;
    // From the last one before the window, whose words may reach into it.
    let mut n = first - (first - 1).rem_euclid(every);
    let mut out = Vec::new();
    let mut widest: f64 = 0.0;
    while out.len() < MOST {
        let start = map.bar_quarter(n);
        let at = map.frame(start);
        if at > to {
            break;
        }
        out.push(Label {
            at,
            says: n.to_string(),
            bar: true,
        });
        if every == 1 {
            let meter = map.meter_of_bar(n);
            let step = 4.0 / f64::from(meter.unit.max(1));
            let wide = |k: f64| map.frame(start + k * step);
            let beat = (wide(1.0) - at) / per_point;
            widest = widest.max(beat);
            // Even where the tempo rises within the bar.
            let last = wide(f64::from(meter.beats)) - wide(f64::from(meter.beats) - 1.0);
            if beat.min(last / per_point) >= BEAT {
                out.extend((1..meter.beats).map(|k| Label {
                    at: wide(f64::from(k)),
                    says: format!("{n}.{}", k + 1),
                    bar: false,
                }));
            }
        }
        n += every;
    }
    let seen = |l: &Label| l.at >= from && l.at <= to;
    // Few bars get a number where a fast stretch sets how many there's room
    // for: a slow one beside it may have none.
    if widest * 2.0 > (to - from) / per_point || !out.iter().any(seen) {
        times(&mut out, map.rate(), from, to, per_point);
    }
    out.retain(seen);
    out
}

/// The time, at round places between the labels that are there already.
fn times(out: &mut Vec<Label>, rate: u32, from: f64, to: f64, per_point: f64) {
    let second = f64::from(rate.max(1));
    let nanos = |samples: f64| samples / second * 1e9;
    // 1, 2, 5, 10, 20… of a hundred-thousandth of a second.
    let need = nanos(TIME * per_point);
    let mut step: i64 = 10_000;
    for grow in [2.0, 2.5, 2.0].into_iter().cycle().take(40) {
        if step as f64 >= need {
            break;
        }
        step = (step as f64 * grow) as i64;
    }
    let taken: Vec<f64> = out.iter().map(|l| l.at).filter(|a| *a <= to).collect();
    let first = (nanos(from) / step as f64).ceil() as i64;
    // Past 292 years there's no such number of nanoseconds, so no time either.
    let places = (0..MOST as i64).map_while(|k| first.checked_add(k)?.checked_mul(step));
    for time in places {
        let at = time as f64 / 1e9 * second;
        if at > to {
            break;
        }
        let free = |t: &f64| at - t >= BAR * per_point || t - at >= TIME * per_point;
        if taken.iter().all(free) {
            out.push(Label {
                at,
                says: clock(time, step),
                bar: false,
            });
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
}

/// "1:02.0125", with as many places as steps of this size need.
fn clock(nanos: i64, step: i64) -> String {
    let (seconds, rest) = (nanos / 1_000_000_000, nanos % 1_000_000_000);
    let mut places = 9;
    let mut left = step % 1_000_000_000;
    while places > 0 && left % 10 == 0 {
        left /= 10;
        places -= 1;
    }
    let mut says = format!("{}:{:02}", seconds / 60, seconds % 60);
    if places > 0 {
        says.push('.');
        says.push_str(&format!("{rest:09}")[..places]);
    }
    says
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{Meter, MeterChange, TempoChange};
    use proptest::prelude::*;

    const RATE: u32 = 48_000;

    fn steady(bpm: f64, beats: u8, unit: u8) -> Arc<TempoMap> {
        Arc::new(TempoMap::steady(bpm, Meter { beats, unit }, RATE))
    }

    fn says(map: &Arc<TempoMap>, from: f64, width: f64, per_point: f64) -> Vec<String> {
        let all = labels(map, from, from + width * per_point, per_point);
        all.into_iter().map(|l| l.says).collect()
    }

    #[test]
    fn far_out_its_every_few_bars() {
        // Two seconds a bar, 24 points wide: every third.
        let got = says(&steady(120.0, 4, 4), 0.0, 240.0, 4_000.0);
        assert_eq!(got, ["1", "4", "7", "10"]);
    }

    #[test]
    fn with_room_the_beats_have_numbers_too() {
        let got = says(&steady(120.0, 4, 4), 0.0, 480.0, 300.0);
        assert_eq!(got, ["1", "1.2", "1.3", "1.4", "2", "2.2", "2.3"]);
        // Eighths are the beats of 6/8.
        let got = says(&steady(120.0, 6, 8), 0.0, 560.0, 150.0);
        assert_eq!(got, ["1", "1.2", "1.3", "1.4", "1.5", "1.6", "2", "2.2"]);
        // And without it they don't.
        let got = says(&steady(120.0, 4, 4), 0.0, 480.0, 400.0);
        assert_eq!(got, ["1", "2", "3"]);
    }

    #[test]
    fn close_up_it_says_the_time() {
        let map = steady(120.0, 4, 4);
        // Ten milliseconds in view, nowhere near a beat.
        let got = says(&map, 62.0 * 48_000.0 + 240.0, 480.0, 1.0);
        assert_eq!(got, ["1:02.005", "1:02.010", "1:02.015"]);
        // Every sample four points wide.
        let got = says(&map, 0.0, 400.0, 0.25);
        assert_eq!(got, ["1", "0:00.001", "0:00.002"]);
    }

    #[test]
    fn further_than_time_can_be_counted_there_is_no_time_and_no_harm() {
        let map = steady(120.0, 4, 4);
        for from in [4e14, 5e14, 1e17, 1e30, -1e17, -1e30] {
            for per_point in [0.01, 1.0, 1e6, 1e12] {
                let mut out = Vec::new();
                times(
                    &mut out,
                    map.rate(),
                    from,
                    from + 900.0 * per_point,
                    per_point,
                );
                assert!(out.len() <= MOST, "{from} {per_point}");
            }
        }
    }

    #[test]
    fn nonsense_has_no_labels() {
        let map = steady(120.0, 4, 4);
        for (a, b, c) in [
            (0.0, 0.0, 1.0),
            (9.0, 3.0, 1.0),
            (0.0, 9.0, 0.0),
            (0.0, 9.0, -1.0),
            (f64::NAN, 9.0, 1.0),
            (0.0, f64::INFINITY, 1.0),
            (0.0, 9.0, f64::NAN),
        ] {
            assert!(labels(&map, a, b, c).is_empty(), "{a} {b} {c}");
        }
        assert!(labels(&map, 1e14, 1e15, 1e9).len() <= MOST);
        labels(&map, 0.0, 1e15, 1e-3);
    }

    proptest! {
        /// Anywhere in any song, at any zoom, a window says where it is, and
        /// no two labels are on top of each other.
        #[test]
        fn wherever_you_look_the_ruler_says_where_you_are(
            tempos in prop::collection::vec((0i64..400_000, 20.0f64..400.0), 1..5),
            meters in prop::collection::vec((1i64..60, 1u8..=16, 0u32..5), 1..4),
            from in 0.0f64..5e7,
            zoom in -6.0f64..22.0,
            width in 400.0f64..3_000.0,
        ) {
            let t = tempos.iter().enumerate().map(|(i, (at, bpm))| TempoChange {
                id: bl_model::TempoId(format!("t{i}")),
                at: if i == 0 { 0 } else { *at * bl_model::TICKS_PER_QUARTER / 1_000 },
                bpm: *bpm,
                ramp: i % 2 == 1,
            }).collect();
            let m = meters.iter().enumerate().map(|(i, (bar, beats, unit))| MeterChange {
                bar: if i == 0 { 1 } else { *bar },
                meter: Meter { beats: *beats, unit: 1 << unit },
            }).collect();
            let map = Arc::new(TempoMap::new(RATE, t, m));
            let per_point = zoom.exp2();
            let all = labels(&map, from, from + width * per_point, per_point);
            prop_assert!(!all.is_empty());
            prop_assert!(all.len() as f64 <= width / 20.0 + 2.0, "{} labels", all.len());
            for w in all.windows(2) {
                let apart = (w[1].at - w[0].at) / per_point;
                prop_assert!(apart >= 20.0, "{:?} and {:?}: {apart}", w[0], w[1]);
            }
        }
    }
}
