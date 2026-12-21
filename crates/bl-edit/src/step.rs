//! Step input (M4): write notes one step at a time without playing in
//! time. A cursor sits in a MIDI clip; the keys held together make one
//! step (a chord), written when the last of them comes up, and the cursor
//! moves on by the step length. A rest moves on without writing; a tie
//! makes the notes that end at the cursor one step longer.
//!
//! This file is only the rules: what each key does to the cursor and what
//! to write. The window turns each [`Step`] into a `note.step` command, so
//! every written step is one undo step and logged like any other edit.

use bl_model::{MAX_TICK, TICKS_PER_QUARTER};

/// Most pitches one step (chord) may hold.
pub const MAX_CHORD: usize = 16;

/// Step lengths the number keys choose, 1 = whole note to 6 = 32nd.
pub const LENGTHS: [(&str, i64); 6] = [
    ("1", TICKS_PER_QUARTER * 4),
    ("2", TICKS_PER_QUARTER * 2),
    ("3", TICKS_PER_QUARTER),
    ("4", TICKS_PER_QUARTER / 2),
    ("5", TICKS_PER_QUARTER / 4),
    ("6", TICKS_PER_QUARTER / 8),
];

/// What a step writes. Times are ticks from the clip's content origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Notes at `at`, each `length` long.
    Notes {
        at: i64,
        length: i64,
        pitches: Vec<u8>,
        velocity: u8,
    },
    /// Make the notes ending at `at` longer by `length`.
    Tie { at: i64, length: i64 },
}

impl Step {
    /// The command that writes this step into `clip`.
    pub fn command(&self, clip: &str) -> String {
        match self {
            Step::Notes {
                at,
                length,
                pitches,
                velocity,
            } => {
                let p: Vec<String> = pitches.iter().map(u8::to_string).collect();
                format!(
                    "note.step {clip} {at}t {length}t {} --vel {velocity}",
                    p.join(",")
                )
            }
            Step::Tie { at, length } => format!("note.step {clip} {at}t {length}t tie"),
        }
    }
}

/// The step cursor and the chord being held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepInput {
    at: i64,
    length: i64,
    chord: Vec<u8>,
    velocity: u8,
}

impl StepInput {
    /// A cursor at `at` ticks, stepping by `length` ticks (both clamped).
    pub fn new(at: i64, length: i64) -> Self {
        let mut s = StepInput {
            at: 0,
            length: TICKS_PER_QUARTER,
            chord: Vec::new(),
            velocity: 100,
        };
        s.set_length(length);
        s.at = at.clamp(0, s.last_start());
        s
    }

    pub fn at(&self) -> i64 {
        self.at
    }

    pub fn length(&self) -> i64 {
        self.length
    }

    /// Pitches held for the step being written.
    pub fn chord(&self) -> &[u8] {
        &self.chord
    }

    /// The step length, 1 tick to 4 bars.
    pub fn set_length(&mut self, length: i64) {
        self.length = length.clamp(1, TICKS_PER_QUARTER * 16);
        self.at = self.at.min(self.last_start());
    }

    /// The length a number key (1–6) chooses, if it's one of them.
    pub fn length_for(key: &str) -> Option<i64> {
        LENGTHS.iter().find(|(k, _)| *k == key).map(|(_, t)| *t)
    }

    /// A key went down with this pitch (and the velocity it played at).
    pub fn press(&mut self, pitch: u8, velocity: u8) {
        if pitch > 127 || velocity == 0 {
            return;
        }
        if !self.chord.contains(&pitch) && self.chord.len() < MAX_CHORD {
            self.chord.push(pitch);
        }
        self.velocity = velocity.min(127);
    }

    /// Every key is up: write the chord held, if any, and move on.
    pub fn all_up(&mut self) -> Option<Step> {
        if self.chord.is_empty() {
            return None;
        }
        let mut pitches = std::mem::take(&mut self.chord);
        pitches.sort_unstable();
        let step = Step::Notes {
            at: self.at,
            length: self.length,
            pitches,
            velocity: self.velocity,
        };
        self.advance();
        Some(step)
    }

    /// A rest: move on, writing nothing.
    pub fn rest(&mut self) {
        self.chord.clear();
        self.advance();
    }

