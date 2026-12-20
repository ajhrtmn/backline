//! Meters run on every strip, on the audio thread: 64 stereo strips must
//! cost well under the time the audio takes to play.

use bl_meters::Meter;
use std::time::Instant;

#[test]
#[ignore = "performance: run in release with --ignored"]
fn sixty_four_strips_and_a_master_cost_under_5_percent_of_real_time() {
    let slack: f64 = std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    let rate = 48_000.0;
    let block = 256;
    let seconds = 5.0;
    // 64 strips (true peak off, as they start) and the master (everything).
    let mut meters: Vec<Meter> = (0..64)
        .map(|_| Meter::strip(rate, 2))
        .chain([Meter::new(rate, 2)])
        .collect();
    let l: Vec<f32> = (0..block).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    let r: Vec<f32> = (0..block).map(|i| (i as f32 * 0.07).cos() * 0.5).collect();
    let blocks = (rate * seconds) as usize / block;
    let t = Instant::now();
    for _ in 0..blocks {
        for m in &mut meters {
            m.process(&[&l, &r]);
        }
    }
    let used = t.elapsed().as_secs_f64();
    let share = used / seconds * 100.0;
    println!(
        "64 stereo meters: {:.1} ms for {seconds} s of audio ({share:.2}% of real time)",
        used * 1000.0
    );
    assert!(share < 5.0 * slack, "{share:.2}% of real time");
}

#[test]
#[ignore = "performance: run in release with --ignored"]
fn where_the_time_goes() {
    use bl_meters::{Level, Loudness, TruePeak};
    let rate = 48_000.0;
    let l: Vec<f32> = (0..256).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    let blocks = (rate * 5.0) as usize / 256;
    let time = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        for _ in 0..blocks * 64 {
            f();
        }
        t.elapsed().as_secs_f64() / 5.0 * 100.0
    };
    let mut a = Level::new(rate, 2);
    let mut b = TruePeak::new(2);
    let mut c = Loudness::new(rate, 2);
    println!(
        "share of real time for 64 stereo strips: level {:.2}%, true peak {:.2}%, loudness {:.2}%",
        time(&mut || a.process(&[&l, &l])),
        time(&mut || b.process(&[&l, &l])),
        time(&mut || c.process(&[&l, &l]))
    );
}
