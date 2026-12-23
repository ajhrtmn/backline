//! Broadcast WAV (EBU Tech 3285) `bext` chunk: read and write the time
//! reference, so a file dropped into Pro Tools, Logic or most DAWs lands at
//! the right timeline position (plan §4b).
//!
//! Only the `bext` chunk is touched. A file that already has one (every take
//! Backline records) is stamped where it is, which costs the same for a take
//! of a second and one of a day. A file without one is copied, byte for byte
//! and in blocks, to a temp file that is renamed into place.
//!
//! RF64 and BW64 (WAV past 4 GiB: EBU Tech 3306, ITU-R BS.2088) are read and
//! written too. Their real sizes are in a `ds64` chunk at the start.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Fixed part of the bext chunk, before CodingHistory.
const BEXT_FIXED: usize = 602;

#[derive(Debug, thiserror::Error)]
pub enum BwfError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("not a RIFF/WAVE file")]
    NotWave,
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
    start: u64,
    len: u64,
}

/// Most chunks a WAV may have before we call it malformed (a real file has a
/// handful; this stops a crafted file of millions of empty chunks).
const MAX_CHUNKS: usize = 4096;

/// A size of -1 in a chunk's header: the real one is in `ds64`.
const IN_DS64: u32 = u32::MAX;

/// List the chunks by reading only their 8-byte headers, so this costs the
/// same for a 1 KB file and a 40 GB one.
fn chunks(f: &mut fs::File) -> Result<Vec<Chunk>, BwfError> {
    let size = f.metadata()?.len();
    if size < 12 {
        return Err(BwfError::NotWave);
    }
    let mut head = [0u8; 12];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut head)?;
    if !matches!(&head[0..4], b"RIFF" | b"RF64" | b"BW64") || &head[8..12] != b"WAVE" {
        return Err(BwfError::NotWave);
    }
    let mut data_size = None;
    let mut out = Vec::new();
    let mut at: u64 = 12;
    while at + 8 <= size {
        if out.len() >= MAX_CHUNKS {
            return Err(BwfError::Malformed(at as usize));
        }
        let mut h = [0u8; 8];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut h)?;
        let id: [u8; 4] = [h[0], h[1], h[2], h[3]];
        let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
        let start = at + 8;
        if &id == b"ds64" && len >= 16 && size - start >= 16 {
            let mut d = [0u8; 16];
            f.read_exact(&mut d)?;
            let mut n = [0u8; 8];
            n.copy_from_slice(&d[8..16]);
            data_size = Some(u64::from_le_bytes(n));
        }
        let len = match data_size {
            Some(n) if &id == b"data" && len == IN_DS64 => n,
            _ => len as u64,
        };
        // Some writers leave a short final chunk; clamp rather than fail.
        let len = len.min(size - start);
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

