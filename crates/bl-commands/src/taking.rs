//! Recording as commands: the cycle and the punch range, pre-roll and
//! post-roll, and working out what pressing Record does
//! ([`plan_recording`], [`record_onto`]). The engine only carries that out.

use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::time::song_place;
use crate::{Args, CommandError, Outcome, Result, Workspace};
use bl_edit::{Division, Grid};
use bl_model::{
    grain_quarters, NodeId, NodeKind, NodeSnapshot, ProjectSnapshot, SongRange, TempoMap,
};

const FLAGS: &[(&str, bool)] = &[("from", true), ("to", true)];
/// A cycle shorter than this many seconds is a buzz, not a cycle.
const SHORTEST_CYCLE: f64 = 0.01;

macro_rules! range_specs {
    ($name:literal, $set:literal, $clear:literal, $get:ident, $put:ident, $on:literal, $what:literal, $clears:literal) => {
        [
            CommandSpec {
                name: $name,
                aliases: &[],
                usage: concat!($name, " [on|off]"),
                summary: $on,
                positional: (0, 1),
                flags: &[],
                run: |ws, a, _| {
                    let s = ws.project().snapshot();
                    let Some(r) = s.settings.$get else {
                        return Err(a.wrong(concat!(
                            "set it first: ",
                            $set,
                            " --from 5.1 --to 9.1, or drag in the top of the ruler"
                        )));
                    };
                    let on = switch(a, 0, r.on)?;
                    ws.project_mut().$put(Some(SongRange { on, ..r }))?;
                    let state = if on { "on" } else { "off" };
                    Ok(Outcome::changed(format!(
                        "{} {state}, {}",
                        $name,
                        said(&r, &s.tempo)
                    )))
                },
            },
            CommandSpec {
                name: $set,
                aliases: &[],
                usage: concat!($set, " --from <position> --to <position>"),
                summary: $what,
                positional: (0, 0),
                flags: FLAGS,
                run: |ws, a, _| {
                    let s = ws.project().snapshot();
                    let r = range(a, &s)?;
                    ws.project_mut().$put(Some(r))?;
                    Ok(Outcome::changed(format!(
                        "{} {}",
                        $name,
                        said(&r, &s.tempo)
                    )))
                },
            },
            CommandSpec {
                name: $clear,
                aliases: &[],
                usage: $clear,
                summary: $clears,
                positional: (0, 0),
                flags: &[],
                run: |ws, _, _| {
                    ws.project_mut().$put(None)?;
                    Ok(Outcome::changed(concat!("no ", $name, " range")))
                },
            },
        ]
    };
}

pub(crate) const CYCLE: &[CommandSpec] = &range_specs!(
    "cycle",
    "cycle.set",
    "cycle.clear",
    cycle,
    set_cycle,
    "Play the cycle range round and round, or don't; with no on/off it flips.",
    "Set the stretch of the song to cycle over, and switch it on. In a window the time selection is used.",
    "Take the cycle range away."
);
pub(crate) const PUNCH: &[CommandSpec] = &range_specs!(
    "punch",
    "punch.set",
    "punch.clear",
    punch,
    set_punch,
    "Record only inside the punch range, or anywhere; with no on/off it flips.",
    "Set the stretch of the song recording punches in and out at, and switch it on. In a window the time selection is used.",
    "Take the punch range away."
);

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "preroll",
        aliases: &["pre-roll"],
        usage: "preroll <bars, 0 to 16>",
        summary: "How many bars of the song play before recording starts, instead of a count-in (0 = none).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let n = bars(a)?;
            let post = ws.project().settings().post_roll_bars;
            ws.project_mut().set_rolls(n, post)?;
            Ok(Outcome::changed(rolled("pre-roll", n)))
        },
    },
    CommandSpec {
        name: "postroll",
        aliases: &["post-roll"],
        usage: "postroll <bars, 0 to 16>",
        summary: "How many bars play on after recording punches out at the punch range's end, before it stops (0 = it plays on).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let n = bars(a)?;
            let pre = ws.project().settings().pre_roll_bars;
            ws.project_mut().set_rolls(pre, n)?;
            Ok(Outcome::changed(rolled("post-roll", n)))
        },
    },
];

