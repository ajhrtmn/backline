use super::*;
use proptest::prelude::*;

const RATE: f32 = 48_000.0;

/// A tone, and a little of its place so that a wrong frame shows.
fn tone(hz: f32, level: f32) -> impl Fn(i64) -> f32 {
    move |i| (i as f32 * hz * std::f32::consts::TAU / RATE).sin() * level
}

/// Fill a reel with a sound from frame 0 to `frames`, and say it's rendered.
fn load(r: &Reel, frames: i64, sound: impl Fn(i64) -> f32) {
    let pieces = (frames + PIECE as i64 - 1) / PIECE as i64;
    assert!(pieces <= PIECES as i64);
    for p in 0..pieces {
        let first = p * PIECE as i64;
        let of: Vec<f32> = (first..(first + PIECE as i64).min(frames))
            .flat_map(|i| [sound(i), -sound(i)])
            .collect();
        assert!(r.fill(p, &of, &[]));
    }
    r.rendered(0, frames, Some(frames));
}

fn both(a: impl Fn(i64) -> f32, b: impl Fn(i64) -> f32, frames: i64) -> Deck {
    let d = Deck::default();
    load(&d.reels[WHOLE][0], frames, a);
    load(&d.reels[WHOLE][1], frames, b);
    d
}

/// A block of the deck over a song that's silent.
fn block(p: &mut Player, d: &Deck, at: Option<i64>, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    p.render(d, &mut l, Some(&mut r), at);
    for (l, r) in l.iter().zip(&r) {
        assert!(
            (l + r).abs() < 1e-6,
            "the right side is the left turned over"
        );
    }
    l
}