    /// A tie: the notes ending here sound one step longer; move on.
    pub fn tie(&mut self) -> Step {
        self.chord.clear();
        let step = Step::Tie {
            at: self.at,
            length: self.length,
        };
        self.advance();
        step
    }

    /// Forget the chord being held without writing it (a release may have
    /// been missed: focus lost, typing off).
    pub fn cancel(&mut self) {
        self.chord.clear();
    }

    /// Back one step (writes nothing, removes nothing).
    pub fn back(&mut self) {
        self.chord.clear();
        self.at = (self.at - self.length).max(0);
    }

    fn last_start(&self) -> i64 {
        MAX_TICK - self.length
    }

    fn advance(&mut self) {
        self.at = (self.at + self.length).min(self.last_start());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const Q: i64 = TICKS_PER_QUARTER;

    #[test]
    fn a_chord_is_written_when_the_last_key_comes_up() {
        let mut s = StepInput::new(0, Q / 2);
        s.press(64, 90);
        s.press(60, 90);
        s.press(64, 90);
        assert_eq!(
            s.all_up(),
            Some(Step::Notes {
                at: 0,
                length: Q / 2,
                pitches: vec![60, 64],
                velocity: 90
            })
        );
        assert_eq!(s.at(), Q / 2);
        assert_eq!(s.all_up(), None, "nothing held, nothing written");
    }

    #[test]
    fn rests_ties_and_back_move_the_cursor() {
        let mut s = StepInput::new(Q, Q);
        s.rest();
        assert_eq!(s.at(), 2 * Q);
        assert_eq!(
            s.tie(),
            Step::Tie {
                at: 2 * Q,
                length: Q
            }
        );
        s.back();
        s.back();
        s.back();
        s.back();
        assert_eq!(s.at(), 0, "never before the clip's origin");
    }

    #[test]
    fn number_keys_choose_lengths() {
        assert_eq!(StepInput::length_for("1"), Some(4 * Q));
        assert_eq!(StepInput::length_for("6"), Some(Q / 8));
        assert_eq!(StepInput::length_for("7"), None);
    }

    #[test]
    fn commands_read_back() {
        let n = Step::Notes {
            at: 480,
            length: 240,
            pitches: vec![60, 67],
            velocity: 100,
        };
        assert_eq!(
            n.command("Keys#1"),
            "note.step Keys#1 480t 240t 60,67 --vel 100"
        );
        let t = Step::Tie { at: 0, length: 960 };
        assert_eq!(t.command("c1"), "note.step c1 0t 960t tie");
    }

    #[test]
    fn hostile_values_are_clamped() {
        let s = StepInput::new(i64::MAX, i64::MAX);
        assert_eq!(s.length(), 16 * Q);
        assert!(s.at() + s.length() <= MAX_TICK);
        let s = StepInput::new(-5, -5);
        assert_eq!((s.at(), s.length()), (0, 1));
        let mut s = StepInput::new(0, Q);
        for p in 0..=255u8 {
            s.press(p, 100);
        }
        assert_eq!(s.chord().len(), MAX_CHORD);
        s.press(1, 0);
        assert!(!s.chord().contains(&1) || s.chord().len() == MAX_CHORD);
    }

    proptest! {
        /// Any keys in any order: the cursor stays inside the clip's tick
        /// range, every chord is short enough, and every step fits.
        #[test]
        fn the_cursor_never_leaves_the_clip(
            start in any::<i64>(),
            ops in prop::collection::vec((0u8..6, any::<u8>(), any::<i64>()), 0..400)
        ) {
            let mut s = StepInput::new(start, Q);
            for (op, p, n) in ops {
                let step = match op {
                    0 => { s.press(p, 100); None }
                    1 => s.all_up(),
                    2 => { s.rest(); None }
                    3 => Some(s.tie()),
                    4 => { s.back(); None }
                    _ => { s.set_length(n); None }
                };
                prop_assert!(s.at() >= 0 && s.at() + s.length() <= MAX_TICK);
                prop_assert!(s.chord().len() <= MAX_CHORD);
                if let Some(Step::Notes { at, length, pitches, .. }) = step {
                    prop_assert!(at >= 0 && at + length <= MAX_TICK);
                    prop_assert!(!pitches.is_empty() && pitches.iter().all(|p| *p <= 127));
                }
            }
        }
    }
}