/// The whole `bext` chunk, if present. Reads only the chunk headers and the
/// fixed part of `bext`, never the audio.
pub fn read_bext(path: impl AsRef<Path>) -> Result<Option<BextInfo>, BwfError> {
    let mut f = fs::File::open(path)?;
    let Some(c) = chunks(&mut f)?.into_iter().find(|c| &c.id == b"bext") else {
        return Ok(None);
    };
    if c.len < 346 {
        return Err(BwfError::Malformed(c.start as usize));
    }
    let mut b = [0u8; 346];
    f.seek(SeekFrom::Start(c.start))?;
    f.read_exact(&mut b)?;
    let text = |r: std::ops::Range<usize>| {
        let s = &b[r];
        let end = s.iter().position(|&x| x == 0).unwrap_or(s.len());
        String::from_utf8_lossy(&s[..end]).into_owned()
    };
    let lo = u32::from_le_bytes([b[338], b[339], b[340], b[341]]) as u64;
    let hi = u32::from_le_bytes([b[342], b[343], b[344], b[345]]) as u64;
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

/// The body of a `bext` chunk (602 bytes, no coding history).
pub fn bext_body(info: &BextInfo) -> Vec<u8> {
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

/// Write (or replace) the file's `bext` chunk: in place if it has one, else
/// in a copy, just before `data`. Memory use is a small copy buffer whatever
/// the file's size.
pub fn write_bext(path: impl AsRef<Path>, info: &BextInfo) -> Result<(), BwfError> {
    let path = path.as_ref();
    let body = bext_body(info);
    let mut src = fs::File::open(path)?;
    let cs = chunks(&mut src)?;
    if let Some(c) = cs.iter().find(|c| &c.id == b"bext" && c.len >= STAMPED) {
        drop(src);
        let mut f = fs::OpenOptions::new().write(true).open(path)?;
        f.seek(SeekFrom::Start(c.start))?;
        // The version, loudness and history after these stay as they are.
        f.write_all(&body[..STAMPED as usize])?;
        f.sync_all()?;
        return Ok(());
    }

    let tmp = path.with_extension("bwf.part");
    let result = copy_with_bext(&mut src, &cs, &body, &tmp);
    drop(src);
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// The bytes of `bext` a stamp writes: up to and with the time reference.
const STAMPED: u64 = 346;

/// Copy a file's chunks to `to` with a new `bext`, as RF64 if it's too big
/// for plain WAV's 32-bit sizes.
fn copy_with_bext(
    src: &mut fs::File,
    cs: &[Chunk],
    body: &[u8],
    to: &Path,
) -> Result<(), BwfError> {
    let on_disk = |len: u64| 8 + len + (len & 1);
    let kept = |c: &&Chunk| &c.id != b"bext" && &c.id != b"ds64";
    let data = cs.iter().find(|c| &c.id == b"data").map_or(0, |c| c.len);
    let mut total = 4
        + on_disk(body.len() as u64)
        + cs.iter().filter(kept).map(|c| on_disk(c.len)).sum::<u64>();
    let big = total >= IN_DS64 as u64;

    let mut out = io::BufWriter::with_capacity(1 << 20, fs::File::create(to)?);
    if big {
        total += on_disk(DS64_LEN);
        out.write_all(b"RF64")?;
        out.write_all(&IN_DS64.to_le_bytes())?;
        out.write_all(b"WAVE")?;
        out.write_all(&ds64(total, data, data / frame_bytes(src, cs)?))?;
    } else {
        out.write_all(b"RIFF")?;
        out.write_all(&(total as u32).to_le_bytes())?;
        out.write_all(b"WAVE")?;
    }
    let mut stamp = Some(body);
    for c in cs.iter().filter(kept) {
        if &c.id == b"data" {
            if let Some(b) = stamp.take() {
                put_chunk(&mut out, b"bext", b)?;
            }
        }
        let len32 = match u32::try_from(c.len) {
            _ if big && &c.id == b"data" => IN_DS64,
            Ok(n) if n != IN_DS64 => n,
            _ => return Err(BwfError::Malformed(c.start as usize)),
        };
        out.write_all(&c.id)?;
        out.write_all(&len32.to_le_bytes())?;
        src.seek(SeekFrom::Start(c.start))?;
        if io::copy(&mut (&mut *src).take(c.len), &mut out)? != c.len {
            return Err(BwfError::Malformed(c.start as usize));
        }
        if c.len & 1 == 1 {
            out.write_all(&[0])?;
        }
    }
    if let Some(b) = stamp {
        put_chunk(&mut out, b"bext", b)?;
    }
    let f = out.into_inner().map_err(|e| e.into_error())?;
    f.sync_all()?;
    Ok(())
}

fn put_chunk(out: &mut impl Write, id: &[u8; 4], body: &[u8]) -> io::Result<()> {
    out.write_all(id)?;
    out.write_all(&(body.len() as u32).to_le_bytes())?;
    out.write_all(body)?;
    if body.len() & 1 == 1 {
        out.write_all(&[0])?;
    }
    Ok(())
}

/// The bytes of one frame, from the file's `fmt ` chunk.
fn frame_bytes(src: &mut fs::File, cs: &[Chunk]) -> Result<u64, BwfError> {
    let Some(c) = cs.iter().find(|c| &c.id == b"fmt " && c.len >= 16) else {
        return Err(BwfError::Malformed(12));
    };
    let mut b = [0u8; 2];
    src.seek(SeekFrom::Start(c.start + 12))?;
    src.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b).max(1) as u64)
}

/// The body length of the `ds64` chunk written here (it has no table).
pub const DS64_LEN: u64 = 28;

/// A whole `ds64` chunk, header and all: the real sizes of an RF64 file.
pub fn ds64(riff: u64, data: u64, frames: u64) -> [u8; 36] {
    let mut b = [0u8; 36];
    b[0..4].copy_from_slice(b"ds64");
    b[4..8].copy_from_slice(&(DS64_LEN as u32).to_le_bytes());
    b[8..16].copy_from_slice(&riff.to_le_bytes());
    b[16..24].copy_from_slice(&data.to_le_bytes());
    b[24..32].copy_from_slice(&frames.to_le_bytes());
    b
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

    fn chunks_of(bytes: &[u8]) -> Result<Vec<Chunk>, BwfError> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.wav");
        fs::write(&p, bytes).unwrap();
        chunks(&mut fs::File::open(&p).unwrap())
    }

    fn data_of(bytes: &[u8]) -> Vec<u8> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.wav");
        fs::write(&p, bytes).unwrap();
        let c = chunks(&mut fs::File::open(&p).unwrap())
            .unwrap()
            .into_iter()
            .find(|c| &c.id == b"data")
            .unwrap();
        bytes[c.start as usize..(c.start + c.len) as usize].to_vec()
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
        let ids: Vec<_> = chunks_of(&after).unwrap().iter().map(|c| c.id).collect();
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
        let bexts = chunks(&mut fs::File::open(&p).unwrap())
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
        // RF64 with nothing in it is malformed, not a crash.
        fs::write(&p, b"RF64\0\0\0\0WAVE").unwrap();
        assert!(matches!(
            stamp_time_reference(&p, 1),
            Err(BwfError::Malformed(_))
        ));
    }

    /// An RF64 file of `data` bytes of sparse silence after two known frames.
    fn rf64(path: &Path, data: u64, with_bext: bool) {
        let mut f = fs::File::create(path).unwrap();
        f.write_all(b"RF64\xff\xff\xff\xffWAVE").unwrap();
        let bext = if with_bext { 610 } else { 0 };
        f.write_all(&ds64(4 + 36 + 24 + bext + 8 + data, data, data / 2))
            .unwrap();
        f.write_all(&wav(&[], false)[12..36]).unwrap();
        if with_bext {
            put_chunk(&mut f, b"bext", &bext_body(&BextInfo::default())).unwrap();
        }
        f.write_all(b"data\xff\xff\xff\xff").unwrap();
        f.write_all(&[1, 0, 2, 0]).unwrap();
        let at = f.stream_position().unwrap();
        f.set_len(at - 4 + data).unwrap();
    }

    #[test]
    fn a_take_past_four_gib_is_stamped_where_it_is() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("long.wav");
        let data = 5u64 << 30;
        rf64(&p, data, true); // sparse: no disk used
        let size = fs::metadata(&p).unwrap().len();
        let t = std::time::Instant::now();
        stamp_time_reference(&p, 77).unwrap();
        assert!(t.elapsed().as_secs() < 2, "it wasn't copied");
        assert_eq!(read_time_reference(&p).unwrap(), Some(77));
        assert_eq!(fs::metadata(&p).unwrap().len(), size);
        let cs = chunks(&mut fs::File::open(&p).unwrap()).unwrap();
        let c = cs.iter().find(|c| &c.id == b"data").unwrap();
        assert_eq!(c.len, data);
    }

    #[test]
    fn an_rf64_file_with_no_stamp_gets_one_and_keeps_its_audio() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("small.wav");
        rf64(&p, 4_000, false);
        stamp_time_reference(&p, 9).unwrap();
        assert_eq!(read_time_reference(&p).unwrap(), Some(9));
        let after = fs::read(&p).unwrap();
        // Small enough for plain WAV, so that's what the copy is.
        assert_eq!(&after[0..4], b"RIFF");
        let audio = data_of(&after);
        assert_eq!((audio.len(), &audio[..4]), (4_000, &[1u8, 0, 2, 0][..]));
    }

    #[test]
    fn stamping_in_place_keeps_what_another_program_wrote_after() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("v2.wav");
        let mut body = bext_body(&BextInfo::default());
        body[346] = 2; // version 2, with loudness and a history
        body[412] = 0x5a;
        body.extend_from_slice(b"A=PCM\r\n");
        let mut v = wav(&[], false)[..36].to_vec();
        put_chunk(&mut v, b"bext", &body).unwrap();
        v.extend_from_slice(&wav(&[7, 8], false)[36..]);
        let n = (v.len() - 8) as u32;
        v[4..8].copy_from_slice(&n.to_le_bytes());
        fs::write(&p, &v).unwrap();
        stamp_time_reference(&p, 123).unwrap();
        let after = fs::read(&p).unwrap();
        assert_eq!(after.len(), v.len());
        let differ: Vec<_> = (0..v.len()).filter(|&i| v[i] != after[i]).collect();
        let bext = 44;
        assert!(differ.iter().all(|i| (bext..bext + 346).contains(i)));
        assert_eq!(read_time_reference(&p).unwrap(), Some(123));
    }

    #[test]
    fn damaged_rf64_files_never_crash_the_stamp() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.wav");
        rf64(&p, 64, true);
        let good = fs::read(&p).unwrap();
        for cut in 0..good.len() {
            fs::write(&p, &good[..cut]).unwrap();
            let _ = stamp_time_reference(&p, 5);
        }
        let mut seed = 0x9E37_79B9u32;
        for _ in 0..2_000 {
            let mut b = good.clone();
            for _ in 0..3 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let i = seed as usize % b.len();
                b[i] = (seed >> 8) as u8;
            }
            fs::write(&p, &b).unwrap();
            let _ = stamp_time_reference(&p, 5);
            assert!(fs::metadata(&p).unwrap().len() <= good.len() as u64 + 700);
        }
    }
}
