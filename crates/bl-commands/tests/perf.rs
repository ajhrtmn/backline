//! Budgets for what commands do to whole lanes at once (ADR-0014, M6 piece
//! 8), from the command line to the song.
//! Run in release: `cargo test --release -p bl-commands --test perf -- --ignored`.

use bl_commands::compare::{summary, tell};
use bl_commands::{run, write_line, Context};
use bl_edit::lanes::FADER;
use bl_edit::writing::Ride;
use bl_model::{
    compare, Clip, LanePoint, LaneTarget, NodeId, NodeKind, Project, ProjectSnapshot, Strip,
    Written, GRAINS_PER_QUARTER, MAX_LANE_POINTS,
};
use std::time::Instant;

fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0)
}

fn say(p: &mut Project, line: &str) {
    run(p, line, &Context { now_ms: 0 }).unwrap_or_else(|e| panic!("{e}"));
}

/// The middle and the worst of nine, each undone again.
fn timed(p: &mut Project, line: &str) -> (f64, f64) {
    let mut took: Vec<f64> = (0..9)
        .map(|_| {
            let t = Instant::now();
            say(p, line);
            let took = t.elapsed().as_secs_f64() * 1e3;
            p.undo().unwrap();
            took
        })
        .collect();
    took.sort_by(f64::total_cmp);
    (took[4], took[8])
}

fn tracks(p: &mut Project, many: usize, points: i64) -> Vec<NodeId> {
    let one = |t| {
        let n = p.add_node(None, NodeKind::AudioTrack, &format!("T{t}"));
        let n = n.unwrap();
        let was: Vec<_> = (0..points)
            .map(|i| LanePoint::new(i * GRAINS_PER_QUARTER / 2, -((i % 50) as f64)))
            .collect();
        if points > 0 {
            p.add_lane_points(n, &LaneTarget::Fader, &was).unwrap();
        }
        n
    };
    (0..many).map(one).collect()
}

/// Ten minutes of hands that never rest on sixteen faders, in blocks of 64.
/// The points are found as the moves come in; when the song stops they're
/// laid into the lanes, made a line of the log, and that line is run: one
/// undo step.
#[test]
#[ignore = "performance budget: run in release"]
fn ten_minutes_of_moves_on_sixteen_controls_are_written_in_50_ms() {
    const HANDS: usize = 16;
    let mut p = Project::new(Some(1)).unwrap();
    // Over what an earlier pass wrote.
    let tracks = tracks(&mut p, HANDS, 2_000);
    let map = p.snapshot().tempo.clone();
    let blocks = 600 * map.rate() / 64;
    let mut rides = vec![Ride::new(FADER, false); HANDS];
    let t = Instant::now();
    for b in 0..blocks {
        let s = f64::from(b) * 64.0 / f64::from(map.rate());
        for (h, r) in rides.iter_mut().enumerate() {
            // A few sways of different speeds: up to 0.4 of the travel a
            // second.
            let w = 0.7 + h as f64 * 0.05;
            let pos = 0.55 + 0.25 * (s * w).sin() + 0.1 * (s * w * 2.7 + 1.0).sin();
            r.seen(1, f64::from(b) * 64.0, pos, &map);
        }
    }
    let each = t.elapsed().as_secs_f64() * 1e9 / f64::from(blocks) / HANDS as f64;
    let (mut took, mut most, mut long) = (Vec::new(), 0, 0);
    for _ in 0..9 {
        let t = Instant::now();
        let mut all = Vec::new();
        for (n, r) in tracks.iter().zip(&rides) {
            let lanes = p.lanes_of(*n).unwrap();
            all.push(Written {
                strip: Strip::Node(*n),
                target: LaneTarget::Fader,
                spans: r.spans(&lanes[0].points, 0.0, true, &map, MAX_LANE_POINTS),
            });
        }
        let line = write_line(&all);
        say(&mut p, &line);
        took.push(t.elapsed().as_secs_f64() * 1e3);
        long = line.len();
        let s = p.snapshot();
        let many = |n: &NodeId| s.find(*n).unwrap().lanes[0].points.len();
        most = tracks.iter().map(many).max().unwrap();
        p.undo().unwrap();
    }
    took.sort_by(f64::total_cmp);
    println!(
        "{each:.0} ns a move; laid in, logged ({} KB) and stored in {:.1} ms, {:.1} at worst; at most {most} points a lane",
        long / 1024, took[4], took[8]
    );
    assert!(took[4] <= 50.0 * slack(), "{:.1} ms", took[4]);
    assert!(most > 1_000 && most <= MAX_LANE_POINTS);
    assert!(each <= 1_000.0 * slack());
}

