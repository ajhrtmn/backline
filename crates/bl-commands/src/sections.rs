//! The song's sections (M6 piece 10): marked, named and coloured, and moved,
//! copied, put in and deleted with everything in them.
//!
//! A section is named by its name, or as `#n`, the nth one in the song. A
//! place is a bar ("17"), a bar and beat ("17.3"), a time ("1:02.5",
//! "2.5s") or a tick ("65280t"); an end is where what comes after starts, so
//! `section.add Verse 1 9` is bars 1 to 8.

use crate::edit::{clip_colour, colour_name};
use crate::lookup::path_of;
use crate::registry::CommandSpec;
use crate::time::song_place;
use crate::{Args, Outcome, Result};
use bl_edit::sections;
use bl_edit::{Division, Grid};
use bl_model::{
    quarters, NodeId, ProjectSnapshot, Section, SectionEdit, SectionId, TempoMap, MAX_TICK,
    TICKS_PER_QUARTER,
};
use std::sync::Arc;

/// "17", "17.3", or "17.3 +240t" between beats.
pub(crate) fn place(map: &TempoMap, tick: i64) -> String {
    let b = map.bar_beat(quarters(tick));
    let beat = f64::from(TICKS_PER_QUARTER as i32) * map.meter_of_bar(b.bar).beat_quarters();
    match ((b.part * beat).round() as i64, b.beat) {
        (0, 1) => b.bar.to_string(),
        (0, beat) => format!("{}.{beat}", b.bar),
        (t, beat) => format!("{}.{beat} +{t}t", b.bar),
    }
}

/// "bars 1 to 8", or from place to place for one that isn't whole bars.
pub(crate) fn said(map: &TempoMap, from: i64, to: i64) -> String {
    let (a, b) = (place(map, from), place(map, to));
    match (a.parse::<i64>(), b.parse::<i64>()) {
        (Ok(a), Ok(b)) if b == a + 1 => format!("bar {a}"),
        (Ok(a), Ok(b)) => format!("bars {a} to {}", b - 1),
        _ => format!("{a} to {b}"),
    }
}

/// A place in the song, in ticks.
pub(crate) fn tick(a: &Args, text: &str, map: &Arc<TempoMap>) -> Result<i64> {
    let text = text.trim();
    let whole = |t: &str| t.parse::<i64>().ok().filter(|n| *n >= 0);
    let in_ticks = |q: f64| (q * TICKS_PER_QUARTER as f64).round() as i64;
    let grid = Grid::new(Division::Quarter, map.clone());
    let at = if let Some(t) = text.strip_suffix('t') {
        whole(t)
    } else if let Some(bar) = whole(text) {
        (1..=bl_model::MAX_METER_BAR)
            .contains(&bar)
            .then(|| in_ticks(map.bar_quarter(bar)))
    } else {
        song_place(text, &grid).map(|at| {
            let exact = grid.bar_beat_quarter(text);
            in_ticks(exact.unwrap_or_else(|| map.quarter(at as f64)))
        })
    };
    at.filter(|t| (0..=MAX_TICK).contains(t)).ok_or_else(|| {
        a.wrong(format!(
            "a place looks like 17 (a bar), 17.3 (bar and beat), 1:02.5 or 2.5s, not \"{text}\""
        ))
    })
}

/// Which of the song's sections is meant, and the how manieth it is.
pub(crate) fn section<'a>(
    a: &Args,
    text: &str,
    all: &'a [Section],
) -> Result<(usize, &'a Section)> {
    let text = text.trim();
    let nth = text.strip_prefix('#').and_then(|n| n.parse::<usize>().ok());
    if let Some(n) = nth.and_then(|n| n.checked_sub(1)) {
        if let Some(s) = all.get(n) {
            return Ok((n, s));
        }
    }
    if let Some(n) = all.iter().position(|s| s.id.0 == text) {
        return Ok((n, &all[n]));
    }
    let named = |s: &Section| s.name.trim().to_lowercase() == text.to_lowercase();
    let found: Vec<usize> = (0..all.len()).filter(|i| named(&all[*i])).collect();
    match found[..] {
        [n] => Ok((n, &all[n])),
        [] if all.is_empty() => {
            Err(a.wrong("this song has no sections yet: section.add Verse 1 9 makes one"))
        }
        [] => Err(a.wrong(format!(
            "there's no section \"{text}\" (section.list shows them)"
        ))),
        ref many => {
            let some = many.iter().take(20).map(|n| format!("#{}", n + 1));
            let some = some.collect::<Vec<_>>().join(", ");
            Err(a.wrong(format!(
                "more than one section is called \"{text}\": say which, {some}"
            )))
        }
    }
}

