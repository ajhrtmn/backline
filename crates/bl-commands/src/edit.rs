//! Editing clips (M2): list, move, trim, split, delete, nudge, duplicate,
//! fades and clip gain. Moves, trims, deletes and nudges follow an edit mode
//! (`--mode slip|grid|shuffle|spot`, `--grid 1/4`) through `bl-edit`'s plans.
//!
//! A clip is named by its id (`clip.list` shows them) or as `<track>#<n>`,
//! the nth clip on a track counted from the left, e.g. `"Lead Vox"#2`.
//! Positions and lengths take 2.5s, 1:02.5 or a sample count.

use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::time::{format_position, parse_position};
use crate::{Args, CommandError, Outcome, Result};
use bl_edit::following::{self, Carried};
use bl_edit::modes::{self, EditMode, Plan};
use bl_edit::{Division, Grid};
use bl_model::{
    Clip, ClipId, Edge, FadeShape, GainPoint, ModelError, NodeId, Project, ProjectSnapshot,
};

/// The edit mode and grid from `--mode` and `--grid` (slip and 1/4 when absent).
pub(crate) fn mode_and_grid(a: &Args, s: &ProjectSnapshot) -> Result<(EditMode, Grid)> {
    let mode = match a.flag("mode") {
        None => EditMode::Slip,
        Some(v) => EditMode::parse(v).ok_or_else(|| {
            a.wrong(format!(
                "modes are slip, grid, shuffle and spot, not \"{v}\""
            ))
        })?,
    };
    let division = match a.flag("grid") {
        None => Division::Quarter,
        Some(v) => Division::parse(v).ok_or_else(|| {
            a.wrong(format!(
                "grid is bar, 1/2, 1/4, 1/8, 1/16, 1/32, 1/8t or 1/16t, not \"{v}\""
            ))
        })?,
    };
    Ok((mode, Grid::new(division, s.tempo.clone())))
}

fn failed(e: modes::PlanError) -> CommandError {
    CommandError::Failed(e.to_string())
}

/// What `--lanes` means, for a command's summary.
pub(crate) const LANES: (&str, bool) = ("lanes", false);

/// Do something to clips and, with `--lanes`, to the automation under them,
/// as one undo step (plan §2v). `went` says what became of which stretches,
/// from the song before and after. Gives what to say of it.
pub(crate) fn with_lanes<T>(
    p: &mut Project,
    lanes: bool,
    edit: impl FnOnce(&mut Project) -> Result<T>,
    went: impl FnOnce(&ProjectSnapshot, &ProjectSnapshot) -> Vec<Carried>,
) -> Result<(T, String)> {
    if !lanes {
        return edit(p).map(|t| (t, String::new()));
    }
    let before = p.snapshot();
    let mut failed = None;
    let done = p.together(|p| {
        let out = match edit(p) {
            Ok(out) => out,
            Err(e) => {
                failed = Some(e);
                return Err(ModelError::Invalid("no".into()));
            }
        };
        let went = went(&before, &p.snapshot());
        let f = following::follow(p, &before, &went);
        p.write_lanes(&f.writes)?;
        Ok((out, f))
    });
    let (out, f) = done.map_err(|e| failed.unwrap_or_else(|| e.into()))?;
    let mut said = String::new();
    if !f.writes.is_empty() {
        said += ", its automation too";
    }
    for (track, target) in f.stayed.iter().take(3) {
        let n = before.find(*track);
        let plugins = n.into_iter().flat_map(bl_edit::lanes::plugins);
        let plugins = plugins.map(|i| (i.uid.as_str(), i.kind.as_str()));
        let name =
            crate::automation::lane_name(target, plugins, |to| Some(before.find(to)?.name.clone()));
        said += &format!("; the lane for {name} stayed: there's none there");
    }
    Ok((out, said))
}

/// How many times a looped clip plays: "4", or "2.5".
fn times(c: &Clip) -> String {
    let n = (c.times() * 100.0).round() / 100.0;
    format!("{n}")
}

