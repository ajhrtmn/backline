//! Tempo and meter changes along the song (M6, ADR-0011), and whether clips
//! follow them.
//!
//! A tempo change is named by where it is ("5.1") or as `#n`, the nth one
//! after the song's start; `start` is the tempo the song begins in. A meter
//! change is named by its bar.

use crate::lookup::path_of;
use crate::registry::CommandSpec;
use crate::time::{format_position, song_place};
use crate::{Args, Outcome, Result};
use bl_edit::{Division, Grid};
use bl_model::{quarters, Meter, TempoChange, TempoEdit, TempoMap, TICKS_PER_QUARTER};

/// "5.1", or "5.1 +240t" between beats.
fn place(map: &TempoMap, tick: i64) -> String {
    let b = map.bar_beat(quarters(tick));
    let beat = f64::from(TICKS_PER_QUARTER as i32) * map.meter_of_bar(b.bar).beat_quarters();
    let into = (b.part * beat).round() as i64;
    match into {
        0 => format!("{}.{}", b.bar, b.beat),
        t => format!("{}.{} +{t}t", b.bar, b.beat),
    }
}

/// A tempo as people write it: 120, 97.3, 72.125.
fn bpm(v: f64) -> String {
    format!("{}", (v * 1000.0).round() / 1000.0)
}

/// Where a tempo change goes, in ticks: the nearest one to what was typed.
fn tick(a: &Args, i: usize, map: &std::sync::Arc<TempoMap>) -> Result<i64> {
    let text = a.at(i);
    let grid = Grid::new(Division::Quarter, map.clone());
    // A bar and beat is exact; a time is the sample it names.
    let quarter = song_place(text, &grid).map(|at| {
        grid.bar_beat_quarter(text)
            .unwrap_or_else(|| map.quarter(at as f64))
    });
    quarter
        .map(|q| (q * TICKS_PER_QUARTER as f64).round() as i64)
        .ok_or_else(|| {
            a.wrong(format!(
                "a place looks like 5.1 (bar and beat), 2.5s, 1:02.5 or a sample count, not \"{text}\""
            ))
        })
}

fn change<'a>(a: &Args, i: usize, map: &'a std::sync::Arc<TempoMap>) -> Result<&'a TempoChange> {
    let text = a.at(i).trim();
    if text.eq_ignore_ascii_case("start") {
        return Ok(&map.tempos()[0]);
    }
    let found = match text.strip_prefix('#') {
        Some(n) => n
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .and_then(|n| map.tempos().get(n)),
        None => match map.tempos().iter().find(|t| t.id.0 == text) {
            Some(t) => Some(t),
            None => {
                let at = tick(a, i, map)?;
                map.tempos().iter().find(|t| t.at == at)
            }
        },
    };
    found.ok_or_else(|| {
        a.wrong(format!(
            "the tempo doesn't change at \"{text}\" (tempo.list shows where it does)"
        ))
    })
}

fn bar(a: &Args, i: usize) -> Result<i64> {
    let text = a.at(i).trim();
    text.strip_suffix(".1")
        .unwrap_or(text)
        .parse()
        .ok()
        .filter(|b| (1..=bl_model::MAX_METER_BAR).contains(b))
        .ok_or_else(|| {
            a.wrong(format!(
                "a meter change goes at a bar, from 1 to {}, not \"{text}\"",
                bl_model::MAX_METER_BAR
            ))
        })
}

