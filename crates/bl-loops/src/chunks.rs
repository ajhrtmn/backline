//! Loop facts a maker wrote into the file: ACID's chunk in WAV, Apple
//! Loops' chunks in AIFF and CAF. The layouts match what JUCE reads.
//!
//! Every byte here is untrusted: sizes and counts are capped, a lying chunk
//! ends the walk, and only small chunks are ever read into memory.

use crate::{Facts, LoopKey, Source};
use bl_model::Key;
use std::io::{Read, Seek, SeekFrom};

/// Most chunks walked, and the most read of any one.
const MAX_CHUNKS: usize = 1024;
const MAX_CHUNK_READ: u64 = 16 * 1024;

/// Apple Loops' id for its facts in a CAF `uuid` chunk.
const APPLE_LOOPS: [u8; 16] = [
    0x29, 0x81, 0x92, 0x73, 0xB5, 0xBF, 0x4A, 0xEF, 0xB7, 0x8D, 0x62, 0xD1, 0xEF, 0x90, 0xBB, 0x2C,
];

/// Read what `r` says about itself. A file with nothing to say, or that
/// isn't WAV, AIFF or CAF, gives empty facts, never an error.
pub fn facts(r: &mut (impl Read + Seek)) -> Facts {
    read(r).unwrap_or_default()
}

fn read(r: &mut (impl Read + Seek)) -> Option<Facts> {
    let end = r.seek(SeekFrom::End(0)).ok()?;
    r.seek(SeekFrom::Start(0)).ok()?;
    let mut head = [0u8; 12];
    r.read_exact(&mut head).ok()?;
    let mut f = match (&head[..4], &head[8..12]) {
        (b"RIFF" | b"RF64" | b"BW64", b"WAVE") => walk(r, 12, end, Sizes::Little, wav_chunk),
        (b"FORM", b"AIFF" | b"AIFC") => walk(r, 12, end, Sizes::Big, aiff_chunk),
        (b"caff", _) => walk(r, 8, end, Sizes::Wide, caf_chunk),
        _ => return None,
    };
    f.tempo_from = f.tempo.map(|_| Source::File);
    f.key_from = f.key.map(|_| Source::File);
    Some(f)
}

/// How a format writes its chunk sizes.
#[derive(Clone, Copy)]
enum Sizes {
    /// 32-bit little-endian, padded to even (WAV).
    Little,
    /// 32-bit big-endian, padded to even (AIFF).
    Big,
    /// 64-bit big-endian, not padded; -1 is "to the end" (CAF).
    Wide,
}

