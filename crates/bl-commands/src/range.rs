//! The time selection's commands: a stretch of time across tracks, split,
//! deleted or copied. In a window the selection fills in `--from`, `--to`
//! and `--tracks`; anywhere else they're typed.

use crate::lookup::{node, with_paths};
use crate::registry::CommandSpec;
use crate::time::{format_position, song_place, MAX_SECONDS};
use crate::{Args, CommandError, Outcome, Result};
use bl_edit::{Division, Grid};
use bl_model::{Clip, Edge, Fade, ModelError, NodeId, NodeSnapshot, ProjectSnapshot, TempoMap};
use std::collections::HashSet;

const FLAGS: &[(&str, bool)] = &[("from", true), ("to", true), ("tracks", true)];

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "range.split",
        aliases: &[],
        usage: "range.split --from <position> --to <position> [--tracks <track>..<track>|<track>,<track>|all]",
        summary: "Cut every clip at both ends of a stretch of time. In a window the time selection is used.",
        positional: (0, 0),
        flags: FLAGS,
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let r = range(a, &s)?;
            let cuts: Vec<(Clip, i64)> = r
                .clips(&s)
                .flat_map(|(_, c)| [r.to, r.from].map(|at| (c.clone(), at)))
                .filter(|(c, at)| c.start < *at && *at < c.end())
                .collect();
            if cuts.is_empty() {
                return Err(r.nothing("to split", &s));
            }
            // The later cut first: the left part keeps the clip's id.
            ws.project_mut().together(|p| {
                for (c, at) in &cuts {
                    p.split_clip(&c.id, *at)?;
                }
                Ok(())
            })?;
            Ok(Outcome::changed(format!("split {} in {}", clips(cuts.len(), "place"), r.said(&s))))
        },
    },
    CommandSpec {
        name: "range.delete",
        aliases: &[],
        usage: "range.delete --from <position> --to <position> [--tracks <track>..<track>|<track>,<track>|all]",
        summary: "Clear a stretch of time: clips inside it go, clips across its edges are cut there, and nothing after it moves. In a window the time selection is used.",
        positional: (0, 0),
        flags: FLAGS,
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let r = range(a, &s)?;
            let hit: Vec<Clip> = r.clips(&s).map(|(_, c)| c.clone()).collect();
            if hit.is_empty() {
                return Err(r.nothing("to delete", &s));
            }
            ws.project_mut().together(|p| {
                for c in &hit {
                    let mut id = c.id.clone();
                    if c.start < r.from {
                        id = p.split_clip(&id, r.from)?;
                    }
                    if c.end() > r.to {
                        p.split_clip(&id, r.to)?;
                    }
                    p.delete_clip(&id)?;
                }
                Ok(())
            })?;
            Ok(Outcome::changed(format!("cleared {} in {}", clips(hit.len(), "clip"), r.said(&s))))
        },
    },
    CommandSpec {
        name: "range.duplicate",
        aliases: &[],
        usage: "range.duplicate --from <position> --to <position> [--tracks <track>..<track>|<track>,<track>|all]",
        summary: "Copy what's in a stretch of time to right after it, on top of anything already there. In a window the time selection is used.",
        positional: (0, 0),
        flags: FLAGS,
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let r = range(a, &s)?;
            if r.moved(r.to, &s.tempo) > longest(s.sample_rate) {
                return Err(a.wrong("--to leaves no room for a copy: a song is at most 24 hours long"));
            }
            let hit: Vec<(NodeId, Clip)> = r.clips(&s).map(|(t, c)| (t, c.clone())).collect();
            if hit.is_empty() {
                return Err(r.nothing("to copy", &s));
            }
            ws.project_mut().together(|p| {
                for (track, c) in &hit {
                    let mut copy = c.clone();
                    let cut = |why: &str| ModelError::Invalid(why.into());
                    if c.start < r.from {
                        copy.trim_at(Edge::Start, r.from, &s.tempo).map_err(cut)?;
                        copy.fade_in = Fade::default();
                    }
                    if c.end() > r.to {
                        copy.trim_at(Edge::End, r.to, &s.tempo).map_err(cut)?;
                        copy.fade_out = Fade::default();
                    }
                    copy.move_to(r.moved(copy.start, &s.tempo), &s.tempo);
                    p.add_clip(*track, &copy)?;
                }
                Ok(())
            })?;
            Ok(Outcome::changed(format!("copied {} from {}", clips(hit.len(), "clip"), r.said(&s))))
        },
    },
];

