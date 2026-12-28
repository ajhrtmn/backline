//! A song's sounds for our own engine, read from its files a piece at a
//! time: the port `bl-engine` asks through, filled in for a computer.

use crate::rf64::{head, Head};
use crate::ProjectBundle;
use bl_engine::{Piece, Sounds};
use bl_play::{song_from, EngineSong};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

impl ProjectBundle {
    /// What's played of the song as it is now, with the stretched copies
    /// there are.
    pub fn engine_song(&self) -> EngineSong {
        let (s, inserts) = (self.project().snapshot(), self.project().master_inserts());
        let blank = EngineSong::blank();
        let mut song = song_from(&s, &inserts, (0, 0), &Default::default(), &blank);
        song.dress(&self.copies_port(), &blank, false);
        song
    }
}

/// Files kept open. A system allows a program only so many.
const OPEN: usize = 128;

/// See the module.
pub struct SongSounds<'a> {
    song: &'a ProjectBundle,
    /// Where each sound is, and what it is.
    known: HashMap<String, (PathBuf, Head)>,
    open: HashMap<String, File>,
    bytes: Vec<u8>,
}

impl<'a> SongSounds<'a> {
    pub fn of(song: &'a ProjectBundle) -> SongSounds<'a> {
        SongSounds {
            song,
            known: HashMap::new(),
            open: HashMap::new(),
            bytes: Vec::new(),
        }
    }

    /// The file behind a name, if it's there and can be played.
    fn find(&mut self, name: &str) -> Result<(PathBuf, Head), String> {
        if let Some(k) = self.known.get(name) {
            return Ok(k.clone());
        }
        // One at another rate has been converted.
        let path = self.song.playable_path(name).map_err(|e| e.to_string())?;
        let head = head(&path)?;
        self.known.insert(name.into(), (path.clone(), head));
        Ok((path, head))
    }

    fn fill(&mut self, name: &str, at: u64, frames: usize) -> Result<Head, String> {
        let (path, head) = self.find(name)?;
        let left = head.info.frames.saturating_sub(at);
        let bytes = left.min(frames as u64) * head.frame_bytes;
        self.bytes.clear();
        if bytes == 0 {
            return Ok(head);
        }
        let why = |e: std::io::Error| format!("{}: {e}", path.display());
        if !self.open.contains_key(name) {
            if self.open.len() >= OPEN {
                self.open.clear();
            }
            let file = File::open(&path).map_err(why)?;
            self.open.insert(name.into(), file);
        }
        if let Some(f) = self.open.get_mut(name) {
            let from = head.data_at + at * head.frame_bytes;
            f.seek(SeekFrom::Start(from)).map_err(why)?;
            f.take(bytes).read_to_end(&mut self.bytes).map_err(why)?;
        }
        Ok(head)
    }
}

impl Sounds for SongSounds<'_> {
    fn frames(&mut self, name: &str) -> Option<u64> {
        self.find(name).ok().map(|(_, head)| head.info.frames)
    }

    fn read(&mut self, name: &str, at: u64, frames: usize) -> Result<Piece, String> {
        let head = self.fill(name, at, frames)?;
        let side = |k: usize| channel(&self.bytes, &head, k);
        // Of more than two, the first two are heard, as on the desktop.
        let right = (head.info.channels > 1).then(|| side(1));
        Ok(Piece::new(side(0), right))
    }
}

/// One channel of a stretch of a WAV, -1 to 1. A frame that's cut short is
/// left out.
fn channel(bytes: &[u8], head: &Head, which: usize) -> Vec<f32> {
    let width = usize::from(head.info.bits / 8);
    let frames = bytes.chunks_exact(head.frame_bytes as usize);
    let sample = frames.map(|f| &f[which * width..(which + 1) * width]);
    // As one that fills 32 bits, whatever it was.
    let whole = |s: [u8; 4]| i32::from_le_bytes(s) as f32 / 2_147_483_648.0;
    match (head.info.float, width) {
        (true, _) => sample
            .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
            .collect(),
        // Eight bits count from 0.
        (false, 1) => sample.map(|s| whole([0, 0, 0, s[0] ^ 0x80])).collect(),
        (false, 2) => sample.map(|s| whole([0, 0, s[0], s[1]])).collect(),
        (false, 3) => sample.map(|s| whole([0, s[0], s[1], s[2]])).collect(),
        (false, _) => sample.map(|s| whole([s[0], s[1], s[2], s[3]])).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_engine::PIECE;
    use bl_model::NodeKind;

    /// A song with one track that plays this file.
    fn song(dir: &std::path::Path, spec: hound::WavSpec, frames: usize) -> ProjectBundle {
        let f = dir.join("x.wav");
        let mut w = hound::WavWriter::create(&f, spec).unwrap();
        for i in 0..frames {
            for c in 0..i32::from(spec.channels) {
                let x = (i as i32 % 200 - 100) * (c + 1);
                match spec.sample_format {
                    hound::SampleFormat::Float => w.write_sample(x as f32 / 512.0).unwrap(),
                    _ => w
                        .write_sample(x << (spec.bits_per_sample.max(12) - 12))
                        .unwrap(),
                }
            }
        }
        w.finalize().unwrap();
        let mut b = ProjectBundle::create(dir.join("S.backline"), "S", Some(1)).unwrap();
        let p = b.project_mut();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        b.import_audio(&f, t, 0).unwrap();
        b
    }

    #[test]
    fn every_kind_of_wav_is_read_from_anywhere_in_it() {
        use hound::SampleFormat::{Float, Int};
        for (channels, bits_per_sample, sample_format) in [
            (1, 16, Int),
            (2, 24, Int),
            (3, 32, Int),
            (2, 32, Float),
            (1, 24, Int),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let spec = hound::WavSpec {
                channels,
                sample_rate: 48_000,
                bits_per_sample,
                sample_format,
            };
            let b = song(dir.path(), spec, PIECE + 500);
            let id = b.engine_song().clips_of(0)[0].asset.clone();
            let mut s = SongSounds::of(&b);
            assert_eq!(s.frames(&id), Some(PIECE as u64 + 500));
            let head = s.fill(&id, 150, 9_999_999).unwrap();
            let full = if sample_format == Float {
                512.0
            } else {
                2_048.0
            };
            for side in 0..channels.min(2) as usize {
                let x = channel(&s.bytes, &head, side);
                assert_eq!(x.len(), PIECE + 350);
                for (i, x) in x.iter().enumerate() {
                    let want = (((i + 150) % 200) as f32 - 100.0) * (side + 1) as f32 / full;
                    assert_eq!(*x, want, "{bits_per_sample} bits, {channels}, at {i}");
                }
            }
            // Past its end there's nothing, and that's no fault.
            assert!(s.read(&id, 1 << 40, PIECE).is_ok());
        }
    }

    #[test]
    fn a_sound_that_is_not_there_or_goes_away_is_said_so() {
        let dir = tempfile::tempdir().unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let b = song(dir.path(), spec, 9_000);
        let id = b.engine_song().clips_of(0)[0].asset.clone();
        let mut s = SongSounds::of(&b);
        assert_eq!(s.frames("nope"), None);
        assert!(s.read("nope", 0, 10).is_err());
        assert!(s.frames(&id).is_some());
        let file = b.playable_path(&id).unwrap();
        std::fs::rename(&file, dir.path().join("away.wav")).unwrap();
        assert!(s.read(&id, 0, 10).unwrap_err().contains(".wav"));
    }
}
