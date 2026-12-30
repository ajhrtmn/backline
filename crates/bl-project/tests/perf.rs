//! Performance budgets. Each test states a budget and fails if it's missed.
//!
//! They're `#[ignore]`d so the debug `cargo test` stays fast; run them in
//! release mode (CI does, on every push):
//!
//!     cargo test --release -p bl-project --test perf -- --ignored --nocapture
//!
//! Budgets are set for the slowest reference machine with headroom for shared
//! CI runners (about 4-5x what a modest Windows PC measures). If one fails,
//! look at what got slower before raising it.

use bl_model::{courses, Clip, NodeKind, Project};
use bl_project::copies::{copy_id, Settings, Use, Want};
use bl_project::ProjectBundle;
use bl_record::{Pass, Piece, Recording, Taken};
use std::fs;
use std::time::{Duration, Instant};

/// Shared CI machines are slower and noisier than the reference machines, so CI
/// sets `BL_PERF_SLACK` (e.g. 2, or 4 on the Intel Mac VMs). Locally it's 1.
fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

fn timed<T>(what: &str, budget_ms: u64, f: impl FnOnce() -> T) -> T {
    let budget_ms = (budget_ms as f64 * slack()).round() as u64;
    let t = Instant::now();
    let out = f();
    let took = t.elapsed();
    println!(
        "{what}: {:.1} ms (budget {budget_ms} ms)",
        took.as_secs_f64() * 1e3
    );
    assert!(
        took <= Duration::from_millis(budget_ms),
        "{what} took {took:?}, over its {budget_ms} ms budget"
    );
    out
}

/// The middle one of nine times, against the budget. One stall of a shared
/// machine moves the slowest, not the middle; slower code moves them all.
fn middle_of_nine(what: &str, budget_ms: f64, mut time: impl FnMut(i64) -> Duration) {
    let budget_ms = budget_ms * slack();
    let mut took: Vec<f64> = (0..9).map(|i| time(i).as_secs_f64() * 1e3).collect();
    took.sort_by(f64::total_cmp);
    let (middle, slowest) = (took[4], took[8]);
    println!("{what}: {middle:.1} ms, slowest {slowest:.1} (budget {budget_ms:.0} ms)");
    assert!(
        middle <= budget_ms,
        "{what} took {middle:.1} ms, over its {budget_ms:.0} ms budget"
    );
}

/// Nine edits, each timed from after the edit to its new snapshot.
fn timed_after_each_edit(
    what: &str,
    budget_ms: f64,
    p: &mut Project,
    edit: impl Fn(&mut Project, i64),
) {
    middle_of_nine(what, budget_ms, |i| {
        edit(p, i);
        let t = Instant::now();
        std::hint::black_box(p.snapshot());
        t.elapsed()
    });
}

