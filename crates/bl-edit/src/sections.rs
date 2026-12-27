//! Sections moved, copied, deleted and put in with everything in them
//! (M6 piece 10): the clips and takes of every track, hidden ones too, the
//! lanes, the tempo and meter changes.
//!
//! What goes where is a [`bl_model::Arrangement`]. This goes through
//! [`OnTimeline::ALL`] to put it in, one kind of thing after the other, as
//! one undo step.

use crate::writing::moved::{arranged, law};
use bl_model::{
    freeze::is_fresh, Arrangement, Block, ModelError, NodeId, OnTimeline, Project, ProjectSnapshot,
    Result, Section, SectionId, Strip, TempoMap, CLIP_COLOURS, MAX_TICK, TICKS_PER_QUARTER,
};

/// What came of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Arranged {
    /// The section it was about, or the new one. `None` when one's deleted.
    pub section: Option<SectionId>,
    /// Nothing had to be done: it was there already.
    pub still: bool,
    /// Tracks and buses whose freeze no longer fits, so they play live. It
    /// fits again when all is back as it was.
    pub thawed: Vec<NodeId>,
}

fn no(why: impl Into<String>) -> ModelError {
    ModelError::Invalid(why.into())
}

fn found(p: &Project, id: &SectionId) -> Result<Section> {
    let all = p.sections();
    let one = all.into_iter().find(|s| s.id == *id);
    one.ok_or_else(|| no("there's no such section"))
}

/// Why nothing can come between two halves of a section.
fn between(all: &[Section], at: i64, own: Option<&SectionId>) -> Result<()> {
    let over = |s: &&Section| s.from < at && at < s.to && Some(&s.id) != own;
    match all.iter().find(over) {
        Some(s) => Err(no(format!(
            "that's in the middle of \"{}\": it can go before it or after it",
            s.name
        ))),
        None => Ok(()),
    }
}

/// Put a song in another order, all of it, as one undo step.
pub fn arrange(p: &mut Project, blocks: &[Block]) -> Result<Vec<NodeId>> {
    arrange_and(p, blocks, |_| Ok(())).map(|(thawed, ())| thawed)
}

fn arrange_and<T>(
    p: &mut Project,
    blocks: &[Block],
    then: impl FnOnce(&mut Project) -> Result<T>,
) -> Result<(Vec<NodeId>, T)> {
    let a = p.arrangement(blocks)?;
    let out = p.arrange(&a, |p| {
        for kind in OnTimeline::ALL {
            match kind {
                OnTimeline::Clips => p.arrange_clips(&a).map(drop)?,
                OnTimeline::Takes => p.arrange_takes(&a).map(drop)?,
                OnTimeline::Lanes => arrange_lanes(p, &a)?,
                OnTimeline::Tempo => p.arrange_tempo(&a)?,
                OnTimeline::Meters => p.arrange_meters(&a)?,
                OnTimeline::Sections => p.arrange_sections(&a)?,
                // The cycle and punch stay, and a freeze says by itself that
                // it no longer fits.
                OnTimeline::Ranges | OnTimeline::Freezes => {}
            }
        }
        then(p)
    })?;
    Ok((thawed(a.song(), p), out))
}

fn arrange_lanes(p: &mut Project, a: &Arrangement) -> Result<()> {
    let song = a.song();
    let nodes = song.walk();
    let master = song.master_lanes.iter().map(|l| (Strip::Master, None, l));
    let on = |n| {
        let n: &bl_model::NodeSnapshot = n;
        n.lanes.iter().map(move |l| (Strip::Node(n.id), Some(n), l))
    };
    let all = master.chain(nodes.iter().flat_map(|(_, n)| on(n)));
    let mut changed = Vec::new();
    for (strip, node, lane) in all {
        let now = arranged(
            &lane.points,
            law(node, lane),
            &song.tempo,
            a.map(),
            a.landings(),
        );
        if *now != *lane.points {
            changed.push((strip, lane.target.clone(), now));
        }
    }
    p.rewrite_lanes(&changed)
}

/// What was frozen and fresh, and no longer is.
pub(crate) fn thawed(before: &ProjectSnapshot, p: &Project) -> Vec<NodeId> {
    let was = before.walk();
    let mut frozen = was
        .iter()
        .filter(|(_, n)| n.frozen.is_some() && is_fresh(before, n))
        .peekable();
    if frozen.peek().is_none() {
        return Vec::new();
    }
    let now = p.snapshot();
    let stale = |id: NodeId| now.find(id).is_some_and(|n| !is_fresh(&now, n));
    frozen.map(|(_, n)| n.id).filter(|id| stale(*id)).collect()
}

/// Take a section to just before what's at `to` (a tick of the song as it
/// is). What was between closes up, and what's there makes room.
pub fn move_section(p: &mut Project, id: &SectionId, to: i64) -> Result<Arranged> {
    let s = found(p, id)?;
    let (a, b) = (s.from, s.to);
    if !(0..=bl_model::MAX_TICK).contains(&to) {
        return Err(no("that place isn't in the song"));
    }
    if (a..=b).contains(&to) {
        return Ok(Arranged {
            section: Some(id.clone()),
            still: true,
            thawed: Vec::new(),
        });
    }
    between(&p.sections(), to, Some(id))?;
    let old = |from, to| Block::Old { from, to };
    let blocks = if to > b {
        [old(0, a), old(b, to), old(a, b), old(to, Block::END)]
    } else {
        [old(0, to), old(a, b), old(to, a), old(b, Block::END)]
    };
    Ok(Arranged {
        section: Some(id.clone()),
        still: false,
        thawed: arrange(p, &blocks)?,
    })
}

