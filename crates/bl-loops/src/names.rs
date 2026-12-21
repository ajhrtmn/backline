//! Loop facts from a file's name: "KS_Bass Loop_120_Am.wav". Sample packs
//! mostly name tempo and key, and mostly don't write them in the file.

use crate::{sane_tempo, Facts, LoopKey, Source};
use bl_model::Key;

/// Words that say what a sound is, the tag each gives, and whether it's
/// percussion (so never transposed).
const WORDS: &[(&str, &str, bool)] = &[
    ("kick", "Kick", true),
    ("kicks", "Kick", true),
    ("snare", "Snare", true),
    ("snares", "Snare", true),
    ("clap", "Clap", true),
    ("claps", "Clap", true),
    ("hat", "Hi-Hat", true),
    ("hats", "Hi-Hat", true),
    ("hihat", "Hi-Hat", true),
    ("hihats", "Hi-Hat", true),
    ("hh", "Hi-Hat", true),
    ("cymbal", "Cymbal", true),
    ("cymbals", "Cymbal", true),
    ("crash", "Cymbal", true),
    ("ride", "Cymbal", true),
    ("tom", "Tom", true),
    ("toms", "Tom", true),
    ("perc", "Percussion", true),
    ("percussion", "Percussion", true),
    ("shaker", "Percussion", true),
    ("shakers", "Percussion", true),
    ("tambourine", "Percussion", true),
    ("conga", "Percussion", true),
    ("bongo", "Percussion", true),
    ("drum", "Drums", true),
    ("drums", "Drums", true),
    ("beat", "Drums", true),
    ("breakbeat", "Drums", true),
    ("bass", "Bass", false),
    ("guitar", "Guitar", false),
    ("gtr", "Guitar", false),
    ("piano", "Piano", false),
    ("keys", "Keys", false),
    ("rhodes", "Keys", false),
    ("organ", "Organ", false),
    ("synth", "Synth", false),
    ("lead", "Lead", false),
    ("pad", "Pad", false),
    ("arp", "Arp", false),
    ("pluck", "Pluck", false),
    ("strings", "Strings", false),
    ("violin", "Strings", false),
    ("cello", "Strings", false),
    ("brass", "Brass", false),
    ("horn", "Brass", false),
    ("sax", "Woodwind", false),
    ("flute", "Woodwind", false),
    ("vocal", "Vocal", false),
    ("vocals", "Vocal", false),
    ("vox", "Vocal", false),
    ("fx", "FX", false),
    ("sfx", "FX", false),
    ("riser", "FX", false),
    ("impact", "FX", false),
];

/// What a file called `stem` (no folder, no extension) says about itself.
pub fn facts(stem: &str) -> Facts {
    let stem: String = stem.chars().take(256).collect();
    let words: Vec<&str> = stem
        .split(|c: char| !(c.is_alphanumeric() || c == '#' || c == '♯' || c == '♭'))
        .filter(|w| !w.is_empty())
        .collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut f = Facts::default();
    for w in &lower {
        // "Kick01" and "kicks" are both kicks.
        let bare = w.trim_end_matches(|c: char| c.is_ascii_digit());
        if let Some((_, tag, drums)) = WORDS.iter().find(|(x, _, _)| *x == bare) {
            f.tag(tag);
            f.drums |= drums;
        }
        match bare {
            "loop" | "loops" => f.one_shot = Some(false),
            "oneshot" | "oneshots" => f.one_shot = Some(true),
            _ => {}
        }
    }
    if lower
        .windows(2)
        .any(|w| w[0] == "one" && (w[1] == "shot" || w[1] == "shots"))
    {
        f.one_shot = Some(true);
    }
    // A bass drum isn't a bass.
    if f.drums {
        f.tags.retain(|t| t != "Bass");
    }

    let key = key_at(&words, &lower);
    let tempo = tempo_at(
        &lower,
        key.is_some() || f.one_shot == Some(false) || (!f.drums && ends_in_tempo_and_letter(&stem)),
    );
    let key = key.or_else(|| {
        // A lone capital letter is a key only right beside the tempo.
        let (at, _) = tempo?;
        [at.checked_sub(1), Some(at + 1), Some(at + 2)]
            .into_iter()
            .flatten()
            .filter_map(|i| words.get(i))
            .find(|w| w.len() == 1 && matches!(w.as_bytes()[0], b'A'..=b'G'))
            .and_then(|w| w.parse::<Key>().ok())
            .map(|k| LoopKey::new(k.tonic, None))
    });
    if let Some((_, t)) = tempo {
        f.tempo = Some(t);
        f.tempo_from = Some(Source::Name);
    }
    if let Some(k) = key {
        f.key = Some(k);
        f.key_from = Some(Source::Name);
    }
    f
}