/// A big session: 32 stacks × 32 tracks, 10 clips each = 1,024 tracks, 10,240 clips.
fn big_project() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for s in 0..32 {
        let stack = p
            .add_node(None, NodeKind::SummingStack, &format!("Stack {s}"))
            .unwrap();
        for t in 0..32 {
            let tr = p
                .add_node(Some(stack), NodeKind::AudioTrack, &format!("Track {s}.{t}"))
                .unwrap();
            for c in 0..10 {
                p.add_clip(
                    tr,
                    &Clip {
                        asset: format!("a{c}"),
                        start: c * 96_000,
                        length: 48_000,
                        offset: 0,
                        gain_db: 0.0,
                        ..Default::default()
                    },
                )
                .unwrap();
            }
        }
    }
    p
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_thousand_track_session_builds_reads_saves_and_loads_in_budget() {
    let mut p = timed("build 1,024 tracks + 10,240 clips", 1_500, big_project);
    // The first snapshot reads every clip; later ones re-read only the clip
    // lists that changed (bl-model's cache.rs).
    // The best of three songs: a machine that stalls once isn't slow code.
    let mut s = p.snapshot();
    let bytes = timed("save to bytes", 250, || p.save().unwrap());
    let first = (0..3).map(|_| {
        p = big_project();
        let t = Instant::now();
        s = p.snapshot();
        t.elapsed()
    });
    let first = first.min().unwrap().as_secs_f64() * 1e3;
    println!("first snapshot (reads everything): {first:.1} ms (budget 60 ms)");
    assert!(first <= 60.0 * slack(), "first snapshot took {first:.1} ms");
    assert_eq!(s.walk().len(), 32 + 1_024);
    println!("  song size: {} KiB", bytes.len() / 1024);
    // Loro decodes a loaded song lazily, so the first snapshot pays for the
    // decode: time opening as load + first snapshot together.
    let (q, first) = timed("open: load + first snapshot", 160, || {
        let q = Project::load(&bytes, Some(2)).unwrap();
        let first = q.snapshot();
        (q, first)
    });
    assert_eq!(first, s);
    assert_eq!(q.snapshot(), s);
    // The GUI rebuilds a snapshot after every edit: that must fit well inside
    // a 60 Hz frame.
    let track = s.roots[7].children[9].id;
    let clip = s.roots[7].children[9].clips[3].id.clone();
    timed_after_each_edit("snapshot after one clip edit", 8.0, &mut p, |p, i| {
        p.move_clip(&clip, 5_000_000 + i, None).unwrap();
    });
    timed_after_each_edit("snapshot after one fader move", 8.0, &mut p, |p, i| {
        p.set_fader_db(track, -6.0 - i as f64).unwrap();
    });
    // The last of each is in it: nothing timed was a stale copy.
    let after = &p.snapshot().roots[7].children[9];
    assert!(after.clips.iter().any(|c| c.start == 5_000_008));
    assert_eq!(after.fader_db, -14.0);
}

#[test]
#[ignore = "performance budget: run in release"]
fn one_edit_on_a_big_session_is_instant() {
    let mut p = big_project();
    let id = p.snapshot().roots[5].children[7].id;
    timed("100 fader moves (each one undo step)", 20, || {
        for i in 0..100 {
            p.set_fader_db(id, -(i as f64) / 10.0).unwrap();
        }
    });
    timed("undo one move", 5, || assert!(p.undo().unwrap()));
}

fn write_wav(path: &std::path::Path, rate: u32, seconds: u32) {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..(rate * seconds) {
        let v = (((i as f32) * 0.03).sin() * 4_000_000.0) as i32;
        w.write_sample(v).unwrap();
        w.write_sample(-v).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
#[ignore = "performance budget: run in release"]
fn importing_and_converting_a_long_take_is_in_budget() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("take.wav");
    write_wav(&src, 44_100, 120); // 2 minutes, stereo 24-bit (~30 MB)
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "T")
        .unwrap();
    let c = timed("import 2 min stereo (copy + hash)", 300, || {
        b.import_audio(&src, t, 0).unwrap().clip
    });
    timed("convert 2 min 44.1 → 48 kHz", 1_500, || {
        b.playable_path(&c.asset).unwrap()
    });
    timed("second request hits the cache", 10, || {
        b.playable_path(&c.asset).unwrap()
    });
}

