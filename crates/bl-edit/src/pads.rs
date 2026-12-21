//! Chord pads (M4): eight pads that play the song's own chords, so anyone
//! can play a progression with one finger. Pad 1 to 7 are the chords built
//! on each degree of the scale lock (or the song key's scale), stacking
//! every other scale tone; pad 8 is the first chord an octave up. Pentatonic
//! and blues scales borrow their parent scale's chords (major pentatonic →
//! major, minor pentatonic and blues → minor), so every pad is a real chord.
//! Pure rules: no randomness, nothing generated.

use bl_model::{Scale, ScaleLock};

pub const PADS: usize = 8;
/// Most notes a pad plays (a seventh chord).
pub const MAX_PAD_NOTES: usize = 4;

/// How the pads voice their chords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voicing {
    /// Four-note chords (add the seventh) instead of triads.
    pub sevenths: bool,
    /// 0 root position; 1–3 lift the lowest notes an octave.
    pub inversion: u8,
    /// The octave of pad 1's root (C4 is middle C).
    pub octave: i8,
}

impl Default for Voicing {
    fn default() -> Self {
        Voicing {
            sevenths: false,
            inversion: 0,
            octave: 3,
        }
    }
}

/// One pad's chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadChord {
    pitches: [u8; MAX_PAD_NOTES],
    len: usize,
    /// Its name ("Dm7") and its degree in Roman numerals ("ii7").
    pub name: &'static str,
    pub roman: &'static str,
    /// The root's pitch class (0 = C).
    pub root: u8,
}

impl PadChord {
    /// The notes to play, low to high as voiced (in range 0–127 only).
    pub fn pitches(&self) -> &[u8] {
        &self.pitches[..self.len]
    }
}

fn harmony(scale: Scale) -> Scale {
    match scale {
        Scale::MajorPentatonic => Scale::Major,
        Scale::MinorPentatonic | Scale::Blues => Scale::Minor,
        s => s,
    }
}

/// The chord on `pad` (0-based; past the last wraps) for `lock`.
pub fn chord(lock: ScaleLock, pad: usize, v: Voicing) -> PadChord {
    let steps = harmony(lock.scale).steps();
    let n = steps.len();
    let pad = pad % PADS;
    let degree = pad % n.min(7);
    let lift = (pad / 7) as i32 * 12;
    let base = (i32::from(v.octave.clamp(-1, 9)) + 1) * 12 + i32::from(lock.tonic % 12) + lift;
    let tone = |k: usize| base + i32::from(steps[k % n]) + 12 * (k / n) as i32;
    let count = if v.sevenths { 4 } else { 3 };
    let mut notes = [0i32; MAX_PAD_NOTES];
    for (i, slot) in notes.iter_mut().enumerate().take(count) {
        *slot = tone(degree + 2 * i);
    }
    let rel: [i32; 4] = std::array::from_fn(|i| notes[i] - notes[0]);
    let (name_suffix, roman) = quality(&rel[..count], degree);
    // Inversions lift the lowest notes, keeping the order as voiced.
    let inv = usize::from(v.inversion).min(count - 1);
    for s in notes.iter_mut().take(inv) {
        *s += 12;
    }
    let mut pitches = [0u8; MAX_PAD_NOTES];
    let mut len = 0;
    for p in notes.iter().take(count) {
        if let Ok(p) = u8::try_from(*p) {
            if p <= 127 {
                pitches[len] = p;
                len += 1;
            }
        }
    }
    let root = ((i32::from(lock.tonic) + i32::from(steps[degree])) % 12) as u8;
    PadChord {
        pitches,
        len,
        name: name(root, name_suffix),
        roman,
        root,
    }
}

/// The chord's suffix ("m7") and its Roman numeral for `degree`.
fn quality(rel: &[i32], degree: usize) -> (&'static str, &'static str) {
    const UP: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];
    const LO: [&str; 7] = ["i", "ii", "iii", "iv", "v", "vi", "vii"];
    // (third, fifth, seventh) → suffix, upper case?, mark
    let (suffix, upper, mark): (&str, bool, &str) = match rel {
        [0, 4, 7] => ("", true, ""),
        [0, 3, 7] => ("m", false, ""),
        [0, 3, 6] => ("dim", false, "°"),
        [0, 4, 8] => ("+", true, "+"),
        [0, 4, 7, 11] => ("maj7", true, "maj7"),
        [0, 4, 7, 10] => ("7", true, "7"),
        [0, 3, 7, 10] => ("m7", false, "7"),
        [0, 3, 7, 11] => ("m(maj7)", false, "(maj7)"),
        [0, 3, 6, 10] => ("m7b5", false, "ø7"),
        [0, 3, 6, 9] => ("dim7", false, "°7"),
        [0, 4, 8, 11] => ("+maj7", true, "+maj7"),
        _ => ("?", true, "?"),
    };
    let d = degree.min(6);
    (suffix, roman(if upper { UP[d] } else { LO[d] }, mark))
}

