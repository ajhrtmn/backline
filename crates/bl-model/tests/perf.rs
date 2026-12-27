//! M6 piece 3's budgets: a position lookup in a map with 1,000 changes, and
//! what a change to the tempo costs; and piece 6's snapshot with many takes.
//! Run in release:
//! `cargo test --release -p bl-model --test perf -- --ignored --nocapture`.
//! `BL_PERF_SLACK` multiplies the budgets on slow machines (CI).

use bl_model::{
    Clip, LanePoint, LaneTarget, Meter, MeterChange, NewTake, NodeKind, Project, Recordings,
    TakePart, TempoChange, TempoId, TempoMap, GRAINS_PER_QUARTER,
};
use std::hint::black_box;
use std::time::Instant;

fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

/// The middle of nine goes, so one stall of a shared machine doesn't count.
fn middle(what: &str, unit: &str, budget: f64, mut go: impl FnMut(usize) -> f64) {
    let budget = budget * slack();
    let mut took: Vec<f64> = (0..9).map(&mut go).collect();
    took.sort_by(f64::total_cmp);
    println!(
        "{what}: {:.2} {unit} (slowest {:.2}, budget {budget:.0})",
        took[4], took[8]
    );
    assert!(
        took[4] <= budget,
        "{what}: {:.2} {unit}, over {budget:.0}",
        took[4]
    );
}