#[test]
#[ignore = "performance budget: run in release"]
fn a_hundred_takes_are_placed_at_once() {
    // On a real disk: the system's temporary folder can be in memory, where
    // a flush costs nothing.
    let d = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Gtr")
        .unwrap();
    // 100 times round four bars, on eight tracks: 13 minutes in one file each,
    // which the recorder has already written and hashed.
    let mut tracks = vec![t];
    for i in 1..8 {
        let p = b.project_mut();
        tracks.push(
            p.add_node(None, NodeKind::AudioTrack, &format!("T{i}"))
                .unwrap(),
        );
    }
    // Songs aren't empty when they're recorded into.
    for t in &tracks {
        for c in 0..50 {
            let c = Clip {
                asset: "sha256-of-something".into(),
                start: c * 96_000,
                length: 96_000,
                ..Default::default()
            };
            b.project_mut().add_clip(*t, &c).unwrap();
        }
    }
    let folder = b.recording_folder();
    for turn in 0..3 {
        fs::create_dir_all(&folder).unwrap();
        let journal = folder.join("x.recording");
        fs::write(&journal, "x").unwrap();
        let files = b.name_takes(&tracks).unwrap().into_iter().map(|f| {
            let path = folder.join(&f.name).with_extension("wav");
            fs::write(&path, &f.name).unwrap();
            Taken {
                hash: bl_assets::hash_file(&path).unwrap(),
                path,
                node: f.node,
                name: f.name,
                frames: 100 * 384_000,
                flaws: Default::default(),
            }
        });
        let pass = |k: i64| Pass {
            number: k as u32 + 1,
            pieces: vec![Piece {
                pos: 384_000,
                offset: k * 384_000,
                length: 384_000,
                since: 0,
            }],
            cut: false,
        };
        let rec = Recording {
            rate: 48_000,
            date: "2026-12-22".into(),
            time: "21:00:00".into(),
            note: String::new(),
            files: files.collect(),
            passes: (0..100).map(pass).collect(),
            lost: 0,
            problem: None,
            journal,
            held: None,
        };
        let waited = bl_assets::time_writing();
        let t = Instant::now();
        b.add_recording(rec).unwrap();
        std::hint::black_box(b.project().snapshot());
        let took = t.elapsed();
        let disk = bl_assets::time_writing() - waited;
        // Here the disk counts too. On a shared machine it's busy with other
        // people's work (180 ms for one small file was seen), so there it's
        // told but not counted.
        let counted = if slack() > 1.0 { took - disk } else { took };
        let budget = Duration::from_millis(100).mul_f64(slack());
        println!(
            "100 takes on each of 8 tracks, turn {turn}: {took:.1?}, {disk:.1?} of it the disk's (budget {budget:?})"
        );
        assert!(
            counted <= budget,
            "{counted:?} is over the {budget:?} budget"
        );
        // Undone, so that every turn is alike.
        b.project_mut().undo().unwrap();
    }
}

#[test]
#[ignore = "performance budget: run in release"]
fn opening_a_project_with_many_autosaves_is_quick() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("A.backline");
    let mut b = ProjectBundle::create(&root, "A", Some(1)).unwrap();
    *b.project_mut() = big_project();
    b.save().unwrap();
    for i in 0..30 {
        b.autosave(i).unwrap();
    }
    b.close().unwrap();
    // Stray files the app didn't write shouldn't slow it down either.
    for i in 0..2_000 {
        fs::write(
            root.join("Project")
                .join("Autosave")
                .join(format!("junk-{i}.txt")),
            b"x",
        )
        .unwrap();
    }
    timed("open a 1,024-track project", 100, || {
        ProjectBundle::open(&root, Some(2)).unwrap()
    });
}

/// M6 piece 11's budget is 300 ms with the engine's part, which
/// tests/cpp/Alternates.cpp times; this is what the folder may take of it.
/// The song has a past: 3,000 edits, and as many again in the other one.
#[test]
#[ignore = "performance budget: run in release"]
fn switching_alternates_of_a_64_track_song_is_instant() {
    let d = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = d.path().join("A.backline");
    let mut b = ProjectBundle::create(&root, "A", Some(1)).unwrap();
    let edits = |p: &mut Project, all: &[bl_model::NodeId]| {
        for i in 0..3_000 {
            p.set_fader_db(all[i % all.len()], -((i % 50) as f64))
                .unwrap();
        }
    };
    let mut all = Vec::new();
    for t in 0..64 {
        let p = b.project_mut();
        let name = format!("Track {t}");
        let n = p.add_node(None, NodeKind::AudioTrack, &name).unwrap();
        for c in 0..20 {
            let clip = Clip {
                asset: format!("a{c}"),
                start: c * 96_000,
                length: 48_000,
                ..Default::default()
            };
            p.add_clip(n, &clip).unwrap();
        }
        all.push(n);
    }
    edits(b.project_mut(), &all);
    let other = b.new_alternate("B", None, false, 1).unwrap();
    edits(b.project_mut(), &all);
    b.close().unwrap();
    let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
    // It opens where it was closed, in B.
    let main = b.alternates()[0].id.clone();
    let mut next = main.clone();
    let mut level = -9.0;
    let mut go = |b: &mut ProjectBundle| {
        // Something new, so the one that's left has to be saved.
        level -= 0.25;
        b.project_mut().set_fader_db(all[3], level).unwrap();
        let flush = bl_assets::time_writing();
        let t = Instant::now();
        b.switch_alternate(&next).unwrap();
        std::hint::black_box(b.project().snapshot());
        let took = t.elapsed();
        next = if next == other {
            main.clone()
        } else {
            other.clone()
        };
        assert!(b.open_alternate().id != next);
        // What the disk takes to say it has it is the disk's.
        took.saturating_sub(bl_assets::time_writing() - flush)
    };
    let first = go(&mut b);
    println!("the first, from its file: {first:?} (budget 150 ms)");
    assert!(first.as_secs_f64() <= 0.150 * slack(), "{first:?}");
    middle_of_nine("switch to one opened before", 60.0, |_| go(&mut b));
}

