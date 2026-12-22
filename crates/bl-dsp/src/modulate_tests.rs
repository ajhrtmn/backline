use super::*;
use crate::{instrument_spec, spec, CATALOG, INSTRUMENTS};

const RATE: f64 = 48_000.0;

fn gain() -> &'static [ParamSpec] {
    spec("utility").unwrap().params // gain is setting 0: -48..24 dB
}

fn values(kind: &str, set: &[(&str, f32)]) -> Vec<f32> {
    let s = modulator_spec(kind).unwrap();
    let mut v = s.defaults();
    for (id, x) in set {
        v[s.param(id).unwrap().0] = *x;
    }
    v
}

fn choice(kind: &str, id: &str, name: &str) -> f32 {
    match modulator_spec(kind).unwrap().param(id).unwrap().1.law {
        Law::Choice(c) => c.iter().position(|x| *x == name).unwrap() as f32,
        _ => panic!("not a choice"),
    }
}

/// A song at 120 in 4/4.
fn song(seconds: f64) -> Beats {
    Beats::steady(seconds, 120.0, 4.0)
}

/// Run `frames` in blocks of `block`, hearing `sound`, and return the moved
/// setting's position for every frame.
fn run(r: &mut ModRack, from: i64, frames: usize, block: usize, sound: f32) -> Vec<f32> {
    run_in(song, r, from, frames, block, sound)
}

fn run_in(
    song: fn(f64) -> Beats,
    r: &mut ModRack,
    from: i64,
    frames: usize,
    block: usize,
    sound: f32,
) -> Vec<f32> {
    let mut out = Vec::new();
    while out.len() < frames {
        let n = block.min(frames - out.len());
        r.place(from + out.len() as i64);
        let mut done = 0;
        while done < n {
            let len = r.step_len(n - done);
            r.hear(sound, len);
            r.step(len, song, |_| -12.0, |_, _| ());
            let pos = r.positions().next().unwrap().1;
            out.extend(std::iter::repeat_n(pos, len));
            done += len;
        }
    }
    out
}

fn rack(kind: &str, set: &[(&str, f32)], depth: f32) -> ModRack {
    let mut r = ModRack::new(RATE);
    assert!(r.add(gain(), kind, &values(kind, set), &[(0, depth)]));
    r
}

#[test]
fn the_catalogue_of_modulators_is_sound() {
    for s in MODULATORS {
        for p in s.params {
            assert!(p.min < p.max && (p.min..=p.max).contains(&p.default));
            if let Law::Choice(c) = p.law {
                assert_eq!(c.len() as f32 - 1.0, p.max, "{}.{}", s.kind, p.id);
            }
        }
    }
    assert_eq!(MOD_LENGTHS.len(), DIVISIONS.len());
}

#[test]
fn every_settings_travel_goes_there_and_back() {
    for s in CATALOG.iter().chain(INSTRUMENTS) {
        for p in s.params.iter().filter(|p| p.can_modulate()) {
            for k in 0..=20 {
                let pos = k as f32 / 20.0;
                let back = p.to_pos(p.from_pos(pos));
                assert!((back - pos).abs() < 1e-3, "{}.{} {pos}", s.kind, p.id);
            }
            assert!((p.min..=p.max).contains(&p.from_pos(f32::NAN)));
        }
    }
}

