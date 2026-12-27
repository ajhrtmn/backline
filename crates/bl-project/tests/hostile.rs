//! Fuzz-style tests for audio files and project folders: damaged or crafted
//! input must never panic and must either work or return an error.

use bl_project::media::probe;
use bl_project::ProjectBundle;
use proptest::prelude::*;
use std::fs;

fn wav(channels: u16, rate: u32, bits: u16, float: bool, frames: usize) -> Vec<u8> {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("w.wav");
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: bits,
        sample_format: if float {
            hound::SampleFormat::Float
        } else {
            hound::SampleFormat::Int
        },
    };
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..frames * channels as usize {
        if float {
            w.write_sample((i as f32 * 0.01).sin()).unwrap();
        } else {
            w.write_sample(((i * 37) % 200) as i32 - 100).unwrap();
        }
    }
    w.finalize().unwrap();
    fs::read(&p).unwrap()
}

proptest! {
    #[test]
    fn damaged_wavs_never_crash_import(
        frames in 0usize..300,
        stereo in any::<bool>(),
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..6),
        cut in proptest::option::of(any::<prop::sample::Index>()),
    ) {
        let mut bytes = wav(if stereo { 2 } else { 1 }, 44_100, 16, false, frames);
        for (i, b) in &flips {
            let i = i.index(bytes.len());
            bytes[i] = *b;
        }
        if let Some(c) = cut {
            bytes.truncate(c.index(bytes.len()));
        }
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("in.wav");
        fs::write(&src, &bytes).unwrap();
        let _ = probe(&src);
        let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
        let t = b.project_mut().add_node(None, bl_model::NodeKind::AudioTrack, "T").unwrap();
        if let Ok(imported) = b.import_audio(&src, t, 0) {
            // Accepted files must convert (the project runs at 48 kHz) or fail cleanly.
            let _ = b.playable_path(&imported.clip.asset);
        }
    }

    #[test]
    fn random_files_in_a_project_folder_never_crash_open(
        song in proptest::collection::vec(any::<u8>(), 0..512),
        lock in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("R.backline");
        ProjectBundle::create(&root, "R", Some(1)).unwrap().close().unwrap();
        fs::write(root.join("Project").join("song.loro"), &song).unwrap();
        fs::write(root.join("Project").join(".session.lock"), &lock).unwrap();
        let _ = ProjectBundle::open(&root, Some(2));
    }
}

#[test]
fn odd_but_legal_formats_import_and_convert() {
    for (ch, rate, bits, float) in [
        (1, 8_000, 8, false),
        (2, 11_025, 24, false),
        (6, 96_000, 32, true),
        (1, 192_000, 16, false),
        (2, 22_050, 32, false),
    ] {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("in.wav");
        fs::write(&src, wav(ch, rate, bits, float, 500)).unwrap();
        let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
        let t = b
            .project_mut()
            .add_node(None, bl_model::NodeKind::AudioTrack, "T")
            .unwrap();
        let c = b.import_audio(&src, t, 0).unwrap().clip;
        let out = b.playable_path(&c.asset).unwrap();
        let info = probe(&out).unwrap();
        assert_eq!(
            (info.channels, info.sample_rate),
            (ch, 48_000),
            "{ch}ch {rate} Hz {bits}-bit"
        );
        assert_eq!(info.frames as i64, c.length);
    }
}

#[test]
fn absurd_headers_are_refused_not_crashed_on() {
    let d = tempfile::tempdir().unwrap();
    let base = wav(1, 48_000, 16, false, 10);
    // Patch the fmt chunk: channels at 22, rate at 24, bits at 34.
    for (at, val) in [
        (22usize, &0u16.to_le_bytes()[..]),
        (22, &500u16.to_le_bytes()),
        (24, &1u32.to_le_bytes()),
        (24, &u32::MAX.to_le_bytes()),
        (34, &0u16.to_le_bytes()),
        (34, &64u16.to_le_bytes()),
    ] {
        let mut b = base.clone();
        b[at..at + val.len()].copy_from_slice(val);
        let p = d.path().join("bad.wav");
        fs::write(&p, &b).unwrap();
        assert!(probe(&p).is_err(), "accepted a header patched at byte {at}");
    }
}

