//! What the spike's engine has to keep, with no browser near it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use web_audio_spike::{clock::Clock, engine::*, loopback, song};

struct Counting;
thread_local!(static MADE: Cell<usize> = const { Cell::new(0) });
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = MADE.try_with(|c| c.set(c.get() + 1));
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;

const RATE: f64 = 48_000.0;

fn full(level: f32) -> Engine {
    let mut e = Engine::new(RATE);
    for t in 0..TRACKS {
        e.push(t, &vec![level; 48_000]);
    }
    e.play(true);
    e
}
fn run(e: &mut Engine, blocks: usize) -> f32 {
    let mut peak = 0.0f32;
    for _ in 0..blocks {
        let (l, r) = e.process(128);
        for s in l.iter().chain(r) {
            assert!(s.is_finite());
            peak = peak.max(s.abs());
        }
    }
    peak
}

#[test]
fn tracks_play_only_after_play_and_stop_again() {
    let mut e = full(0.02);
    e.play(false);
    assert_eq!(run(&mut e, 10), 0.0);
    assert_eq!(e.position(), 0);
    e.play(true);
    assert!(run(&mut e, 40) > 0.1);
    assert_eq!(e.position(), 40 * 128);
}

#[test]
fn a_muted_track_is_silent_and_a_fader_at_nothing_too() {
    let mut e = full(0.02);
    for t in 0..TRACKS {
        if t % 2 == 0 {
            e.mute(t, true)
        } else {
            e.gain(t, 0.0)
        }
    }
    run(&mut e, 80);
    assert!(run(&mut e, 40) < 1e-3);
}

#[test]
fn sound_that_has_not_arrived_is_a_wait_that_is_counted_not_a_drift() {
    let mut e = Engine::new(RATE);
    for t in 0..TRACKS {
        // The last track is one block behind the others.
        let blocks = if t == TRACKS - 1 { 9 } else { 10 };
        assert_eq!(e.push(t, &vec![0.1; 256 * blocks]), 128 * blocks);
    }
    e.play(true);
    run(&mut e, 12);
    assert_eq!(e.position(), 9 * 128);
    assert_eq!(e.starved(), 3);
}

#[test]
fn a_full_ring_takes_no_more_and_loses_nothing() {
    let mut e = Engine::new(RATE);
    let mut taken = 0;
    for _ in 0..100 {
        taken += e.push(0, &vec![0.1; 2 * 8192]);
    }
    assert_eq!(taken, RING);
    assert_eq!(e.push(0, &[0.1; 256]), 0);
}

#[test]
fn pads_sound_while_the_song_is_stopped_and_fall_silent() {
    for which in 0..2 {
        let mut e = Engine::new(RATE);
        e.note(which, if which == 0 { 60 } else { 36 }, 100);
        assert!(run(&mut e, 40) > 0.01, "instrument {which}");
        e.note(which, 60, 0);
        run(&mut e, 4000);
        assert!(run(&mut e, 40) < 1e-4, "instrument {which}");
    }
}

#[test]
fn playing_allocates_nothing() {
    let mut e = full(0.1);
    let sound = vec![0.1; 256];
    let mut clock = Clock::new(RATE);
    let before = MADE.with(Cell::get);
    for i in 0..2000u32 {
        e.note((i % 2) as usize, 40 + (i % 30) as u8, (i % 3 * 50) as u8);
        e.gain((i % 16) as usize, (i % 10) as f32 / 10.0);
        for t in 0..TRACKS {
            e.push(t, &sound);
        }
        e.process(128);
        clock.tick(f64::from(i) * 2.667, 128);
    }
    assert_eq!(MADE.with(Cell::get), before);
}

#[test]
fn hostile_sizes_tracks_notes_and_sound_do_no_harm() {
    let mut e = Engine::new(f64::NAN);
    e.push(99, &[1.0; 4]);
    e.push(0, &[1.0; 3]);
    e.push(1, &[f32::NAN, f32::INFINITY, -1e30, 1e30]);
    e.gain(0, f32::NAN);
    e.gain(500, 1.0);
    e.gain(1, 1e30);
    e.mute(500, true);
    e.note(9, 255, 255);
    for _ in 0..500 {
        e.note(0, 255, 255);
    }
    e.play(true);
    for n in [0, 1, 127, 128, 4096, usize::MAX] {
        let (l, r) = e.process(n);
        assert!(l.len() <= MAX_FRAMES && l.len() == r.len());
        assert!(l.iter().chain(r).all(|s| s.is_finite() && s.abs() <= 1.0));
    }
}

/// Wall-clock milliseconds as a browser gives them: whole ones only.
fn feed(c: &mut Clock, wall: &mut f64, seconds: f64, burst: usize, ppm: f64) {
    let blocks = (seconds * RATE / 128.0) as usize;
    for b in 0..blocks {
        *wall += 128.0 / RATE * 1000.0 * (1.0 + ppm / 1e6);
        // The device asks for several blocks at once.
        let seen = if b % burst == 0 {
            *wall
        } else {
            *wall - (b % burst) as f64 * 2.6667
        };
        c.tick(seen.floor(), 128);
    }
}

