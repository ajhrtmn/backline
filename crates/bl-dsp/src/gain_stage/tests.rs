use super::*;
use crate::automation::{Knot, Shape, Travel};

const LEVEL: Travel = Travel::Level { top: 12.0 };

fn lane(travel: Travel, points: &[(f64, f64, Shape)]) -> Option<Arc<Curve>> {
    let knot = |&(frame, v, shape): &(f64, f64, Shape)| Knot {
        frame,
        pos: travel.to_pos(v),
        shape,
        bend: 0.0,
        part: None,
    };
    Curve::new(travel, points.iter().map(knot)).map(Arc::new)
}

/// Everything at once: a level that moves and jumps, a pan and a mute.
fn busy() -> StripGains {
    StripGains {
        level: lane(
            LEVEL,
            &[
                (100.0, 0.0, Shape::SCurve),
                (9_000.0, -30.0, Shape::Hold),
                (12_345.0, 6.0, Shape::Stairs(5)),
                (30_000.0, -90.0, Shape::Fast),
                (40_000.0, 0.0, Shape::Linear),
            ],
        ),
        pan_lane: lane(
            Travel::Pan,
            &[(0.0, -1.0, Shape::Linear), (48_000.0, 1.0, Shape::Linear)],
        ),
        mute: lane(
            Travel::Switch,
            &[
                (0.0, 0.0, Shape::Linear),
                (20_000.0, 1.0, Shape::Linear),
                (22_001.0, 0.0, Shape::Linear),
            ],
        ),
        rate: 48_000.0,
        ..Default::default()
    }
}

/// The gain itself: what a steady 1 becomes, left and right.
fn play(
    s: &mut GainStage,
    g: &StripGains,
    from: i64,
    frames: usize,
    block: usize,
) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    while out.len() < frames {
        let n = block.min(frames - out.len());
        let (mut l, mut r) = (vec![1.0f32; n], vec![1.0f32; n]);
        s.process(
            g,
            from + out.len() as i64,
            true,
            false,
            &mut [&mut l, &mut r],
        );
        out.extend(l.iter().zip(&r).map(|(l, r)| [*l, *r]));
    }
    out
}

#[test]
fn it_is_the_same_at_any_buffer_size_and_after_a_jump() {
    let g = busy();
    let whole = play(&mut GainStage::new(48_000.0), &g, 0, 48_000, 48_000);
    for block in [1, 7, 32, 33, 512, 2048] {
        let got = play(&mut GainStage::new(48_000.0), &g, 0, 48_000, block);
        assert!(got == whole, "in blocks of {block}");
    }
    // Started somewhere else, and jumped to from somewhere else.
    for from in [1usize, 9_000, 12_345 - 7, 21_990, 39_999] {
        let got = play(&mut GainStage::new(48_000.0), &g, from as i64, 5000, 256);
        assert!(got[..] == whole[from..from + 5000], "from {from}");
        let mut s = GainStage::new(48_000.0);
        play(&mut s, &g, 3, 700, 256);
        let got = play(&mut s, &g, from as i64, 5000, 256);
        assert!(got[240..] == whole[from + 240..from + 5000], "to {from}");
    }
}

#[test]
fn without_lanes_it_is_a_fader_and_a_pan() {
    for (db, pan) in [(0.0, 0.0), (-6.0, 0.3), (12.0, -1.0), (-99.0, 1.0)] {
        let g = StripGains::fixed(db, pan);
        let got = play(&mut GainStage::new(48_000.0), &g, 0, 100, 64);
        let level = 10f64.powf(db / 20.0);
        for [l, r] in got {
            assert!((f64::from(l) - level * (1.0 - pan)).abs() < 1e-6);
            assert!((f64::from(r) - level * (1.0 + pan)).abs() < 1e-6);
        }
    }
    for db in [-100.0, -144.0, f64::NEG_INFINITY, f64::NAN] {
        let got = play(
            &mut GainStage::new(48_000.0),
            &StripGains::fixed(db, 0.0),
            0,
            9,
            9,
        );
        assert_eq!(got[8], [0.0, 0.0], "{db}");
    }
    // At 0 dB nothing is touched, whatever is in it.
    let mut x = [0.1f32, -3.0, f32::MIN_POSITIVE];
    let was = x;
    GainStage::new(48_000.0).process(&StripGains::fixed(0.0, 0.0), 0, true, false, &mut [&mut x]);
    assert_eq!(x, was);
}