fn steepest(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn while_nothing_is_asked_for_the_song_goes_through_bit_for_bit() {
    let d = both(tone(300.0, 0.5), tone(500.0, 0.5), 40_000);
    let mut p = Player::default();
    let song: Vec<f32> = (0..512).map(tone(97.0, 0.9)).collect();
    let (mut l, mut r) = (song.clone(), song.clone());
    p.render(&d, &mut l, Some(&mut r), Some(0));
    assert_eq!((l, r), (song.clone(), song));
    assert_eq!((d.heard(), d.at()), (Heard::Song, Some(0)));
}

#[test]
fn each_side_is_its_render_to_the_sample_and_in_step_with_the_song() {
    let (a, b) = (tone(300.0, 0.5), tone(500.0, 0.25));
    let d = both(&a, &b, 200_000);
    let mut p = Player::default();
    // From a place across two pieces.
    let start = PIECE as i64 - 100;
    for (what, want) in [(Hear::A, &a as &dyn Fn(i64) -> f32), (Hear::B, &b)] {
        d.hear(what);
        block(&mut p, &d, Some(start), 512);
        let out = block(&mut p, &d, Some(start + 512), 512);
        for (i, x) in out.iter().enumerate() {
            assert_eq!(*x, want(start + 512 + i as i64));
        }
        assert_eq!(d.heard(), Heard::It);
        assert_eq!(d.at(), Some(start + 512));
    }
}

#[test]
fn two_that_are_the_same_leave_nothing() {
    let d = both(tone(300.0, 0.9), tone(300.0, 0.9), 100_000);
    // Matching has no say in the difference.
    d.set_gains([0.5, 1.0]);
    d.hear(Hear::Difference);
    let mut p = Player::default();
    for k in 0..100 {
        let out = block(&mut p, &d, Some(k * 512), 512);
        assert!(out.iter().all(|x| *x == 0.0));
    }
}

#[test]
fn switching_makes_no_click_however_fast() {
    // Alike, as two mixes of a song are, and as different as can be.
    for (hz, level) in [(300.0, 0.4), (440.0, 0.8)] {
        let (a, b) = (tone(300.0, 0.8), tone(hz, level));
        let own = steepest(&(0..4_800).map(&a).collect::<Vec<_>>())
            .max(steepest(&(0..4_800).map(&b).collect::<Vec<_>>()));
        let d = both(a, b, 700_000);
        for n in [16usize, 64, 100, 512] {
            let mut p = Player::default();
            d.hear(Hear::A);
            let mut out = block(&mut p, &d, Some(0), 512);
            let mut at = 512;
            for k in 0..600 {
                d.hear([Hear::A, Hear::B, Hear::Difference, Hear::Song][k * 7 % 4]);
                out.extend(block(&mut p, &d, Some(at), n));
                at += n as i64;
            }
            // Its own slope twice over (A - B), and that of the fade.
            let most = own * 2.0 + 2.0 / FADE as f32 * 1.7;
            assert!(steepest(&out[1..]) < most, "{n}: {}", steepest(&out[1..]));
        }
    }
}

#[test]
fn a_jump_of_the_playhead_has_no_step_and_a_hit_keeps_its_attack() {
    let hit = |i: i64| {
        if i >= 60_000 {
            tone(200.0, 0.9)(i - 60_000)
        } else {
            tone(90.0, 0.6)(i)
        }
    };
    let d = both(hit, hit, 200_000);
    d.hear(Hear::A);
    let mut p = Player::default();
    let mut out = block(&mut p, &d, Some(0), 512);
    out.extend(block(&mut p, &d, Some(60_000), 512));
    out.extend(block(&mut p, &d, Some(150), 512));
    assert!(steepest(&out[1..]) < 0.06, "{}", steepest(&out[1..]));
    // The first quarter wave of the hit is there but for the mend.
    assert!((out[512 + MEND as usize] - hit(60_000 + MEND as i64)).abs() < 1e-6);
}

#[test]
fn what_is_not_rendered_is_the_song_and_what_is_on_its_way_is_silent() {
    let d = both(tone(300.0, 0.5), tone(300.0, 0.5), 60_000);
    d.reels[WHOLE][1].rendered(0, 30_000, None);
    d.hear(Hear::B);
    let mut p = Player::default();
    let ones = |p: &mut Player, at| {
        let (mut l, mut r) = ([1.0f32; 512], [1.0f32; 512]);
        p.render(&d, &mut l, Some(&mut r), Some(at));
        (l[511], d.heard())
    };
    assert_ne!(ones(&mut p, 0).0, 1.0);
    // B isn't rendered here: neither side is played.
    assert_eq!(ones(&mut p, 40_000), (1.0, Heard::Song));
    // Rendered, and not in memory.
    d.reels[WHOLE]
        .iter()
        .for_each(|r| r.rendered(0, 9_000_000, None));
    assert_eq!(ones(&mut p, 5_000_000), (0.0, Heard::Nothing));
    // The part around the playhead steps in, if both sides have it.
    d.reels[PART].iter().for_each(|r| {
        let of: Vec<f32> = vec![0.25; PIECE * 2];
        assert!(r.fill(152, &of, &[]));
        r.rendered(152 * PIECE as i64, 153 * PIECE as i64, None);
    });
    assert_eq!(ones(&mut p, 5_000_000), (0.25, Heard::It));
}

#[test]
fn a_side_plays_on_while_the_other_is_rendered_again() {
    let a = tone(300.0, 0.5);
    let d = both(&a, tone(500.0, 0.5), 60_000);
    let mut p = Player::default();
    d.hear(Hear::A);
    block(&mut p, &d, Some(0), 512);
    d.reels[WHOLE][1].clear();
    let out = block(&mut p, &d, Some(512), 512);
    assert!(out.iter().zip(512..).all(|(x, i)| *x == a(i)));
    assert_eq!(d.heard(), Heard::It);
    // The other, and the difference, aren't there: then it's the song.
    for what in [Hear::B, Hear::Difference] {
        d.hear(what);
        block(&mut p, &d, Some(1_024), 512);
        assert_eq!(d.heard(), Heard::Song);
    }
}

#[test]
fn a_song_that_comes_out_late_begins_with_silence_and_then_its_first_frame() {
    let a = tone(300.0, 0.5);
    let d = both(|i| a(i + 40), |_| 0.0, 40_000);
    let mut p = Player::default();
    d.hear(Hear::A);
    let out = block(&mut p, &d, Some(-700), 1_024);
    assert_eq!((d.heard(), d.at()), (Heard::It, Some(0)));
    assert!(out[..700].iter().all(|x| *x == 0.0));
    for (i, x) in out[700..].iter().enumerate() {
        assert_eq!(*x, a(40 + i as i64));
    }
}

#[test]
fn past_the_end_of_the_shorter_one_is_silence_not_the_song() {
    let d = both(tone(300.0, 0.5), tone(300.0, 0.5), 40_000);
    load(&d.reels[WHOLE][1], 100_000, tone(500.0, 0.5));
    d.hear(Hear::A);
    let mut p = Player::default();
    let (mut l, mut r) = ([1.0f32; 512], [1.0f32; 512]);
    p.render(&d, &mut l, Some(&mut r), Some(39_900));
    assert!(l[100..].iter().all(|x| x.abs() < 0.6) && l[511] == 0.0);
    // What's left when A is over is B.
    d.hear(Hear::Difference);
    block(&mut p, &d, Some(50_000), 512);
    let out = block(&mut p, &d, Some(50_512), 1);
    assert_eq!(out[0], -tone(500.0, 0.5)(50_512));
}

#[test]
fn when_the_song_stops_the_sound_fades_and_the_song_is_back() {
    let d = both(|_| 0.5, |_| 0.5, 100_000);
    d.hear(Hear::A);
    let mut p = Player::default();
    let mut out = block(&mut p, &d, Some(0), 512);
    for _ in 0..4 {
        out.extend(block(&mut p, &d, None, 512));
    }
    assert!(steepest(&out[1..]) < 0.01, "{}", steepest(&out[1..]));
    let (mut l, mut r) = ([1.0f32; 64], [1.0f32; 64]);
    p.render(&d, &mut l, Some(&mut r), None);
    assert_eq!((l, d.at(), d.heard()), ([1.0; 64], None, Heard::Song));
}

#[test]
fn a_new_loudness_glides_and_arrives_exactly() {
    let d = both(|_| 0.5, |_| 0.5, 700_000);
    d.hear(Hear::A);
    let mut p = Player::default();
    block(&mut p, &d, Some(0), 512);
    d.set_gains([0.5, 1.0]);
    let mut out = Vec::new();
    for k in 1..1_300 {
        out.extend(block(&mut p, &d, Some(k * 512), 512));
    }
    assert!(steepest(&out) < 1e-4, "{}", steepest(&out));
    assert_eq!(out.last(), Some(&0.25));
}

#[test]
fn a_reel_keeps_what_is_of_use_and_refuses_when_all_of_it_is() {
    let r = Reel::default();
    let keep: Vec<i64> = (0..PIECES as i64).collect();
    assert!(keep.iter().all(|&p| r.fill(p, &[0.5; 8], &keep)));
    assert!(!r.fill(99, &[0.5; 8], &keep));
    assert!(r.fill(99, &[0.5; 8], &keep[1..]));
    assert!(r.holds(99) && !r.holds(0) && r.holds(1));
    r.clear();
    assert!(!r.holds(99));
}

/// The one thing two threads share: whatever is read is of one piece, whole.
#[test]
fn a_piece_replaced_while_it_is_read_is_never_heard_in_half() {
    let d = std::sync::Arc::new(Deck::default());
    for r in &d.reels[WHOLE] {
        r.rendered(0, i64::MAX - 1, None);
    }
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let filler = std::thread::spawn({
        let (d, stop) = (d.clone(), stop.clone());
        move || {
            let mut k = 0;
            while !stop.load(Ordering::Relaxed) {
                // Pieces 0 and 1 in turn, in a reel with no room to spare.
                let keep: Vec<i64> = (100..100 + PIECES as i64 - 1).collect();
                for r in &d.reels[WHOLE] {
                    keep.iter().for_each(|&p| {
                        let _ = r.holds(p) || r.fill(p, &[], &keep);
                    });
                    let n = k % 2;
                    r.fill(n, &vec![n as f32 + 1.0; PIECE * 2], &keep);
                }
                k += 1;
            }
        }
    });
    let (mut done, mut l, mut r) = (0, [0.0; STEP], [0.0; STEP]);
    let begun = std::time::Instant::now();
    for k in 0i64.. {
        // Long enough for the two to have met, on a slow machine too.
        if (k > 400_000 && done > 1_000) || begun.elapsed().as_secs() > 20 {
            break;
        }
        let n = k % 2;
        let at = n * PIECE as i64 + k % 30_000;
        if d.reels[WHOLE][(k / 2 % 2) as usize].read(at, &mut l, &mut r) == Read::Done {
            done += 1;
            assert!(l.iter().chain(&r).all(|x| *x == n as f32 + 1.0));
        }
    }
    stop.store(true, Ordering::Relaxed);
    filler.join().unwrap();
    assert!(done > 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// Anything asked, at any place, in blocks of any size: finite, never
    /// louder than both together, and no panic.
    #[test]
    fn whatever_is_asked_the_sound_stays_sound(
        steps in proptest::collection::vec(
            (0u8..6, -5i64..90_000, 1usize..700, any::<bool>(), any::<f32>()), 1..60),
    ) {
        // Made once: only what's asked of it changes.
        static DECK: std::sync::OnceLock<Deck> = std::sync::OnceLock::new();
        let d = DECK.get_or_init(|| both(tone(300.0, 0.5), tone(311.0, 0.5), 70_000));
        let mut p = Player::default();
        let mut at = 0;
        for (what, to, n, jump, gain) in steps {
            d.hear(Hear::of(what));
            d.set_gains([gain, 1.0]);
            if jump { at = to; }
            let playing = (what != 5).then_some(at);
            let (mut l, mut r) = (vec![0.1; n], vec![0.1; n]);
            p.render(d, &mut l, Some(&mut r), playing);
            at += n as i64;
            prop_assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 8.0));
        }
        // And back: the song by itself, whatever was under way.
        d.hear(Hear::Song);
        for k in 0..12 {
            let (mut l, mut r) = ([0.1f32; 128], [0.1f32; 128]);
            p.render(d, &mut l, Some(&mut r), Some(at + k * 128));
            if k == 11 { prop_assert_eq!(l, [0.1; 128]); }
        }
    }
}

#[test]
fn hostile_places_and_mono_are_survived() {
    let d = both(tone(300.0, 0.5), tone(300.0, 0.5), 1_000);
    d.hear(Hear::Difference);
    let mut p = Player::default();
    for at in [i64::MIN, -1, i64::MAX, i64::MAX / 2, i64::MAX / 2 - 1, 990] {
        let mut l = [0.0f32; 300];
        p.render(&d, &mut l, None, Some(at));
        p.render(&d, &mut [], None, Some(at));
        assert!(l.iter().all(|x| x.is_finite()));
    }
    d.set_gains([f32::NAN, f32::INFINITY]);
    assert_eq!(f32::from_bits(d.gains[0].load(Ordering::Relaxed)), 1.0);
}
