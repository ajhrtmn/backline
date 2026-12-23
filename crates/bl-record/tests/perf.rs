//! What starting to listen costs: it happens on the window's thread, at each
//! Play with something armed. Run in release, as CI does:
//!
//!     cargo test --release -p bl-record --test perf -- --ignored --nocapture

use bl_record::{For, Hears, Plan, Tape};
use std::time::Instant;

fn plan(folder: &std::path::Path, channels: u16) -> Plan {
    Plan {
        folder: folder.into(),
        rate: 48_000,
        channels,
        tracks: (0..channels)
            .map(|first| For {
                node: format!("n{first}"),
                name: format!("Track {first}"),
                hears: Hears { first, channels: 1 },
            })
            .collect(),
        latency: 0,
        input_latency: 0,
        date: "2026-12-23".into(),
        time: "12:00:00".into(),
        note: String::new(),
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn sixty_four_inputs_are_ready_to_record_at_once() {
    let slack = std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(1.0);
    for (channels, budget_ms) in [(1, 20.0), (8, 40.0), (64, 200.0)] {
        let mut took: Vec<f64> = (0..5)
            .map(|_| {
                let d = tempfile::tempdir().unwrap();
                let p = plan(d.path(), channels);
                let t0 = Instant::now();
                let tape = Tape::start(p).unwrap();
                let took = t0.elapsed().as_secs_f64() * 1e3;
                drop(tape);
                took
            })
            .collect();
        took.sort_by(f64::total_cmp);
        println!(
            "{channels} inputs, a track each: ready in {:.1} ms (budget {budget_ms})",
            took[2]
        );
        assert!(took[2] <= budget_ms * slack, "{took:?}");
    }
}
