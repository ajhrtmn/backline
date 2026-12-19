//! Broadcast WAV (EBU Tech 3285) `bext` chunk: read and write the time
//! reference, so a file dropped into Pro Tools, Logic or most DAWs lands at
//! the right timeline position (plan §4b).
//!
//! Only the `bext` chunk is touched; audio and every other chunk are copied
//! byte for byte. Writes go to a temp file and are renamed into place.
//! RF64 (files over 4 GiB) is not supported yet.

use std::fs;
use std::io;
use std::path::Path;

/// Fixed part of the bext chunk, before CodingHistory.
const BEXT_FIXED: usize = 602;

#[derive(Debug, thiserror::Error)]
pub enum BwfError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("not a RIFF/WAVE file")]
    NotWave,
    #[error("RF64 files are not supported yet")]
    Rf64,
    #[error("malformed chunk at byte {0}")]
    Malformed(usize),
}

/// What Backline writes into `bext`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BextInfo {
    /// Free text, up to 256 bytes (e.g. "Vox Lead Take 07").
    pub description: String,
    /// Up to 32 bytes; Backline writes "Backline".
    pub originator: String,
    /// Up to 32 bytes; the asset id.
    pub originator_reference: String,
    /// "yyyy-mm-dd".
    pub origination_date: String,
    /// "hh:mm:ss".
    pub origination_time: String,
    /// Timeline position of the file's first sample, in samples since midnight
    /// (Backline: since the session start) at the file's own sample rate.
    pub time_reference: u64,
}

struct Chunk {
    id: [u8; 4],
    /// Byte range of the chunk body within the file.
    start: usize,
    len: usize,
}

fn chunks(bytes: &[u8]) -> Result<Vec<Chunk>, BwfError> {
    if bytes.len() < 12 {
        return Err(BwfError::NotWave);
    }
    match &bytes[0..4] {
        b"RIFF" => {}
        b"RF64" => return Err(BwfError::Rf64),
        _ => return Err(BwfError::NotWave),
    }
    if &bytes[8..12] != b"WAVE" {
        return Err(BwfError::NotWave);
    }
    let mut out = Vec::new();
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id: [u8; 4] = bytes[at..at + 4].try_into().unwrap();
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let start = at + 8;
        // Some writers leave a short final chunk; clamp rather than fail.
        let len = len.min(bytes.len().saturating_sub(start));
        out.push(Chunk { id, start, len });
        at = start + len + (len & 1);
    }
    if out.is_empty() {
        return Err(BwfError::Malformed(12));
    }
    Ok(out)
}

/// The `bext` time reference, if the file has a bext chunk.
pub fn read_time_reference(path: impl AsRef<Path>) -> Result<Option<u64>, BwfError> {
    Ok(read_bext(path)?.map(|b| b.time_reference))
}

/// The whole `bext` chunk, if present.
pub fn read_bext(path: impl AsRef<Path>) -> Result<Option<BextInfo>, BwfError> {
    let bytes = fs::read(path)?;
    let Some(c) = chunks(&bytes)?.into_iter().find(|c| &c.id == b"bext") else {
        return Ok(None);
    };
    let b = &bytes[c.start..c.start + c.len];
    if b.len() < 346 {
        return Err(BwfError::Malformed(c.start));
    }
    let text = |r: std::ops::Range<usize>| {
        let s = &b[r];
        let end = s.iter().position(|&x| x == 0).unwrap_or(s.len());
        String::from_utf8_lossy(&s[..end]).into_owned()
    };
    let lo = u32::from_le_bytes(b[338..342].try_into().unwrap()) as u64;
    let hi = u32::from_le_bytes(b[342..346].try_into().unwrap()) as u64;
    Ok(Some(BextInfo {
        description: text(0..256),
        originator: text(256..288),
        originator_reference: text(288..320),
        origination_date: text(320..330),
        origination_time: text(330..338),
        time_reference: (hi << 32) | lo,
    }))
}

