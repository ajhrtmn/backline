//! Getting ready to record: meter and key of the song, the metronome,
//! count-in, and arming tracks. (Pressing record itself is the engine's job:
//! the app records into armed tracks and brings each take in with
//! `ProjectBundle::add_recording`.)

use crate::lookup::{node, path_of};
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::Outcome;
use bl_model::{ClickMode, Key, Meter};

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "song.meter",
        aliases: &["meter", "song.timesig"],
        usage: "song.meter <beats/unit, e.g. 4/4 or 6/8>",
        summary: "Set the meter the song starts in; meter.add changes it further on.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let m: Meter = a.at(0).parse()?;
            ws.project_mut().set_meter(m)?;
            Ok(Outcome::changed(format!("meter {m}")))
        },
    },
    CommandSpec {
        name: "song.key",
        aliases: &["key"],
        usage: "song.key <key, e.g. E minor, Bb, F#m | none>",
        summary: "Set the song's key (used by previews that follow the song), or clear it.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            // "E minor" may arrive as one word or two.
            let text = match a.get(1) {
                Some(second) => format!("{} {second}", a.at(0)),
                None => a.at(0).to_string(),
            };
            if matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "none" | "clear" | "-"
            ) {
                ws.project_mut().set_key(None)?;
                return Ok(Outcome::changed("no key set"));
            }
            let k: Key = text.parse()?;
            ws.project_mut().set_key(Some(k))?;
            Ok(Outcome::changed(format!("key {k}")))
        },
    },
    CommandSpec {
        name: "click",
        aliases: &["metronome"],
        usage: "click <off | recording | always>",
        summary: "When the metronome plays: never, while recording, or always.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let mode = ClickMode::parse(a.at(0)).ok_or_else(|| {
                a.wrong(format!("say off, recording or always, not \"{}\"", a.at(0)))
            })?;
            ws.project_mut().set_click(mode)?;
            Ok(Outcome::changed(match mode {
                ClickMode::Off => "click off".to_string(),
                ClickMode::Recording => "click while recording".to_string(),
                ClickMode::Always => "click always on".to_string(),
            }))
        },
    },
    CommandSpec {
        name: "click.level",
        aliases: &["metronome.level"],
        usage: "click.level <dB, -60 to +6>",
        summary: "Set how loud the metronome is.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let db = a.number(0, "the click level")?;
            ws.project_mut().set_click_level(db)?;
            let now = ws.project().settings().click_level_db;
            Ok(Outcome::changed(format!("click level {now:+.1} dB")))
        },
    },
    CommandSpec {
        name: "countin",
        aliases: &["count-in", "count.in"],
        usage: "countin <bars, 0 to 2>",
        summary: "How many bars of click before recording starts (0 = none).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let n = a.number(0, "the count-in")?;
            if n.fract() != 0.0 || !(0.0..=255.0).contains(&n) {
                return Err(a.wrong(format!(
                    "count-in is a whole number of bars, not {}",
                    a.at(0)
                )));
            }
            ws.project_mut().set_count_in(n as u8)?;
            Ok(Outcome::changed(match n as u8 {
                0 => "no count-in".to_string(),
                1 => "count in 1 bar".to_string(),
                b => format!("count in {b} bars"),
            }))
        },
    },
    CommandSpec {
        name: "arm",
        aliases: &["track.arm", "rec.arm"],
        usage: "arm <track> [on|off]",
        summary: "Arm a track to record; with no on/off it flips.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, n.armed)?;
            ws.project_mut().set_armed(n.id, on)?;
            let state = if on { "armed" } else { "disarmed" };
            Ok(Outcome::changed(format!(
                "\"{}\" {state}",
                path_of(&s, n.id)
            )))
        },
    },
    CommandSpec {
        name: "monitor",
        aliases: &["track.monitor", "input.monitor"],
        usage: "monitor <track|stack> [on|off]",
        summary: "Whether you hear a track through Backline while it records; a stack's switch is for every track in it. Off when you listen through the interface itself. The recording is the same either way. With no on/off it flips.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let on = switch(a, 1, n.monitor)?;
            ws.project_mut().set_monitor(n.id, on)?;
            let path = path_of(&s, n.id);
            let now = ws.project().snapshot();
            Ok(Outcome::changed(match (on, n.kind.is_scope()) {
                (true, true) => format!("the tracks in \"{path}\" are heard while they record"),
                (false, true) => format!("the tracks in \"{path}\" aren't heard while they record"),
                (false, false) => format!("\"{path}\" isn't heard while it records"),
                (true, false) if now.monitored(&[n.id]) == [true] => {
                    format!("\"{path}\" is heard while it records")
                }
                (true, false) => format!(
                    "\"{path}\" is on, but its stack's monitor switch is off, so it isn't heard yet"
                ),
            }))
        },
    },
];
