//! Tests for the stock synth: timing, voices, release, hostile input.

use super::*;
use crate::{make_instrument, INSTRUMENTS, MAX_BLOCK};

const RATE: f64 = 48_000.0;

fn synth() -> Box<dyn Instrument> {
    make_instrument("synth", RATE).unwrap()
}

/// Render `frames` (stereo) with `events`; returns the left channel.
fn render(s: &mut dyn Instrument, events: &[NoteEvent], frames: usize) -> Vec<f32> {
    let mut l = vec![0.0; frames];
    let mut r = vec![0.0; frames];
    s.render(events, &mut [&mut l, &mut r]);
    assert_eq!(l, r, "the synth is centred");
    l
}

fn first_sound(x: &[f32]) -> Option<usize> {
    x.iter().position(|v| v.abs() > 1e-6)
}

#[test]
fn a_note_sounds_from_its_own_frame() {
    let mut s = synth();
    let out = render(&mut *s, &[NoteEvent::on(100, 60, 100)], 256);
    let first = first_sound(&out).expect("the note sounds");
    assert!((100..=102).contains(&first), "first sound at {first}");
}

#[test]
fn a_released_note_falls_silent_within_its_release() {
    let mut s = synth();
    render(&mut *s, &[NoteEvent::on(0, 60, 100)], 4_800);
    assert_eq!((s.sounding(), s.held()), (1, 1));
    render(&mut *s, &[NoteEvent::off(0, 60)], 1_024);
    assert_eq!(s.held(), 0);
    // Release is 250 ms to −60 dB, so well under a second to −80 dB.
    let tail = render(&mut *s, &[], 48_000);
    assert_eq!(s.sounding(), 0);
    assert!(tail[tail.len() - 1_000..].iter().all(|v| *v == 0.0));
}

#[test]
fn a_repeated_note_takes_one_voice() {
    let mut s = synth();
    let on = NoteEvent::on(0, 64, 100);
    render(&mut *s, &[on, on, on], 64);
    assert_eq!(s.sounding(), 1);
    render(&mut *s, &[NoteEvent::off(0, 64)], 64);
    assert_eq!(s.held(), 0, "one off releases it");
}

#[test]
fn more_notes_than_voices_steal_and_never_stick() {
    let mut s = synth();
    let ons: Vec<NoteEvent> = (0..40)
        .map(|i| NoteEvent::on(i, 30 + i as u8, 90))
        .collect();
    render(&mut *s, &ons, 512);
    assert_eq!(s.sounding(), VOICES);
    let offs: Vec<NoteEvent> = (0..40).map(|i| NoteEvent::off(0, 30 + i as u8)).collect();
    render(&mut *s, &offs, 64);
    assert_eq!(s.held(), 0);
    render(&mut *s, &[], 48_000);
    assert_eq!(s.sounding(), 0);
}

#[test]
fn all_notes_off_releases_and_silence_stops_now() {
    let mut s = synth();
    let ons: Vec<NoteEvent> = (0..8).map(|i| NoteEvent::on(0, 48 + i, 90)).collect();
    render(&mut *s, &ons, 512);
    s.all_notes_off();
    assert_eq!((s.held(), s.sounding()), (0, 8), "released, still ringing");
    s.silence();
    assert_eq!(s.sounding(), 0);
    assert!(render(&mut *s, &[], 256).iter().all(|v| *v == 0.0));
}

#[test]
fn events_past_the_block_and_empty_blocks_still_count() {
    let mut s = synth();
    render(&mut *s, &[NoteEvent::on(9_999, 60, 100)], 128);
    assert_eq!(s.held(), 1, "a late event lands on the last frame");
    s.render(&[NoteEvent::off(0, 60)], &mut []);
    assert_eq!(s.held(), 0, "no channels: the events still apply");
    let mut mono = vec![0.0f32; 64];
    s.render(&[NoteEvent::on(0, 70, 1)], &mut [&mut mono]);
    assert!(mono.iter().all(|v| v.is_finite()));
}

#[test]
fn every_wave_and_extreme_setting_stays_finite_and_bounded() {
    let spec = &INSTRUMENTS[0];
    for (i, p) in spec.params.iter().enumerate() {
        for v in [
            p.min,
            p.max,
            f32::NAN,
            f32::INFINITY,
            -f32::INFINITY,
            1e30,
            -1e30,
        ] {
            let mut s = synth();
            s.set(i, v);
            s.set(6, 100.0); // full resonance on top
            let ons: Vec<NoteEvent> = [0u8, 21, 60, 108, 127]
                .iter()
                .map(|&p| NoteEvent::on(0, p, 127))
                .collect();
            let out = render(&mut *s, &ons, 4_096);
            assert!(
                out.iter().all(|x| x.is_finite() && x.abs() <= 4.0),
                "{} = {v}",
                p.id
            );
        }
    }
    let mut s = synth();
    s.set(999, 1.0); // unknown index: ignored
}

#[test]
fn odd_rates_and_the_largest_block_work() {
    for rate in [8_000.0, 44_100.0, 192_000.0, 768_000.0, 0.0, f64::NAN] {
        let mut s = make_instrument("synth", rate).unwrap();
        let out = render(&mut *s, &[NoteEvent::on(0, 69, 100)], MAX_BLOCK);
        assert!(out.iter().all(|x| x.is_finite()), "rate {rate}");
        assert!(first_sound(&out).is_some(), "rate {rate}");
    }
}

#[test]
fn random_event_streams_never_leave_a_note_stuck() {
    // A small seeded stream: the hour-long version is the stuck-note fuzz.
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut s = synth();
    for _ in 0..2_000 {
        let n = (rand() % 6) as usize;
        let mut ev: Vec<NoteEvent> = (0..n)
            .map(|_| {
                let p = (rand() % 128) as u8;
                let on = rand() % 2 == 0;
                NoteEvent {
                    frame: (rand() % 256) as u32,
                    pitch: p,
                    velocity: if on { 1 + (rand() % 127) as u8 } else { 0 },
                }
            })
            .collect();
        ev.sort_by_key(|e| e.frame);
        render(&mut *s, &ev, 256);
    }
    let offs: Vec<NoteEvent> = (0..128).map(|p| NoteEvent::off(0, p)).collect();
    render(&mut *s, &offs, 64);
    assert_eq!(s.held(), 0);
    render(&mut *s, &[], 96_000);
    assert_eq!(s.sounding(), 0);
}

#[test]
#[ignore = "performance budget: run in release with --ignored"]
fn sixteen_voices_for_a_second_fit_the_budget() {
    let mut s = synth();
    let ons: Vec<NoteEvent> = (0..16).map(|i| NoteEvent::on(0, 40 + i * 3, 100)).collect();
    let mut l = vec![0.0f32; 512];
    let mut r = vec![0.0f32; 512];
    let t = std::time::Instant::now();
    s.render(&ons, &mut [&mut l, &mut r]);
    for _ in 0..(48_000 / 512) {
        s.render(&[], &mut [&mut l, &mut r]);
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!("synth, 16 voices, 1 s at 48 kHz: {ms:.2} ms");
    assert!(ms < 40.0, "{ms:.2} ms");
}
