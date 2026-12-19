//! Audio files: importing them, and checking the project's files.

use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::time::{format_position, parse_position};
use crate::{CommandError, Outcome};
use bl_assets::AssetProblem;

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "audio.import",
        aliases: &["import"],
        usage: "audio.import <track> <file> [--at <2.5s | 1:02.5 | samples>]",
        summary: "Copy an audio file into the project and place it on a track (at the start unless --at).",
        positional: (2, 2),
        flags: &[("at", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let id = n.id;
            let start = match a.flag("at") {
                None => 0,
                Some(v) => parse_position(v, s.sample_rate).ok_or_else(|| {
                    a.wrong(format!("--at should look like 2.5s, 1:02.5 or a sample count, not \"{v}\""))
                })?,
            };
            let b = ws.bundle_mut().ok_or_else(|| {
                CommandError::Failed("save the song to a project folder before importing audio".into())
            })?;
            let imported = b.import_audio(a.at(1), id, start)?;
            let c = imported.clip;
            Ok(Outcome::changed(format!(
                "placed {} of audio on \"{}\" at {}",
                format_position(c.length, s.sample_rate),
                path_of(&s, id),
                format_position(c.start, s.sample_rate)
            )))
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
