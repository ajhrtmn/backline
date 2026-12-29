//! Performance budgets for Backline's own plugins, in release builds
//! (debug numbers mean nothing). Budget: one second of 48 kHz stereo
//! through any built-in in well under 1% of a core (10 ms), the
//! multiband included. `BL_PERF_SLACK` multiplies the budget on slow
//! machines (CI). Run one at a time: side by side they slow each other.

use std::time::Instant;

/// The quickest of three goes, in ms: the work is the same each time, so
/// anything slower is the machine doing something else.
fn best_of_three(mut one: impl FnMut() -> f64) -> f64 {
    (0..3).map(|_| one()).fold(f64::INFINITY, f64::min)
}

fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

#[test]
#[ignore = "performance budget: run in release"]
fn every_built_in_runs_a_second_of_stereo_in_under_ten_ms() {
    for s in bl_dsp::CATALOG
        .iter()
        .filter(|s| s.host == bl_dsp::Host::Backline)
    {
        let ms = best_of_three(|| {
            let mut p = bl_dsp::make(s.kind, 48_000.0).unwrap();
            let mut l = vec![0.0f32; 512];
            let mut r = vec![0.0f32; 512];
            let mut phase = 0.0f32;
            let start = Instant::now();
            for _ in 0..(48_000 / 512) {
                for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                    *a = 0.5 * phase.sin();
                    *b = *a;
                    phase += 0.13;
                }
                p.process(&mut [&mut l, &mut r]);
            }
            start.elapsed().as_secs_f64() * 1e3
        });
        println!("{}: {ms:.2} ms per second of stereo", s.kind);
        assert!(ms < 10.0 * slack(), "{} took {ms:.2} ms", s.kind);
    }
}

/// The worst case a song can hold: every built-in with four modulators
/// moving eight settings each, looked at every control step. Same budget as
/// without them (10 ms per second of stereo).
#[test]
#[ignore = "performance budget: run in release"]
fn every_built_in_stays_in_budget_with_all_its_modulators_running() {
    use bl_dsp::{peak_of, ModRack, MODULATORS};
    for s in bl_dsp::CATALOG
        .iter()
        .filter(|s| s.host == bl_dsp::Host::Backline)
    {
        let ms = best_of_three(|| {
            let mut p = bl_dsp::make(s.kind, 48_000.0).unwrap();
            let mut rack = ModRack::new(48_000.0);
            let all: Vec<(usize, f32)> = (0..s.params.len()).map(|i| (i, 0.3)).take(8).collect();
            for k in 0..4 {
                rack.add(s.params, MODULATORS[k % 3].kind, &[], &all);
            }
            let base = s.defaults();
            let mut l = vec![0.0f32; 512];
            let mut r = vec![0.0f32; 512];
            let mut phase = 0.0f32;
            let start = Instant::now();
            for block in 0..(48_000 / 512) {
                for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                    *a = 0.5 * phase.sin();
                    *b = *a;
                    phase += 0.13;
                }
                rack.place(block * 512);
                let mut done = 0;
                while done < 512 {
                    let len = rack.step_len(512 - done);
                    let mut ch = [&mut l[done..done + len], &mut r[done..done + len]];
                    rack.hear(peak_of(&ch), len);
                    rack.step(
                        len,
                        |s| bl_dsp::Beats::steady(s, 120.0, 4.0),
                        |i| base[i],
                        |i, v| p.set(i, v),
                    );
                    p.process(&mut ch);
                    done += len;
                }
            }
            start.elapsed().as_secs_f64() * 1e3
        });
        println!("{} modulated: {ms:.2} ms per second of stereo", s.kind);
        assert!(ms < 10.0 * slack(), "{} took {ms:.2} ms", s.kind);
    }
}

