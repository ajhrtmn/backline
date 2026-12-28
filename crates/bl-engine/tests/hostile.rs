//! What the engine has to live through: routes that change at every block,
//! sound that's late or broken, blocks of every size, songs that lead round
//! in circles, and a great many tracks. `BL_SONGS` and `BL_SEED` play more,
//! or one again.

mod common;

use bl_commands::CommandLog;
use bl_engine::{Crew, Engine, Maker, Piece, Render, Sounds, PIECE};
use bl_model::{NodeSnapshot, Output, Send};
use bl_play::{song_from, EngineSong};
use common::*;

/// A few edits, then listen; over and over.
fn songs(usual: u64) -> impl Iterator<Item = (u64, Any)> {
    let first = from_environment("BL_SEED", 1);
    (first..first + from_environment("BL_SONGS", usual))
        .map(|seed| (seed, Any(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)))
}

/// Some song: the band, and what chance did to it.
fn some_song(a: &mut Any, edits: usize) -> (bl_model::Project, CommandLog) {
    let (mut p, mut log) = (song(BAND), CommandLog::default());
    let lines: Vec<String> = (0..edits).map(|_| edit(a)).collect();
    run(&mut p, &mut log, &lines);
    (p, log)
}

#[test]
fn a_song_whose_routes_change_at_every_block_plays_on_and_ends_as_a_fresh_one_does() {
    let (mut changes, mut sounding) = (0, 0);
    for (seed, mut a) in songs(12) {
        let (mut p, mut log) = some_song(&mut a, 10);
        let mut maker = Maker::new();
        let mut last = heard(&p, &EngineSong::blank());
        let mut fed = Fed::new(maker.make(&last, &mut Waves));
        let mut at = 0;
        while at < 24_000 {
            let n = 1 + a.up_to(700);
            let heard_now = fed.play(n, &[n]);
            assert!(
                peak(&heard_now) < 30.0,
                "seed {seed} at {at}: {}",
                peak(&heard_now)
            );
            at += n;
            changes += run(&mut p, &mut log, &[edit(&mut a)]);
            last = heard(&p, &last);
            fed.put(maker.make(&last, &mut Waves));
        }
        // Left alone, it's soon the song as if nothing had happened. What a
        // gate or a gain-match does depends on all it has heard.
        let on_all_it_heard = |i: &bl_play::EnginePlugin| i.kind == "gate" || i.gain_match;
        let mut same = Fed::of(&p);
        same.play(at, &[512]);
        fed.play(60_000, &[512]);
        same.play(60_000, &[512]);
        let (a, b) = (fed.play(9_000, &[512]), same.play(9_000, &[512]));
        let gated = heard(&p, &EngineSong::blank());
        let gated = gated
            .rows()
            .iter()
            .any(|n| n.inserts.iter().any(on_all_it_heard));
        assert!(
            gated || farthest(&a, &b) < 2e-4,
            "seed {seed}: {}",
            farthest(&a, &b)
        );
        assert_eq!(fed.engine.late(), 0, "seed {seed}");
        sounding += usize::from(peak(&b) > 1e-3);
    }
    let songs = from_environment("BL_SONGS", 12) as usize;
    assert!(
        changes > songs * 20 && sounding > songs / 3,
        "{changes} {sounding}"
    );
}

#[test]
fn delta_listen_turned_on_while_it_plays_is_heard_at_once() {
    let lines = [
        "track.add audio T",
        "clip.add T a1 0s 4s",
        "insert.add T compressor",
    ];
    let mut p = song(&lines);
    let mut maker = Maker::new();
    let before = heard(&p, &EngineSong::blank());
    let mut fed = Fed::new(maker.make(&before, &mut Waves));
    let whole = peak(&fed.play(24_000, &[512]));
    run(
        &mut p,
        &mut CommandLog::default(),
        &["insert.delta T 1".into()],
    );
    fed.put(maker.make(&heard(&p, &before), &mut Waves));
    fed.play(4_096, &[512]);
    let (on, mut fresh) = (fed.play(8_192, &[512]), Fed::of(&p));
    fresh.play(28_096, &[512]);
    assert!(farthest(&on, &fresh.play(8_192, &[512])) < 1e-5);
    assert!(peak(&on) < 0.9 * whole, "{} of {whole}", peak(&on));
}

