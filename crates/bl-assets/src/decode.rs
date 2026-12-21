//! Reading any audio file Backline understands into memory (ADR-0009):
//! WAV, AIFF, CAF, FLAC, MP3, AAC (M4A) and OGG, through Symphonia, which
//! only this file knows about.
//!
//! The file is not trusted: what its header claims is checked before anything
//! is reserved, the amount read is capped, damaged packets are skipped (and
//! counted), and a panic inside a decoder comes back as an error. Runs off
//! the audio thread.

use std::fs::File;
use std::path::Path;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_MP3, CODEC_ID_VORBIS};
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// File name endings Backline offers to open, lower case.
pub const EXTENSIONS: [&str; 13] = [
    "wav", "wave", "bwf", "rf64", "aif", "aiff", "aifc", "caf", "flac", "mp3", "m4a", "ogg", "oga",
];

pub const MAX_CHANNELS: usize = 64;
pub const MIN_RATE: u32 = 1_000;
pub const MAX_RATE: u32 = 768_000;
/// Decoders reserve room for one packet up front, as large as the header
/// claims. No real format goes past this (FLAC and ALAC come closest).
const MAX_PACKET_FRAMES: u64 = 65_536;
/// Every MP3 decoder starts this many frames late. Files that say how much
/// padding they have are trimmed by Symphonia; the rest need this.
const MP3_DECODER_DELAY: usize = 529;
/// Damaged packets skipped before a file is given up on.
const MAX_BAD_PACKETS: usize = 64;

/// Whether a file's name says it is audio Backline can read.
pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// What a file's header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub rate: u32,
    pub channels: u16,
    /// Playable frames, when the header knows. A damaged file can lie:
    /// `read` has the last word.
    pub frames: Option<u64>,
    /// Bits per sample, for formats that have them.
    pub bits: Option<u32>,
}

/// Decoded audio: interleaved, -1..1, always finite.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
    /// False when `max_frames` cut it short.
    pub whole: bool,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    /// All channels averaged into one: what analysis listens to.
    pub fn mono(&self) -> Vec<f32> {
        let ch = usize::from(self.channels.max(1));
        self.samples
            .chunks_exact(ch)
            .map(|f| f.iter().sum::<f32>() / ch as f32)
            .collect()
    }
}

struct Open {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    head: Head,
    /// Frames the encoder added in front (AAC and MP3 do).
    delay: u64,
    /// Whether the file says what it added.
    says_delay: bool,
}

fn open(path: &Path) -> Result<Open, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("not a file".into());
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| match e {
            Error::Unsupported(_) | Error::IoError(_) => {
                "not an audio file Backline can read".to_string()
            }
            e => e.to_string(),
        })?;
    let (track, mut head, mut delay, says_delay, decoder) = {
        let t = format
            .default_track(TrackType::Audio)
            .ok_or("there's no audio in it")?;
        let p = t
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or("its audio format isn't known")?;
        let rate = p.sample_rate.ok_or("it doesn't say its sample rate")?;
        if !(MIN_RATE..=MAX_RATE).contains(&rate) {
            return Err(format!("Backline can't use a sample rate of {rate} Hz"));
        }
        // Some formats only say in the first packet: 0 until then.
        let channels = p.channels.as_ref().map_or(0, |c| c.count());
        if channels > MAX_CHANNELS {
            return Err(format!("Backline can't use {channels} channels"));
        }
        if p.max_frames_per_packet
            .is_some_and(|f| f > MAX_PACKET_FRAMES)
        {
            return Err("its header is damaged".into());
        }
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(p, &AudioDecoderOptions::default())
            .map_err(|e| match e {
                Error::Unsupported(_) => "its compression isn't one Backline can read".to_string(),
                e => e.to_string(),
            })?;
        let head = Head {
            rate,
            channels: channels as u16,
            frames: t.num_frames,
            bits: p.bits_per_sample,
        };
        (
            t.id,
            head,
            u64::from(t.delay.unwrap_or(0)),
            t.delay.is_some(),
            decoder,
        )
    };
    if let Some((d, valid)) = itunes_gapless(format.as_mut()) {
        (delay, head.frames) = (d, Some(valid));
    }
    Ok(Open {
        format,
        decoder,
        track,
        head,
        delay,
        says_delay,
    })
}

/// The encoder's padding as iTunes and Logic write it in M4A files: a text
/// tag of hex numbers, "0 delay padding frames ...".
fn itunes_gapless(format: &mut dyn FormatReader) -> Option<(u64, u64)> {
    let mut meta = format.metadata();
    let rev = meta.skip_to_latest()?;
    let text = rev
        .media
        .tags
        .iter()
        .find(|t| t.raw.key.contains("iTunSMPB"))
        .map(|t| t.raw.value.to_string())?;
    smpb(&text)
}