#[test]
fn ten_quiet_minutes_lose_nothing_even_if_the_two_clocks_differ() {
    for ppm in [-200.0, 0.0, 200.0] {
        for burst in [1, 4, 16] {
            let (mut c, mut wall) = (Clock::new(RATE), 1.7e12);
            feed(&mut c, &mut wall, 600.0, burst, ppm);
            assert_eq!((c.gaps(), c.lost_ms()), (0, 0.0), "{ppm} ppm, {burst}");
        }
    }
}

#[test]
fn time_the_device_lost_is_found_and_measured() {
    for stall in [6.0, 20.0, 400.0] {
        let (mut c, mut wall) = (Clock::new(RATE), 1.7e12);
        for _ in 0..5 {
            feed(&mut c, &mut wall, 7.3, 4, 30.0);
            wall += stall;
        }
        feed(&mut c, &mut wall, 5.0, 4, 30.0);
        assert_eq!(c.gaps(), 5, "{stall}");
        assert!(
            (c.lost_ms() - 5.0 * stall).abs() < 10.0,
            "{stall}: {}",
            c.lost_ms()
        );
        assert!(c.longest_ms() >= stall, "{stall}: {}", c.longest_ms());
    }
}

#[test]
fn a_rest_on_purpose_and_the_device_settling_after_it_are_no_dropout() {
    let (mut c, mut wall) = (Clock::new(RATE), 1.7e12);
    feed(&mut c, &mut wall, 5.0, 4, 0.0);
    c.rest();
    feed(&mut c, &mut wall, 0.05, 4, 0.0); // a few more before it sleeps
    wall += 60_000.0;
    feed(&mut c, &mut wall, 0.02, 4, 0.0); // and before it's told it woke
    c.restart();
    feed(&mut c, &mut wall, 0.7, 4, 0.0);
    wall += 6.0; // the device settles
    feed(&mut c, &mut wall, 5.0, 4, 0.0);
    assert_eq!(c.gaps(), 0);
    assert!(c.longest_ms() < 30.0, "{}", c.longest_ms());
    wall += 20.0; // a real one still counts
    feed(&mut c, &mut wall, 3.0, 4, 0.0);
    assert_eq!(c.gaps(), 1);
}

#[test]
fn a_clock_that_jumps_or_is_no_number_does_no_harm() {
    let mut c = Clock::new(0.0);
    for w in [f64::NAN, 0.0, -1e300, 1e300, f64::INFINITY, 5.0] {
        c.tick(w, 128);
        c.tick(w, usize::MAX);
        assert!(c.lost_ms().is_finite() && c.lost_ms() >= 0.0 && c.longest_ms().is_finite());
    }
}

fn heard(delay: usize, level: f32, noise: f32, len: usize) -> Vec<f32> {
    let click = loopback::click(RATE);
    let mut seed = 7u32;
    let mut out: Vec<f32> = (0..len)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed as f32 / u32::MAX as f32 - 0.5) * 2.0 * noise
        })
        .collect();
    // A quieter echo off the desk, 9 ms later, as a room gives.
    for (at, g) in [(delay, level), (delay + 432, level * 0.5)] {
        for (i, s) in click.iter().enumerate() {
            if let Some(o) = out.get_mut(at + i) {
                *o += s * g;
            }
        }
    }
    out
}

#[test]
fn the_round_trip_is_found_to_the_sample_through_noise_and_an_echo() {
    for delay in [0, 480, 7_321, 30_000] {
        let found = loopback::find(&heard(delay, 0.05, 0.02, 48_000), RATE);
        assert_eq!(found, Some(delay));
    }
}

#[test]
fn a_microphone_that_heard_nothing_gives_no_number() {
    assert_eq!(loopback::find(&vec![0.0; 48_000], RATE), None);
    assert_eq!(loopback::find(&heard(500, 0.0, 0.2, 48_000), RATE), None);
    assert_eq!(loopback::find(&[], RATE), None);
    assert_eq!(loopback::find(&[f32::NAN; 9_000], RATE), None);
}

#[test]
fn every_track_of_the_song_can_be_heard_and_goes_round_without_a_click() {
    let mut mix = vec![0.0f32; song::frames(RATE) * 2];
    for t in 0..TRACKS {
        let s = song::track(t, RATE);
        assert_eq!(s.len(), mix.len());
        let peak = s.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!((0.05..1.0).contains(&peak), "{}: {peak}", song::NAMES[t]);
        for ch in 0..2 {
            let steps = s.chunks(2).zip(s.chunks(2).skip(1));
            let most = steps.fold(0.0f32, |a, (x, y)| a.max((x[ch] - y[ch]).abs()));
            let seam = (s[s.len() - 2 + ch] - s[ch]).abs();
            assert!(
                seam <= most * 1.01 + 1e-4,
                "{}: {seam} {most}",
                song::NAMES[t]
            );
        }
        for (m, x) in mix.iter_mut().zip(&s) {
            *m += x;
        }
    }
    let peak = mix.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!((0.3..2.5).contains(&peak), "the mix: {peak}");
    assert_eq!(song::track(3, RATE), song::track(3, RATE));
}
