//! Quantize, swing and humanize for notes (M4): plain rules and a seeded
//! hash, so the same notes, settings and seed always give the same result
//! (no randomness from the system, nothing learned).

use crate::grid::Division;
use bl_model::{Note, MAX_TICK, TICKS_PER_QUARTER};

/// Grid size in ticks (bars count as 4/4 here: notes don't know the meter).
pub fn grid_ticks(d: Division) -> i64 {
    let q = TICKS_PER_QUARTER as f64;
    let t = match d {
        Division::Bar => 4.0 * q,
        Division::Half => 2.0 * q,
        Division::Quarter => q,
        Division::Eighth => q / 2.0,
        Division::Sixteenth => q / 4.0,
        Division::ThirtySecond => q / 8.0,
        Division::EighthTriplet => q / 3.0,
        Division::SixteenthTriplet => q / 6.0,
    };
    t.round() as i64
}

/// How to quantize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantize {
    /// Grid in ticks (at least 1).
    pub grid: i64,
    /// How far toward the grid, 0 to 1.
    pub strength: f64,
    /// Swing, 50 (straight) to 75 percent: every second grid line moves late.
    pub swing: f64,
    /// Also snap note ends (a note too short to reach the next line keeps
    /// its length).
    pub ends: bool,
}

impl Quantize {
    fn line(&self, k: i64) -> i64 {
        let swing = (self.swing.clamp(50.0, 75.0) - 50.0) / 50.0; // 0..0.5
        let late = if k.rem_euclid(2) == 1 {
            (swing * self.grid as f64).round() as i64
        } else {
            0
        };
        k * self.grid + late
    }

    /// The (swung) grid line nearest `t`.
    fn nearest(&self, t: i64) -> i64 {
        let k = t.div_euclid(self.grid);
        [k - 1, k, k + 1]
            .into_iter()
            .map(|k| self.line(k))
            .min_by_key(|l| ((l - t).abs(), *l))
            .unwrap_or(t)
    }

    fn pull(&self, t: i64, to: i64) -> i64 {
        t + ((to - t) as f64 * self.strength.clamp(0.0, 1.0)).round() as i64
    }
}

/// Quantize notes; ids, pitches and velocities stay. Results stay in range.
pub fn quantize(notes: &[Note], q: &Quantize) -> Vec<Note> {
    let q = Quantize {
        grid: q.grid.clamp(1, 16 * TICKS_PER_QUARTER),
        ..*q
    };
    notes
        .iter()
        .map(|n| {
            let mut m = n.clone();
            let start = q.pull(n.start, q.nearest(n.start)).clamp(0, MAX_TICK - 1);
            let end = if q.ends {
                let e = q.pull(n.end(), q.nearest(n.end()));
                if e <= start {
                    start + n.length.min(q.grid)
                } else {
                    e
                }
            } else {
                start + n.length
            };
            m.start = start;
            m.length = (end - start).clamp(1, MAX_TICK - start);
            m
        })
        .collect()
}

/// How to humanize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Humanize {
    /// Most a start moves either way, in ticks.
    pub time: i64,
    /// Most a velocity moves either way.
    pub velocity: u8,
    pub seed: u64,
}

/// Nudge starts and velocities by seeded amounts. Each note's nudge
/// depends only on the seed and its id, so it doesn't change when other
/// notes are added or removed.
pub fn humanize(notes: &[Note], h: &Humanize) -> Vec<Note> {
    let time = h.time.clamp(0, TICKS_PER_QUARTER);
    notes
        .iter()
        .map(|n| {
            let mut m = n.clone();
            let r = mix(h.seed ^ hash(n.id.0.as_bytes()));
            let dt = spread(r, time);
            let dv = spread(r >> 32, i64::from(h.velocity));
            m.start = (n.start + dt).clamp(0, MAX_TICK - n.length);
            m.velocity = (i64::from(n.velocity) + dv).clamp(1, 127) as u8;
            m
        })
        .collect()
}

/// A value in -max..=max from 32 random bits.
fn spread(bits: u64, max: i64) -> i64 {
    if max <= 0 {
        return 0;
    }
    let span = (2 * max + 1) as u64;
    ((bits & 0xffff_ffff) % span) as i64 - max
}

fn hash(b: &[u8]) -> u64 {
    // FNV-1a: stable across platforms and versions.
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, x| {
        (h ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3)
    })
}

