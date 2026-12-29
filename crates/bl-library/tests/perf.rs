//! M5's exit test, the search half: a library of 20,000 files answers any
//! search in under 200 ms. The files are real ones on disk, found by a scan.
//!
//!     cargo test --release -p bl-library --test perf -- --ignored --nocapture --test-threads=1

use bl_commands::library::{SoundLibrary, SoundQuery};
use bl_library::Library;
use bl_loops::{LoopKey, Song};
use std::time::{Duration, Instant};

const FILES: usize = 20_000;
/// The exit test's limit is 200; the browser searches on every key press, so
/// it should be far below. Times `BL_PERF_SLACK`, but never over 200.
const SEARCH_MS: f64 = 50.0;

fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

/// The time all but the two slowest took, and the slowest.
fn steady(ms: &mut [f64]) -> (f64, f64) {
    ms.sort_by(f64::total_cmp);
    (ms[ms.len() - 3], ms[ms.len() - 1])
}

/// The quickest of three rounds with a wait between them, if each was over
/// the limit.
fn slow_each_time(
    limit: f64,
    mut round: impl FnMut() -> f64,
    mut wait: impl FnMut(),
) -> Option<f64> {
    let mut best = f64::INFINITY;
    for n in 0..3 {
        if n > 0 {
            wait();
        }
        best = best.min(round());
        if best < limit {
            return None;
        }
    }
    Some(best)
}

#[test]
fn a_lone_stall_passes_and_a_slow_search_does_not() {
    let mut stall = [10.0; 20];
    stall[7] = 230.7;
    assert_eq!(steady(&mut stall), (10.0, 230.7));
    assert_eq!(steady(&mut [120.0; 20]).0, 120.0);
    let mut often = [10.0; 20];
    often[..3].fill(150.0);
    assert_eq!(steady(&mut often).0, 150.0);

    // A machine that stalls for seconds, and a search that is that slow.
    let rounds = |ms: &[f64]| {
        let (mut ms, mut waits) = (ms.iter().copied(), 0);
        let slow = slow_each_time(200.0, || ms.next().unwrap(), || waits += 1);
        (slow, waits)
    };
    assert_eq!(rounds(&[25.3]), (None, 0), "nobody waits for a quick one");
    assert_eq!(rounds(&[374.6, 25.3]), (None, 1));
    assert_eq!(rounds(&[374.6, 210.0, 380.0]), (Some(210.0), 2));
}

#[test]
#[ignore = "run in release mode"]
fn twenty_thousand_files_are_searched_as_you_type() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Sounds");
    // A tenth of a second of quiet 8 kHz audio, named like real packs.
    let mut wav = Vec::new();
    {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8_000,
            bits_per_sample: 8,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::new(std::io::Cursor::new(&mut wav), spec).unwrap();
        (0..800).for_each(|i| w.write_sample((i % 9) as i8).unwrap());
        w.finalize().unwrap();
    }
    let kinds = [
        "Bass", "Keys", "Guitar", "Beat", "Pad", "Vocal", "Shaker", "Strings",
    ];
    let moods = [
        "Dusty", "Bright", "Wide", "Lonely", "Golden", "Slow", "Broken",
    ];
    let keys = ["Am", "C", "F#m", "Eb", "Gm", "D", "Bbm", "E"];
    for dir in 0..200 {
        std::fs::create_dir_all(root.join(format!("Pack {}/{}", dir / 8, kinds[dir % 8]))).unwrap();
    }
    for i in 0..FILES {
        let dir = i % 200;
        let name = format!(
            "{} {} {i:05}_{}_{}.wav",
            moods[i % 7],
            kinds[dir % 8],
            60 + i % 120,
            keys[(i / 7) % 8]
        );
        // One byte apart, so no two are the same file.
        let n = wav.len();
        wav[n - 4..].copy_from_slice(&(i as u32).to_le_bytes());
        std::fs::write(
            root.join(format!("Pack {}/{}/{name}", dir / 8, kinds[dir % 8])),
            &wav,
        )
        .unwrap();
    }

    let app = d.path().join("App");
    let mut l = Library::open(&app, &[]).unwrap();
    let t = Instant::now();
    l.add_folder(root.to_str().unwrap()).unwrap();
    assert!(l.settle(Duration::from_secs(300)));
    println!("first look at {FILES} files: {:.1?}", t.elapsed());
    assert_eq!(l.state().sounds, FILES);

    let song = Song {
        tempo: 120.0,
        key: "A minor".parse().ok(),
    };
    let text = |t: &str| SoundQuery {
        text: t.into(),
        limit: 100,
        ..SoundQuery::default()
    };
    let searches = [
        ("everything", text("")),
        ("one letter", text("b")),
        ("three words", text("golden bass pack")),
        ("nothing matches", text("zither quartet")),
        (
            "the last page",
            SoundQuery {
                offset: FILES - 100,
                ..text("")
            },
        ),
        (
            "what fits the song",
            SoundQuery {
                fits: Some(song),
                ..text("")
            },
        ),
        (
            "every filter at once",
            SoundQuery {
                fits: Some(song),
                loops: Some(true),
                tempo: Some((90.0, 150.0)),
                key: Some(LoopKey::new(9, Some(true))),
                folder: root.to_str().map(str::to_owned),
                ..text("b")
            },
        ),
    ];
    let limit = (SEARCH_MS * slack()).min(200.0);
    for (what, q) in searches {
        // Twenty of the same. A machine doing something else stalls one now
        // and then (123.8 ms on a CI Mac, 13.2 ms on its next run), so the
        // two slowest are let go; a search that's slow each time, or even
        // one time in six, still fails. One that stalls for seconds slows all
        // twenty (374.6 ms on an Intel CI Mac, 25.3 ms by the same program the
        // run before), so slow is only what's slow again after a while.
        let mut total = 0;
        let mut round = || {
            let mut ms: Vec<f64> = (0..20)
                .map(|_| {
                    let t = Instant::now();
                    total = l.search(&q).unwrap().total;
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            let (steady, worst) = steady(&mut ms);
            println!(
                "{what}: {steady:.1} ms but for two, {worst:.1} ms at worst (limit {limit:.0} ms)"
            );
            steady
        };
        let again = || std::thread::sleep(Duration::from_secs(5));
        let ms = slow_each_time(limit, &mut round, again);
        assert!(ms.is_none(), "{what} took {ms:.1?} ms, three times over");
        println!("{what}: {total} found");
        // A search that finds nothing by mistake is quick too.
        assert_eq!(
            total == 0,
            what == "nothing matches",
            "{what}: {total} found"
        );
    }

    // Nothing changed: the next start must be quick. Searching doesn't wait
    // for a scan: three scans, one search as each begins, so one that waited
    // would be slow all three times and a lone stall is let go.
    let mut during = f64::INFINITY;
    for _ in 0..3 {
        let t = Instant::now();
        l.rescan().unwrap();
        let s = Instant::now();
        assert_eq!(l.search(&text("bass")).unwrap().total, FILES / 8);
        let ms = s.elapsed().as_secs_f64() * 1e3;
        during = during.min(ms);
        assert!(l.settle(Duration::from_secs(60)));
        println!(
            "looking again with nothing new: {:.1?}; a search meanwhile: {ms:.1} ms",
            t.elapsed()
        );
    }
    assert!(during < 200.0, "{during:.1} ms");
}
