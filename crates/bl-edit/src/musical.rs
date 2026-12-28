//! Musical typing (M4): the computer keyboard as a small piano. The home
//! row is the white keys from C, the row above the black keys; Z and X
//! move an octave down and up, C and V lower and raise the velocity.
//! While it's on, these keys play notes and the edit keys pause (plan
//! M4-ux, decision 5).
//!
//! What matters most is that nothing sticks: a key's release always
//! releases the pitch that key started, even if the octave changed in
//! between; a held key's auto-repeat plays nothing; and turning musical
//! typing off, or the window losing focus, releases every held note.

/// White keys from C, then black keys, as (key, semitones above C).
const KEYS: [(&str, i16); 17] = [
    ("A", 0),
    ("W", 1),
    ("S", 2),
    ("E", 3),
    ("D", 4),
    ("F", 5),
    ("T", 6),
    ("G", 7),
    ("Y", 8),
    ("H", 9),
    ("U", 10),
    ("J", 11),
    ("K", 12),
    ("O", 13),
    ("L", 14),
    ("P", 15),
    (";", 16),
];

/// Lowest and highest octave (C of octave 4 is middle C, 60).
pub const OCTAVE_MIN: i8 = -1;
pub const OCTAVE_MAX: i8 = 8;
const VELOCITY_STEP: u8 = 20;

/// A note to play or release. Velocity 0 releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Played {
    pub pitch: u8,
    pub velocity: u8,
}

/// Musical typing's state: the octave, the velocity and what's held.
#[derive(Debug, Clone)]
pub struct MusicalTyping {
    octave: i8,
    velocity: u8,
    /// Which pitch each held key started (`None` when up).
    held: [Option<u8>; KEYS.len()],
}

impl Default for MusicalTyping {
    fn default() -> Self {
        MusicalTyping {
            octave: 4,
            velocity: 100,
            held: [None; KEYS.len()],
        }
    }
}

fn slot(key: &str) -> Option<usize> {
    KEYS.iter().position(|(k, _)| k.eq_ignore_ascii_case(key))
}

impl MusicalTyping {
    pub fn octave(&self) -> i8 {
        self.octave
    }

    pub fn velocity(&self) -> u8 {
        self.velocity
    }

