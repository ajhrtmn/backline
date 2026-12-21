//! `note.quantize` and `note.humanize`: the bl-edit timing rules applied
//! to a clip's notes (all of them, or the ones `--notes` names) as one
//! undo step.

use crate::notes::{midi_clip, note_by_id, parse_ticks};
use crate::{args::Args, registry::CommandSpec, Outcome, Result};
use bl_edit::timing::{humanize, quantize, Humanize, Quantize};
use bl_edit::Division;
use bl_model::Note;

/// The notes a command works on: `--notes a,#2,…`, or every note.
fn chosen(a: &Args, notes: &[Note]) -> Result<Vec<Note>> {
    match a.flag("notes") {
        None => Ok(notes.to_vec()),
        Some(list) => {
            let mut out: Vec<Note> = Vec::new();
            for id in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let n = note_by_id(a, notes, id)?;
                if !out.iter().any(|m| m.id == n.id) {
                    out.push(n.clone());
                }
            }
            Ok(out)
        }
    }
}

fn percent(a: &Args, name: &str, default: f64, range: (f64, f64)) -> Result<f64> {
    match a.flag(name) {
        None => Ok(default),
        Some(s) => crate::args::parse_number(s.trim_end_matches('%'))
            .filter(|v| (range.0..=range.1).contains(v))
            .ok_or_else(|| {
                a.wrong(format!(
                    "--{name} is {} to {} percent, not \"{s}\"",
                    range.0, range.1
                ))
            }),
    }
}

fn moved(before: &[Note], after: &[Note]) -> usize {
    before.iter().zip(after).filter(|(b, a)| b != a).count()
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "note.quantize",
        aliases: &["quantize"],
        usage: "note.quantize <clip> [grid: 1/4 1/8 1/16 1/32 1/8t 1/16t] [--strength 0-100] [--swing 50-75] [--ends] [--notes a,#2]",
        summary: "Move notes toward the grid (default 1/16, full strength, straight), optionally swung, optionally their ends too.",
        positional: (1, 2),
        flags: &[("strength", true), ("swing", true), ("ends", false), ("notes", true)],
        run: |ws, a, _| {
            let (id, notes) = midi_clip(&*ws, a, a.at(0))?;
            let grid = match a.get(1) {
                None => Division::Sixteenth,
                Some(g) => Division::parse(g)
                    .ok_or_else(|| a.wrong(format!("\"{g}\" isn't a grid (1/4, 1/8, 1/16, 1/32, 1/8t, 1/16t, bar)")))?,
            };
            let q = Quantize {
                grid: bl_edit::timing::grid_ticks(grid),
                strength: percent(a, "strength", 100.0, (0.0, 100.0))? / 100.0,
                swing: percent(a, "swing", 50.0, (50.0, 75.0))?,
                ends: a.has("ends"),
            };
            let before = chosen(a, &notes)?;
            let after = quantize(&before, &q);
            let n = moved(&before, &after);
            if n > 0 {
                ws.project_mut().edit_notes(&id, &after)?;
            }
            Ok(Outcome::changed(format!(
                "quantized {} of {} notes to {}",
                n,
                before.len(),
                grid.as_str()
            )))
        },
    },
    CommandSpec {
        name: "note.humanize",
        aliases: &["humanize"],
        usage: "note.humanize <clip> [--time <beats or ticks, e.g. 15t>] [--vel 0-127] [--seed N] [--notes a,#2]",
        summary: "Nudge note starts and velocities by small seeded amounts (the same seed always gives the same result).",
        positional: (1, 1),
        flags: &[("time", true), ("vel", true), ("seed", true), ("notes", true)],
        run: |ws, a, _| {
            let (id, notes) = midi_clip(&*ws, a, a.at(0))?;
            let time = match a.flag("time") {
                None => 15,
                Some(t) => parse_ticks(t)
                    .filter(|t| *t <= bl_model::TICKS_PER_QUARTER)
                    .ok_or_else(|| a.wrong(format!("--time is up to one beat, not \"{t}\"")))?,
            };
            let velocity = match a.flag("vel") {
                None => 8,
                Some(v) => v
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v <= 127)
                    .ok_or_else(|| a.wrong(format!("--vel is 0 to 127, not \"{v}\"")))?,
            };
            let seed = match a.flag("seed") {
                None => 1,
                Some(s) => s
                    .parse::<u64>()
                    .map_err(|_| a.wrong(format!("--seed is a whole number, not \"{s}\"")))?,
            };
            let before = chosen(a, &notes)?;
            let after = humanize(&before, &Humanize { time, velocity, seed });
            let n = moved(&before, &after);
            if n > 0 {
                ws.project_mut().edit_notes(&id, &after)?;
            }
            Ok(Outcome::changed(format!(
                "humanized {} of {} notes (seed {seed})",
                n,
                before.len()
            )))
        },
    },
];
