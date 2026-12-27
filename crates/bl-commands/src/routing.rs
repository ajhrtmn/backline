//! Routing commands: a track's input, its output and its sends, as one click
//! each in the inspector (Logic-style). The audio follows them with the mixer (M3).

use crate::args::parse_number;
use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_model::{Input, Output};

fn level(a: &Args, i: usize) -> Result<f64> {
    match a.get(i) {
        None => Ok(0.0),
        Some(s) => parse_number(s.trim_end_matches("dB").trim_end_matches("db"))
            .filter(|v| v.is_finite())
            .ok_or_else(|| a.wrong(format!("a send level is in dB, like -12, not \"{s}\""))),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "track.input",
        aliases: &["input"],
        usage: "track.input <track> <none | 3 | 1-2 | midi>",
        summary: "Choose where a track listens: one input, a stereo pair, MIDI (instrument tracks), or none.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let i = Input::parse(a.at(1)).ok_or_else(|| {
                a.wrong(format!(
                    "an input is none, midi, a channel like 3, or a pair like 1-2, not \"{}\"",
                    a.at(1)
                ))
            })?;
            ws.project_mut().set_input(n.id, i)?;
            Ok(Outcome::changed(format!(
                "\"{}\" listens to {i}",
                path_of(&s, n.id)
            )))
        },
    },
    CommandSpec {
        name: "track.output",
        aliases: &["output"],
        usage: "track.output <track> <main | bus>",
        summary:
            "Send a track or stack to the main output or to a bus (a summing stack or aux track).",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let (out, name) = if a.at(1).eq_ignore_ascii_case("main") {
                (Output::Main, "Main".to_string())
            } else {
                let b = node(&s, a.at(1))?;
                (Output::Bus(b.id), path_of(&s, b.id))
            };
            ws.project_mut().set_output(n.id, out)?;
            Ok(Outcome::changed(format!(
                "\"{}\" goes to {name}",
                path_of(&s, n.id)
            )))
        },
    },
    CommandSpec {
        name: "send.set",
        aliases: &["send", "send.add"],
        usage: "send.set <track> <bus> [level dB] [--pre]",
        summary:
            "Send a track to a bus (an aux track or summing stack), or change that send's level.",
        positional: (2, 3),
        flags: &[("pre", false)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let b = node(&s, a.at(1))?;
            let db = level(a, 2)?;
            let pre = a.has("pre");
            ws.project_mut().set_send(n.id, b.id, db, pre)?;
            Ok(Outcome::changed(format!(
                "\"{}\" sends to \"{}\" at {db:.1} dB{}",
                path_of(&s, n.id),
                path_of(&s, b.id),
                if pre { ", before the fader" } else { "" }
            )))
        },
    },
    CommandSpec {
        name: "send.on",
        aliases: &["send.switch"],
        usage: "send.on <track> <bus> [on|off]",
        summary: "Switch a send off, or on again; its level and its automation wait. With no on/off it flips.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let b = node(&s, a.at(1))?;
            let now = n.sends.iter().any(|s| s.to == b.id && s.on);
            let on = crate::mixer::switch(a, 2, now)?;
            ws.project_mut().set_send_on(n.id, b.id, on)?;
            Ok(Outcome::changed(format!(
                "\"{}\"'s send to \"{}\" is {}",
                path_of(&s, n.id),
                path_of(&s, b.id),
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "send.remove",
        aliases: &["unsend"],
        usage: "send.remove <track> <bus>",
        summary: "Take away a track's send to a bus.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let b = node(&s, a.at(1))?;
            ws.project_mut().remove_send(n.id, b.id)?;
            Ok(Outcome::changed(format!(
                "\"{}\" no longer sends to \"{}\"",
                path_of(&s, n.id),
                path_of(&s, b.id)
            )))
        },
    },
];
