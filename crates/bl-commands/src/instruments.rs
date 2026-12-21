//! The instrument slot on instrument tracks (M4): choose the instrument,
//! set its settings, bypass or empty it, and list what's available. A new
//! instrument track starts with the stock synth, so it sounds at once.
//! Installed (third-party) instruments go in by id, `ext:<format>:<name>`
//! (`bl_dsp::hosted_id`); their settings live in the plugin itself.

use crate::inserts::{setting, shown};
use crate::lookup::{node, path_of};
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_dsp::{instrument_spec, PluginSpec, INSTRUMENTS};
use bl_model::{Insert, NodeId, NodeKind, Project};

/// The instrument a new instrument track gets.
pub const DEFAULT_INSTRUMENT: &str = "synth";

/// Give a new instrument track the stock synth at its default settings.
pub(crate) fn give_default(p: &mut Project, track: NodeId) -> bl_model::Result<()> {
    let Some(spec) = instrument_spec(DEFAULT_INSTRUMENT) else {
        return Ok(());
    };
    p.set_instrument(track, Some(&fresh(spec)))
}

/// An instrument of `spec`'s kind with every setting at its default.
fn fresh(spec: &PluginSpec) -> Insert {
    Insert {
        state: None,
        uid: String::new(),
        sidechain: None,
        modulators: Vec::new(),
        kind: spec.kind.to_owned(),
        bypass: false,
        gain_match: false,
        delta: false,
        params: spec
            .params
            .iter()
            .map(|p| (p.id.to_owned(), f64::from(p.default)))
            .collect(),
    }
}

/// An instrument track by name, path or id.
pub(crate) fn track(ws: &dyn crate::Workspace, a: &Args) -> Result<(NodeId, String)> {
    let s = ws.project().snapshot();
    let n = node(&s, a.at(0))?;
    if n.kind != NodeKind::InstrumentTrack {
        return Err(a.wrong(format!(
            "\"{}\" isn't an instrument track; only those have an instrument",
            path_of(&s, n.id)
        )));
    }
    Ok((n.id, path_of(&s, n.id)))
}

fn stock(a: &Args, kind: &str) -> Result<&'static PluginSpec> {
    instrument_spec(kind.trim()).ok_or_else(|| {
        let kinds: Vec<&str> = INSTRUMENTS.iter().map(|s| s.kind).collect();
        a.wrong(format!(
            "\"{kind}\" isn't an instrument; the stock ones are {} (an installed one is ext:<format>:<name>, e.g. ext:VST3:Odin 2)",
            kinds.join(", ")
        ))
    })
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "instrument.set",
        aliases: &["instrument"],
        usage: "instrument.set <instrument track> <instrument>",
        summary: "Put an instrument in an instrument track's slot, at its default settings.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            if let Some(h) = bl_dsp::hosted_id(a.at(1).trim()) {
                let ins = Insert {
                    state: None,
                    uid: String::new(),
                    sidechain: None,
                    modulators: Vec::new(),
                    kind: a.at(1).trim().to_owned(),
                    bypass: false,
                    gain_match: false,
                    delta: false,
                    params: Vec::new(),
                };
                ws.project_mut().set_instrument(t, Some(&ins))?;
                return Ok(Outcome::changed(format!(
                    "\"{path}\" plays {} ({})",
                    h.name, h.format
                )));
            }
            let spec = stock(a, a.at(1))?;
            ws.project_mut().set_instrument(t, Some(&fresh(spec)))?;
            Ok(Outcome::changed(format!("\"{path}\" plays {}", spec.name)))
        },
    },
    CommandSpec {
        name: "instrument.remove",
        aliases: &[],
        usage: "instrument.remove <instrument track>",
        summary: "Empty an instrument track's slot (its notes play nothing).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            ws.project_mut().set_instrument(t, None)?;
            Ok(Outcome::changed(format!("\"{path}\" has no instrument")))
        },
    },
    CommandSpec {
        name: "instrument.param",
        aliases: &["iparam"],
        usage: "instrument.param <instrument track> <setting> <value>",
        summary: "Set one of the instrument's settings, e.g. instrument.param Keys cutoff 800.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let s = ws.project().snapshot();
            let kind = s
                .find(t)
                .and_then(|n| n.instrument.as_ref())
                .map(|i| i.kind.clone())
                .ok_or_else(|| {
                    a.wrong(format!(
                        "\"{path}\" has no instrument; instrument.set gives it one"
                    ))
                })?;
            if let Some(h) = bl_dsp::hosted_id(&kind) {
                return Err(a.wrong(format!(
                    "{} keeps its settings in its own window, not here",
                    h.name
                )));
            }
            let spec = stock(a, &kind)?;
            let (p, got, v) = setting(a, spec, 1)?;
            ws.project_mut()
                .set_instrument_param(t, p.id, f64::from(got))?;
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
        name: "instrument.bypass",
        aliases: &[],
        usage: "instrument.bypass <instrument track> [on|off]",
        summary: "Bypass the instrument (silent) or bring it back; with no on/off, flip it.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let (t, path) = track(&*ws, a)?;
            let now = ws
                .project()
                .snapshot()
                .find(t)
                .and_then(|n| n.instrument.as_ref().map(|i| i.bypass))
                .ok_or_else(|| a.wrong(format!("\"{path}\" has no instrument")))?;
            let on = switch(a, 1, now)?;
            ws.project_mut().set_instrument_bypass(t, on)?;
            Ok(Outcome::changed(format!(
                "\"{path}\" instrument {}",
                if on { "bypassed" } else { "playing" }
            )))
        },
    },
    CommandSpec {
        name: "instruments",
        aliases: &["instrument.list"],
        usage: "instruments",
        summary: "List the stock instruments.",
        positional: (0, 0),
        flags: &[],
        run: |_, _, _| {
            let lines: Vec<String> = INSTRUMENTS
                .iter()
                .map(|s| format!("{} ({}): {}", s.kind, s.name, s.summary))
                .collect();
            Ok(Outcome::said(lines.join("\n")))
        },
    },
];
