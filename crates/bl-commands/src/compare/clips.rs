//! What happened to a track's clips, in words. A few alike are told one by
//! one, more as one: "12 clips moved 2 bars later".

use super::words::{bar, count, line, Line, Songs, MOST_NAMED};
use crate::edit::colour_name;
use bl_dsp::taper::db_text;
use bl_model::compare::{Both, ClipChange, ClipOn, ClipPart};
use bl_model::{grain_quarters, Clip, NodeId, Note, TempoMap};
use std::collections::HashMap;

/// What makes changes alike.
#[derive(Debug, PartialEq, Eq, Hash)]
struct Alike<'a> {
    came: bool,
    went: bool,
    how: &'a [ClipPart],
    from: Option<NodeId>,
    /// How far they moved.
    by: i64,
}

struct Told<'a> {
    clips: Both<Option<&'a Clip>>,
    how: &'a [ClipPart],
    from: Option<NodeId>,
    /// Where each starts and ends, in grains.
    at: Both<(i64, i64)>,
}

impl Told<'_> {
    fn now(&self) -> Option<&Clip> {
        self.clips.b.or(self.clips.a)
    }

    fn start(&self) -> i64 {
        if self.clips.b.is_some() {
            self.at.b.0
        } else {
            self.at.a.0
        }
    }

    fn noun(&self) -> &'static str {
        match self.now().is_some_and(Clip::is_midi) {
            true => "MIDI clip",
            false => "clip",
        }
    }
}

pub(super) fn clip_lines(songs: &Songs, all: &[&ClipChange]) -> Vec<Line> {
    let maps = Both::new(&*songs.both.a.tempo, &*songs.both.b.tempo);
    let mut order: Vec<Vec<Told>> = Vec::new();
    let mut alike: HashMap<Alike, usize> = HashMap::new();
    for c in all {
        fn clip(x: &Option<ClipOn>) -> Option<&Clip> {
            x.as_ref().map(|x| &x.clip)
        }
        let clips = Both::new(clip(&c.both.a), clip(&c.both.b));
        let grains = |c: Option<&Clip>, m| c.map_or((0, 0), |c| c.grains(m));
        let at = Both::new(grains(clips.a, maps.a), grains(clips.b, maps.b));
        let moved = c.how.contains(&ClipPart::Track);
        let from = c.both.a.as_ref().filter(|_| moved).map(|x| x.track);
        let how = &c.how[..];
        let place = how.contains(&ClipPart::Place);
        let key = Alike {
            came: clips.a.is_none(),
            went: clips.b.is_none(),
            how,
            from,
            by: if place { at.b.0 - at.a.0 } else { 0 },
        };
        let k = *alike.entry(key).or_insert(order.len());
        if k == order.len() {
            order.push(Vec::new());
        }
        order[k].push(Told {
            clips,
            how,
            from,
            at,
        });
    }
    let mut out = Vec::new();
    for group in order {
        if group.len() > MOST_NAMED {
            out.extend(together(songs, &maps, &group));
        } else {
            out.extend(group.iter().map(|t| alone(songs, &maps, t)));
        }
    }
    out
}

fn alone(songs: &Songs, maps: &Both<&TempoMap>, t: &Told) -> Line {
    let noun = t.noun();
    let (from, to) = (bar(maps.a, t.at.a.0), bar(maps.b, t.at.b.0));
    let at = Some(t.start());
    let (Some(a), Some(b)) = (t.clips.a, t.clips.b) else {
        return match t.clips.a {
            None => line(format!("{noun} added at {to}"), at),
            Some(_) => line(format!("{noun} removed from {from}"), at),
        };
    };
    let moved = t.how.contains(&ClipPart::Place);
    let details = details(maps, t, a, b);
    let lead = match (t.from, moved) {
        (Some(k), true) => {
            format!("{noun} moved here from {}, {from} to {to}", songs.name(k))
        }
        (Some(k), false) => format!("{noun} at {to} moved here from {}", songs.name(k)),
        (None, true) => format!("{noun} moved from {from} to {to}"),
        // Where it is comes first then anyway.
        (None, false) if t.how.first() == Some(&ClipPart::Start) => {
            return line(format!("{noun} {}", details.join(", ")), at);
        }
        (None, false) => return line(format!("{noun} at {to}: {}", details.join(", ")), at),
    };
    line([vec![lead], details].concat().join(", "), at)
}

