//! Insert commands: plugins on a track or bus, before its fader. Slots are
//! numbered from 1, as on the strip. Built-in plugins come from bl-dsp's
//! catalogue; their settings are checked and clamped here.

use crate::lookup::{node, path_of};
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_dsp::{every_effect, PluginSpec, CATALOG};
use bl_model::MAX_INSERTS;
use bl_model::{Insert, Project, ProjectSnapshot, Strip};

/// A built-in plugin by kind or name, any case ("Compressor", "tone").
fn plugin(a: &Args, i: usize) -> Result<&'static PluginSpec> {
    let want = a.at(i).trim();
    let named =
        |s: &&PluginSpec| s.kind.eq_ignore_ascii_case(want) || s.name.eq_ignore_ascii_case(want);
    // Backline's own first ("Compressor"), then Airwindows by its kind or
    // name ("airwindows_air", "Air").
    every_effect().find(named).ok_or_else(|| {
        let names: Vec<&str> = CATALOG.iter().map(|s| s.kind).collect();
        a.wrong(format!(
            "there's no plugin called \"{want}\"; built in: {}, and {} Airwindows effects (`plugins` lists them)",
            names.join(", "),
            bl_dsp::AIRWINDOWS.len()
        ))
    })
}

/// Whose inserts a command works on: a track or bus, or the master (the
/// word `master`).
pub(crate) struct Target {
    pub strip: Strip,
    pub path: String,
    pub inserts: Vec<Insert>,
}