fn walk(
    r: &mut (impl Read + Seek),
    start: u64,
    end: u64,
    sizes: Sizes,
    mut chunk: impl FnMut(&[u8; 4], &[u8], &mut Facts),
) -> Facts {
    let mut f = Facts::default();
    let mut at = start;
    for _ in 0..MAX_CHUNKS {
        if at >= end || r.seek(SeekFrom::Start(at)).is_err() {
            break;
        }
        let mut id = [0u8; 4];
        if r.read_exact(&mut id).is_err() {
            break;
        }
        let (size, head) = match sizes {
            Sizes::Little | Sizes::Big => {
                let mut b = [0u8; 4];
                if r.read_exact(&mut b).is_err() {
                    break;
                }
                let n = match sizes {
                    Sizes::Little => u32::from_le_bytes(b),
                    _ => u32::from_be_bytes(b),
                };
                (u64::from(n), 8)
            }
            Sizes::Wide => {
                let mut b = [0u8; 8];
                if r.read_exact(&mut b).is_err() {
                    break;
                }
                match u64::try_from(i64::from_be_bytes(b)) {
                    Ok(n) => (n, 12),
                    Err(_) => break, // the sound itself, to the end
                }
            }
        };
        let wanted = matches!(&id, b"acid" | b"basc" | b"cate" | b"uuid" | b"info");
        if wanted {
            let mut body = Vec::new();
            if r.by_ref()
                .take(size.min(MAX_CHUNK_READ))
                .read_to_end(&mut body)
                .is_ok()
            {
                chunk(&id, &body, &mut f);
            }
        }
        let pad = match sizes {
            Sizes::Wide => 0,
            _ => size & 1,
        };
        match at
            .checked_add(head)
            .and_then(|x| x.checked_add(size))
            .and_then(|x| x.checked_add(pad))
        {
            Some(next) => at = next,
            None => break,
        }
    }
    f
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn le16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn meter(num: u16, den: u16) -> Option<(u8, u8)> {
    let m = bl_model::Meter::new(u8::try_from(num).ok()?, u8::try_from(den).ok()?).ok()?;
    Some((m.beats, m.unit))
}

/// ACID: flags, root, two unknowns, beats, meter (denominator first), tempo.
fn wav_chunk(id: &[u8; 4], b: &[u8], f: &mut Facts) {
    if id != b"acid" || b.len() < 24 {
        return;
    }
    let flags = le32(b, 0).unwrap_or(0);
    f.one_shot = Some(flags & 0x01 != 0);
    if flags & 0x02 != 0 {
        f.key = le16(b, 4)
            .filter(|n| (1..=127).contains(n))
            .map(|n| LoopKey::new((n % 12) as u8, None));
    }
    if flags & 0x01 == 0 {
        f.beats = le32(b, 12).filter(|n| *n > 0);
        f.meter = le16(b, 18).zip(le16(b, 16)).and_then(|(n, d)| meter(n, d));
        f.tempo = b
            .get(20..24)
            .and_then(|x| x.try_into().ok())
            .map(|x| f64::from(f32::from_le_bytes(x)))
            .filter(|t| crate::sane_tempo(*t));
    }
}

fn aiff_chunk(id: &[u8; 4], b: &[u8], f: &mut Facts) {
    match id {
        b"basc" => {
            let one_shot = be16(b, 16) == Some(2);
            f.one_shot = Some(one_shot);
            if !one_shot {
                f.beats = be32(b, 4).filter(|n| *n > 0);
                f.meter = be16(b, 12).zip(be16(b, 14)).and_then(|(n, d)| meter(n, d));
            }
            let minor = match be16(b, 10) {
                Some(1) => Some(true),
                Some(2) => Some(false),
                _ => None,
            };
            f.key = be16(b, 8)
                .filter(|n| (1..=127).contains(n))
                .map(|n| LoopKey::new((n % 12) as u8, minor));
        }
        b"cate" => {
            // Fixed-size text fields; keep whatever reads as a word.
            for t in b.split(|c| *c == 0).filter(|t| t.len() >= 3) {
                if t[0].is_ascii_uppercase() && t.iter().all(|c| (0x20..0x7f).contains(c)) {
                    let t = String::from_utf8_lossy(t);
                    category(&t, f);
                }
            }
        }
        _ => {}
    }
}

/// CAF: name and value texts, in a list with a count.
fn caf_chunk(id: &[u8; 4], b: &[u8], f: &mut Facts) {
    let b = match id {
        b"uuid" if b.get(..16) == Some(&APPLE_LOOPS) => &b[16..],
        b"info" => b,
        _ => return,
    };
    let count = be32(b, 0).unwrap_or(0).min(256) as usize;
    let mut texts = b
        .get(4..)
        .unwrap_or_default()
        .split(|c| *c == 0)
        .map(|t| String::from_utf8_lossy(t).trim().to_owned());
    let mut tonic: Option<String> = None;
    let mut mode: Option<bool> = None;
    for _ in 0..count {
        let (Some(k), Some(v)) = (texts.next(), texts.next()) else {
            break;
        };
        match k.to_ascii_lowercase().as_str() {
            "tempo" => f.tempo = v.parse().ok().filter(|t| crate::sane_tempo(*t)).or(f.tempo),
            "beat count" => f.beats = v.parse().ok().filter(|n| *n > 0).or(f.beats),
            "time signature" => {
                if let Ok(m) = v.parse::<bl_model::Meter>() {
                    f.meter = Some((m.beats, m.unit));
                }
            }
            "key signature" => tonic = Some(v),
            "key type" => {
                mode = match v.to_ascii_lowercase().as_str() {
                    "minor" => Some(true),
                    "major" => Some(false),
                    _ => mode,
                }
            }
            "category" | "subcategory" | "genre" => category(&v, f),
            "descriptors" => v.split(',').for_each(|d| f.tag(d)),
            _ => {}
        }
    }
    if let Some(k) = tonic.and_then(|t| t.parse::<Key>().ok()) {
        // "Am" says its mode; a plain "A" leaves it to "key type".
        f.key = Some(LoopKey::new(k.tonic, k.minor.then_some(true).or(mode)));
    }
    if f.beats.is_some() || f.tempo.is_some() {
        f.one_shot = Some(false);
    }
}

fn category(name: &str, f: &mut Facts) {
    f.tag(name);
    let n = name.to_ascii_lowercase();
    f.drums |= [
        "drum",
        "percussion",
        "kick",
        "snare",
        "hi-hat",
        "cymbal",
        "shaker",
        "conga",
        "bongo",
        "tambourine",
    ]
    .iter()
    .any(|w| n.contains(w));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn wav(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        for (id, b) in chunks {
            v.extend(*id);
            v.extend((b.len() as u32).to_le_bytes());
            v.extend(b);
            v.resize(v.len() + b.len() % 2, 0);
        }
        v
    }
    fn aiff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut v = b"FORM\0\0\0\0AIFF".to_vec();
        for (id, b) in chunks {
            v.extend(*id);
            v.extend((b.len() as u32).to_be_bytes());
            v.extend(b);
            v.resize(v.len() + b.len() % 2, 0);
        }
        v
    }
    fn acid(flags: u32, root: u16, beats: u32, tempo: f32) -> Vec<u8> {
        let mut b = flags.to_le_bytes().to_vec();
        b.extend(root.to_le_bytes());
        b.extend([0; 6]);
        b.extend(beats.to_le_bytes());
        b.extend(4u16.to_le_bytes());
        b.extend(3u16.to_le_bytes());
        b.extend(tempo.to_le_bytes());
        b
    }
    fn basc(beats: u32, root: u16, key: u16, one_shot: u16) -> Vec<u8> {
        let mut b = 1u32.to_be_bytes().to_vec();
        b.extend(beats.to_be_bytes());
        for x in [root, key, 4, 4, one_shot] {
            b.extend(x.to_be_bytes());
        }
        b.extend([0; 66]);
        b
    }
    fn caf(uuid_texts: &[&str]) -> Vec<u8> {
        let mut b = APPLE_LOOPS.to_vec();
        b.extend((uuid_texts.len() as u32 / 2).to_be_bytes());
        for t in uuid_texts {
            b.extend(t.as_bytes());
            b.push(0);
        }
        let mut v = b"caff\0\x01\0\0".to_vec();
        v.extend(b"uuid");
        v.extend((b.len() as i64).to_be_bytes());
        v.extend(b);
        v.extend(b"data");
        v.extend((-1i64).to_be_bytes());
        v
    }

    #[test]
    fn acid_wavs_give_tempo_root_and_beats() {
        // An odd-sized chunk first: chunks sit on even bytes.
        let v = wav(&[(b"junk", vec![0; 3]), (b"acid", acid(0x02, 57, 12, 96.0))]);
        let f = facts(&mut Cursor::new(v));
        assert_eq!(
            (f.tempo, f.beats, f.meter),
            (Some(96.0), Some(12), Some((3, 4)))
        );
        assert_eq!(f.key, Some(LoopKey::new(9, None)));
        assert_eq!(
            (f.tempo_from, f.key_from),
            (Some(Source::File), Some(Source::File))
        );
        let f = facts(&mut Cursor::new(wav(&[(b"acid", acid(0x01, 0, 0, 120.0))])));
        assert_eq!((f.one_shot, f.tempo, f.key), (Some(true), None, None));
    }

    #[test]
    fn apple_loops_in_aiff_give_beats_key_and_tags() {
        let mut cate = vec![0u8; 4];
        for t in ["Bass", "Electric Bass", "Rock/Blues"] {
            let mut field = t.as_bytes().to_vec();
            field.resize(50, 0);
            cate.extend(field);
        }
        let v = aiff(&[(b"basc", basc(16, 52, 1, 1)), (b"cate", cate)]);
        let f = facts(&mut Cursor::new(v)).settled(8.0);
        assert_eq!((f.beats, f.tempo), (Some(16), Some(120.0)));
        assert_eq!(f.key.unwrap().to_string(), "E minor");
        assert_eq!(f.tags, ["Bass", "Electric Bass", "Rock/Blues"]);
        assert!(!f.drums);
        let f = facts(&mut Cursor::new(aiff(&[(b"basc", basc(0, 0, 3, 2))])));
        assert_eq!((f.one_shot, f.key), (Some(true), None));
    }

    #[test]
    fn apple_loops_in_caf_give_their_texts() {
        let v = caf(&[
            "tempo",
            "110",
            "beat count",
            "8",
            "time signature",
            "4/4",
            "key signature",
            "Bb",
            "key type",
            "minor",
            "category",
            "Drums",
            "descriptors",
            "Dry,Acoustic",
        ]);
        let f = facts(&mut Cursor::new(v));
        assert_eq!(
            (f.tempo, f.beats, f.one_shot),
            (Some(110.0), Some(8), Some(false))
        );
        assert_eq!(f.key.unwrap().to_string(), "Bb minor");
        assert!(f.drums);
        assert_eq!(f.tags, ["Drums", "Dry", "Acoustic"]);
    }

    #[test]
    fn a_lying_or_cut_off_chunk_ends_quietly() {
        let mut v = wav(&[(b"acid", acid(0, 0, 8, 120.0))]);
        v.extend(b"LIST\xff\xff\xff\xff");
        assert_eq!(facts(&mut Cursor::new(&v)).beats, Some(8));
        for cut in 0..v.len() {
            facts(&mut Cursor::new(&v[..cut]));
        }
        let mut c = b"caff\0\x01\0\0uuid".to_vec();
        c.extend(i64::MAX.to_be_bytes());
        assert_eq!(facts(&mut Cursor::new(c)), Facts::default());
        assert_eq!(
            facts(&mut Cursor::new(b"ID3 not a loop at all")),
            Facts::default()
        );
    }
}
