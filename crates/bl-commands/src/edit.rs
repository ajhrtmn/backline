//! Editing clips (M2): list, move, trim, split, delete, fades and clip gain.
//!
//! A clip is named by its id (`clip.list` shows them) or as `<track>#<n>`,
//! the nth clip on a track counted from the left, e.g. `"Lead Vox"#2`.
//! Positions and lengths take 2.5s, 1:02.5 or a sample count.

use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::time::{format_position, parse_position};
use crate::{Args, CommandError, Outcome, Result};
use bl_model::{Clip, ClipId, Edge, FadeShape, GainPoint, NodeId, ProjectSnapshot};

/// Find a clip by id or `<track>#<n>`.
pub(crate) fn clip(snap: &ProjectSnapshot, what: &str) -> Result<(NodeId, Clip)> {
    let what = what.trim();
    if let Some((track, n)) = what.rsplit_once('#') {
        if let Ok(n) = n.trim().parse::<usize>() {
            let t = node(snap, track)?;
            let mut clips = t.clips.clone();
            clips.sort_by_key(|c| (c.start, c.id.clone()));
            return match n.checked_sub(1).and_then(|i| clips.get(i)) {
                Some(c) => Ok((t.id, c.clone())),
                None => Err(CommandError::Failed(format!(
                    "\"{}\" has {} clip{}; there's no #{n}",
                    path_of(snap, t.id),
                    clips.len(),
                    if clips.len() == 1 { "" } else { "s" }
                ))),
            };
        }
    }
    for (_, n) in snap.walk() {
        if let Some(c) = n.clips.iter().find(|c| c.id.0 == what) {
            return Ok((n.id, c.clone()));
        }
    }
    Err(CommandError::Failed(format!(
        "there's no clip \"{what}\" (name one by its id from clip.list, or as <track>#<n>)"
    )))
}

fn position(a: &Args, i: usize, rate: u32, what: &str) -> Result<i64> {
    parse_position(a.at(i), rate).ok_or_else(|| {
        a.wrong(format!(
            "{what} should look like 2.5s, 1:02.5 or a sample count, not \"{}\"",
            a.at(i)
        ))
    })
}

