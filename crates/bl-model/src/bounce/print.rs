//! The song a print is rendered from: a copy of the real one in which only
//! what's printed reaches the main mix. The engine plays it like any song,
//! so mutes, solos, sends, sidechains and delays are what they are in yours.
//! It's plain data worked out from plain data: nothing here is ever saved.
//!
//! What's printed stands at the top, at unity. Everything it takes to make
//! that sound (what feeds it, what keys its plugins) is in a stack beside it
//! that's turned all the way down. The rest is left out.

use crate::{
    can_go, freeze, Clip, Input, Lane, LaneTarget, NodeId, NodeKind, NodeSnapshot, Output,
    ProjectSnapshot,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Ids no real node has: the stack that's turned down, and the bus that
/// catches what goes to another bus.
const REST: NodeId = made_up(0);
const TAP: NodeId = made_up(1);

const fn made_up(counter: i32) -> NodeId {
    NodeId {
        peer: u64::MAX,
        counter,
    }
}

/// What a print has in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    /// The strip's sound, before its fader.
    Strip,
    /// What the tracks inside it send to this bus outside it.
    To(NodeId),
    /// This track after its fader, as the plugins outside hear it that it
    /// keys.
    Key(NodeId),
}

/// For a bounce of some of them, each track's clips: those that don't count
/// are muted, not gone, since the pieces of a cut clip that follows the song
/// share one stretched sound. None for all of them, as they are.
pub(super) type Only = Option<HashMap<NodeId, Vec<Clip>>>;

/// Which frozen tracks play their freeze in a print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Freezes {
    Played,
    /// All but the strip itself: it's being frozen again.
    ButItsOwn,
    /// None: what a freeze would be made of.
    Ignored,
}

/// The song's nodes and how sound goes between them.
pub(super) struct Routes<'a> {
    snap: &'a ProjectSnapshot,
    nodes: Vec<&'a NodeSnapshot>,
    parents: Vec<Option<usize>>,
    /// The bus its output is set to, if it goes there.
    outs: Vec<Option<usize>>,
    /// Its own switch and that of every stack above it.
    on: Vec<bool>,
    by_id: HashMap<NodeId, usize>,
}

impl<'a> Routes<'a> {
    pub(super) fn new(snap: &'a ProjectSnapshot) -> Routes<'a> {
        let mut r = Routes {
            snap,
            nodes: Vec::new(),
            parents: Vec::new(),
            outs: Vec::new(),
            on: Vec::new(),
            by_id: HashMap::new(),
        };
        let mut above: Vec<usize> = Vec::new();
        for (depth, n) in snap.walk() {
            above.truncate(depth);
            let parent = above.last().copied();
            let i = r.nodes.len();
            r.on.push(n.on(parent.is_none_or(|p| r.on[p])));
            r.nodes.push(n);
            r.parents.push(parent);
            r.by_id.insert(n.id, i);
            above.push(i);
        }
        for (i, n) in r.nodes.iter().enumerate() {
            let bus = match n.output {
                Output::Bus(b) => r.index(b).filter(|&k| k != i),
                Output::Main => None,
            };
            let goes = |k: &usize| can_go(n.kind, r.nodes[*k].kind);
            r.outs.push(bus.filter(goes));
        }
        r
    }

    pub(super) fn index(&self, id: NodeId) -> Option<usize> {
        self.by_id.get(&id).copied()
    }

    pub(super) fn node(&self, i: usize) -> &'a NodeSnapshot {
        self.nodes[i]
    }

    pub(super) fn is_on(&self, i: usize) -> bool {
        self.on[i]
    }

    /// Where its output goes: a bus, or the stack it's in. None is the main
    /// mix.
    fn next(&self, i: usize) -> Option<usize> {
        self.outs[i].or(self.parents[i])
    }

    fn is_in(&self, i: usize, top: usize) -> bool {
        let mut at = Some(i);
        while let Some(k) = at {
            if k == top {
                return true;
            }
            at = self.parents[k];
        }
        false
    }

    /// Everything in it, itself first.
    pub(super) fn scope(&self, top: usize) -> Vec<usize> {
        // Depth first: they follow it, up to the first that isn't in it.
        let inside = (top + 1..self.nodes.len()).take_while(|&i| self.is_in(i, top));
        std::iter::once(top).chain(inside).collect()
    }

