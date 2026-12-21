//! Scale lock (M4): a tonic and a scale kept in the song, so every peer,
//! the commands, musical typing and the piano roll snap notes the same
//! way. Snapping goes to the nearest scale tone, down on a tie.

use crate::{song::Key, ModelError, Project, Result};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    Major,
    Minor,
    HarmonicMinor,
    MelodicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
}

impl Scale {
    pub const ALL: [Scale; 12] = [
        Scale::Major,
        Scale::Minor,
        Scale::HarmonicMinor,
        Scale::MelodicMinor,
        Scale::Dorian,
        Scale::Phrygian,
        Scale::Lydian,
        Scale::Mixolydian,
        Scale::Locrian,
        Scale::MajorPentatonic,
        Scale::MinorPentatonic,
        Scale::Blues,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Scale::Major => "major",
            Scale::Minor => "minor",
            Scale::HarmonicMinor => "harmonic-minor",
            Scale::MelodicMinor => "melodic-minor",
            Scale::Dorian => "dorian",
            Scale::Phrygian => "phrygian",
            Scale::Lydian => "lydian",
            Scale::Mixolydian => "mixolydian",
            Scale::Locrian => "locrian",
            Scale::MajorPentatonic => "major-pentatonic",
            Scale::MinorPentatonic => "minor-pentatonic",
            Scale::Blues => "blues",
        }
    }

    pub fn parse(s: &str) -> Option<Scale> {
        let s = s.trim().to_ascii_lowercase().replace([' ', '_'], "-");
        Scale::ALL
            .into_iter()
            .find(|x| x.as_str() == s)
            .or(match s.as_str() {
                "ionian" | "maj" => Some(Scale::Major),
                "aeolian" | "natural-minor" | "min" | "m" => Some(Scale::Minor),
                _ => None,
            })
    }

    /// Semitones above the tonic.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Scale::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Scale::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Scale::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Scale::MajorPentatonic => &[0, 2, 4, 7, 9],
            Scale::MinorPentatonic => &[0, 3, 5, 7, 10],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }
}

/// A tonic (0 = C … 11 = B) and a scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaleLock {
    pub tonic: u8,
    pub scale: Scale,
}

impl ScaleLock {
    /// The song key's own scale (major, or natural minor).
    pub fn of_key(k: Key) -> ScaleLock {
        ScaleLock {
            tonic: k.tonic % 12,
            scale: if k.minor { Scale::Minor } else { Scale::Major },
        }
    }

    pub fn contains(&self, pitch: u8) -> bool {
        let d = (i16::from(pitch) - i16::from(self.tonic)).rem_euclid(12) as u8;
        self.scale.steps().contains(&d)
    }

    /// The nearest scale tone (down on a tie), kept within 0–127.
    pub fn snap(&self, pitch: u8) -> u8 {
        let p = pitch.min(127);
        (0..=6u8)
            .flat_map(|d| [p.checked_sub(d), p.checked_add(d).filter(|x| *x <= 127)])
            .flatten()
            .find(|x| self.contains(*x))
            .unwrap_or(p)
    }
}

impl fmt::Display for ScaleLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let k = Key {
            tonic: self.tonic,
            minor: !matches!(
                self.scale,
                Scale::Major | Scale::Lydian | Scale::Mixolydian | Scale::MajorPentatonic
            ),
        };
        write!(f, "{} {}", k.tonic_name(), self.scale.as_str())
    }
}

impl FromStr for ScaleLock {
    type Err = ModelError;
    /// "D dorian", "F# minor-pentatonic", "Bb", "a minor".
    fn from_str(s: &str) -> Result<Self> {
        let bad = || {
            ModelError::Invalid(format!(
                "\"{s}\" isn't a scale like \"D dorian\" or \"A minor\""
            ))
        };
        let t = s.trim();
        let (root, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let key: Key = root.parse().map_err(|_| bad())?;
        let scale = if rest.trim().is_empty() {
            if key.minor {
                Scale::Minor
            } else {
                Scale::Major
            }
        } else {
            Scale::parse(rest).ok_or_else(bad)?
        };
        Ok(ScaleLock {
            tonic: key.tonic % 12,
            scale,
        })
    }
}

pub(crate) fn read(song: &loro::LoroMap) -> Option<ScaleLock> {
    let tonic = crate::get_f64(song, "scale_tonic").filter(|t| (0.0..12.0).contains(t))?;
    let scale = crate::get_str(song, "scale_name").and_then(|s| Scale::parse(&s))?;
    Some(ScaleLock {
        tonic: tonic as u8,
        scale,
    })
}

impl Project {
    /// The song's scale lock, if it's on.
    pub fn scale_lock(&self) -> Option<ScaleLock> {
        read(&self.doc().get_map("song"))
    }

    /// Turn scale lock on with this scale, or off.
    pub fn set_scale_lock(&mut self, lock: Option<ScaleLock>) -> Result<()> {
        let song = self.doc().get_map("song");
        match lock {
            Some(l) if l.tonic < 12 => {
                song.insert("scale_tonic", i64::from(l.tonic))?;
                song.insert("scale_name", l.scale.as_str())?;
            }
            Some(l) => {
                return Err(ModelError::Invalid(format!(
                    "no scale with tonic {}",
                    l.tonic
                )))
            }
            None => {
                song.delete("scale_tonic")?;
                song.delete("scale_name")?;
            }
        }
        self.doc().commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_goes_to_the_nearest_tone_and_down_on_a_tie() {
        let c = ScaleLock {
            tonic: 0,
            scale: Scale::Major,
        };
        assert_eq!(c.snap(61), 60, "C# → C (tie: down)");
        assert_eq!(c.snap(64), 64);
        assert_eq!(c.snap(66), 65, "F# → F");
        let blues: ScaleLock = "A blues".parse().unwrap();
        assert!(blues.contains(63), "the blue note");
        assert_eq!(blues.snap(62), 62);
        assert_eq!(blues.snap(65), 64);
    }

    #[test]
    fn edges_stay_in_range() {
        for s in Scale::ALL {
            for t in 0..12 {
                let l = ScaleLock { tonic: t, scale: s };
                for p in 0..=255u8 {
                    let x = l.snap(p);
                    assert!(x <= 127 && l.contains(x), "{l} {p} → {x}");
                }
            }
        }
    }

    #[test]
    fn scales_read_and_write_as_text() {
        for s in Scale::ALL {
            let l = ScaleLock { tonic: 3, scale: s };
            assert_eq!(l.to_string().parse::<ScaleLock>().unwrap(), l, "{l}");
        }
        assert_eq!("Bbm".parse::<ScaleLock>().unwrap().scale, Scale::Minor);
        assert_eq!(
            "D dorian".parse::<ScaleLock>().unwrap(),
            ScaleLock {
                tonic: 2,
                scale: Scale::Dorian
            }
        );
        for bad in ["", "H dorian", "D funky", "Cmajor7"] {
            assert!(bad.parse::<ScaleLock>().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_lock_lives_in_the_song_and_undoes() {
        let mut p = Project::new(Some(1)).unwrap();
        assert_eq!(p.scale_lock(), None);
        let l: ScaleLock = "E phrygian".parse().unwrap();
        p.set_scale_lock(Some(l)).unwrap();
        assert_eq!(p.scale_lock(), Some(l));
        let again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(again.scale_lock(), Some(l));
        p.set_scale_lock(None).unwrap();
        assert_eq!(p.scale_lock(), None);
    }
}
