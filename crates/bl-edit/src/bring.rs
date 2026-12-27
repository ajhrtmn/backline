//! Bring over (M6 piece 14, ADR-0015 point 6): a section, a stretch of time,
//! a track or a whole stack from another Alternate or Version of the song
//! into this one, as one undo step.
//!
//! The part plays here as it does there. Nothing that was here is lost: a
//! clip that isn't theirs becomes a take or stays muted
//! ([`Project::keep_aside`]), and the song as it was is kept as a Version of
//! its own, for the settings, plugins and automation that were replaced.
//!
//! - *A stretch* brings what plays in it on some tracks: clips and
//!   automation. The tracks' own settings and plugins stay.
//! - *A section* is a stretch on every track. Where this song has it too it
//!   takes its place, and what comes after moves if it's longer or shorter;
//!   where it hasn't, room is made for it.
//! - *A track* comes with everything on it, *a stack* with every track in it.
//!   A bus it goes to that isn't here comes along. A route that would loop,
//!   or that has nowhere to go, is left out and said.
//!
//! Tempo and meter are this song's: what comes over lies on its bars.

use crate::lanes::{self, plugins};
use crate::sections::{arrange, thawed};
use crate::writer::own_value;
use crate::writing::cuts::{patched, Laid, Patch};
use bl_model::{
    find_lane, Aside, Block, ClipId, Insert, Kin, Lane, LanePoint, LaneTarget, ModelError, NodeId,
    NodeKind, NodeSnapshot, Output, Passage, Project, ProjectSnapshot, Result, Section, SectionId,
    Send, Strip, TakeIds, Written, GRAINS_PER_TICK, MAX_LANE_PLACE,
};
use std::collections::{HashMap, HashSet};

/// What to bring, named as it is in the other song.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Section {
        id: SectionId,
        /// Put it in there (ticks of this song) and move what comes after,
        /// whether this song has it or not.
        at: Option<i64>,
    },
    Range {
        /// In grains; the same bars in both songs.
        from: i64,
        to: i64,
        /// Of either song.
        tracks: Vec<NodeId>,
    },
    /// A track, or a stack and all in it.
    Track(NodeId),
}

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Brought {
    /// It was all here already: nothing has changed.
    pub same: bool,
    /// Clips that came over.
    pub clips: usize,
    /// Tracks and stacks that weren't here before.
    pub made: Vec<NodeId>,
    /// Tracks with a take of what was there before.
    pub takes: Vec<NodeId>,
    /// Clips that were here and are muted now.
    pub muted: usize,
    /// What couldn't come, in words.
    pub left_out: Vec<String>,
    /// Where a section is now.
    pub section: Option<SectionId>,
    /// Freezes that no longer fit.
    pub thawed: Vec<NodeId>,
    /// The Version the song was kept as.
    pub version: String,
}

fn no(why: impl Into<String>) -> ModelError {
    ModelError::Invalid(why.into())
}

/// Bring a part of `theirs` over. `called` is what the part and the song it's
/// from are called ("Chorus" from "Sketch").
pub fn bring(
    p: &mut Project,
    theirs: &ProjectSnapshot,
    part: &Part,
    called: [&str; 2],
    now_ms: i64,
) -> Result<Brought> {
    let before = p.snapshot();
    let [what, from] = called;
    let kept = p.keep_before(
        &format!("Before bringing \u{201c}{what}\u{201d} from \u{201c}{from}\u{201d}"),
        now_ms,
    )?;
    let mut same = None;
    let done = p.bringing(theirs, |p| {
        // Clips may have learnt their bars since `before`.
        let start = p.snapshot();
        let mut b = Bringing {
            kin: Kin::of(&before, theirs),
            theirs,
            old: format!("Before \u{201c}{from}\u{201d}"),
            out: Brought::default(),
            used: p.clip_ids(),
        };
        match part {
            Part::Section { id, at } => b.section(p, id, *at)?,
            Part::Range { from, to, tracks } => b.range(p, (*from, *to), tracks)?,
            Part::Track(id) => b.track(p, *id)?,
        }
        if p.snapshot() == start {
            // Whatever was written comes to nothing: it's taken back as a
            // failure is, so there's no step for Undo.
            same = Some(b.out);
            return Err(no("it's all here"));
        }
        Ok(b.out)
    });
    let mut out = match done {
        Ok(out) => out,
        Err(e) => {
            p.drop_kept(&kept.id)?;
            return same.map(|out| Brought { same: true, ..out }).ok_or(e);
        }
    };
    out.thawed = thawed(&before, p);
    out.version = kept.id;
    Ok(out)
}