/// A stretch of time on some tracks.
struct Range {
    from: i64,
    to: i64,
    tracks: HashSet<NodeId>,
}

impl Range {
    /// The clips that are in it at least partly, with their tracks.
    fn clips<'a>(&'a self, s: &'a ProjectSnapshot) -> impl Iterator<Item = (NodeId, &'a Clip)> {
        s.walk()
            .into_iter()
            .filter(|(_, n)| self.tracks.contains(&n.id))
            .flat_map(|(_, n)| n.clips.iter().map(|c| (n.id, c)))
            .filter(|(_, c)| c.start < self.to && c.end() > self.from)
    }

    /// Where something in it lands when it's copied to right after it: as
    /// many beats on, so in time with the bars there.
    fn moved(&self, at: i64, map: &TempoMap) -> i64 {
        if map.one_tempo() {
            return at + self.to - self.from;
        }
        let by = map.grain_at(self.to) - map.grain_at(self.from);
        map.grain_sample(map.grain_at(at) + by)
    }

    fn said(&self, s: &ProjectSnapshot) -> String {
        format!(
            "{} to {}",
            format_position(self.from, s.sample_rate),
            format_position(self.to, s.sample_rate)
        )
    }

    fn nothing(&self, to_do: &str, s: &ProjectSnapshot) -> CommandError {
        CommandError::Failed(format!("there's nothing {to_do} from {}", self.said(s)))
    }
}

fn clips(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn longest(rate: u32) -> i64 {
    (MAX_SECONDS * f64::from(rate)) as i64
}

fn range(a: &Args, s: &ProjectSnapshot) -> Result<Range> {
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
    let tracks = match a.flag("tracks") {
        None => all(s),
        Some(t) => named(a, s, t)?,
    };
    Ok(Range { from, to, tracks })
}

fn all(s: &ProjectSnapshot) -> HashSet<NodeId> {
    s.walk().into_iter().map(|(_, n)| n.id).collect()
}

/// A node and, for a stack, everything in it.
fn scope(n: &NodeSnapshot, out: &mut HashSet<NodeId>) {
    out.insert(n.id);
    // Depth is capped by the model, so this recursion is bounded.
    for c in &n.children {
        scope(c, out);
    }
}

/// `all`, one track, `first..last` in the order they're shown, or a list.
fn named(a: &Args, s: &ProjectSnapshot, text: &str) -> Result<HashSet<NodeId>> {
    let text = text.trim();
    if text.is_empty() {
        return Err(a.wrong("--tracks needs a track's name, first..last, or all"));
    }
    let mut out = HashSet::new();
    // A name first, whatever is in it: "Oohs, aahs" is one track.
    if let Ok(n) = node(s, text) {
        scope(n, &mut out);
        return Ok(out);
    }
    if text.eq_ignore_ascii_case("all") {
        return Ok(all(s));
    }
    if let Some((first, last)) = text.split_once("..") {
        let (first, last) = (node(s, first.trim())?.id, node(s, last.trim())?.id);
        let order = with_paths(s);
        let place = |id| order.iter().position(|(_, n)| n.id == id).unwrap_or(0);
        let (i, j) = (place(first), place(last));
        for (_, n) in &order[i.min(j)..=i.max(j)] {
            scope(n, &mut out);
        }
        return Ok(out);
    }
    for t in text.split(',') {
        scope(node(s, t.trim())?, &mut out);
    }
    Ok(out)
}