#[test]
fn blocks_of_any_size_sound_the_same() {
    for (seed, mut a) in songs(8) {
        let (mut p, _) = some_song(&mut a, 14);
        // A gain-match follows block by block, on the desktop too.
        let still = STRIPS
            .iter()
            .flat_map(|t| [1, 2, 3].map(|n| format!("insert.match {t} {n} off")));
        run(
            &mut p,
            &mut CommandLog::default(),
            &still.collect::<Vec<_>>(),
        );
        let whole = Fed::of(&p).play(40_000, &[512]);
        for blocks in [&[1, 4_096, 77][..], &[128], &[3_000, 13, 1_024]] {
            // One at a time is slow: only a part of it.
            let other = Fed::of(&p).play(40_000, blocks);
            let off = farthest(&whole, &other);
            assert!(off < 1e-5, "seed {seed} in {blocks:?}: {off}");
        }
    }
}

struct Threads;

impl Crew for Threads {
    fn all(&self, jobs: &mut [&mut (dyn FnMut() + std::marker::Send)]) {
        std::thread::scope(|s| {
            for j in jobs {
                s.spawn(j);
            }
        });
    }
}

#[test]
fn a_song_in_shares_on_many_threads_is_the_song() {
    for (seed, mut a) in songs(8) {
        let (p, _) = some_song(&mut a, 14);
        let song = heard(&p, &EngineSong::blank());
        let whole = Fed::of(&p).play(48_000, &[512]);
        let mut shared = Fed::new(Maker::for_hands(8).make(&song, &mut Waves));
        let mut out = [vec![0.0; 48_000], vec![0.0; 48_000]];
        shared.feed(48_000);
        let [l, r] = &mut out;
        shared.engine.play_together(l, r, &Threads);
        assert!(
            farthest(&whole, &out) < 1e-5,
            "seed {seed}: {}",
            farthest(&whole, &out)
        );
        // And one after the other, where nobody helps.
        let mut alone = Fed::new(Maker::for_hands(8).make(&song, &mut Waves));
        assert!(
            farthest(&alone.play(48_000, &[2_048]), &out) < 1e-5,
            "seed {seed}"
        );
    }
}

#[test]
fn sound_that_is_late_is_silence_and_a_count_and_heard_once_it_is_there() {
    let p = song(&["track.add audio T", "clip.add T m1 0s 3s"]);
    let mut maker = Maker::new();
    let mix = maker.make(&heard(&p, &EngineSong::blank()), &mut Waves);
    let mut feeder = bl_engine::Feeder::default();
    feeder.follow(mix.score());
    let mut e = Engine::new(mix);
    e.roll(true);
    let feed = feeder.next(0, 3 * PIECE as i64);
    assert_eq!((feed.come.len(), feed.go.len()), (3, 0));
    let play = |e: &mut Engine, n: usize| {
        let (mut l, mut r) = (vec![9.0; n], vec![9.0; n]);
        e.play(&mut l, &mut r);
        l
    };
    // Nothing has come: it goes on all the same.
    assert!(play(&mut e, 5_000).iter().all(|x| *x == 0.0));
    assert_eq!((e.late(), e.at()), (5_000, 5_000));
    let piece = |k: usize| Waves.read("m1", (k * PIECE) as u64, PIECE).unwrap();
    // The first one, in the middle of itself; the second never.
    assert!(e.give(feed.come[0].0, Some(piece(0))).is_none());
    assert!(e.give(feed.come[2].0, Some(piece(2))).is_none());
    let x = play(&mut e, 3 * PIECE - 5_000);
    for (i, x) in x.iter().enumerate() {
        let i = i + 5_000;
        let there = i / PIECE != 1;
        let want = if there { wave("m1", i as u64) } else { 0.0 };
        assert!((x - want).abs() < 1e-6, "at {i}: {x}, not {want}");
    }
    assert_eq!(e.late(), 5_000 + PIECE as u64);
    // A piece of something nobody plays comes straight back.
    let mut stray = feed.come[0].0;
    stray.sound = 77;
    assert!(e.give(stray, Some(piece(0))).is_some());
    // Stopped, nothing is due.
    e.roll(false);
    assert!(play(&mut e, 700).iter().all(|x| *x == 0.0));
    assert_eq!((e.late(), e.at()), (5_000 + PIECE as u64, 3 * PIECE as i64));
}

