//! Audio files: importing them, and checking the project's files.

use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::time::{format_position, parse_position};
use crate::{args::parse_number, Args, CommandError, Outcome, Result};
use bl_assets::AssetProblem;
use bl_model::Stretch;
use std::path::Path;

/// What the song asks of a loop put at song sample `at`.
pub(crate) fn song_for_loops(s: &bl_model::ProjectSnapshot, at: i64) -> bl_loops::Song {
    bl_loops::Song {
        tempo: s.tempo.bpm_at(s.tempo.quarter(at as f64)),
        key: s.settings.key,
    }
}

fn start_asked(a: &Args, rate: u32) -> Result<i64> {
    match a.flag("at") {
        None => Ok(0),
        Some(v) => parse_position(v, rate).ok_or_else(|| {
            a.wrong(format!(
                "--at should look like 2.5s, 1:02.5 or a sample count, not \"{v}\""
            ))
        }),
    }
}

fn saved(ws: &mut dyn crate::Workspace) -> Result<&mut bl_project::ProjectBundle> {
    ws.bundle_mut().ok_or_else(|| {
        CommandError::Failed("save the song to a project folder before importing audio".into())
    })
}

fn placed(
    s: &bl_model::ProjectSnapshot,
    track: bl_model::NodeId,
    c: &bl_model::Clip,
    how: Stretch,
) -> String {
    let played = if how.is_none() {
        String::new()
    } else {
        format!(" ({how})")
    };
    format!(
        "placed {} of audio on \"{}\" at {}{played}",
        format_position(c.length, s.sample_rate),
        path_of(s, track),
        format_position(c.start, s.sample_rate)
    )
}

/// How `--fit`, `--speed` and `--transpose` say an import plays.
fn stretch_asked(
    a: &Args,
    path: &Path,
    s: &bl_model::ProjectSnapshot,
    start: i64,
) -> Result<Stretch> {
    use bl_model::limits::{CLIP_SPEED_MAX, CLIP_SPEED_MIN, CLIP_TRANSPOSE_MAX};
    let mut how = Stretch::NONE;
    if a.has("fit") {
        if a.has("speed") || a.has("transpose") {
            return Err(a.wrong(
                "--fit works out the speed and pitch itself: leave out --speed and --transpose",
            ));
        }
        let look = bl_assets::loops::listen(path)
            .map_err(|e| CommandError::Failed(format!("{}: {e}", path.display())))?;
        return Ok(bl_loops::fit(
            &look.facts,
            &song_for_loops(s, start),
            bl_loops::Follow::default(),
        ));
    }
    if let Some(v) = a.flag("speed") {
        let (lo, hi) = (CLIP_SPEED_MIN * 100.0, CLIP_SPEED_MAX * 100.0);
        how.speed = parse_number(v.trim_end_matches('%'))
            .filter(|p| (lo..=hi).contains(p))
            .ok_or_else(|| {
                a.wrong(format!(
                    "--speed is a percentage from {lo} to {hi}, not \"{v}\""
                ))
            })?
            / 100.0;
    }
    if let Some(v) = a.flag("transpose") {
        let most = i32::from(CLIP_TRANSPOSE_MAX);
        how.transpose = v
            .parse::<i32>()
            .ok()
            .filter(|t| (-most..=most).contains(t))
            .ok_or_else(|| {
                a.wrong(format!(
                    "--transpose is whole semitones from -{most} to {most}, not \"{v}\""
                ))
            })? as i8;
    }
    Ok(how)
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "audio.import",
        aliases: &["import"],
        usage: "audio.import <track> <file> [--at <2.5s | 1:02.5 | samples>] [--fit] [--speed <percent>] [--transpose <semitones>]",
        summary: "Copy an audio file into the project and place it on a track (at the start unless --at). --fit plays a loop in the song's tempo and key; --speed and --transpose say how yourself.",
        positional: (2, 2),
        flags: &[("at", true), ("fit", false), ("speed", true), ("transpose", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let id = n.id;
            let start = start_asked(a, s.sample_rate)?;
            let how = stretch_asked(a, Path::new(a.at(1)), &s, start)?;
            let imported = saved(ws)?.import_stretched(a.at(1), id, start, how)?;
            Ok(Outcome::changed(placed(&s, id, &imported.clip, how)))
        },
    },
    CommandSpec {
        name: "track.import",
        aliases: &[],
        usage: "track.import <file> [--at <2.5s | 1:02.5 | samples>] [--fit] [--speed <percent>] [--transpose <semitones>]",
        summary: "Make a new audio track named after an audio file and place the file on it.",
        positional: (1, 1),
        flags: &[("at", true), ("fit", false), ("speed", true), ("transpose", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let start = start_asked(a, s.sample_rate)?;
            let file = Path::new(a.at(0));
            let how = stretch_asked(a, file, &s, start)?;
            let strip = crate::strips::default_for(ws, bl_model::NodeKind::AudioTrack);
            let b = saved(ws)?;
            let name = file
                .file_stem()
                .map_or("Audio".into(), |n| n.to_string_lossy().into_owned());
            // The file first: if it can't be read, no track is made.
            let (id, c) = b.import_on_new_track(file, &name, start, how, |p, id| {
                match &strip {
                    Some(Ok((_, list))) => p.set_inserts(id, list),
                    _ => Ok(()),
                }
            })?;
            let s = ws.project().snapshot();
            Ok(Outcome::changed(placed(&s, id, &c, how)))
        },
    },
    CommandSpec {
        name: "assets.check",
        aliases: &["check"],
        usage: "assets.check",
        summary: "Check every file the song uses is there and unchanged.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let b = ws.bundle().ok_or_else(|| {
                CommandError::Failed("this song isn't in a project folder yet".into())
            })?;
            let problems = b.folder().verify();
            let total = b.folder().manifest().assets.len();
            if problems.is_empty() {
                return Ok(Outcome::said(format!("all {total} files are present and unchanged")));
            }
            let lines: Vec<String> = problems
                .iter()
                .map(|(id, p)| {
                    let path = b.folder().get(id).map_or(id.as_str(), |a| a.path.as_str());
                    match p {
                        AssetProblem::Missing => format!("missing: {path}"),
                        AssetProblem::Changed => format!("changed since import: {path}"),
                    }
                })
                .collect();
            Err(CommandError::Failed(format!(
                "{} of {total} files have problems:\n{}",
                problems.len(),
                lines.join("\n")
            )))
        },
    },
];
