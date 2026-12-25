//! Automation follows clips (plan §2v): what the lanes of a track do under a
//! clip goes where the clip goes, and with one that's taken out it's taken
//! out too.
//!
//! What plays under a clip is the same where it lands, and what's outside
//! both stretches stays. On another track the same setting takes it: the
//! fader, a send to the same bus, or the same plugin; where there's none the
//! lane stays where it was.

use crate::lanes::{self, plugins};
use crate::writer::own_value;
use crate::writing::cuts::{patched, Laid, Patch};
use bl_dsp::automation::Travel;
use bl_model::{
    find_lane, Clip, Lane, LaneTarget, NodeId, NodeSnapshot, Project, ProjectSnapshot, Strip,
    Written,
};
use std::collections::HashMap;

/// A stretch of a track (in samples) and what became of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Carried {
    pub track: NodeId,
    pub from: i64,
    pub to: i64,
    /// Where it went, if it's still anywhere.
    pub goes: Option<(NodeId, i64, i64)>,
    /// It's a copy that went.
    pub stays: bool,
    /// It keeps its seconds there, and not its beats.
    pub by_time: bool,
}

/// What became of the clips between two states of a song: those that were
/// moved and those that are gone. Not those that were only made shorter or
/// longer.
pub fn moved(before: &ProjectSnapshot, after: &ProjectSnapshot) -> Vec<Carried> {
    let all = |s: &ProjectSnapshot| -> Vec<(NodeId, Clip)> {
        let on = |n: &NodeSnapshot| {
            n.clips
                .iter()
                .map(|c| (n.id, c.clone()))
                .collect::<Vec<_>>()
        };
        s.walk().into_iter().flat_map(|(_, n)| on(n)).collect()
    };
    let now = all(after);
    let now: HashMap<_, _> = now.iter().map(|(t, c)| (&c.id, (*t, c))).collect();
    let mut out = Vec::new();
    for (track, c) in all(before) {
        let goes = match now.get(&c.id) {
            Some((t, n)) if (*t, n.start) != (track, c.start) => Some((*t, n.start, n.end())),
            Some(_) => continue,
            None => None,
        };
        out.push(Carried {
            track,
            from: c.start,
            to: c.end(),
            goes,
            stays: false,
            by_time: c.own_time.is_some(),
        });
    }
    out
}

/// The same setting on another track.
fn there(target: &LaneTarget, from: &NodeSnapshot, to: &NodeSnapshot) -> Option<LaneTarget> {
    match target {
        LaneTarget::Fader | LaneTarget::Pan | LaneTarget::Mute => Some(target.clone()),
        LaneTarget::Send(bus) => to
            .sends
            .iter()
            .any(|s| s.to == *bus)
            .then(|| target.clone()),
        LaneTarget::Plugin { uid, param } => {
            // The nth compressor for the nth compressor.
            let kind = &lanes::plugin_of(target, plugins(from))?.kind;
            let nth = plugins(from)
                .filter(|i| i.kind == *kind)
                .position(|i| i.uid == *uid)?;
            let other = plugins(to).filter(|i| i.kind == *kind).nth(nth)?;
            (!other.uid.is_empty()).then(|| LaneTarget::plugin(&other.uid, param))
        }
    }
}

/// What the lanes do when stretches of their tracks go elsewhere.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Followed {
    /// To be written in the same undo step.
    pub writes: Vec<Written>,
    /// Lanes that stayed: where the clip went there's no such setting.
    pub stayed: Vec<(NodeId, LaneTarget)>,
}

struct From<'a> {
    node: &'a NodeSnapshot,
    lane: &'a Lane,
    laid: Laid<'a>,
}

/// See [`Followed`]. `s` is the song before any of it, `p` the project it's
/// about.
pub fn follow(p: &Project, s: &ProjectSnapshot, all: &[Carried]) -> Followed {
    let map = &*s.tempo;
    let mut from: HashMap<NodeId, Vec<From>> = HashMap::new();
    for c in all {
        from.entry(c.track).or_insert_with(|| {
            let Some(n) = s.find(c.track) else {
                return Vec::new();
            };
            let one = |lane| {
                let lane: &Lane = lane;
                let travel = lanes::travel(&lane.target, plugins(n))?;
                (!lane.points.is_empty()).then(|| From {
                    node: n,
                    lane,
                    laid: Laid::new(&lane.points, travel, 0.0, map),
                })
            };
            n.lanes.iter().filter_map(one).collect()
        });
    }
    let mut out = Followed::default();
    // What's taken out first: what's laid in goes over it.
    let mut keys: Vec<(NodeId, LaneTarget)> = Vec::new();
    let mut by_key: HashMap<(NodeId, LaneTarget), [Vec<Patch>; 2]> = HashMap::new();
    let mut put = |key: (NodeId, LaneTarget), which: usize, patch| {
        let e = by_key.entry(key.clone()).or_insert_with(|| {
            keys.push(key);
            Default::default()
        });
        e[which].push(patch);
    };
    let grain = |at: i64| map.grain_at(at.max(0));
    for c in all {
        for f in from.get(&c.track).into_iter().flatten() {
            let target = &f.lane.target;
            let same = c.goes.is_none_or(|g| g.0 == c.track);
            if c.goes == Some((c.track, c.from, c.to)) || (same && f.laid.is_still()) {
                continue;
            }
            let to = match c.goes {
                None => None,
                Some((t, a, b)) => {
                    let target = if same {
                        Some(target.clone())
                    } else {
                        s.find(t).and_then(|n| there(target, f.node, n))
                    };
                    let Some(target) = target else {
                        let one = (c.track, f.lane.target.clone());
                        if !out.stayed.contains(&one) {
                            out.stayed.push(one);
                        }
                        continue;
                    };
                    Some(((t, target), a, b))
                }
            };
            let (x, y) = (grain(c.from), grain(c.to));
            if !c.stays {
                let gone = Patch {
                    from: x,
                    to: y,
                    of: None,
                    by_time: false,
                };
                put((c.track, target.clone()), 0, gone);
            }
            if let Some((key, a, b)) = to {
                let laid = Patch {
                    from: grain(a),
                    to: grain(b),
                    of: Some((&f.laid, x, y)),
                    by_time: c.by_time,
                };
                put(key, 1, laid);
            }
        }
    }
    for key in keys {
        let Some([gone, laid]) = by_key.remove(&key) else {
            continue;
        };
        let (id, target) = key;
        let strip = Strip::Node(id);
        let Some(n) = s.find(id) else { continue };
        let Some(travel) = lanes::travel(&target, plugins(n)) else {
            continue;
        };
        let points = find_lane(&n.lanes, &target).map_or(&[][..], |l| &l.points);
        let own = || own_value(p, strip, &target).unwrap_or_else(|| first(&laid, &travel));
        let own = if points.is_empty() { own() } else { 0.0 };
        let lane = Laid::new(points, travel, own, map);
        let spans = patched(&lane, &[gone, laid.clone()].concat());
        if !spans.is_empty() {
            out.writes.push(Written {
                strip,
                target,
                spans,
            });
        }
    }
    out
}

/// For a setting that nobody but its plugin knows the value of: what's laid
/// in first.
fn first(laid: &[Patch], travel: &Travel) -> f64 {
    laid.first()
        .and_then(|p| p.of)
        .map_or(0.0, |(l, a, _)| l.value_for(a, travel))
}

#[cfg(test)]
mod tests;