/// The most the gain moves in one frame, and in how it moves.
fn steepest(g: &[[f32; 2]]) -> f32 {
    g.windows(2)
        .map(|w| (w[1][0] - w[0][0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_full_jump_is_a_short_fade_that_is_over_when_it_comes() {
    let to = |a, b| StripGains {
        level: lane(LEVEL, &[(0.0, a, Shape::Hold), (4_800.0, b, Shape::Hold)]),
        rate: 48_000.0,
        ..Default::default()
    };
    let up = play(
        &mut GainStage::new(48_000.0),
        &to(-144.0, 0.0),
        0,
        9_600,
        256,
    );
    assert_eq!(up[4_800 - 9 * 32][0], 0.0);
    assert_eq!(up[4_800][0], 1.0);
    assert!(steepest(&up) < 1.0 / 150.0, "{}", steepest(&up));
    let down = play(
        &mut GainStage::new(48_000.0),
        &to(0.0, -144.0),
        0,
        9_600,
        256,
    );
    assert_eq!((down[4_800 - 9 * 32][0], down[4_800][0]), (1.0, 0.0));
    assert!(steepest(&down) < 1.0 / 150.0);
}

#[test]
fn moves_by_hand_jumps_and_stops_all_go_on_from_what_was_heard() {
    let mut s = GainStage::new(48_000.0);
    let g = busy();
    let loud = StripGains::fixed(0.0, 0.0);
    let mut heard: Vec<[f32; 2]> = Vec::new();
    let mut go = |g: &StripGains, at: i64, rolls: bool, changed: bool| {
        for i in 0..4 {
            let (mut l, mut r) = (vec![1.0f32; 100], vec![1.0f32; 100]);
            let at = if rolls { at + i * 100 } else { at };
            s.process(g, at, rolls, changed && i == 0, &mut [&mut l, &mut r]);
            heard.extend(l.iter().zip(&r).map(|(l, r)| [*l, *r]));
        }
    };
    go(&g, 0, true, false);
    go(&g, 13_000, true, false); // a jump
    go(&g, 13_400, false, false); // stopped there
    go(&g, 13_400, true, false); // and on
    go(&loud, 13_800, true, true); // no lanes any more
    go(&StripGains::fixed(-144.0, 1.0), 14_200, true, true);
    go(&StripGains::fixed(-144.0, 1.0), 99, false, false);
    go(&g, 20_100, false, true);
    let most = steepest(&heard);
    assert!(most < 0.02, "{most}");
}

#[test]
fn a_fader_moved_by_hand_gets_there_in_50_ms() {
    let mut s = GainStage::new(48_000.0);
    play(&mut s, &StripGains::fixed(0.0, 0.0), 0, 480, 480);
    let mut x = vec![1.0f32; 4_800];
    let to = StripGains::fixed(-144.0, 0.0);
    s.process(&to, 480, true, true, &mut [&mut x]);
    assert!((x[1_199] - 0.5).abs() < 0.001, "{}", x[1_199]);
    assert!(x[2_398] > 0.0 && x[2_399] == 0.0);
}

#[test]
fn a_song_at_another_rate_keeps_its_places() {
    let g = StripGains {
        level: lane(
            LEVEL,
            &[(0.0, 0.0, Shape::Hold), (48_000.0, -144.0, Shape::Hold)],
        ),
        rate: 48_000.0,
        ..Default::default()
    };
    for rate in [8_000.0, 44_100.0, 96_000.0, 768_000.0] {
        let one = rate as i64;
        let got = play(&mut GainStage::new(rate), &g, one - 4_000, 8_000, 512);
        assert_eq!((got[0][0], got[4_032][0]), (1.0, 0.0), "at {rate}");
        assert!(got[3_900 - (0.0055 * rate).min(3_800.0) as usize][0] > 0.99);
    }
}

#[test]
fn nothing_odd_comes_out_whatever_goes_in() {
    let odd = [f64::NAN, f64::INFINITY, -f64::INFINITY, 1e300, -1e300, 0.0];
    for a in odd {
        for b in odd {
            let g = StripGains {
                rate: b,
                level_db: a.min(12.0),
                pan: b,
                level: lane(LEVEL, &[(a, b, Shape::Linear), (b, a, Shape::Fast)]),
                ..Default::default()
            };
            let mut s = GainStage::new(a);
            for at in [i64::MIN, -1, 0, i64::MAX] {
                let (mut l, mut r, mut c) = ([1.0f32; 70], [1.0f32; 70], [1.0f32; 70]);
                s.process(&g, at, at != 0, at == 0, &mut [&mut l, &mut r, &mut c]);
                s.process(&g, at, at != 0, at == 0, &mut []);
                for x in l.iter().chain(&r).chain(&c) {
                    assert!((0.0..=8.0).contains(x), "{x} for {a} {b}");
                }
            }
        }
    }
}

/// A hand on a control goes before its lane: heard at once, and gone when
/// it's let go. One that trims moves the lane it finds.
#[test]
fn a_hand_goes_before_the_lane() {
    use crate::hands::{Hands, How, Key, Table};
    let hands = Arc::new(Hands::default());
    let key = Key::of("vox fader");
    let g = StripGains {
        hands: Table(Some(hands.clone())),
        keys: [key, Key::of("vox pan"), Key::of("vox mute")],
        level: lane(LEVEL, &[(0.0, -20.0, Shape::Linear)]),
        rate: 48_000.0,
        ..Default::default()
    };
    let level = |db: f64| crate::db_to_gain(db as f32);
    let mut s = GainStage::new(48_000.0);
    let mut at = 0;
    let mut settled = |s: &mut GainStage| {
        at += 4_800;
        play(s, &g, at, 4_800, 512).last().unwrap()[0]
    };
    let near = |a: f32, b: f32| (a / b - 1.0).abs() < 1e-3;
    assert!(near(settled(&mut s), level(-20.0)));
    let pos = |db: f64| LEVEL.to_pos(db) as f32;
    let grip = hands.hold(key, How::default(), (pos(-6.0), -6.0)).unwrap();
    assert!(near(settled(&mut s), level(-6.0)));
    hands.move_to(grip, (pos(-3.0), -3.0));
    assert!(near(settled(&mut s), level(-3.0)));
    hands.let_go(grip);
    assert!(near(settled(&mut s), level(-20.0)));
    let trims = How {
        trims: true,
        ..How::default()
    };
    let up = pos(-10.0) - pos(-20.0);
    let grip = hands.hold(key, trims, (up, -10.0)).unwrap();
    assert!(near(settled(&mut s), level(-10.0)));
    // A mute under a hand is a mute.
    let mute = hands.hold(g.keys[2], How::default(), (1.0, 1.0)).unwrap();
    assert_eq!(settled(&mut s), 0.0);
    hands.let_go(mute);
    hands.let_go(grip);
    assert!(near(settled(&mut s), level(-20.0)));
}

/// A change just before a lane goes up: what's left of the old gain and the
/// new lane don't add up to more than either.
#[test]
fn a_change_before_a_lane_rises_never_gets_louder_than_both() {
    let loud = StripGains::fixed(0.0, 0.0);
    let rises = StripGains {
        level: lane(
            LEVEL,
            &[(0.0, -90.0, Shape::Hold), (1_000.0, 0.0, Shape::Hold)],
        ),
        rate: 48_000.0,
        ..Default::default()
    };
    let mut s = GainStage::new(48_000.0);
    play(&mut s, &loud, 0, 256, 256);
    let mut x = vec![1.0f32; 4_800];
    s.process(&rises, 256, true, true, &mut [&mut x]);
    let top = x.iter().fold(0.0f32, |a, b| a.max(*b));
    assert!(top <= 1.0001, "{top}");
    assert!(steepest(&x.iter().map(|x| [*x; 2]).collect::<Vec<_>>()) < 0.02);
    assert!((x[4_799] - 1.0).abs() < 1e-6);
}

proptest::proptest! {
    /// Lanes exchanged at any moment while they play, also seen a block
    /// before the word that they changed: never louder than the loudest.
    #[test]
    fn lanes_exchanged_in_play_never_get_louder_than_they_ask(
        moves in proptest::collection::vec((0..4usize, 0..5u8, 1..600usize), 1..80),
        from in 0..60_000i64,
    ) {
        let up = lane(LEVEL, &[(0.0, -60.0, Shape::Linear), (48_000.0, 6.0, Shape::Linear)]);
        let songs = [
            StripGains { level: up, rate: 48_000.0, ..Default::default() },
            busy(),
            StripGains::fixed(-3.0, 0.0),
            StripGains::fixed(6.0, 1.0),
        ];
        let most = 2.0 * 10.0f32.powf(6.0 / 20.0) + 1e-3;
        let mut s = GainStage::new(48_000.0);
        let (mut at, mut now, mut late) = (from, 0, false);
        for (song, how, frames) in moves {
            let mut changed = std::mem::take(&mut late);
            if how < 2 {
                (changed, late) = (how == 0 || changed, how == 1);
                now = song;
            }
            let (mut l, mut r) = (vec![1.0f32; frames], vec![1.0f32; frames]);
            s.process(&songs[now], at, how != 4, changed, &mut [&mut l, &mut r]);
            for x in l.iter().chain(&r) {
                proptest::prop_assert!((-1e-3..=most).contains(x), "{x} at {at}");
            }
            at = (at + frames as i64) % 60_000;
        }
    }
}