#[test]
fn an_lfo_in_time_repeats_every_beat_and_swings_by_its_depth() {
    // 120 BPM: a quarter note is 24,000 frames. Gain -12 sits at half way.
    let mut r = rack("lfo", &[], 0.25);
    let x = run(&mut r, 0, 48_000, 512, 0.0);
    let (min, max) = x
        .iter()
        .fold((1.0f32, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!((min - 0.25).abs() < 0.001 && (max - 0.75).abs() < 0.001);
    for k in (0..24_000).step_by(997) {
        assert!((x[k] - x[k + 24_000]).abs() < 1e-3, "frame {k}");
    }
    assert!((x[6_000] - 0.75).abs() < 0.001, "a sine goes up first");
}

#[test]
fn the_buffer_size_and_where_you_start_make_no_difference_to_an_lfo() {
    for (shape, name) in SHAPES.iter().enumerate() {
        let set = [("shape", shape as f32), ("phase", 77.0)];
        let whole = run(&mut rack("lfo", &set, 0.5), 0, 40_000, 512, 0.0);
        for block in [1, 17, 64, 480, 4_096] {
            let other = run(&mut rack("lfo", &set, 0.5), 0, 40_000, block, 0.0);
            let differs = whole.iter().zip(&other).position(|(a, b)| a != b);
            assert_eq!(differs, None, "{name} in blocks of {block}");
        }
        // From 32 frames in on a step line: the same song from there.
        let late = run(&mut rack("lfo", &set, 0.5), 9_600, 30_400, 512, 0.0);
        assert!(whole[9_600..] == late[..], "{name}");
    }
}

#[test]
fn bars_follow_the_meter_and_free_rates_dont_follow_the_tempo() {
    let bar = choice("lfo", "length", "1 bar");
    let mut r = rack("lfo", &[("length", bar), ("shape", 2.0)], 0.5);
    // 3/4: a bar is 72,000 frames.
    let x = run_in(
        |s| Beats::steady(s, 120.0, 3.0),
        &mut r,
        0,
        80_000,
        512,
        0.0,
    );
    let drop = (1..x.len()).find(|&i| x[i] < x[i - 1] - 0.5).unwrap();
    assert!((drop as i64 - 72_000).abs() <= MOD_STEP as i64, "{drop}");

    let free = [("sync", 0.0), ("rate", 2.0)];
    let a = run(&mut rack("lfo", &free, 0.5), 0, 9_000, 512, 0.0);
    let mut fast = rack("lfo", &free, 0.5);
    let song = |s| Beats::steady(s, 200.0, 4.0);
    assert!(a == run_in(song, &mut fast, 0, 9_000, 512, 0.0));
}

#[test]
fn one_way_only_adds() {
    let x = run(&mut rack("lfo", &[("way", 1.0)], 0.5), 0, 24_000, 512, 0.0);
    assert!(x.iter().all(|v| *v >= 0.4999), "from the knob up");
    assert!(x.iter().any(|v| *v > 0.99));
}

#[test]
fn a_stopped_song_lets_modulators_run_on() {
    let mut r = rack("lfo", &[], 0.5);
    r.place(0);
    let mut seen = Vec::new();
    for _ in 0..400 {
        let n = r.step_len(64);
        r.step(n, song, |_| -12.0, |_, v| seen.push(v));
    }
    let moved = seen.iter().any(|v| *v > 0.0) && seen.windows(2).any(|w| w[0] != w[1]);
    assert!(moved);
}

#[test]
fn the_sound_sets_an_envelope_off_once_and_lets_it_go() {
    let set = [("attack", 10.0), ("sustain", 50.0), ("decay", 50.0)];
    let mut r = rack("envelope", &set, 0.5);
    let quiet = run(&mut r, 0, 4_800, 256, 0.001);
    assert!(quiet.iter().all(|v| (*v - 0.5).abs() < 1e-4));
    let loud = run(&mut r, 4_800, 24_000, 256, 0.5);
    let top = loud.iter().cloned().fold(0.0, f32::max);
    assert!(top > 0.99, "{top}");
    assert!((loud[23_999] - 0.75).abs() < 0.01, "rests at its sustain");
    let after = run(&mut r, 28_800, 48_000, 256, 0.0);
    assert!((after[47_999] - 0.5).abs() < 0.001);
}

#[test]
fn a_low_note_doesnt_set_the_sound_trigger_off_again_every_cycle() {
    // A 30 Hz sine, heard step by step: its quiet moments aren't a stop.
    let mut r = rack("envelope", &[("attack", 1.0), ("decay", 40.0)], 0.5);
    let mut starts = 0;
    let mut last = 0.5;
    let mut rising = false;
    for k in 0..3_000 {
        let t = (k * MOD_STEP) as f32 / RATE as f32;
        r.hear(0.2 * (t * 30.0 * std::f32::consts::TAU).sin(), MOD_STEP);
        r.step(MOD_STEP, song, |_| -12.0, |_, _| ());
        let v = r.positions().next().unwrap().1;
        if v > last + 0.01 && !rising {
            starts += 1;
        }
        rising = v > last;
        last = v;
    }
    assert_eq!(starts, 1);
}

#[test]
fn the_beat_sets_an_envelope_off_every_length() {
    let set = [("trigger", 1.0), ("attack", 0.5), ("decay", 60.0)];
    let x = run(&mut rack("envelope", &set, 0.5), 0, 96_000, 512, 0.0);
    let hits: Vec<usize> = (1..x.len())
        .filter(|&i| x[i] > 0.9 && x[i - 1] <= 0.9)
        .collect();
    // The first is at frame 0: this attack is shorter than one step.
    assert!(x[0] > 0.9);
    assert_eq!(hits.len(), 3, "{hits:?}");
    assert!(hits[0].abs_diff(24_000) <= MOD_STEP);
}

#[test]
fn notes_set_an_envelope_off_hold_it_and_let_it_go() {
    let set = [("trigger", 2.0), ("attack", 1.0), ("sustain", 100.0)];
    let mut r = rack("envelope", &set, 0.5);
    let go = |r: &mut ModRack, steps: usize| {
        for _ in 0..steps {
            r.step(MOD_STEP, song, |_| -12.0, |_, _| ());
        }
        r.positions().next().unwrap().1
    };
    assert_eq!(go(&mut r, 50), 0.5);
    r.note(true);
    r.note(true);
    assert!(go(&mut r, 200) > 0.99);
    r.note(false);
    assert!(go(&mut r, 200) > 0.99, "one key is still down");
    r.note(false);
    assert!(go(&mut r, 2_000) < 0.51);
    r.note(false); // one off too many
    r.note(true);
    assert!(go(&mut r, 200) > 0.99, "still counts right after it");
    r.notes_off();
    assert!(go(&mut r, 2_000) < 0.51);
}

#[test]
fn a_follower_moves_with_the_level_between_its_two_ends() {
    let at = |amp: f32| {
        let mut r = rack("follower", &[("low", -40.0), ("high", -20.0)], 0.5);
        *run(&mut r, 0, 48_000, 512, amp).last().unwrap()
    };
    assert!((at(0.001) - 0.5).abs() < 0.001, "under the low end");
    assert!((at(0.0316) - 0.75).abs() < 0.01, "half way, -30 dB");
    assert!((at(1.0) - 1.0).abs() < 0.001, "over the high end");
}

#[test]
fn modulators_on_one_setting_add_up_and_stay_in_range() {
    let square = values("lfo", &[("shape", 4.0)]);
    let mut r = ModRack::new(RATE);
    for depth in [0.2, 0.1, -0.05] {
        assert!(r.add(gain(), "lfo", &square, &[(0, depth)]));
    }
    r.place(0);
    r.step(32, song, |_| -12.0, |i, _| assert_eq!(i, 0));
    let pos = r.positions().next().unwrap().1;
    assert!((pos - 0.75).abs() < 1e-5, "{pos}");
    for _ in 0..3 {
        r.add(gain(), "lfo", &square, &[(0, 1.0)]);
    }
    r.step(32, song, |_| -12.0, |_, v| assert!(v <= 24.0));
    assert_eq!(r.positions().next().unwrap().1, 1.0);
}

#[test]
fn switches_choices_and_strangers_are_left_alone() {
    let mut r = ModRack::new(RATE);
    assert!(!r.add(gain(), "wobbler", &[], &[(0, 1.0)]));
    // Polarity L is a switch; 99 isn't there; NaN is no depth.
    assert!(r.add(gain(), "lfo", &[], &[(1, 1.0), (99, 1.0), (0, f32::NAN)]));
    assert!(r.is_empty());
}

/// Hostile everything: rates, values, positions, tempo, sound, step sizes.
#[test]
fn a_rack_survives_hostile_input() {
    let odd = [f32::NAN, f32::INFINITY, -1e30, 1e30, 0.0];
    let params = instrument_spec("synth").unwrap().params;
    for rate in [f64::NAN, 0.0, 44_100.0, 1e12] {
        for s in MODULATORS {
            for o in odd {
                let mut r = ModRack::new(rate);
                let all: Vec<(usize, f32)> = (0..40).map(|i| (i, o)).collect();
                r.add(params, s.kind, &[o; 3], &all);
                r.add(params, s.kind, &[o; 50], &[(5, 1.0), (5, -1.0)]);
                for at in [i64::MIN, -1, 0, 31, i64::MAX] {
                    r.place(at);
                    for left in [0, 1, 33, usize::MAX] {
                        let n = r.step_len(left);
                        assert!(n <= MOD_STEP && (n > 0 || left == 0));
                        r.hear(o, n);
                        r.note(at > 0);
                        r.step(
                            n,
                            |s| Beats::steady(s, f64::from(o), f64::from(o)),
                            |_| o,
                            |i, v| {
                                assert!((params[i].min..=params[i].max).contains(&v));
                            },
                        );
                    }
                }
                r.reset();
            }
        }
    }
}
