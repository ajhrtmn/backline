//! Insert commands: plugins on a track or bus, before its fader. Slots are
//! numbered from 1, as on the strip. Built-in plugins come from bl-dsp's
//! catalogue; their settings are checked and clamped here.

use crate::lookup::{node, path_of};
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_dsp::{PluginSpec, CATALOG};
use bl_model::MAX_INSERTS;

/// A built-in plugin by kind or name, any case ("Compressor", "tone").
fn plugin(a: &Args, i: usize) -> Result<&'static PluginSpec> {
    let want = a.at(i).trim();
    CATALOG
        .iter()
        .find(|s| s.kind.eq_ignore_ascii_case(want) || s.name.eq_ignore_ascii_case(want))
        .ok_or_else(|| {
            let names: Vec<&str> = CATALOG.iter().map(|s| s.kind).collect();
            a.wrong(format!(
                "there's no plugin called \"{want}\"; built in: {}",
                names.join(", ")
            ))
        })
}

/// A 1-based slot number, as 0-based.
fn slot(a: &Args, i: usize) -> Result<usize> {
    let s = a.at(i);
    s.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=MAX_INSERTS).contains(n))
        .map(|n| n - 1)
        .ok_or_else(|| {
            a.wrong(format!(
                "a slot is a number from 1 to {MAX_INSERTS}, not \"{s}\""
            ))
        })
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "insert.add",
        aliases: &["insert", "plugin.add"],
        usage: "insert.add <track> <plugin> [slot]",
        summary: "Put a plugin on a track or bus, last or in a slot (see `plugins`).",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let p = plugin(a, 1)?;
            let at = if a.count() > 2 {
                Some(slot(a, 2)?)
            } else {
                None
            };
            let defaults: Vec<(String, f64)> = p
                .params
                .iter()
                .map(|q| (q.id.to_owned(), q.default as f64))
                .collect();
            let got = ws.project_mut().add_insert(n.id, at, p.kind, &defaults)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {}: {}",
                path_of(&s, n.id),
                got + 1,
                p.name
            )))
        },
    },
    CommandSpec {
        name: "insert.remove",
        aliases: &["plugin.remove"],
        usage: "insert.remove <track> <slot>",
        summary: "Take a plugin off a track or bus.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = slot(a, 1)?;
            let gone = ws.project_mut().remove_insert(n.id, i)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} ({}) removed",
                path_of(&s, n.id),
                i + 1,
                bl_dsp::spec(&gone.kind).map_or(gone.kind.as_str(), |p| p.name)
            )))
        },
    },
    CommandSpec {
        name: "insert.move",
        aliases: &[],
        usage: "insert.move <track> <from slot> <to slot>",
        summary: "Move a plugin to another slot on the same track.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let (from, to) = (slot(a, 1)?, slot(a, 2)?);
            ws.project_mut().move_insert(n.id, from, to)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} moved to {}",
                path_of(&s, n.id),
                from + 1,
                to + 1
            )))
        },
    },
    CommandSpec {
        name: "insert.bypass",
        aliases: &["bypass"],
        usage: "insert.bypass <track> <slot> [on|off]",
        summary: "Bypass a plugin (or bring it back); with no on/off it flips.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = slot(a, 1)?;
            let now = n
                .inserts
                .get(i)
                .map(|x| x.bypass)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut().set_insert_bypass(n.id, i, on)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} {}",
                path_of(&s, n.id),
                i + 1,
                if on { "bypassed" } else { "active" }
            )))
        },
    },
    CommandSpec {
        name: "insert.match",
        aliases: &["gainmatch"],
        usage: "insert.match <track> <slot> [on|off]",
        summary: "Auto gain-match a plugin, so bypassing it compares at equal loudness.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = slot(a, 1)?;
            let now = n
                .inserts
                .get(i)
                .map(|x| x.gain_match)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut()
                .set_insert_matching(n.id, i, Some(on), None)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} gain match {}",
                path_of(&s, n.id),
                i + 1,
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "insert.delta",
        aliases: &["delta"],
        usage: "insert.delta <track> <slot> [on|off]",
        summary: "Delta listen: hear only what a plugin changes.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = slot(a, 1)?;
            let now = n
                .inserts
                .get(i)
                .map(|x| x.delta)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut()
                .set_insert_matching(n.id, i, None, Some(on))?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} delta listen {}",
                path_of(&s, n.id),
                i + 1,
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "strip.match",
        aliases: &[],
        usage: "strip.match <track> <on|off>",
        summary: "Gain-match every plugin on a track or bus.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, false)?;
            let count = ws.project_mut().set_strip_matching(n.id, on)?;
            Ok(Outcome::changed(format!(
                "\"{}\" gain match {} on {count} plugin{}",
                path_of(&s, n.id),
                if on { "on" } else { "off" },
                if count == 1 { "" } else { "s" }
            )))
        },
    },
    CommandSpec {
        name: "insert.set",
        aliases: &["plugin.set"],
        usage: "insert.set <track> <slot> <setting> <value>",
        summary: "Change one setting of a plugin (by id or name, e.g. ratio 4).",
        positional: (4, 4),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = slot(a, 1)?;
            let ins = n
                .inserts
                .get(i)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let spec = bl_dsp::spec(&ins.kind).ok_or_else(|| {
                a.wrong(format!(
                    "\"{}\" isn't a plugin Backline knows how to set",
                    ins.kind
                ))
            })?;
            let want = a.at(2);
            let p = spec
                .params
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(want) || p.name.eq_ignore_ascii_case(want))
                .ok_or_else(|| {
                    let ids: Vec<&str> = spec.params.iter().map(|p| p.id).collect();
                    a.wrong(format!(
                        "{} has no setting \"{want}\"; it has {}",
                        spec.name,
                        ids.join(", ")
                    ))
                })?;
            // Choices can be named ("pink"); switches can be on/off.
            let raw = a.at(3);
            let v = match p.law {
                bl_dsp::Law::Choice(names) => {
                    match names.iter().position(|c| c.eq_ignore_ascii_case(raw)) {
                        Some(k) => k as f32,
                        None => a.number(3, p.name)? as f32,
                    }
                }
                bl_dsp::Law::Switch
                    if matches!(raw.to_ascii_lowercase().as_str(), "on" | "off") =>
                {
                    (raw.eq_ignore_ascii_case("on")) as u8 as f32
                }
                _ => a.number(3, p.name)? as f32,
            };
            let got = p.clamp(v);
            ws.project_mut()
                .set_insert_param(n.id, i, p.id, got as f64)?;
            let shown = match p.law {
                bl_dsp::Law::Choice(names) => {
                    names.get(got as usize).copied().unwrap_or("?").to_owned()
                }
                bl_dsp::Law::Switch => (if got >= 0.5 { "on" } else { "off" }).to_owned(),
                _ => format!("{got} {}", p.unit).trim_end().to_owned(),
            };
            let note = if got != v { " (as far as it goes)" } else { "" };
            Ok(Outcome::changed(format!(
                "\"{}\" {} {}: {shown}{note}",
                path_of(&s, n.id),
                spec.name,
                p.name.to_lowercase()
            )))
        },
    },
    CommandSpec {
        name: "plugins",
        aliases: &["plugin.list"],
        usage: "plugins",
        summary: "List the built-in plugins.",
        positional: (0, 0),
        flags: &[],
        run: |_, _, _| {
            let lines: Vec<String> = CATALOG
                .iter()
                .map(|s| format!("{} ({}): {}", s.kind, s.group, s.summary))
                .collect();
            Ok(Outcome::said(lines.join("\n")))
        },
    },
];
