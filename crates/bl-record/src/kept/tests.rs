use super::*;
use crate::tape::tests::{assert_heard, on, plan, read, song, Engine, Takes, INPUTS};
use proptest::prelude::*;

impl Takes for Kept {
    fn block(&self, input: &[*const f32], frames: usize, was: Heard) {
        unsafe { self.rt_block(input.as_ptr(), input.len(), frames, was) }
    }
}

const RATE: u32 = 48_000;
const KEEPING: Keeping = Keeping {
    rate: RATE,
    channels: INPUTS,
    latency: 0,
    seconds: 300,
    most: 1 << 30,
};
/// A track in stereo and one that hears one input, not side by side.
const TWO: [Hears; 2] = [
    Hears {
        first: 3,
        channels: 2,
    },
    Hears {
        first: 1,
        channels: 1,
    },
];

fn started(latency: i64, inputs: &[u16]) -> (Kept, Engine) {
    let kept = Kept::start(Keeping { latency, ..KEEPING }).unwrap();
    kept.want(inputs);
    (kept, Engine::new(latency as usize))
}

/// Its thread has taken everything there is.
fn caught_up(kept: &Kept) {
    let all = RATE as usize * usize::from(INPUTS);
    while kept.shared.hearing.room() < all {
        kept.thread.as_ref().unwrap().thread().unpark();
        std::thread::sleep(Duration::from_micros(200));
    }
    // It packs with the ring already empty.
    std::thread::sleep(Duration::from_millis(5));
}

/// As fast as it goes with nothing lost.
fn run(e: &mut Engine, kept: &Kept, frames: usize, block: usize) {
    let mut left = frames;
    while left > 0 {
        let some = left.min(12_000);
        for _ in 0..some / block {
            e.block(kept, block);
        }
        if !some.is_multiple_of(block) {
            e.block(kept, some % block);
        }
        caught_up(kept);
        left -= some;
    }
}

fn give(kept: &Kept, by: &[Hears], at: i64) -> Option<Recording> {
    let inputs: Vec<u16> = by
        .iter()
        .flat_map(|h| h.first..h.first + h.channels)
        .collect();
    let found = kept.find(&inputs, at)?;
    let dir = tempfile::tempdir().unwrap().keep();
    let mut p = plan(&dir, by.len(), 77);
    for (t, h) in p.tracks.iter_mut().zip(by) {
        t.hears = *h;
    }
    kept.give(found, p).unwrap().join().unwrap()
}

