//! `backline doctor`: check a project folder without changing the song.
//!
//! Looks at, in order: is it a project; is the asset list safe; is it open
//! elsewhere; did the last session crash, leaving newer work in an autosave;
//! does the song load, and each of its Alternates; is every file present and
//! unchanged; does every clip point at a known file. `--clear-cache` also deletes converted copies
//! (they're rebuilt when needed).

use bl_assets::{AssetError, AssetProblem, ProjectFolder, PROJECT_DIR};
use bl_project::{ProjectBundle, ProjectError};
use std::io::Write;
use std::path::Path;

pub(crate) fn check(root: &Path, clear_cache: bool, out: &mut dyn Write) -> i32 {
    let mut problems = 0;
    let mut say = |ok: bool, line: String| {
        if !ok {
            problems += 1;
        }
        let _ = writeln!(out, "{} {line}", if ok { "ok  " } else { "FIX " });
    };

    if !root.join(PROJECT_DIR).is_dir() {
        say(
            false,
            format!(
                "{} isn't a Backline project folder",
                bl_privacy::display_path(root)
            ),
        );
        return crate::FAILED;
    }
    match ProjectFolder::open(root) {
        Ok(f) => say(
            true,
            format!("asset list: {} files", f.manifest().assets.len()),
        ),
        Err(AssetError::BadManifest(why)) => {
            say(false, format!("the asset list is unsafe or damaged: {why}"));
            say(false, "Backline won't open this project as it is".into());
            return crate::FAILED;
        }
        Err(e) => {
            say(false, format!("the asset list can't be read: {e}"));
            return crate::FAILED;
        }
    }

    let (mut bundle, report) = match ProjectBundle::open(root, None) {
        Ok(x) => x,
        Err(ProjectError::AlreadyOpen(_)) => {
            say(
                false,
                "it's open in Backline right now; close it to check the rest".into(),
            );
            return crate::FAILED;
        }
        Err(e) => {
            say(false, format!("the song won't load: {e}"));
            let autosaves = bl_project::autosaves(root).map(|v| v.len()).unwrap_or(0);
            if autosaves > 0 {
                let _ = writeln!(
                    out,
                    "     {autosaves} autosaves in Project/Autosave may hold a good copy"
                );
            }
            return crate::FAILED;
        }
    };

    if report.previous_session_unclean {
        say(false, "the last session didn't close cleanly".into());
    } else {
        say(true, "the last session closed cleanly".into());
    }
    if let Some(a) = &report.newer_autosave {
        say(
            false,
            format!(
                "an autosave is newer than the saved song ({}); open the song in Backline to recover it",
                a.file_name().and_then(|n| n.to_str()).unwrap_or("?")
            ),
        );
    }

    let s = bundle.project().snapshot();
    let all = s.walk();
    let clips: usize = all.iter().map(|(_, n)| n.clips.len()).sum();
    say(
        true,
        format!(
            "song \"{}\": {} tracks and stacks, {clips} clips, {} Versions, {} Hz",
            s.title,
            all.len(),
            bundle.project().versions().len(),
            s.sample_rate
        ),
    );

    let mut played = sounds(bundle.project());
    if let Some(trouble) = &report.trouble {
        say(false, trouble.clone());
    }
    let open = bundle.open_alternate().id.clone();
    let others: Vec<_> = bundle.alternates().to_vec();
    for a in others.iter().filter(|a| a.id != open) {
        let what = if a.sketch { "sketch" } else { "Alternate" };
        match bundle.in_alternate(&a.id, |b| Ok(sounds(b.project()))) {
            Ok(s) => {
                say(
                    true,
                    format!("{what} \"{}\": {} sound clips", a.name, s.len()),
                );
                played.extend(s);
            }
            Err(e) => say(false, format!("{what} \"{}\" won't open: {e}", a.name)),
        }
    }

    let folder = bundle.folder();
    let bad = folder.verify();
    if bad.is_empty() {
        say(true, "every file is present and unchanged".into());
    }
    for (id, p) in &bad {
        let path = folder.get(id).map_or(id.as_str(), |a| a.path.as_str());
        say(
            false,
            match p {
                AssetProblem::Missing => format!("missing: {path}"),
                AssetProblem::Changed => format!("changed since it was imported: {path}"),
            },
        );
    }
    let orphans = played.iter().filter(|id| folder.get(id).is_none()).count();
    if orphans > 0 {
        say(
            false,
            format!("{orphans} clips point at files the project doesn't list"),
        );
    }

    let cache = bundle.cache_dir();
    let cache_bytes: u64 = std::fs::read_dir(&cache)
        .map(|d| {
            d.filter_map(|e| e.ok()?.metadata().ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0);
    if clear_cache {
        match bundle.clear_cache() {
            Ok(()) => say(
                true,
                format!("cleared {} of converted copies", mb(cache_bytes)),
            ),
            Err(e) => say(false, format!("couldn't clear the cache: {e}")),
        }
    } else {
        say(true, format!("converted copies: {}", mb(cache_bytes)));
    }

    // Change nothing: keep a crash marker for the app if there was one.
    if report.previous_session_unclean {
        bundle.abandon();
    } else {
        bundle.release();
    }
    let _ = writeln!(
        out,
        "{}",
        if problems == 0 {
            "healthy".to_string()
        } else {
            format!("{problems} things to fix")
        }
    );
    if problems == 0 {
        crate::OK
    } else {
        crate::FAILED
    }
}

/// The file each of its sound clips plays, one entry a clip.
fn sounds(p: &bl_model::Project) -> Vec<String> {
    let song = p.snapshot();
    let all = song.walk();
    let clips = all.iter().flat_map(|(_, n)| n.every_clip());
    let sound = clips.filter(|c| !c.is_midi());
    sound.map(|c| c.asset.clone()).collect()
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}