/// What to say about freezes that no longer fit.
pub(crate) fn live(s: &ProjectSnapshot, thawed: &[NodeId]) -> String {
    match *thawed {
        [] => String::new(),
        [one] => format!(
            "; \"{}\" was frozen as it was before and plays live now (track.freeze freezes it again)",
            path_of(s, one)
        ),
        ref many => format!(
            "; {} frozen tracks play live now (track.freeze freezes them again)",
            many.len()
        ),
    }
}

/// Where a section is after a change.
pub(crate) fn now(s: &ProjectSnapshot, id: Option<&SectionId>) -> String {
    let found = s.sections.iter().find(|x| Some(&x.id) == id);
    found.map_or_else(String::new, |x| said(&s.tempo, x.from, x.to))
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "section.list",
        aliases: &["sections"],
        usage: "section.list",
        summary: "List the song's sections: where each is, its name and colour.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let s = ws.project().snapshot();
            let one = |(n, x): (usize, &Section)| {
                let place = said(&s.tempo, x.from, x.to);
                let colour = match x.colour {
                    0 => String::new(),
                    c => format!(", {}", colour_name(c)),
                };
                format!("#{} \"{}\" {place}{colour}", n + 1, x.name)
            };
            let all: Vec<String> = s.sections.iter().enumerate().map(one).collect();
            Ok(Outcome::said(match all.is_empty() {
                true => "no sections yet: section.add Verse 1 9 makes one".into(),
                false => all.join("\n"),
            }))
        },
    },
    CommandSpec {
        name: "section.add",
        aliases: &[],
        usage: "section.add <name> <from> <to> [--colour <colour>]",
        summary: "Mark a stretch of the song as a section, e.g. section.add Verse 1 9 for bars 1 to 8 (the end is where the next part starts). Nothing in it changes.",
        positional: (3, 3),
        flags: &[("colour", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (from, to) = (tick(a, a.at(1), &s.tempo)?, tick(a, a.at(2), &s.tempo)?);
            let colour = match a.flag("colour") {
                Some(c) => clip_colour(a, c)?,
                None => sections::next_colour(&s.sections, a.at(0)),
            };
            ws.project_mut().add_section(from, to, a.at(0), colour)?;
            Ok(Outcome::changed(format!("\"{}\": {}", a.at(0), said(&s.tempo, from, to))))
        },
    },
    CommandSpec {
        name: "section.rename",
        aliases: &["section.name"],
        usage: "section.rename <section> <name>",
        summary: "Name a section. Sections are named by what they're called, or as #n, the nth in the song.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let all = ws.project().sections();
            let (_, x) = section(a, a.at(0), &all)?;
            let edit = SectionEdit { name: Some(a.at(1).into()), ..Default::default() };
            ws.project_mut().edit_section(&x.id, &edit)?;
            Ok(Outcome::changed(format!("\"{}\" is now \"{}\"", x.name, a.at(1))))
        },
    },
    CommandSpec {
        name: "section.colour",
        aliases: &["section.color"],
        usage: "section.colour <section> <none|amber|blue|yellow|green|violet|red|1-6>",
        summary: "Colour a section.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let all = ws.project().sections();
            let (_, x) = section(a, a.at(0), &all)?;
            let none = a.at(1).trim().eq_ignore_ascii_case("none");
            let colour = if none { 0 } else { clip_colour(a, a.at(1))? };
            let edit = SectionEdit { colour: Some(colour), ..Default::default() };
            ws.project_mut().edit_section(&x.id, &edit)?;
            let is = if colour == 0 { "without a colour" } else { colour_name(colour) };
            Ok(Outcome::changed(format!("\"{}\" is {is}", x.name)))
        },
    },
    CommandSpec {
        name: "section.resize",
        aliases: &[],
        usage: "section.resize <section> <from> <to>",
        summary: "Change where a section's marking starts and ends. What plays there stays; section.move takes it along.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let map = ws.project().tempo_map();
            let all = ws.project().sections();
            let (_, x) = section(a, a.at(0), &all)?;
            let (from, to) = (tick(a, a.at(1), &map)?, tick(a, a.at(2), &map)?);
            let edit = SectionEdit { place: Some((from, to)), ..Default::default() };
            ws.project_mut().edit_section(&x.id, &edit)?;
            Ok(Outcome::changed(format!("\"{}\": {}", x.name, said(&map, from, to))))
        },
    },
    CommandSpec {
        name: "section.remove",
        aliases: &[],
        usage: "section.remove <section>",
        summary: "Take a section's marking away. What plays there stays; section.delete takes that out too.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let all = ws.project().sections();
            let (_, x) = section(a, a.at(0), &all)?;
            ws.project_mut().remove_section(&x.id)?;
            Ok(Outcome::changed(format!("\"{}\" is no longer marked; what plays there stayed", x.name)))
        },
    },
    CommandSpec {
        name: "section.move",
        aliases: &[],
        usage: "section.move <section> [<place>] [--before <section>] [--after <section>]",
        summary: "Move a section with everything in it, on every track (hidden ones too): clips, takes, automation, tempo and meter changes. It goes in front of what's at that place, or before or after another section, and the gap closes. Clips across its edges are cut there, and are whole again when it's moved back.",
        positional: (1, 2),
        flags: &[("before", true), ("after", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (_, x) = section(a, a.at(0), &s.sections)?;
            let to = match (a.get(1), a.flag("before"), a.flag("after")) {
                (Some(t), None, None) => tick(a, t, &s.tempo)?,
                (None, Some(o), None) => section(a, o, &s.sections)?.1.from,
                (None, None, Some(o)) => section(a, o, &s.sections)?.1.to,
                _ => return Err(a.wrong("say one place: a bar, --before or --after")),
            };
            let done = sections::move_section(ws.project_mut(), &x.id, to)?;
            if done.still {
                return Ok(Outcome::said(format!("\"{}\" is there already", x.name)));
            }
            let after = ws.project().snapshot();
            let at = now(&after, Some(&x.id));
            Ok(Outcome::changed(format!("moved \"{}\" to {at}{}", x.name, live(&after, &done.thawed))))
        },
    },
    CommandSpec {
        name: "section.duplicate",
        aliases: &["section.copy"],
        usage: "section.duplicate <section>",
        summary: "Put a section in once more right after itself, with everything in it. What comes after moves on.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let all = ws.project().sections();
            let (_, x) = section(a, a.at(0), &all)?;
            let done = sections::duplicate_section(ws.project_mut(), &x.id)?;
            let s = ws.project().snapshot();
            let at = now(&s, done.section.as_ref());
            Ok(Outcome::changed(format!("\"{}\" again: {at}{}", x.name, live(&s, &done.thawed))))
        },
    },
    CommandSpec {
        name: "section.insert",
        aliases: &[],
        usage: "section.insert <name> <place> <bars>",
        summary: "Put in a new section of so many empty bars, e.g. section.insert Bridge 17 8. What's there now moves on.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let map = ws.project().tempo_map();
            let at = tick(a, a.at(1), &map)?;
            let most = bl_model::MAX_METER_BAR;
            let bars = a.at(2).trim().parse::<i64>().ok();
            let bars = bars.filter(|n| (1..=most).contains(n)).ok_or_else(|| {
                a.wrong(format!("how many bars is a whole number from 1, not \"{}\"", a.at(2)))
            })?;
            // As long as the bars before it.
            let meter = map.meter_at(quarters((at - 1).max(0)));
            let bar = (meter.quarters() * TICKS_PER_QUARTER as f64).round() as i64;
            let long = bars.saturating_mul(bar);
            let done = sections::insert_section(ws.project_mut(), at, long, a.at(0))?;
            let s = ws.project().snapshot();
            let at = now(&s, done.section.as_ref());
            Ok(Outcome::changed(format!("put in \"{}\": {at}{}", a.at(0), live(&s, &done.thawed))))
        },
    },
    CommandSpec {
        name: "section.delete",
        aliases: &[],
        usage: "section.delete <section>",
        summary: "Delete a section and everything in it, on every track, hidden ones too. What comes after closes up. section.remove takes only the marking away.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let map = ws.project().tempo_map();
            let all = ws.project().sections();
            let (_, x) = section(a, a.at(0), &all)?;
            let done = sections::delete_section(ws.project_mut(), &x.id)?;
            let s = ws.project().snapshot();
            let was = said(&map, x.from, x.to);
            Ok(Outcome::changed(format!(
                "deleted \"{}\" and what was in it ({was}){}", x.name, live(&s, &done.thawed)
            )))
        },
    },
];