/// ", and 3 later clips moved" when an edit rippled.
fn rippled(plan: &Plan) -> String {
    let n = plan
        .steps
        .iter()
        .skip(1)
        .filter(|s| matches!(s, modes::Step::Move { .. }))
        .count();
    match n {
        0 => String::new(),
        1 => ", and 1 other clip moved".into(),
        n => format!(", and {n} other clips moved"),
    }
}

/// Find a clip by id or `<track>#<n>`.
pub(crate) fn clip(snap: &ProjectSnapshot, what: &str) -> Result<(NodeId, Clip)> {
    let what = what.trim();
    if let Some((track, n)) = what.rsplit_once('#') {
        if let Ok(n) = n.trim().parse::<usize>() {
            let t = node(snap, track)?;
            let mut clips = t.clips.to_vec();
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

/// A clip's or a take's colour as typed: 0 follows the track.
pub(crate) fn clip_colour(a: &Args, i: usize) -> Result<u8> {
    use bl_model::CLIP_COLOURS;
    let w = a.at(i).trim().to_ascii_lowercase();
    if matches!(w.as_str(), "auto" | "track" | "0") {
        return Ok(0);
    }
    let number = w.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    CLIP_COLOURS
        .iter()
        .position(|c| *c == w)
        .or(number.filter(|n| *n < CLIP_COLOURS.len()))
        .map(|k| k as u8 + 1)
        .ok_or_else(|| {
            a.wrong(format!(
                "say auto, a colour ({}) or 1-6, not \"{w}\"",
                CLIP_COLOURS.join(", ")
            ))
        })
}

pub(crate) fn colour_name(colour: u8) -> &'static str {
    let k = usize::from(colour).checked_sub(1);
    k.and_then(|k| bl_model::CLIP_COLOURS.get(k))
        .copied()
        .unwrap_or("the track's colour")
}

fn fade_shape(a: &Args, v: &str) -> Result<FadeShape> {
    FadeShape::parse(v).ok_or_else(|| {
        a.wrong(format!(
            "shapes are linear, convex, concave and s-curve, not \"{v}\""
        ))
    })
}

pub(crate) fn position(a: &Args, i: usize, rate: u32, what: &str) -> Result<i64> {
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
                let mut clips = n.clips.to_vec();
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
                    if c.is_looped() {
                        extra += &format!(", plays {} times", times(c));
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
        usage: "clip.move <clip>[,<clip>...] <position> [--to <track>] [--mode slip|grid|shuffle|spot] [--grid 1/4] [--lanes]",
        summary: "Move a clip to a new start (and onto another track with --to); grid mode snaps, shuffle mode ripples. With several clips, the first lands at the position and the rest move with it, as one step. With --lanes the track's automation under them goes along.",
        positional: (2, 2),
        flags: &[("to", true), ("mode", true), ("grid", true), LANES],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let parts: Vec<&str> = a.at(0).split(',').filter(|p| !p.trim().is_empty()).collect();
            if parts.len() > 1 {
                return move_together(ws, a, &s, &parts);
            }
            let (_, c) = clip(&s, a.at(0))?;
            let start = position(a, 1, s.sample_rate, "the position")?;
            let to = a.flag("to").map(|t| node(&s, t).map(|n| n.id)).transpose()?;
            let (mode, grid) = mode_and_grid(a, &s)?;
            let plan = modes::plan_move(&s, &c.id, start, to, mode, &grid).map_err(failed)?;
            let go = |p: &mut Project| plan.apply(p).map_err(failed);
            let ((), lanes) = with_lanes(ws.project_mut(), a.has("lanes"), go, following::moved)?;
            let (track, now) = clip(&ws.project().snapshot(), &c.id.0)?;
            Ok(Outcome::changed(format!(
                "moved {} to {} on \"{}\"{}{lanes}",
                c.id,
                format_position(now.start, s.sample_rate),
                path_of(&s, track),
                rippled(&plan)
            )))
        },
    },
    CommandSpec {
        name: "clip.trim",
        aliases: &["trim"],
        usage: "clip.trim <clip> <start|end> <position> [--mode slip|grid|shuffle|spot] [--grid 1/4]",
        summary: "Move a clip's start or end edge to a song position; the audio stays where it is in time.",
        positional: (3, 3),
        flags: &[("mode", true), ("grid", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let e = edge(a, 1, &["start", "left", "in"], &["end", "right", "out"])?;
            let at = position(a, 2, s.sample_rate, "the position")?;
            let (mode, grid) = mode_and_grid(a, &s)?;
            let plan = modes::plan_trim(&s, &c.id, e, at, mode, &grid).map_err(failed)?;
            plan.apply(ws.project_mut()).map_err(failed)?;
            let (_, now) = clip(&ws.project().snapshot(), &c.id.0)?;
            Ok(Outcome::changed(format!(
                "trimmed {}: now {} → {}{}",
                c.id,
                format_position(now.start, s.sample_rate),
                format_position(now.end(), s.sample_rate),
                rippled(&plan)
            )))
        },
    },
    CommandSpec {
        name: "clip.stretch",
        aliases: &["stretch"],
        usage: "clip.stretch <clip> <start|end> <position> [--mode slip|grid|shuffle|spot] [--grid 1/4] | clip.stretch <clip> <times>x | clip.stretch <clip> off",
        summary: "Make an audio clip longer or shorter without cutting it: all of it plays, slower or faster, at the same pitch. 1.5x makes it half as long again; off plays it at the speed it was recorded.",
        positional: (2, 3),
        flags: &[("mode", true), ("grid", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let (mut mode, grid) = mode_and_grid(a, &s)?;
            let (e, at) = if a.get(2).is_some() {
                let e = edge(a, 1, &["start", "left", "in"], &["end", "right", "out"])?;
                (e, position(a, 2, s.sample_rate, "the position")?)
            } else {
                let word = a.at(1);
                let k = if word.eq_ignore_ascii_case("off") {
                    c.stretch.speed
                } else {
                    word.strip_suffix(['x', 'X', '×'])
                        .and_then(|n| n.parse::<f64>().ok())
                        .filter(|k| (0.01..=100.0).contains(k))
                        .ok_or_else(|| a.wrong(format!("say how many times as long, like 1.5x, or off, or an edge and a position, not \"{word}\"")))?
                };
                // That many times as long is that long, on the grid or not.
                if mode == EditMode::Grid {
                    mode = EditMode::Slip;
                }
                (Edge::End, c.end_stretched(k, &s.tempo))
            };
            let plan = modes::plan_stretch(&s, &c.id, e, at, mode, &grid).map_err(failed)?;
            plan.apply(ws.project_mut()).map_err(failed)?;
            let (_, now) = clip(&ws.project().snapshot(), &c.id.0)?;
            if now.stretch.speed == c.stretch.speed {
                return Ok(Outcome::said(format!("{} is that long already", c.id)));
            }
            Ok(Outcome::changed(format!(
                "stretched {} to {:.2}× as long: now {} → {}{}",
                c.id,
                c.stretch.speed / now.stretch.speed,
                format_position(now.start, s.sample_rate),
                format_position(now.end(), s.sample_rate),
                rippled(&plan)
            )))
        },
    },
    CommandSpec {
        name: "clip.loop",
        aliases: &["loop.clip"],
        usage: "clip.loop <clip> <times|off> | clip.loop <clip> --to <position> [--mode grid|shuffle] [--grid 1/4]",
        summary: "Repeat a clip a number of times, or up to a song position; off plays it once again.",
        positional: (1, 2),
        flags: &[("to", true), ("mode", true), ("grid", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let (mut mode, grid) = mode_and_grid(a, &s)?;
            let end = match (a.get(1), a.flag("to")) {
                (None, Some(v)) => parse_position(v, s.sample_rate)
                    .ok_or_else(|| a.wrong(format!("the position looks like 2.5s, 1:02.5 or a sample count, not \"{v}\"")))?,
                (Some(v), None) => {
                    let n = if v.eq_ignore_ascii_case("off") {
                        1
                    } else {
                        v.parse::<i64>().ok().filter(|n| (1..=bl_model::MAX_PASSES).contains(n)).ok_or_else(|| {
                            a.wrong(format!("times is a whole number from 1 to {}, or off, not \"{v}\"", bl_model::MAX_PASSES))
                        })?
                    };
                    // Whole passes land where they land, on the grid or not.
                    if mode == EditMode::Grid {
                        mode = EditMode::Slip;
                    }
                    c.end_after(n, &s.tempo)
                        .ok_or_else(|| a.wrong("that's too long"))?
                }
                _ => return Err(a.wrong("say how many times it plays, off, or --to a position")),
            };
            let plan = modes::plan_loop(&s, &c.id, end, mode, &grid).map_err(failed)?;
            if plan.steps.is_empty() {
                return Ok(Outcome::said(format!("{} already ends there", c.id)));
            }
            plan.apply(ws.project_mut()).map_err(failed)?;
            let (_, now) = clip(&ws.project().snapshot(), &c.id.0)?;
            Ok(Outcome::changed(if now.is_looped() {
                format!(
                    "{} plays {} times, to {}{}",
                    c.id,
                    times(&now),
                    format_position(now.end(), s.sample_rate),
                    rippled(&plan)
                )
            } else {
                format!("{} plays once{}", c.id, rippled(&plan))
            }))
        },
    },
    CommandSpec {
        name: "clip.split",
        aliases: &["split"],
        usage: "clip.split <clip> <position> [--mode grid] [--grid 1/4]",
        summary: "Cut a clip in two at a song position (on the nearest grid line in grid mode).",
        positional: (2, 2),
        flags: &[("mode", true), ("grid", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, c) = clip(&s, a.at(0))?;
            let at = position(a, 1, s.sample_rate, "the position")?;
            let (mode, grid) = mode_and_grid(a, &s)?;
            let at = if mode == EditMode::Grid { grid.snap(at) } else { at };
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
        usage: "clip.delete <clip> [--mode shuffle] [--lanes]",
        summary: "Remove a clip (its audio file stays in the project); in shuffle mode later clips close the gap. With --lanes the track's automation under it goes too.",
        positional: (1, 1),
        flags: &[("mode", true), ("grid", true), LANES],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (track, c) = clip(&s, a.at(0))?;
            let (mode, _) = mode_and_grid(a, &s)?;
            let plan = modes::plan_delete(&s, &c.id, mode).map_err(failed)?;
            let go = |p: &mut Project| plan.apply(p).map_err(failed);
            let ((), lanes) = with_lanes(ws.project_mut(), a.has("lanes"), go, following::moved)?;
            Ok(Outcome::changed(format!("removed {} from \"{}\"{}{lanes}", c.id, path_of(&s, track), rippled(&plan))))
        },
    },
    CommandSpec {
        name: "clip.join",
        aliases: &["join"],
        usage: "clip.join <clip>[,<clip>...]",
        summary: "Join clips of one track into one, or a single clip with the next. Audio becomes a new file of what you hear of the clips, before the track's plugins; the old files are kept.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let mut ids = Vec::new();
            for part in a.at(0).split(',').filter(|p| !p.trim().is_empty()) {
                ids.push(clip(&s, part)?.1.id.clone());
            }
            if let [only] = &ids[..] {
                ids.push(ws.project().next_clip(only)?);
            }
            let plan = ws.project().plan_join(&ids)?;
            let id = if plan.is_midi() {
                ws.project_mut().join(&plan, None)?
            } else {
                let b = ws.bundle_mut().ok_or_else(|| {
                    CommandError::Failed("save the song to a project folder before joining audio".into())
                })?;
                b.join_clips(&ids)?
            };
            Ok(Outcome::changed(format!(
                "joined {} clips on \"{}\" into {id}",
                plan.count(),
                path_of(&s, plan.track)
            )))
        },
    },
    CommandSpec {
        name: "clip.mute",
        aliases: &["clipmute"],
        usage: "clip.mute <clip>[,<clip>...] [on|off]",
        summary: "Mute clips (kept and editable, drawn hollow, not played) or bring them back; with no on/off, mutes unless all are muted.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let mut ids = Vec::new();
            let mut all_muted = true;
            for part in a.at(0).split(',').filter(|p| !p.trim().is_empty()) {
                let c = clip(&s, part)?.1;
                all_muted &= c.muted;
                ids.push(c.id);
            }
            if ids.is_empty() {
                return Err(a.wrong("name at least one clip"));
            }
            let on = crate::mixer::switch(a, 1, all_muted)?;
            ws.project_mut().set_clips_muted(&ids, on)?;
            let what = if ids.len() == 1 { ids[0].to_string() } else { format!("{} clips", ids.len()) };
            Ok(Outcome::changed(format!("{what} {}", if on { "muted" } else { "playing" })))
        },
    },
    CommandSpec {
        name: "clip.colour",
        aliases: &["clip.color", "clipcolour", "clipcolor"],
        usage: "clip.colour <clip>[,<clip>...] <auto|amber|blue|yellow|green|violet|red|1-6>",
        summary: "Colour clips with one of the band colours, or auto to follow the track's.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let mut ids = Vec::new();
            for part in a.at(0).split(',').filter(|p| !p.trim().is_empty()) {
                ids.push(clip(&s, part)?.1.id);
            }
            if ids.is_empty() {
                return Err(a.wrong("name at least one clip"));
            }
            let colour = clip_colour(a, 1)?;
            ws.project_mut().set_clips_colour(&ids, colour)?;
            let what = if ids.len() == 1 { ids[0].to_string() } else { format!("{} clips", ids.len()) };
            Ok(Outcome::changed(format!("{what}: {}", colour_name(colour))))
        },
    },
    CommandSpec {
        name: "clip.nudge",
        aliases: &["nudge"],
        usage: "clip.nudge <clip>[,<clip>...] <left|right> [<steps>] [--mode grid] [--grid 1/16] [--lanes]",
        summary: "Move clips together by grid steps (onto grid lines in grid mode); never before the song's start. With --lanes the automation under them goes along.",
        positional: (2, 3),
        flags: &[("mode", true), ("grid", true), LANES],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let mut ids = Vec::new();
            for part in a.at(0).split(',').filter(|p| !p.trim().is_empty()) {
                ids.push(clip(&s, part)?.1.id);
            }
            if ids.is_empty() {
                return Err(a.wrong("name at least one clip"));
            }
            let dir = edge(a, 1, &["left", "earlier", "back"], &["right", "later", "forward"])?;
            let steps = match a.get(2) {
                None => 1,
                Some(v) => v
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (1..=10_000).contains(n))
                    .ok_or_else(|| a.wrong(format!("steps is a whole number from 1 to 10000, not \"{v}\"")))?,
            };
            let steps = if dir == Edge::Start { -steps } else { steps };
            let (mode, grid) = mode_and_grid(a, &s)?;
            let plan = modes::plan_nudge(&s, &ids, steps, mode, &grid).map_err(failed)?;
            let go = |p: &mut Project| plan.apply(p).map_err(failed);
            let ((), lanes) = with_lanes(ws.project_mut(), a.has("lanes"), go, following::moved)?;
            let moved = plan.steps.first().map(|st| match st {
                modes::Step::Move { clip: id, start, .. } => {
                    let was = s.walk().into_iter().flat_map(|(_, n)| n.clips.to_vec()).find(|c| c.id == *id).map_or(*start, |c| c.start);
                    start - was
                }
                _ => 0,
            });
            Ok(Outcome::changed(format!(
                "nudged {} clip{} by {}{}{lanes}",
                ids.len(),
                if ids.len() == 1 { "" } else { "s" },
                if moved.unwrap_or(0) < 0 { "-" } else { "+" },
                format_position(moved.unwrap_or(0).abs(), s.sample_rate)
            )))
        },
    },
    CommandSpec {
        name: "clip.duplicate",
        aliases: &["dup"],
        usage: "clip.duplicate <clip> [<times>] [--lanes]",
        summary: "Copy a clip right after itself (fades and gain line included), once or a few times. With --lanes the track's automation under it is copied too.",
        positional: (1, 2),
        flags: &[LANES],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (track, c) = clip(&s, a.at(0))?;
            let times = match a.get(1) {
                None => 1,
                Some(v) => v
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (1..=64).contains(n))
                    .ok_or_else(|| a.wrong(format!("times is a whole number from 1 to 64, not \"{v}\"")))?,
            };
            let went = |_: &_, now: &ProjectSnapshot| {
                let copies = now.find(track).map_or_else(Vec::new, |n| n.clips.to_vec());
                let one = |i| {
                    let start = c.start + c.length * i;
                    let end = copies.iter().find(|x| x.start == start).map_or(start + c.length, |x| x.end());
                    Carried { track, from: c.start, to: c.end(), goes: Some((track, start, end)), stays: true, by_time: c.own_time.is_some() }
                };
                (1..=times).map(one).collect()
            };
            let copy = |p: &mut Project| Ok(p.together(|p| {
                let mut ids = Vec::new();
                for i in 1..=times {
                    let mut copy = c.clone();
                    copy.start = c.start.checked_add(c.length.checked_mul(i).ok_or_else(|| bl_model::ModelError::Invalid("too far".into()))?).ok_or_else(|| bl_model::ModelError::Invalid("too far".into()))?;
                    ids.push(p.add_clip(track, &copy)?);
                }
                Ok(ids)
            })?);
            let (ids, lanes) = with_lanes(ws.project_mut(), a.has("lanes"), copy, went)?;
            Ok(Outcome::changed(format!(
                "copied {} {} time{}{lanes}; the copies are {}",
                c.id,
                times,
                if times == 1 { "" } else { "s" },
                ids.iter().map(|i| i.0.as_str()).collect::<Vec<_>>().join(", ")
            )))
        },
    },
    CommandSpec {
        name: "clip.crossfade",
        aliases: &["crossfade"],
        usage: "clip.crossfade <clip> <start|end> <length> [--shape linear|convex|concave|s-curve]",
        summary: "Crossfade where a clip meets the next one (end) or the one before (start): both are pulled open around the middle of the join, as far as their recordings go. 0 cuts straight over.",
        positional: (3, 3),
        flags: &[("shape", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (track, c) = clip(&s, a.at(0))?;
            let e = edge(a, 1, &["start", "in"], &["end", "out"])?;
            let len = position(a, 2, s.sample_rate, "the length")?;
            let shape = a.flag("shape").map(|v| fade_shape(a, v)).transpose()?;
            // How far each recording goes, for clips in a song's folder.
            let known = ws.bundle().map(|b| {
                let audio = s.find(track).into_iter().flat_map(|n| n.clips.iter());
                let near = audio.filter(|x| !x.asset.is_empty() && x.start <= c.end() && c.start <= x.end());
                let mut long: std::collections::HashMap<String, Option<i64>> = Default::default();
                for x in near {
                    long.entry(x.asset.clone()).or_insert_with(|| b.frames_of(&x.asset));
                }
                long
            });
            let frames = |asset: &str| known.as_ref()?.get(asset).copied().flatten();
            let got = ws.project_mut().set_crossfade(&c.id, e, len, shape, frames)?;
            Ok(Outcome::changed(if got == 0 {
                "no crossfade: a straight cut".into()
            } else {
                format!("a crossfade of {}", format_position(got, s.sample_rate))
            }))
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
                Some(v) => fade_shape(a, v)?,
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
        name: "clip.normalize",
        aliases: &["clip.normalise", "normalize", "normalise"],
        usage: "clip.normalize <clip>[,<clip>...] [--to <dBFS>] [--together]",
        summary: "Set clip gain so each clip's loudest sample reaches --to (default -1 dBFS); --together moves them all by the same amount, so the loudest one reaches it. Fades and gain lines aren't counted.",
        positional: (1, 1),
        flags: &[("to", true), ("together", false)],
        run: |ws, a, _| {
            let to = match a.flag("to") {
                Some(v) => v
                    .trim()
                    .trim_end_matches("dBFS")
                    .trim_end_matches("dB")
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (-60.0..=0.0).contains(v))
                    .ok_or_else(|| a.wrong("--to takes a level from -60 to 0 dBFS"))?,
                None => -1.0,
            };
            let together = a.has("together");
            let s = ws.project().snapshot();
            let mut clips = Vec::new();
            for part in a.at(0).split(',').filter(|p| !p.trim().is_empty()) {
                let c = clip(&s, part)?.1.clone();
                if !c.notes.is_empty() || c.asset.is_empty() {
                    return Err(a.wrong(format!("{} has no audio to normalize", c.id)));
                }
                if !clips.iter().any(|x: &bl_model::Clip| x.id == c.id) {
                    clips.push(c);
                }
            }
            if clips.is_empty() {
                return Err(a.wrong("name at least one clip"));
            }
            if clips.len() > 512 {
                return Err(a.wrong("normalize at most 512 clips at once"));
            }
            let Some(bundle) = ws.bundle() else {
                return Err(a.wrong("normalize reads the song's audio: open the song from its folder"));
            };
            let map = ws.project().tempo_map();
            let mut peaks = Vec::new();
            for c in &clips {
                let (from, to) = c.recording_window(&map);
                let from = from.max(0);
                let p = bundle
                    .peak_of(&c.asset, from as u64, (to - from).max(0) as u64)
                    .map_err(|e| a.wrong(format!("couldn't read {}'s audio: {e}", c.id)))?;
                peaks.push(p);
            }
            let db = |p: f32| 20.0 * f64::from(p).log10();
            let loudest = peaks.iter().cloned().fold(0f32, f32::max);
            if loudest <= 1e-7 {
                return Ok(Outcome::said("nothing to normalize: the audio is silent"));
            }
            let mut silent = 0;
            ws.project_mut().together(|p| {
                for (c, &pk) in clips.iter().zip(&peaks) {
                    let gain = if together {
                        to - db(loudest)
                    } else if pk <= 1e-7 {
                        silent += 1;
                        continue;
                    } else {
                        to - db(pk)
                    };
                    p.set_clip_gain(&c.id, gain)?;
                }
                Ok(())
            })?;
            let now = ws.project().snapshot();
            let what = if clips.len() == 1 {
                let (_, c) = clip(&now, &clips[0].id.0)?;
                format!("{} gain {:+.1} dB (peak {:.1} dBFS)", c.id, c.gain_db, db(peaks[0]) + c.gain_db)
            } else if together {
                format!("{} clips moved {:+.1} dB together", clips.len(), to - db(loudest))
            } else {
                format!("{} clips normalized to {to:.1} dBFS", clips.len() - silent)
            };
            let note = if silent > 0 { format!("; {silent} silent, left alone") } else { String::new() };
            Ok(Outcome::changed(format!("{what}{note}")))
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

/// `clip.move a,b,c <position>`: `a` lands at the position (snapped in
/// grid mode) and the others move by as much, keeping their places; one
/// undo step. Never before the song's start.
fn move_together(
    ws: &mut dyn crate::Workspace,
    a: &crate::Args,
    s: &bl_model::ProjectSnapshot,
    parts: &[&str],
) -> crate::Result<Outcome> {
    if a.flag("to").is_some() {
        return Err(a.wrong("several clips move along their own tracks: leave out --to"));
    }
    if parts.len() > 10_000 {
        return Err(a.wrong("at most 10,000 clips at once"));
    }
    let mut clips = Vec::new();
    for p in parts {
        let c = clip(s, p)?.1;
        if !clips.iter().any(|x: &bl_model::Clip| x.id == c.id) {
            clips.push(c);
        }
    }
    let start = position(a, 1, s.sample_rate, "the position")?;
    let (mode, grid) = mode_and_grid(a, s)?;
    let lead = clips[0].clone();
    let earliest = clips.iter().map(|c| c.start).min().unwrap_or(0);
    let go = |p: &mut Project| {
        p.together(|p| {
            let now = p.snapshot();
            let plan = modes::plan_move(&now, &lead.id, start, None, mode, &grid)
                .map_err(|e| bl_model::ModelError::Invalid(e.to_string()))?;
            plan.apply(p)
                .map_err(|e| bl_model::ModelError::Invalid(e.to_string()))?;
            let moved = p.clip(&lead.id)?.1.start;
            // The others keep their distance; none goes before zero.
            let delta = (moved - lead.start).max(-earliest);
            for c in &clips[1..] {
                p.move_clip(&c.id, c.start + delta, None)?;
            }
            Ok(())
        })
        .map_err(|e| CommandError::Failed(e.to_string()))
    };
    let ((), lanes) = with_lanes(ws.project_mut(), a.has("lanes"), go, following::moved)?;
    Ok(Outcome::changed(format!(
        "moved {} clips to {}{lanes}",
        clips.len(),
        format_position(start, s.sample_rate)
    )))
}
