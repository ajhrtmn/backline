//! Notes recorded while the song plays: what's played on the computer's
//! keys, the keys on screen or the pads between Record and Stop becomes one
//! clip on its track, where it was played.
//!
//! Only the rules: places are song samples, read off the playhead. Round a
//! cycle each time adds to what's there, as with a drum machine.

use crate::capture::Captured;
use bl_model::{TempoMap, MAX_TICK, TICKS_PER_QUARTER};

/// Most notes kept in one recording. Past it nothing more is taken.
pub const MOST_NOTES: usize = crate::capture::MAX_EVENTS;
/// A first note this much too early (seconds) was meant for the start.
const EARLY: f64 = 0.15;

/// A note as it was played: song samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    pub node: String,
    pub pitch: u8,
    pub velocity: u8,
    pub from: i64,
    /// `None` while it's held.
    pub to: Option<i64>,
}

/// One clip's worth: the track, where it starts, and its notes from there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub node: String,
    pub start: i64,
    pub notes: Vec<Captured>,
}

/// A recording of notes under way.
#[derive(Debug, Clone, Default)]
pub struct NoteTake {
    /// The stretch of the song that's recorded; the end is `i64::MAX` if open.
    window: (i64, i64),
    rate: f64,
    at: i64,
    onto: Vec<String>,
    notes: Vec<Played>,
}

impl NoteTake {
    /// Recording from `window.0` (a count-in is before it) to `window.1`,
    /// what's played on these tracks and no others.
    pub fn new(onto: Vec<String>, window: (i64, i64), rate: u32, at: i64) -> NoteTake {
        NoteTake {
            window: (window.0.max(0), window.1.max(window.0.max(0))),
            rate: f64::from(rate.max(1)),
            at,
            onto,
            notes: Vec::new(),
        }
    }

    /// The playhead is here now. Back round the cycle, held notes end where
    /// it turned.
    pub fn moved(&mut self, at: i64) {
        if at < self.at {
            self.let_go();
        }
        self.at = at;
    }

    fn let_go(&mut self) {
        let end = self.at;
        for n in self.notes.iter_mut().filter(|n| n.to.is_none()) {
            n.to = Some(end.max(n.from));
        }
    }

    /// A note goes down (or up, with velocity 0) here and now.
    pub fn note(&mut self, node: &str, pitch: u8, velocity: u8) {
        self.note_before(node, pitch, velocity, 0.0);
    }

    /// The same, so many seconds ago: a MIDI keyboard says when a key went
    /// down, and what the player hears is a little behind the playhead.
    pub fn note_before(&mut self, node: &str, pitch: u8, velocity: u8, ago: f64) {
        let ago = (ago.clamp(0.0, 1.0) * self.rate) as i64; // NaN is now
        let at = self.at.saturating_sub(ago);
        let held = |n: &&mut Played| n.to.is_none() && n.pitch == pitch && n.node == node;
        if let Some(n) = self.notes.iter_mut().rev().find(held) {
            n.to = Some(at.max(n.from));
        }
        let early = (EARLY * self.rate) as i64;
        let within = at >= self.window.0.saturating_sub(early) && at < self.window.1;
        let wanted = velocity > 0 && pitch <= 127 && self.onto.iter().any(|o| o == node);
        if !wanted || !within || self.notes.len() >= MOST_NOTES {
            return;
        }
        self.notes.push(Played {
            node: node.to_owned(),
            pitch,
            velocity: velocity.min(127),
            from: at.max(self.window.0),
            to: None,
        });
    }

    /// Everything played so far, for drawing it.
    pub fn notes(&self) -> &[Played] {
        &self.notes
    }

    /// The tracks it records.
    pub fn onto(&self) -> &[String] {
        &self.onto
    }

    /// Where it's recording from, and where the playhead is.
    pub fn span(&self) -> (i64, i64) {
        (self.window.0, self.at.min(self.window.1))
    }