fn together(songs: &Songs, maps: &Both<&TempoMap>, all: &[Told]) -> Option<Line> {
    let first = all.first()?;
    let nouns = match all.iter().all(|t| t.noun() == first.noun()) {
        true => count(all.len(), first.noun()),
        false => count(all.len(), "clip"),
    };
    let from = all.iter().map(Told::start).min()?;
    let last = all.iter().map(Told::start).max()?;
    let at = Some(from);
    let (Some(a), Some(b)) = (first.clips.a, first.clips.b) else {
        let (word, map) = match first.clips.a {
            None => ("added", maps.b),
            Some(_) => ("removed", maps.a),
        };
        let (from, last) = (bar(map, from), bar(map, last));
        return Some(line(format!("{nouns} {word}, {from} to {last}"), at));
    };
    let mut said = Vec::new();
    let moved = first.how.contains(&ClipPart::Place);
    let far = || how_far(maps, first.at.a.0, first.at.b.0);
    match first.from {
        Some(k) if moved => {
            said.push(format!(
                "{nouns} moved here from {}, {}",
                songs.name(k),
                far()
            ));
        }
        Some(k) => said.push(format!("{nouns} moved here from {}", songs.name(k))),
        None if moved => said.push(format!("{nouns} moved {}", far())),
        None => {}
    }
    // Said in full where it's the same for all of them.
    let whole = details(maps, first, a, b);
    let same = all.iter().all(|t| match (t.clips.a, t.clips.b) {
        (Some(a), Some(b)) => details(maps, t, a, b) == whole,
        _ => false,
    });
    let rest = match same {
        true => whole,
        false => first
            .how
            .iter()
            .filter_map(|h| roughly(*h))
            .map(String::from)
            .collect(),
    };
    Some(match said.pop() {
        Some(lead) => line([vec![lead], rest].concat().join(", "), at),
        None => {
            let (from, last) = (bar(maps.b, from), bar(maps.b, last));
            line(
                format!("{nouns}, {from} to {last}: {}", rest.join(", ")),
                at,
            )
        }
    })
}

/// "2 bars later", "1.5 beats earlier".
fn how_far(maps: &Both<&TempoMap>, from: i64, to: i64) -> String {
    let (q, r) = (grain_quarters(from), grain_quarters(to));
    let (a, b) = (maps.a.bar_beat(q), maps.b.bar_beat(r));
    let way = if to > from { "later" } else { "earlier" };
    let meter = maps.a.meter_of_bar(a.bar);
    let bars = b.bar - a.bar;
    let even = ((r - q).abs() - bars.abs() as f64 * meter.quarters()).abs() < 1e-6;
    if bars != 0 && even {
        return format!("{} {way}", count(bars.unsigned_abs() as usize, "bar"));
    }
    let beats = ((r - q).abs() / meter.beat_quarters() * 100.0).round() / 100.0;
    let s = if beats == 1.0 { "" } else { "s" };
    format!("{beats} beat{s} {way}")
}

/// What to say of many whose values differ.
fn roughly(h: ClipPart) -> Option<&'static str> {
    Some(match h {
        ClipPart::Track | ClipPart::Place => return None,
        ClipPart::Start => "start trimmed",
        ClipPart::End => "end trimmed",
        ClipPart::Slip => "another part plays",
        ClipPart::File => "another sound",
        ClipPart::Speed => "stretch",
        ClipPart::Patches => "patches",
        ClipPart::Loop => "loop",
        ClipPart::OwnTime => "what tempo they keep",
        ClipPart::Notes => "notes",
        ClipPart::Muted => "mute",
        ClipPart::Gain => "gain",
        ClipPart::GainLine => "gain line",
        ClipPart::FadeIn => "fade in",
        ClipPart::FadeOut => "fade out",
        ClipPart::Colour => "colour",
        ClipPart::Pile => "which is on top",
    })
}

