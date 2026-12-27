//! Long audio files a piece at a time: read from anywhere in one, and write
//! one whose length isn't known yet, past 4 GiB if it has to be (it becomes
//! RF64, which the engine and `rf64.rs` read).

use crate::media::AudioInfo;
use crate::rf64::{for_samples, head, Head};
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Frames read at a time.
const PIECE: u64 = 1 << 16;

/// A WAV or RF64 file, read in pieces.
pub(crate) struct Frames {
    path: PathBuf,
    head: Head,
    /// Interleaved, from frame `at`.
    held: Vec<f32>,
    at: u64,
}

impl Frames {
    pub fn open(path: &Path) -> Result<Frames, String> {
        Ok(Frames {
            path: path.into(),
            head: head(path)?,
            held: Vec::new(),
            at: 0,
        })
    }

    pub fn info(&self) -> AudioInfo {
        self.head.info
    }

    /// Fill each channel from frame `at` on; silence past the end, and for
    /// samples that aren't finite.
    pub fn read(&mut self, at: u64, into: &mut [&mut [f32]]) -> Result<(), String> {
        let ch = usize::from(self.head.info.channels);
        let frames = into.first().map_or(0, |c| c.len());
        let mut done = 0;
        while done < frames {
            let from = at.saturating_add(done as u64);
            if from >= self.head.info.frames {
                for c in into.iter_mut() {
                    c[done..].fill(0.0);
                }
                return Ok(());
            }
            let held = (self.held.len() / ch) as u64;
            if from < self.at || from >= self.at + held {
                self.held.clear();
                self.at = from;
                let held = &mut self.held;
                for_samples(&self.path, &self.head, from, PIECE, |s| {
                    held.push(if s.is_finite() { s } else { 0.0 })
                })?;
                if self.held.len() < ch {
                    return Err(format!("{}: cut short", self.path.display()));
                }
                continue;
            }
            let skip = (from - self.at) as usize;
            let n = (self.held.len() / ch - skip).min(frames - done);
            for (k, c) in into.iter_mut().enumerate() {
                let from = self.held[skip * ch..].iter().skip(k).step_by(ch);
                for (y, x) in c[done..done + n].iter_mut().zip(from) {
                    *y = *x;
                }
            }
            done += n;
        }
        Ok(())
    }
}

/// Bytes before the samples: RIFF, room for a `ds64`, `fmt `, `data`.
pub(crate) const HEAD: u64 = 12 + 8 + 28 + 8 + 16 + 8;

/// A 32-bit float WAV being written.
pub(crate) struct Floats {
    out: BufWriter<File>,
    channels: u16,
    rate: u32,
    frames: u64,
    /// Bytes it may still write before the disk counts as full (tests).
    room: Option<u64>,
    bytes: Vec<u8>,
}

impl Floats {
    pub fn create(path: &Path, channels: u16, rate: u32, room: Option<u64>) -> io::Result<Self> {
        let mut out = BufWriter::with_capacity(1 << 18, File::create(path)?);
        out.write_all(&[0; HEAD as usize])?;
        Ok(Floats {
            out,
            channels,
            rate,
            frames: 0,
            room,
            bytes: Vec::new(),
        })
    }

    pub fn write(&mut self, y: &[&[f32]]) -> io::Result<()> {
        let frames = y.first().map_or(0, |c| c.len());
        self.bytes.clear();
        for i in 0..frames {
            for c in y {
                self.bytes.extend_from_slice(&c[i].to_le_bytes());
            }
        }
        if let Some(room) = &mut self.room {
            *room = room
                .checked_sub(self.bytes.len() as u64)
                .ok_or(io::ErrorKind::StorageFull)?;
        }
        self.out.write_all(&self.bytes)?;
        self.frames += frames as u64;
        Ok(())
    }

