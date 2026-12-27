//! Clips and takes in an arrangement: what a stretch holds goes with it,
//! what reaches across its edge is cut there, and cuts heal.
//!
//! All of it is worked out before anything is written. A clip that's healed
//! into another is taken out as it was, never changed first: Undo would lose
//! the change (docs/notes.md, "Song and undo").
//!
//! A clip that's placed in samples goes as far as its stretch's first sample
//! does, so all in a stretch stay as they were to each other. Where a bar
//! isn't a whole number of samples, two stretches can then meet with a
//! sample between them or shared; nothing of a clip is lost by it.

use super::{no, Arrangement, Block, Landing};
use crate::clips::{clip_id_of, shift_points};
use crate::clips::{container_clip_id, read_clip, write_clip, write_new_clip, write_start};
use crate::{notes, quarters, Clip, Fade, Project, Repeat, Result, TempoMap, GRAINS_PER_TICK};
use loro::{LoroList, LoroMap, LoroValue, ValueOrContainer};
use std::collections::{HashMap, HashSet};

/// A part of a clip an arrangement cut has this: the loop the whole had, as
/// `[from, length]` in the clip's own units, and whether it was cut at the
/// part's start.
const SEAM: &str = "seam";

/// Most clips one track or take can come to.
const MOST: usize = 100_000;

/// A clip that reaches less than this past an edge isn't cut there: it goes
/// with the side that has more of it. About a millisecond.
fn sliver(musical: bool, rate: u32) -> i64 {
    if musical {
        2 * GRAINS_PER_TICK
    } else {
        i64::from(rate / 1_000).max(1)
    }
}

/// Where a clip starts and ends in its own units: grains for one that
/// follows the song, samples for any other.
fn ends(c: &Clip) -> (i64, i64) {
    c.place.map_or((c.start, c.end()), |p| (p.at, p.end()))
}

fn unit(tick: i64, musical: bool, map: &TempoMap) -> i64 {
    if musical {
        tick.saturating_mul(GRAINS_PER_TICK)
    } else {
        map.sample(quarters(tick))
    }
}

/// What a clip was cut from, for when it heals. A part shorter than the loop
/// no longer says itself that there was one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seam {
    repeat: Repeat,
    /// It was cut at its start, and so may belong to what ends there.
    starts: bool,
}

/// The loop a clip has in its own units.
fn loop_of(c: &Clip) -> Repeat {
    c.place.map_or(c.repeat, |p| p.repeat)
}

/// A part of a clip where it comes to lie.
struct Part {
    clip: Clip,
    /// Which of the list's clips it's of.
    of: usize,
    /// It is that clip still, and not a new one.
    kept: bool,
    /// Something but its place has changed.
    cut: bool,
    moved: bool,
    seam: Option<Seam>,
    gone: bool,
}

/// One clip's part in one stretch, if it has any: with whether it was cut at
/// its start and at its end. `first` is the edge that comes to the song's
/// start: a clip that begins a hair before it is cut, as there's no room there.
fn within(
    c: &Clip,
    (x, y): (i64, i64),
    map: &TempoMap,
    first: Option<i64>,
) -> Option<(Clip, bool, bool)> {
    let musical = c.place.is_some();
    let (s, e) = ends(c);
    let least = sliver(musical, map.rate());
    let at = |tick: i64| unit(tick, musical, map);
    // Which side of an edge it's on, or both.
    let side = |tick: i64, edge: i64| {
        let (before, after) = (edge - s, e - edge);
        match () {
            () if before <= 0 => (false, true),
            () if after <= 0 => (true, false),
            () if before < after && first == Some(tick) => (true, true),
            () if before.min(after) <= least => (before >= after, before < after),
            () => (true, true),
        }
    };
    let (from, to) = (at(x), at(y));
    let (out, inside) = side(x, from);
    if !inside {
        return None;
    }
    let (here, on) = if y == Block::END {
        (true, false)
    } else {
        side(y, to)
    };
    if !here {
        return None;
    }
    let split = |c: &Clip, tick: i64| {
        if !musical {
            return c.split_at(at(tick), map);
        }
        // Only how a fade is shared out goes by the sample.
        let heard = map.sample(quarters(tick));
        let heard = heard.clamp(c.start + 1, (c.end() - 1).max(c.start + 1));
        c.split_at_grain(at(tick), heard, map)
    };
    let mut part = c.clone();
    if out {
        part = split(&part, x).1;
    }
    if on {
        part = split(&part, y).0;
    }
    Some((part, out, on))
}