/// The section once more, right after itself.
pub fn duplicate_section(p: &mut Project, id: &SectionId) -> Result<Arranged> {
    let s = found(p, id)?;
    let old = |from, to| Block::Old { from, to };
    let blocks = [old(0, s.to), old(s.from, s.to), old(s.to, Block::END)];
    let thawed = arrange(p, &blocks)?;
    let copy = p.sections().into_iter().find(|c| c.from == s.to);
    Ok(Arranged {
        section: copy.map(|c| c.id),
        still: false,
        thawed,
    })
}

/// The section with everything in it. What comes after closes up.
pub fn delete_section(p: &mut Project, id: &SectionId) -> Result<Arranged> {
    let s = found(p, id)?;
    let old = |from, to| Block::Old { from, to };
    Ok(Arranged {
        section: None,
        still: false,
        thawed: arrange(p, &[old(0, s.from), old(s.to, Block::END)])?,
    })
}

/// A new section of `length` empty ticks at `at`; what's there moves on.
pub fn insert_section(p: &mut Project, at: i64, length: i64, name: &str) -> Result<Arranged> {
    let all = p.sections();
    between(&all, at, None)?;
    if length < 1 {
        return Err(no("a section has to end after it starts"));
    }
    let old = |from, to| Block::Old { from, to };
    let blocks = [old(0, at), Block::Empty { length }, old(at, Block::END)];
    let colour = next_colour(&all, name);
    let (thawed, id) = arrange_and(p, &blocks, |p| {
        p.add_section(at, at.saturating_add(length), name, colour)
    })?;
    Ok(Arranged {
        section: Some(id),
        still: false,
        thawed,
    })
}

/// The tick a bar starts at.
pub fn bar_start(map: &TempoMap, bar: i64) -> i64 {
    let bar = bar.clamp(1, bl_model::MAX_METER_BAR);
    let at = (map.bar_quarter(bar) * TICKS_PER_QUARTER as f64).round() as i64;
    at.clamp(0, MAX_TICK)
}

/// The bar a tick is in.
pub fn bar_of(map: &TempoMap, tick: i64) -> i64 {
    map.bar_beat(bl_model::quarters(tick)).bar
}

/// The bar line nearest to a tick.
pub fn nearest_bar(map: &TempoMap, tick: i64) -> i64 {
    let bar = bar_of(map, tick);
    let (a, b) = (bar_start(map, bar), bar_start(map, bar + 1));
    if tick - a <= b - tick {
        a
    } else {
        b
    }
}

/// Where a section dragged to a tick lands: on the nearest bar line, or at
/// the nearer end of the section that's there. `None` where it's at already.
pub fn landing(all: &[Section], id: &SectionId, tick: i64, map: &TempoMap) -> Option<i64> {
    let own = all.iter().find(|s| s.id == *id)?;
    let nearer = |s: &Section, at: i64| {
        if at - s.from < s.to - at {
            s.from
        } else {
            s.to
        }
    };
    let inside = |at: i64| all.iter().find(|s| s.from < at && at < s.to && s.id != *id);
    let to = match inside(tick) {
        Some(s) => nearer(s, tick),
        None => {
            let bar = nearest_bar(map, tick);
            inside(bar).map_or(bar, |s| nearer(s, tick))
        }
    };
    (!(own.from..=own.to).contains(&to)).then_some(to)
}

/// Eight bars for a new section from the bar a tick is in, or from the end of
/// the section that's there; fewer when another one starts sooner.
pub fn room(all: &[Section], tick: i64, map: &TempoMap) -> (i64, i64) {
    let mut from = bar_start(map, bar_of(map, tick));
    for s in all {
        if s.from <= from && from < s.to {
            from = s.to;
        }
    }
    let to = bar_start(map, bar_of(map, from) + 8);
    let next = all.iter().map(|s| s.from).find(|at| *at > from);
    (from, next.map_or(to, |n| n.min(to)))
}

/// A name no section has yet.
pub fn new_name(all: &[Section]) -> String {
    let taken = |n: &String| all.iter().any(|s| s.name.trim().eq_ignore_ascii_case(n));
    let mut names = (1..=all.len() + 1).map(|i| format!("Section {i}"));
    names
        .find(|n| !taken(n))
        .unwrap_or_else(|| "Section".into())
}

/// The colour for a new section: that of others with its name, else the one
/// after the last one's.
pub fn next_colour(all: &[Section], name: &str) -> u8 {
    let name = name.trim();
    let same = all
        .iter()
        .find(|s| s.name.trim().eq_ignore_ascii_case(name));
    if let Some(s) = same.filter(|s| !name.is_empty() && s.colour > 0) {
        return s.colour;
    }
    let used = |c: &u8| !all.iter().any(|s| s.colour == *c);
    let most = CLIP_COLOURS.len() as u8;
    let last = all.last().map_or(0, |s| s.colour);
    (1..=most).find(used).unwrap_or(last % most + 1)
}

#[cfg(test)]
mod tests;
