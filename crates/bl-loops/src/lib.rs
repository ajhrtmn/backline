//! Loops: what one is (tempo, key, beats, one-shot or not) and how it fits
//! a song (plan §2g, ADR-0009). The musical rules only; finding, reading and
//! playing files is done elsewhere.
//!
//! Facts come from three places, best first, and each says which:
//! [`chunks`] (what the maker wrote in the file), [`names`] (the file name)
//! and [`analyse`] (listening). [`Facts::or`] puts them together, and
//! [`fit`] decides how far a loop moves to follow the song.

pub mod analyse;
pub mod chunks;
mod fit;
pub mod names;

pub use bl_model::{Key, Stretch};
pub use fit::{fit, fits_well, Follow, Song};

/// Loop tempos outside this are taken for damage, not music.
pub const TEMPO_MIN: f64 = 20.0;
pub const TEMPO_MAX: f64 = 400.0;
/// Most beats a loop may claim.
pub const MAX_BEATS: u32 = 4096;
/// Most tags kept for one file, and the longest one.
pub const MAX_TAGS: usize = 16;
pub const MAX_TAG_CHARS: usize = 48;

/// Where a fact came from, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Written in the file by its maker.
    File,
    /// Read from the file's name.
    Name,
    /// Worked out by listening.
    Analysis,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::File => "file",
            Source::Name => "name",
            Source::Analysis => "analysis",
        }
    }
    pub fn parse(s: &str) -> Option<Source> {
        [Source::File, Source::Name, Source::Analysis]
            .into_iter()
            .find(|x| x.as_str() == s)
    }
}

/// A loop's key. Many loops name only a root note: those have no mode and
/// go with either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopKey {
    /// 0 = C … 11 = B.
    pub tonic: u8,
    pub minor: Option<bool>,
}

impl LoopKey {
    pub fn new(tonic: u8, minor: Option<bool>) -> LoopKey {
        LoopKey {
            tonic: tonic % 12,
            minor,
        }
    }
}

impl From<Key> for LoopKey {
    fn from(k: Key) -> Self {
        LoopKey::new(k.tonic, Some(k.minor))
    }
}

impl std::fmt::Display for LoopKey {
    /// "A minor", or just "A" when the mode isn't known.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let k = Key {
            tonic: self.tonic,
            minor: self.minor == Some(true),
        };
        match self.minor {
            Some(_) => write!(f, "{k}"),
            None => f.write_str(k.tonic_name()),
        }
    }
}

/// What is known about a sound file as a loop.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub tempo: Option<f64>,
    pub tempo_from: Option<Source>,
    /// Length in beats (quarter notes).
    pub beats: Option<u32>,
    pub meter: Option<(u8, u8)>,
    pub key: Option<LoopKey>,
    pub key_from: Option<Source>,
    /// A single hit rather than a loop, when known.
    pub one_shot: Option<bool>,
    /// Drums and percussion: never transposed.
    pub drums: bool,
    pub tags: Vec<String>,
}

impl Facts {
    /// These facts, with gaps filled from `other` (a less certain source).
    pub fn or(mut self, other: Facts) -> Facts {
        // A maker's tempo says it's a loop, even one that is a single long note.
        if self.one_shot.is_none() {
            let timed = self.tempo.is_some() || self.beats.is_some();
            self.one_shot = if timed { Some(false) } else { other.one_shot };
        }
        if self.tempo.is_none() && self.one_shot != Some(true) {
            self.tempo = other.tempo;
            self.tempo_from = other.tempo_from;
        }
        self.beats = self.beats.or(other.beats);
        self.meter = self.meter.or(other.meter);
        if self.key.is_none() {
            self.key = other.key;
            self.key_from = other.key_from;
        }
        self.drums |= other.drums;
        for t in other.tags {
            self.tag(&t);
        }
        self
    }