/// ADR-0012's budget: a new tempo on a song of 48 recordings, and every one
/// of them has something to play at the playhead within a second. The good
/// copies are being made on the same cores meanwhile, as they are in the app.
#[test]
#[ignore = "performance budget: run in release"]
fn after_a_tempo_change_48_tracks_have_something_to_play() {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("Big.backline"), "Big", None).unwrap();
    b.stretch_with(Settings {
        stretcher: std::sync::Arc::new(bl_stretch::RubberBand),
        ..Settings::default()
    });
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut seed = 7u32;
    for t in 0..48 {
        let wav = d.path().join(format!("take {t}.wav"));
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..30 * 48_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = i as f32 / 48_000.0;
            let v = (at * 220.0 * std::f32::consts::TAU).sin() * 9_000.0;
            let v = (v * (-(at % 0.5) * 6.0).exp()) as i16 + (seed >> 22) as i16;
            w.write_sample(v).unwrap();
            w.write_sample(v / 2).unwrap();
        }
        w.finalize().unwrap();
        let track = b
            .project_mut()
            .add_node(None, NodeKind::AudioTrack, &format!("T{t}"))
            .unwrap();
        b.import_audio(&wav, track, 0).unwrap();
    }
    b.copies().playhead(12 * 48_000);
    let mut slowest = Duration::ZERO;
    for bpm in [100.0, 133.0, 90.0] {
        b.project_mut().set_tempo(bpm).unwrap();
        let t = Instant::now();
        let s = b.project().snapshot();
        let mut wants = Vec::new();
        for n in &s.roots {
            for (c, course) in n.clips.iter().zip(courses(&n.clips, &s.tempo)) {
                wants.push(Want {
                    id: copy_id(&c.asset, &course.sound, 0, &c.patches, s.sample_rate),
                    asset: c.asset.clone(),
                    sound: course.sound.clone(),
                    transpose: 0,
                    patches: Default::default(),
                    uses: vec![Use {
                        start: c.start,
                        end: c.end(),
                        offset: course.offset,
                        repeat: course.repeat,
                    }],
                });
            }
        }
        assert_eq!(wants.len(), 48);
        let ids: Vec<String> = wants.iter().map(|w| w.id.clone()).collect();
        b.want_copies(wants);
        while b.copies().waits(ids.iter().map(String::as_str)) {
            std::thread::sleep(Duration::from_millis(1));
        }
        println!(
            "{bpm} BPM: 48 clips in {:.0} ms",
            t.elapsed().as_secs_f64() * 1e3
        );
        slowest = slowest.max(t.elapsed());
    }
    b.copies().stop();
    assert_eq!(b.copies().problems(), Vec::<String>::new());
    let budget = Duration::from_secs_f64(slack());
    assert!(slowest <= budget, "{slowest:?}, over {budget:?}");
}