pub(crate) fn target(p: &Project, s: &ProjectSnapshot, what: &str) -> Result<Target> {
    if what.trim().eq_ignore_ascii_case("master") {
        return Ok(Target {
            strip: Strip::Master,
            path: "master".into(),
            inserts: p.master_inserts(),
        });
    }
    let n = node(s, what)?;
    Ok(Target {
        strip: Strip::Node(n.id),
        path: path_of(s, n.id),
        inserts: n.inserts.clone(),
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

/// The setting of `spec` named by word `at` and its value from word
/// `at + 1`: choices by name ("pink"), switches as on/off, numbers clamped
/// to the range. Returns the setting, the value it gets, and the value
/// asked for (they differ when it was out of range).
pub(crate) fn setting(
    a: &Args,
    spec: &'static bl_dsp::PluginSpec,
    at: usize,
) -> Result<(&'static bl_dsp::ParamSpec, f32, f32)> {
    let want = a.at(at);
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
    let raw = a.at(at + 1);
    let v = match p.law {
        bl_dsp::Law::Choice(names) => {
            match names.iter().position(|c| c.eq_ignore_ascii_case(raw)) {
                Some(k) => k as f32,
                None => a.number(at + 1, p.name)? as f32,
            }
        }
        bl_dsp::Law::Switch if matches!(raw.to_ascii_lowercase().as_str(), "on" | "off") => {
            (raw.eq_ignore_ascii_case("on")) as u8 as f32
        }
        _ => a.number(at + 1, p.name)? as f32,
    };
    Ok((p, p.clamp(v), v))
}

/// A setting's value as people read it: a choice's name, on/off, or the
/// number and unit.
pub(crate) fn shown(p: &bl_dsp::ParamSpec, got: f32) -> String {
    match p.law {
        bl_dsp::Law::Choice(names) => names.get(got as usize).copied().unwrap_or("?").to_owned(),
        bl_dsp::Law::Switch => (if got >= 0.5 { "on" } else { "off" }).to_owned(),
        _ => format!("{got} {}", p.unit).trim_end().to_owned(),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "insert.add",
        aliases: &["insert", "plugin.add"],
        usage: "insert.add <track|master> <plugin | ext:<format>:<name>> [slot]",
        summary: "Put a plugin on a track or bus, last or in a slot (see `plugins`); installed ones as ext:VST3:Name.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let at = if a.count() > 2 {
                Some(slot(a, 2)?)
            } else {
                None
            };
            if let Some(h) = bl_dsp::hosted_id(a.at(1).trim()) {
                // Installed on the computer: kept by id; the engine finds it,
                // or keeps the slot and passes the sound where it isn't.
                let got = ws
                    .project_mut()
                    .add_insert(n.strip, at, a.at(1).trim(), &[])?;
                return Ok(Outcome::changed(format!(
                    "\"{}\" insert {}: {} ({})",
                    n.path,
                    got + 1,
                    h.name,
                    h.format
                )));
            }
            let p = plugin(a, 1)?;
            let defaults: Vec<(String, f64)> = p
                .params
                .iter()
                .map(|q| (q.id.to_owned(), q.default as f64))
                .collect();
            let got = ws
                .project_mut()
                .add_insert(n.strip, at, p.kind, &defaults)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {}: {}",
                n.path,
                got + 1,
                p.name
            )))
        },
    },
    CommandSpec {
        name: "insert.remove",
        aliases: &["plugin.remove"],
        usage: "insert.remove <track|master> <slot>",
        summary: "Take a plugin off a track or bus.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let i = slot(a, 1)?;
            let gone = ws.project_mut().remove_insert(n.strip, i)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} ({}) removed",
                n.path,
                i + 1,
                bl_dsp::spec(&gone.kind).map_or(gone.kind.as_str(), |p| p.name)
            )))
        },
    },
    CommandSpec {
        name: "insert.move",
        aliases: &[],
        usage: "insert.move <track|master> <from slot> <to slot>",
        summary: "Move a plugin to another slot on the same track.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let (from, to) = (slot(a, 1)?, slot(a, 2)?);
            ws.project_mut().move_insert(n.strip, from, to)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} moved to {}",
                n.path,
                from + 1,
                to + 1
            )))
        },
    },
    CommandSpec {
        name: "insert.copy",
        aliases: &["insert.duplicate"],
        usage: "insert.copy <track|master> <slot> [slot] [--to <track|master>]",
        summary: "Copy a plugin with all its settings to another slot, on the same track (right after it, if you name no slot) or another. What's in that slot moves down.",
        positional: (2, 3),
        flags: &[("to", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let i = slot(a, 1)?;
            let to = match a.flag("to") {
                Some(t) => target(ws.project(), &s, t)?,
                None => target(ws.project(), &s, a.at(0))?,
            };
            let at = match (a.count() > 2, a.flag("to")) {
                (true, _) => slot(a, 2)?,
                (false, None) => i + 1,
                (false, Some(_)) => usize::MAX,
            };
            let (got, let_go) = ws.project_mut().copy_insert(n.strip, i, to.strip, at)?;
            let more = match let_go {
                true => ", without its sidechain: that track can't key it there",
                false => "",
            };
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} copied to \"{}\" insert {}{more}",
                n.path,
                i + 1,
                to.path,
                got + 1
            )))
        },
    },
    CommandSpec {
        name: "insert.sidechain",
        aliases: &["sidechain", "insert.key"],
        usage: "insert.sidechain <track> <slot> <source track|off>",
        summary: "Key a compressor or gate from another track (it listens to that track instead of its own input), or stop with off.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = slot(a, 1)?;
            let ins = n
                .inserts
                .get(i)
                .ok_or_else(|| a.wrong(format!("\"{}\" has no insert in slot {}", path_of(&s, n.id), i + 1)))?;
            if !keyable(&ins.kind) {
                return Err(a.wrong(format!(
                    "only a compressor or gate takes a sidechain; slot {} is {}",
                    i + 1,
                    ins.kind
                )));
            }
            let want = a.at(2).trim();
            let source = if ["off", "none", "-"].iter().any(|w| want.eq_ignore_ascii_case(w)) {
                None
            } else {
                Some(node(&s, want)?.id)
            };
            ws.project_mut().set_insert_sidechain(n.id, i, source)?;
            Ok(Outcome::changed(match source {
                Some(k) => format!(
                    "\"{}\" insert {} listens to \"{}\"",
                    path_of(&s, n.id),
                    i + 1,
                    path_of(&s, k)
                ),
                None => format!("\"{}\" insert {} listens to its own input", path_of(&s, n.id), i + 1),
            }))
        },
    },
    CommandSpec {
        name: "insert.bypass",
        aliases: &["bypass"],
        usage: "insert.bypass <track|master> <slot> [on|off]",
        summary: "Bypass a plugin (or bring it back); with no on/off it flips.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let i = slot(a, 1)?;
            let now = n
                .inserts
                .get(i)
                .map(|x| x.bypass)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut().set_insert_bypass(n.strip, i, on)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} {}",
                n.path,
                i + 1,
                if on { "bypassed" } else { "active" }
            )))
        },
    },
    CommandSpec {
        name: "insert.mix",
        aliases: &["insert.blend", "blend"],
        usage: "insert.mix <track|master> <slot> <percent>",
        summary: "How much of a plugin is heard beside the sound that goes into it: 100 is the plugin alone, 0 as if it weren't there.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let i = slot(a, 1)?;
            if i >= n.inserts.len() {
                return Err(a.wrong(format!("there's no insert in slot {}", i + 1)));
            }
            let word = a.at(2).trim();
            let v = word
                .trim_end_matches('%')
                .trim_end()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    a.wrong(format!("a blend is 0 to 100 percent, not \"{word}\""))
                })?;
            let got = bl_model::mix_percent(v);
            ws.project_mut().set_insert_mix(n.strip, i, got)?;
            let note = if got != v { " (as far as it goes)" } else { "" };
            // As many decimals as it needs, and no more.
            let shown = format!("{got:.2}");
            let shown = shown.trim_end_matches('0').trim_end_matches('.');
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} blend {shown}%{note}",
                n.path,
                i + 1
            )))
        },
    },
    CommandSpec {
        name: "insert.match",
        aliases: &["gainmatch"],
        usage: "insert.match <track|master> <slot> [on|off]",
        summary: "Auto gain-match a plugin, so bypassing it compares at equal loudness.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let i = slot(a, 1)?;
            let now = n
                .inserts
                .get(i)
                .map(|x| x.gain_match)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut()
                .set_insert_matching(n.strip, i, Some(on), None)?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} gain match {}",
                n.path,
                i + 1,
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "insert.delta",
        aliases: &["delta"],
        usage: "insert.delta <track|master> <slot> [on|off]",
        summary: "Delta listen: hear only what a plugin changes.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let i = slot(a, 1)?;
            let now = n
                .inserts
                .get(i)
                .map(|x| x.delta)
                .ok_or_else(|| a.wrong(format!("there's no insert in slot {}", i + 1)))?;
            let on = switch(a, 2, now)?;
            ws.project_mut()
                .set_insert_matching(n.strip, i, None, Some(on))?;
            Ok(Outcome::changed(format!(
                "\"{}\" insert {} delta listen {}",
                n.path,
                i + 1,
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "strip.match",
        aliases: &[],
        usage: "strip.match <track|master> <on|off>",
        summary: "Gain-match every plugin on a track or bus.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
            let on = switch(a, 1, false)?;
            let count = ws.project_mut().set_strip_matching(n.strip, on)?;
            Ok(Outcome::changed(format!(
                "\"{}\" gain match {} on {count} plugin{}",
                n.path,
                if on { "on" } else { "off" },
                if count == 1 { "" } else { "s" }
            )))
        },
    },
    CommandSpec {
        name: "insert.set",
        aliases: &["plugin.set"],
        usage: "insert.set <track|master> <slot> <setting> <value>",
        summary: "Change one setting of a plugin (by id or name, e.g. ratio 4).",
        positional: (4, 4),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = target(ws.project(), &s, a.at(0))?;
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
            let (p, got, v) = setting(a, spec, 2)?;
            ws.project_mut()
                .set_insert_param(n.strip, i, p.id, got as f64)?;
            let shown = shown(p, got);
            let note = if got != v { " (as far as it goes)" } else { "" };
            Ok(Outcome::changed(format!(
                "\"{}\" {} {}: {shown}{note}",
                n.path,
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
            let lines: Vec<String> = every_effect()
                .map(|s| format!("{} ({}): {}", s.kind, s.group, s.summary))
                .collect();
            Ok(Outcome::said(lines.join("\n")))
        },
    },
];

/// Whether a built-in kind listens to a sidechain key.
pub(crate) fn keyable(kind: &str) -> bool {
    bl_dsp::make(kind, 48_000.0).is_some_and(|p| p.keyed())
}
