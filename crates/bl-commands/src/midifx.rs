//! MIDI FX commands (M4): the slots on an instrument track that change its
//! notes before the instrument plays them (transpose, chord, velocity,
//! arpeggiator). Slots are numbered from 1, top to bottom, as on the strip.

use crate::inserts::{setting, shown};
use crate::instruments::track;
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_dsp::{midi_fx_spec, PluginSpec, MIDI_FX};
use bl_model::MAX_MIDI_FX;

/// A stock MIDI FX by kind or name, any case ("Arpeggiator", "arp").
fn kind(a: &Args, i: usize) -> Result<&'static PluginSpec> {
    let want = a.at(i).trim();
    MIDI_FX
        .iter()
        .find(|s| s.kind.eq_ignore_ascii_case(want) || s.name.eq_ignore_ascii_case(want))
        .ok_or_else(|| {
            let kinds: Vec<&str> = MIDI_FX.iter().map(|s| s.kind).collect();
            a.wrong(format!(
                "\"{want}\" isn't a MIDI FX; there are {}",
                kinds.join(", ")
            ))
        })
}

/// A 1-based MIDI FX slot, as 0-based.
fn slot(a: &Args, i: usize) -> Result<usize> {
    let s = a.at(i);
    s.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=MAX_MIDI_FX).contains(n))
        .map(|n| n - 1)
        .ok_or_else(|| {
            a.wrong(format!(
                "a MIDI FX slot is a number from 1 to {MAX_MIDI_FX}, not \"{s}\""
            ))
        })
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "midifx.add",
        aliases: &["midifx"],
        usage: "midifx.add <instrument track> <midi fx> [--slot <n>]",
        summary: "Add a MIDI FX (transpose, chord, velocity, arp) before the track's instrument.",
        positional: (2, 2),
        flags: &[("slot", true)],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let spec = kind(a, 1)?;
            let at = match a.flag("slot") {
                None => None,
                Some(s) => Some(
                    s.trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|n| *n >= 1)
                        .ok_or_else(|| {
                            a.wrong(format!("a slot is a number from 1, not \"{s}\""))
                        })?
                        - 1,
                ),
            };
            let params: Vec<(String, f64)> = spec
                .params
                .iter()
                .map(|p| (p.id.to_owned(), f64::from(p.default)))
                .collect();
            let got = ws.project_mut().add_midi_fx(t, at, spec.kind, &params)?;
            Ok(Outcome::changed(format!(
                "\"{path}\" MIDI FX {}: {}",
                got + 1,
                spec.name
            )))
        },
    },
    CommandSpec {
        name: "midifx.remove",
        aliases: &[],
        usage: "midifx.remove <instrument track> <slot>",
        summary: "Take a MIDI FX off an instrument track.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let i = slot(a, 1)?;
            let gone = ws.project_mut().remove_midi_fx(t, i)?;
            let name = midi_fx_spec(&gone.kind).map_or(gone.kind.as_str(), |s| s.name);
            Ok(Outcome::changed(format!("\"{path}\" lost {name}")))
        },
    },
    CommandSpec {
        name: "midifx.param",
        aliases: &[],
        usage: "midifx.param <instrument track> <slot> <setting> <value>",
        summary: "Set a MIDI FX setting, e.g. midifx.param Keys 1 rate 1/16.",
        positional: (4, 4),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let i = slot(a, 1)?;
            let fx = ws
                .project()
                .snapshot()
                .find(t)
                .and_then(|n| n.midi_fx.get(i).cloned())
                .ok_or_else(|| a.wrong(format!("\"{path}\" has no MIDI FX in slot {}", i + 1)))?;
            let spec = midi_fx_spec(&fx.kind).ok_or_else(|| {
                a.wrong(format!(
                    "slot {} holds \"{}\", which this Backline doesn't know",
                    i + 1,
                    fx.kind
                ))
            })?;
            let (p, got, v) = setting(a, spec, 2)?;
            ws.project_mut()
                .set_midi_fx_param(t, i, p.id, f64::from(got))?;
            let note = if got != v { " (as far as it goes)" } else { "" };
            Ok(Outcome::changed(format!(
                "\"{path}\" {} {}: {}{note}",
                spec.name,
                p.name.to_lowercase(),
                shown(p, got)
            )))
        },
    },
    CommandSpec {
        name: "midifx.bypass",
        aliases: &[],
        usage: "midifx.bypass <instrument track> <slot> [on|off]",
        summary: "Let notes pass a MIDI FX untouched, or bring it back; with no on/off, flip it.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let i = slot(a, 1)?;
            let now = ws
                .project()
                .snapshot()
                .find(t)
                .and_then(|n| n.midi_fx.get(i).map(|f| f.bypass))
                .ok_or_else(|| a.wrong(format!("\"{path}\" has no MIDI FX in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut().set_midi_fx_bypass(t, i, on)?;
            Ok(Outcome::changed(format!(
                "\"{path}\" MIDI FX {} {}",
                i + 1,
                if on { "bypassed" } else { "on" }
            )))
        },
    },
    CommandSpec {
        name: "midifx.move",
        aliases: &[],
        usage: "midifx.move <instrument track> <from slot> <to slot>",
        summary:
            "Move a MIDI FX to another place in the chain (notes go through them top to bottom).",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let (from, to) = (slot(a, 1)?, slot(a, 2)?);
            ws.project_mut().move_midi_fx(t, from, to)?;
            Ok(Outcome::changed(format!(
                "\"{path}\" MIDI FX {} moved to {}",
                from + 1,
                to + 1
            )))
        },
    },
    CommandSpec {
        name: "midifx.list",
        aliases: &[],
        usage: "midifx.list",
        summary: "List the stock MIDI FX.",
        positional: (0, 0),
        flags: &[],
        run: |_, _, _| {
            let lines: Vec<String> = MIDI_FX
                .iter()
                .map(|s| format!("{} ({}): {}", s.kind, s.name, s.summary))
                .collect();
            Ok(Outcome::said(lines.join("\n")))
        },
    },
];
