//! What the engine costs. Run in release: `cargo test --release -p bl-engine
//! --test perf -- --ignored --nocapture --test-threads=1`. `BL_PERF_SLACK`
//! multiplies the budgets on slow machines (CI). How a render compares with
//! Tracktion's is in tests/cpp/OurEngine.cpp.

mod common;

use bl_engine::Maker;
use bl_model::Project;
use bl_play::EngineSong;
use common::*;
use std::time::Instant;

fn slack() -> f64 {
    let v = std::env::var("BL_PERF_SLACK").ok();
    v.and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

/// Milliseconds for each second of the song from `from` on, the quickest of
/// a few. Sound is there beforehand: reading it isn't the engine's.
fn cost(p: &Project, from: i64, frames: usize, block: usize) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let mut fed = Fed::of(p);
        // What came before is heard by the plugins, so they're as they'd be.
        fed.play(from as usize, &[512]);
        fed.feed(frames);
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        let begun = Instant::now();
        for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            fed.engine.play(l, r);
        }
        best = best.min(begun.elapsed().as_secs_f64() * 1e3);
        assert_eq!(fed.engine.late(), 0);
    }
    best * 48_000.0 / frames as f64
}

fn within(what: &str, ms: f64, budget: f64) {
    println!("{what}: {ms:.2} ms (budget {budget})");
    assert!(ms < budget * slack(), "{what}: {ms:.2} ms, over {budget}");
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_second_of_a_song_takes_little_of_a_second() {
    // A browser asks for 128 frames at a time.
    for block in [128, 512] {
        let p = tracks(16, None, &[], &[0]);
        within(
            &format!("16 tracks, {block} at a time"),
            cost(&p, 0, 96_000, block),
            1.5,
        );
        let p = tracks(16, None, &["compressor"], &[0]);
        within(
            &format!("with a compressor each, {block} at a time"),
            cost(&p, 0, 96_000, block),
            25.0,
        );
        let p = tracks(1_024, None, &[], &[0]);
        within(
            &format!("1,024 tracks, {block} at a time"),
            cost(&p, 0, 48_000, block),
            60.0,
        );
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn tracks_with_nothing_to_play_cost_next_to_nothing() {
    let p = tracks(1_024, None, &[], &[100]);
    within("1,024 silent tracks", cost(&p, 0, 96_000, 512), 3.0);
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_song_that_fades_away_costs_no_more_than_one_that_plays() {
    // Numbers next to nothing take a processor many times as long, and what
    // feeds back into itself is full of them once the sound has gone.
    for plugin in ["utility", "gate", "compressor", "limiter", "multiband"] {
        let mut p = tracks(4, None, &[plugin], &[0]);
        let lines = (0..4).flat_map(|t| {
            [
                format!("clip.trim T{t}#1 end 2s"),
                format!("clip.fade T{t}#1 out 1.9s"),
                format!("insert.set T{t} 1 dc 1"),
            ]
        });
        run(&mut p, &mut Default::default(), &lines.collect::<Vec<_>>());
        let plays = cost(&p, 0, 48_000, 512);
        // Half a second after its end, and where 5 Hz has died away.
        let gone = [120_000, 260_000].map(|at| cost(&p, at, 12_000, 512));
        let worst = gone.into_iter().fold(0.0, f64::max);
        println!("{plugin}: {plays:.2} ms while it plays, {worst:.2} once it's gone");
        assert!(
            worst < plays * 1.5 * slack().sqrt() + 0.05,
            "{plugin}: {gone:?}"
        );
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn an_edit_among_1024_tracks_is_ready_to_play_in_time() {
    let starts: Vec<i64> = (0..10).map(|k| k * 5).collect();
    let mut p = tracks(1_024, None, &["compressor", "gate"], &starts);
    let mut log = Default::default();
    let mut maker = Maker::new();
    let mut last = heard(&p, &EngineSong::blank());
    let mut fed = Fed::new(maker.make(&last, &mut Waves));
    for (what, line) in [
        ("a fader", "fader.set T1 -%"),
        ("a clip moved", "clip.move T1#1 0.%s"),
        ("a send", "send.set T1 T2 -%"),
        ("a plugin added", "insert.add T1 utility"),
    ] {
        let (mut made, mut put) = (Vec::new(), Vec::new());
        for k in 0..9 {
            run(
                &mut p,
                &mut log,
                &[line.replace('%', &(1 + k % 9).to_string())],
            );
            last = heard(&p, &last);
            let begun = Instant::now();
            let mix = maker.make(&last, &mut Waves);
            made.push(begun.elapsed().as_secs_f64() * 1e3);
            fed.feeder.follow(mix.score());
            let begun = Instant::now();
            let old = fed.engine.put(mix);
            put.push(begun.elapsed().as_secs_f64() * 1e3);
            assert!(old.is_ok());
        }
        made.sort_by(f64::total_cmp);
        put.sort_by(f64::total_cmp);
        within(&format!("{what}, made ready"), made[4], 8.0);
        // Between two blocks, where there's a deadline.
        within(&format!("{what}, put in"), put[4], 0.2);
    }
}