fn ms_since(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// `n` tempo changes four quarters apart, every third a ramp, and a meter
/// change every eighth bar or so.
fn changes(n: i64) -> (Vec<TempoChange>, Vec<MeterChange>) {
    let tempos = (0..n)
        .map(|i| TempoChange {
            id: if i == 0 {
                TempoId::start()
            } else {
                TempoId(format!("t{i}"))
            },
            at: i * 4 * 960,
            bpm: 60.0 + ((i * 37) % 120) as f64,
            ramp: i % 3 == 1,
        })
        .collect();
    let meters = (0..n / 8)
        .map(|i| MeterChange {
            bar: 1 + i * 8,
            meter: Meter {
                beats: [4, 3, 7][i as usize % 3],
                unit: [4, 4, 8][i as usize % 3],
            },
        })
        .collect();
    (tempos, meters)
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_lookup_with_a_thousand_changes_is_under_100_ns() {
    let (tempos, meters) = changes(1_000);
    let map = TempoMap::new(48_000, tempos, meters);
    let quarters = 4_000.0;
    let end = map.frame(quarters);
    const N: usize = 200_000;
    // All over the song, never in order: no luck from the last lookup.
    let spots: Vec<f64> = (0..N).map(|i| (i * 7_919 % N) as f64 / N as f64).collect();
    let each = |what: &str, f: &dyn Fn(f64) -> f64| {
        middle(what, "ns", 100.0, |_| {
            let t = Instant::now();
            for s in &spots {
                black_box(f(black_box(*s)));
            }
            t.elapsed().as_secs_f64() * 1e9 / N as f64
        });
    };
    each("beat to sample", &|s| map.sample(s * quarters) as f64);
    each("sample to beat", &|s| map.quarter(s * end));
    each("bar and beat", &|s| map.bar_beat(s * quarters).bar as f64);
}

#[test]
#[ignore = "performance budget: run in release"]
fn the_biggest_map_is_built_within_a_frame() {
    let (tempos, meters) = changes(10_000);
    middle("a map with 10,000 changes", "ms", 16.0, |_| {
        let (tempos, meters) = (tempos.clone(), meters.clone());
        let t = Instant::now();
        black_box(TempoMap::new(48_000, tempos, meters));
        ms_since(t)
    });
}

/// 1,024 tracks, 10,240 clips.
fn big_song() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for t in 0..1_024 {
        let track = p
            .add_node(None, NodeKind::AudioTrack, &format!("T{t}"))
            .unwrap();
        for c in 0..10 {
            let clip = Clip {
                asset: format!("a{c}"),
                start: c * 96_000,
                length: 48_000,
                ..Default::default()
            };
            p.add_clip(track, &clip).unwrap();
        }
    }
    p
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_tempo_change_on_a_big_song_is_quick() {
    let mut p = big_song();
    black_box(p.snapshot());
    // The first one writes down which bar every clip is on: once per song.
    let t = Instant::now();
    p.set_tempo(121.0).unwrap();
    let edit = ms_since(t);
    let t = Instant::now();
    black_box(p.snapshot());
    println!(
        "the first tempo change: {edit:.0} ms, then its snapshot {:.0} ms",
        ms_since(t)
    );
    assert!(edit <= 800.0 * slack(), "{edit:.0} ms");
    middle("a later tempo change", "ms", 8.0, |i| {
        let t = Instant::now();
        p.set_tempo(90.0 + i as f64).unwrap();
        let took = ms_since(t);
        black_box(p.snapshot());
        took
    });
    middle("the snapshot after a tempo change", "ms", 8.0, |i| {
        p.set_tempo(130.0 + i as f64).unwrap();
        let t = Instant::now();
        black_box(p.snapshot());
        ms_since(t)
    });
    middle("the snapshot after one clip moves", "ms", 8.0, |i| {
        let clip = p.snapshot().roots[700].clips[3].id.clone();
        p.move_clip(&clip, 5_000_000 + i as i64, None).unwrap();
        let t = Instant::now();
        black_box(p.snapshot());
        ms_since(t)
    });
}

#[test]
#[ignore = "performance budget: run in release"]
fn restoring_a_version_of_a_big_song_is_quick() {
    let mut p = big_song();
    let v = p.save_version("all", 1_000).unwrap();
    for gone in [0, 1, 64, 512] {
        let all: Vec<_> = p.snapshot().roots.iter().map(|n| n.id).collect();
        for n in &all[..gone] {
            p.delete_node(*n).unwrap();
        }
        let t = Instant::now();
        p.restore_version(&v.id, 2_000 + gone as i64).unwrap();
        let restore = ms_since(t);
        let t = Instant::now();
        assert!(p.undo().unwrap());
        let undo = ms_since(t);
        println!("{gone} deleted tracks back: {restore:.0} ms, its undo {undo:.0} ms");
        assert_eq!(p.snapshot().roots.len(), 1_024 - gone);
        assert!(p.redo().unwrap());
        assert_eq!(p.snapshot().roots.len(), 1_024);
        assert!(restore.max(undo) <= 1_000.0 * slack());
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_snapshot_with_twenty_takes_on_each_of_64_tracks_is_quick() {
    let mut p = Project::new(Some(1)).unwrap();
    let takes = |t: usize| Recordings {
        takes: (0..20)
            .map(|i| NewTake {
                name: format!("Take 1, pass {}", i + 1),
                pass: i + 1,
                parts: vec![TakePart {
                    clip: Clip {
                        asset: format!("a{t}"),
                        start: 96_000,
                        length: 192_000,
                        offset: i64::from(i) * 192_000,
                        ..Default::default()
                    },
                    lead: 0,
                }],
            })
            .collect(),
        play: 19,
        ..Default::default()
    };
    let tracks: Vec<_> = (0..64)
        .map(|t| {
            let n = p.add_node(None, NodeKind::AudioTrack, &format!("T{t}"));
            let n = n.unwrap();
            assert_eq!(p.add_recordings(n, &takes(t)).unwrap().takes.len(), 20);
            n
        })
        .collect();
    let s = p.snapshot();
    assert!(s.roots.iter().all(|n| n.takes.len() == 20));
    middle("a snapshot after one track of 64 changed", "ms", 8.0, |i| {
        p.rename(tracks[i * 7], &format!("Now {i}")).unwrap();
        let t = Instant::now();
        black_box(p.snapshot());
        ms_since(t)
    });
    middle("a snapshot after the tempo changed", "ms", 8.0, |i| {
        p.set_tempo(90.0 + i as f64).unwrap();
        let t = Instant::now();
        black_box(p.snapshot());
        ms_since(t)
    });
}

/// M6 piece 8: what sixteen hands on sixteen controls wrote in ten minutes,
/// put in the song, heard of, written over and taken back.
#[test]
#[ignore = "performance budget: run in release"]
fn written_moves_are_stored_quickly() {
    const LANES: usize = 16;
    const POINTS: i64 = 4_000;
    let mut p = Project::new(Some(1)).unwrap();
    let tracks: Vec<_> = (0..LANES)
        .map(|t| {
            let n = p.add_node(None, NodeKind::AudioTrack, &format!("T{t}"));
            n.unwrap()
        })
        .collect();
    let every = 1_200 * GRAINS_PER_QUARTER / POINTS;
    let moves = |by: usize| -> Vec<LanePoint> {
        (0..POINTS)
            .map(|i| LanePoint::new(i * every + by as i64, f64::from((i % 97) as f32 * -0.31)))
            .collect()
    };
    let end = POINTS * every;
    let write = |p: &mut Project, i: usize| {
        let points = moves(i);
        let t = Instant::now();
        p.together(|p| {
            for n in &tracks {
                p.draw_lane(*n, &LaneTarget::Fader, (0, end), &points)?;
            }
            Ok(())
        })
        .unwrap();
        ms_since(t)
    };
    middle("64,000 written points stored", "ms", 35.0, |i| {
        write(&mut p, i)
    });
    middle("the snapshot after", "ms", 25.0, |i| {
        write(&mut p, i);
        let t = Instant::now();
        black_box(p.snapshot());
        ms_since(t)
    });
    middle("their undo", "ms", 100.0, |i| {
        write(&mut p, i);
        let t = Instant::now();
        assert!(p.undo().unwrap());
        ms_since(t)
    });
    // A selection of every point, a little up: each keeps its id.
    middle("all of one lane moved", "ms", 10.0, |i| {
        let mut points = p.lanes_of(tracks[0]).unwrap()[0].points.to_vec();
        points
            .iter_mut()
            .for_each(|p| p.value = -20.0 - i as f64 / 8.0);
        let t = Instant::now();
        p.edit_lane_points(tracks[0], &LaneTarget::Fader, &points)
            .unwrap();
        ms_since(t)
    });
}

/// Asked on every edit of a song with a frozen stack.
#[test]
#[ignore = "timed: run in release"]
fn whether_a_big_stacks_freeze_is_fresh_is_quick() {
    let mut p = Project::new(Some(1)).unwrap();
    let stack = p.add_node(None, NodeKind::SummingStack, "S").unwrap();
    for _ in 0..16 {
        let t = p.add_node(Some(stack), NodeKind::AudioTrack, "t").unwrap();
        for i in 0..100 {
            let c = Clip {
                asset: "a".into(),
                start: i * 48_000,
                length: 40_000,
                ..Clip::default()
            };
            p.add_clip(t, &c).unwrap();
        }
    }
    p.set_frozen(stack, Some(("f", 48_000))).unwrap();
    let s = p.snapshot();
    middle("a frozen stack of 1,600 clips", "ms", 2.0, |_| {
        let t = Instant::now();
        assert!(bl_model::freeze::is_fresh(&s, black_box(&s.roots[0])));
        ms_since(t)
    });
}