    fn sends_to(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes[i].sends.iter().filter_map(|s| self.index(s.to))
    }

    fn keys_of(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let keys = self.nodes[i].inserts.iter().filter_map(|x| x.sidechain);
        keys.filter_map(|k| self.index(k)).filter(move |&k| k != i)
    }

    /// The busses outside `scope` that what's inside it (not itself) plays
    /// to, in song order.
    pub(super) fn plays_out(&self, scope: &[usize]) -> Vec<usize> {
        let inside: HashSet<usize> = scope.iter().copied().collect();
        let mut out: Vec<usize> = Vec::new();
        for &i in scope.iter().skip(1).filter(|&&i| self.on[i]) {
            let there = self.sends_to(i).chain(self.outs[i]);
            out.extend(there.filter(|k| !inside.contains(k) && self.on[*k]));
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Those in `scope` that key a plugin outside it, in song order.
    pub(super) fn keys_out(&self, scope: &[usize]) -> Vec<usize> {
        let inside: HashSet<usize> = scope.iter().copied().collect();
        let others = (0..self.nodes.len()).filter(|i| !inside.contains(i) && self.on[*i]);
        let mut out: Vec<usize> = others
            .flat_map(|i| self.keys_of(i))
            .filter(|k| inside.contains(k) && self.on[*k])
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether anything outside `scope` plays into it.
    pub(super) fn is_fed(&self, scope: &[usize]) -> bool {
        let inside: HashSet<usize> = scope.iter().copied().collect();
        let others = (0..self.nodes.len()).filter(|i| !inside.contains(i) && self.on[*i]);
        let into = |i: usize| self.sends_to(i).chain(self.next(i));
        others.flat_map(into).any(|k| inside.contains(&k))
    }

    /// Something routed into `scope` from outside that's heard somewhere else
    /// too: once what it plays into is off, that would be gone.
    pub(super) fn feeds_others_too(&self, scope: &[usize]) -> Option<usize> {
        let from: HashSet<usize> = self.leads_into(scope).collect();
        let others = |k: &usize| self.on[*k] && !from.contains(k) && !scope.contains(k);
        let sends = |&&i: &&usize| self.sends_to(i).any(|k| others(&k));
        let sent = from.iter().filter(sends).min();
        let listeners = (0..self.nodes.len()).filter(others);
        let mut heard = listeners.flat_map(|i| self.keys_of(i));
        sent.copied().or_else(|| heard.find(|k| from.contains(k)))
    }

    /// What's outside `scope` and goes through it on its way out.
    fn leads_into<'s>(&'s self, scope: &'s [usize]) -> impl Iterator<Item = usize> + 's {
        let all = self.nodes.len();
        (0..all).filter(move |&i| {
            let mut way = std::iter::successors(Some(i), |&k| self.next(k)).take(all);
            !scope.contains(&i) && self.on[i] && way.any(|k| scope.contains(&k))
        })
    }

    /// Whether it's routed through a bus that's muted or off. The engine
    /// plays nothing that goes there, so what it sends elsewhere on the way
    /// isn't heard either. A muted stack goes on playing what's in it.
    fn ends_in_silence(&self, i: usize) -> bool {
        let quiet = |k: usize| self.nodes[k].mute || !self.on[k];
        let stack = |k: usize| self.nodes[k].kind == NodeKind::SummingStack;
        let way = std::iter::successors(Some(i), |&k| self.next(k)).take(self.nodes.len());
        way.filter_map(|k| self.outs[k])
            .any(|k| quiet(k) && !stack(k))
    }

    /// Itself soloed, or inside something that is.
    fn in_a_solo(&self, i: usize) -> bool {
        let mut up = std::iter::successors(Some(i), |&k| self.parents[k]);
        up.any(|k| self.nodes[k].solo && self.on[k])
    }

    /// Whether what `scope` plays to this bus outside it was heard for a solo
    /// that isn't on the bus or further on: it needs one of its own then.
    pub(super) fn soloed_to(&self, scope: &[usize], bus: usize) -> bool {
        let quiet = crate::silenced(self.snap);
        let way = || std::iter::successors(Some(bus), |&k| self.next(k)).take(self.nodes.len());
        if quiet.is_empty() || way().any(|k| quiet[k] || self.in_a_solo(k)) {
            return false;
        }
        let to_it = |i: usize| self.sends_to(i).chain(self.outs[i]).any(|k| k == bus);
        let mut inside = scope.iter().copied().skip(1);
        inside.any(|i| self.on[i] && !quiet[i] && to_it(i))
    }

    /// Why it's heard while something is soloed ([`crate::silenced`]): for
    /// a solo on it or on its way out; or for one on what's inside it or
    /// plays into it.
    pub(super) fn soloed(&self, i: usize) -> (bool, bool) {
        let mut way = std::iter::successors(Some(i), |&k| self.next(k)).take(self.nodes.len());
        let scope = self.scope(i);
        let mut from = scope.iter().copied().skip(1).chain(self.leads_into(&scope));
        (
            way.any(|k| self.in_a_solo(k)),
            from.any(|k| self.in_a_solo(k)),
        )
    }

    /// Everything it takes to make the sound of `from`: what plays into
    /// those, what plays into that, and what keys any of their plugins.
    /// `apart`: with only some clips, what plays in from outside this scope
    /// isn't theirs.
    fn needed(&self, from: &[usize], apart: Option<&HashSet<usize>>) -> HashSet<usize> {
        let mut into: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in (0..self.nodes.len()).filter(|&i| self.on[i]) {
            for k in self.sends_to(i).chain(self.next(i)) {
                let stranger = apart.is_some_and(|s| s.contains(&k) && !s.contains(&i));
                if !stranger {
                    into.entry(k).or_default().push(i);
                }
            }
        }
        let mut all: HashSet<usize> = HashSet::new();
        let mut todo = from.to_vec();
        while let Some(i) = todo.pop() {
            if !all.insert(i) {
                continue;
            }
            // One that's off is there, silent, as it is in the song.
            if self.on[i] {
                todo.extend(into.get(&i).into_iter().flatten());
                todo.extend(self.keys_of(i));
            }
        }
        all
    }
}

fn lanes_for(lanes: &Arc<[Lane]>, keep: impl Fn(&LaneTarget) -> bool) -> Arc<[Lane]> {
    if lanes.iter().all(|l| keep(&l.target)) {
        return lanes.clone();
    }
    lanes.iter().filter(|l| keep(&l.target)).cloned().collect()
}

/// A bus at unity with nothing on it.
fn bus(id: NodeId, kind: NodeKind, children: Vec<NodeSnapshot>) -> NodeSnapshot {
    NodeSnapshot {
        id,
        kind,
        name: String::new(),
        fader_db: 0.0,
        pan: 0.0,
        mute: false,
        solo: false,
        mono: false,
        active: true,
        meter_pre: false,
        hidden: false,
        armed: false,
        monitor: true,
        input: Input::None,
        output: Output::Main,
        sends: Vec::new(),
        inserts: Vec::new(),
        instrument: None,
        midi_fx: Vec::new(),
        clips: Arc::default(),
        takes: Arc::default(),
        lanes: Arc::default(),
        children,
        frozen: None,
        origin: None,
    }
}

struct Making<'a> {
    r: &'a Routes<'a>,
    top: usize,
    what: What,
    only: &'a Only,
    scope: HashSet<usize>,
    needed: HashSet<usize>,
    /// The strip that stands at the top, if one does.
    lifted: Option<usize>,
    freezes: Freezes,
    solos: bool,
    /// What's needed from outside its scope is only tracks that key it:
    /// they're heard there muted or not, soloed or not.
    alone: bool,
}

impl Making<'_> {
    /// It and what's in it, as far as they're needed.
    fn node(&self, i: usize) -> Option<NodeSnapshot> {
        let from = self.r.nodes[i];
        let mut inside = Vec::new();
        // A frozen stack that isn't part of it may hold what is.
        let needed = self.needed.contains(&i);
        let baked = needed.then(|| self.baked(i)).flatten();
        if baked.is_none() {
            for c in &from.children {
                let k = self.r.index(c.id)?;
                if Some(k) != self.lifted {
                    inside.extend(self.node(k));
                }
            }
        }
        if !needed {
            // Only what it holds counts, and whether that's soloed: a solo
            // on what plays elsewhere silences what's beside it, too.
            let solo = self.solo(i);
            let counts = !inside.is_empty() || (solo && self.r.on[i] && self.scope.contains(&i));
            return counts.then(|| NodeSnapshot {
                solo,
                mute: from.mute && !self.alone,
                active: self.r.on[i],
                ..bus(from.id, from.kind, inside)
            });
        }
        let mut n = NodeSnapshot {
            name: String::new(),
            active: self.r.on[i],
            solo: self.solo(i),
            meter_pre: false,
            armed: false,
            monitor: true,
            input: Input::None,
            takes: Arc::default(),
            children: inside,
            frozen: None,
            clips: self.clips(i),
            ..strip_of(from)
        };
        if let Some(clip) = baked {
            n.kind = NodeKind::AudioTrack;
            n.clips = [clip].into();
            (n.inserts, n.instrument, n.midi_fx) = (Vec::new(), None, Vec::new());
            n.mono = false;
            n.lanes = lanes_for(&n.lanes, |t| !matches!(t, LaneTarget::Plugin { .. }));
        }
        n.mute &= !self.alone || self.scope.contains(&i);
        // The bus it ends in may not be in the print to silence it.
        n.mute |= !self.alone && !self.scope.contains(&i) && self.r.ends_in_silence(i);
        self.route(i, &mut n);
        Some(n)
    }

    fn solo(&self, i: usize) -> bool {
        let counts = !self.alone || self.scope.contains(&i);
        self.r.nodes[i].solo && self.solos && counts
    }

    /// A frozen track is a clip on a track without plugins.
    fn baked(&self, i: usize) -> Option<Clip> {
        let n = self.r.nodes[i];
        let f = n.frozen.as_ref()?;
        let live = match self.freezes {
            Freezes::Played => self.only.is_some() && self.scope.contains(&i),
            Freezes::ButItsOwn => i == self.top,
            Freezes::Ignored => true,
        };
        (!live && freeze::is_fresh(self.r.snap, n)).then(|| Clip {
            asset: f.asset.clone(),
            length: f.length,
            ..Clip::default()
        })
    }

    fn clips(&self, i: usize) -> Arc<[Clip]> {
        let n = self.r.nodes[i];
        match self.only {
            Some(only) if self.scope.contains(&i) => {
                only.get(&n.id).cloned().unwrap_or_default().into()
            }
            _ => n.clips.clone(),
        }
    }

    /// Where it goes: as in the song, but for the bus that's tapped, and
    /// never out of the stack that's turned down.
    fn route(&self, i: usize, n: &mut NodeSnapshot) {
        let tapped = match self.what {
            What::To(b) if i != self.top && self.scope.contains(&i) => self.r.index(b),
            _ => None,
        };
        if let Output::Bus(b) = n.output {
            n.output = match self.r.outs[i] {
                Some(k) if tapped == Some(k) => Output::Bus(TAP),
                Some(k) if self.goes_on(i, k) => Output::Bus(b),
                Some(_) => Output::Bus(REST),
                None => Output::Main,
            };
        }
        n.sends.retain_mut(|s| match self.r.index(s.to) {
            Some(k) if tapped == Some(k) => {
                s.to = TAP;
                true
            }
            Some(k) => self.goes_on(i, k),
            None => false,
        });
        let kept: HashSet<NodeId> = n.sends.iter().map(|s| s.to).collect();
        let mut lanes: Vec<Lane> = Vec::new();
        for l in n.lanes.iter() {
            let mut l = l.clone();
            if let LaneTarget::Send(to) = &mut l.target {
                if tapped.is_some() && tapped == self.r.index(*to) {
                    *to = TAP;
                }
                if !kept.contains(to) {
                    continue;
                }
            }
            lanes.push(l);
        }
        if lanes[..] != n.lanes[..] {
            n.lanes = lanes.into();
        }
    }

    fn goes_on(&self, i: usize, to: usize) -> bool {
        let stranger = self.only.is_some() && self.scope.contains(&to) && !self.scope.contains(&i);
        self.needed.contains(&to) && !stranger
    }
}

/// What makes its sound; its clips are shared, its children left out.
fn strip_of(n: &NodeSnapshot) -> NodeSnapshot {
    NodeSnapshot {
        mono: n.mono,
        mute: n.mute,
        fader_db: n.fader_db,
        pan: n.pan,
        output: n.output,
        sends: n.sends.clone(),
        inserts: n.inserts.clone(),
        instrument: n.instrument.clone(),
        midi_fx: n.midi_fx.clone(),
        lanes: n.lanes.clone(),
        ..bus(n.id, n.kind, Vec::new())
    }
}

/// The song that plays only `what` of the strip `top`.
pub(super) fn song(
    r: &Routes,
    top: usize,
    what: What,
    only: &Only,
    freezes: Freezes,
) -> ProjectSnapshot {
    let scope = r.scope(top);
    let inside: HashSet<usize> = scope.iter().copied().collect();
    let apart = only.is_some().then_some(&inside);
    let (from, heard) = match what {
        What::Strip => (vec![top], top),
        What::To(b) => {
            let bus = r.index(b).unwrap_or(top);
            let plays = |i: &usize| {
                let out = r.outs[*i] == Some(bus);
                r.on[*i] && (out || r.sends_to(*i).any(|k| k == bus))
            };
            (scope.iter().copied().skip(1).filter(plays).collect(), bus)
        }
        What::Key(k) => {
            let k = r.index(k).unwrap_or(top);
            (vec![k], k)
        }
    };
    let any = (0..r.nodes.len()).any(|i| r.nodes[i].solo && r.on[i]);
    // A solo somewhere else silences it in the song, and will go on doing
    // so. What it plays when it's heard is what's printed.
    let (out, within) = r.soloed(heard);
    let key = matches!(what, What::Key(_));
    let mut solos = any && (out || within || key);
    let needed = r.needed(&from, apart);
    let keys_it = |&i: &usize| inside.contains(&i) || r.nodes[i].kind.holds_clips();
    let into = |&i: &usize| r.sends_to(i).chain(r.next(i)).any(|k| inside.contains(&k));
    let fed = |i: &usize| apart.is_none() && !inside.contains(i) && r.on[*i] && into(i);
    let alone = what == What::Strip && needed.iter().all(|i| keys_it(i) && !fed(i));
    // By itself, soloed as a whole is the same as not at all.
    if out && alone {
        solos = false;
    }
    let lifted = match what {
        What::To(_) => None,
        _ => Some(heard),
    };
    let making = Making {
        r,
        top,
        what,
        only,
        scope: inside,
        needed,
        lifted,
        freezes,
        solos,
        alone,
    };
    let mut tops = Vec::with_capacity(2);
    match lifted.and_then(|i| making.node(i)) {
        Some(mut n) => {
            n.output = Output::Main;
            n.sends.clear();
            n.mute = false;
            n.solo = solos && (out || key);
            if !key {
                (n.fader_db, n.pan) = (0.0, 0.0);
                n.lanes = lanes_for(&n.lanes, |t| matches!(t, LaneTarget::Plugin { .. }));
            } else {
                n.lanes = lanes_for(&n.lanes, |t| !matches!(t, LaneTarget::Send(_)));
            }
            tops.push(n);
        }
        None => tops.push(NodeSnapshot {
            solo: solos,
            ..bus(TAP, NodeKind::AuxTrack, Vec::new())
        }),
    }
    let mut rest = Vec::new();
    for n in &r.snap.roots {
        let i = r.index(n.id).filter(|&i| Some(i) != lifted);
        rest.extend(i.and_then(|i| making.node(i)));
    }
    // Also with nothing in it: tracks that play elsewhere go there.
    let kind = if rest.is_empty() {
        NodeKind::AuxTrack
    } else {
        NodeKind::SummingStack
    };
    if !rest.is_empty() || goes_to_rest(&tops) {
        tops.push(NodeSnapshot {
            fader_db: f64::NEG_INFINITY,
            ..bus(REST, kind, rest)
        });
    }
    ProjectSnapshot {
        title: String::new(),
        sample_rate: r.snap.sample_rate,
        tempo: r.snap.tempo.clone(),
        settings: Default::default(),
        master_lanes: Arc::default(),
        master_inserts: Arc::default(),
        sections: Arc::default(),
        roots: tops,
    }
}

fn goes_to_rest(nodes: &[NodeSnapshot]) -> bool {
    let to = |n: &NodeSnapshot| n.output == Output::Bus(REST) || goes_to_rest(&n.children);
    nodes.iter().any(to)
}