fn put_text(buf: &mut [u8], s: &str) {
    // Truncate on a char boundary so the field stays valid UTF-8/ASCII.
    let mut end = s.len().min(buf.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    buf[..end].copy_from_slice(&s.as_bytes()[..end]);
}

fn bext_body(info: &BextInfo) -> Vec<u8> {
    let mut b = vec![0u8; BEXT_FIXED];
    put_text(&mut b[0..256], &info.description);
    put_text(&mut b[256..288], &info.originator);
    put_text(&mut b[288..320], &info.originator_reference);
    put_text(&mut b[320..330], &info.origination_date);
    put_text(&mut b[330..338], &info.origination_time);
    b[338..342].copy_from_slice(&(info.time_reference as u32).to_le_bytes());
    b[342..346].copy_from_slice(&((info.time_reference >> 32) as u32).to_le_bytes());
    b[346..348].copy_from_slice(&1u16.to_le_bytes()); // bext version 1
    b
}

/// Write (or replace) the file's `bext` chunk. The new chunk goes where the
/// old one was, or just before `data` if there was none.
pub fn write_bext(path: impl AsRef<Path>, info: &BextInfo) -> Result<(), BwfError> {
    let path = path.as_ref();
    let bytes = fs::read(path)?;
    let cs = chunks(&bytes)?;

    let body = bext_body(info);
    let mut out = Vec::with_capacity(bytes.len() + body.len() + 8);
    out.extend_from_slice(b"RIFF\0\0\0\0WAVE");

    let mut written = false;
    let emit_bext = |out: &mut Vec<u8>| {
        out.extend_from_slice(b"bext");
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        if body.len() & 1 == 1 {
            out.push(0);
        }
    };

    for c in &cs {
        if &c.id == b"bext" {
            if !written {
                emit_bext(&mut out);
                written = true;
            }
            continue;
        }
        if &c.id == b"data" && !written {
            emit_bext(&mut out);
            written = true;
        }
        out.extend_from_slice(&c.id);
        out.extend_from_slice(&(c.len as u32).to_le_bytes());
        out.extend_from_slice(&bytes[c.start..c.start + c.len]);
        if c.len & 1 == 1 {
            out.push(0);
        }
    }
    if !written {
        emit_bext(&mut out);
    }

    let riff_len = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&riff_len.to_le_bytes());

    let tmp = path.with_extension("bwf.part");
    fs::write(&tmp, &out)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Set just the time reference, keeping any other bext fields.
pub fn stamp_time_reference(path: impl AsRef<Path>, samples: u64) -> Result<(), BwfError> {
    let path = path.as_ref();
    let mut info = read_bext(path)?.unwrap_or_else(|| BextInfo {
        originator: "Backline".into(),
        ..Default::default()
    });
    info.time_reference = samples;
    write_bext(path, &info)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny 16-bit mono WAV, optionally with an extra `LIST` chunk of odd length.
    fn wav(samples: &[i16], with_list: bool) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend_from_slice(b"fmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // PCM
        v.extend_from_slice(&1u16.to_le_bytes()); // mono
        v.extend_from_slice(&48_000u32.to_le_bytes());
        v.extend_from_slice(&96_000u32.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        if with_list {
            v.extend_from_slice(b"LIST");
            v.extend_from_slice(&5u32.to_le_bytes());
            v.extend_from_slice(b"INFOx\0"); // 5 bytes + pad
        }
        v.extend_from_slice(b"data");
        v.extend_from_slice(&((samples.len() * 2) as u32).to_le_bytes());
        for s in samples {
            v.extend_from_slice(&s.to_le_bytes());
        }
        let n = (v.len() - 8) as u32;
        v[4..8].copy_from_slice(&n.to_le_bytes());
        v
    }

    fn data_of(bytes: &[u8]) -> Vec<u8> {
        let c = chunks(bytes)
            .unwrap()
            .into_iter()
            .find(|c| &c.id == b"data")
            .unwrap();
        bytes[c.start..c.start + c.len].to_vec()
    }

    #[test]
    fn stamps_a_plain_wav_and_keeps_audio() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("take.wav");
        let original = wav(&[1, -2, 3, -4, 5], true);
        fs::write(&p, &original).unwrap();

        assert_eq!(read_time_reference(&p).unwrap(), None);
        let pos = 5_000_000_000u64; // > 32 bits: about 29 hours at 48 kHz
        stamp_time_reference(&p, pos).unwrap();
        assert_eq!(read_time_reference(&p).unwrap(), Some(pos));

        let after = fs::read(&p).unwrap();
        assert_eq!(data_of(&after), data_of(&original), "audio untouched");
        let ids: Vec<_> = chunks(&after).unwrap().iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![*b"fmt ", *b"LIST", *b"bext", *b"data"]);
        let riff = u32::from_le_bytes(after[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff, after.len() - 8);
    }

    #[test]
    fn restamping_replaces_and_keeps_other_fields() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("vox.wav");
        fs::write(&p, wav(&[0; 8], false)).unwrap();
        write_bext(
            &p,
            &BextInfo {
                description: "Vox Lead Take 07".into(),
                originator: "Backline".into(),
                originator_reference: "a-0123456789abcdef".into(),
                origination_date: "2026-12-19".into(),
                origination_time: "14:03:00".into(),
                time_reference: 96_000,
            },
        )
        .unwrap();
        stamp_time_reference(&p, 144_000).unwrap();
        let b = read_bext(&p).unwrap().unwrap();
        assert_eq!(b.time_reference, 144_000);
        assert_eq!(b.description, "Vox Lead Take 07");
        assert_eq!(b.originator_reference, "a-0123456789abcdef");
        let bexts = chunks(&fs::read(&p).unwrap())
            .unwrap()
            .iter()
            .filter(|c| &c.id == b"bext")
            .count();
        assert_eq!(bexts, 1);
    }

    #[test]
    fn rejects_non_wave() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.wav");
        fs::write(&p, b"not a wave file at all").unwrap();
        assert!(matches!(read_time_reference(&p), Err(BwfError::NotWave)));
        fs::write(&p, b"RF64\0\0\0\0WAVE").unwrap();
        assert!(matches!(stamp_time_reference(&p, 1), Err(BwfError::Rf64)));
    }
}