pub(crate) const RECOVERY: &[CommandSpec] = &[
    CommandSpec {
        name: "recording.recover",
        aliases: &[],
        usage: "recording.recover",
        summary: "Bring in recordings a crash cut short, as if you had pressed Stop.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let mut said = Vec::new();
            for l in left(ws)? {
                let rec = l.mend();
                let Some(b) = ws.bundle_mut() else { break };
                said.push(b.add_recording(rec)?.says());
            }
            Ok(match said.is_empty() {
                true => Outcome::said("there's no unfinished recording"),
                false => Outcome::changed(said.join(". ")),
            })
        },
    },
    CommandSpec {
        name: "recording.discard",
        aliases: &[],
        usage: "recording.discard",
        summary: "Delete recordings a crash cut short. This can't be undone.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let all = left(ws)?;
            let n = all.len();
            all.into_iter().for_each(bl_record::Left::discard);
            Ok(Outcome::said(match n {
                0 => "there's no unfinished recording".into(),
                1 => "deleted 1 unfinished recording".into(),
                n => format!("deleted {n} unfinished recordings"),
            }))
        },
    },
];

fn left(ws: &dyn Workspace) -> Result<Vec<bl_record::Left>> {
    let b = ws.bundle().ok_or_else(|| {
        CommandError::Syntax(
            "this song isn't in a folder yet, so nothing was recorded into it".into(),
        )
    })?;
    Ok(b.unfinished_recordings())
}

fn bars(a: &Args) -> Result<u8> {
    let n = a.number(0, "the number of bars")?;
    if n.fract() != 0.0 || !(0.0..=255.0).contains(&n) {
        return Err(a.wrong(format!("give a whole number of bars, not {}", a.at(0))));
    }
    Ok(n as u8)
}

fn rolled(what: &str, n: u8) -> String {
    match n {
        0 => format!("no {what}"),
        1 => format!("{what} 1 bar"),
        n => format!("{what} {n} bars"),
    }
}

fn said(r: &SongRange, map: &TempoMap) -> String {
    let grid = Grid::new(Division::Quarter, std::sync::Arc::new(map.clone()));
    let (from, to) = r.samples(map);
    format!("{} to {}", grid.bar_beat(from), grid.bar_beat(to))
}

fn range(a: &Args, s: &ProjectSnapshot) -> Result<SongRange> {
    let grid = Grid::new(Division::Quarter, s.tempo.clone());
    let at = |flag: &str| -> Result<i64> {
        let text = a
            .flag(flag)
            .ok_or_else(|| a.wrong(format!("give --from and --to (--{flag} is missing)")))?;
        song_place(text, &grid).ok_or_else(|| {
            a.wrong(format!(
                "--{flag} should look like 2.5s, 1:02.5, 5.1 (bar and beat) or a sample count, not \"{text}\""
            ))
        })
    };
    let (from, to) = (at("from")?, at("to")?);
    if to <= from {
        return Err(a.wrong("--to has to be after --from"));
    }
    if too_short(from, to, s.sample_rate, 0) {
        return Err(a.wrong("that's too short: make it at least a hundredth of a second"));
    }
    Ok(SongRange::between(from, to, &s.tempo))
}

/// `block`: the most the engine plays at a time, in song samples. It can go
/// round once in that, not twice.
fn too_short(from: i64, to: i64, rate: u32, block: i64) -> bool {
    let least = (SHORTEST_CYCLE * f64::from(rate)).ceil() as i64;
    to - from < least.max(block)
}

/// The cycle as the engine can play it, in samples; `None` when it's off,
/// or too short for blocks of `block`.
pub fn playable_cycle(s: &ProjectSnapshot, block: i64) -> Option<(i64, i64)> {
    let (from, to) = s.settings.cycle?.active(&s.tempo)?;
    (!too_short(from, to, s.sample_rate, block)).then_some((from, to))
}

/// What pressing Record does, in song samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordPlan {
    /// Where the song starts playing (a count-in is before it).
    pub start: i64,
    pub count_in: bool,
    /// What's recorded: from here, up to here.
    pub from: i64,
    pub to: Option<i64>,
    /// Stop by itself here.
    pub stop: Option<i64>,
    pub cycle: Option<(i64, i64)>,
}

