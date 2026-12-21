//! Real encoded files read back in time and in tune (ADR-0009).
//!
//! JUCE's demo project carries the same sounds as MP3 and as CAF; they are
//! read from the vendored copy when it is checked out. On a Mac, Apple's own
//! `afconvert` makes the formats Apple's loops come in.

use bl_assets::{decode, loops};
use proptest::prelude::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const LIMIT: u64 = 64 << 20;

/// Remembers the largest single request for memory, so a damaged file that
/// makes a decoder reserve gigabytes fails a test instead of ending the app
/// on a computer with less room.
struct Watch;
static LARGEST: AtomicUsize = AtomicUsize::new(0);
/// More than any file here could need at once.
const FAIR: usize = 64 << 20;

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LARGEST.fetch_max(l.size(), Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        LARGEST.fetch_max(l.size(), Ordering::Relaxed);
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        LARGEST.fetch_max(size, Ordering::Relaxed);
        unsafe { System.realloc(p, l, size) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

/// A CAF header can claim billions of frames in each packet, and a decoder
/// that believed it would take the whole app down (found by the test below).
#[test]
fn a_header_claiming_giant_packets_is_refused_before_memory_is_reserved() {
    let d = tempfile::tempdir().unwrap();
    for frames in [0xBB00_0040_u32, u32::MAX, 65_537] {
        let mut b = b"caff\0\x01\0\0desc".to_vec();
        b.extend(32u64.to_be_bytes());
        b.extend(44_100f64.to_be_bytes());
        b.extend(b"ima4");
        // Flags, bytes per packet, frames per packet, channels, bits.
        for v in [0, 34, frames, 1, 0] {
            b.extend(v.to_be_bytes());
        }
        b.extend(b"data");
        b.extend((4u64 + 340).to_be_bytes());
        b.extend([0; 344]);
        let p = d.path().join("x.caf");
        std::fs::write(&p, &b).unwrap();
        assert_eq!(decode::head(&p).unwrap_err(), "its header is damaged");
        assert!(LARGEST.load(Ordering::Relaxed) < FAIR);
    }
}

/// How far `b` lags `a` (samples) where they match best, and how well (0-1).
fn lag(a: &[f32], b: &[f32], most: i64) -> (i64, f64) {
    let from = most as usize;
    let n = (a.len().min(b.len()) - 2 * from).min(48_000);
    let at = |v: &[f32], i: i64| f64::from(v[i as usize]);
    let mut best = (0, -1.0);
    for l in -most..=most {
        let (mut xy, mut xx, mut yy) = (0.0, 1e-12, 1e-12);
        for i in 0..n as i64 {
            let (x, y) = (at(a, from as i64 + i), at(b, from as i64 + i + l));
            xy += x * y;
            xx += x * x;
            yy += y * y;
        }
        let r = xy / (xx * yy).sqrt();
        if r > best.1 {
            best = (l, r);
        }
    }
    best
}

fn sounds() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../third_party/tracktion_engine/modules/juce/extras/AudioPluginHost/Builds/Android/app/src/main/assets/Notifications/sounds",
    )
}

