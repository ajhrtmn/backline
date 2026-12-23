//! The rules every stock instrument keeps (see the module doc), checked on
//! each of them: a note sounds from its own frame, offs and all-notes-off
//! leave nothing stuck, silence stops now, hostile settings and rates stay
//! finite, and seeded random streams never strand a note.

use super::*;
use crate::MAX_BLOCK;

const RATE: f64 = 48_000.0;
/// Longest tail at default settings (the drums' crash), with margin.
const TAIL: usize = 4 * 48_000;

/// A note each instrument plays (drums are silent off their map).
fn note(kind: &str) -> u8 {
    if kind == "drums" {
        38
    } else {
        60
    }
}

fn render(s: &mut dyn Instrument, events: &[NoteEvent], frames: usize) -> Vec<f32> {
    let mut l = vec![0.0; frames];
    let mut r = vec![0.0; frames];
    s.render(events, &mut [&mut l, &mut r]);
    assert_eq!(l, r);
    l
}

fn rest(s: &mut dyn Instrument, frames: usize) {
    let mut left = frames;
    while left > 0 {
        let n = left.min(8_192);
        render(s, &[], n);
        left -= n;
    }
}

fn each() -> impl Iterator<Item = (&'static str, Box<dyn Instrument>)> {
    INSTRUMENTS
        .iter()
        .map(|s| (s.kind, make_instrument(s.kind, RATE).unwrap()))
}

#[test]
fn every_instrument_sounds_from_its_own_frame_and_falls_silent() {
    for (kind, mut s) in each() {
        let n = note(kind);
        let out = render(&mut *s, &[NoteEvent::on(100, n, 100)], 4_800);
        assert!(out[..100].iter().all(|x| *x == 0.0), "{kind}");
        let first = out.iter().position(|x| x.abs() > 1e-6);
        assert!(first.is_some_and(|f| f <= 102), "{kind}: {first:?}");
        assert!(out.iter().any(|x| x.abs() > 0.01), "{kind} is audible");
        render(&mut *s, &[NoteEvent::off(0, n)], 64);
        assert_eq!(s.held(), 0, "{kind}");
        rest(&mut *s, TAIL);
        assert_eq!(s.sounding(), 0, "{kind}");
        assert!(
            render(&mut *s, &[], 512).iter().all(|x| *x == 0.0),
            "{kind}"
        );
    }
}

#[test]
fn all_notes_off_releases_and_silence_stops_now() {
    for (kind, mut s) in each() {
        let ons: Vec<NoteEvent> = (35..60).map(|p| NoteEvent::on(0, p, 90)).collect();
        render(&mut *s, &ons, 512);
        assert!(s.sounding() > 0, "{kind}");
        s.all_notes_off();
        assert_eq!(s.held(), 0, "{kind}");
        rest(&mut *s, TAIL);
        assert_eq!(s.sounding(), 0, "{kind}");
        render(&mut *s, &ons, 512);
        s.silence();
        assert_eq!(s.sounding(), 0, "{kind}");
        assert!(
            render(&mut *s, &[], 256).iter().all(|x| *x == 0.0),
            "{kind}"
        );
    }
}

#[test]
fn hostile_settings_rates_and_blocks_stay_finite() {
    for spec in INSTRUMENTS {
        for (i, p) in spec.params.iter().enumerate() {
            for v in [p.min, p.max, f32::NAN, f32::INFINITY, -f32::INFINITY, 1e30] {
                let mut s = make_instrument(spec.kind, RATE).unwrap();
                s.set(i, v);
                s.set(usize::MAX, v);
                let ons: Vec<NoteEvent> = (0..=127)
                    .step_by(7)
                    .map(|p| NoteEvent::on(0, p, 127))
                    .collect();
                let out = render(&mut *s, &ons, 4_096);
                assert!(
                    out.iter().all(|x| x.is_finite() && x.abs() <= 32.0),
                    "{} {} = {v}",
                    spec.kind,
                    p.id
                );
            }
        }
        for rate in [8_000.0, 44_100.0, 192_000.0, 768_000.0, 0.0, f64::NAN] {
            let mut s = make_instrument(spec.kind, rate).unwrap();
            let out = render(
                &mut *s,
                &[NoteEvent::on(0, note(spec.kind), 100)],
                MAX_BLOCK,
            );
            assert!(out.iter().all(|x| x.is_finite()), "{} at {rate}", spec.kind);
        }
        // No channels at all, or one: events still count.
        let mut s = make_instrument(spec.kind, RATE).unwrap();
        s.render(&[NoteEvent::on(0, note(spec.kind), 100)], &mut []);
        let mut mono = vec![0.0; 64];
        s.render(&[NoteEvent::off(9_999, note(spec.kind))], &mut [&mut mono]);
        assert_eq!(s.held(), 0, "{}", spec.kind);
    }
}