/// The same clip where its stretch comes to lie. A place between samples
/// rounds, so a splinter goes by the edge it's at: by the other one it could
/// come to lie past it.
fn carry(c: &mut Clip, l: &Landing, (x, y): (i64, i64), a: &Arrangement) {
    let (old, new) = (&a.time.map, &a.map);
    let musical = c.place.is_some();
    let by = |edge: i64| unit(l.at + (edge - x), musical, new) - unit(edge, musical, old);
    let at_the_end = !musical
        && y != Block::END
        && c.length <= sliver(false, old.rate())
        && unit(y, false, old) - c.end() < c.start - unit(x, false, old);
    let by = by(if at_the_end { y } else { x });
    match &mut c.place {
        Some(p) => {
            p.at += by;
            c.sit(new);
        }
        None => c.start += by,
    }
}

/// Fades that were one before a cut went through them.
fn one_fade(first: Fade, then: Fade, all_of_first: bool) -> Fade {
    if first.length == 0 || !all_of_first || then.length == 0 {
        return if first.length > 0 { first } else { then };
    }
    Fade {
        length: first.length + then.length,
        ..first
    }
}

/// Two parts counted in one unit as the one they were.
fn whole(l: &Clip, r: &Clip, was: Repeat) -> Clip {
    let mut w = l.clone();
    w.length = l.length + r.length;
    w.repeat = was;
    w.fade_in = l.fade_in;
    if r.fade_in.length > 0 {
        w.fade_in = one_fade(l.fade_in, r.fade_in, l.fade_in.length == l.length);
        let (a, b) = (l.fade_in.span()[0], r.fade_in.span()[1]);
        w.fade_in.part = (b - a < 1.0).then_some([a, b]);
    }
    w.fade_out = r.fade_out;
    if l.fade_out.length > 0 {
        w.fade_out = one_fade(r.fade_out, l.fade_out, r.fade_out.length == r.length);
        let (a, b) = (r.fade_out.span()[0], l.fade_out.span()[1]);
        w.fade_out.part = (b - a < 1.0).then_some([a, b]);
    }
    let after = r.gain_points.iter().map(|p| {
        let mut p = *p;
        p.at += l.length;
        p
    });
    w.gain_points.extend(after);
    w.gain_points.sort_by_key(|p| p.at);
    w.gain_points.dedup_by_key(|p| p.at);
    w.settle();
    shift_points(&mut w.gain_points, 0, w.length);
    w
}

fn alike(a: Fade, b: Fade) -> bool {
    let near = |i: usize| (a.span()[i] - b.span()[i]).abs() < 0.01;
    a.length == b.length && (a.length == 0 || a.shape == b.shape) && near(0) && near(1)
}

/// The clip two parts are of, if they still are: cut again where they meet
/// it gives the same two.
fn healed(l: &Clip, r: &Clip, was: Repeat, map: &TempoMap) -> Option<Clip> {
    let same = (
        l.muted,
        l.colour,
        l.layer,
        &l.stretch,
        l.own_time,
        &l.from_take,
    ) == (
        r.muted,
        r.colour,
        r.layer,
        &r.stretch,
        r.own_time,
        &r.from_take,
    ) && l.asset == r.asset
        && l.gain_db == r.gain_db
        && l.patches == r.patches
        && l.recorded == r.recorded
        && l.notes == r.notes;
    if !same || l.place.is_some() != r.place.is_some() || ends(l).1 != ends(r).0 {
        return None;
    }
    let w = match (l.lane(), r.lane()) {
        (Some(a), Some(b)) => {
            let mut w = l.clone();
            w.set_lane(&whole(&a, &b, was), map);
            w
        }
        _ => whole(l, r, was),
    };
    if !w.loop_ok() && w.place.is_none() {
        return None;
    }
    let (a, b) = match w.place {
        Some(_) => w.split_at_grain(ends(r).0, r.start, map),
        None => w.split_at(r.start, map),
    };
    let still = |x: &Clip, y: &Clip| {
        let of = |c: &Clip| (c.start, c.length, c.offset, c.repeat, c.place);
        let shape = |c: &Clip| {
            c.lane()
                .map(|l| (l.fade_in.length, l.fade_out.length, l.gain_points))
        };
        of(x) == of(y)
            && alike(x.fade_in, y.fade_in)
            && alike(x.fade_out, y.fade_out)
            && x.gain_points == y.gain_points
            && shape(x) == shape(y)
    };
    (still(&a, l) && still(&b, r)).then_some(w)
}

