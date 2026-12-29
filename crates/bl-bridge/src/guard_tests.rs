use super::*;
use crate::{engine_song_blank, project_new};

const RATE: f64 = 48_000.0;

fn hear(e: &Ears, ch: &mut [Vec<f32>]) {
    let at: Vec<usize> = ch.iter_mut().map(|c| c.as_mut_ptr() as usize).collect();
    let n = ch.first().map_or(0, |c| c.len()) as u32;
    unsafe { e.rt_hear(&at, n, RATE) };
}

fn check(g: &StripGuard, x: f32) -> f32 {
    let (mut l, mut r) = (vec![x; 512], vec![x; 512]);
    unsafe { g.rt_check(l.as_mut_ptr(), r.as_mut_ptr(), 512, RATE) };
    l[511] + r[511]
}

/// A song, the engine's of it, and its rows' names in order.
fn song(lines: &[&str]) -> (Box<Project>, Box<EngineSong>) {
    let mut p = project_new().unwrap();
    for l in lines {
        p.run_command(l, 0).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
    let s = p.engine_song(&engine_song_blank());
    (p, s)
}

fn is_muted(p: &Project, name: &str) -> bool {
    let s = p.model().snapshot();
    s.walk().iter().any(|(_, n)| n.name == name && n.mute)
}

#[test]
fn the_sound_goes_through_untouched_until_it_is_turned_down() {
    let e = ears_new();
    let mut x = vec![vec![0.7f32; 4_096]; 2];
    hear(&e, &mut x);
    assert!(x.iter().flatten().all(|v| *v == 0.7));
    e.share().set_level(0.1);
    assert_eq!(e.level(), 0.1);
    hear(&e, &mut x);
    assert!(x.iter().all(|c| (c[4_095] - 0.07).abs() < 1e-6));
    assert!(!e.wants_a_look(0, false) && !e.is_shut());
}

#[test]
fn a_test_tone_is_turned_down_with_the_rest_and_ends() {
    let e = ears_new();
    let largest = |level: f32| {
        e.set_level(level);
        e.play_tone();
        let mut x = vec![vec![0.0f32; 60_000]; 2];
        hear(&e, &mut x);
        assert!(x[1][48_001..].iter().all(|v| *v == 0.0));
        x[0][5_000..].iter().fold(0.0f32, |m, v| m.max(v.abs()))
    };
    assert!((largest(1.0) - 0.2).abs() < 0.001);
    assert!((largest(0.1) - 0.02).abs() < 0.001);
}

#[test]
fn a_track_that_makes_no_sound_at_all_is_muted_named_and_can_be_brought_back() {
    let (mut p, s) = song(&["track.add audio Vox", "track.add audio \"My \\\"Synth\""]);
    let e = ears_new();
    let strips = [e.strip(), e.strip(), e.strip()];
    assert_eq!(check(&strips[1], f32::NAN), 0.0);
    assert!(e.wants_a_look(0, false) && strips[1].is_shut() && !e.is_shut());
    let shut: Vec<bool> = strips.iter().map(|s| s.is_shut()).collect();
    let b = p.who_was_it(&e, &s, &[0.0; 2], &shut, 0);
    assert!(
        b.muted && b.said.starts_with("\"My \"Synth\" makes"),
        "{}",
        b.said
    );
    assert!(is_muted(&p, "My \"Synth") && !is_muted(&p, "Vox"));
    // Said once, though the engine doesn't know yet, and it's still wrong.
    assert!(!e.wants_a_look(100, false) && e.wants_a_look(600, false));
    let b = p.who_was_it(&e, &s, &[0.0; 2], &shut, 600);
    assert!(!b.muted && b.said.is_empty());
    // One step back, as after any mute.
    p.run_command("undo", 0).unwrap();
    assert!(!is_muted(&p, "My \"Synth"));
    // Still wrong: again. Gone from the song: nothing left to look at.
    let b = p.who_was_it(&e, &s, &[0.0; 2], &shut, 1_200);
    assert!(b.muted);
    drop(strips);
    assert!(!e.wants_a_look(5_000, false));
}

#[test]
fn a_scream_is_blamed_on_the_loudest_or_on_nobody_and_said_once() {
    let (mut p, s) = song(&["track.add audio Vox", "track.add audio Synth"]);
    let e = ears_new();
    let scream = |e: &Ears| {
        let mut x = vec![vec![0.0, 90.0, -90.0, 50.0]; 2];
        hear(e, &mut x);
        assert!(x.iter().flatten().all(|v| *v == 0.0));
    };
    scream(&e);
    assert!(e.is_shut() && e.wants_a_look(0, false));
    let b = p.who_was_it(&e, &s, &[-6.0, -3.0], &[false; 3], 0);
    assert!(!b.muted && b.said.starts_with("Everything together"));
    let b = p.who_was_it(&e, &s, &[-6.0, -3.0], &[false; 3], 600);
    assert!(b.said.is_empty(), "{}", b.said);
    let b = p.who_was_it(&e, &s, &[-6.0, 39.0], &[false; 3], 1_200);
    assert!(
        b.muted && b.said.starts_with("\"Synth\" suddenly"),
        "{}",
        b.said
    );
    assert!(is_muted(&p, "Synth"));
    // Fine again for long enough: nothing to look at.
    for _ in 0..40 {
        hear(&e, &mut [vec![0.0; 480], vec![0.0; 480]]);
    }
    assert!(!e.is_shut() && !e.wants_a_look(2_000, false));
}

#[test]
fn the_master_is_named_too() {
    let (mut p, s) = song(&["track.add audio Vox"]);
    let e = ears_new();
    let b = p.who_was_it(&e, &s, &[0.0], &[false, true], 0);
    assert!(!b.muted && b.said.starts_with("A plugin on the master"));
    // Fewer or more numbers than rows, or none: no matter.
    for shut in [&[][..], &[true; 9]] {
        p.who_was_it(&e, &s, &[], shut, 0);
    }
}

#[test]
fn a_big_device_or_one_with_channels_off_is_guarded_whole() {
    let e = ears_new();
    let mut x = vec![vec![0.5f32; 64]; MOST_CHANNELS + 4];
    let mut at: Vec<usize> = x.iter_mut().map(|c| c.as_mut_ptr() as usize).collect();
    at[1] = 0;
    unsafe { e.rt_hear(&at, 64, RATE) };
    assert!(x[..MOST_CHANNELS].iter().flatten().all(|v| *v == 0.5));
    assert!(x[MOST_CHANNELS + 1..].iter().flatten().all(|v| *v == 0.0));
    unsafe { e.rt_hear(&[], 64, f64::NAN) };
}

#[test]
fn only_a_computers_own_speakers_and_an_open_microphone_howl() {
    for (output, input) in [
        ("MacBook Pro Speakers", "MacBook Pro Microphone"),
        ("Built-in Output", "Built-in Microphone"),
        (
            "Speakers (Realtek(R) Audio)",
            "Microphone Array (Realtek(R) Audio)",
        ),
        (
            "Speakers (High Definition Audio Device)",
            "Microphone (USB PnP)",
        ),
        ("iMac Speakers", "FaceTime HD Camera"),
    ] {
        assert!(would_howl(output, input), "{output}, {input}");
    }
    for (output, input) in [
        ("External Headphones", "MacBook Pro Microphone"),
        (
            "Headphones (Realtek(R) Audio)",
            "Microphone Array (Realtek(R) Audio)",
        ),
        (
            "Speakers (Scarlett 2i2 USB)",
            "Microphone (Scarlett 2i2 USB)",
        ),
        ("MacBook Pro Speakers", "Scarlett 2i2 USB"),
        ("default", "default"),
        ("", ""),
    ] {
        assert!(!would_howl(output, input), "{output}, {input}");
    }
}

#[test]
fn a_plugin_the_engine_silenced_is_asked_about_once_in_a_while() {
    let e = ears_new();
    assert!(!e.wants_a_look(0, false));
    // Nothing is shut: the engine did it. The first time is looked at now.
    assert!(e.wants_a_look(10, true));
    let (mut p, s) = song(&["track.add audio Vox"]);
    let blame = p.who_was_it(&e, &s, &[-100.0], &[true, false], 10);
    assert!(blame.muted && blame.said.contains("isn't sound"));
    // Still at it: not each time, and well again once it stops.
    assert!(!e.wants_a_look(40, true) && e.wants_a_look(600, true));
    assert!(e.wants_a_look(1_200, false) && !e.wants_a_look(1_700, false));
}
