//! Compare our own engine with renders of Tracktion's that were kept
//! (`BL_KEEP`, tests/cpp/OurEngine.cpp), without either of them running:
//!
//!     BL_KEEP=/tmp/songs scripts/any-song.sh "as Tracktion does" 300
//!     cargo run --release -p bl-project --example nulls /tmp/songs [seed …]
//!
//! Prints those that are -120 dB apart or more, and how long ours took. With
//! seeds it says where they part; `BL_BLOCK` sets the block size.

use bl_engine::{Alone, Render};
use bl_project::{sounds::SongSounds, ProjectBundle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

struct Heard {
    seed: usize,
    off: f32,
    at: usize,
    frames: usize,
    ms: f64,
    peak: f32,
}

fn ours(dir: &Path, block: usize) -> Result<(Vec<f32>, f64), String> {
    let (b, _) = ProjectBundle::open(dir.join("Song.backline"), None).map_err(|e| e.to_string())?;
    let begun = Instant::now();
    let song = b.engine_song();
    let mut sounds = SongSounds::of(&b);
    let mut render = match block {
        0 => Render::new(&song, &mut sounds),
        n => Render::in_blocks(&song, &mut sounds, n),
    };
    let mut out = Vec::new();
    while let Some([l, r]) = render.next(&mut sounds, &Alone)? {
        out.extend(l.iter().zip(r).flat_map(|(l, r)| [*l, *r]));
    }
    let ms = begun.elapsed().as_secs_f64() * 1e3;
    b.abandon();
    Ok((out, ms))
}

fn compare(dir: &Path, seed: usize, block: usize, tell: bool) -> Result<Heard, String> {
    let bytes = std::fs::read(dir.join("theirs.f32")).map_err(|e| e.to_string())?;
    let theirs: Vec<f32> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let (ours, ms) = ours(dir, block)?;
    let get = |x: &[f32], i: usize| x.get(i).copied().unwrap_or(0.0);
    let mut h = Heard {
        seed,
        off: 0.0,
        at: 0,
        frames: theirs.len().max(ours.len()) / 2,
        ms,
        peak: theirs.iter().fold(0.0, |m, x| m.max(x.abs())),
    };
    let mut told = 0;
    for i in 0..theirs.len().max(ours.len()) {
        let (a, b) = (get(&theirs, i), get(&ours, i));
        let off = (a - b).abs();
        if off > h.off {
            (h.off, h.at) = (off, i / 2);
        }
        if tell && off >= 1e-6 && told < 12 {
            told += 1;
            println!(
                "    at {} side {}: theirs {a:e}, ours {b:e}, off {:.1} dB",
                i / 2,
                i % 2,
                db(off)
            );
        }
    }
    Ok(h)
}

fn db(x: f32) -> f64 {
    20.0 * f64::from(x.max(1e-10)).log10()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().expect("a folder of kept songs"));
    let only: Vec<usize> = args.filter_map(|a| a.parse().ok()).collect();
    let block = std::env::var("BL_BLOCK").ok().and_then(|b| b.parse().ok());
    let block = block.unwrap_or(0);
    let names = std::fs::read_dir(&root).expect("that folder");
    let names = names
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok());
    let mut seeds: Vec<usize> = names.collect();
    seeds.retain(|s| only.is_empty() || only.contains(s));
    seeds.sort_unstable();
    let (next, all) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..if only.is_empty() { 6 } else { 1 } {
            s.spawn(|| {
                while let Some(&seed) = seeds.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let dir = root.join(seed.to_string());
                    match compare(&dir, seed, block, !only.is_empty()) {
                        Ok(h) => all.lock().unwrap().push(h),
                        Err(e) => println!("  {seed}: {e}"),
                    }
                }
            });
        }
    });
    let mut all = all.into_inner().unwrap();
    all.sort_by_key(|h| h.seed);
    let wrong: Vec<&Heard> = all.iter().filter(|h| h.off >= 1e-6).collect();
    for h in wrong.iter().take(25) {
        println!(
            "  {}: {:.1} dB apart at {} of {}, peak {:.1} dB",
            h.seed,
            db(h.off),
            h.at,
            h.frames,
            db(h.peak)
        );
    }
    let worst = all.iter().map(|h| h.off).fold(0.0, f32::max);
    let silent = all.iter().filter(|h| h.peak < 1e-4).count();
    println!(
        "{} songs ({silent} silent), {:.0} s of sound; the worst {:.1} dB apart, {} wrong; ours took {:.0} ms",
        all.len(),
        all.iter().map(|h| h.frames).sum::<usize>() as f64 / 48_000.0,
        db(worst),
        wrong.len(),
        all.iter().map(|h| h.ms).sum::<f64>(),
    );
}