#[test]
fn what_is_not_a_number_never_comes_out_whatever_is_on_the_way() {
    let mut lines = vec![
        "track.add audio T",
        "clip.add T n1 0s 3s",
        "clip.gain T#1 48",
        "fader.set T 12",
        "track.add aux X",
        "send.set T X 6",
    ];
    for plugin in ["", "utility", "gate", "compressor", "limiter", "multiband"] {
        let add = [
            format!("insert.add T {plugin}"),
            "insert.mix T 1 50".into(),
            "insert.match T 1 on".into(),
        ];
        let mut p = song(&lines);
        run(&mut p, &mut CommandLog::default(), &add);
        let out = Fed::of(&p).play(60_000, &[512, 33]);
        assert!(out.iter().flatten().all(|x| x.is_finite()), "{plugin}");
        assert!(peak(&out) > 0.1, "{plugin}");
    }
    // And one whose sound isn't there at all says so, and is silent.
    lines[1] = "clip.add T gone 0s 3s";
    let p = song(&lines);
    let mix = Maker::new().make(&heard(&p, &EngineSong::blank()), &mut Waves);
    assert_eq!(mix.lacks(), ["gone"]);
    assert_eq!(peak(&Fed::new(mix).play(9_000, &[512])), 0.0);
}

/// Lead everything anywhere, which no command would.
fn tangle(n: &mut NodeSnapshot, ids: &[bl_model::NodeId], a: &mut Any) {
    let any = |a: &mut Any| ids[a.up_to(ids.len())];
    if a.up_to(2) == 0 {
        n.output = Output::Bus(any(a));
    }
    for _ in 0..a.up_to(3) {
        n.sends.push(Send {
            to: any(a),
            level_db: -6.0,
            pre: a.up_to(2) == 0,
            on: true,
        });
    }
    for i in &mut n.inserts {
        i.sidechain = Some(any(a));
    }
    for c in &mut n.children {
        tangle(c, ids, a);
    }
}

#[test]
fn a_song_that_leads_round_in_circles_is_cut_somewhere_and_plays() {
    let mut sounding = 0;
    for (seed, mut a) in songs(60) {
        let (p, _) = some_song(&mut a, 16);
        let mut s = p.snapshot();
        let ids: Vec<_> = s.walk().iter().map(|(_, n)| n.id).collect();
        s.roots.iter_mut().for_each(|r| tangle(r, &ids, &mut a));
        let song = song_from(&s, &[], (0, 0), &Default::default(), &EngineSong::blank());
        for hands in [1, 8] {
            let mix = Maker::for_hands(hands).make(&song, &mut Waves);
            let out = Fed::new(mix).play(6_000, &[512]);
            assert!(peak(&out) < 1e4, "seed {seed}: {}", peak(&out));
            sounding += usize::from(peak(&out) > 1e-3);
        }
    }
    assert!(sounding > 12, "{sounding}");
}

