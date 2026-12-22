//! MIDI clips and their notes (M4): make an empty MIDI clip, and add,
//! change, remove and list its notes. These are what the piano roll, step
//! input, musical typing and capture recording run, so each is one undo
//! step and logged like any other command.
//!
//! Pitches take a note number (60) or a name (C4 = middle C, Eb3, F#5).
//! Times inside a clip are in beats (quarter notes) from the clip's start:
//! `0`, `1.5`, `3/4`; or ticks with a `t` (`960t` is one beat).

use crate::edit::{clip, position};
use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::time::format_position;
use crate::{Args, Outcome, Result};
use bl_model::{
    parse_pitch, pitch_name, ticks_per_sample, Clip, ClipId, Edge, NodeKind, Note, NoteId,
    MAX_TICK, TICKS_PER_QUARTER,
};

/// Ticks from a beat count ("1.5", "3/4") or ticks ("480t").
pub(crate) fn parse_ticks(s: &str) -> Option<i64> {
    let s = s.trim();
    let ticks = if let Some(t) = s.strip_suffix('t') {
        t.parse::<i64>().ok()?
    } else if let Some((n, d)) = s.split_once('/') {
        let (n, d) = (crate::args::parse_number(n)?, crate::args::parse_number(d)?);
        if d <= 0.0 {
            return None;
        }
        (n / d * TICKS_PER_QUARTER as f64).round() as i64
    } else {
        let b = crate::args::parse_number(s)?;
        if !b.is_finite() || b.abs() > MAX_TICK as f64 {
            return None;
        }
        (b * TICKS_PER_QUARTER as f64).round() as i64
    };
    (0..=MAX_TICK).contains(&ticks).then_some(ticks)
}

fn ticks(a: &Args, i: usize, what: &str) -> Result<i64> {
    parse_ticks(a.at(i)).ok_or_else(|| {
        a.wrong(format!(
            "{what} is in beats (1.5, 3/4) or ticks (480t), not \"{}\"",
            a.at(i)
        ))
    })
}

fn pitch(a: &Args, s: &str) -> Result<u8> {
    parse_pitch(s).ok_or_else(|| {
        a.wrong(format!(
            "\"{s}\" isn't a pitch: use a note number (0–127) or a name like C4 or F#3"
        ))
    })
}

fn velocity(a: &Args, s: &str) -> Result<u8> {
    match s.trim().parse::<u8>() {
        Ok(v) if (1..=127).contains(&v) => Ok(v),
        _ => Err(a.wrong(format!("velocity is 1 to 127, not \"{s}\""))),
    }
}

/// A MIDI clip by reference: its id and its notes.
pub(crate) fn midi_clip(
    ws: &dyn crate::Workspace,
    a: &Args,
    what: &str,
) -> Result<(ClipId, Vec<Note>)> {
    let s = ws.project().snapshot();
    let (track, c) = clip(&s, what)?;
    match s.find(track).map(|n| n.kind) {
        Some(NodeKind::InstrumentTrack) => Ok((c.id, c.notes)),
        _ => Err(a.wrong(format!(
            "{} is an audio clip; notes go in MIDI clips on instrument tracks",
            c.id
        ))),
    }
}

/// A note by id, or as `#n`, the nth note from the clip's start.
pub(crate) fn note_by_id<'a>(a: &Args, notes: &'a [Note], id: &str) -> Result<&'a Note> {
    let found = match id.strip_prefix('#') {
        Some(n) => n
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| notes.get(i)),
        None => notes.iter().find(|n| n.id.0 == id),
    };
    found.ok_or_else(|| {
        a.wrong(format!(
            "the clip has no note \"{id}\" (note.list shows them)"
        ))
    })
}

fn describe(n: &Note) -> String {
    format!(
        "{} {} at {} for {} vel {}",
        n.id,
        pitch_name(n.pitch),
        beats(n.start),
        beats(n.length),
        n.velocity
    )
}

/// Ticks as beats for messages: "1.5" or "1.5 (+20t)".
fn beats(t: i64) -> String {
    let q = TICKS_PER_QUARTER;
    let whole = t / q;
    let rest = t % q;
    match rest {
        0 => format!("{whole}"),
        r if (r * 1000) % q == 0 => format!("{}", t as f64 / q as f64),
        r => format!("{whole} +{r}t"),
    }
}