fn smpb(text: &str) -> Option<(u64, u64)> {
    let mut n = text
        .split_ascii_whitespace()
        .map(|w| u64::from_str_radix(w, 16).ok());
    let _zero = n.next()??;
    let delay = n.next()??;
    let _padding = n.next()??;
    let valid = n.next()??;
    // A real encoder adds a packet or two; anything more is damage.
    (delay <= 16_384 && valid > 0).then_some((delay, valid))
}

/// Read a file's header.
pub fn head(path: &Path) -> Result<Head, String> {
    guarded(|| open(path).map(|o| o.head))
}

/// Read a file's audio, at most `max_frames` of it. More than `max_samples`
/// in total (frames x channels) is refused rather than reserved.
pub fn read(path: &Path, max_frames: Option<u64>, max_samples: u64) -> Result<Audio, String> {
    guarded(|| read_open(open(path)?, max_frames, max_samples))
}

fn read_open(mut o: Open, max_frames: Option<u64>, max_samples: u64) -> Result<Audio, String> {
    const TOO_LONG: &str = "it's too long to hold in memory";
    let late = if codec(&o) == CODEC_ID_MP3 && !o.says_delay {
        MP3_DECODER_DELAY
    } else {
        0
    };
    let wanted = max_frames.map(|m| m.saturating_add(o.delay + late as u64));
    if let (Some(f), None) = (o.head.frames, max_frames) {
        if f.saturating_mul(u64::from(o.head.channels.max(1))) > max_samples {
            return Err(TOO_LONG.into());
        }
    }
    let mut samples: Vec<f32> = Vec::new();
    let mut block: Vec<f32> = Vec::new();
    let mut channels = 0usize;
    let mut whole = true;
    let mut bad = 0usize;
    loop {
        let packet = match o.format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // A file cut off half way still has its first half.
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) if !samples.is_empty() => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id != o.track {
            continue;
        }
        let audio = match o.decoder.decode(&packet) {
            Ok(a) => a,
            Err(Error::DecodeError(_) | Error::IoError(_)) if bad < MAX_BAD_PACKETS => {
                bad += 1;
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let ch = audio.num_planes();
        if audio.frames() == 0 || ch == 0 {
            continue;
        }
        if channels == 0 {
            if ch > MAX_CHANNELS {
                return Err(format!("Backline can't use {ch} channels"));
            }
            channels = ch;
        }
        if ch != channels || audio.spec().rate() != o.head.rate {
            return Err("its sample rate or channels change half way".into());
        }
        audio.copy_to_vec_interleaved(&mut block);
        samples.extend(block.iter().map(|s| if s.is_finite() { *s } else { 0.0 }));
        if samples.len() as u64 > max_samples {
            return Err(TOO_LONG.into());
        }
        if wanted.is_some_and(|w| (samples.len() / channels) as u64 >= w) {
            whole = false;
            break;
        }
    }
    if channels == 0 {
        if bad > 0 {
            return Err("its audio is damaged".into());
        }
        channels = usize::from(o.head.channels.max(1));
    }
    samples.drain(..(late * channels).min(samples.len()));
    // Some decoders leave the encoder's padding in. If there are more frames
    // than the file says are playable, the extra ones are that padding.
    let got = (samples.len() / channels) as u64;
    let untrimmed = o
        .head
        .frames
        .is_some_and(|f| got >= f.saturating_add(o.delay));
    if o.delay > 0 && (untrimmed || !whole) && got > o.delay && !trims_itself(&o) {
        samples.drain(..o.delay as usize * channels);
    }
    let keep = [o.head.frames.filter(|_| untrimmed), max_frames]
        .into_iter()
        .flatten()
        .min();
    if let Some(f) = keep {
        let n = (f as usize).saturating_mul(channels);
        if n < samples.len() {
            samples.truncate(n);
        }
    }
    Ok(Audio {
        rate: o.head.rate,
        channels: channels as u16,
        samples,
        whole,
    })
}

/// Symphonia's MP3 and Vorbis decoders drop the padding themselves.
fn trims_itself(o: &Open) -> bool {
    matches!(codec(o), CODEC_ID_MP3 | CODEC_ID_VORBIS)
}

fn codec(o: &Open) -> AudioCodecId {
    o.decoder.codec_params().codec
}

/// Run `f`, turning a panic inside a decoder into an error.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("it's damaged in a way the decoder couldn't handle".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mono 16-bit AIFF.
    pub fn aiff(rate: u32, data: &[i16]) -> Vec<u8> {
        let mut comm = Vec::new();
        comm.extend(1u16.to_be_bytes());
        comm.extend((data.len() as u32).to_be_bytes());
        comm.extend(16u16.to_be_bytes());
        // 80-bit float rate.
        let shift = rate.leading_zeros();
        comm.extend((16383u16 + 31 - shift as u16).to_be_bytes());
        comm.extend((u64::from(rate << shift) << 32).to_be_bytes());
        let mut ssnd = vec![0u8; 8];
        ssnd.extend(data.iter().flat_map(|s| s.to_be_bytes()));
        let mut body = b"AIFF".to_vec();
        for (id, c) in [(b"COMM", comm), (b"SSND", ssnd)] {
            body.extend(id);
            body.extend((c.len() as u32).to_be_bytes());
            body.extend(&c);
            if c.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut out = b"FORM".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    fn ramp(n: usize) -> Vec<i16> {
        (0..n).map(|i| (i % 2_000) as i16 * 16 - 16_000).collect()
    }

    #[test]
    fn an_aiff_reads_back_sample_for_sample() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Loop.aif");
        let data = ramp(30_000);
        std::fs::write(&p, aiff(44_100, &data)).unwrap();
        let h = head(&p).unwrap();
        assert_eq!((h.rate, h.channels, h.frames), (44_100, 1, Some(30_000)));
        let a = read(&p, None, 1 << 20).unwrap();
        assert!(a.whole);
        assert_eq!(a.frames(), 30_000);
        for (got, want) in a.samples.iter().zip(&data) {
            assert!((got - f32::from(*want) / 32_768.0).abs() < 1e-6);
        }
    }

    #[test]
    fn an_uncompressed_caf_reads_whole() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Loop.caf");
        let data = ramp(5_000);
        let mut f = b"caff\0\x01\0\0desc".to_vec();
        f.extend(32u64.to_be_bytes());
        f.extend(48_000f64.to_be_bytes());
        f.extend(b"lpcm");
        for v in [0u32, 2, 1, 1, 16] {
            f.extend(v.to_be_bytes());
        }
        f.extend(b"data");
        f.extend((4 + data.len() as u64 * 2).to_be_bytes());
        f.extend([0; 4]);
        f.extend(data.iter().flat_map(|s| s.to_be_bytes()));
        std::fs::write(&p, f).unwrap();
        let a = read(&p, None, 1 << 20).unwrap();
        assert_eq!((a.rate, a.frames()), (48_000, 5_000));
        assert!((a.samples[1] - f32::from(data[1]) / 32_768.0).abs() < 1e-6);
    }

    #[test]
    fn reading_stops_where_it_is_told_and_refuses_what_is_too_long() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Loop.aiff");
        std::fs::write(&p, aiff(48_000, &ramp(30_000))).unwrap();
        let a = read(&p, Some(1_000), 1 << 20).unwrap();
        assert_eq!((a.frames(), a.whole), (1_000, false));
        assert!(read(&p, None, 10_000).unwrap_err().contains("too long"));
    }

    #[test]
    fn a_file_cut_short_gives_what_is_there_and_junk_gives_an_error() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Loop.aiff");
        let mut f = aiff(48_000, &ramp(30_000));
        f.truncate(20_000);
        std::fs::write(&p, &f).unwrap();
        if let Ok(a) = read(&p, None, 1 << 20) {
            assert!(a.frames() < 10_000);
        }
        for (name, junk) in [
            ("empty.wav", &b""[..]),
            ("text.mp3", b"this is not music"),
            ("short.caf", b"caff\0\x01\0\0desc"),
            ("flac.flac", b"fLaC\0\0\0\x22"),
        ] {
            let p = d.path().join(name);
            std::fs::write(&p, junk).unwrap();
            assert!(read(&p, None, 1 << 20).is_err(), "{name}");
        }
        assert!(read(d.path(), None, 1 << 20).is_err(), "a folder");
        assert!(head(&d.path().join("missing.wav")).is_err());
    }

    #[test]
    fn the_itunes_padding_tag_is_read_and_a_silly_one_ignored() {
        let t = " 00000000 00000840 000001CA 00000000003F31F6 00000000";
        assert_eq!(smpb(t), Some((0x840, 0x3F31F6)));
        for bad in ["", "0 zz", "0 1 2", "0 FFFFFFFF 0 10", "0 840 0 0"] {
            assert_eq!(smpb(bad), None, "{bad}");
        }
    }

    #[test]
    fn mono_is_the_average_of_the_channels() {
        let a = Audio {
            rate: 48_000,
            channels: 2,
            samples: vec![1.0, 0.0, -0.5, 0.5],
            whole: true,
        };
        assert_eq!(a.mono(), [0.5, 0.0]);
    }

    #[test]
    fn only_audio_file_names_count_as_audio() {
        assert!(is_audio(Path::new("a/Loop.AIFF")));
        assert!(is_audio(Path::new("x.caf")));
        for no in ["x.txt", "wav", "x.wav.part", ".mp3"] {
            assert!(!is_audio(Path::new(no)), "{no}");
        }
    }
}