/// Every instrument with a full 16 notes held, with and without all its
/// modulators: a second of stereo in 4% of a core (40 ms).
#[test]
#[ignore = "performance budget: run in release"]
fn every_instrument_plays_sixteen_modulated_notes_in_budget() {
    use bl_dsp::{peak_of, ModRack, NoteEvent, MODULATORS};
    for s in bl_dsp::INSTRUMENTS {
        let movable: Vec<(usize, f32)> = (0..s.params.len())
            .filter(|i| s.params[*i].can_modulate())
            .map(|i| (i, 0.3))
            .collect();
        for modulated in [false, true] {
            let ms = best_of_three(|| {
                let mut inst = bl_dsp::make_instrument(s.kind, 48_000.0).unwrap();
                let mut rack = ModRack::new(48_000.0);
                if modulated {
                    for k in 0..4 {
                        let some: Vec<_> = movable
                            .iter()
                            .copied()
                            .cycle()
                            .skip(k * 4)
                            .take(8)
                            .collect();
                        rack.add(s.params, MODULATORS[k % 3].kind, &[], &some);
                    }
                }
                let notes: Vec<NoteEvent> =
                    (0..16).map(|k| NoteEvent::on(0, 36 + k * 2, 100)).collect();
                let base = s.defaults();
                let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
                let start = Instant::now();
                for block in 0..(48_000 / 512) {
                    rack.place(block * 512);
                    let mut done = 0;
                    while done < 512 {
                        let len = if modulated {
                            rack.step_len(512 - done)
                        } else {
                            512
                        };
                        let events = if block == 0 && done == 0 {
                            &notes[..]
                        } else {
                            &[]
                        };
                        let mut ch = [&mut l[done..done + len], &mut r[done..done + len]];
                        rack.step(
                            len,
                            |s| bl_dsp::Beats::steady(s, 120.0, 4.0),
                            |i| base[i],
                            |i, v| inst.set(i, v),
                        );
                        inst.render(events, &mut ch);
                        rack.hear(peak_of(&ch), len);
                        done += len;
                    }
                }
                start.elapsed().as_secs_f64() * 1e3
            });
            let how = if modulated { "modulated" } else { "plain" };
            println!(
                "{} {how}: {ms:.2} ms per second of stereo, 16 notes",
                s.kind
            );
            assert!(ms < 40.0 * slack(), "{} {how} took {ms:.2} ms", s.kind);
        }
    }
}

/// Automation alone (ADR-0014): 64 tracks with 8 lanes of 1,000 points, all
/// moving, are read for a block of 256 frames in under 5% of it (0.27 ms),
/// on one core: a fader, a pan and a mute on the gain stage, and five
/// settings.
#[test]
#[ignore = "performance budget: run in release"]
fn sixty_four_tracks_of_automation_take_under_a_twentieth_of_a_block() {
    use bl_dsp::automation::{Curve, Knot, Shape, Travel};
    use bl_dsp::{GainStage, StripGains, MOD_STEP};
    use std::sync::Arc;
    let shapes = [Shape::Linear, Shape::Fast, Shape::SCurve, Shape::Stairs(6)];
    let lane = |travel: Travel, k: usize| {
        let knot = |i: usize| Knot {
            frame: (i * 960 + k) as f64,
            pos: ((i * 7 + k) % 10) as f64 / 10.0,
            shape: shapes[(i + k) % 4],
            bend: 0.2,
            part: None,
        };
        Arc::new(Curve::new(travel, (0..1000).map(knot)).unwrap())
    };
    let specs = bl_dsp::CATALOG.iter().flat_map(|s| s.params);
    let specs: Vec<_> = specs.filter(|p| p.can_modulate()).collect();
    let tracks: Vec<(StripGains, Vec<Arc<Curve>>)> = (0..64)
        .map(|t| {
            let g = StripGains {
                level: Some(lane(Travel::Level { top: 12.0 }, t)),
                pan_lane: Some(lane(Travel::Pan, t + 1)),
                mute: Some(lane(Travel::Switch, t + 2)),
                rate: 48_000.0,
                ..Default::default()
            };
            let of = |i: usize| lane(Travel::Setting(specs[(t * 5 + i) % specs.len()]), t + i);
            (g, (0..5).map(of).collect())
        })
        .collect();
    let blocks = 1_000;
    let ms = best_of_three(|| {
        let mut stages: Vec<GainStage> = (0..64).map(|_| GainStage::new(48_000.0)).collect();
        let mut hints = vec![[0usize; 5]; 64];
        let mut sum = 0.0;
        let (mut l, mut r) = (vec![0.5f32; 256], vec![0.5f32; 256]);
        let start = Instant::now();
        for b in 0..blocks {
            let at = b * 256;
            for (((g, lanes), s), h) in tracks.iter().zip(&mut stages).zip(&mut hints) {
                l.fill(0.5);
                r.fill(0.5);
                s.process(g, at as i64, true, false, &mut [&mut l, &mut r]);
                for (c, h) in lanes.iter().zip(h) {
                    for step in 0..256 / MOD_STEP {
                        sum += c.value((at + step * MOD_STEP) as f64, h);
                    }
                }
            }
        }
        assert!(sum.is_finite() && l[0].is_finite());
        start.elapsed().as_secs_f64() * 1e3 / blocks as f64
    });
    let block = 256.0 / 48.0;
    println!("{ms:.3} ms a block, {:.1}% of it", 100.0 * ms / block);
    assert!(ms < 0.05 * block * slack(), "{ms:.3} ms");
}