// ------------------------------------------------------- failure injection

fn track(b: &mut ProjectBundle) -> bl_model::NodeId {
    b.project_mut()
        .add_node(None, bl_model::NodeKind::AudioTrack, "T")
        .unwrap()
}

#[test]
fn a_clock_running_backwards_never_prunes_the_newest_autosave() {
    let d = tempfile::tempdir().unwrap();
    let b = ProjectBundle::create(d.path().join("C.backline"), "C", Some(1)).unwrap();
    let mut made = Vec::new();
    for now in [
        5_000, 4_000, -7, 3_000, 0, 2_000, 1_000, 6_000, 10, 20, 30, 40,
    ] {
        made.push(b.autosave(now).unwrap());
    }
    let left = bl_project::autosaves(b.root()).unwrap();
    assert_eq!(
        left.last(),
        made.last(),
        "the newest autosave must survive pruning"
    );
    let mut sorted = left.clone();
    sorted.sort();
    assert_eq!(left, sorted);
}

#[test]
fn an_audio_file_deleted_mid_session_is_an_error_not_a_crash() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("in.wav");
    fs::write(&src, wav(1, 44_100, 16, false, 100)).unwrap();
    let mut b = ProjectBundle::create(d.path().join("D.backline"), "D", Some(1)).unwrap();
    let t = track(&mut b);
    let c = b.import_audio(&src, t, 0).unwrap().clip;
    for e in fs::read_dir(b.root().join("Audio Files")).unwrap() {
        fs::remove_file(e.unwrap().path()).unwrap();
    }
    let _ = b.clear_cache();
    assert!(b.playable_path(&c.asset).is_err());
    assert!(!b.folder().verify().is_empty());
    b.save().unwrap(); // the song itself still saves
}

#[test]
fn a_project_folder_deleted_while_open_fails_save_loudly() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Gone.backline");
    let b = ProjectBundle::create(&root, "Gone", Some(1)).unwrap();
    // The OS lock may keep the folder alive on Windows; that's fine too.
    if fs::remove_dir_all(&root).is_ok() {
        assert!(b.save().is_err());
        assert!(b.autosave(1).is_ok() || b.autosave(1).is_err()); // no panic either way
    }
}

#[test]
fn leftovers_from_a_crash_mid_write_are_ignored() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Torn.backline");
    let mut b = ProjectBundle::create(&root, "Torn", Some(1)).unwrap();
    track(&mut b);
    b.save().unwrap();
    let good = b.project().snapshot();
    drop(b);
    // A crash between writing the temp file and renaming it leaves these.
    let pdir = root.join("Project");
    for name in [
        "song.loro.tmp",
        "song.loro.part",
        "assets.json.tmp",
        ".song.loro.tmp",
    ] {
        fs::write(pdir.join(name), b"half-written garbage").unwrap();
    }
    fs::write(
        pdir.join("Autosave").join("song-000000000000099.loro.tmp"),
        b"x",
    )
    .ok();
    let (b, report) = ProjectBundle::open(&root, Some(2)).unwrap();
    assert!(report.previous_session_unclean);
    assert_eq!(b.project().snapshot(), good);
}

#[test]
fn a_read_only_project_opens_and_refuses_to_save_cleanly() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("RO.backline");
    ProjectBundle::create(&root, "RO", Some(1))
        .unwrap()
        .close()
        .unwrap();
    let song = root.join("Project").join("song.loro");
    let original = fs::metadata(&song).unwrap().permissions();
    let mut perm = original.clone();
    perm.set_readonly(true);
    fs::set_permissions(&song, perm).unwrap();
    if let Ok((mut b, _)) = ProjectBundle::open(&root, Some(2)) {
        track(&mut b);
        // Atomic rename over a read-only file fails on Windows and works on
        // Unix (the folder is writable). Either way: no panic, and on failure
        // the original file is untouched.
        let before = fs::read(&song).unwrap();
        if b.save().is_err() {
            assert_eq!(fs::read(&song).unwrap(), before);
        }
    }
    let _ = fs::set_permissions(&song, original);
}