#[test]
fn a_thousand_and_twenty_four_tracks_play_and_only_what_is_near_is_held() {
    let mut p = tracks(1_024, Some(32), &[], &[0]);
    let more = [
        "track.add aux Verb",
        "send.set T9 Verb -3",
        "send.set S64 Verb -9",
    ];
    let more = more.map(String::from);
    assert_eq!(run(&mut p, &mut CommandLog::default(), &more), 3);
    let mut fed = Fed::of(&p);
    let out = fed.play(12_000, &[512]);
    assert!(
        peak(&out) > 0.05 && fed.engine.late() == 0,
        "{}",
        peak(&out)
    );
    // Forty sounds, two pieces of each at most, two channels.
    let most = 40 * 2 * 2 * PIECE * 4;
    assert!(fed.engine.held() <= most, "{} bytes", fed.engine.held());
}

#[test]
fn a_mix_out_of_turn_is_refused_and_the_one_that_plays_goes_on() {
    let p = song(&[
        "track.add audio T",
        "clip.add T a1 0s 3s",
        "insert.add T compressor",
    ]);
    let s = heard(&p, &EngineSong::blank());
    let mut maker = Maker::new();
    let mut fed = Fed::new(maker.make(&s, &mut Waves));
    let (second, third) = (maker.make(&s, &mut Waves), maker.make(&s, &mut Waves));
    fed.feed(9_000);
    let third = fed.engine.put(third).err().expect("it isn't its turn");
    assert!(peak(&fed.play(2_000, &[512])) > 0.01);
    assert!(fed.engine.put(second).is_ok() && fed.engine.put(third).is_ok());
    assert!(peak(&fed.play(2_000, &[512])) > 0.01);
    // Another maker's second one would look for its plugins in the wrong
    // places, whatever its number.
    let mut other = Maker::new();
    let _ = other.make(&s, &mut Waves);
    let mut next = other.make(&s, &mut Waves);
    for _ in 0..4 {
        next = fed.engine.put(next).err().expect("it isn't this one's");
        let mine = maker.make(&s, &mut Waves);
        assert!(fed.engine.put(mine).is_ok());
    }
    // Its first one starts from nothing.
    assert!(fed.engine.put(Maker::new().make(&s, &mut Waves)).is_ok());
}

#[test]
fn a_render_ends_when_the_song_has_and_one_that_cannot_be_read_says_why() {
    let p = song(&["track.add audio T", "clip.add T m1 0.5s 1s"]);
    let s = heard(&p, &EngineSong::blank());
    let all = |sounds: &mut dyn Sounds| -> Result<Vec<f32>, String> {
        let mut r = Render::new(&s, sounds);
        let mut out = Vec::new();
        while let Some([l, _]) = r.next(sounds, &bl_engine::Alone)? {
            out.extend_from_slice(l);
        }
        assert_eq!(r.engine().late(), 0);
        Ok(out)
    };
    let x = all(&mut Waves).unwrap();
    // Three seconds after the last of it, to the end of a block.
    assert!((216_000..216_600).contains(&x.len()), "{}", x.len());
    assert!((x[24_100] - wave("m1", 100)).abs() < 1e-6 && x[23_999] == 0.0 && x[72_000] == 0.0);
    struct Broken;
    impl Sounds for Broken {
        fn frames(&mut self, _: &str) -> Option<u64> {
            Some(LONG)
        }
        fn read(&mut self, name: &str, _: u64, _: usize) -> Result<Piece, String> {
            Err(format!("{name} is damaged"))
        }
    }
    assert_eq!(all(&mut Broken).unwrap_err(), "m1 is damaged");
    // Nothing in it: it's over before it begins, and no plugin has played.
    let empty = song(&["track.add audio T", "insert.add T multiband"]);
    let mut r = Render::new(&heard(&empty, &EngineSong::blank()), &mut Waves);
    assert_eq!(r.engine().at(), 0);
    assert!(r.next(&mut Waves, &bl_engine::Alone).unwrap().is_none());
}