    /// The key that plays `pitch` at the current octave, for drawing key caps.
    pub fn key_for(&self, pitch: u8) -> Option<&'static str> {
        let base = (i16::from(self.octave) + 1) * 12;
        KEYS.iter()
            .find(|(_, s)| base + s == i16::from(pitch))
            .map(|(k, _)| *k)
    }

    /// Each key and the pitch it plays at the current octave, lowest first;
    /// not those above what MIDI has.
    pub fn keys(&self) -> impl Iterator<Item = (&'static str, u8)> + '_ {
        let base = (i16::from(self.octave) + 1) * 12;
        KEYS.iter().filter_map(move |(k, s)| {
            Some((*k, u8::try_from(base + s).ok().filter(|p| *p <= 127)?))
        })
    }

    /// Whether musical typing uses `key` (so the edit keys don't see it).
    pub fn uses(key: &str) -> bool {
        slot(key).is_some()
            || ["Z", "X", "C", "V"]
                .iter()
                .any(|k| k.eq_ignore_ascii_case(key))
    }

    /// A key went down. Returns the note to play, if any. Repeats of a
    /// held key play nothing.
    pub fn press(&mut self, key: &str) -> Option<Played> {
        match key.to_ascii_uppercase().as_str() {
            "Z" => self.octave = (self.octave - 1).max(OCTAVE_MIN),
            "X" => self.octave = (self.octave + 1).min(OCTAVE_MAX),
            "C" => self.velocity = self.velocity.saturating_sub(VELOCITY_STEP).max(1),
            "V" => self.velocity = self.velocity.saturating_add(VELOCITY_STEP).min(127),
            _ => {
                let i = slot(key)?;
                if self.held[i].is_some() {
                    return None;
                }
                let pitch = (i16::from(self.octave) + 1) * 12 + KEYS[i].1;
                let pitch = u8::try_from(pitch).ok().filter(|p| *p <= 127)?;
                self.held[i] = Some(pitch);
                return Some(Played {
                    pitch,
                    velocity: self.velocity,
                });
            }
        }
        None
    }

    /// A key came up. Returns the release of the pitch it started.
    pub fn release(&mut self, key: &str) -> Option<Played> {
        let i = slot(key)?;
        self.held[i]
            .take()
            .map(|pitch| Played { pitch, velocity: 0 })
    }

    /// Release everything held (typing turned off, focus lost).
    pub fn release_all(&mut self) -> Vec<Played> {
        self.held
            .iter_mut()
            .filter_map(|h| h.take())
            .map(|pitch| Played { pitch, velocity: 0 })
            .collect()
    }

    /// Pitches held now.
    pub fn held(&self) -> impl Iterator<Item = u8> + '_ {
        self.held.iter().flatten().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_home_row_plays_c_major_from_middle_c() {
        let mut m = MusicalTyping::default();
        let pitches: Vec<u8> = ["A", "S", "D", "F", "G", "H", "J", "K"]
            .iter()
            .map(|k| m.press(k).unwrap().pitch)
            .collect();
        assert_eq!(pitches, [60, 62, 64, 65, 67, 69, 71, 72]);
        assert_eq!(
            m.press("w"),
            Some(Played {
                pitch: 61,
                velocity: 100
            }),
            "lower case too"
        );
        assert_eq!(m.key_for(61), Some("W"));
    }

    #[test]
    fn a_release_after_an_octave_change_releases_the_pitch_it_started() {
        let mut m = MusicalTyping::default();
        assert_eq!(m.press("A").unwrap().pitch, 60);
        m.press("X");
        assert_eq!(
            m.release("A"),
            Some(Played {
                pitch: 60,
                velocity: 0
            })
        );
        assert_eq!(m.press("A").unwrap().pitch, 72);
    }

    #[test]
    fn repeats_play_nothing_and_releases_come_once() {
        let mut m = MusicalTyping::default();
        assert!(m.press("A").is_some());
        assert!(m.press("A").is_none(), "auto-repeat");
        assert!(m.release("A").is_some());
        assert!(m.release("A").is_none());
        assert!(m.release("Q").is_none() && m.press("Q").is_none());
    }

    #[test]
    fn octave_and_velocity_stay_in_range() {
        let mut m = MusicalTyping::default();
        for _ in 0..20 {
            m.press("Z");
            m.press("C");
        }
        assert_eq!((m.octave(), m.velocity()), (OCTAVE_MIN, 1));
        assert_eq!(m.press("A").unwrap().pitch, 0);
        m.release("A");
        for _ in 0..20 {
            m.press("X");
            m.press("V");
        }
        assert_eq!((m.octave(), m.velocity()), (OCTAVE_MAX, 127));
        // The top octave still fits under G9 (127).
        assert_eq!(m.press("A").unwrap().pitch, 108);
        assert_eq!(m.press(";").unwrap().pitch, 124);
    }

    #[test]
    fn release_all_lets_go_of_everything() {
        let mut m = MusicalTyping::default();
        m.press("A");
        m.press("D");
        let mut out: Vec<u8> = m.release_all().iter().map(|p| p.pitch).collect();
        out.sort();
        assert_eq!(out, [60, 64]);
        assert_eq!(m.held().count(), 0);
        assert!(m.release("A").is_none());
    }

    proptest! {
        /// Any sequence of presses and releases, then letting go of every
        /// key: every note that started has been released exactly once.
        #[test]
        fn no_key_sequence_leaves_a_note_on(
            steps in prop::collection::vec((prop::sample::select(vec![
                "A", "W", "S", "E", "D", "F", "T", "G", "Y", "H", "U", "J", "K", "O", "L", "P", ";",
                "Z", "X", "C", "V", "Q", "",
            ]), any::<bool>()), 0..300)
        ) {
            let mut m = MusicalTyping::default();
            let mut on = [0i32; 128];
            let apply = |p: Played, on: &mut [i32; 128]| {
                on[usize::from(p.pitch)] += if p.velocity > 0 { 1 } else { -1 };
            };
            for (k, down) in steps {
                let p = if down { m.press(k) } else { m.release(k) };
                if let Some(p) = p {
                    apply(p, &mut on);
                }
                prop_assert!(on.iter().all(|n| *n >= 0), "released more than played");
            }
            for p in m.release_all() {
                apply(p, &mut on);
            }
            prop_assert!(on.iter().all(|n| *n == 0), "a note stuck: {:?}", on.iter().position(|n| *n != 0));
        }
    }
}
