//! Budgets for the song's history and Bring over (M6 piece 14), as a window
//! asks for them. Run in release:
//! `cargo test --release -p bl-web --test perf -- --ignored --nocapture`.

use bl_commands::{run, Context, Workspace};
use bl_model::{Clip, NodeKind, Project};
use bl_project::ProjectBundle;
use bl_web::SongView;
use std::hint::black_box;
use std::time::Instant;

fn slack() -> f64 {
    let v = std::env::var("BL_PERF_SLACK").ok();
    v.and_then(|v| v.parse().ok()).unwrap_or(1.0)
}

/// The middle of so many goes, so one stall of a shared machine doesn't count.
fn middle(what: &str, budget: f64, times: usize, mut go: impl FnMut(usize)) {
    let mut took: Vec<f64> = (0..times)
        .map(|k| {
            let t = Instant::now();
            go(k);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    took.sort_by(f64::total_cmp);
    let (mid, worst) = (took[times / 2], took[times - 1]);
    println!("{what}: {mid:.1} ms (slowest {worst:.1}, budget {budget})");
    assert!(
        mid <= budget * slack(),
        "{what}: {mid:.1} ms, over {budget}"
    );
}

/// 64 tracks of 40 clips, and 200 Versions with edits between them.
fn song(p: &mut Project) {
    let mut tracks = Vec::new();
    for i in 0..64 {
        let t = p.add_node(None, NodeKind::AudioTrack, &format!("T{i}"));
        let t = t.unwrap();
        for k in 0..40i64 {
            let c = Clip {
                asset: format!("sha256-of-file-{k}"),
                start: k * 96_000,
                length: 90_000,
                ..Clip::default()
            };
            p.add_clip(t, &c).unwrap();
        }
        tracks.push(t);
    }
    p.add_section(0, 8 * 3_840, "Verse", 1).unwrap();
    p.add_section(8 * 3_840, 16 * 3_840, "Chorus", 2).unwrap();
    for v in 0..200usize {
        for e in 0..5usize {
            p.set_fader_db(tracks[(v * 7 + e) % 64], -((v + e) as f64 % 20.0))
                .unwrap();
        }
        p.save_version(&format!("mix {v}"), v as i64).unwrap();
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn the_lane_opens_in_200_ms_and_a_version_shows_in_100() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Song.backline");
    let mut b = ProjectBundle::create(&root, "Song", Some(1)).unwrap();
    song(b.project_mut());
    for k in 0..8 {
        b.new_alternate(&format!("Alternate {k}"), None, false, 1_000 + k)
            .unwrap();
        b.switch_alternate("song").unwrap();
    }
    b.close().unwrap();
    middle(
        "the lane, 200 Versions and 9 Alternates, first time",
        200.0,
        5,
        |_| {
            let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
            let t = Instant::now();
            let marks: usize = bl_commands::history::rows(&mut b)
                .iter()
                .map(|r| r.marks.len())
                .sum();
            println!(
                "  of which the marks {:.1} ms",
                t.elapsed().as_secs_f64() * 1e3
            );
            assert_eq!(marks, 200);
            b.close().unwrap();
        },
    );
    let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
    let ids: Vec<String> = b.history()[0].marks.iter().map(|v| v.id.clone()).collect();
    let now = b.project().snapshot();
    middle(
        "what the screen waits for before a Version is read",
        5.0,
        9,
        |_| {
            black_box(b.past("song").unwrap());
        },
    );
    middle(
        "a Version of 64 tracks, read and ready to draw",
        100.0,
        9,
        |k| {
            let mut s = b.song_at("song", &ids[k * 20]).unwrap();
            s.share_with(&now);
            black_box(SongView::of_song(&s));
        },
    );
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_chorus_on_64_tracks_is_brought_over_in_100_ms() {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("S.backline"), "S", Some(1)).unwrap();
    let p = b.project_mut();
    song(p);
    // Every track's chorus is another there.
    p.save_version("here", 1_000).unwrap();
    let now = p.snapshot();
    for n in &now.roots {
        for c in n
            .clips
            .iter()
            .filter(|c| (17..30).contains(&(c.start / 96_000 + 9)))
        {
            p.set_clip_gain(&c.id, -7.0).unwrap();
        }
    }
    p.save_version("there", 1_001).unwrap();
    let here = p.versions().into_iter().find(|v| v.name == "here").unwrap();
    p.restore_version(&here.id, 1_002).unwrap();
    for (what, line, budget) in [
        (
            "a chorus on 64 tracks",
            "bring there --section Chorus",
            100.0,
        ),
        ("one track", "bring there --track T3", 60.0),
        ("one that's here already", "bring there --track T3", 60.0),
    ] {
        let first = what.contains("already");
        if first {
            run(&mut b, line, &Context { now_ms: 5 }).unwrap();
        }
        let ws: &mut dyn Workspace = &mut b;
        let mut took = Vec::new();
        for k in 0..7 {
            let t = Instant::now();
            let done = run(ws, line, &Context { now_ms: 5 }).unwrap();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            if k == 0 {
                println!("  {what}, the first time: {ms:.1} ms");
            }
            took.push(ms);
            assert_eq!(done.changed, !first, "{}", done.message);
            if done.changed {
                ws.project_mut().undo().unwrap();
            }
        }
        took.sort_by(f64::total_cmp);
        println!(
            "{what}: {:.1} ms (slowest {:.1}, budget {budget})",
            took[3], took[6]
        );
        assert!(took[3] <= budget * slack(), "{what}: {:.1} ms", took[3]);
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_choice_is_changed_in_200_ms_on_64_tracks() {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("S.backline"), "S", Some(1)).unwrap();
    song(b.project_mut());
    let ctx = Context { now_ms: 5 };
    run(&mut b, "alt.new Other", &ctx).unwrap();
    for n in b.project().snapshot().roots.iter() {
        for c in n.clips.iter().filter(|c| c.start >= 8 * 96_000) {
            b.project_mut().set_clip_gain(&c.id, -7.0).unwrap();
        }
    }
    run(&mut b, "alt Main", &ctx).unwrap();
    run(&mut b, "song.comp", &ctx).unwrap();
    let mut at = 0;
    let first = Instant::now();
    run(&mut b, "section.choose Chorus=Other", &ctx).unwrap();
    println!(
        "the first choice: {:.1} ms",
        first.elapsed().as_secs_f64() * 1e3
    );
    middle("another choice for a chorus on 64 tracks", 200.0, 9, |_| {
        at += 1;
        let from = ["Other", "Main"][at % 2];
        let done = run(&mut b, &format!("section.choose Chorus={from}"), &ctx).unwrap();
        assert!(done.changed, "{}", done.message);
    });
    let s = b.project().snapshot();
    let most = s.roots.iter().map(|n| n.clips.len()).max().unwrap();
    assert!(most <= 43, "{most} clips on a track: they pile up");
    assert!(s.roots.iter().all(|n| n.takes.is_empty()));
}