    /// Add a tag, cleaned, unless it's there already or there are too many.
    pub fn tag(&mut self, t: &str) {
        let t: String = t
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_TAG_CHARS)
            .collect();
        let t = t.trim();
        if !t.is_empty()
            && self.tags.len() < MAX_TAGS
            && !self.tags.iter().any(|x| x.eq_ignore_ascii_case(t))
        {
            self.tags.push(t.to_owned());
        }
    }

    /// Settle the facts for a file `seconds` long: tempo and beats give each
    /// other, nonsense is dropped, and drums and one-shots lose what can't
    /// be used (a key, a tempo).
    pub fn settled(mut self, seconds: f64) -> Facts {
        let seconds = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        self.beats = self.beats.filter(|b| (1..=MAX_BEATS).contains(b));
        self.tempo = self.tempo.filter(|t| sane_tempo(*t));
        if self.tempo.is_none() && self.one_shot != Some(true) && seconds > 0.0 {
            if let Some(b) = self.beats {
                let t = f64::from(b) * 60.0 / seconds;
                if sane_tempo(t) {
                    self.tempo = Some(t);
                    self.tempo_from = Some(Source::File);
                }
            }
        }
        if let (None, Some(t)) = (self.beats, self.tempo) {
            // Only a whole number of beats makes it a loop of that length.
            let b = seconds * t / 60.0;
            let whole = b.round();
            if whole >= 1.0 && (b - whole).abs() < 0.06 && whole <= f64::from(MAX_BEATS) {
                self.beats = Some(whole as u32);
            }
        }
        if self.one_shot == Some(true) {
            self.tempo = None;
            self.beats = None;
        }
        if self.drums {
            self.key = None;
        }
        if self.tempo.is_none() {
            self.tempo_from = None;
        }
        if self.key.is_none() {
            self.key_from = None;
        }
        self
    }

    /// Does it repeat in time with a song?
    pub fn is_loop(&self) -> bool {
        self.tempo.is_some() && self.one_shot != Some(true)
    }
}

pub(crate) fn sane_tempo(t: f64) -> bool {
    t.is_finite() && (TEMPO_MIN..=TEMPO_MAX).contains(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pad_with_one_onset_keeps_the_tempo_in_its_name() {
        let heard = Facts {
            one_shot: Some(true),
            ..Facts::default()
        };
        let f = names::facts("Pad_120_Am").or(heard).settled(4.0);
        assert_eq!((f.tempo, f.beats), (Some(120.0), Some(8)));
        assert!(f.is_loop());
    }

    #[test]
    fn the_file_wins_over_the_name_and_the_name_over_listening() {
        let file = Facts {
            tempo: Some(100.0),
            tempo_from: Some(Source::File),
            ..Facts::default()
        };
        let name = Facts {
            tempo: Some(120.0),
            tempo_from: Some(Source::Name),
            key: Some(LoopKey::new(9, Some(true))),
            key_from: Some(Source::Name),
            ..Facts::default()
        };
        let heard = Facts {
            key: Some(LoopKey::new(0, Some(false))),
            key_from: Some(Source::Analysis),
            ..Facts::default()
        };
        let f = file.or(name).or(heard);
        assert_eq!((f.tempo, f.tempo_from), (Some(100.0), Some(Source::File)));
        assert_eq!(f.key.unwrap().to_string(), "A minor");
        assert_eq!(f.key_from, Some(Source::Name));
    }

    #[test]
    fn beats_and_length_give_the_tempo_and_the_other_way_round() {
        let f = Facts {
            beats: Some(16),
            ..Facts::default()
        }
        .settled(8.0);
        assert_eq!(f.tempo, Some(120.0));
        let f = Facts {
            tempo: Some(90.0),
            ..Facts::default()
        }
        .settled(16.0 * 60.0 / 90.0);
        assert_eq!(f.beats, Some(16));
        // A tail means it isn't a whole number of beats: no claim.
        let f = Facts {
            tempo: Some(120.0),
            ..Facts::default()
        }
        .settled(8.2);
        assert_eq!(f.beats, None);
        assert!(f.is_loop());
    }

    #[test]
    fn drums_have_no_key_and_one_shots_no_tempo() {
        let f = Facts {
            tempo: Some(120.0),
            key: Some(LoopKey::new(0, None)),
            one_shot: Some(true),
            drums: true,
            ..Facts::default()
        }
        .settled(0.4);
        assert_eq!((f.tempo, f.key, f.is_loop()), (None, None, false));
    }

    #[test]
    fn nonsense_is_dropped() {
        for t in [f64::NAN, f64::INFINITY, 0.0, -5.0, 1e9] {
            let f = Facts {
                tempo: Some(t),
                beats: Some(u32::MAX),
                ..Facts::default()
            };
            assert_eq!(f.clone().settled(f64::NAN).tempo, None);
            assert_eq!(f.settled(4.0).beats, None);
        }
    }

    #[test]
    fn tags_are_cleaned_and_capped() {
        let mut f = Facts::default();
        f.tag(" Bass\u{7} ");
        f.tag("bass");
        f.tag("");
        assert_eq!(f.tags, ["Bass"]);
        for i in 0..100 {
            f.tag(&format!("{i}{}", "x".repeat(200)));
        }
        assert_eq!(f.tags.len(), MAX_TAGS);
        assert!(f.tags.iter().all(|t| t.chars().count() <= MAX_TAG_CHARS));
    }
}