    /// What was written so far can be read from the file.
    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }

    /// [`Self::finish`], keeping only this many frames of it.
    pub fn finish_at(mut self, frames: u64) -> io::Result<u64> {
        if frames < self.frames {
            self.out.flush()?;
            let bytes = HEAD + frames * u64::from(self.channels) * 4;
            self.out.get_ref().set_len(bytes)?;
            self.frames = frames;
        }
        self.finish()
    }

    /// Write the header, now that the length is known. Gives the frames.
    pub fn finish(mut self) -> io::Result<u64> {
        let h = header(self.channels, self.rate, self.frames);
        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(&h)?;
        self.out.flush()?;
        Ok(self.frames)
    }
}

fn header(channels: u16, rate: u32, frames: u64) -> Vec<u8> {
    let align = channels * 4;
    let data = frames * u64::from(align);
    let riff = HEAD - 8 + data;
    let long = riff > u64::from(u32::MAX);
    let small = |n: u64| if long { u32::MAX } else { n as u32 }.to_le_bytes();
    let mut h = Vec::with_capacity(HEAD as usize);
    h.extend_from_slice(if long { b"RF64" } else { b"RIFF" });
    h.extend_from_slice(&small(riff));
    h.extend_from_slice(b"WAVE");
    h.extend_from_slice(if long { b"ds64" } else { b"JUNK" });
    h.extend_from_slice(&28u32.to_le_bytes());
    for n in [riff, data, frames] {
        h.extend_from_slice(&if long { n } else { 0 }.to_le_bytes());
    }
    h.extend_from_slice(&0u32.to_le_bytes());
    h.extend_from_slice(b"fmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&3u16.to_le_bytes());
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    h.extend_from_slice(&align.to_le_bytes());
    h.extend_from_slice(&32u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&small(data));
    h
}

/// A short 32-bit float WAV, whole, from its channels.
pub(crate) fn floats(x: &[Vec<f32>], rate: u32) -> Vec<u8> {
    let frames = x.first().map_or(0, Vec::len);
    let mut out = header(x.len() as u16, rate, frames as u64);
    out.reserve(frames * x.len() * 4);
    for i in 0..frames {
        for c in x {
            out.extend_from_slice(&c[i].to_le_bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_in_pieces_reads_back_from_anywhere() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        let x: Vec<f32> = (0..200_000).map(|i| i as f32 / 200_000.0).collect();
        let y: Vec<f32> = x.iter().map(|v| -v).collect();
        let mut w = Floats::create(&path, 2, 48_000, None).unwrap();
        for k in (0..x.len()).step_by(777) {
            let end = (k + 777).min(x.len());
            w.write(&[&x[k..end], &y[k..end]]).unwrap();
        }
        assert_eq!(w.finish().unwrap(), 200_000);
        // Other programs' reader agrees about what it is.
        let info = crate::media::probe(&path).unwrap();
        assert_eq!((info.frames, info.channels, info.float), (200_000, 2, true));
        let mut r = Frames::open(&path).unwrap();
        for at in [0u64, 65_530, 199_990, 10, 300_000] {
            let (mut a, mut b) = (vec![9.0; 100], vec![9.0; 100]);
            r.read(at, &mut [&mut a, &mut b]).unwrap();
            for i in 0..100 {
                let want = x.get(at as usize + i).copied().unwrap_or(0.0);
                assert_eq!((a[i], b[i]), (want, -want));
            }
        }
    }

    #[test]
    fn a_disk_that_fills_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = Floats::create(&dir.path().join("a.wav"), 1, 48_000, Some(1_000)).unwrap();
        w.write(&[&[0.0; 200]]).unwrap();
        let e = w.write(&[&[0.0; 200]]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::StorageFull);
    }

    /// The header past 4 GiB, without writing 4 GiB: the count is pretended.
    #[test]
    fn past_4_gib_it_is_an_rf64_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        let mut w = Floats::create(&path, 2, 48_000, None).unwrap();
        w.write(&[&[0.5; 100], &[0.5; 100]]).unwrap();
        w.frames = 700_000_000;
        w.finish().unwrap();
        assert!(crate::rf64::is_rf64(&path));
        // As a file cut short: what's there is read.
        assert_eq!(head(&path).unwrap().info.frames, 100);
    }
}
