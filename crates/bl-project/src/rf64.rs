//! RF64 and BW64: WAV past 4 GiB (M1 gap). JUCE writes RF64 by itself
//! once a recording grows past 4 GiB; hound can't read it, so these files
//! are read here: the header (with its `ds64` sizes) and the samples, a
//! block at a time. Whole plain RIFF files stay with hound; `wav.rs` reads
//! parts of them here too.

use crate::media::AudioInfo;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Where an RF64 file's samples are and what they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub info: AudioInfo,
    /// Byte offset of the first sample.
    pub data_at: u64,
    /// Bytes per frame.
    pub frame_bytes: u64,
}

/// Chunks looked at before giving up (a hostile file can't loop us).
const MAX_CHUNKS: usize = 4096;

fn bad(path: &Path, why: &str) -> String {
    format!("{}: {why}", path.display())
}

/// True if the file starts as RF64 or BW64.
pub fn is_rf64(path: &Path) -> bool {
    let mut id = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut id))
        .is_ok()
        && (&id == b"RF64" || &id == b"BW64")
}

fn u16le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
fn u64le(b: &[u8]) -> u64 {
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

/// Read a WAV, RF64 or BW64 header.
pub fn head(path: &Path) -> Result<Head, String> {
    let mut f = File::open(path).map_err(|e| bad(path, &e.to_string()))?;
    let len = f.metadata().map_err(|e| bad(path, &e.to_string()))?.len();
    let mut top = [0u8; 12];
    f.read_exact(&mut top)
        .map_err(|_| bad(path, "too short to be audio"))?;
    if !matches!(&top[0..4], b"RIFF" | b"RF64" | b"BW64") || &top[8..12] != b"WAVE" {
        return Err(bad(path, "not a WAV file"));
    }
    let mut data_size: Option<u64> = None;
    let mut fmt: Option<(u16, u16, u32, u16, u16)> = None; // tag, channels, rate, align, bits
    let mut at = 12u64;
    for _ in 0..MAX_CHUNKS {
        if at.saturating_add(8) > len {
            break;
        }
        f.seek(SeekFrom::Start(at))
            .map_err(|e| bad(path, &e.to_string()))?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h)
            .map_err(|_| bad(path, "a chunk is cut short"))?;
        let id = [h[0], h[1], h[2], h[3]];
        let size32 = u32le(&h[4..8]);
        let body = at + 8;
        match &id {
            b"ds64" => {
                let mut d = [0u8; 24];
                f.read_exact(&mut d)
                    .map_err(|_| bad(path, "its ds64 chunk is cut short"))?;
                data_size = Some(u64le(&d[8..16]));
            }
            b"fmt " => {
                if size32 < 16 {
                    return Err(bad(path, "its format chunk is too short"));
                }
                let mut d = [0u8; 26];
                let n = (size32 as usize).min(26);
                f.read_exact(&mut d[..n])
                    .map_err(|_| bad(path, "its format chunk is cut short"))?;
                let mut tag = u16le(&d[0..2]);
                if tag == 0xFFFE && n >= 26 {
                    // WAVE_FORMAT_EXTENSIBLE: the sub-format's first two bytes.
                    tag = u16le(&d[24..26]);
                }
                fmt = Some((
                    tag,
                    u16le(&d[2..4]),
                    u32le(&d[4..8]),
                    u16le(&d[12..14]),
                    u16le(&d[14..16]),
                ));
            }
            b"data" => {
                let (tag, channels, rate, align, bits) =
                    fmt.ok_or_else(|| bad(path, "its samples come before their format"))?;
                let size = if size32 == u32::MAX {
                    data_size.unwrap_or(u64::MAX)
                } else {
                    size32 as u64
                };
                // A recording cut short (a crash) holds less than it says.
                let size = size.min(len - body);
                let float = match (tag, bits) {
                    (3, 32) => true,
                    (1, 8..=32) if bits % 8 == 0 => false,
                    _ => {
                        return Err(bad(
                            path,
                            &format!("Backline can't use format {tag} with {bits}-bit samples"),
                        ))
                    }
                };
                if !(1..=crate::media::MAX_CHANNELS).contains(&channels) {
                    return Err(bad(
                        path,
                        &format!("Backline can't use audio with {channels} channels"),
                    ));
                }
                if !(crate::media::MIN_FILE_RATE..=crate::media::MAX_FILE_RATE).contains(&rate) {
                    return Err(bad(
                        path,
                        &format!("Backline can't use audio with a sample rate of {rate} Hz"),
                    ));
                }
                let frame_bytes = channels as u64 * (bits as u64 / 8);
                if align as u64 != frame_bytes {
                    return Err(bad(path, "its frame size doesn't match its format"));
                }
                return Ok(Head {
                    info: AudioInfo {
                        sample_rate: rate,
                        channels,
                        frames: size / frame_bytes,
                        bits,
                        float,
                    },
                    data_at: body,
                    frame_bytes,
                });
            }
            _ => {}
        }
        let size = if size32 == u32::MAX {
            return Err(bad(path, "a chunk's size is missing"));
        } else {
            size32 as u64
        };
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    Err(bad(path, "no samples found"))
}

/// Call `each` with every sample (interleaved, -1..1) of `frames` frames
/// from `start`, a block at a time; past the end is not read.
pub fn for_samples(
    path: &Path,
    h: &Head,
    start: u64,
    frames: u64,
    mut each: impl FnMut(f32),
) -> Result<(), String> {
    let start = start.min(h.info.frames);
    let end = start.saturating_add(frames).min(h.info.frames);
    let f = File::open(path).map_err(|e| bad(path, &e.to_string()))?;
    let mut r = BufReader::with_capacity(1 << 16, f);
    r.seek(SeekFrom::Start(h.data_at + start * h.frame_bytes))
        .map_err(|e| bad(path, &e.to_string()))?;
    let width = (h.info.bits / 8) as usize;
    let mut left = (end - start) * h.frame_bytes;
    let mut buf = vec![0u8; (1 << 16) - (1 << 16) % (h.frame_bytes as usize)];
    while left > 0 {
        let n = (buf.len() as u64).min(left) as usize;
        r.read_exact(&mut buf[..n])
            .map_err(|_| bad(path, "its samples are cut short"))?;
        for s in buf[..n].chunks_exact(width) {
            each(match (h.info.float, width) {
                (true, _) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (false, 1) => (s[0] as f32 - 128.0) / 128.0,
                (false, 2) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32_768.0,
                (false, 3) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                (false, _) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
            });
        }
        left -= n as u64;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// An RF64 file as JUCE writes it past 4 GiB: sizes in ds64, -1 in the
    /// RIFF and data headers. `pad` extra (sparse) bytes of silence after.
    pub(crate) fn write_rf64(path: &Path, rate: u32, channels: u16, samples: &[i16], pad: u64) {
        let data = samples.len() as u64 * 2 + pad;
        let mut f = File::create(path).unwrap();
        f.write_all(b"RF64").unwrap();
        f.write_all(&u32::MAX.to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"ds64").unwrap();
        f.write_all(&28u32.to_le_bytes()).unwrap();
        f.write_all(&(data + 36 + 36).to_le_bytes()).unwrap();
        f.write_all(&data.to_le_bytes()).unwrap();
        f.write_all(&(data / 2 / channels as u64).to_le_bytes())
            .unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&channels.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        f.write_all(&(rate * 2 * channels as u32).to_le_bytes())
            .unwrap();
        f.write_all(&(2 * channels).to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&u32::MAX.to_le_bytes()).unwrap();
        for s in samples {
            f.write_all(&s.to_le_bytes()).unwrap();
        }
        let at = f.stream_position().unwrap();
        f.set_len(at + pad).unwrap();
    }

    #[test]
    fn rf64_headers_and_samples_read_and_past_four_gib_too() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("long.wav");
        write_rf64(&p, 48_000, 2, &[0, 16_384, -32_768, 8_192], 0);
        assert!(is_rf64(&p));
        let h = head(&p).unwrap();
        assert_eq!(
            (
                h.info.sample_rate,
                h.info.channels,
                h.info.frames,
                h.info.bits
            ),
            (48_000, 2, 2, 16)
        );
        let mut got = Vec::new();
        for_samples(&p, &h, 0, 10, |s| got.push(s)).unwrap();
        assert_eq!(got, vec![0.0, 0.5, -1.0, 0.25]);
        got.clear();
        for_samples(&p, &h, 1, 1, |s| got.push(s)).unwrap();
        assert_eq!(got, vec![-1.0, 0.25]);
        // Past 4 GiB (a sparse file: no disk used): sizes and seeks are 64-bit.
        let big = dir.path().join("big.wav");
        write_rf64(&big, 48_000, 2, &[100, -100], 5 << 30);
        let h = head(&big).unwrap();
        assert_eq!(h.info.frames, 1 + (5u64 << 30) / 4);
        assert!(h.info.frames * h.frame_bytes > u32::MAX as u64);
        let mut n = 0;
        for_samples(&big, &h, h.info.frames - 1000, 5000, |s| {
            assert_eq!(s, 0.0);
            n += 1;
        })
        .unwrap();
        assert_eq!(n, 2000);
    }

    #[test]
    fn damaged_and_hostile_rf64_files_are_refused_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good.wav");
        write_rf64(&good, 44_100, 1, &[1, 2, 3, 4, 5, 6, 7, 8], 0);
        let bytes = std::fs::read(&good).unwrap();
        let p = dir.path().join("x.wav");
        // Every truncation, and random bytes over each header byte.
        for cut in 0..bytes.len() {
            std::fs::write(&p, &bytes[..cut]).unwrap();
            if let Ok(h) = head(&p) {
                assert!(h.data_at + h.info.frames * h.frame_bytes <= cut as u64);
                for_samples(&p, &h, 0, u64::MAX, |s| assert!(s.is_finite())).unwrap();
            }
        }
        let mut seed = 0x9E37_79B9u32;
        for round in 0..3000 {
            let mut b = bytes.clone();
            for _ in 0..(1 + round % 4) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let i = 12 + (seed as usize) % (b.len() - 12);
                b[i] = (seed >> 8) as u8;
            }
            std::fs::write(&p, &b).unwrap();
            if let Ok(h) = head(&p) {
                assert!(h.data_at + h.info.frames * h.frame_bytes <= b.len() as u64);
                for_samples(&p, &h, 0, u64::MAX, |s| {
                    assert!(s.is_finite() && s.abs() <= 1.0 || h.info.float)
                })
                .unwrap();
            }
        }
        // Not RF64 at all.
        std::fs::write(&p, b"RIFF\0\0\0\0WAVE").unwrap();
        assert!(!is_rf64(&p) && head(&p).is_err());
        assert!(!is_rf64(&dir.path().join("missing.wav")));
    }
}