#[test]
fn the_same_sound_as_mp3_and_as_caf_reads_the_same() {
    let dir = sounds();
    if !dir.is_dir() {
        eprintln!("skipped: the JUCE checkout isn't here");
        return;
    }
    for name in [
        "demonstrative",
        "isntit",
        "jinglebellssms",
        "served",
        "solemn",
    ] {
        let mp3 = decode::read(&dir.join(format!("{name}.mp3")), None, LIMIT).unwrap();
        let caf = decode::read(&dir.join(format!("{name}.caf")), None, LIMIT).unwrap();
        assert!(mp3.whole && caf.whole);
        assert_eq!(mp3.rate, caf.rate, "{name}");
        let (l, r) = lag(&caf.mono(), &mp3.mono(), 1_500);
        let (a, b) = (caf.frames() as i64, mp3.frames() as i64);
        println!("{name}: caf {a}, mp3 {b} frames; mp3 lags {l}, match {r:.4}");
        assert_eq!(l, 0, "{name}: the MP3 starts {l} samples late");
        assert!(r > 0.99, "{name}: match {r}");
        assert!((a - b).abs() < 2_304, "{name}: {a} and {b} frames");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn what_apple_encodes_starts_and_ends_where_the_original_does() {
    use std::process::Command;
    let d = tempfile::tempdir().unwrap();
    let wav = d.path().join("loop.wav");
    let rate = 44_100u32;
    let frames = 88_200usize;
    let mut w = hound::WavWriter::create(
        &wav,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    // A rising tone: it matches itself in one place only.
    for i in 0..frames {
        let t = i as f64 / f64::from(rate);
        let v = (std::f64::consts::TAU * (200.0 * t + 300.0 * t * t)).sin() * 0.4;
        w.write_sample((v * 32_767.0) as i16).unwrap();
        w.write_sample((v * 16_000.0) as i16).unwrap();
    }
    w.finalize().unwrap();
    let original = decode::read(&wav, None, LIMIT).unwrap();
    for (file, args, match_at_least) in [
        ("alac.caf", &["-f", "caff", "-d", "alac"][..], 0.999_99),
        ("aac.caf", &["-f", "caff", "-d", "aac"][..], 0.99),
        ("alac.m4a", &["-f", "m4af", "-d", "alac"][..], 0.999_99),
        ("aac.m4a", &["-f", "m4af", "-d", "aac"][..], 0.99),
        ("pcm.aiff", &["-f", "AIFF", "-d", "BEI16"][..], 0.999_99),
        ("pcm.aifc", &["-f", "AIFC", "-d", "BEI24"][..], 0.999_99),
    ] {
        let out = d.path().join(file);
        let run = Command::new("afconvert")
            .args(args)
            .arg(&wav)
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{file}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let got = decode::read(&out, None, LIMIT).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!((got.rate, got.channels), (rate, 2), "{file}");
        assert_eq!(got.frames(), frames, "{file}: its length");
        let (l, r) = lag(&original.mono(), &got.mono(), 3_000);
        assert_eq!(l, 0, "{file}: starts {l} samples late (match {r})");
        assert!(r >= match_at_least, "{file}: match {r}");
    }
}

/// Files of every kind to damage: JUCE's MP3 and CAF where they are, and
/// the first bytes of the rest, so each reader gets past its front door.
fn seeds() -> &'static [(&'static str, Vec<u8>)] {
    static SEEDS: std::sync::OnceLock<Vec<(&'static str, Vec<u8>)>> = std::sync::OnceLock::new();
    SEEDS.get_or_init(|| {
        let mut all = vec![
            ("flac", {
                // STREAMINFO: 4096-sample blocks, 44.1 kHz, stereo, 16 bits.
                let mut v = b"fLaC\x80\x00\x00\x22\x10\x00\x10\x00".to_vec();
                v.extend([0; 6]);
                v.extend([0x0a, 0xc4, 0x42, 0xf0, 0, 0, 0x10, 0]);
                v.extend([0; 16]);
                v.extend([0xff, 0xf8, 0xc9, 0x18, 0, 0xc2]);
                v.extend((0..600u32).map(|i| (i * 37) as u8));
                v
            }),
            ("ogg", {
                let mut v = b"OggS\x00\x02".to_vec();
                v.extend([0; 8]);
                v.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 30]);
                v.extend(b"\x01vorbis\x00\x00\x00\x00\x02\x44\xac\x00\x00");
                v.extend([0; 12]);
                v.extend([0xb8, 1]);
                v
            }),
            ("m4a", {
                let mut v = b"\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00M4A mp42".to_vec();
                v.extend(b"\x00\x00\x00\x80moov\x00\x00\x00\x6cmvhd");
                v.extend([0; 108]);
                v
            }),
            ("aif", {
                let mut v = b"FORM\x00\x00\x01\x2eAIFFCOMM\x00\x00\x00\x12".to_vec();
                v.extend([
                    0, 1, 0, 0, 0, 120, 0, 16, 0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0,
                ]);
                v.extend(b"SSND\x00\x00\x00\xf8\x00\x00\x00\x00\x00\x00\x00\x00");
                v.extend((0..240u32).map(|i| (i * 11) as u8));
                v
            }),
        ];
        for ext in ["mp3", "caf"] {
            if let Ok(mut b) = std::fs::read(sounds().join(format!("served.{ext}"))) {
                b.truncate(24_000);
                all.push((ext, b));
            }
        }
        all
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// A damaged file of any kind, or one lying about its own size, gives an
    /// error or some audio: no panic, no hang, never more than was asked for.
    #[test]
    fn damaged_files_of_every_kind_never_crash_the_reader(
        which in any::<prop::sample::Index>(),
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..12),
        front in proptest::collection::vec((0usize..96, any::<u8>()), 0..4),
        cut in any::<prop::sample::Index>(),
        whole in any::<bool>(),
    ) {
        let (ext, seed) = which.get(seeds());
        let mut b = seed.clone();
        for (at, v) in flips {
            let i = at.index(b.len());
            b[i] = v;
        }
        for (i, v) in front {
            if let Some(x) = b.get_mut(i) {
                *x = v;
            }
        }
        if !whole {
            b.truncate(cut.index(b.len()));
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(format!("x.{ext}"));
        std::fs::write(&p, &b).unwrap();
        let most = 1u64 << 20;
        let _ = decode::head(&p);
        if let Ok(a) = decode::read(&p, Some(100_000), most) {
            prop_assert!(a.samples.len() as u64 <= most);
            prop_assert!(a.frames() <= 100_000);
            prop_assert!(a.rate > 0 && a.channels > 0);
        }
        let _ = loops::listen(&p);
        let most = LARGEST.load(Ordering::Relaxed);
        prop_assert!(most < FAIR, "{} asked for {} bytes at once", ext, most);
    }
}