/// Done with, and off the disk.
fn away(r: Recording) {
    let dir = r.journal.parent().unwrap().to_owned();
    drop(r);
    for f in std::fs::read_dir(&dir).unwrap() {
        std::fs::remove_file(f.unwrap().path()).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}

fn places(r: &Recording) -> Vec<(i64, i64)> {
    let all = r.passes.iter().flat_map(|p| &p.pieces);
    all.map(|p| (p.pos, p.length)).collect()
}

#[test]
fn what_was_played_with_the_song_comes_back_to_the_sample_on_every_track() {
    let (kept, mut e) = started(300, &[1, 3, 4]);
    run(&mut e, &kept, 48_000, 256);
    (e.playing, e.pos) = (true, 96_000);
    run(&mut e, &kept, 20 * 48_000, 480);
    e.playing = false;
    run(&mut e, &kept, 48_000, 512);
    let r = give(&kept, &TWO, 0).unwrap();
    assert_heard(&r, &TWO);
    assert_eq!(r.problem, None);
    let [(pos, length)] = places(&r)[..] else {
        panic!("{:?}", r.passes)
    };
    assert_eq!(pos, 96_000);
    assert!(length >= 20 * 48_000 - 1, "{length}");
    away(r);
    // It's in the song now: there's nothing more to give.
    assert!(kept.find(&[1], 0).is_none());
}

#[test]
fn round_a_cycle_each_time_is_a_take_and_a_jump_goes_where_it_went() {
    let (kept, mut e) = started(1_000, &[0]);
    (e.playing, e.pos, e.cycle) = (true, 96_000, Some((96_000, 144_000)));
    run(&mut e, &kept, 3 * 48_000 + 9_000, 160);
    (e.pos, e.cycle) = (480_000, None);
    run(&mut e, &kept, 48_000, 160);
    let one = [Hears::default()];
    let r = give(&kept, &one, 0).unwrap();
    assert_heard(&r, &one);
    let all = places(&r);
    assert!(all.starts_with(&[(96_000, 48_000); 3]), "{all:?}");
    assert!(all.iter().any(|p| p.0 == 480_000), "{all:?}");
    away(r);
}

#[test]
fn with_the_song_standing_still_it_lands_where_it_is_asked_to() {
    let (kept, mut e) = started(0, &[2]);
    let still = |e: &mut Engine, seconds: usize, loud: f32| {
        for _ in 0..seconds * 10 {
            let sound: Vec<f32> = (0..4_800).map(|i| loud * song(e.clock + i)).collect();
            let mut input = [std::ptr::null(); 6];
            input[2] = sound.as_ptr();
            kept.block(
                &input,
                4_800,
                Heard {
                    clock: e.clock,
                    ..Default::default()
                },
            );
            e.clock += 4_800;
            caught_up(&kept);
        }
    };
    still(&mut e, 5, 0.0);
    still(&mut e, 3, 0.5);
    still(&mut e, 5, 0.0);
    let one = [Hears {
        first: 2,
        channels: 1,
    }];
    let r = give(&kept, &one, 777_000).unwrap();
    let [(pos, length)] = places(&r)[..] else {
        panic!("{:?}", r.passes)
    };
    assert_eq!(pos, 777_000);
    let seconds = length as f64 / 48_000.0;
    assert!(
        (3.0..4.6).contains(&seconds),
        "the quiet is trimmed: {seconds}"
    );
    let sound = read(&r.files[0].path);
    let loud = sound.iter().filter(|s| **s != 0.0).count();
    assert!(loud >= 3 * 48_000 - 10, "all of it: {loud}");
    away(r);
}

#[test]
fn a_knock_after_a_good_take_is_not_what_was_meant_and_asking_again_goes_further_back() {
    let (kept, mut e) = started(0, &[0]);
    for at in [0, 960_000] {
        (e.playing, e.pos) = (true, at);
        run(&mut e, &kept, 96_000, 480);
        e.playing = false;
        run(&mut e, &kept, 24_000, 480);
    }
    // The song stands, and something is touched.
    let knock = [0.4f32; 480];
    kept.block(&[knock.as_ptr()], 480, e_was(&e));
    e.clock += 480;
    run(&mut e, &kept, 48_000, 480);
    let one = [Hears::default()];
    for at in [960_000, 0] {
        let r = give(&kept, &one, 5).unwrap();
        assert_heard(&r, &one);
        assert_eq!(places(&r)[0].0, at);
        away(r);
    }
    assert!(give(&kept, &one, 5).is_none());
}

#[test]
fn a_block_played_before_the_engine_got_to_where_it_starts_is_no_take() {
    let (kept, mut e) = started(200, &[0]);
    run(&mut e, &kept, 48_000, 480);
    (e.playing, e.pos) = (true, 960_000);
    e.block(&kept, 480);
    e.pos = 48_000;
    run(&mut e, &kept, 96_000, 480);
    let one = [Hears::default()];
    let r = give(&kept, &one, 0).unwrap();
    assert_heard(&r, &one);
    assert_eq!((r.passes.len(), places(&r)[0].0), (1, 48_000));
    away(r);
}

fn e_was(e: &Engine) -> Heard {
    Heard {
        clock: e.clock,
        pos: e.pos,
        beats: e.beats,
        ..Default::default()
    }
}

#[test]
fn what_could_not_be_written_is_still_there() {
    let (kept, mut e) = started(0, &[0]);
    e.playing = true;
    run(&mut e, &kept, 96_000, 480);
    let file = tempfile::NamedTempFile::new().unwrap();
    let found = kept.find(&[0], 0).unwrap();
    assert!(kept.give(found, plan(file.path(), 1, 0)).is_err());
    let r = give(&kept, &[Hears::default()], 0).unwrap();
    away(r);
}

#[test]
fn it_goes_only_so_far_back_and_what_is_left_still_lines_up() {
    let one = [Hears::default()];
    for (seconds, most) in [(3, 1 << 30), (300, 400_000)] {
        let kept = Kept::start(Keeping {
            seconds,
            most,
            ..KEEPING
        })
        .unwrap();
        kept.want(&[0]);
        let mut e = Engine::new(0);
        (e.playing, e.cycle) = (true, Some((0, 60_000)));
        run(&mut e, &kept, 12 * 48_000, 480);
        let h = kept.holding();
        assert!(h.seconds > 2.0 && h.seconds < 6.0, "{h:?}");
        assert!(h.bytes <= most, "{h:?}");
        let r = give(&kept, &one, 0).unwrap();
        assert_heard(&r, &one);
        away(r);
        // Less far back from now on: at once.
        kept.keep(Keeping {
            seconds: 1,
            ..KEEPING
        });
        assert!(kept.holding().seconds < 1.2);
    }
}

#[test]
fn what_is_disarmed_is_gone_and_what_stays_armed_is_not() {
    let (kept, mut e) = started(0, &[0, 1]);
    e.playing = true;
    run(&mut e, &kept, 96_000, 480);
    let both = kept.holding().bytes;
    kept.want(&[1, 5]);
    assert!(kept.holding().bytes < both * 6 / 10);
    run(&mut e, &kept, 96_000, 480);
    assert!(kept.find(&[0], 0).is_none());
    let two = [Hears {
        first: 1,
        channels: 1,
    }];
    let r = give(&kept, &two, 0).unwrap();
    assert_heard(&r, &two);
    assert!(places(&r)[0].1 > 4 * 48_000 - 9_000);
    away(r);
    // Armed later: silence until then.
    kept.given_nothing();
    let late = [Hears {
        first: 5,
        channels: 1,
    }];
    let r = give(&kept, &late, 0).unwrap();
    let sound = read(&r.files[0].path);
    let (at, _) = (sound.iter().enumerate()).find(|s| *s.1 != 0.0).unwrap();
    let from = r.passes[0].pieces[0].pos;
    assert!(sound[at..]
        .iter()
        .enumerate()
        .all(|(i, s)| *s == on(5, song(from + (at + i) as i64))));
    away(r);
    kept.want(&[]);
    let h = kept.holding();
    assert!(h.bytes < 8_000, "{h:?}");
}

impl Kept {
    fn given_nothing(&self) {
        self.shared.store().given.clear();
    }
}

#[test]
fn sound_that_was_lost_is_a_hole_of_its_length_and_it_says_so() {
    let (kept, mut e) = started(0, &[0]);
    e.playing = true;
    run(&mut e, &kept, 48_000, 480);
    // The computer is somewhere else for three seconds.
    {
        let _busy = kept.shared.store();
        for _ in 0..300 {
            e.block(&kept, 480);
        }
    }
    caught_up(&kept);
    run(&mut e, &kept, 96_000, 480);
    let r = give(&kept, &[Hears::default()], 0).unwrap();
    let sound = read(&r.files[0].path);
    let from = r.passes[0].pieces[0];
    let lost: Vec<_> = (sound.iter().enumerate())
        .filter(|(i, s)| **s != song(from.pos + *i as i64))
        .collect();
    assert!(
        lost.len() > 48_000 && lost.iter().all(|s| *s.1 == 0.0),
        "{}",
        lost.len()
    );
    let flaw = r.files[0].flaws.iter().find(|f| f.what == Fault::Gap);
    let flaw = flaw.expect("it says so");
    assert!(flaw.from <= lost[0].0 as i64 && flaw.frames >= lost.len() as i64 - 9);
    away(r);
}

#[test]
fn nonsense_from_a_device_does_no_harm() {
    let (kept, _) = started(-50, &[0, 5, 40]);
    let wild = [
        f32::NAN,
        f32::INFINITY,
        -f32::INFINITY,
        1e30,
        -0.0,
        f32::MIN_POSITIVE,
    ];
    let sound: Vec<f32> = (0..4_800).map(|i| wild[i % 6]).collect();
    for k in 0..100i64 {
        let was = Heard {
            clock: k * k * 31,
            pos: [0, i64::MAX / 4, -1_000, 5][k as usize % 4],
            beats: [f64::NAN, 1.0, k as f64][k as usize % 3],
            cycle: Some((k, -k)),
        };
        kept.block(&[sound.as_ptr(), std::ptr::null()], 4_800, was);
        caught_up(&kept);
    }
    let by = [
        Hears::default(),
        Hears {
            first: 40,
            channels: 1,
        },
    ];
    if let Some(r) = give(&kept, &by, -5) {
        away(r);
    }
    assert!(kept.find(&[], 0).is_none());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// Played, stopped, jumped and looped anyhow, with recordings between:
    /// whatever is given lines up with the song.
    #[test]
    fn whatever_the_song_did_what_is_given_lines_up(
        latency in 0i64..3_000,
        block in 64usize..1_025,
        does in prop::collection::vec((0u8..5, 0i64..400_000, 1_000usize..60_000), 1..10),
    ) {
        let (kept, mut e) = started(latency, &[0]);
        for (what, at, frames) in does {
            match what {
                0 => e.playing = false,
                1 => (e.playing, e.pos, e.cycle) = (true, at, None),
                2 => (e.playing, e.pos, e.cycle) = (true, at, Some((at, at + 20_000))),
                3 => {
                    // A recording has the input for a while.
                    e.clock += at;
                    kept.cut();
                }
                _ => e.playing = true,
            }
            run(&mut e, &kept, frames, block);
        }
        let one = [Hears::default()];
        for _ in 0..12 {
            // With the song standing it's only the tail of what played.
            match kept.find(&[0], 0) {
                Some(s) if s.was_playing() => {}
                _ => break,
            }
            let r = give(&kept, &one, 0).unwrap();
            prop_assert!(r.problem.is_none());
            assert_heard(&r, &one);
            away(r);
        }
    }
}
