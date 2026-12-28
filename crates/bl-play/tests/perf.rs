//! What working out an edit costs in a big song, before any engine hears of
//! it. Run in release: `cargo test --release -p bl-play --test perf --
//! --ignored`. `BL_PERF_SLACK` multiplies the budget on slow machines (CI).

use bl_commands::{CommandLog, Context};
use bl_model::Project;
use bl_play::{plan, song_from, EngineSong, StepKind};
use std::time::Instant;

fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

fn heard(p: &Project, last: &EngineSong) -> EngineSong {
    let (s, inserts) = (p.snapshot(), p.master_inserts());
    song_from(&s, &inserts, (0, 0), &Default::default(), last)
}

/// M6b piece 2: 1,024 tracks of ten clips and two plugins.
#[test]
#[ignore = "performance budget: run in release"]
fn an_edit_among_1024_tracks_is_worked_out_in_time() {
    let mut p = Project::new(Some(1)).unwrap();
    let mut log = CommandLog::default();
    let mut run = |p: &mut Project, line: &str| {
        let done = log.run(p, line, &Context { now_ms: 0 });
        done.unwrap_or_else(|e| panic!("{line}: {e}"));
    };
    for t in 1..=1_024 {
        run(&mut p, &format!("track.add audio T{t}"));
        for c in 0..10 {
            run(&mut p, &format!("clip.add T{t} quiet {}s 4s", c * 5));
        }
        run(&mut p, &format!("insert.add T{t} compressor"));
        run(&mut p, &format!("insert.add T{t} gate"));
    }
    let mut last = heard(&p, &EngineSong::blank());
    for (line, does) in [
        ("fader.set T1 -%", StepKind::Fader),
        ("clip.move T1#1 0.%s", StepKind::Clips),
        ("insert.set T1 1 threshold -1%", StepKind::Insert),
    ] {
        let mut took = Vec::new();
        for k in 0..25 {
            run(&mut p, &line.replace('%', &(1 + k % 9).to_string()));
            let t = Instant::now();
            let now = heard(&p, &last);
            let steps = plan(&last, &now).steps;
            took.push(t.elapsed().as_secs_f64() * 1e3);
            assert!(steps.len() == 1 && steps[0].what == does, "{steps:?}");
            last = now;
        }
        took.sort_by(f64::total_cmp);
        let (mid, budget) = (took[took.len() / 2], BUDGET_MS * slack());
        println!("{line}: {mid:.2} ms (budget {budget})");
        assert!(mid < budget, "{line}: {mid:.2} ms, over {budget}");
    }
}

/// Half as much again as it took with the rules inside the bridge.
const BUDGET_MS: f64 = 16.0;
