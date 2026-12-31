//! What starting to listen costs: it happens on the window's thread, at each
//! Play with something armed. Run in release, as CI does:
//!
//!     cargo test --release -p bl-record --test perf -- --ignored --nocapture

use bl_record::{For, Heard, Hears, Keeping, Kept, Plan, Tape};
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

/// Two inputs, five minutes: what it holds, what it costs the computer, and
/// how long until it's a take.
#[test]
#[ignore = "performance budget: run in release"]
fn five_minutes_of_two_inputs_are_kept_in_little_and_given_back_soon() {
    const RATE: usize = 48_000;
    let slack = std::env::var("BL_PERF_SLACK");
    let slack: f64 = slack.ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let kept = Kept::start(Keeping {
        rate: RATE as u32,
        channels: 2,
        latency: 0,
        seconds: 300,
        most: 1 << 30,
    })
    .unwrap();
    kept.want(&[0, 1]);
    // A guitar's notes and a voice's, with the hiss of an input under them.
    let mut hiss = 1u32;
    let mut sound = [vec![0f32; RATE], vec![0f32; RATE]];
    for (c, s) in sound.iter_mut().enumerate() {
        for (i, v) in s.iter_mut().enumerate() {
            hiss = hiss.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let t = i as f64 / RATE as f64;
            let f = [146.8, 220.0][c] * std::f64::consts::TAU;
            let tone: f64 = (1..12)
                .map(|h| (t * f * f64::from(h)).sin() / f64::from(h))
                .sum();
            let fades = [(-3.0 * t).exp(), 0.7][c];
            *v = (0.3 * tone * fades + (f64::from(hiss >> 16) / 65_536.0 - 0.5) * 2e-4) as f32;
        }
    }
    let mut clock = 0i64;
    for at in (0..301 * RATE).step_by(480) {
        let input: Vec<_> = sound.iter().map(|s| s[at % RATE..].as_ptr()).collect();
        let was = Heard {
            clock,
            pos: clock,
            beats: clock as f64 / 24_000.0,
            cycle: None,
        };
        // SAFETY: a second is a whole number of blocks.
        unsafe { kept.rt_block(input.as_ptr(), 2, 480, was) };
        clock += 480;
        // Its thread has half a second, and here that's gone in no time.
        while clock % 19_200 == 0
            && kept.holding().seconds < ((clock - 8_192) as f64 / RATE as f64).min(299.0)
        {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let h = kept.holding();
    let mb = h.bytes as f64 / 1e6;
    let dir = tempfile::tempdir().unwrap();
    let mut p = plan(dir.path(), 2);
    p.tracks.iter_mut().zip(0..).for_each(|(t, i)| {
        t.hears = Hears {
            first: i,
            channels: 1,
        }
    });
    let started = Instant::now();
    let found = kept.find(&[0, 1], 0).unwrap();
    let asked = started.elapsed().as_secs_f64() * 1e3;
    let r = kept.give(found, p).unwrap().join().unwrap().unwrap();
    let took = started.elapsed().as_secs_f64();
    println!("five minutes of two inputs: {mb:.1} MB (budget 60); asked {asked:.2} ms (budget 4); a take after {took:.2} s (budget 5)");
    assert_eq!(r.problem, None);
    assert!(r.files[0].frames as f64 > 299.0 * RATE as f64);
    assert!(h.seconds >= 299.0 && mb < 60.0, "{h:?}");
    assert!(asked <= 4.0 * slack && took <= 5.0 * slack);
}
