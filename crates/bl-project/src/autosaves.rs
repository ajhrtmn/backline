//! Which autosaves are kept, and whether one that was written is there.
//!
//! The last few are minutes apart; further back one an hour is kept, and then
//! one a day. It's no more files than when all twenty were of the last forty
//! minutes, and a mistake found the next morning can still be undone.

use std::collections::HashSet;
use std::io::{self, Read};
use std::path::Path;

/// The newest ones, whatever their age.
pub const LAST: usize = 10;
/// Hours, and then days, that keep their first one.
pub const HOURS: usize = 5;
pub const DAYS: usize = 5;
/// The most a song has.
pub const MOST: usize = LAST + HOURS + DAYS;

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;

/// Which of these to keep, by when each was written (oldest first). The first
/// of an hour stays its first, so nothing kept today is dropped tomorrow for
/// another of the same hour.
pub fn kept(times: &[i64]) -> Vec<bool> {
    let mut keep = vec![false; times.len()];
    let last = times.len().saturating_sub(LAST);
    keep[last..].fill(true);
    for (span, most) in [(HOUR_MS, HOURS), (DAY_MS, DAYS)] {
        let mut seen = HashSet::new();
        let firsts: Vec<usize> = (0..times.len())
            .filter(|&i| seen.insert(times[i].div_euclid(span)))
            .collect();
        for &i in firsts.iter().rev().filter(|&&i| i < last).take(most) {
            keep[i] = true;
        }
    }
    keep
}

/// When an autosave was written, from its name.
pub fn written_ms(file: &Path) -> Option<i64> {
    let stem = file.file_stem()?.to_str()?;
    stem.strip_prefix("song-")?.parse().ok()
}

/// Whether a file holds just these bytes, read a little at a time.
pub fn holds(file: &Path, bytes: &[u8]) -> io::Result<bool> {
    let mut f = std::fs::File::open(file)?;
    if f.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut some = [0u8; 1 << 14];
    let mut left = bytes;
    loop {
        let n = f.read(&mut some)?;
        if n == 0 {
            return Ok(left.is_empty());
        }
        match left.split_at_checked(n) {
            Some((here, rest)) if here == &some[..n] => left = rest,
            _ => return Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// What's left after writing one at each of these times, tidying each time.
    fn left_after(times: impl IntoIterator<Item = i64>) -> Vec<i64> {
        let mut all = Vec::new();
        for t in times {
            all.push(t);
            let keep = kept(&all);
            let mut k = keep.iter();
            all.retain(|_| *k.next().unwrap());
        }
        all
    }

    #[test]
    fn a_weeks_work_leaves_minutes_hours_and_days() {
        const MIN: i64 = 60_000;
        // Eight hours a day for a week, one every two minutes.
        let day = |d: i64| (0..240).map(move |i| d * DAY_MS + 9 * HOUR_MS + i * 2 * MIN);
        let left = left_after((0..7).flat_map(day));
        let now = *left.last().unwrap();
        assert!(left.len() <= MOST);
        let within = |a: i64| left.iter().filter(|&&t| now - t <= a).count();
        assert!(within(20 * MIN) >= 10);
        assert!(within(5 * HOUR_MS) >= 13);
        assert!(now - left[0] >= 4 * DAY_MS, "{left:?}");
    }

    proptest! {
        #[test]
        fn the_newest_always_stay_and_there_are_never_too_many(
            steps in prop::collection::vec(1i64..30 * HOUR_MS, 0..300),
        ) {
            let mut at = 0;
            let times: Vec<i64> = steps.iter().map(|s| { at += s; at }).collect();
            let left = left_after(times.iter().copied());
            prop_assert!(left.len() <= MOST);
            let newest = &times[times.len().saturating_sub(LAST)..];
            prop_assert!(left.ends_with(newest));
        }
    }
}