/// A bar cut out of a full lane, and a full lane laid in elsewhere.
#[test]
#[ignore = "performance budget: run in release"]
fn a_stretch_of_a_full_lane_is_moved_in_a_frame() {
    let mut p = Project::new(Some(1)).unwrap();
    tracks(&mut p, 1, MAX_LANE_POINTS as i64);
    p.add_node(None, NodeKind::AudioTrack, "Other").unwrap();
    let bar = timed(&mut p, "auto.move T0 fader --from 9.1 --to 10.1 --at 200.3");
    let all = timed(
        &mut p,
        "auto.copy T0 fader --from 1.1 --to 2500.1 --at 1.1 --on Other",
    );
    println!(
        "a bar of 20,000 points moved in {:.1} ms, all of them copied to another track in {:.1} ms",
        bar.0, all.0
    );
    assert!(bar.0 <= 16.0 * slack(), "{bar:?}");
    assert!(all.0 <= 50.0 * slack(), "{all:?}");
}

/// Eight bars of 64 tracks, each with a thousand points under its clips,
/// copied to right after: the clips alone, and with their lanes.
#[test]
#[ignore = "performance budget: run in release"]
fn automation_follows_the_clips_of_64_tracks_in_50_ms() {
    let mut p = Project::new(Some(1)).unwrap();
    for n in tracks(&mut p, 64, 1_000) {
        say(&mut p, &format!("clip.add {n} tone 0s 16s"));
    }
    let line = "range.duplicate --from 1.1 --to 9.1 --tracks all";
    let alone = timed(&mut p, line);
    let with = timed(&mut p, &format!("{line} --lanes"));
    println!(
        "64 tracks' clips copied in {:.1} ms, with their lanes in {:.1} ms",
        alone.0, with.0
    );
    assert!(with.0 <= 50.0 * slack(), "{with:?}");
}

/// One cut through a thousand tracks, and one at both ends of a stretch.
#[test]
#[ignore = "performance budget: run in release"]
fn a_cut_through_1000_tracks_lands_in_100_ms_as_one_undo_step() {
    let mut p = Project::new(Some(1)).unwrap();
    let nodes = tracks(&mut p, 1_000, 0);
    for n in &nodes {
        let c = Clip {
            asset: "tone".into(),
            length: 480_000,
            ..Clip::default()
        };
        p.add_clip(*n, &c).unwrap();
    }
    p.snapshot();
    let count = |p: &Project| {
        let s = p.snapshot();
        s.walk().iter().map(|(_, n)| n.clips.len()).sum::<usize>()
    };
    say(&mut p, "clip.cut 3s");
    assert_eq!(count(&p), 2_000);
    p.undo().unwrap();
    assert_eq!(count(&p), 1_000);
    let one = timed(&mut p, "clip.cut 3s");
    let both = timed(&mut p, "range.split --from 2s --to 5s");
    println!(
        "a cut through 1,000 tracks {:.1} ms, {:.1} at worst; at both ends of a stretch {:.1} ms",
        one.0, one.1, both.0
    );
    assert!(one.0 <= 100.0 * slack(), "{one:?}");
    assert!(both.0 <= 200.0 * slack(), "2,000 cuts: {both:?}");
}

