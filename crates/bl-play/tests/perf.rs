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

/// Alpha piece 4: asked by a tap, so an answer within a frame or two; the
/// whole song, where nothing at all is heard, as fast as a window opens.
#[test]
#[ignore = "performance budget: run in release"]
fn why_a_track_is_silent_among_1024_is_answered_in_time() {
    use bl_model::{Clip, NodeKind};
    use bl_play::silence::{song, why, Moment};
    let mut p = Project::new(Some(1)).unwrap();
    let mut stack = None;
    for t in 0..1_024 {
        if t % 16 == 0 {
            let made = p.add_node(None, NodeKind::SummingStack, &format!("S{t}"));
            stack = Some(made.unwrap());
        }
        let id = p
            .add_node(stack, NodeKind::AudioTrack, &format!("T{t}"))
            .unwrap();
        for c in 0..10 {
            let (start, asset) = (c * 240_000, "quiet".to_owned());
            let clip = Clip {
                asset,
                start,
                length: 192_000,
                ..Default::default()
            };
            p.add_clip(id, &clip).unwrap();
        }
        p.set_mute(id, true).unwrap();
    }
    let s = p.snapshot();
    let stack = stack.unwrap();
    let m = Moment {
        at: 0,
        gone: &|_| false,
    };
    let best = |f: &dyn Fn()| {
        let took = (0..5).map(|_| {
            let since = Instant::now();
            f();
            since.elapsed().as_secs_f64() * 1e3
        });
        took.fold(f64::MAX, f64::min)
    };
    let one = best(&|| assert_eq!(why(&s, stack, &m).len(), 1));
    let all = best(&|| assert_eq!(song(&s, &m).unwrap().1.len(), 1));
    println!("why a stack is silent {one:.1} ms, a whole silent song {all:.1} ms");
    assert!(one < 30.0 * slack(), "one took {one:.1} ms");
    assert!(all < 150.0 * slack(), "the song took {all:.1} ms");
}
