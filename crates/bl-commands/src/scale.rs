//! Scale lock: `scale.lock` turns it on (with the song key's scale or a
//! named one) or off; `note.toscale` moves notes already written onto it.
//! While it's on, `note.add` and `note.edit` snap pitches too (see
//! [`snapped`]).

use crate::notes::{midi_clip, note_by_id};
use crate::{args::Args, registry::CommandSpec, Outcome, Result, Workspace};
use bl_model::{Note, ScaleLock};

/// A pitch as scale lock would have it (unchanged when it's off).
pub(crate) fn snapped(ws: &dyn Workspace, pitch: u8) -> u8 {
    match ws.project().settings().scale_lock {
        Some(l) => l.snap(pitch),
        None => pitch,
    }
}

fn chosen(a: &Args, notes: &[Note]) -> Result<Vec<Note>> {
    match a.flag("notes") {
        None => Ok(notes.to_vec()),
        Some(list) => list
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|id| note_by_id(a, notes, id).cloned())
            .collect(),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "scale.lock",
        aliases: &["scale"],
        usage: "scale.lock [off | <tonic> [scale]]   e.g. scale.lock, scale.lock D dorian, scale.lock off",
        summary: "Snap new, edited and typed notes to a scale: the song key's, or one you name (major, minor, dorian, blues…).",
        positional: (0, 2),
        flags: &[],
        run: |ws, a, _| {
            let words: Vec<&str> = (0..a.count()).map(|i| a.at(i)).collect();
            let lock = match words.as_slice() {
                [] => {
                    let key = ws.project().settings().key.ok_or_else(|| {
                        a.wrong("the song has no key yet: name a scale (scale.lock A minor) or set one with song.key")
                    })?;
                    Some(ScaleLock::of_key(key))
                }
                [w] if w.eq_ignore_ascii_case("off") => None,
                ws_ => Some(ws_.join(" ").parse::<ScaleLock>().map_err(|e| a.wrong(e.to_string()))?),
            };
            ws.project_mut().set_scale_lock(lock)?;
            Ok(Outcome::changed(match lock {
                Some(l) => format!("scale lock on: {l}"),
                None => "scale lock off".into(),
            }))
        },
    },
    CommandSpec {
        name: "note.toscale",
        aliases: &["toscale"],
        usage: "note.toscale <clip> [--notes a,#2]",
        summary: "Move notes onto the locked scale (each to its nearest scale tone).",
        positional: (1, 1),
        flags: &[("notes", true)],
        run: |ws, a, _| {
            let lock = ws
                .project()
                .settings()
                .scale_lock
                .ok_or_else(|| a.wrong("scale lock is off: turn it on with scale.lock first"))?;
            let (id, notes) = midi_clip(&*ws, a, a.at(0))?;
            let before = chosen(a, &notes)?;
            let after: Vec<Note> = before
                .iter()
                .filter(|n| !lock.contains(n.pitch))
                .map(|n| Note {
                    pitch: lock.snap(n.pitch),
                    ..n.clone()
                })
                .collect();
            if !after.is_empty() {
                ws.project_mut().edit_notes(&id, &after)?;
            }
            Ok(Outcome::changed(format!(
                "moved {} of {} notes onto {lock}",
                after.len(),
                before.len()
            )))
        },
    },
];
