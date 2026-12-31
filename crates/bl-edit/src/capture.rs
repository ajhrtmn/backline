//! Capture (M4): Backline keeps the last minute you played on an
//! instrument, even when nothing was recording, so a good idea isn't lost.
//! Taking it turns the notes into a MIDI clip's notes: starts and lengths
//! in ticks, from the first note's start, by the song's tempo from the
//! place in it where they're put, so they sound as they were played.
//!
//! This file is only the rules: a bounded window of note events, and
//! pairing each note-on with its note-off. Times are seconds on any clock
//! that only goes forward (the window's frame time).

use bl_model::{TempoMap, MAX_TICK, TICKS_PER_QUARTER};
use std::collections::VecDeque;

/// How much playing is kept, in seconds.
pub const KEEP_SECONDS: f64 = 60.0;
/// Most events kept (a flood of notes can't grow memory without bound).
pub const MAX_EVENTS: usize = 8192;

/// A captured note: pitch, start and length in ticks, velocity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Captured {
    pub pitch: u8,
    pub start: i64,
    pub length: i64,
    pub velocity: u8,
}

#[derive(Debug, Clone, Copy)]
struct Event {
    at: f64,
    pitch: u8,
    /// 0 releases.
    velocity: u8,
}

/// The last minute of playing.
#[derive(Debug, Default, Clone)]
pub struct Capture {
    events: VecDeque<Event>,
}