struct Bringing<'a> {
    kin: Kin,
    theirs: &'a ProjectSnapshot,
    /// What a take of what was here is called.
    old: String,
    out: Brought,
    /// Every clip's id in this song.
    used: HashSet<ClipId>,
}

/// A place in the tree: in what, and after which neighbour.
fn spot(s: &ProjectSnapshot, id: NodeId) -> Option<(Option<NodeId>, Option<NodeId>)> {
    fn go(
        all: &[NodeSnapshot],
        parent: Option<NodeId>,
        id: NodeId,
    ) -> Option<(Option<NodeId>, Option<NodeId>)> {
        let mut after = None;
        for n in all {
            if n.id == id {
                return Some((parent, after));
            }
            if let Some(found) = go(&n.children, Some(n.id), id) {
                return Some(found);
            }
            after = Some(n.id);
        }
        None
    }
    go(&s.roots, None, id)
}

fn children(s: &ProjectSnapshot, parent: Option<NodeId>) -> Vec<NodeId> {
    let all = match parent {
        None => Some(&s.roots),
        Some(id) => s.find(id).map(|n| &n.children),
    };
    all.into_iter().flatten().map(|n| n.id).collect()
}

/// Everything in a stack, itself first.
fn scope(n: &NodeSnapshot) -> Vec<&NodeSnapshot> {
    let mut out = vec![n];
    let mut i = 0;
    while i < out.len() {
        out.extend(&out[i].children);
        i += 1;
    }
    out
}

/// The same plugins with the same settings, whatever their ids.
fn same_rack(a: &[Insert], b: &[Insert]) -> bool {
    let plain = |i: &Insert| Insert {
        uid: String::new(),
        ..i.clone()
    };
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| plain(a) == plain(b))
}

fn same_points(a: &[LanePoint], b: &[LanePoint]) -> bool {
    let plain = |p: &LanePoint| LanePoint {
        id: Default::default(),
        ..p.clone()
    };
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| plain(a) == plain(b))
}

/// What a setting of a track is where no lane moves it, if that's known.
fn fixed(n: &NodeSnapshot, target: &LaneTarget) -> Option<f64> {
    match target {
        LaneTarget::Fader => Some(n.fader_db),
        LaneTarget::Pan => Some(n.pan),
        LaneTarget::Mute => Some(f64::from(u8::from(n.mute))),
        LaneTarget::Send(to) => n.sends.iter().find(|s| s.to == *to).map(|s| s.level_db),
        LaneTarget::Plugin { param, .. } => lanes::plugin_of(target, plugins(n))?.param(param),
    }
}