/// Put parts that belong together back together, from the first on.
fn heal(parts: &mut [Part], map: &TempoMap) {
    let mut cut: Vec<usize> = (0..parts.len())
        .filter(|&i| parts[i].seam.is_some_and(|s| s.starts))
        .collect();
    if cut.is_empty() {
        return;
    }
    cut.sort_by_key(|&i| (ends(&parts[i].clip).0, i));
    let key = |c: &Clip, at: i64| (c.place.is_some(), at);
    let mut ending: HashMap<(bool, i64), Vec<usize>> = HashMap::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        ending
            .entry(key(&p.clip, ends(&p.clip).1))
            .or_default()
            .push(i);
    }
    for r in cut {
        let Some(Seam { repeat: was, .. }) = parts[r].seam else {
            continue;
        };
        let here = key(&parts[r].clip, ends(&parts[r].clip).0);
        let Some(there) = ending.get_mut(&here) else {
            continue;
        };
        let one = there.iter().enumerate().find_map(|(n, &l)| {
            let whole = healed(&parts[l].clip, &parts[r].clip, was, map)?;
            Some((n, l, whole))
        });
        let Some((n, l, whole)) = one else { continue };
        there.remove(n);
        let end = key(&whole, ends(&whole).1);
        if let Some(there) = ending.get_mut(&end) {
            there.retain(|i| *i != r);
        }
        ending.entry(end).or_default().push(l);
        let left = parts[l].seam.filter(|s| s.starts);
        let short = (loop_of(&whole) != was).then_some(Seam {
            repeat: was,
            starts: false,
        });
        parts[l].seam = left.or(short);
        parts[l].clip = whole;
        parts[l].cut = true;
        parts[r].gone = true;
    }
}

fn read_seam(m: &LoroMap) -> Option<Seam> {
    let LoroValue::List(f) = crate::value(m, SEAM)? else {
        return None;
    };
    let [LoroValue::I64(from), LoroValue::I64(length), LoroValue::Bool(starts)] = f.as_slice()
    else {
        return None;
    };
    (*from >= 0 && *length >= 0).then_some(Seam {
        repeat: Repeat {
            from: *from,
            length: *length,
        },
        starts: *starts,
    })
}

fn write_seam(m: &LoroMap, s: Seam) -> Result<()> {
    let Repeat { from, length } = s.repeat;
    let v = vec![
        LoroValue::I64(from),
        LoroValue::I64(length),
        LoroValue::Bool(s.starts),
    ];
    Ok(m.insert(SEAM, v)?)
}

impl Arrangement {
    /// Every part of these clips, where it comes to lie. `seams` are theirs.
    fn parts(&self, clips: &[Clip], seams: &[Option<Seam>]) -> Vec<Part> {
        let old = &self.time.map;
        let mut out = Vec::with_capacity(clips.len());
        for (of, c) in clips.iter().enumerate() {
            let own = seams[of];
            let was = match (loop_of(c), own) {
                (r, Some(s)) if r == Repeat::default() => s.repeat,
                (r, _) => r,
            };
            let mut here = Vec::with_capacity(2);
            let first = self.landings.iter().find(|l| l.at == 0);
            let first = first.and_then(|l| l.of).map(|(x, _)| x);
            for l in &self.landings {
                let Some((x, y)) = l.of else { continue };
                let Some((mut clip, out, on)) = within(c, (x, y), old, first) else {
                    continue;
                };
                let from = ends(&clip).0;
                carry(&mut clip, l, (x, y), self);
                let starts = out || own.is_some_and(|s| s.starts);
                let seam = if !out && !on {
                    own
                } else {
                    let told = starts || loop_of(&clip) != was;
                    told.then_some(Seam {
                        repeat: was,
                        starts,
                    })
                };
                here.push((
                    (l.copy, from),
                    Part {
                        moved: ends(&clip) != ends(c) || clip.start != c.start,
                        clip,
                        of,
                        kept: false,
                        cut: out || on,
                        seam,
                        gone: false,
                    },
                ));
            }
            here.sort_by_key(|p| p.0);
            // One that's only in a copied stretch is what came after it.
            if let Some(first) = here.first_mut() {
                first.1.kept = true;
            }
            out.extend(here.into_iter().map(|p| p.1));
        }
        out
    }
}

