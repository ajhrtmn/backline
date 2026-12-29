//! Mending and cleaning up by typing (alpha piece 3): every fix the window
//! has is a line, for a song that's open and one that can't be.

use bl_commands::mend::{mend_closed, mend_to_open, sheet, sheet_at};
use bl_commands::{quote, run, Context, Workspace};
use bl_model::Project;
use bl_project::ProjectBundle;
use std::fs;
use std::path::{Path, PathBuf};

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn ok(ws: &mut dyn Workspace, line: &str) -> String {
    match run(ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn wav(file: &Path, seed: u32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(file, spec).unwrap();
    for i in 0..500u32 {
        w.write_sample(i.wrapping_mul(seed) as i16).unwrap();
    }
    w.finalize().unwrap();
}

/// A song with one sound, whose names are hard on whoever quotes by hand.
fn song() -> (tempfile::TempDir, PathBuf, ProjectBundle) {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("It's 100% & é.backline");
    let mut b = ProjectBundle::create(&root, "Song", None).unwrap();
    ok(&mut b, "track.add audio \"My \\\"loud\\\" $HOME\"");
    let t = b.project().snapshot().roots[0].id;
    let take = d.path().join("Take 'one' $x.wav");
    wav(&take, 77);
    b.import_audio(&take, t, 0).unwrap();
    b.save().unwrap();
    (d, root, b)
}

fn sound(root: &Path) -> PathBuf {
    let mut all = fs::read_dir(root.join("Audio Files")).unwrap();
    all.next().unwrap().unwrap().path()
}

#[test]
fn a_missing_sound_is_said_found_and_taken_back_by_typing() {
    let (d, root, mut b) = song();
    assert_eq!(ok(&mut b, "mend"), "nothing's wrong");
    assert_eq!(ok(&mut b, "mend --read"), "nothing's wrong");
    let away = d.path().join("Far \"away\" $(dir)");
    if fs::create_dir(&away).is_err() {
        return; // Windows has no such names.
    }
    fs::rename(sound(&root), away.join("x.wav")).unwrap();
    let said = ok(&mut b, "mend");
    assert!(
        said.contains("is missing.") && said.contains("Find it: mend.find"),
        "{said}"
    );
    let s = sheet(&b, CTX.now_ms);
    assert_eq!(s.rows.len(), 1);
    assert!(s.rows[0].fixes[0].looks && s.undo.is_none());
    let line = format!(
        "{} {}",
        s.rows[0].fixes[0].line,
        quote(&away.to_string_lossy())
    );
    assert_eq!(ok(&mut b, &line), "Found 1 sound");
    assert_eq!(sheet(&b, CTX.now_ms).undo.as_deref(), Some("Found 1 sound"));
    assert_eq!(ok(&mut b, "mend"), "nothing's wrong");
    ok(&mut b, "mend.undo");
    let s = sheet(&b, CTX.now_ms);
    assert_eq!((s.rows.len(), s.undo, s.redo.is_some()), (1, None, true));
    // Without it, by the line that's offered.
    ok(&mut b, &s.rows[0].fixes[1].line);
    assert_eq!(ok(&mut b, "mend"), "nothing's wrong");
}

#[test]
fn a_plugin_without_its_settings_is_left_out_by_the_line_thats_offered() {
    let (_d, _root, mut b) = song();
    let id = b.project().snapshot().roots[0].id;
    b.project_mut()
        .add_insert(id, None, "compressor", &[])
        .unwrap();
    let mut all = b.project().snapshot().roots[0].inserts.clone();
    all[0].kind = "plugin:x".into();
    all[0].state = Some("0".repeat(64));
    b.project_mut().set_inserts(id, &all).unwrap();
    let s = sheet(&b, CTX.now_ms);
    assert_eq!(s.rows.len(), 1);
    ok(&mut b, &s.rows[0].fixes[0].line);
    assert!(b.project().snapshot().roots[0].inserts[0].bypass);
    assert!(sheet(&b, CTX.now_ms).rows.is_empty());
}

#[test]
fn a_song_that_cant_be_opened_is_mended_by_its_lines() {
    let (_d, root, b) = song();
    b.close().unwrap();
    fs::write(root.join("Project/song.loro"), "loro, once").unwrap();
    fs::write(root.join("Project/assets.json"), "[").unwrap();
    assert!(ProjectBundle::open(&root, None).is_err());
    let look = || {
        sheet_at(&root, false, CTX.now_ms, &|| true)
            .unwrap()
            .unwrap()
    };
    let s = look();
    assert_eq!(s.rows.iter().filter(|r| r.stops).count(), 2);
    for r in &s.rows {
        mend_closed(&root, &r.fixes[0].line, CTX.now_ms).unwrap();
    }
    assert!(look().rows.is_empty());
    // Not every line is for a closed song, and none is run by mistake.
    for bad in [
        "track.add audio X",
        "clean.up",
        "mend.take",
        "nonsense",
        "",
        "\"",
        "mend.take nobody",
    ] {
        assert!(mend_closed(&root, bad, CTX.now_ms).is_err(), "{bad}");
    }
    assert!(mend_closed(&root, "mend.undo", CTX.now_ms)
        .unwrap()
        .starts_with("Taken back: "));
    mend_closed(&root, "mend.undo", CTX.now_ms).unwrap();
    assert!(ProjectBundle::open(&root, None).is_err());
    assert_eq!(mend_to_open(&root, CTX.now_ms).unwrap().len(), 2);
    let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
    assert_eq!(ok(&mut b, "mend --read"), "nothing's wrong");
    assert!(ok(&mut b, "mend.forget").ends_with("came free"));
    assert_eq!(sheet(&b, CTX.now_ms).originals, 0);
}

#[test]
fn a_song_is_cleaned_up_and_its_bin_emptied_by_typing() {
    let (_d, _root, mut b) = song();
    assert_eq!(ok(&mut b, "clean"), "every sound is used");
    assert_eq!(ok(&mut b, "clean.up"), "every sound is used");
    assert_eq!(ok(&mut b, "bin"), "the bin is empty");
    let id = b.project().snapshot().roots[0].clips[0].id.clone();
    b.project_mut().delete_clip(&id).unwrap();
    let said = ok(&mut b, "clean");
    assert!(said.starts_with("1 sound nothing uses, 1 kB"), "{said}");
    let said = ok(&mut b, "clean.up");
    assert!(said.ends_with("they're kept for 30 days"), "{said}");
    let said = ok(&mut b, "bin");
    assert!(
        said.starts_with("1: 1 sound, ") && said.ends_with("kept for 30 more days"),
        "{said}"
    );
    assert_eq!(ok(&mut b, "bin.back 1"), "1 sound back in the song");
    assert!(run(&mut b, "bin.back 1", &CTX).is_err());
    assert!(run(&mut b, "bin.back x", &CTX).is_err());
    ok(&mut b, "clean.up");
    assert!(ok(&mut b, "bin.empty").ends_with("came free"));
    assert_eq!(ok(&mut b, "bin"), "the bin is empty");
}

#[test]
fn a_song_in_memory_says_to_save_it_first() {
    let mut p = Project::new(None).unwrap();
    for line in [
        "mend",
        "mend.find",
        "mend.undo",
        "clean",
        "clean.up",
        "bin",
        "bin.empty",
    ] {
        let why = run(&mut p, line, &CTX).unwrap_err().to_string();
        assert!(
            why.contains("save the song to a folder first"),
            "{line}: {why}"
        );
    }
}