impl Capture {
    /// A note played (velocity > 0) or released (0) at `at` seconds.
    /// Times that go backwards or aren't numbers are ignored.
    pub fn note(&mut self, at: f64, pitch: u8, velocity: u8) {
        if !at.is_finite() || pitch > 127 {
            return;
        }
        if self.events.back().is_some_and(|e| at < e.at) {
            return;
        }
        if self.events.len() >= MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            at,
            pitch,
            velocity: velocity.min(127),
        });
        self.forget_before(at - KEEP_SECONDS);
    }

    /// When the last key went down or up.
    pub fn last(&self) -> f64 {
        self.events.back().map_or(f64::NEG_INFINITY, |e| e.at)
    }

    /// Whether anything was played in the last minute.
    pub fn is_empty(&self) -> bool {
        !self.events.iter().any(|e| e.velocity > 0)
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    fn forget_before(&mut self, t: f64) {
        while self.events.front().is_some_and(|e| e.at < t) {
            self.events.pop_front();
        }
    }

    /// The notes played in the last minute up to `now`, to be put at song
    /// sample `at`: a note
    /// still held ends at `now`; a release whose note-on was forgotten is
    /// skipped. Starts count from the first note's start. Sorted by start.
    pub fn notes(&self, now: f64, at: i64, map: &TempoMap) -> Vec<Captured> {
        let from = now - KEEP_SECONDS;
        let mut open: [Option<(f64, u8)>; 128] = [None; 128];
        let mut raw: Vec<(f64, f64, u8, u8)> = Vec::new();
        for e in self.events.iter().filter(|e| e.at >= from && e.at <= now) {
            let slot = &mut open[usize::from(e.pitch)];
            if e.velocity > 0 {
                // A second note-on without a release ends the first.
                if let Some((t, v)) = slot.take() {
                    raw.push((t, e.at, e.pitch, v));
                }
                *slot = Some((e.at, e.velocity));
            } else if let Some((t, v)) = slot.take() {
                raw.push((t, e.at, e.pitch, v));
            }
        }
        for (p, s) in open.iter().enumerate() {
            if let Some((t, v)) = s {
                raw.push((*t, now.max(*t), p as u8, *v));
            }
        }
        let Some(first) = raw.iter().map(|r| r.0).reduce(f64::min) else {
            return Vec::new();
        };
        let origin = map.quarter(at as f64);
        let tick = |t: f64| {
            let quarter = map.quarter(at as f64 + (t - first) * f64::from(map.rate()));
            ((quarter - origin) * TICKS_PER_QUARTER as f64).round() as i64
        };
        let mut out: Vec<Captured> = raw
            .into_iter()
            .map(|(on, off, pitch, velocity)| {
                let start = tick(on).clamp(0, MAX_TICK - 1);
                let length = (tick(off) - tick(on)).clamp(1, MAX_TICK - start);
                Captured {
                    pitch,
                    start,
                    length,
                    velocity,
                }
            })
            .collect();
        out.sort_by_key(|c| (c.start, c.pitch));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const Q: i64 = TICKS_PER_QUARTER;

    fn at(bpm: f64) -> TempoMap {
        TempoMap::steady(bpm, Default::default(), 48_000)
    }

    #[test]
    fn playing_put_across_a_tempo_change_sounds_as_it_was_played() {
        let mut p = bl_model::Project::new(Some(1)).unwrap();
        p.add_tempo(4 * Q, 60.0, false).unwrap();
        let mut c = Capture::default();
        for s in 0..4 {
            c.note(f64::from(s), 60, 100);
            c.note(f64::from(s) + 0.5, 60, 0);
        }
        // Put a second before the tempo halves (bar 2, at two seconds).
        let out = c.notes(10.0, 48_000, &p.tempo_map());
        let starts: Vec<i64> = out.iter().map(|n| n.start).collect();
        assert_eq!(starts, [0, 2 * Q, 3 * Q, 4 * Q]);
        assert_eq!((out[0].length, out[1].length), (Q, Q / 2));
    }

    #[test]
    fn playing_becomes_notes_from_the_first_start() {
        let mut c = Capture::default();
        c.note(10.0, 60, 100);
        c.note(10.5, 60, 0);
        c.note(10.5, 64, 80);
        c.note(11.5, 64, 0);
        // 120 bpm: half a second is a beat.
        assert_eq!(
            c.notes(12.0, 0, &at(120.0)),
            [
                Captured {
                    pitch: 60,
                    start: 0,
                    length: Q,
                    velocity: 100
                },
                Captured {
                    pitch: 64,
                    start: Q,
                    length: 2 * Q,
                    velocity: 80
                },
            ]
        );
    }

    #[test]
    fn a_held_note_ends_now_and_old_playing_is_forgotten() {
        let mut c = Capture::default();
        c.note(0.0, 50, 100);
        c.note(1.0, 50, 0);
        c.note(100.0, 62, 90);
        let n = c.notes(100.5, 0, &at(120.0));
        assert_eq!(n.len(), 1, "the minute-old note is gone: {n:?}");
        assert_eq!((n[0].pitch, n[0].start, n[0].length), (62, 0, Q));
        assert!(!c.is_empty());
        c.clear();
        assert!(c.is_empty() && c.notes(101.0, 0, &at(120.0)).is_empty());
    }

    #[test]
    fn hostile_input_is_ignored_or_bounded() {
        let mut c = Capture::default();
        c.note(f64::NAN, 60, 100);
        c.note(5.0, 200, 100);
        c.note(5.0, 60, 0); // a release with no note
        c.note(4.0, 61, 100); // time going backwards
        assert!(c.notes(6.0, 0, &at(120.0)).is_empty());
        for i in 0..(MAX_EVENTS * 2) {
            c.note(6.0 + i as f64 * 1e-6, (i % 128) as u8, 100);
        }
        assert!(c.events.len() <= MAX_EVENTS);
        for bpm in [f64::NAN, -1.0, 0.0, f64::INFINITY] {
            assert!(!c.notes(7.0, 0, &at(bpm)).is_empty());
        }
    }

    proptest! {
        /// Any events: every captured note fits a clip, and no more notes
        /// come out than went in.
        #[test]
        fn captured_notes_always_fit(
            ev in prop::collection::vec((0.0f64..200.0, 0u8..128, 0u8..128), 0..500),
            bpm in 1.0f64..999.0,
        ) {
            let mut ev = ev;
            ev.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut c = Capture::default();
            let ons = ev.iter().filter(|e| e.2 > 0).count();
            for (t, p, v) in &ev {
                c.note(*t, *p, *v);
            }
            let out = c.notes(201.0, 0, &at(bpm));
            prop_assert!(out.len() <= ons);
            for n in out {
                prop_assert!(n.start >= 0 && n.length >= 1 && n.start + n.length <= MAX_TICK);
                prop_assert!(n.pitch <= 127 && n.velocity >= 1);
            }
        }
    }
}