impl Bringing<'_> {
    fn leave(&mut self, what: String) {
        if !self.out.left_out.contains(&what) {
            self.out.left_out.push(what);
        }
    }

    fn name(&self, there: NodeId) -> String {
        let n = self.theirs.find(there);
        n.map_or_else(|| "a track".into(), |n| format!("\"{}\"", n.name))
    }

    // Tracks and what's on them.

    fn track(&mut self, p: &mut Project, id: NodeId) -> Result<()> {
        let theirs = self.theirs;
        let top = theirs.find(id).ok_or_else(|| no("there's no such track"))?;
        self.make(p, top)?;
        let all = scope(top);
        self.strips(p, &all)?;
        for n in &all {
            let Some(here) = self.kin.here(n.id) else {
                continue;
            };
            self.whole_lanes(p, n, here)?;
            if n.kind.holds_clips() {
                let (takes, left) = p.bring_takes(here, theirs, &n.takes)?;
                if left > 0 {
                    self.leave(format!(
                        "{left} takes of \"{}\" (its takes are full)",
                        n.name
                    ));
                }
                self.clips(p, n, here, None, &takes)?;
            }
        }
        Ok(())
    }

    /// Have a track here, and all in it, where it is there. One that's here
    /// stays where it is, unless it's in the stack that comes over.
    fn make(&mut self, p: &mut Project, top: &NodeSnapshot) -> Result<()> {
        let theirs = self.theirs;
        for n in scope(top) {
            let (parent, after) = spot(theirs, n.id).unwrap_or_default();
            let into = parent.and_then(|up| self.kin.here(up));
            let song = p.snapshot();
            let beside = children(&song, into);
            let after = after.and_then(|a| self.kin.here(a));
            let at = after.and_then(|a| beside.iter().position(|x| *x == a));
            let at = match (at, after) {
                (Some(i), _) => i + 1,
                (None, None) if into.is_some() || parent.is_none() => 0,
                _ => beside.len(),
            };
            let Some(here) = self.kin.here(n.id) else {
                let id = p.bring_node(n, into, at)?;
                self.kin.add(n.id, id);
                self.out.made.push(id);
                continue;
            };
            let up = spot(&song, here).and_then(|s| s.0);
            if n.id != top.id && up != into && p.move_node(here, into, Some(at)).is_err() {
                self.leave(format!("the place of \"{}\" in its stack", n.name));
            }
        }
        Ok(())
    }

    /// The settings, plugins and routes of tracks that are here by now. A bus
    /// they go to that isn't comes along.
    fn strips(&mut self, p: &mut Project, nodes: &[&NodeSnapshot]) -> Result<()> {
        let theirs = self.theirs;
        let mut nodes = nodes.to_vec();
        let mut i = 0;
        while i < nodes.len() {
            let n = nodes[i];
            i += 1;
            for to in goes_to(n) {
                let bus = theirs.find(to).filter(|b| b.kind == NodeKind::AuxTrack);
                if let Some(bus) = bus.filter(|b| self.kin.here(b.id).is_none()) {
                    self.make(p, bus)?;
                    nodes.push(bus);
                }
            }
        }
        for n in &nodes {
            let Some(id) = self.kin.here(n.id) else {
                continue;
            };
            self.settings(p, n, id)?;
            self.plugins(p, n, id)?;
        }
        // Old routes first: a new one may only loop with one that goes.
        for n in &nodes {
            let Some(id) = self.kin.here(n.id) else {
                continue;
            };
            let Some(now) = p.snapshot().find(id).cloned() else {
                continue;
            };
            if now.output != self.output(n) {
                p.set_output(id, Output::Main)?;
            }
            let stay: HashSet<NodeId> =
                n.sends.iter().filter_map(|s| self.kin.here(s.to)).collect();
            for s in now.sends.iter().filter(|s| !stay.contains(&s.to)) {
                p.remove_send(id, s.to)?;
            }
        }
        for n in &nodes {
            self.routes(p, n)?;
        }
        // The lanes of a bus that came along; the others get theirs later.
        for n in nodes.iter().filter(|n| n.kind == NodeKind::AuxTrack) {
            if let Some(here) = self.kin.here(n.id) {
                self.whole_lanes(p, n, here)?;
            }
        }
        Ok(())
    }

    fn output(&self, n: &NodeSnapshot) -> Output {
        match n.output {
            Output::Main => Output::Main,
            Output::Bus(b) => self.kin.here(b).map_or(Output::Main, Output::Bus),
        }
    }

    fn settings(&mut self, p: &mut Project, n: &NodeSnapshot, id: NodeId) -> Result<()> {
        let song = p.snapshot();
        let Some(now) = song.find(id) else {
            return Ok(());
        };
        let new = self.out.made.contains(&id);
        if now.name != n.name {
            p.rename(id, &n.name)?;
        }
        if now.fader_db != n.fader_db {
            p.set_fader_db(id, n.fader_db)?;
        }
        if now.pan != n.pan {
            p.set_pan(id, n.pan)?;
        }
        if now.mute != n.mute {
            p.set_mute(id, n.mute)?;
        }
        if now.mono != n.mono {
            p.set_mono(id, n.mono)?;
        }
        if now.active != n.active {
            p.set_active(id, n.active)?;
        }
        // Solo, armed, hidden and the like are how you work here, not part of
        // the track; where it listens is, for one that's new.
        if new && n.kind.holds_clips() && now.input != n.input {
            p.set_input(id, n.input)?;
        }
        if now.kind != n.kind {
            self.leave(format!(
                "that \"{}\" is another kind of stack there",
                n.name
            ));
        }
        Ok(())
    }

    fn plugins(&mut self, p: &mut Project, n: &NodeSnapshot, id: NodeId) -> Result<()> {
        let song = p.snapshot();
        let Some(now) = song.find(id) else {
            return Ok(());
        };
        let elsewhere: HashSet<&str> = song
            .walk()
            .into_iter()
            .filter(|(_, o)| o.id != id)
            .flat_map(|(_, o)| plugins(o))
            .chain(song.master_inserts.iter())
            .map(|i| i.uid.as_str())
            .collect();
        let own = |i: &Insert, keyed: Option<NodeId>| Insert {
            uid: if elsewhere.contains(i.uid.as_str()) {
                String::new()
            } else {
                i.uid.clone()
            },
            sidechain: keyed,
            ..i.clone()
        };
        if now.kind == NodeKind::InstrumentTrack {
            let one = |i: &Option<Insert>| i.clone().into_iter().collect::<Vec<_>>();
            if !same_rack(&one(&now.instrument), &one(&n.instrument)) {
                let i = n.instrument.as_ref().map(|i| own(i, None));
                p.set_instrument(id, i.as_ref())?;
            }
            if !same_rack(&now.midi_fx, &n.midi_fx) {
                p.set_midi_fx(id, &n.midi_fx)?;
            }
        }
        let keyed: Vec<Insert> = n
            .inserts
            .iter()
            .map(|i| own(i, i.sidechain.and_then(|s| self.kin.here(s))))
            .collect();
        for i in n.inserts.iter().filter_map(|i| i.sidechain) {
            if self.kin.here(i).is_none() {
                let bus = self.name(i);
                self.leave(format!("the sidechain of \"{}\" from {bus}", n.name));
            }
        }
        if same_rack(&now.inserts, &keyed) {
            return Ok(());
        }
        let plain: Vec<Insert> = keyed
            .iter()
            .map(|i| Insert {
                sidechain: None,
                ..i.clone()
            })
            .collect();
        p.set_inserts(id, &plain)
    }

    fn routes(&mut self, p: &mut Project, n: &NodeSnapshot) -> Result<()> {
        let Some(id) = self.kin.here(n.id) else {
            return Ok(());
        };
        let song = p.snapshot();
        let Some(now) = song.find(id) else {
            return Ok(());
        };
        if let Output::Bus(b) = n.output {
            let to = self.kin.here(b).map(Output::Bus);
            let goes = to.is_some_and(|to| now.output == to || p.set_output(id, to).is_ok());
            if !goes {
                let bus = self.name(b);
                self.leave(format!("\"{}\" going to {bus}", n.name));
            }
        }
        for s in &n.sends {
            let to = self.kin.here(s.to);
            let goes = to.is_some_and(|to| {
                let want = Send { to, ..*s };
                now.sends.contains(&want) || send(p, id, &want).is_ok()
            });
            if !goes {
                let bus = self.name(s.to);
                self.leave(format!("the send of \"{}\" to {bus}", n.name));
            }
        }
        for (k, i) in n.inserts.iter().enumerate() {
            let Some(key) = i.sidechain.and_then(|s| self.kin.here(s)) else {
                continue;
            };
            let has = now.inserts.get(k).is_some_and(|i| i.sidechain == Some(key));
            if !has && p.set_insert_sidechain(id, k, Some(key)).is_err() {
                let from = i.sidechain.map(|s| self.name(s)).unwrap_or_default();
                self.leave(format!("the sidechain of \"{}\" from {from}", n.name));
            }
        }
        Ok(())
    }

    // Clips.

    fn clips(
        &mut self,
        p: &mut Project,
        n: &NodeSnapshot,
        here: NodeId,
        part: Option<Passage>,
        takes: &TakeIds,
    ) -> Result<()> {
        let (put, aside) =
            p.bring_clips(here, self.theirs, &n.clips, part, takes, &mut self.used)?;
        self.out.clips += put;
        self.keep(p, here, &aside)
    }

    fn keep(&mut self, p: &mut Project, here: NodeId, aside: &Aside) -> Result<()> {
        let kept = p.keep_aside(here, aside, &self.old)?;
        self.out.muted += kept.muted;
        if kept.take.is_some() {
            self.out.takes.push(here);
        }
        Ok(())
    }

    // Lanes.

    /// The same setting here: of the same plugin, or of the one that came
    /// over for it.
    fn target(&self, t: &LaneTarget, n: &NodeSnapshot, here: &NodeSnapshot) -> Option<LaneTarget> {
        match t {
            LaneTarget::Fader | LaneTarget::Pan | LaneTarget::Mute => Some(t.clone()),
            LaneTarget::Send(bus) => {
                let to = self.kin.here(*bus)?;
                let has = here.sends.iter().any(|s| s.to == to);
                has.then_some(LaneTarget::Send(to))
            }
            LaneTarget::Plugin { uid, param } => {
                let kind = &lanes::plugin_of(t, plugins(n))?.kind;
                if plugins(here).any(|i| i.uid == *uid && i.kind == *kind) {
                    return Some(t.clone());
                }
                let nth = plugins(n)
                    .filter(|i| i.kind == *kind)
                    .position(|i| i.uid == *uid)?;
                let other = plugins(here).filter(|i| i.kind == *kind).nth(nth)?;
                (!other.uid.is_empty()).then(|| LaneTarget::plugin(&other.uid, param))
            }
        }
    }

    /// A track's lanes as they are there, all of them.
    fn whole_lanes(&mut self, p: &mut Project, n: &NodeSnapshot, here: NodeId) -> Result<()> {
        let song = p.snapshot();
        let Some(now) = song.find(here) else {
            return Ok(());
        };
        if n.lanes.is_empty() && now.lanes.is_empty() {
            return Ok(());
        }
        let strip = Strip::Node(here);
        let mut wanted: Vec<(LaneTarget, &Lane)> = Vec::new();
        for l in n.lanes.iter() {
            match self.target(&l.target, n, now) {
                Some(t) => wanted.push((t, l)),
                None => self.leave(format!(
                    "a lane of \"{}\" with nothing to move here",
                    n.name
                )),
            }
        }
        for l in now.lanes.iter() {
            if !wanted.iter().any(|(t, _)| *t == l.target) {
                p.remove_lane(strip, &l.target)?;
            }
        }
        let mut rewritten = Vec::new();
        for (t, l) in wanted {
            let have = find_lane(&now.lanes, &t);
            if have.is_none() {
                p.add_lane(strip, &t)?;
            }
            if have.is_some_and(|h| h.off) != l.off {
                p.set_lane_off(strip, &t, l.off)?;
            }
            if !same_points(have.map_or(&[], |h| &h.points), &l.points) {
                let bare = |q: &LanePoint| LanePoint {
                    id: Default::default(),
                    ..q.clone()
                };
                rewritten.push((strip, t, l.points.iter().map(bare).collect()));
            }
        }
        p.rewrite_lanes(&rewritten)
    }

    /// What a track's lanes do in a stretch. A setting that has a lane here
    /// and none there is where it stands there.
    fn lanes_in(
        &self,
        p: &mut Project,
        n: &NodeSnapshot,
        here: NodeId,
        part: Passage,
    ) -> Result<()> {
        let song = p.snapshot();
        let Some(now) = song.find(here) else {
            return Ok(());
        };
        let strip = Strip::Node(here);
        let mut writes = Vec::new();
        let mut done: Vec<LaneTarget> = Vec::new();
        for l in n.lanes.iter().filter(|l| l.plays()) {
            let Some(target) = self.target(&l.target, n, now) else {
                continue;
            };
            let ours = find_lane(&now.lanes, &target).map_or(&[][..], |l| &l.points);
            writes.extend(self.laid(p, (strip, &target), ours, now, (&l.points, 0.0), part));
            done.push(target);
        }
        for l in now.lanes.iter().filter(|l| !done.contains(&l.target)) {
            let there = match &l.target {
                LaneTarget::Send(to) => n.sends.iter().find(|s| self.kin.here(s.to) == Some(*to)),
                _ => None,
            };
            let value = there.map(|s| s.level_db).or_else(|| fixed(n, &l.target));
            if let Some(value) = value.filter(|_| !l.points.is_empty()) {
                writes.extend(self.laid(p, (strip, &l.target), &l.points, now, (&[], value), part));
            }
        }
        p.write_lanes(&writes)
    }

    fn laid(
        &self,
        p: &Project,
        (strip, target): (Strip, &LaneTarget),
        ours: &[LanePoint],
        now: &NodeSnapshot,
        (theirs, stands): (&[LanePoint], f64),
        part: Passage,
    ) -> Option<Written> {
        let travel = lanes::travel(target, plugins(now))?;
        let new = Laid::new(theirs, travel, stands, &self.theirs.tempo);
        let own = match ours {
            [] => own_value(p, strip, target).unwrap_or_else(|| new.value_for(part.from, &travel)),
            _ => 0.0,
        };
        let map = p.tempo_map();
        let lane = Laid::new(ours, travel, own, &map);
        let patch = Patch {
            from: part.at,
            to: part.at + (part.to - part.from),
            of: Some((&new, part.from, part.to)),
            by_time: false,
        };
        let spans = patched(&lane, &[patch]);
        (!spans.is_empty()).then(|| Written {
            strip,
            target: target.clone(),
            spans,
        })
    }

    /// The master's lanes in a stretch: its fader, and its plugins that both
    /// have.
    fn master_lanes(&self, p: &mut Project, part: Passage) -> Result<()> {
        let song = p.snapshot();
        let rack = || song.master_inserts.iter();
        let map = p.tempo_map();
        let mut writes = Vec::new();
        for l in self.theirs.master_lanes.iter().filter(|l| l.plays()) {
            let Some(travel) = lanes::travel(&l.target, rack()) else {
                continue;
            };
            let ours = find_lane(&song.master_lanes, &l.target).map_or(&[][..], |l| &l.points);
            let new = Laid::new(&l.points, travel, 0.0, &self.theirs.tempo);
            let own = own_value(p, Strip::Master, &l.target);
            let own = own.unwrap_or_else(|| new.value_for(part.from, &travel));
            let lane = Laid::new(ours, travel, own, &map);
            let patch = Patch {
                from: part.at,
                to: part.at + (part.to - part.from),
                of: Some((&new, part.from, part.to)),
                by_time: false,
            };
            let spans = patched(&lane, &[patch]);
            if !spans.is_empty() {
                writes.push(Written {
                    strip: Strip::Master,
                    target: l.target.clone(),
                    spans,
                });
            }
        }
        p.write_lanes(&writes)
    }

    // Stretches.

    fn range(&mut self, p: &mut Project, (from, to): (i64, i64), tracks: &[NodeId]) -> Result<()> {
        if from < 0 || to <= from || to > MAX_LANE_PLACE {
            return Err(no("that range ends before it starts"));
        }
        let all: HashSet<NodeId> = tracks.iter().copied().collect();
        self.stretch(p, Passage::same(from, to), |id| all.contains(&id))
    }

    /// A stretch on every track of either song that's asked for.
    fn stretch(
        &mut self,
        p: &mut Project,
        part: Passage,
        wanted: impl Fn(NodeId) -> bool,
    ) -> Result<()> {
        let theirs = self.theirs;
        let map = &theirs.tempo;
        let edges = (map.grain_sample(part.from), map.grain_sample(part.to));
        let song = p.snapshot();
        let ours: HashMap<NodeId, &NodeSnapshot> =
            song.walk().into_iter().map(|(_, n)| (n.id, n)).collect();
        let mut seen: HashSet<NodeId> = HashSet::new();
        for (_, n) in theirs.walk() {
            let here = self.kin.here(n.id);
            seen.extend(here);
            if !(wanted(n.id) || here.is_some_and(&wanted)) {
                continue;
            }
            let here = match here {
                Some(id) => id,
                None => {
                    let plays = |c: &bl_model::Clip| c.start < edges.1 && c.end() > edges.0;
                    if !n.clips.iter().any(plays) {
                        continue; // nothing of it is in there
                    }
                    self.with_stacks(p, n)?;
                    match self.kin.here(n.id) {
                        Some(id) => id,
                        None => continue,
                    }
                }
            };
            if n.kind.holds_clips() {
                self.clips(p, n, here, Some(part), &TakeIds::new())?;
            }
            // Only what has lanes on either side is looked at again.
            let had = ours.get(&here).is_some_and(|o| !o.lanes.is_empty());
            if had || !n.lanes.is_empty() {
                self.lanes_in(p, n, here, part)?;
            }
        }
        // What only this song has says nothing there.
        for (_, n) in song.walk() {
            if n.kind.holds_clips() && !seen.contains(&n.id) && wanted(n.id) {
                let (_, aside) = p.bring_clips(
                    n.id,
                    theirs,
                    &[],
                    Some(part),
                    &TakeIds::new(),
                    &mut self.used,
                )?;
                self.keep(p, n.id, &aside)?;
            }
        }
        Ok(())
    }

    /// A track that isn't here, without its clips: in the stack it's in
    /// there, if that's here.
    fn with_stacks(&mut self, p: &mut Project, n: &NodeSnapshot) -> Result<()> {
        self.make(p, n)?;
        self.strips(p, &[n])
    }

    fn section(&mut self, p: &mut Project, id: &SectionId, at: Option<i64>) -> Result<()> {
        let s = self.theirs.sections.iter().find(|s| s.id == *id);
        let s = s.ok_or_else(|| no("there's no such section"))?.clone();
        let long = s.to - s.from;
        let ours = p.sections();
        let old = |from, to| Block::Old { from, to };
        let there = match at {
            Some(_) => None,
            None => same_section(&ours, &s),
        };
        let clear = |a: &Section| a.from < s.to && s.from < a.to;
        let mut mark = s.clone();
        let mut asides: Vec<(NodeId, Aside)> = Vec::new();
        let place = if let Some(o) = there {
            mark.id = o.id.clone();
            let was = o.to - o.from;
            if long > was {
                let more = Block::Empty { length: long - was };
                arrange(p, &[old(0, o.to), more, old(o.to, Block::END)])?;
            } else if long < was {
                // What's here is taken out whole before its bars go.
                let all = Passage {
                    from: 0,
                    to: 0,
                    at: o.from * GRAINS_PER_TICK,
                    until: o.to * GRAINS_PER_TICK,
                };
                for (_, n) in p.snapshot().walk() {
                    if n.kind.holds_clips() {
                        let none = TakeIds::new();
                        let (_, aside) = p.bring_clips(
                            n.id,
                            self.theirs,
                            &[],
                            Some(all),
                            &none,
                            &mut self.used,
                        )?;
                        asides.push((n.id, aside));
                    }
                }
                arrange(p, &[old(0, o.from + long), old(o.to, Block::END)])?;
            }
            o.from
        } else if at.is_none() && !ours.iter().any(clear) {
            // Nobody has said what's there: it's those bars.
            s.from
        } else {
            if at.is_some() && ours.iter().any(|o| o.id == s.id) {
                mark.id = SectionId::default();
            }
            let place = at.unwrap_or_else(|| self.room_for(&s, &ours));
            if let Some(o) = ours.iter().find(|o| o.from < place && place < o.to) {
                return Err(no(format!(
                    "that's in the middle of \"{}\": it can go before it or after it",
                    o.name
                )));
            }
            let more = Block::Empty { length: long };
            arrange(p, &[old(0, place), more, old(place, Block::END)])?;
            place
        };
        // Clips that were cut for it are more now.
        self.used = p.clip_ids();
        let part = Passage {
            from: s.from * GRAINS_PER_TICK,
            to: s.to * GRAINS_PER_TICK,
            at: place * GRAINS_PER_TICK,
            until: (place + long) * GRAINS_PER_TICK,
        };
        self.stretch(p, part, |_| true)?;
        self.master_lanes(p, part)?;
        for (track, aside) in asides {
            self.keep(p, track, &aside)?;
        }
        self.out.section = Some(if mark.id == SectionId::default() {
            p.add_section(place, place + long, &mark.name, mark.colour)?
        } else {
            p.bring_section(&mark, place, place + long)?
        });
        Ok(())
    }

    /// Where a section that isn't here goes: after the one it comes after
    /// there, or before the one it comes before.
    fn room_for(&self, s: &Section, ours: &[Section]) -> i64 {
        let all = &self.theirs.sections;
        let i = all.iter().position(|x| x.id == s.id).unwrap_or(0);
        let before = all[..i].iter().rev().find_map(|x| same_section(ours, x));
        let after = || all[i..].iter().skip(1).find_map(|x| same_section(ours, x));
        if let Some(o) = before {
            return o.to;
        }
        if let Some(o) = after() {
            return o.from;
        }
        let over = ours.iter().find(|o| o.from < s.from && s.from < o.to);
        over.map_or(s.from, |o| o.to)
    }
}

/// The section here that's that one: by its id, or the only one with its
/// name.
fn same_section<'a>(ours: &'a [Section], s: &Section) -> Option<&'a Section> {
    if let Some(o) = ours.iter().find(|o| o.id == s.id) {
        return Some(o);
    }
    let name = |x: &Section| x.name.trim().to_lowercase();
    let mut named = ours.iter().filter(|o| name(o) == name(s));
    let one = named.next()?;
    named.next().is_none().then_some(one)
}

fn send(p: &mut Project, id: NodeId, s: &Send) -> Result<()> {
    p.set_send(id, s.to, s.level_db, s.pre)?;
    p.set_send_on(id, s.to, s.on)
}

/// The buses a track goes to.
fn goes_to(n: &NodeSnapshot) -> Vec<NodeId> {
    let out = match n.output {
        Output::Bus(b) => Some(b),
        Output::Main => None,
    };
    out.into_iter()
        .chain(n.sends.iter().map(|s| s.to))
        .collect()
}