/// "Fuzz Bass_132_D": a tempo and a lone key letter, each set off with a
/// line, at the very end. "Take 100 B" could be anything.
fn ends_in_tempo_and_letter(stem: &str) -> bool {
    let mut parts = stem.rsplit(['_', '-']);
    let (letter, number) = (parts.next(), parts.next());
    parts.next().is_some()
        && letter.is_some_and(|l| l.len() == 1 && matches!(l.as_bytes()[0], b'A'..=b'G'))
        && number.is_some_and(|n| n.parse::<u32>().is_ok())
}

/// The tempo in the words, and where: "120bpm", "120 bpm", "bpm120", or a
/// bare number from 60 to 200 when something else says it's a loop.
fn tempo_at(words: &[String], bare_ok: bool) -> Option<(usize, f64)> {
    let number = |s: &str| {
        s.parse::<u32>()
            .ok()
            .map(f64::from)
            .filter(|t| sane_tempo(*t))
    };
    for (i, w) in words.iter().enumerate() {
        let said = w
            .strip_suffix("bpm")
            .or_else(|| w.strip_prefix("bpm"))
            .and_then(number);
        if let Some(t) = said {
            return Some((i, t));
        }
        if w == "bpm" {
            let near = i
                .checked_sub(1)
                .and_then(|j| words.get(j))
                .and_then(|x| number(x))
                .or_else(|| words.get(i + 1).and_then(|x| number(x)));
            if let Some(t) = near {
                return Some((i, t));
            }
        }
    }
    if !bare_ok {
        return None;
    }
    words
        .iter()
        .enumerate()
        .filter(|(_, w)| w.len() <= 3)
        .find_map(|(i, w)| {
            number(w)
                .filter(|t| (60.0..=200.0).contains(t))
                .map(|t| (i, t))
        })
}

/// The key in the words: "Am", "F#", "Bbmin", "Cmaj", "A minor". A letter
/// alone isn't enough here.
fn key_at(words: &[&str], lower: &[String]) -> Option<LoopKey> {
    for (i, w) in words.iter().enumerate() {
        let mut cs = w.chars();
        if !cs.next().is_some_and(|c| ('A'..='G').contains(&c)) {
            continue;
        }
        let rest: &str = &w[1..];
        let (accidental, mode) = match rest.chars().next() {
            Some(c @ ('#' | '♯' | 'b' | '♭')) => (true, &rest[c.len_utf8()..]),
            _ => (false, rest),
        };
        // "m" is minor; "M" isn't ("FM" is a synth, "GM" a sound set).
        let minor = match mode {
            "" => None,
            "m" | "min" | "Min" | "MIN" | "minor" | "Minor" => Some(true),
            "maj" | "Maj" | "MAJ" | "major" | "Major" => Some(false),
            _ => continue,
        };
        let said = minor.or_else(|| match lower.get(i + 1).map(String::as_str) {
            Some("minor" | "min") => Some(true),
            Some("major" | "maj") => Some(false),
            _ => None,
        });
        if said.is_none() && !accidental {
            continue;
        }
        let tonic: Key = w[..w.len() - mode.len()].parse().ok()?;
        return Some(LoopKey::new(tonic.tonic, said));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &str) -> (Option<f64>, String) {
        let f = facts(s);
        (f.tempo, f.key.map(|k| k.to_string()).unwrap_or_default())
    }

    #[test]
    fn tempo_and_key_as_sample_packs_write_them() {
        for (name, tempo, key) in [
            ("KS_Bass Loop_120_Am", 120.0, "A minor"),
            ("synth_lead_128bpm_F#min", 128.0, "F# minor"),
            ("Pad 90 BPM C Major", 90.0, "C major"),
            ("BPM140 Keys Ebm", 140.0, "Eb minor"),
            ("Guitar_Loop_95_G", 95.0, "G"),
            ("DEEP_174_Bb_pluck", 174.0, "Bb"),
            ("vox 100bpm C#", 100.0, "Db"),
            ("Fuzz Bass_132_D", 132.0, "D"),
        ] {
            assert_eq!(read(name), (Some(tempo), key.into()), "{name}");
        }
    }

    #[test]
    fn plain_names_claim_nothing() {
        for name in [
            "FM Bass 01",
            "A Day in the Life",
            "GM Kit",
            "Kick 100",
            "Kick_100_A",
            "Take 100 B",
            "100_A",
            "Take 07",
            "Bells",
            "Emotional",
            "2024-10-12",
            "",
            "###",
            "____",
        ] {
            assert_eq!(read(name), (None, String::new()), "{name}");
        }
    }

    #[test]
    fn words_give_tags_and_say_what_is_percussion() {
        let f = facts("808 Kick01 One Shot");
        assert_eq!(
            (f.tags.as_slice(), f.drums),
            (&["Kick".to_string()][..], true)
        );
        assert_eq!(f.one_shot, Some(true));
        let f = facts("Upright Bass Loop 100");
        assert_eq!(
            (f.tags[0].as_str(), f.drums, f.one_shot),
            ("Bass", false, Some(false))
        );
        assert_eq!(facts("Bass Drum 03").tags, ["Drums"]);
    }
}