/// The first time a long file is seen, and every time after.
#[test]
#[ignore = "performance budget: run in release"]
fn a_ten_minute_files_waveform_is_there_at_once() {
    use bl_edit::overview::{Ask, Made};
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("long.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..48_000i64 * 600 * 2 {
        let x = (i * 7_919) % 8_000_000 - 4_000_000;
        w.write_sample(x as i32).unwrap();
    }
    w.finalize().unwrap();
    let mut b = ProjectBundle::create(dir.path().join("A.backline"), "A", None).unwrap();
    let t = b.project_mut().add_node(None, NodeKind::AudioTrack, "T");
    let asset = b.import_audio(&wav, t.unwrap(), 0).unwrap().clip.asset;
    let get = |piece| loop {
        let ask = Ask {
            asset: asset.clone(),
            patches: Default::default(),
            piece,
        };
        b.want_waves(vec![ask]);
        if let Some((_, made)) = b.waves().take().pop() {
            assert!(!matches!(made, Made::Failed(_)), "{made:?}");
            break made;
        }
        std::thread::sleep(Duration::from_micros(100));
    };
    timed("waveform of 10 min of stereo, first time", 1_500, || {
        get(None)
    });
    // Read from the kept file, not made again: that would put a new one there.
    let kept = || {
        let dir = b.root().join("Project/Cache/Waves");
        let file = fs::read_dir(dir).unwrap().next().unwrap().unwrap();
        (
            file.path(),
            file.path().metadata().unwrap().modified().unwrap(),
        )
    };
    let first = kept();
    middle_of_nine("the same, kept", 30.0, |_| {
        let t = Instant::now();
        get(None);
        t.elapsed()
    });
    assert_eq!(kept(), first, "the kept one was made again");
    timed("2.7 s of its samples for a close look", 60, || {
        get(Some(50))
    });
}

/// Asked for both sides whenever what's compared by ear changes.
#[test]
#[ignore = "performance budget: run in release"]
fn a_thousand_track_song_has_its_fingerprint_in_30_ms() {
    let s = big_project().snapshot();
    middle_of_nine("a fingerprint of 10,240 clips", 30.0, |_| {
        let t = Instant::now();
        assert_eq!(bl_project::mixes::fingerprint(&s, 48_000, "a").len(), 32);
        t.elapsed()
    });
}

/// A thousand clicks drawn out of one clip: what opening the song and
/// reading it cost more than without them.
#[test]
#[ignore = "performance budget: run in release"]
fn a_thousand_patches_add_under_a_millisecond_to_opening_a_song() {
    let song = |many: i64| {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let c = Clip {
            asset: "a".into(),
            length: 48_000 * 600,
            ..Default::default()
        };
        let id = p.add_clip(t, &c).unwrap();
        for k in 0..many {
            p.patch_clip(&id, k * 20_000, 40, &format!("{k:064x}"))
                .unwrap();
        }
        p.save().unwrap()
    };
    let (without, with) = (song(0), song(1_000));
    let open = |bytes: &[u8]| {
        let t = Instant::now();
        let p = Project::load(bytes, Some(2)).unwrap();
        let s = p.snapshot();
        let took = t.elapsed();
        (took, s.roots[0].clips[0].patches.all().len())
    };
    assert_eq!((open(&without).1, open(&with).1), (0, 1_000));
    middle_of_nine("1,000 patches in a song", 1.0, |_| {
        let bare = (0..5).map(|_| open(&without).0).min().unwrap();
        open(&with).0.saturating_sub(bare)
    });
}

/// A patch written, and the song's patches weighed, among a thousand.
#[test]
#[ignore = "performance budget: run in release"]
fn drawing_on_a_ten_minute_recording_is_instant() {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Vox")
        .unwrap();
    let file = d.path().join("long.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&file, spec).unwrap();
    for i in 0..48_000 * 600 * 2 {
        w.write_sample((i * 7919) % 2_000_000).unwrap();
    }
    w.finalize().unwrap();
    b.import_audio(&file, t, 0).unwrap();
    let id = b.project().snapshot().roots[0].clips[0].id.clone();
    for k in 0..1_000 {
        let at = k * 20_000;
        b.draw_patch(&id, &[(at, 0.1), (at + 40, k as f32 / 1_000.0)], None)
            .unwrap();
    }
    middle_of_nine("smoothing a click", 30.0, |i| {
        let t = Instant::now();
        b.smooth(&id, 25_000_000 + i * 1_000, 25_000_100 + i * 1_000)
            .unwrap();
        t.elapsed()
    });
}

/// A song with 1,000 sounds, half of them used by a clip now and all of them
/// in one of its 100 Versions but for 100 that nothing uses.
fn a_lot_of_sounds(root: &std::path::Path) -> ProjectBundle {
    let mut b = ProjectBundle::create(root, "Long", None).unwrap();
    let track = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "T")
        .unwrap();
    let from = root.with_extension("wav");
    for i in 0..1000u32 {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&from, spec).unwrap();
        for k in 0..200u32 {
            w.write_sample((k * 3 + i * 7) as i16).unwrap();
        }
        w.write_sample((i % 30_000) as i16).unwrap();
        w.finalize().unwrap();
        b.import_audio(&from, track, i64::from(i) * 300).unwrap();
    }
    let now = b.project().snapshot();
    let clips: Vec<_> = now.roots[0].clips.iter().map(|c| c.id.clone()).collect();
    for c in &clips[..100] {
        b.project_mut().delete_clip(c).unwrap();
    }
    for v in 0..100i64 {
        b.project_mut().save_version(&format!("v{v}"), v).unwrap();
        for c in &clips[100 + v as usize * 4..104 + v as usize * 4] {
            b.project_mut().delete_clip(c).unwrap();
        }
    }
    b.save().unwrap();
    b
}

