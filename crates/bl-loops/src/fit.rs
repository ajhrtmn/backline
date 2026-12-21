//! The one rule for how a loop follows the song: used by the preview, the
//! browser's list and the drop, so all three always agree.

use crate::{sane_tempo, Facts, LoopKey};
use bl_model::{Key, Stretch};

/// What of the song a loop follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Song {
    pub tempo: f64,
    pub key: Option<Key>,
}

/// The browser's two switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Follow {
    pub tempo: bool,
    pub key: bool,
}

impl Default for Follow {
    fn default() -> Self {
        Follow {
            tempo: true,
            key: true,
        }
    }
}

/// Loops within this much of the song's tempo and key "fit".
const FITS_TEMPO: f64 = 1.25;
const FITS_SEMITONES: i8 = 3;

/// How `loop_` plays to follow `song`.
///
/// - Tempo: song ÷ loop, taking the loop at half or double time when that
///   is nearer. One-shots and loops with no known tempo play as they are.
/// - Key: the shortest way, at most 6 semitones. A minor loop in a major
///   song goes to its relative minor, a major loop in a minor song to its
///   relative major. Drums and loops with no key stay put.
pub fn fit(loop_: &Facts, song: &Song, follow: Follow) -> Stretch {
    let mut f = Stretch::NONE;
    if follow.tempo && loop_.is_loop() && sane_tempo(song.tempo) {
        if let Some(t) = loop_.tempo.filter(|t| sane_tempo(*t)) {
            f.speed = nearest_time(song.tempo / t);
        }
    }
    if follow.key && !loop_.drums {
        if let (Some(k), Some(song_key)) = (loop_.key, song.key) {
            f.transpose = shift(k, song_key);
        }
    }
    f
}

/// Half, normal or double time: whichever is nearest the recorded speed.
fn nearest_time(speed: f64) -> f64 {
    [speed, speed * 0.5, speed * 2.0]
        .into_iter()
        .min_by(|a, b| a.ln().abs().total_cmp(&b.ln().abs()))
        .unwrap_or(1.0)
        .clamp(
            bl_model::limits::CLIP_SPEED_MIN,
            bl_model::limits::CLIP_SPEED_MAX,
        )
}

/// Semitones from the loop's key to the one it should sound in: -5 to +6.
fn shift(k: LoopKey, song: Key) -> i8 {
    let target = match k.minor {
        // No mode, or the song's own: straight to the song's tonic.
        None => song.tonic,
        Some(m) if m == song.minor => song.tonic,
        // The relative minor sits 3 below, the relative major 3 above.
        Some(true) => song.tonic + 9,
        Some(false) => song.tonic + 3,
    };
    let up = (i16::from(target) - i16::from(k.tonic)).rem_euclid(12) as i8;
    if up > 6 {
        up - 12
    } else {
        up
    }
}

/// Does it sit near the song as it is (the browser's "fits" filter)? Loops
/// whose tempo or key the song would need but nobody knows don't.
pub fn fits_well(loop_: &Facts, song: &Song) -> bool {
    if loop_.tempo.is_none() {
        return loop_.one_shot == Some(true);
    }
    let f = fit(loop_, song, Follow::default());
    let near = (1.0 / FITS_TEMPO..=FITS_TEMPO).contains(&f.speed);
    let keyed = loop_.drums || song.key.is_none() || loop_.key.is_some();
    near && keyed && f.transpose.abs() <= FITS_SEMITONES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looped(tempo: f64, key: &str) -> Facts {
        Facts {
            tempo: Some(tempo),
            key: key.parse::<Key>().ok().map(LoopKey::from),
            ..Facts::default()
        }
    }
    fn song(tempo: f64, key: &str) -> Song {
        Song {
            tempo,
            key: key.parse().ok(),
        }
    }

    #[test]
    fn tempo_follows_at_half_or_double_time_when_nearer() {
        let speed = |l: f64, s: f64| fit(&looped(l, ""), &song(s, ""), Follow::default()).speed;
        assert_eq!(speed(100.0, 120.0), 1.2);
        assert_eq!(speed(70.0, 140.0), 1.0, "half time already fits");
        assert_eq!(speed(174.0, 87.0), 1.0);
        assert!((speed(170.0, 90.0) - 180.0 / 170.0).abs() < 1e-12);
    }

    #[test]
    fn key_goes_the_shortest_way() {
        let st =
            |l: &str, s: &str| fit(&looped(100.0, l), &song(100.0, s), Follow::default()).transpose;
        assert_eq!(st("C", "D"), 2);
        assert_eq!(st("D", "C"), -2);
        assert_eq!(st("C", "A"), -3);
        assert_eq!(st("C", "F#"), 6);
        assert_eq!(st("Am", "C"), 0, "a minor loop goes to the relative minor");
        assert_eq!(st("Em", "C"), 5);
        assert_eq!(st("C", "Am"), 0, "a major loop to the relative major");
        for l in 0..12u8 {
            for s in 0..12u8 {
                for (lm, sm) in [(false, false), (false, true), (true, false), (true, true)] {
                    let k = LoopKey::new(l, Some(lm));
                    let song = Key {
                        tonic: s,
                        minor: sm,
                    };
                    let d = shift(k, song);
                    assert!((-5..=6).contains(&d));
                    // It lands on the song's key or its relative.
                    let at = (i16::from(l) + i16::from(d)).rem_euclid(12) as u8;
                    let want = match (lm, sm) {
                        (true, false) => (s + 9) % 12,
                        (false, true) => (s + 3) % 12,
                        _ => s,
                    };
                    assert_eq!(at, want);
                }
            }
        }
    }

    #[test]
    fn drums_and_one_shots_stay_put_and_switches_switch() {
        let s = song(120.0, "D");
        let mut drums = looped(100.0, "C");
        drums.drums = true;
        assert_eq!(fit(&drums, &s, Follow::default()).transpose, 0);
        let mut hit = looped(100.0, "C");
        hit.one_shot = Some(true);
        assert_eq!(fit(&hit, &s, Follow::default()).speed, 1.0);
        let off = Follow {
            tempo: false,
            key: false,
        };
        assert_eq!(fit(&looped(100.0, "C"), &s, off), Stretch::NONE);
    }

    #[test]
    fn fits_means_near_in_both() {
        let s = song(120.0, "C");
        assert!(fits_well(&looped(110.0, "D"), &s));
        assert!(!fits_well(&looped(84.0, "D"), &s), "43 % away");
        assert!(!fits_well(&looped(120.0, "F#"), &s));
        assert!(!fits_well(&looped(120.0, ""), &s), "its key isn't known");
        assert!(fits_well(&looped(120.0, ""), &song(120.0, "")));
    }

    #[test]
    fn hostile_numbers_play_it_as_it_is() {
        for t in [f64::NAN, 0.0, -1.0, f64::INFINITY] {
            assert_eq!(
                fit(&looped(t, "C"), &song(120.0, "C"), Follow::default()).speed,
                1.0
            );
            assert_eq!(
                fit(&looped(120.0, "C"), &song(t, "C"), Follow::default()).speed,
                1.0
            );
        }
    }
}