fn name(root: u8, suffix: &str) -> &'static str {
    const SUFFIXES: [&str; 12] = [
        "", "m", "dim", "+", "maj7", "7", "m7", "m(maj7)", "m7b5", "dim7", "+maj7", "?",
    ];
    let s = SUFFIXES.iter().position(|x| *x == suffix).unwrap_or(11);
    NAMES[usize::from(root % 12) * SUFFIXES.len() + s]
}

fn roman(base: &'static str, mark: &str) -> &'static str {
    const MARKS: [&str; 10] = [
        "", "°", "+", "maj7", "7", "(maj7)", "ø7", "°7", "+maj7", "?",
    ];
    let b = [
        "I", "II", "III", "IV", "V", "VI", "VII", "i", "ii", "iii", "iv", "v", "vi", "vii",
    ]
    .iter()
    .position(|x| *x == base)
    .unwrap_or(0);
    let m = MARKS.iter().position(|x| *x == mark).unwrap_or(9);
    ROMANS[b * MARKS.len() + m]
}

/// Every chord name, root by suffix, and every numeral by mark: fixed
/// tables, so a chord is `Copy` and drawing one allocates nothing.
static NAMES: [&str; 144] = [
    "C",
    "Cm",
    "Cdim",
    "C+",
    "Cmaj7",
    "C7",
    "Cm7",
    "Cm(maj7)",
    "Cm7b5",
    "Cdim7",
    "C+maj7",
    "C?",
    "C#",
    "C#m",
    "C#dim",
    "C#+",
    "C#maj7",
    "C#7",
    "C#m7",
    "C#m(maj7)",
    "C#m7b5",
    "C#dim7",
    "C#+maj7",
    "C#?",
    "D",
    "Dm",
    "Ddim",
    "D+",
    "Dmaj7",
    "D7",
    "Dm7",
    "Dm(maj7)",
    "Dm7b5",
    "Ddim7",
    "D+maj7",
    "D?",
    "Eb",
    "Ebm",
    "Ebdim",
    "Eb+",
    "Ebmaj7",
    "Eb7",
    "Ebm7",
    "Ebm(maj7)",
    "Ebm7b5",
    "Ebdim7",
    "Eb+maj7",
    "Eb?",
    "E",
    "Em",
    "Edim",
    "E+",
    "Emaj7",
    "E7",
    "Em7",
    "Em(maj7)",
    "Em7b5",
    "Edim7",
    "E+maj7",
    "E?",
    "F",
    "Fm",
    "Fdim",
    "F+",
    "Fmaj7",
    "F7",
    "Fm7",
    "Fm(maj7)",
    "Fm7b5",
    "Fdim7",
    "F+maj7",
    "F?",
    "F#",
    "F#m",
    "F#dim",
    "F#+",
    "F#maj7",
    "F#7",
    "F#m7",
    "F#m(maj7)",
    "F#m7b5",
    "F#dim7",
    "F#+maj7",
    "F#?",
    "G",
    "Gm",
    "Gdim",
    "G+",
    "Gmaj7",
    "G7",
    "Gm7",
    "Gm(maj7)",
    "Gm7b5",
    "Gdim7",
    "G+maj7",
    "G?",
    "Ab",
    "Abm",
    "Abdim",
    "Ab+",
    "Abmaj7",
    "Ab7",
    "Abm7",
    "Abm(maj7)",
    "Abm7b5",
    "Abdim7",
    "Ab+maj7",
    "Ab?",
    "A",
    "Am",
    "Adim",
    "A+",
    "Amaj7",
    "A7",
    "Am7",
    "Am(maj7)",
    "Am7b5",
    "Adim7",
    "A+maj7",
    "A?",
    "Bb",
    "Bbm",
    "Bbdim",
    "Bb+",
    "Bbmaj7",
    "Bb7",
    "Bbm7",
    "Bbm(maj7)",
    "Bbm7b5",
    "Bbdim7",
    "Bb+maj7",
    "Bb?",
    "B",
    "Bm",
    "Bdim",
    "B+",
    "Bmaj7",
    "B7",
    "Bm7",
    "Bm(maj7)",
    "Bm7b5",
    "Bdim7",
    "B+maj7",
    "B?",
];

static ROMANS: [&str; 140] = [
    "I",
    "I°",
    "I+",
    "Imaj7",
    "I7",
    "I(maj7)",
    "Iø7",
    "I°7",
    "I+maj7",
    "I?",
    "II",
    "II°",
    "II+",
    "IImaj7",
    "II7",
    "II(maj7)",
    "IIø7",
    "II°7",
    "II+maj7",
    "II?",
    "III",
    "III°",
    "III+",
    "IIImaj7",
    "III7",
    "III(maj7)",
    "IIIø7",
    "III°7",
    "III+maj7",
    "III?",
    "IV",
    "IV°",
    "IV+",
    "IVmaj7",
    "IV7",
    "IV(maj7)",
    "IVø7",
    "IV°7",
    "IV+maj7",
    "IV?",
    "V",
    "V°",
    "V+",
    "Vmaj7",
    "V7",
    "V(maj7)",
    "Vø7",
    "V°7",
    "V+maj7",
    "V?",
    "VI",
    "VI°",
    "VI+",
    "VImaj7",
    "VI7",
    "VI(maj7)",
    "VIø7",
    "VI°7",
    "VI+maj7",
    "VI?",
    "VII",
    "VII°",
    "VII+",
    "VIImaj7",
    "VII7",
    "VII(maj7)",
    "VIIø7",
    "VII°7",
    "VII+maj7",
    "VII?",
    "i",
    "i°",
    "i+",
    "imaj7",
    "i7",
    "i(maj7)",
    "iø7",
    "i°7",
    "i+maj7",
    "i?",
    "ii",
    "ii°",
    "ii+",
    "iimaj7",
    "ii7",
    "ii(maj7)",
    "iiø7",
    "ii°7",
    "ii+maj7",
    "ii?",
    "iii",
    "iii°",
    "iii+",
    "iiimaj7",
    "iii7",
    "iii(maj7)",
    "iiiø7",
    "iii°7",
    "iii+maj7",
    "iii?",
    "iv",
    "iv°",
    "iv+",
    "ivmaj7",
    "iv7",
    "iv(maj7)",
    "ivø7",
    "iv°7",
    "iv+maj7",
    "iv?",
    "v",
    "v°",
    "v+",
    "vmaj7",
    "v7",
    "v(maj7)",
    "vø7",
    "v°7",
    "v+maj7",
    "v?",
    "vi",
    "vi°",
    "vi+",
    "vimaj7",
    "vi7",
    "vi(maj7)",
    "viø7",
    "vi°7",
    "vi+maj7",
    "vi?",
    "vii",
    "vii°",
    "vii+",
    "viimaj7",
    "vii7",
    "vii(maj7)",
    "viiø7",
    "vii°7",
    "vii+maj7",
    "vii?",
];

/// The key a pad answers to while the pads are open ("1" to "8").
pub fn pad_for_key(key: &str) -> Option<usize> {
    match key {
        "1" | "Num1" => Some(0),
        "2" | "Num2" => Some(1),
        "3" | "Num3" => Some(2),
        "4" | "Num4" => Some(3),
        "5" | "Num5" => Some(4),
        "6" | "Num6" => Some(5),
        "7" | "Num7" => Some(6),
        "8" | "Num8" => Some(7),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(s: &str) -> ScaleLock {
        s.parse().unwrap()
    }

    fn names(l: ScaleLock, v: Voicing) -> Vec<&'static str> {
        (0..PADS).map(|p| chord(l, p, v).name).collect()
    }

    #[test]
    fn c_major_pads_are_its_seven_chords_and_the_octave() {
        let v = Voicing::default();
        assert_eq!(
            names(lock("C major"), v),
            ["C", "Dm", "Em", "F", "G", "Am", "Bdim", "C"]
        );
        let romans: Vec<&str> = (0..PADS)
            .map(|p| chord(lock("C major"), p, v).roman)
            .collect();
        assert_eq!(romans, ["I", "ii", "iii", "IV", "V", "vi", "vii°", "I"]);
        assert_eq!(chord(lock("C major"), 0, v).pitches(), [48, 52, 55]);
        assert_eq!(chord(lock("C major"), 7, v).pitches(), [60, 64, 67]);
    }

    #[test]
    fn sevenths_and_inversions_voice_the_chord() {
        let v = Voicing {
            sevenths: true,
            ..Voicing::default()
        };
        assert_eq!(
            names(lock("A minor"), v)[..7],
            ["Am7", "Bm7b5", "Cmaj7", "Dm7", "Em7", "Fmaj7", "G7"]
        );
        assert_eq!(chord(lock("A minor"), 4, v).roman, "v7");
        let inv = Voicing {
            inversion: 1,
            ..Voicing::default()
        };
        assert_eq!(chord(lock("C major"), 0, inv).pitches(), [60, 52, 55]);
        let too_far = Voicing {
            inversion: 9,
            ..Voicing::default()
        };
        assert_eq!(chord(lock("C major"), 0, too_far).pitches(), [60, 64, 55]);
    }

    #[test]
    fn pentatonic_and_blues_borrow_their_parent_chords() {
        let v = Voicing::default();
        assert_eq!(
            names(lock("C major pentatonic"), v),
            names(lock("C major"), v)
        );
        assert_eq!(names(lock("A blues"), v), names(lock("A minor"), v));
        assert_eq!(chord(lock("C harmonic minor"), 4, v).name, "G");
    }

    #[test]
    fn every_pad_in_every_scale_and_octave_stays_in_range() {
        for s in Scale::ALL {
            for tonic in 0..12 {
                for octave in [-5, -1, 0, 4, 9, 40] {
                    for sevenths in [false, true] {
                        for inversion in 0..5 {
                            let l = ScaleLock { tonic, scale: s };
                            let v = Voicing {
                                sevenths,
                                inversion,
                                octave,
                            };
                            for p in 0..PADS * 2 {
                                let c = chord(l, p, v);
                                assert!(c.pitches().iter().all(|x| *x <= 127));
                                assert!(!c.name.contains('?'), "{s:?} {p} {}", c.name);
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(pad_for_key("8"), Some(7));
        assert_eq!(pad_for_key("9"), None);
    }
}