#[test]
#[ignore = "performance budget: run in release mode"]
fn a_song_is_looked_over_mended_and_cleaned_up_without_a_wait() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Long.backline");
    let mut b = a_lot_of_sounds(&root);
    // What every opening pays for, healthy or not.
    middle_of_nine("a glance at 1,000 sounds", 10.0, |_| {
        let t = Instant::now();
        assert!(b.glance().troubles(0).is_empty());
        t.elapsed()
    });
    // On a thread, but not for long.
    let spares = timed("what's unused, by 100 Versions", 1_500, || {
        b.spares().unwrap()
    });
    assert_eq!(
        (spares.unused.len(), spares.only_versions.len()),
        (100, 400)
    );
    b.expect_clean(spares);
    let gone = timed("100 sounds to the bin", 250, || b.clean_up(1).unwrap());
    assert_eq!(gone.len(), 100);
    // The same renames and disk syncs as going there, so the same budget: on
    // CI's Mac the disk alone once took 200 ms.
    timed("and back", 250, || b.unmend(false).unwrap());

    // 50 of them are in a folder with 5,000 other files.
    let away = d.path().join("away");
    fs::create_dir(&away).unwrap();
    for i in 0..5_000u32 {
        fs::write(away.join(format!("{i}.wav")), i.to_le_bytes()).unwrap();
    }
    let used = &b.project().snapshot().roots[0].clips;
    for c in &used[..50] {
        let path = b.folder().get(&c.asset).unwrap().path.clone();
        let name = path.rsplit('/').next().unwrap();
        fs::rename(root.join(&path), away.join(format!("x{name}"))).unwrap();
    }
    b.close().unwrap();
    timed("a look at a damaged song that's closed", 100, || {
        let found = bl_project::mend::look(&root, false).unwrap();
        assert_eq!(found.sounds.len(), 50);
    });
    let does = bl_project::mend::judge::Does::Find(Some(away));
    let said = timed("50 sounds found among 5,000 files", 250, || {
        bl_project::mend::mend(&root, &does, 2).unwrap()
    });
    assert_eq!(said, "Found 50 sounds");
}

/// A few seconds after an edit, on the window's thread: it has to pass
/// unnoticed.
#[test]
#[ignore = "performance budget: run in release"]
fn what_was_just_done_is_autosaved_unnoticed() {
    let d = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let mut b = ProjectBundle::create(d.path().join("A.backline"), "A", Some(1)).unwrap();
    for t in 0..64 {
        let p = b.project_mut();
        let n = p
            .add_node(None, NodeKind::AudioTrack, &format!("T{t}"))
            .unwrap();
        for c in 0..20 {
            let clip = Clip {
                asset: format!("a{c}"),
                start: c * 96_000,
                length: 48_000,
                ..Default::default()
            };
            p.add_clip(n, &clip).unwrap();
        }
    }
    let mut now = 0;
    middle_of_nine("autosave after an edit, 64 tracks", 25.0, |i| {
        b.project_mut()
            .add_node(None, NodeKind::AudioTrack, &format!("N{i}"))
            .unwrap();
        now += 5_000;
        let t = Instant::now();
        b.autosave(now).unwrap();
        t.elapsed()
    });
}