#[test]
fn importing_the_same_file_twice_and_odd_paths() {
    let d = tempfile::tempdir().unwrap();
    let odd = d.path().join("ünïcødé 🎸 take (final) [2].wav");
    fs::write(&odd, wav(2, 48_000, 24, false, 50)).unwrap();
    let mut b = ProjectBundle::create(d.path().join("Odd.backline"), "Odd", Some(1)).unwrap();
    let t = track(&mut b);
    let a = b.import_audio(&odd, t, 0).unwrap();
    let a2 = b.import_audio(&odd, t, 48_000).unwrap();
    assert_eq!(a.asset_id, a2.asset_id, "same bytes, one asset");
    assert_eq!(b.project().snapshot().roots[0].clips.len(), 2);
    assert!(b.import_audio(d.path().join("missing.wav"), t, 0).is_err());
    assert!(
        b.import_audio(d.path(), t, 0).is_err(),
        "a folder isn't audio"
    );
    let empty = d.path().join("empty.wav");
    fs::write(&empty, b"").unwrap();
    assert!(b.import_audio(&empty, t, 0).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    /// A song from somebody else says a clip plays a patch: whatever its file
    /// has in it, under a name that's right, nothing panics, and the clip is
    /// still played, drawn, smoothed and joined.
    #[test]
    fn a_patch_file_with_anything_in_it_never_breaks_a_song(
        shape in (1u16..4, prop::sample::select(vec![8_000u32, 48_000]), 0usize..200),
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..8),
        nan in any::<bool>(),
        (from, length) in (0i64..1_200, 1i64..300),
        speed in prop::sample::select(vec!["", "2x", "0.5x"]),
    ) {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("in.wav");
        fs::write(&src, wav(2, 48_000, 16, false, 1_000)).unwrap();
        let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
        let t = b.project_mut().add_node(None, bl_model::NodeKind::AudioTrack, "T").unwrap();
        b.import_audio(&src, t, 0).unwrap();
        let id = b.project().snapshot().roots[0].clips[0].id.clone();
        let mut bytes = wav(shape.0, shape.1, 32, true, shape.2);
        if nan && bytes.len() > 4 {
            let at = bytes.len() - 4;
            bytes[at..].copy_from_slice(&f32::NAN.to_le_bytes());
        }
        for (i, v) in &flips {
            let i = i.index(bytes.len());
            bytes[i] = *v;
        }
        let file = bl_assets::kept::PATCHES.write(b.root(), &bytes).unwrap();
        b.project_mut().patch_clip(&id, from, length, &file).unwrap();
        if let Some(x) = speed.strip_suffix('x') {
            let to = (1_000.0 / x.parse::<f64>().unwrap()) as i64;
            b.project_mut().stretch_clip(&id, bl_model::Edge::End, to).unwrap();
        }
        let c = b.project().clip(&id).unwrap().1;
        let peak = b.peak_heard(&c, 0, 1_000).unwrap();
        prop_assert!(peak.is_finite());
        let patch = &c.patches.all()[0];
        if b.copies().has_patch(patch) {
            // Then it's one the engine can be given.
            prop_assert!(!nan || !flips.is_empty());
        }
        for piece in [None, Some(0), Some(9)] {
            let ask = bl_edit::overview::Ask {
                asset: c.asset.clone(),
                patches: c.patches.clone(),
                piece,
            };
            b.want_waves(vec![ask]);
            while b.waves().busy() && b.waves().take().is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        b.smooth(&id, 400, 420).unwrap();
        let right = b.project_mut().split_clip(&id, c.end() / 2).unwrap();
        b.join_clips(&[id, right]).unwrap();
    }
}
