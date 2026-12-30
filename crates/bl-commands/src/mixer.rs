//! Levels, pan, mute and solo.

use crate::args::parse_number;
use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_model::limits;

/// "on", "off", or nothing to flip it.
pub(crate) fn switch(a: &Args, i: usize, current: bool) -> Result<bool> {
    match a.get(i).map(str::to_ascii_lowercase).as_deref() {
        None => Ok(!current),
        Some("on" | "yes" | "true" | "1") => Ok(true),
        Some("off" | "no" | "false" | "0") => Ok(false),
        Some(other) => Err(a.wrong(format!("say on or off, not \"{other}\""))),
    }
}

/// Pan as people write it: -1..1, or L30 / R30 / C (percent).
fn pan(s: &str) -> Option<f64> {
    let u = s.trim().to_ascii_uppercase();
    let v = if u == "C" || u == "CENTER" || u == "CENTRE" {
        0.0
    } else if let Some(p) = u.strip_prefix('L') {
        -parse_number(p)? / 100.0
    } else if let Some(p) = u.strip_prefix('R') {
        parse_number(p)? / 100.0
    } else {
        parse_number(&u)?
    };
    (-1.0..=1.0).contains(&v).then_some(v)
}

fn describe_pan(v: f64) -> String {
    match (v * 100.0).round() as i64 {
        0 => "centre".into(),
        p if p < 0 => format!("L{}", -p),
        p => format!("R{p}"),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "fader.set",
        aliases: &["fader", "level"],
        usage: "fader.set <track> <dB>",
        summary: "Set a fader in dB (-144 to +12; \"-inf\" for silence).",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let db = if a.at(1).eq_ignore_ascii_case("-inf") {
                limits::FADER_MIN_DB
            } else {
                a.number(1, "the level")?
            };
            ws.project_mut().set_fader_db(n.id, db)?;
            let got = limits::fader_db(db);
            let note = if got != db {
                " (as far as it goes)"
            } else {
                ""
            };
            Ok(Outcome::changed(format!(
                "\"{}\" fader {got:+.1} dB{note}",
                path_of(&s, n.id)
            )))
        },
    },
    CommandSpec {
        name: "pan.set",
        aliases: &["pan"],
        usage: "pan.set <track> <-1..1 | L50 | R50 | C>",
        summary: "Pan a track: -1 is hard left, 1 hard right; L30 and R30 are percent.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let v = pan(a.at(1)).ok_or_else(|| {
                a.wrong(format!(
                    "pan should be -1 to 1, or L/R with a percent, not \"{}\"",
                    a.at(1)
                ))
            })?;
            ws.project_mut().set_pan(n.id, v)?;
            Ok(Outcome::changed(format!(
                "\"{}\" panned {}",
                path_of(&s, n.id),
                describe_pan(v)
            )))
        },
    },
    CommandSpec {
        name: "mute",
        aliases: &["track.mute"],
        usage: "mute <track> [on|off]",
        summary: "Mute or unmute a track; with no on/off it flips.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, n.mute)?;
            ws.project_mut().set_mute(n.id, on)?;
            let state = if on { "muted" } else { "unmuted" };
            Ok(Outcome::changed(format!(
                "\"{}\" {state}",
                path_of(&s, n.id)
            )))
        },
    },
    CommandSpec {
        name: "track.meter",
        aliases: &["meter.point", "meterpoint"],
        usage: "track.meter <track> [pre|post]",
        summary: "Read a track's or stack's meter before its fader (pre) or after it (post, the default). With neither it flips. Changes no sound; not an undo step.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let pre = match a.at(1).trim().to_ascii_lowercase().as_str() {
                "" => !n.meter_pre,
                "pre" | "pre-fader" | "prefader" => true,
                "post" | "post-fader" | "postfader" => false,
                w => return Err(a.wrong(format!("say pre or post, not \"{w}\""))),
            };
            ws.project_mut().set_meter_pre(n.id, pre)?;
            Ok(Outcome::changed(format!(
                "\"{}\" meters {}",
                path_of(&s, n.id),
                if pre { "before the fader" } else { "after the fader" }
            )))
        },
    },
    CommandSpec {
        name: "track.active",
        aliases: &["track.on", "active"],
        usage: "track.active <track> [on|off]",
        summary: "Turn a track or stack on or off: off keeps its clips, routing and inserts but loads nothing and costs no CPU; a stack turns off everything in it. With no on/off it flips.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, n.active)?;
            ws.project_mut().set_active(n.id, on)?;
            let scope = if n.children.is_empty() { "" } else { " (and everything in it)" };
            Ok(Outcome::changed(format!(
                "\"{}\" {}{scope}",
                path_of(&s, n.id),
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "track.unfreeze",
        aliases: &["unfreeze"],
        usage: "track.unfreeze <track or stack>",
        summary: "Play a frozen track or stack live again (its plugins and clips as they are), and whatever is frozen inside it; the frozen files stay in the folder. track.freeze makes them.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let frozen = crate::printing::frozen_in(n);
            if frozen.is_empty() {
                return Err(a.wrong(format!("\"{}\" isn't frozen", path_of(&s, n.id))));
            }
            ws.project_mut().together(|p| frozen.iter().try_for_each(|id| p.set_frozen(*id, None)))?;
            Ok(Outcome::changed(format!("\"{}\" plays live again", path_of(&s, n.id))))
        },
    },
    CommandSpec {
        name: "track.hide",
        aliases: &["hide"],
        usage: "track.hide <track or stack> [on|off]",
        summary: "Leave a track or stack out of the window, or (off) bring it back. It sounds as it did; what's selected across it doesn't touch it. tracks.hidden shows all that are hidden.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let hide = a.get(1).is_none() || switch(a, 1, false)?;
            ws.project_mut().set_hidden(n.id, hide)?;
            let now = if hide { "is hidden: tracks.hidden shows it" } else { "shows again" };
            Ok(Outcome::changed(format!("\"{}\" {now}", path_of(&s, n.id))))
        },
    },
    CommandSpec {
        name: "mono",
        aliases: &["track.mono"],
        usage: "mono <track> [on|off]",
        summary: "Sum a track or stack to mono, or back to stereo; with no on/off it flips.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, n.mono)?;
            ws.project_mut().set_mono(n.id, on)?;
            Ok(Outcome::changed(format!(
                "\"{}\" {}",
                path_of(&s, n.id),
                if on { "mono" } else { "stereo" }
            )))
        },
    },
    CommandSpec {
        name: "master.fader",
        aliases: &["master.level"],
        usage: "master.fader <dB>",
        summary: "Set the master fader in dB (-144 to +12; \"-inf\" for silence).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let db = if a.at(0).eq_ignore_ascii_case("-inf") {
                limits::FADER_MIN_DB
            } else {
                a.number(0, "the level")?
            };
            ws.project_mut().set_master_fader_db(db)?;
            let got = ws.project().settings().master_fader_db;
            Ok(Outcome::changed(format!("master fader {got:+.1} dB")))
        },
    },
    CommandSpec {
        name: "master.mono",
        aliases: &["monocheck"],
        usage: "master.mono [on|off]",
        summary:
            "Sum the master bus to mono to check how the mix holds up; with no on/off it flips.",
        positional: (0, 1),
        flags: &[],
        run: |ws, a, _| {
            let on = switch(a, 0, ws.project().settings().master_mono)?;
            ws.project_mut().set_master_mono(on)?;
            Ok(Outcome::changed(if on {
                "master in mono"
            } else {
                "master in stereo"
            }))
        },
    },
    CommandSpec {
        name: "solo",
        aliases: &["track.solo"],
        usage: "solo <track> [on|off]",
        summary: "Solo or unsolo a track; with no on/off it flips.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, n.solo)?;
            ws.project_mut().set_solo(n.id, on)?;
            let state = if on { "soloed" } else { "unsoloed" };
            Ok(Outcome::changed(format!(
                "\"{}\" {state}",
                path_of(&s, n.id)
            )))
        },
    },
    CommandSpec {
        name: "solo.off",
        aliases: &["solo.clear", "unsolo"],
        usage: "solo.off",
        summary: "Turn every solo off, in one step.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let s = ws.project().snapshot();
            let on: Vec<_> = (s.walk().iter())
                .filter(|(_, n)| n.solo)
                .map(|(_, n)| n.id)
                .collect();
            if on.is_empty() {
                return Ok(Outcome::said("nothing is soloed"));
            }
            ws.project_mut()
                .together(|p| on.iter().try_for_each(|id| p.set_solo(*id, false)))?;
            Ok(Outcome::changed(match on.len() {
                1 => "1 solo off".to_owned(),
                n => format!("{n} solos off"),
            }))
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_words() {
        assert_eq!(pan("C"), Some(0.0));
        assert_eq!(pan("L30"), Some(-0.3));
        assert_eq!(pan("r100"), Some(1.0));
        assert_eq!(pan("-0.5"), Some(-0.5));
        for bad in ["L101", "2", "nan", "X", "", "R"] {
            assert_eq!(pan(bad), None, "{bad}");
        }
        assert_eq!(describe_pan(-0.3), "L30");
    }
}
