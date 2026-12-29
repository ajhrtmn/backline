//! `backline doctor`: check a project folder without changing the song, and
//! mend it if that's asked for.
//!
//! What's wrong, and the line that mends each thing, come from the same rules
//! as the app's window (`bl_commands::mend`). Beside them: whether the last
//! session crashed, leaving newer work in an autosave, and what the song and
//! each of its Alternates hold. `--clear-cache` also deletes converted copies
//! (they're rebuilt when needed).

use bl_assets::PROJECT_DIR;
use bl_commands::mend::{self, Row};
use bl_project::{ProjectBundle, ProjectError};
use std::io::Write;
use std::path::Path;

/// `--fix`: everything that keeps the song from opening, and every sound that
/// can be found. What's a choice stays one.
pub(crate) fn fix(root: &Path, now_ms: i64, out: &mut dyn Write) -> Result<(), String> {
    let mut done = mend::mend_to_open(root, now_ms)?;
    for line in ["mend.find", "mend.sounds"] {
        let sheet = mend::sheet_at(root, true, now_ms, &|| true)?;
        let rows = sheet.map(|s| s.rows).unwrap_or_default();
        let fixes = rows.iter().filter_map(|r| r.fixes.first());
        if { fixes }.any(|f| f.line == line) {
            // Nowhere to be found: the check says so.
            done.extend(mend::mend_closed(root, line, now_ms).ok());
        }
    }
    for d in &done {
        let _ = writeln!(out, "done {d}");
    }
    if done.is_empty() {
        let _ = writeln!(out, "there was nothing to do without asking");
    }
    Ok(())
}

pub(crate) fn check(root: &Path, clear_cache: bool, now_ms: i64, out: &mut dyn Write) -> i32 {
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
    // Before it's opened, which it may not be.
    let rows = match mend::sheet_at(root, true, now_ms, &|| true) {
        Ok(s) => s.map(|s| s.rows).unwrap_or_default(),
        Err(e) => {
            say(false, format!("it can't be read: {e}"));
            return crate::FAILED;
        }
    };
    let told = |r: &Row| {
        let fixes = r
            .fixes
            .iter()
            .map(|f| format!("\n       {}: {}", f.label, f.line));
        format!("{}{}", r.says, fixes.collect::<String>())
    };
    for r in &rows {
        say(false, told(r));
    }
    if rows.is_empty() {
        say(true, "every file is present and unchanged".into());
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
            say(false, format!("the song won't open until it's mended: {e}"));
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

    if let Some(trouble) = &report.trouble {
        say(false, trouble.clone());
    }
    let open = bundle.open_alternate().id.clone();
    let others: Vec<_> = bundle.alternates().to_vec();
    for a in others.iter().filter(|a| a.id != open) {
        let what = if a.sketch { "sketch" } else { "Alternate" };
        match bundle.in_alternate(&a.id, |b| Ok(sounds(b.project()))) {
            Ok(n) => say(true, format!("{what} \"{}\": {n} sound clips", a.name)),
            Err(e) => say(false, format!("{what} \"{}\" won't open: {e}", a.name)),
        }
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

fn sounds(p: &bl_model::Project) -> usize {
    let song = p.snapshot();
    let all = song.walk();
    let clips = all.iter().flat_map(|(_, n)| n.every_clip());
    clips.filter(|c| !c.is_midi()).count()
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}