#[test]
fn random_event_streams_never_leave_a_note_stuck() {
    for (kind, mut s) in each() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rand = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..1_500 {
            let n = (rand() % 6) as usize;
            let mut ev: Vec<NoteEvent> = (0..n)
                .map(|_| NoteEvent {
                    frame: (rand() % 256) as u32,
                    pitch: (rand() % 128) as u8,
                    velocity: if rand() % 2 == 0 {
                        1 + (rand() % 127) as u8
                    } else {
                        0
                    },
                })
                .collect();
            ev.sort_by_key(|e| e.frame);
            let out = render(&mut *s, &ev, 256);
            assert!(out.iter().all(|x| x.is_finite()), "{kind}");
        }
        let offs: Vec<NoteEvent> = (0..128).map(|p| NoteEvent::off(0, p)).collect();
        render(&mut *s, &offs, 64);
        assert_eq!(s.held(), 0, "{kind}");
        rest(&mut *s, TAIL);
        assert_eq!(s.sounding(), 0, "{kind}");
    }
}

#[test]
fn a_closed_hat_chokes_the_open_one() {
    let mut s = make_instrument("drums", RATE).unwrap();
    render(&mut *s, &[NoteEvent::on(0, 46, 120)], 480);
    assert_eq!(s.sounding(), 1);
    render(&mut *s, &[NoteEvent::on(0, 42, 120)], 9_600);
    // Open hat choked in 25 ms, closed hat done in its 60 ms.
    rest(&mut *s, 4_800);
    assert_eq!(s.sounding(), 0);
}

#[test]
#[ignore = "performance budget: run in release with --ignored"]
fn sixteen_voices_for_a_second_fit_the_budget() {
    for (kind, mut s) in each() {
        let ons: Vec<NoteEvent> = (0..16).map(|i| NoteEvent::on(0, 35 + i * 2, 100)).collect();
        let mut l = vec![0.0f32; 512];
        let mut r = vec![0.0f32; 512];
        let t = std::time::Instant::now();
        s.render(&ons, &mut [&mut l, &mut r]);
        for _ in 0..(48_000 / 512) {
            s.render(&[], &mut [&mut l, &mut r]);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("{kind}, 16 voices, 1 s at 48 kHz: {ms:.2} ms");
        assert!(ms < 40.0, "{kind}: {ms:.2} ms");
    }
}

#[test]
fn a_block_of_any_size_plays_the_same() {
    const LONG: usize = 40_000;
    for spec in INSTRUMENTS {
        let play = |block: usize| {
            let mut s = make_instrument(spec.kind, RATE).unwrap();
            let mut out = Vec::new();
            while out.len() < LONG {
                let n = block.min(LONG - out.len());
                let at = out.len();
                let events: Vec<_> = (at..at + n)
                    .filter(|f| f % 3_000 == 1_234)
                    .map(|f| NoteEvent {
                        frame: (f - at) as u32,
                        pitch: note(spec.kind) + (f / 6_000 % 3) as u8,
                        velocity: if f / 3_000 % 2 == 0 { 100 } else { 0 },
                    })
                    .collect();
                out.extend(render(&mut *s, &events, n));
            }
            out
        };
        let whole = play(512);
        assert!(whole.iter().any(|x| x.abs() > 0.01), "{}", spec.kind);
        for block in [1, 32, 77, 2_048] {
            let off = whole.iter().zip(play(block)).map(|(a, b)| (a - b).abs());
            let off = off.fold(0.0, f32::max);
            assert!(off < 1e-6, "{} at {block}: {off}", spec.kind);
        }
    }
}