/// Most changes `tempo.list` writes out.
const MOST_LISTED: usize = 1_000;

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "tempo.list",
        aliases: &["tempos"],
        usage: "tempo.list",
        summary: "List where the song's tempo and meter change.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let map = ws.project().tempo_map();
            let mut out = Vec::new();
            for (n, t) in map.tempos().iter().enumerate().take(MOST_LISTED) {
                let name = if n == 0 { "start".into() } else { format!("#{n}") };
                let ramps = t.ramp && n + 1 < map.tempos().len();
                out.push(format!(
                    "{name} {} {} BPM{}",
                    place(&map, t.at),
                    bpm(t.bpm),
                    if ramps { ", ramps to the next" } else { "" }
                ));
            }
            for m in map.meters().iter().take(MOST_LISTED) {
                out.push(format!("bar {} {}", m.bar, m.meter));
            }
            let more = (map.tempos().len() + map.meters().len()).saturating_sub(out.len());
            if more > 0 {
                out.push(format!("… and {more} more"));
            }
            Ok(Outcome::said(out.join("\n")))
        },
    },
    CommandSpec {
        name: "tempo.add",
        aliases: &[],
        usage: "tempo.add <position> <bpm> [--ramp]",
        summary: "Change the tempo at a place in the song, e.g. tempo.add 9.1 140; --ramp glides from there to the next change. Where there's a change already, it's changed. Clips keep their bars.",
        positional: (2, 2),
        flags: &[("ramp", false)],
        run: |ws, a, _| {
            let at = tick(a, 0, &ws.project().tempo_map())?;
            let to = a.number(1, "the tempo")?;
            let id = ws.project_mut().add_tempo(at, to, a.has("ramp"))?;
            let map = ws.project().tempo_map();
            let now = map.tempos().iter().find(|t| t.id == id).map_or(to, |t| t.bpm);
            Ok(Outcome::changed(format!("{} BPM from {}", bpm(now), place(&map, at))))
        },
    },
    CommandSpec {
        name: "tempo.move",
        aliases: &[],
        usage: "tempo.move <change> <position>",
        summary: "Move a tempo change, named by its place or as #n (tempo.list shows them). Clips keep their bars.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let map = ws.project().tempo_map();
            let (id, at) = (change(a, 0, &map)?.id.clone(), tick(a, 1, &map)?);
            let edit = TempoEdit { at: Some(at), ..TempoEdit::default() };
            ws.project_mut().edit_tempo(&id, edit)?;
            Ok(Outcome::changed(format!("tempo change moved to {}", place(&map, at))))
        },
    },
    CommandSpec {
        name: "tempo.remove",
        aliases: &["tempo.delete"],
        usage: "tempo.remove <change>",
        summary: "Take a tempo change away; the tempo before it goes on. Clips keep their bars.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let map = ws.project().tempo_map();
            let t = change(a, 0, &map)?;
            ws.project_mut().remove_tempo(&t.id)?;
            Ok(Outcome::changed(format!("took away the tempo change at {}", place(&map, t.at))))
        },
    },
    CommandSpec {
        name: "tempo.ramp",
        aliases: &[],
        usage: "tempo.ramp <change|start> [on|off]",
        summary: "Glide from a tempo change to the next one, or hold until it; with no on/off, the other way from now.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let map = ws.project().tempo_map();
            let t = change(a, 0, &map)?;
            let on = crate::mixer::switch(a, 1, t.ramp)?;
            let edit = TempoEdit { ramp: Some(on), ..TempoEdit::default() };
            ws.project_mut().edit_tempo(&t.id, edit)?;
            let at = place(&map, t.at);
            Ok(Outcome::changed(if on {
                format!("the tempo ramps from {at} to the next change")
            } else {
                format!("the tempo holds from {at} to the next change")
            }))
        },
    },
    CommandSpec {
        name: "meter.add",
        aliases: &[],
        usage: "meter.add <bar> <beats/unit, e.g. 3/4>",
        summary: "Change the meter from a bar on, e.g. meter.add 9 7/8. Where there's a change already, it's changed.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let bar = bar(a, 0)?;
            let m: Meter = a.at(1).parse()?;
            ws.project_mut().add_meter(bar, m)?;
            Ok(Outcome::changed(format!("{m} from bar {bar}")))
        },
    },
    CommandSpec {
        name: "meter.remove",
        aliases: &["meter.delete"],
        usage: "meter.remove <bar>",
        summary: "Take a meter change away; the meter before it goes on.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let bar = bar(a, 0)?;
            ws.project_mut().remove_meter(bar)?;
            Ok(Outcome::changed(format!("took away the meter change at bar {bar}")))
        },
    },
    CommandSpec {
        name: "clip.follow",
        aliases: &[],
        usage: "clip.follow <clip>[,<clip>...] [on|off]",
        summary: "Whether clips keep their bars when the tempo changes (on, as they start) or keep their own time; with no on/off, the other way from now.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let mut clips = Vec::new();
            for part in a.at(0).split(',').filter(|p| !p.trim().is_empty()) {
                clips.push(crate::edit::clip(&s, part)?);
            }
            if clips.is_empty() {
                return Err(a.wrong("name at least one clip"));
            }
            let all = clips.iter().all(|(_, c)| c.own_time.is_none());
            let on = crate::mixer::switch(a, 1, all)?;
            let ids: Vec<_> = clips.iter().map(|(_, c)| c.id.clone()).collect();
            ws.project_mut().set_clips_follow(&ids, on)?;
            let what = match clips.as_slice() {
                [(track, c)] => format!(
                    "the clip at {} on \"{}\"",
                    format_position(c.start, s.sample_rate),
                    path_of(&s, *track)
                ),
                many => format!("{} clips", many.len()),
            };
            Ok(Outcome::changed(if on {
                format!("{what} now follows the song's tempo")
            } else {
                format!("{what} now keeps its own time")
            }))
        },
    },
];