/// The clips' maps in a list, with where each is.
fn maps(list: &LoroList) -> Vec<(usize, LoroMap)> {
    (0..list.len())
        .filter_map(|i| match list.get(i) {
            Some(ValueOrContainer::Container(loro::Container::Map(m))) => Some((i, m)),
            _ => None,
        })
        .collect()
}

impl Project {
    /// The clips of every track in the arrangement's order. Returns how many
    /// were moved, cut or copied.
    pub fn arrange_clips(&mut self, a: &Arrangement) -> Result<usize> {
        let mut n = 0;
        for (_, node) in a.song.walk() {
            if !node.clips.is_empty() {
                let list = self.clip_list(node.id, false)?;
                n += self.arrange_list(&list, &node.clips, a)?;
            }
        }
        Ok(n)
    }

    /// The clips of every take likewise: a take still says what was played
    /// where the playlist has it.
    pub fn arrange_takes(&mut self, a: &Arrangement) -> Result<usize> {
        let mut n = 0;
        for (_, node) in a.song.walk().into_iter().filter(|n| !n.1.takes.is_empty()) {
            let mut all = crate::takes::take_maps(&self.meta(node.id)?);
            all.sort_by(|a, b| a.0.cmp(&b.0));
            for (id, m) in all {
                let take = node.takes.iter().find(|t| t.id == id);
                let list = m.get("clips");
                if let (Some(t), Some(ValueOrContainer::Container(loro::Container::List(l)))) =
                    (take, list)
                {
                    n += self.arrange_list(&l, &t.clips, a)?;
                }
            }
        }
        Ok(n)
    }

    fn arrange_list(&self, list: &LoroList, have: &[Clip], a: &Arrangement) -> Result<usize> {
        // Nothing to do for a list that ends before anything changes.
        let first = a.landings.first().and_then(|l| l.of);
        let others = a.landings.iter().skip(1).filter_map(|l| l.of);
        let still = others.map(|of| of.0).min();
        if let (Some((0, y)), Some(x)) = (first, still) {
            let y = y.min(x);
            let grain = unit(y, true, &a.time.map);
            let sample = unit(y, false, &a.time.map);
            let before = |c: &Clip| ends(c).1 <= if c.place.is_some() { grain } else { sample };
            if have.iter().all(before) {
                return Ok(0);
            }
        }
        // The song's clips are its list's, but for ones that can't be read.
        let mut all = maps(list);
        let mut read = Vec::new();
        let have = if all.len() == have.len() && list.len() == have.len() {
            have
        } else {
            let shown: HashSet<&crate::ClipId> = have.iter().map(|c| &c.id).collect();
            all.retain(|(_, m)| shown.contains(&clip_id_of(m)));
            all.retain(|(_, m)| {
                let c = read_clip(m, &a.time);
                let ok = c.is_some();
                read.extend(c);
                ok
            });
            &read[..]
        };
        let seams: Vec<Option<Seam>> = all.iter().map(|(_, m)| read_seam(m)).collect();
        let mut parts = a.parts(have, &seams);
        heal(&mut parts, &a.map);
        if parts.len() > MOST.max(have.len()) {
            return Err(no(format!("a track holds at most {MOST} clips")));
        }
        let mut of: Vec<Vec<&Part>> = have.iter().map(|_| Vec::new()).collect();
        for p in parts.iter().filter(|p| !p.gone) {
            of[p.of].push(p);
        }
        let mut n = 0;
        // The last in the list first: the others stay where they are.
        for ((index, map), parts) in all.iter().zip(&of).rev() {
            for p in parts.iter().filter(|p| !p.kept).rev() {
                let m = list.insert_container(index + 1, LoroMap::new())?;
                m.insert("id", container_clip_id(&m).0.as_str())?;
                write_new_clip(&m, &p.clip)?;
                notes::write_all_notes(&m, &p.clip.notes)?;
                if let Some(s) = p.seam {
                    write_seam(&m, s)?;
                }
                n += 1;
            }
            let Some(p) = parts.iter().find(|p| p.kept) else {
                list.delete(*index, 1)?;
                n += 1;
                continue;
            };
            n += usize::from(p.cut || p.moved);
            match p.seam {
                s if s == seams[p.of] => {}
                Some(s) => write_seam(map, s)?,
                None => map.delete(SEAM)?,
            }
            if p.cut {
                write_clip(map, &p.clip)?;
            } else if p.moved {
                write_start(map, &p.clip)?;
            }
        }
        Ok(n)
    }
}