    /// Stop: a clip for each track that was played, in the order they were
    /// first played.
    pub fn finish(mut self, map: &TempoMap) -> Vec<Written> {
        self.let_go();
        let mut out: Vec<Written> = Vec::new();
        for n in &self.notes {
            if !out.iter().any(|w| w.node == n.node) {
                let mine = self.notes.iter().filter(|x| x.node == n.node);
                let first = mine.map(|x| x.from).min().unwrap_or(self.window.0);
                out.push(Written {
                    node: n.node.clone(),
                    start: first.min(self.window.0),
                    notes: Vec::new(),
                });
            }
            let Some(w) = out.iter_mut().find(|w| w.node == n.node) else {
                continue;
            };
            let origin = map.quarter(w.start as f64);
            let tick = |s: i64| {
                ((map.quarter(s as f64) - origin) * TICKS_PER_QUARTER as f64).round() as i64
            };
            let start = tick(n.from).clamp(0, MAX_TICK - 1);
            let end = tick(n.to.unwrap_or(n.from).min(self.window.1));
            w.notes.push(Captured {
                pitch: n.pitch,
                start,
                length: (end - start).clamp(1, MAX_TICK - start),
                velocity: n.velocity.max(1),
            });
        }
        for w in &mut out {
            w.notes.sort_by_key(|n| (n.start, n.pitch));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const Q: i64 = TICKS_PER_QUARTER;

    /// 120 bpm: a beat is 24,000 samples.
    fn map() -> TempoMap {
        TempoMap::steady(120.0, Default::default(), 48_000)
    }

    fn both() -> Vec<String> {
        vec!["keys".into(), "bass".into()]
    }

    fn play(t: &mut NoteTake, all: &[(i64, u8, u8)]) {
        for &(at, pitch, velocity) in all {
            t.moved(at);
            t.note("keys", pitch, velocity);
        }
    }

    fn said(w: &Written) -> Vec<(u8, i64, i64)> {
        w.notes
            .iter()
            .map(|n| (n.pitch, n.start, n.length))
            .collect()
    }

    #[test]
    fn what_is_played_lands_where_it_was_played() {
        let mut t = NoteTake::new(both(), (96_000, i64::MAX), 48_000, 96_000);
        play(
            &mut t,
            &[(120_000, 60, 100), (144_000, 60, 0), (144_000, 64, 90)],
        );
        t.moved(192_000);
        let out = t.finish(&map());
        assert_eq!((out.len(), out[0].start), (1, 96_000));
        assert_eq!(
            said(&out[0]),
            [(60, Q, Q), (64, 2 * Q, 2 * Q)],
            "one still held ends at Stop"
        );
    }

    #[test]
    fn a_note_that_took_a_while_to_get_here_is_where_it_was_played() {
        let mut t = NoteTake::new(both(), (0, i64::MAX), 48_000, 0);
        t.moved(25_200);
        t.note_before("keys", 60, 100, 0.025);
        t.moved(48_480);
        t.note_before("keys", 60, 0, 0.01);
        for odd in [f64::NAN, f64::INFINITY, -1.0] {
            t.note_before("keys", 61, 100, odd);
        }
        let all = said(&t.finish(&map())[0]);
        assert!(all.contains(&(60, Q, Q)), "{all:?}");
    }

    #[test]
    fn a_first_note_a_hair_early_is_on_the_start_and_the_count_in_is_not_recorded() {
        let mut t = NoteTake::new(both(), (96_000, i64::MAX), 48_000, 0);
        play(
            &mut t,
            &[
                (24_000, 50, 100),
                (30_000, 50, 0),
                (94_000, 60, 100),
                (120_000, 60, 0),
            ],
        );
        let out = t.finish(&map());
        assert_eq!(said(&out[0]), [(60, 0, Q)]);
    }

    #[test]
    fn each_time_round_a_cycle_adds_and_a_held_note_ends_where_it_turned() {
        let mut t = NoteTake::new(both(), (0, i64::MAX), 48_000, 0);
        play(&mut t, &[(0, 36, 100), (12_000, 36, 0), (72_000, 38, 100)]);
        t.moved(96_000);
        t.moved(200); // round again, still holding it
        play(
            &mut t,
            &[(24_000, 42, 80), (48_000, 38, 0), (48_000, 42, 0)],
        );
        let out = t.finish(&map());
        assert_eq!(said(&out[0]), [(36, 0, Q / 2), (42, Q, Q), (38, 3 * Q, Q)]);
    }

    #[test]
    fn a_punch_range_keeps_what_starts_in_it() {
        let mut t = NoteTake::new(both(), (48_000, 96_000), 48_000, 0);
        play(
            &mut t,
            &[
                (72_000, 60, 100),
                (120_000, 60, 0),
                (120_000, 62, 100),
                (130_000, 62, 0),
            ],
        );
        assert_eq!(said(&t.finish(&map())[0]), [(60, Q, Q)]);
    }

    #[test]
    fn two_tracks_played_are_two_clips_and_nothing_played_is_none() {
        let mut t = NoteTake::new(both(), (0, i64::MAX), 48_000, 0);
        t.note("bass", 40, 100);
        t.note("keys", 60, 100);
        t.note("not armed", 60, 100);
        t.moved(24_000);
        let nodes: Vec<_> = t.finish(&map()).into_iter().map(|w| w.node).collect();
        assert_eq!(nodes, ["bass", "keys"]);
        assert!(NoteTake::new(Vec::new(), (0, 0), 0, 0)
            .finish(&map())
            .is_empty());
    }

    proptest! {
        /// Whatever is played, wherever the playhead goes: every note fits a clip.
        #[test]
        fn any_playing_fits(
            window in (any::<i64>(), any::<i64>()),
            all in prop::collection::vec((-100_000i64..(1i64 << 40), 0u8..=255, 0u8..=255), 0..200),
        ) {
            let mut t = NoteTake::new(both(), window, 48_000, 0);
            play(&mut t, &all);
            prop_assert!(t.notes().len() <= MOST_NOTES);
            for w in t.finish(&map()) {
                prop_assert!(w.start >= 0 && !w.notes.is_empty());
                for n in w.notes {
                    prop_assert!(n.start >= 0 && n.length >= 1 && n.start + n.length <= MAX_TICK);
                    prop_assert!(n.pitch <= 127 && (1..=127).contains(&n.velocity));
                }
            }
        }
    }
}