/// M6 piece 10's budget: a section moved there and back on the 1,024-track
/// song, each one undo step. First with ten clips on every track that lie on
/// their bars; then with a clip across each of its edges on all of them, and
/// a lane, which are cut and healed.
#[test]
#[ignore = "performance budget: run in release"]
fn a_section_of_1024_tracks_moves_in_100_ms_as_one_undo_step() {
    for (what, points, over, budget) in [
        ("on its bars", 0, 0, 100.0),
        ("cut on every track, with lanes", 40, 20_000, 400.0),
    ] {
        let mut p = Project::new(Some(1)).unwrap();
        for t in tracks(&mut p, 1_024, points) {
            for c in 0..10 {
                let clip = Clip {
                    asset: format!("a{c}"),
                    start: c * 96_000,
                    length: 90_000 + over * (c % 2),
                    ..Clip::default()
                };
                p.add_clip(t, &clip).unwrap();
            }
        }
        say(&mut p, "section.add A 1 3");
        say(&mut p, "section.add B 3 7");
        say(&mut p, "section.add C 7 9");
        let was = p.snapshot();
        let go = |p: &mut Project, line: &str| {
            let t = Instant::now();
            say(p, line);
            t.elapsed().as_secs_f64() * 1e3
        };
        let (mut there, mut back) = (Vec::new(), Vec::new());
        for _ in 0..9 {
            there.push(go(&mut p, "section.move B 1"));
            back.push(go(&mut p, "section.move B 7"));
            assert_eq!(p.snapshot(), was);
            p.undo().unwrap();
            p.undo().unwrap();
            assert_eq!(p.snapshot(), was, "each is one undo step");
        }
        there.sort_by(f64::total_cmp);
        back.sort_by(f64::total_cmp);
        println!(
            "a section of 1,024 tracks, {what}: moved in {:.1} ms ({:.1} at worst), and back in {:.1} ms ({:.1})",
            there[4], there[8], back[4], back[8]
        );
        assert!(there[4] <= budget * slack(), "{there:?}");
        assert!(back[4] <= budget * slack(), "{back:?}");
    }
}

/// 1,024 tracks of ten clips each: what's compared, as it is in memory once
/// both are read.
fn big_song() -> ProjectSnapshot {
    let mut p = Project::new(Some(1)).unwrap();
    for t in tracks(&mut p, 1_024, 0) {
        for c in 0..10 {
            let clip = Clip {
                asset: format!("a{c}"),
                start: c * 96_000,
                length: 48_000,
                ..Default::default()
            };
            p.add_clip(t, &clip).unwrap();
        }
    }
    p.snapshot()
}

/// Found and said in words, the middle of nine.
fn compared(what: &str, a: &ProjectSnapshot, b: &ProjectSnapshot, changes: usize) {
    let mut took: Vec<f64> = (0..9)
        .map(|_| {
            let t = Instant::now();
            let found = compare(a, b);
            let told = tell(a, b, &found);
            let said = summary(a, b, &found);
            let took = t.elapsed().as_secs_f64() * 1e3;
            assert_eq!(found.changes.len(), changes, "{said}");
            assert_eq!(told.is_empty(), changes == 0);
            took
        })
        .collect();
    took.sort_by(f64::total_cmp);
    println!(
        "{what}: {:.2} ms (slowest {:.2}, budget 50)",
        took[4], took[8]
    );
    assert!(took[4] < 50.0 * slack(), "{what}: {:.2} ms", took[4]);
}

#[test]
#[ignore = "performance budget: run in release"]
fn two_songs_of_10240_clips_are_compared_in_50_ms() {
    let a = big_song();
    // Nothing shared between them, as when each was read by itself.
    let own = |s: &ProjectSnapshot| {
        let mut s = s.clone();
        for n in &mut s.roots {
            n.clips = n.clips.to_vec().into();
        }
        s
    };
    compared("two songs that are the same", &a, &own(&a), 0);
    let mut b = own(&a);
    for n in b.roots.iter_mut().step_by(10) {
        let mut clips = n.clips.to_vec();
        clips[3].start += 4_800;
        clips[7].gain_db -= 3.0;
        n.clips = clips.into();
    }
    compared("two songs with 206 changes", &a, &b, 206);
    let mut b = own(&a);
    for (k, n) in b.roots.iter_mut().enumerate() {
        let mut clips = n.clips.to_vec();
        for (i, c) in clips.iter_mut().enumerate() {
            match (k + i) % 3 {
                0 => c.start += 4_800,
                1 => c.length -= 1_000,
                _ => c.gain_db -= 3.0,
            }
        }
        n.clips = clips.into();
    }
    compared("two songs with 10,240 changes", &a, &b, 10_240);
    let empty = Project::new(Some(2)).unwrap().snapshot();
    compared("a whole song added", &empty, &a, 1_024);
    // Every track in the opposite order: the worst for what stays put.
    let mut b = own(&a);
    b.roots.reverse();
    compared("every track in the opposite order", &a, &b, 1_023);
}