fn edge(a: &Args, i: usize, start: &[&str], end: &[&str]) -> Result<Edge> {
    let w = a.at(i).to_ascii_lowercase();
    if start.contains(&w.as_str()) {
        Ok(Edge::Start)
    } else if end.contains(&w.as_str()) {
        Ok(Edge::End)
    } else {
        Err(a.wrong(format!(
            "say {} or {}, not \"{}\"",
            start[0],
            end[0],
            a.at(i)
        )))
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "clip.add",
        aliases: &["place"],
        usage: "clip.add <track> <file id> <position> <length> [--offset <position>]",
        summary: "Place audio that's already in the project (by its file id) on a track again.",
        positional: (4, 4),
        flags: &[("offset", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let t = node(&s, a.at(0))?.id;
            let asset = a.at(1).trim().to_string();
            if asset.is_empty() || asset.len() > 128 {
                return Err(a.wrong("name a file by its id (assets.check lists them)"));
            }
            // In a project folder the file must be there.
            if let Some(b) = ws.bundle() {
                if b.folder().get(&asset).is_none() {
                    return Err(CommandError::Failed(format!("the project has no file \"{asset}\"")));
                }
            }
            let start = position(a, 2, s.sample_rate, "the position")?;
            let length = position(a, 3, s.sample_rate, "the length")?;
            let offset = match a.flag("offset") {
                None => 0,
                Some(v) => parse_position(v, s.sample_rate)
                    .ok_or_else(|| a.wrong(format!("--offset should look like 2.5s or a sample count, not \"{v}\"")))?,
            };
            let id = ws.project_mut().add_clip(t, &Clip { asset, start, length, offset, ..Default::default() })?;
            Ok(Outcome::changed(format!("placed {id} on \"{}\" at {}", path_of(&s, t), format_position(start, s.sample_rate))))
        },
    },
    CommandSpec {
        name: "clip.list",
        aliases: &["clips"],
        usage: "clip.list [track]",
        summary: "List clips (all, or one track's) with their ids, places, fades and gain.",
        positional: (0, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let rate = s.sample_rate;
            let only = a.get(0).map(|t| node(&s, t).map(|n| n.id)).transpose()?;
            let mut lines = Vec::new();
            for (_, n) in s.walk() {
                if only.is_some_and(|o| o != n.id) || n.clips.is_empty() {
                    continue;
                }
                let mut clips = n.clips.clone();
                clips.sort_by_key(|c| (c.start, c.id.clone()));
                for (i, c) in clips.iter().enumerate() {
                    let mut extra = String::new();
                    if c.gain_db != 0.0 {
                        extra += &format!(", gain {:+.1} dB", c.gain_db);
                    }
                    if c.fade_in.length > 0 {
                        extra += &format!(", fade in {} {}", format_position(c.fade_in.length, rate), c.fade_in.shape.as_str());
                    }
                    if c.fade_out.length > 0 {
                        extra += &format!(", fade out {} {}", format_position(c.fade_out.length, rate), c.fade_out.shape.as_str());
                    }
                    if !c.gain_points.is_empty() {
                        extra += &format!(", {} gain points", c.gain_points.len());
                    }
                    lines.push(format!(
                        "\"{}\"#{}  {}  {} → {}{}",
                        path_of(&s, n.id),
                        i + 1,
                        c.id,
                        format_position(c.start, rate),
                        format_position(c.end(), rate),
                        extra
                    ));
                }
            }
            Ok(Outcome::said(if lines.is_empty() { "no clips".to_string() } else { lines.join("\n") }))
        },
    },
    CommandSpec {
        name: "clip.move",
        aliases: &["clipmove"],
        usage: "clip.move <clip> <position> [--to <track>]",
        summary: "Move a clip to a new start, and onto another track with --to.",
        positional: (2, 2),
        flags: &[("to", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (from, c) = clip(&s, a.at(0))?;
            let start = position(a, 1, s.sample_rate, "the position")?;
            let to = a.flag("to").map(|t| node(&s, t).map(|n| n.id)).transpose()?;
            ws.project_mut().move_clip(&c.id, start, to)?;
            let track = to.unwrap_or(from);
            Ok(Outcome::changed(format!(
                "moved {} to {} on \"{}\"",
                c.id,
                format_position(start, s.sample_rate),
                path_of(&s, track)
            )))
        },
    },
    CommandSpec {
        name: "clip.trim",
        aliases: &["trim"],
        usage: "clip.trim <clip> <start|end> <position>",
        summary: "Move a clip's start or end edge to a song position; the audio stays where it is in time.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let e = edge(a, 1, &["start", "left", "in"], &["end", "right", "out"])?;
            let at = position(a, 2, s.sample_rate, "the position")?;
            ws.project_mut().trim_clip(&c.id, e, at)?;
            Ok(Outcome::changed(format!(
                "trimmed the {} of {} to {}",
                if e == Edge::Start { "start" } else { "end" },
                c.id,
                format_position(at, s.sample_rate)
            )))
        },
    },
    CommandSpec {
        name: "clip.split",
        aliases: &["split"],
        usage: "clip.split <clip> <position>",
        summary: "Cut a clip in two at a song position.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let at = position(a, 1, s.sample_rate, "the position")?;
            let right = ws.project_mut().split_clip(&c.id, at)?;
            Ok(Outcome::changed(format!(
                "split {} at {}; the right part is {right}",
                c.id,
                format_position(at, s.sample_rate)
            )))
        },
    },
    CommandSpec {
        name: "clip.delete",
        aliases: &["clip.remove"],
        usage: "clip.delete <clip>",
        summary: "Remove a clip from the song (its audio file stays in the project).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (track, c) = clip(&s, a.at(0))?;
            ws.project_mut().delete_clip(&c.id)?;
            Ok(Outcome::changed(format!("removed {} from \"{}\"", c.id, path_of(&s, track))))
        },
    },
    CommandSpec {
        name: "clip.fade",
        aliases: &["fade"],
        usage: "clip.fade <clip> <in|out> <length> [--shape linear|convex|concave|s-curve]",
        summary: "Set a fade at the start (in) or end (out) of a clip; 0 removes it.",
        positional: (3, 3),
        flags: &[("shape", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let e = edge(a, 1, &["in", "start"], &["out", "end"])?;
            let len = position(a, 2, s.sample_rate, "the length")?;
            let current = if e == Edge::Start { c.fade_in.shape } else { c.fade_out.shape };
            let shape = match a.flag("shape") {
                None => current,
                Some(v) => FadeShape::parse(v)
                    .ok_or_else(|| a.wrong(format!("shapes are linear, convex, concave and s-curve, not \"{v}\"")))?,
            };
            ws.project_mut().set_fade(&c.id, e, len, shape)?;
            let which = if e == Edge::Start { "in" } else { "out" };
            Ok(Outcome::changed(if len == 0 {
                format!("no fade {which} on {}", c.id)
            } else {
                format!("fade {which} on {}: {} {}", c.id, format_position(len.min(c.length), s.sample_rate), shape.as_str())
            }))
        },
    },
    CommandSpec {
        name: "clip.gain",
        aliases: &["clipgain"],
        usage: "clip.gain <clip> <dB>",
        summary: "Set a clip's gain (before the fader), from -48 to +48 dB.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let db = a.number(1, "the gain")?;
            ws.project_mut().set_clip_gain(&c.id, db)?;
            let (_, now) = clip(&ws.project().snapshot(), &c.id.0)?;
            Ok(Outcome::changed(format!("{} gain {:+.1} dB", c.id, now.gain_db)))
        },
    },
    CommandSpec {
        name: "clip.line",
        aliases: &["gainline"],
        usage: "clip.line <clip> [<position in clip>=<dB> ...]",
        summary: "Set a clip's gain line, e.g. 0=0 1.5s=-6 3s=0; with no points, flatten it.",
        positional: (1, 64),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let mut points = Vec::new();
            for i in 1..a.count() {
                let w = a.at(i);
                let (at, db) = w
                    .split_once('=')
                    .ok_or_else(|| a.wrong(format!("points look like 1.5s=-6, not \"{w}\"")))?;
                let at = parse_position(at, s.sample_rate)
                    .ok_or_else(|| a.wrong(format!("\"{at}\" isn't a position in the clip")))?;
                let db = crate::args::parse_number(db).ok_or_else(|| a.wrong(format!("\"{db}\" isn't a level in dB")))?;
                points.push(GainPoint { at, db });
            }
            ws.project_mut().set_gain_points(&c.id, &points)?;
            let (_, now) = clip(&ws.project().snapshot(), &c.id.0)?;
            Ok(Outcome::changed(if now.gain_points.is_empty() {
                format!("{} gain line is flat", c.id)
            } else {
                format!("{} gain line has {} points", c.id, now.gain_points.len())
            }))
        },
    },
];

/// For tests and the fuzzer: every clip id in the song.
pub fn clip_ids(snap: &ProjectSnapshot) -> Vec<ClipId> {
    snap.walk()
        .into_iter()
        .flat_map(|(_, n)| n.clips.iter().map(|c| c.id.clone()).collect::<Vec<_>>())
        .collect()
}