/// M6 piece 8b: a blend costs under 2 µs a block of 128 frames, whatever
/// the plugin's delay, and nothing to speak of at 100 %.
#[test]
#[ignore = "performance budget: run in release"]
fn a_blend_takes_under_two_microseconds_a_block() {
    const BLOCKS: usize = 20_000;
    let at = |late: usize, wet: f32| {
        let mut line = bl_dsp::DryLine::new(late, 128, 48_000.0);
        let mut fade = bl_dsp::Fade::new(48_000.0);
        let (mut l, mut r) = ([0.3f32; 128], [-0.2f32; 128]);
        let ms = best_of_three(|| {
            let start = Instant::now();
            for _ in 0..BLOCKS {
                if !fade.rests_at(wet) {
                    line.hear(&[&mut l, &mut r]);
                    line.cross(&mut [&mut l, &mut r], 0, &mut fade, wet);
                }
                std::hint::black_box((&mut l, &mut r));
            }
            start.elapsed().as_secs_f64() * 1e3
        });
        ms * 1e3 / BLOCKS as f64
    };
    for late in [0, 64, 4_096, 480_000] {
        let us = at(late, 0.5);
        println!("a blend, plugin {late} frames late: {us:.3} us a block of 128");
        assert!(us < 2.0 * slack(), "{late}: {us:.3} us");
    }
    let us = at(4_096, 1.0);
    println!("at 100 %: {us:.4} us");
    assert!(us < 0.02 * slack(), "{us:.4} us");
}

/// Compare by ear: idle in every song, and while it plays two sides.
#[test]
#[ignore = "performance budget: run in release"]
fn the_compare_deck_takes_under_two_microseconds_a_block_and_nothing_unused() {
    use bl_dsp::deck::{Deck, Hear, Player, PIECE, WHOLE};
    const BLOCKS: usize = 20_000;
    let d = Deck::default();
    let frames = vec![0.1f32; PIECE * 2];
    for reel in &d.reels[WHOLE] {
        for p in 0..4 {
            assert!(reel.fill(p, &frames, &[]));
        }
        reel.rendered(0, 4 * PIECE as i64, None);
    }
    let mut p = Player::default();
    let mut at = |hear: Hear, flip: bool| {
        let (mut l, mut r) = ([0.3f32; 128], [-0.2f32; 128]);
        let ms = best_of_three(|| {
            let start = Instant::now();
            for k in 0..BLOCKS {
                d.hear(if flip && k % 2 == 0 { Hear::A } else { hear });
                let song = (k % 1_000) as i64 * 128;
                p.render(&d, &mut l, Some(&mut r), Some(song));
                std::hint::black_box((&mut l, &mut r));
            }
            start.elapsed().as_secs_f64() * 1e3
        });
        ms * 1e3 / BLOCKS as f64
    };
    for (what, hear, flip, budget) in [
        ("unused", Hear::Song, false, 0.05),
        ("A or B", Hear::B, false, 2.0),
        ("the difference", Hear::Difference, false, 2.0),
        ("switched in every block", Hear::B, true, 2.0),
    ] {
        let us = at(hear, flip);
        println!("compare by ear, {what}: {us:.3} us a block of 128");
        assert!(us < budget * slack(), "{what}: {us:.3} us");
    }
}

/// The guard and the listening level at the device, and the guards on the
/// strips of a big song: together under 0.1% of a core.
#[test]
#[ignore = "performance budget: run in release"]
fn the_guards_and_the_listening_level_take_under_a_thousandth_of_a_core() {
    use bl_dsp::guard::{Guard, Listening, DEVICE_CEILING, STRIP_CEILING};
    const BLOCKS: usize = 20_000;
    let timed = |ceiling: f32, level: f32, bad: bool| {
        let mut g = Guard::new(48_000.0, ceiling);
        let mut turned = Listening::new(48_000.0, level);
        let ms = best_of_three(|| {
            let start = Instant::now();
            for k in 0..BLOCKS {
                let (mut l, mut r) = ([0.3f32; 128], [-0.2f32; 128]);
                if bad && k % 8 == 0 {
                    l[5] = f32::NAN;
                }
                std::hint::black_box((&mut l, &mut r));
                g.process(&mut [&mut l, &mut r]);
                turned.process(&mut [&mut l, &mut r]);
                std::hint::black_box((&mut l, &mut r));
            }
            start.elapsed().as_secs_f64() * 1e3
        });
        assert_eq!(g.is_shut(), bad);
        ms * 1e3 / BLOCKS as f64
    };
    // A block of 128 is 2,667 us long.
    let device = timed(DEVICE_CEILING, 0.1, false);
    let strip = timed(STRIP_CEILING, 1.0, false);
    let all = device + 64.0 * strip;
    println!("the device's end {device:.3} us, a strip's guard {strip:.4} us, with 64 tracks {all:.2} us a block of 128: {:.4}% of a core", all / 26.67);
    assert!(all < 2.667 * slack(), "{all:.2} us");
    let shut = timed(DEVICE_CEILING, 0.1, true);
    println!("while it keeps a scream out: {shut:.3} us");
    assert!(shut < 2.667 * slack(), "{shut:.2} us");
}