/// Work out a recording started at a stop, with the playhead at `playhead`.
/// `Err` is why it can't, in words.
pub fn plan_recording(
    s: &ProjectSnapshot,
    playhead: i64,
    block: i64,
) -> std::result::Result<RecordPlan, String> {
    let (map, set) = (&*s.tempo, &s.settings);
    let playhead = playhead.max(0);
    let cycle = playable_cycle(s, block);
    if cycle.is_none() && set.cycle.is_some_and(|c| c.on) {
        return Err(
            "The cycle is too short to record round. Make it longer, or switch it off.".into(),
        );
    }
    let punch = set.punch.and_then(|p| p.active(map));
    let mut plan = RecordPlan {
        start: playhead,
        count_in: set.count_in_bars > 0,
        from: playhead,
        to: None,
        stop: None,
        cycle,
    };
    if let Some((from, to)) = cycle {
        (plan.start, plan.from, plan.to) = (from, from, Some(to));
    }
    if let Some((from, to)) = punch {
        match cycle {
            Some((a, b)) if to <= a || from >= b => {
                return Err("The punch range is outside the cycle, so nothing would be recorded. Move one of them, or switch one off.".into())
            }
            Some((a, b)) => (plan.from, plan.to) = (from.max(a), Some(to.min(b))),
            None => {
                // From before it, play into it; from past it, start there.
                if playhead > from {
                    plan.start = from;
                }
                (plan.from, plan.to) = (from, Some(to));
                if set.post_roll_bars > 0 {
                    plan.stop = Some(bars_on(map, to, i64::from(set.post_roll_bars)));
                }
            }
        }
    }
    let pre = i64::from(set.pre_roll_bars);
    if pre > 0 {
        // Before where recording starts, or where the cycle does.
        let into = if cycle.is_some() {
            plan.start
        } else {
            plan.from
        };
        let early = bars_on(map, into, -pre);
        let room = map.bar_beat(map.quarter(into as f64)).bar > pre;
        if room || !plan.count_in {
            plan.start = early;
            plan.count_in = false;
        }
    }
    Ok(plan)
}

/// As far into its bar, `n` bars on (or back), but not before the start.
fn bars_on(map: &TempoMap, at: i64, n: i64) -> i64 {
    let q = map.quarter(at as f64);
    let bar = map.bar_beat(q).bar;
    let to = bar + n;
    if to < 1 {
        return 0;
    }
    let from = map.bar_quarter(to);
    let into = (q - map.bar_quarter(bar)).min(map.bar_quarter(to + 1) - from);
    map.sample(from + into).max(0)
}

/// The nearest the engine's own punch window gets: where a punch by hand may
/// record, in song samples.
pub fn punch_window(s: &ProjectSnapshot) -> (i64, Option<i64>) {
    let punch = s.settings.punch.and_then(|p| p.active(&s.tempo));
    punch.map_or((0, None), |(a, b)| (a, Some(b)))
}

/// What pressing Record records, and how to say it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Onto {
    /// Tracks that record their audio input.
    pub audio: Vec<NodeId>,
    /// Instrument tracks: the notes played on them.
    pub notes: Vec<NodeId>,
    pub said: String,
}

/// Which tracks pressing Record records. On a stack: the armed ones inside
/// it, or the one last selected there. Otherwise every armed track, or with
/// none armed the instrument that's selected: what you play is what you
/// record. `on` is a track or stack asked for; `recent` are the nodes
/// selected lately, newest first.
pub fn record_onto(
    s: &ProjectSnapshot,
    on: Option<NodeId>,
    recent: &[NodeId],
) -> std::result::Result<Onto, String> {
    let all = s.walk();
    let takes =
        |n: &NodeSnapshot| matches!(n.kind, NodeKind::AudioTrack | NodeKind::InstrumentTrack);
    let of = |them: &[&NodeSnapshot], said: String| {
        let kind = |k| them.iter().filter(move |n| n.kind == k).map(|n| n.id);
        Onto {
            audio: kind(NodeKind::AudioTrack).collect(),
            notes: kind(NodeKind::InstrumentTrack).collect(),
            said,
        }
    };
    let mut scope: Vec<&NodeSnapshot> = Vec::new();
    let mut within = String::new();
    let mut stack = None;
    match on {
        None => scope.extend(all.iter().map(|(_, n)| *n)),
        Some(id) => {
            let n = all.iter().find(|(_, n)| n.id == id);
            let n = n.ok_or("That track is gone.")?.1;
            if takes(n) {
                return Ok(of(&[n], format!("recording \"{}\"", n.name)));
            }
            if !n.kind.is_scope() {
                return Err(format!(
                    "\"{}\" isn't an audio or instrument track, so it can't be recorded.",
                    n.name
                ));
            }
            within = format!(" in \"{}\"", n.name);
            tracks_in(n, &mut scope);
            stack = Some(n);
        }
    }
    scope.retain(|n| takes(n));
    let armed: Vec<&NodeSnapshot> = scope.iter().copied().filter(|n| n.armed).collect();
    match (&*armed, stack) {
        ([one], _) => Ok(of(&armed, format!("recording \"{}\"{within}", one.name))),
        ([], None) => {
            let selected = recent
                .first()
                .and_then(|id| scope.iter().find(|n| n.id == *id));
            match selected.filter(|n| n.kind == NodeKind::InstrumentTrack) {
                Some(n) => Ok(of(&[n], format!("recording what you play on \"{}\"", n.name))),
                None => Err("Arm a track first (type: arm \"Lead Vox\"), or select an instrument track to record what you play.".into()),
            }
        }
        ([], Some(n)) => {
            let last = recent
                .iter()
                .find_map(|id| scope.iter().find(|n| n.id == *id));
            // With only one track in it there's nothing to choose.
            let one = match (last, &*scope) {
                (Some(l), _) => l,
                (None, [only]) => only,
                (None, []) => return Err(format!("There's no track in \"{}\" to record.", n.name)),
                (None, _) => {
                    return Err(format!(
                        "Nothing in \"{}\" is armed. Arm a track in it, or select one first.",
                        n.name
                    ))
                }
            };
            let why = "nothing in it is armed, so the one last selected";
            Ok(of(
                &[one],
                format!("recording \"{}\"{within}: {why}", one.name),
            ))
        }
        (many, _) => Ok(of(many, format!("recording {} tracks{within}", many.len()))),
    }
}

