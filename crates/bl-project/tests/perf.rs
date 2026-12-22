//! Performance budgets. Each test states a budget and fails if it's missed.
//!
//! They're `#[ignore]`d so the debug `cargo test` stays fast; run them in
//! release mode (CI does, on every push):
//!
//!     cargo test --release -p bl-project --test perf -- --ignored --nocapture
//!
//! Budgets are set for the slowest reference machine with headroom for shared
//! CI runners (about 4-5x what a modest Windows PC measures). If one fails,
//! look at what got slower before raising it.

use bl_model::{Clip, NodeKind, Project};
use bl_project::ProjectBundle;
use std::fs;
use std::time::{Duration, Instant};

/// Shared CI machines are slower and noisier than the reference machines, so CI
/// sets `BL_PERF_SLACK` (e.g. 2, or 4 on the Intel Mac VMs). Locally it's 1.
fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

fn timed<T>(what: &str, budget_ms: u64, f: impl FnOnce() -> T) -> T {
    let budget_ms = (budget_ms as f64 * slack()).round() as u64;
    let t = Instant::now();
    let out = f();
    let took = t.elapsed();
    println!(
        "{what}: {:.1} ms (budget {budget_ms} ms)",
        took.as_secs_f64() * 1e3
    );
    assert!(
        took <= Duration::from_millis(budget_ms),
        "{what} took {took:?}, over its {budget_ms} ms budget"
    );
    out
}

/// The middle one of nine edits, each timed from after the edit to its new
/// snapshot. One stall of a shared machine moves the slowest, not the middle;
/// slower code moves them all.
fn timed_after_each_edit(
    what: &str,
    budget_ms: f64,
    p: &mut Project,
    edit: impl Fn(&mut Project, i64),
) {
    let budget_ms = budget_ms * slack();
    let mut took: Vec<f64> = (0..9)
        .map(|i| {
            edit(p, i);
            let t = Instant::now();
            std::hint::black_box(p.snapshot());
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    took.sort_by(f64::total_cmp);
    let (middle, slowest) = (took[4], took[8]);
    println!("{what}: {middle:.1} ms, slowest {slowest:.1} (budget {budget_ms:.0} ms)");
    assert!(
        middle <= budget_ms,
        "{what} took {middle:.1} ms, over its {budget_ms:.0} ms budget"
    );
}

/// A big session: 32 stacks × 32 tracks, 10 clips each = 1,024 tracks, 10,240 clips.
fn big_project() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for s in 0..32 {
        let stack = p
            .add_node(None, NodeKind::SummingStack, &format!("Stack {s}"))
            .unwrap();
        for t in 0..32 {
            let tr = p
                .add_node(Some(stack), NodeKind::AudioTrack, &format!("Track {s}.{t}"))
                .unwrap();
            for c in 0..10 {
                p.add_clip(
                    tr,
                    &Clip {
                        asset: format!("a{c}"),
                        start: c * 96_000,
                        length: 48_000,
                        offset: 0,
                        gain_db: 0.0,
                        ..Default::default()
                    },
                )
                .unwrap();
            }
        }
    }
    p
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_thousand_track_session_builds_reads_saves_and_loads_in_budget() {
    let mut p = timed("build 1,024 tracks + 10,240 clips", 1_500, big_project);
    // The first snapshot reads every clip; later ones re-read only the clip
    // lists that changed (bl-model's cache.rs).
    let s = timed("first snapshot (reads everything)", 60, || p.snapshot());
    assert_eq!(s.walk().len(), 32 + 1_024);
    let bytes = timed("save to bytes", 250, || p.save().unwrap());
    println!("  song size: {} KiB", bytes.len() / 1024);
    // Loro decodes a loaded song lazily, so the first snapshot pays for the
    // decode: time opening as load + first snapshot together.
    let (q, first) = timed("open: load + first snapshot", 160, || {
        let q = Project::load(&bytes, Some(2)).unwrap();
        let first = q.snapshot();
        (q, first)
    });
    assert_eq!(first, s);
    assert_eq!(q.snapshot(), s);
    // The GUI rebuilds a snapshot after every edit: that must fit well inside
    // a 60 Hz frame.
    let track = s.roots[7].children[9].id;
    let clip = s.roots[7].children[9].clips[3].id.clone();
    timed_after_each_edit("snapshot after one clip edit", 8.0, &mut p, |p, i| {
        p.move_clip(&clip, 5_000_000 + i, None).unwrap();
    });
    timed_after_each_edit("snapshot after one fader move", 8.0, &mut p, |p, i| {
        p.set_fader_db(track, -6.0 - i as f64).unwrap();
    });
    // The last of each is in it: nothing timed was a stale copy.
    let after = &p.snapshot().roots[7].children[9];
    assert!(after.clips.iter().any(|c| c.start == 5_000_008));
    assert_eq!(after.fader_db, -14.0);
}

#[test]
#[ignore = "performance budget: run in release"]
fn one_edit_on_a_big_session_is_instant() {
    let mut p = big_project();
    let id = p.snapshot().roots[5].children[7].id;
    timed("100 fader moves (each one undo step)", 20, || {
        for i in 0..100 {
            p.set_fader_db(id, -(i as f64) / 10.0).unwrap();
        }
    });
    timed("undo one move", 5, || assert!(p.undo().unwrap()));
}

fn write_wav(path: &std::path::Path, rate: u32, seconds: u32) {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..(rate * seconds) {
        let v = (((i as f32) * 0.03).sin() * 4_000_000.0) as i32;
        w.write_sample(v).unwrap();
        w.write_sample(-v).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
#[ignore = "performance budget: run in release"]
fn importing_and_converting_a_long_take_is_in_budget() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("take.wav");
    write_wav(&src, 44_100, 120); // 2 minutes, stereo 24-bit (~30 MB)
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "T")
        .unwrap();
    let c = timed("import 2 min stereo (copy + hash)", 300, || {
        b.import_audio(&src, t, 0).unwrap().clip
    });
    timed("convert 2 min 44.1 → 48 kHz", 1_500, || {
        b.playable_path(&c.asset).unwrap()
    });
    timed("second request hits the cache", 10, || {
        b.playable_path(&c.asset).unwrap()
    });
}

#[test]
#[ignore = "performance budget: run in release"]
fn stamping_a_recorded_take_streams() {
    let d = tempfile::tempdir().unwrap();
    let rec = d.path().join("rec.wav");
    write_wav(&rec, 48_000, 300); // 5 minutes (~86 MB)
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Gtr")
        .unwrap();
    timed("stamp + move + place a 5 min take", 1_000, || {
        b.add_recorded_take(&rec, t, 48_000, "2026-12-19", "21:00:00")
            .unwrap()
    });
    assert!(!rec.exists());
}

#[test]
#[ignore = "performance budget: run in release"]
fn opening_a_project_with_many_autosaves_is_quick() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("A.backline");
    let mut b = ProjectBundle::create(&root, "A", Some(1)).unwrap();
    *b.project_mut() = big_project();
    b.save().unwrap();
    for i in 0..30 {
        b.autosave(i).unwrap();
    }
    b.close().unwrap();
    // Stray files the app didn't write shouldn't slow it down either.
    for i in 0..2_000 {
        fs::write(
            root.join("Project")
                .join("Autosave")
                .join(format!("junk-{i}.txt")),
            b"x",
        )
        .unwrap();
    }
    timed("open a 1,024-track project", 100, || {
        ProjectBundle::open(&root, Some(2)).unwrap()
    });
}