/// Most notes one `clip.capture` writes.
const MAX_CAPTURE_NOTES: usize = bl_edit::capture::MAX_EVENTS;

/// Most pitches one `note.step` writes (step input's chord cap).
const MAX_STEP_NOTES: usize = bl_edit::step::MAX_CHORD;

/// Make a MIDI clip long enough to play up to `end` ticks from its content
/// origin (step input writes past the end as you go).
pub(crate) fn grow(p: &mut bl_model::Project, id: &ClipId, end: i64) -> bl_model::Result<()> {
    let s = p.snapshot();
    let Some(c) = s
        .walk()
        .into_iter()
        .find_map(|(_, n)| n.clips.iter().find(|c| &c.id == id).cloned())
    else {
        return Ok(());
    };
    // A looped clip keeps its loop's length; stretching it would only add repeats.
    if c.is_looped() {
        return Ok(());
    }
    let tps = ticks_per_sample(s.tempo_bpm, s.sample_rate);
    if tps.is_nan() || tps <= 0.0 {
        return Ok(());
    }
    let to = (c.start - c.offset).saturating_add((end as f64 / tps).ceil() as i64);
    if to > c.end() {
        p.trim_clip(id, Edge::End, to)?;
    }
    Ok(())
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "clip.new",
        aliases: &["midiclip"],
        usage: "clip.new <instrument track> <position> <length>",
        summary: "Make an empty MIDI clip on an instrument track, ready for notes.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let t = node(&s, a.at(0))?;
            if t.kind != NodeKind::InstrumentTrack {
                return Err(a.wrong(format!(
                    "\"{}\" isn't an instrument track; MIDI clips go on instrument tracks",
                    path_of(&s, t.id)
                )));
            }
            let (track, rate) = (t.id, s.sample_rate);
            let start = position(a, 1, rate, "the position")?;
            let length = position(a, 2, rate, "the length")?;
            if length <= 0 {
                return Err(a.wrong("a clip needs a length"));
            }
            let id = ws.project_mut().add_clip(
                track,
                &Clip {
                    start,
                    length,
                    ..Default::default()
                },
            )?;
            Ok(Outcome::changed(format!(
                "made MIDI clip {id} on \"{}\" at {}",
                path_of(&s, track),
                format_position(start, rate)
            )))
        },
    },
    CommandSpec {
        name: "note.add",
        aliases: &["note"],
        usage: "note.add <clip> <pitch> <beat> <length> [--vel 1-127]",
        summary: "Add a note to a MIDI clip, e.g. note.add Keys#1 C4 0 1/2 --vel 90.",
        positional: (4, 4),
        flags: &[("vel", true)],
        run: |ws, a, _| {
            let (id, _) = midi_clip(&*ws, a, a.at(0))?;
            let p = crate::scale::snapped(&*ws, pitch(a, a.at(1))?);
            let start = ticks(a, 2, "the beat")?;
            let length = ticks(a, 3, "the length")?;
            let vel = a
                .flag("vel")
                .map(|v| velocity(a, v))
                .transpose()?
                .unwrap_or(100);
            let n = Note::new(p, start, length, vel);
            let ids = ws.project_mut().add_notes(&id, std::slice::from_ref(&n))?;
            let n = Note {
                id: ids.into_iter().next().unwrap_or_default(),
                ..n
            };
            Ok(Outcome::changed(format!("added {}", describe(&n))))
        },
    },
    CommandSpec {
        name: "note.edit",
        aliases: &["noteedit"],
        usage:
            "note.edit <clip> <note|#n> [--pitch P] [--at <beat>] [--length <beats>] [--vel 1-127]",
        summary: "Change one note's pitch, start, length or velocity.",
        positional: (2, 2),
        flags: &[
            ("pitch", true),
            ("at", true),
            ("length", true),
            ("vel", true),
        ],
        run: |ws, a, _| {
            let (id, notes) = midi_clip(&*ws, a, a.at(0))?;
            let mut n = note_by_id(a, &notes, a.at(1))?.clone();
            if let Some(p) = a.flag("pitch") {
                n.pitch = crate::scale::snapped(&*ws, pitch(a, p)?);
            }
            if let Some(t) = a.flag("at") {
                n.start = parse_ticks(t).ok_or_else(|| a.wrong(format!("\"{t}\" isn't a beat")))?;
            }
            if let Some(t) = a.flag("length") {
                n.length =
                    parse_ticks(t).ok_or_else(|| a.wrong(format!("\"{t}\" isn't a length")))?;
            }
            if let Some(v) = a.flag("vel") {
                n.velocity = velocity(a, v)?;
            }
            ws.project_mut().edit_notes(&id, std::slice::from_ref(&n))?;
            Ok(Outcome::changed(format!("now {}", describe(&n))))
        },
    },
    CommandSpec {
        name: "note.remove",
        aliases: &["noterm"],
        usage: "note.remove <clip> <note|#n>[,<note|#n>...]",
        summary: "Remove notes from a MIDI clip by id (note.list shows them).",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let (id, notes) = midi_clip(&*ws, a, a.at(0))?;
            let mut ids = Vec::new();
            for w in a
                .at(1)
                .split(',')
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .take(4096)
            {
                ids.push(note_by_id(a, &notes, w)?.id.clone());
            }
            if ids.is_empty() {
                return Err(a.wrong("name at least one note"));
            }
            let gone = ws.project_mut().remove_notes(&id, &ids)?;
            Ok(Outcome::changed(format!(
                "removed {gone} note{}",
                if gone == 1 { "" } else { "s" }
            )))
        },
    },
    CommandSpec {
        name: "note.step",
        aliases: &["step"],
        usage: "note.step <clip> <beat> <length> <pitch[,pitch...]|tie> [--vel 1-127]",
        summary: "Step input: write a chord at a beat, or tie the notes that end there one step longer; the clip grows to fit.",
        positional: (4, 4),
        flags: &[("vel", true)],
        run: |ws, a, _| {
            let (id, notes) = midi_clip(&*ws, a, a.at(0))?;
            let at = ticks(a, 1, "the beat")?;
            let length = ticks(a, 2, "the length")?;
            if length < 1 {
                return Err(a.wrong("a step needs a length"));
            }
            let end = at
                .checked_add(length)
                .filter(|e| *e <= MAX_TICK)
                .ok_or_else(|| a.wrong("that step runs past the longest clip"))?;
            let msg = if a.at(3).eq_ignore_ascii_case("tie") {
                let tied: Vec<Note> = notes
                    .iter()
                    .filter(|n| n.end() == at)
                    .map(|n| Note {
                        length: n.length + length,
                        ..n.clone()
                    })
                    .collect();
                if tied.is_empty() {
                    return Err(a.wrong(format!(
                        "no note ends at beat {} to tie",
                        beats(at)
                    )));
                }
                ws.project_mut().together(|p| {
                    p.edit_notes(&id, &tied)?;
                    grow(p, &id, end)
                })?;
                format!(
                    "tied {} note{} on to beat {}",
                    tied.len(),
                    if tied.len() == 1 { "" } else { "s" },
                    beats(end)
                )
            } else {
                let vel = a
                    .flag("vel")
                    .map(|v| velocity(a, v))
                    .transpose()?
                    .unwrap_or(100);
                let mut ps: Vec<u8> = Vec::new();
                for w in a.at(3).split(',').map(str::trim).filter(|w| !w.is_empty()) {
                    let p = crate::scale::snapped(&*ws, pitch(a, w)?);
                    if !ps.contains(&p) {
                        if ps.len() == MAX_STEP_NOTES {
                            return Err(a.wrong(format!(
                                "a step holds at most {MAX_STEP_NOTES} notes"
                            )));
                        }
                        ps.push(p);
                    }
                }
                if ps.is_empty() {
                    return Err(a.wrong("name a pitch, a chord (C4,E4,G4) or tie"));
                }
                let new: Vec<Note> = ps
                    .iter()
                    .map(|p| Note::new(*p, at, length, vel))
                    .collect();
                ws.project_mut().together(|p| {
                    p.add_notes(&id, &new)?;
                    grow(p, &id, end)
                })?;
                let names: Vec<String> = ps.iter().map(|p| pitch_name(*p)).collect();
                format!("stepped {} at beat {}", names.join(" "), beats(at))
            };
            Ok(Outcome::changed(msg))
        },
    },
    CommandSpec {
        name: "clip.capture",
        aliases: &[],
        usage: "clip.capture <instrument track> <position> <pitch:start:length:vel,...>",
        summary: "Make a MIDI clip from captured playing (the window's capture button runs this); times in ticks.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let t = node(&s, a.at(0))?;
            if t.kind != NodeKind::InstrumentTrack {
                return Err(a.wrong(format!(
                    "\"{}\" isn't an instrument track",
                    path_of(&s, t.id)
                )));
            }
            let (track, rate) = (t.id, s.sample_rate);
            let start = position(a, 1, rate, "the position")?;
            let mut notes = Vec::new();
            for w in a.at(2).split(',').map(str::trim).filter(|w| !w.is_empty()) {
                if notes.len() == MAX_CAPTURE_NOTES {
                    return Err(a.wrong(format!(
                        "a capture holds at most {MAX_CAPTURE_NOTES} notes"
                    )));
                }
                let f: Vec<&str> = w.split(':').collect();
                let n = match f.as_slice() {
                    [p, st, l, v] => (|| {
                        let start = st.parse::<i64>().ok().filter(|t| (0..MAX_TICK).contains(t))?;
                        Some(Note::new(
                            p.parse::<u8>().ok().filter(|p| *p <= 127)?,
                            start,
                            l.parse::<i64>()
                                .ok()
                                .filter(|t| (1..=MAX_TICK - start).contains(t))?,
                            v.parse::<u8>().ok().filter(|v| (1..=127).contains(v))?,
                        ))
                    })(),
                    _ => None,
                };
                let n = n.ok_or_else(|| {
                    a.wrong(format!("\"{w}\" isn't pitch:start:length:velocity"))
                })?;
                let n = Note {
                    pitch: crate::scale::snapped(&*ws, n.pitch),
                    ..n
                };
                notes.push(n);
            }
            if notes.is_empty() {
                return Err(a.wrong("nothing was captured"));
            }
            let end = notes.iter().map(Note::end).max().unwrap_or(1);
            let tps = ticks_per_sample(s.tempo_bpm, rate);
            let one = if tps > 0.0 { (1.0 / tps).ceil() as i64 } else { 1 };
            let count = notes.len();
            let id = ws.project_mut().together(|p| {
                let id = p.add_clip(
                    track,
                    &Clip {
                        start,
                        length: one.max(1),
                        ..Default::default()
                    },
                )?;
                p.add_notes(&id, &notes)?;
                grow(p, &id, end)?;
                Ok(id)
            })?;
            Ok(Outcome::changed(format!(
                "captured {count} note{} into {id} on \"{}\" at {}",
                if count == 1 { "" } else { "s" },
                path_of(&s, track),
                format_position(start, rate)
            )))
        },
    },
    CommandSpec {
        name: "note.list",
        aliases: &["notes"],
        usage: "note.list <clip>",
        summary: "List a MIDI clip's notes with their ids, pitches, beats and velocities.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let (_, notes) = midi_clip(&*ws, a, a.at(0))?;
            if notes.is_empty() {
                return Ok(Outcome::said("no notes".to_string()));
            }
            let lines: Vec<String> = notes.iter().take(1000).map(describe).collect();
            let more = notes.len().saturating_sub(lines.len());
            let mut out = lines.join("\n");
            if more > 0 {
                out += &format!("\n… and {more} more");
            }
            Ok(Outcome::said(out))
        },
    },
];

/// For tests and the fuzzer: every note id in a clip.
pub fn note_ids(snap: &bl_model::ProjectSnapshot, clip: &ClipId) -> Vec<NoteId> {
    snap.walk()
        .into_iter()
        .flat_map(|(_, n)| n.clips.iter())
        .filter(|c| &c.id == clip)
        .flat_map(|c| c.notes.iter().map(|n| n.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_and_ticks_parse() {
        assert_eq!(parse_ticks("1.5"), Some(1440));
        assert_eq!(parse_ticks("3/4"), Some(720));
        assert_eq!(parse_ticks("480t"), Some(480));
        for bad in [
            "-1",
            "1/0",
            "x",
            "",
            "nan",
            "1e300",
            "-5t",
            "99999999999999t",
        ] {
            assert_eq!(parse_ticks(bad), None, "{bad}");
        }
    }

    #[test]
    fn ticks_read_back_as_beats() {
        assert_eq!(beats(1440), "1.5");
        assert_eq!(beats(960), "1");
        assert_eq!(beats(970), "1 +10t");
    }
}