fn tracks_in<'a>(n: &'a NodeSnapshot, out: &mut Vec<&'a NodeSnapshot>) {
    // Depth is capped by the model, so this recursion is bounded.
    for c in &n.children {
        out.push(c);
        tracks_in(c, out);
    }
}

/// The song's cycle and punch range for drawing: samples, and whether on.
pub fn ruler_range(r: &SongRange, map: &TempoMap) -> (i64, i64, bool) {
    let at = |g: i64| map.sample(grain_quarters(g));
    (at(r.from), at(r.to), r.on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::Project;

    fn song() -> (Project, [NodeId; 5]) {
        let mut p = Project::new(Some(1)).unwrap();
        let vox = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let drums = p.add_node(None, NodeKind::SummingStack, "Drums").unwrap();
        let kick = p
            .add_node(Some(drums), NodeKind::AudioTrack, "Kick")
            .unwrap();
        let tops = p
            .add_node(Some(drums), NodeKind::FolderStack, "Tops")
            .unwrap();
        let hat = p.add_node(Some(tops), NodeKind::AudioTrack, "Hat").unwrap();
        (p, [vox, drums, kick, tops, hat])
    }

    #[test]
    fn record_on_a_stack_takes_its_armed_tracks_or_the_one_last_selected() {
        let (mut p, [vox, drums, kick, tops, hat]) = song();
        let onto = |p: &Project, on, recent: &[NodeId]| record_onto(&p.snapshot(), on, recent);
        assert!(onto(&p, None, &[]).unwrap_err().contains("Arm a track"));
        assert!(onto(&p, Some(drums), &[vox, tops])
            .unwrap_err()
            .contains("Nothing in \"Drums\""));
        let Onto { audio, said, .. } = onto(&p, Some(drums), &[drums, vox, hat, kick]).unwrap();
        assert_eq!(audio, [hat]);
        assert!(
            said.contains("\"Hat\" in \"Drums\"") && said.contains("last selected"),
            "{said}"
        );
        // The only track in it.
        assert_eq!(onto(&p, Some(tops), &[]).unwrap().audio, [hat]);
        p.set_armed(vox, true).unwrap();
        p.set_armed(kick, true).unwrap();
        assert_eq!(onto(&p, Some(drums), &[hat]).unwrap().audio, [kick]);
        assert_eq!(onto(&p, None, &[]).unwrap().audio, [vox, kick]);
        assert_eq!(onto(&p, Some(hat), &[]).unwrap().audio, [hat]);
        let empty = p.add_node(None, NodeKind::SummingStack, "Empty").unwrap();
        assert!(onto(&p, Some(empty), &[])
            .unwrap_err()
            .contains("no track in"));
    }

    #[test]
    fn an_instrument_records_what_is_played_when_it_is_armed_or_only_selected() {
        let (mut p, [vox, ..]) = song();
        let keys = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let onto = |p: &Project, on, recent: &[NodeId]| record_onto(&p.snapshot(), on, recent);
        let got = onto(&p, None, &[keys, vox]).unwrap();
        assert_eq!((&*got.audio, &*got.notes), (&[][..], &[keys][..]));
        assert!(
            got.said.contains("what you play on \"Keys\""),
            "{}",
            got.said
        );
        assert!(
            onto(&p, None, &[vox, keys]).is_err(),
            "only while it's the one selected"
        );
        assert_eq!(onto(&p, Some(keys), &[]).unwrap().notes, [keys]);
        p.set_armed(vox, true).unwrap();
        assert!(onto(&p, None, &[keys]).unwrap().notes.is_empty());
        p.set_armed(keys, true).unwrap();
        let both = onto(&p, None, &[]).unwrap();
        assert_eq!((&*both.audio, &*both.notes), (&[vox][..], &[keys][..]));
    }

    /// 4/4 at 120: a bar is 96,000 samples.
    #[test]
    fn where_a_recording_starts_punches_and_stops() {
        const BAR: i64 = 96_000;
        let (mut p, _) = song();
        let plan = |p: &Project, at| plan_recording(&p.snapshot(), at, 256);
        let r = |p: &Project, a: i64, b: i64| {
            Some(SongRange::between(a * BAR, b * BAR, &p.tempo_map()))
        };
        p.set_count_in(1).unwrap();
        let want = RecordPlan {
            start: 5 * BAR,
            count_in: true,
            from: 5 * BAR,
            to: None,
            stop: None,
            cycle: None,
        };
        assert_eq!(plan(&p, 5 * BAR), Ok(want));
        // Pre-roll instead of the count-in, where there's room for it.
        p.set_rolls(2, 1).unwrap();
        let rolled = RecordPlan {
            start: 3 * BAR,
            count_in: false,
            ..want
        };
        assert_eq!(plan(&p, 5 * BAR), Ok(rolled));
        let early = RecordPlan {
            start: BAR,
            from: BAR,
            ..want
        };
        assert_eq!(plan(&p, BAR), Ok(early));
        p.set_count_in(0).unwrap();
        assert_eq!(
            plan(&p, BAR),
            Ok(RecordPlan {
                start: 0,
                count_in: false,
                ..early
            })
        );
        // A punch range, with a bar to play out after it.
        p.set_punch(r(&p, 8, 10)).unwrap();
        let punched = RecordPlan {
            start: 6 * BAR,
            from: 8 * BAR,
            to: Some(10 * BAR),
            stop: Some(11 * BAR),
            ..rolled
        };
        for at in [0, 5 * BAR, 9 * BAR, 40 * BAR] {
            assert_eq!(plan(&p, at), Ok(punched));
        }
        p.set_rolls(0, 0).unwrap();
        let led_in = RecordPlan {
            start: 5 * BAR,
            stop: None,
            ..punched
        };
        assert_eq!(plan(&p, 5 * BAR), Ok(led_in));
        assert_eq!(plan(&p, 9 * BAR).unwrap().start, 8 * BAR);
        // Both: round the cycle, recording only the punch range.
        p.set_cycle(r(&p, 7, 9)).unwrap();
        let both = plan(&p, 0).unwrap();
        assert_eq!(
            (both.start, both.from, both.to, both.stop),
            (7 * BAR, 8 * BAR, Some(9 * BAR), None)
        );
        assert_eq!(both.cycle, Some((7 * BAR, 9 * BAR)));
        p.set_cycle(r(&p, 1, 2)).unwrap();
        assert!(plan(&p, 0).unwrap_err().contains("outside the cycle"));
        // Shorter than a block.
        p.set_punch(None).unwrap();
        let map = p.tempo_map();
        p.set_cycle(Some(SongRange::between(0, 500, &map))).unwrap();
        assert!(plan(&p, 0).is_ok());
        assert!(plan_recording(&p.snapshot(), 0, 512)
            .unwrap_err()
            .contains("too short"));
        assert_eq!(playable_cycle(&p.snapshot(), 512), None);
    }

    #[test]
    fn rolls_are_counted_in_the_bars_that_are_there() {
        let (mut p, _) = song();
        p.add_meter(3, "3/4".parse().unwrap()).unwrap();
        let map = p.tempo_map();
        let bar = |n: i64| map.sample(map.bar_quarter(n));
        assert_eq!(bars_on(&map, bar(4), -2), bar(2));
        // Beat 4 of a bar has no place in a bar of three: its end.
        assert_eq!(bars_on(&map, bar(2) + 90_000, 1), bar(4));
        assert_eq!(bars_on(&map, bar(2), -5), 0);
    }
}