fn mix(mut z: u64) -> u64 {
    // splitmix64's finalizer.
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::NoteId;
    use proptest::prelude::*;

    fn note(id: &str, start: i64, length: i64) -> Note {
        Note {
            id: NoteId(id.into()),
            pitch: 60,
            start,
            length,
            velocity: 100,
        }
    }

    fn q(grid: i64) -> Quantize {
        Quantize {
            grid,
            strength: 1.0,
            swing: 50.0,
            ends: false,
        }
    }

    #[test]
    fn notes_land_on_the_nearest_line_and_keep_their_length() {
        let out = quantize(&[note("a", 250, 100), note("b", 110, 30)], &q(240));
        assert_eq!((out[0].start, out[0].length), (240, 100));
        assert_eq!((out[1].start, out[1].length), (0, 30));
        assert_eq!(out[0].id.0, "a");
    }

    #[test]
    fn half_strength_moves_half_way() {
        let out = quantize(
            &[note("a", 300, 100)],
            &Quantize {
                strength: 0.5,
                ..q(240)
            },
        );
        assert_eq!(out[0].start, 270);
    }

    #[test]
    fn swing_moves_every_second_line_late() {
        let sw = Quantize {
            swing: 66.0,
            ..q(240)
        };
        let out = quantize(&[note("a", 230, 10), note("b", 490, 10)], &sw);
        // 16% of a 240-tick step late on the off-beat: 240 + 77.
        assert_eq!(out[0].start, 240 + 77);
        assert_eq!(out[1].start, 480);
    }

    #[test]
    fn ends_snap_too_without_vanishing() {
        let e = Quantize {
            ends: true,
            ..q(240)
        };
        let out = quantize(&[note("a", 10, 200), note("b", 250, 20)], &e);
        assert_eq!((out[0].start, out[0].length), (0, 240));
        assert_eq!(
            (out[1].start, out[1].length),
            (240, 20),
            "too short to snap: kept"
        );
    }

    #[test]
    fn humanize_is_seeded_and_per_note() {
        let notes = [note("a", 960, 100), note("b", 1920, 100)];
        let h = Humanize {
            time: 20,
            velocity: 10,
            seed: 7,
        };
        let once = humanize(&notes, &h);
        assert_eq!(once, humanize(&notes, &h), "same seed, same result");
        assert_eq!(
            humanize(&notes[1..], &h)[0],
            once[1],
            "other notes don't matter"
        );
        assert_ne!(humanize(&notes, &Humanize { seed: 8, ..h }), once);
        for n in &once {
            assert!((n.start - 960).abs() <= 20 || (n.start - 1920).abs() <= 20);
            assert!((90..=110).contains(&n.velocity));
        }
        assert_eq!(
            humanize(
                &notes,
                &Humanize {
                    time: 0,
                    velocity: 0,
                    seed: 1
                }
            ),
            notes
        );
    }

    #[test]
    fn grid_ticks_match_the_divisions() {
        assert_eq!(grid_ticks(Division::Sixteenth), 240);
        assert_eq!(grid_ticks(Division::EighthTriplet), 320);
        assert_eq!(grid_ticks(Division::Bar), 3840);
    }

    proptest! {
        #[test]
        fn results_are_always_valid_notes(
            raw in prop::collection::vec((0i64..MAX_TICK, 1i64..100_000, 1u8..=127), 0..40),
            grid in -10i64..10_000, strength in -1.0f64..2.0, swing in 0.0f64..100.0,
            ends: bool, time in -100i64..5000, vel: u8, seed: u64,
        ) {
            let notes: Vec<Note> = raw.iter().enumerate().map(|(i, (s, l, v))| Note {
                id: NoteId(format!("n{i}")), pitch: 60,
                start: (*s).min(MAX_TICK - 1),
                length: (*l).min(MAX_TICK - (*s).min(MAX_TICK - 1)).max(1),
                velocity: *v,
            }).collect();
            let a = quantize(&notes, &Quantize { grid, strength, swing, ends });
            let b = humanize(&a, &Humanize { time, velocity: vel, seed });
            for n in a.iter().chain(&b) {
                prop_assert!(n.start >= 0 && n.length >= 1 && n.end() <= MAX_TICK, "{n:?}");
                prop_assert!((1..=127).contains(&n.velocity));
            }
            prop_assert_eq!(b.len(), notes.len());
        }
    }
}
