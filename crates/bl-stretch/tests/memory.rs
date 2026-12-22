//! A recording is read and written as it goes, so an hour needs little
//! more memory than a minute. On its own: it reads the whole process's peak.
#![cfg(target_os = "linux")]

use bl_dsp::stretcher::{Job, Stretcher};
use bl_dsp::time_map::TimeMap;
use bl_stretch::RubberBand;

/// The most memory this process has had at once, in MB.
fn peak() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = s.lines().find(|l| l.starts_with("VmHWM")).unwrap();
    let kb: u64 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    kb / 1024
}

/// Stretches `minutes` of a made-up recording and keeps none of it.
fn stretch(minutes: u64) {
    let rate = 8_000u32;
    let n = u64::from(rate) * 60 * minutes;
    let map = TimeMap::even(n, n * 5 / 4).unwrap();
    let job = Job {
        rate,
        channels: 1,
        map: &map,
        semitones: 0,
    };
    let mut wrote = 0u64;
    let done = RubberBand.stretch(
        &job,
        &mut |at, into| {
            for c in into.iter_mut() {
                for (i, x) in c.iter_mut().enumerate() {
                    let t = (at as usize + i) as f32;
                    *x = 0.4 * (t * 0.3).sin();
                }
            }
            Ok(())
        },
        &mut |y| {
            wrote += y[0].len() as u64;
            Ok(())
        },
        &|| true,
    );
    done.unwrap();
    assert_eq!(wrote, map.frames_out());
}

#[test]
fn a_long_recording_takes_little_more_memory_than_a_short_one() {
    stretch(1);
    let short = peak();
    stretch(6);
    let long = peak();
    println!("a minute: {short} MB at most; six: {long} MB");
    assert!(short <= 50, "{short} MB");
    assert!(long <= short + 10, "{long} MB after {short}");
}
