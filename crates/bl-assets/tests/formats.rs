//! Real encoded files read back in time and in tune (ADR-0009).
//!
//! JUCE's demo project carries the same sounds as MP3 and as CAF; they are
//! read from the vendored copy when it is checked out. On a Mac, Apple's own
//! `afconvert` makes the formats Apple's loops come in.

use bl_assets::decode;
use std::path::{Path, PathBuf};

const LIMIT: u64 = 64 << 20;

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
