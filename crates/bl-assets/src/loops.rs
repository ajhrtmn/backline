//! What a sound file is as a loop: its length, tempo and key, taken from the
//! file's own chunks, then its name, then by listening (ADR-0009). The rules
//! are in `bl-loops`; this file only opens the files for them.

use crate::decode;
use bl_loops::{analyse, chunks, names, Facts};
use std::path::Path;

/// Longer than this isn't a loop, and isn't listened to.
pub const LONGEST_LISTEN: f64 = 60.0;
/// Most samples (frames x channels) read to listen.
const MAX_LISTEN_SAMPLES: u64 = 64 * 1024 * 1024;

/// A sound file, as the library knows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub facts: Facts,
    /// Its length, when the header knows it.
    pub seconds: Option<f64>,
    pub rate: u32,
    pub channels: u16,
    /// It has been listened to, or there was no need.
    pub listened: bool,
}

/// What the header, chunks and name say: quick, reads a few kB.
pub fn glance(path: &Path) -> Result<Look, String> {
    let head = decode::head(path)?;
    let seconds = head.frames.map(|f| f as f64 / f64::from(head.rate));
    let facts = said(path);
    let listened = enough(&facts) || seconds.is_some_and(|s| s > LONGEST_LISTEN);
    Ok(Look {
        // With no length yet, tempo and beats can't check each other.
        facts: match seconds {
            Some(s) => facts.settled(s),
            None => facts,
        },
        seconds,
        rate: head.rate,
        channels: head.channels,
        listened,
    })
}

/// The whole truth: [`glance`], and listening for whatever is still missing.
pub fn listen(path: &Path) -> Result<Look, String> {
    let quick = glance(path)?;
    if quick.listened && quick.seconds.is_some() {
        return Ok(quick);
    }
    let most = (LONGEST_LISTEN * f64::from(quick.rate)) as u64;
    let audio = decode::read(path, Some(most + 1), MAX_LISTEN_SAMPLES)?;
    let heard = audio.frames() as f64 / f64::from(audio.rate);
    let short = audio.frames() as u64 <= most;
    let mut facts = said(path);
    if short && !enough(&facts) {
        facts = facts.or(analyse::facts(&audio.mono(), audio.rate));
    }
    let seconds = if short { Some(heard) } else { quick.seconds };
    Ok(Look {
        facts: facts.settled(seconds.unwrap_or(heard)),
        seconds,
        rate: audio.rate,
        channels: audio.channels,
        listened: true,
    })
}

/// What the maker wrote: chunks first, then the name.
fn said(path: &Path) -> Facts {
    let chunks = std::fs::File::open(path)
        .map(|f| chunks::facts(&mut std::io::BufReader::new(f)))
        .unwrap_or_default();
    let name = path
        .file_stem()
        .map(|s| names::facts(&s.to_string_lossy()))
        .unwrap_or_default();
    chunks.or(name)
}

/// Nothing left for listening to add.
fn enough(f: &Facts) -> bool {
    let timed = f.one_shot == Some(true) || f.tempo.is_some() || f.beats.is_some();
    timed && (f.key.is_some() || f.drums)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clicks at `bpm` over a low C, `beats` long.
    fn loop_wav(path: &Path, bpm: f64, beats: u32) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        let beat = (44_100.0 * 60.0 / bpm).round() as u32;
        for i in 0..beat * beats {
            let since = (i % beat) as f32 / 44_100.0;
            let t = i as f32 / 44_100.0;
            let v = (-since * 12.0).exp() * (t * 261.63 * std::f32::consts::TAU).sin();
            w.write_sample((v * 20_000.0) as i16).unwrap();
        }
        w.finalize().unwrap();
    }

    #[test]
    fn a_name_that_says_everything_is_enough_and_silence_is_listened_for() {
        let d = tempfile::tempdir().unwrap();
        let named = d.path().join("Keys_120_Am.wav");
        loop_wav(&named, 120.0, 8);
        let l = glance(&named).unwrap();
        assert!(l.listened);
        assert_eq!((l.facts.tempo, l.facts.beats), (Some(120.0), Some(8)));
        assert_eq!(l.seconds, Some(4.0));

        let bare = d.path().join("Untitled.wav");
        loop_wav(&bare, 100.0, 8);
        let l = glance(&bare).unwrap();
        assert!(!l.listened && l.facts.tempo.is_none());
        let l = listen(&bare).unwrap();
        assert!(l.listened);
        let t = l.facts.tempo.unwrap();
        assert!((t - 100.0).abs() < 0.5, "heard {t}");
        assert_eq!(l.facts.key.unwrap().tonic, 0, "C");
    }

    #[test]
    fn a_file_that_is_not_audio_is_an_error_not_a_loop() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Bass_120_Am.wav");
        std::fs::write(&p, b"nope").unwrap();
        assert!(glance(&p).is_err());
        assert!(listen(&p).is_err());
        assert!(listen(&d.path().join("gone.wav")).is_err());
    }
}
