//! Drawing clicks out of a clip (M6 piece 16): `clip.patch` plays a clip
//! through levels you give it, `clip.smooth` fills a stretch in from the
//! sound around it. Places are the song's, as everywhere; which of the
//! recording's frames are meant follows from what the clip plays there.

use crate::args::parse_number;
use crate::edit::{clip, position};
use crate::registry::CommandSpec;
use crate::time::{format_position, parse_position};
use crate::{Args, CommandError, Outcome, Result, Workspace};
use bl_model::{Clip, ClipId, TempoMap};
use bl_project::patched::Point;

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "clip.patch",
        aliases: &[],
        usage: "clip.patch <clip> <position=level,…> [--channel left|right] | clip.patch <clip> off [<from> <to>]",
        summary: "Draw over a click: from the first position to the last the clip plays a line through these levels (-1 to 1, before the clip's gain) instead of its recording, e.g. clip.patch Vox#1 96000=0.1,96012=-0.05. The file stays as it is; off plays it again, all of it or between two positions.",
        positional: (2, 60),
        flags: &[("channel", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let c = clip(&s, a.at(0))?.1;
            if a.at(1) == "off" {
                return off(ws, a, &c, s.sample_rate);
            }
            let channel = match a.flag("channel") {
                None => None,
                Some("left") => Some(0),
                Some("right") => Some(1),
                Some(v) => return Err(a.wrong(format!("--channel is left or right, not \"{v}\""))),
            };
            let mut drawn = Vec::new();
            for i in 1..a.count() {
                for w in a.at(i).split(',').filter(|w| !w.trim().is_empty()) {
                    drawn.push(level(a, w, s.sample_rate)?);
                }
            }
            let points = in_recording(a, &c, &ws.project().tempo_map(), &drawn)?;
            let long = bundle(ws)?.draw_patch(&c.id, &points, channel)?;
            Ok(Outcome::changed(format!(
                "drew over {} of {}",
                count(long),
                c.id
            )))
        },
    },
    CommandSpec {
        name: "clip.smooth",
        aliases: &["smooth"],
        usage: "clip.smooth <clip> <from> <to>",
        summary: "Smooth a click: what the clip plays between two positions is filled in from the sound on both sides. Best for a few milliseconds; at most a second. The file stays as it is.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let c = clip(&s, a.at(0))?.1;
            let (from, to) = stretch(a, &c, 1, s.sample_rate)?;
            let ends = [(from, 0.0), (to - 1, 0.0)];
            let ends = in_recording(a, &c, &ws.project().tempo_map(), &ends)?;
            let (from, to) = (ends[0].0, ends[ends.len() - 1].0 + 1);
            let long = bundle(ws)?.smooth(&c.id, from, to)?;
            Ok(Outcome::changed(format!(
                "smoothed {} of {}",
                count(long),
                c.id
            )))
        },
    },
];

fn count(n: i64) -> String {
    format!("{n} sample{}", if n == 1 { "" } else { "s" })
}

fn bundle(ws: &mut dyn Workspace) -> Result<&mut bl_project::ProjectBundle> {
    ws.bundle_mut().ok_or_else(|| {
        CommandError::Failed("save the song to a project folder before drawing on its audio".into())
    })
}

/// "96000=0.1": a place in the song and a level.
fn level(a: &Args, w: &str, rate: u32) -> Result<(i64, f64)> {
    let (at, v) = w
        .split_once('=')
        .ok_or_else(|| a.wrong(format!("a drawing looks like 96000=0.1, not \"{w}\"")))?;
    let at = parse_position(at, rate)
        .ok_or_else(|| a.wrong(format!("\"{at}\" isn't a position in the song")))?;
    let v = parse_number(v).filter(|v| (-4.0..=4.0).contains(v));
    let v =
        v.ok_or_else(|| a.wrong("a level is from -1 to 1 (4 for a recording that's too loud)"))?;
    Ok((at, v))
}

/// Two positions, the part of them that's in the clip.
fn stretch(a: &Args, c: &Clip, i: usize, rate: u32) -> Result<(i64, i64)> {
    let from = position(a, i, rate, "the start")?;
    let to = position(a, i + 1, rate, "the end")?;
    if to <= from {
        return Err(a.wrong("the end has to be after the start"));
    }
    let (x, y) = (from.max(c.start), to.min(c.end()));
    if x >= y {
        return Err(a.wrong(format!(
            "{} isn't there: it plays from {} to {}",
            c.id,
            format_position(c.start, rate),
            format_position(c.end(), rate)
        )));
    }
    Ok((x, y))
}

/// The frames of the recording that are heard at these places. In a loop
/// that comes round among them, those of the pass the first is in.
fn in_recording(a: &Args, c: &Clip, map: &TempoMap, drawn: &[(i64, f64)]) -> Result<Vec<Point>> {
    let mut drawn = drawn.to_vec();
    drawn.sort_by_key(|p| p.0);
    let inside = |at: i64| (c.start..c.end()).contains(&at);
    if drawn.is_empty() || drawn.iter().any(|p| !inside(p.0)) {
        return Err(a.wrong(format!("draw inside {}, not past its edges", c.id)));
    }
    let mut out: Vec<Point> = Vec::with_capacity(drawn.len());
    for (at, v) in drawn {
        let frame = c.recording_frame(at as f64, map);
        if !frame.is_finite() || !(0.0..1e15).contains(&frame) {
            return Err(a.wrong("there's no recording there"));
        }
        let frame = frame.round() as i64;
        if out.last().is_some_and(|l| frame < l.0) {
            break;
        }
        out.push((frame, v as f32));
    }
    Ok(out)
}

fn off(ws: &mut dyn Workspace, a: &Args, c: &Clip, rate: u32) -> Result<Outcome> {
    let (from, to) = match a.count() {
        2 => (0, i64::MAX),
        4 => {
            let (x, y) = stretch(a, c, 2, rate)?;
            let ends = [(x, 0.0), (y - 1, 0.0)];
            let ends = in_recording(a, c, &ws.project().tempo_map(), &ends)?;
            (ends[0].0, ends[ends.len() - 1].0 + 1)
        }
        _ => return Err(a.wrong("give both positions, or neither")),
    };
    let id: ClipId = c.id.clone();
    let gone = ws.project_mut().unpatch_clip(&id, from, to)?;
    Ok(match gone {
        0 => Outcome::said(format!("nothing is drawn out of {id} there")),
        n => Outcome::changed(format!(
            "{id} plays its recording again: {n} patch{} taken off",
            if n == 1 { "" } else { "es" }
        )),
    })
}