fn details(maps: &Both<&TempoMap>, t: &Told, a: &Clip, b: &Clip) -> Vec<String> {
    let fade = |what: &str, a: &bl_model::Fade, b: &bl_model::Fade| match (a.length, b.length) {
        (0, _) => format!("{what} added"),
        (_, 0) => format!("{what} removed"),
        _ => format!("{what} changed"),
    };
    let one = |h: &ClipPart| {
        Some(match h {
            ClipPart::Track | ClipPart::Place => return None,
            ClipPart::Start => format!(
                "starts at {}, not {}",
                bar(maps.b, t.at.b.0),
                bar(maps.a, t.at.a.0)
            ),
            ClipPart::End => format!(
                "ends at {}, not {}",
                bar(maps.b, t.at.b.1),
                bar(maps.a, t.at.a.1)
            ),
            ClipPart::Slip => "another part of it plays".into(),
            ClipPart::File => "another sound".into(),
            ClipPart::Speed if a.stretch == b.stretch => "stretch".into(),
            ClipPart::Speed => format!("stretch {} to {}", a.stretch, b.stretch),
            ClipPart::Patches => match (a.patches.is_empty(), b.patches.is_empty()) {
                (true, _) => "patched".into(),
                (_, true) => "no longer patched".into(),
                _ => "patched elsewhere".into(),
            },
            ClipPart::Loop => match (a.is_looped(), b.is_looped()) {
                (false, true) => "loops".into(),
                (true, false) => "no longer loops".into(),
                _ => "loops another part".into(),
            },
            ClipPart::OwnTime => match b.own_time {
                Some(_) => "keeps its own time".into(),
                None => "follows the song's tempo".into(),
            },
            ClipPart::Notes => notes(&a.notes, &b.notes),
            ClipPart::Muted => (if b.muted { "muted" } else { "no longer muted" }).into(),
            ClipPart::Gain => format!("gain {} to {} dB", db_text(a.gain_db), db_text(b.gain_db)),
            ClipPart::GainLine => match (a.gain_points.is_empty(), b.gain_points.is_empty()) {
                (true, _) => "gain line added".into(),
                (_, true) => "gain line removed".into(),
                _ => "gain line changed".into(),
            },
            ClipPart::FadeIn => fade("fade in", &a.fade_in, &b.fade_in),
            ClipPart::FadeOut => fade("fade out", &a.fade_out, &b.fade_out),
            ClipPart::Colour => format!("colour {}", colour_name(b.colour)),
            ClipPart::Pile if b.layer > a.layer => "now on top".into(),
            ClipPart::Pile => "now underneath".into(),
        })
    };
    t.how.iter().filter_map(one).collect()
}

/// "3 notes added, 1 note changed".
fn notes(a: &[Note], b: &[Note]) -> String {
    let was: HashMap<_, _> = a.iter().map(|n| (&n.id, n)).collect();
    let is: std::collections::HashSet<_> = b.iter().map(|n| &n.id).collect();
    let added = b.iter().filter(|n| !was.contains_key(&n.id)).count();
    let removed = a.iter().filter(|n| !is.contains(&n.id)).count();
    let other = |n: &&Note| was.get(&n.id).is_some_and(|o| *o != *n);
    let changed = b.iter().filter(other).count();
    let each = [(added, "added"), (removed, "removed"), (changed, "changed")];
    let said = each.iter().filter(|x| x.0 > 0);
    let said: Vec<_> = said
        .map(|(n, w)| format!("{} {w}", count(*n, "note")))
        .collect();
    match said.is_empty() {
        true => "notes in another order".into(),
        false => said.join(", "),
    }
}
