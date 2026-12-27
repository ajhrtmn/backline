//! Bounce in place (plan §2): what a track, a stack, some clips or a stretch
//! of time sounds like, before the fader, becomes a clip on a track of its
//! own. That track takes over the fader, the pan, the sends and what
//! automates them, so the mix doesn't move. What was bounced is switched off
//! and hidden (or, clips, muted): never deleted.
//!
//! [`Project::plan_bounce`] says which files that takes and from which song
//! each is rendered (`print.rs`); the engine renders them while you go on
//! working; [`Project::bounce`] puts them in, if what was bounced is still
//! as it was. A freeze is rendered the same way ([`Project::plan_freeze`]).

use crate::{
    Clip, ClipId, Lane, LaneTarget, ModelError, NodeId, NodeKind, NodeSnapshot, Output, Project,
    ProjectSnapshot, Result,
};
use print::{Freezes, Only, Routes, What};
use std::collections::HashMap;

mod print;

fn no(why: impl Into<String>) -> ModelError {
    ModelError::Invalid(why.into())
}

/// What to bounce.
#[derive(Debug, Clone, PartialEq)]
pub enum Bounced {
    /// A track, a bus or a stack, all of it.
    Whole(NodeId),
    /// Clips of one track.
    Clips(Vec<ClipId>),
    /// What a track or a stack plays from here to there (song samples).
    Range(NodeId, i64, i64),
}

/// What the engine is to render into the song.
#[derive(Debug, Clone, PartialEq)]
pub enum PrintJob {
    Bounce(Bounced),
    /// A track, or a stack: as one where that can be, or else track by track
    /// ([`freezes_as`]).
    Freeze(NodeId),
}

/// A bounce that can be rendered.
#[derive(Debug, Clone, PartialEq)]
pub struct Bounce {
    pub of: Bounced,
    /// The strip it's bounced through.
    pub node: NodeId,
    /// A file each, the strip's own first.
    prints: Vec<(What, ProjectSnapshot)>,
}

/// A file that was rendered: where its first sample goes in the song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed {
    pub asset: String,
    pub start: i64,
    pub length: i64,
}

impl Bounce {
    /// The songs to render, a file each.
    pub fn songs(&self) -> impl ExactSizeIterator<Item = &ProjectSnapshot> {
        self.prints.iter().map(|p| &p.1)
    }

    /// What each file is called.
    pub fn names(&self, song: &ProjectSnapshot) -> Vec<String> {
        let name = |id: NodeId| song.find(id).map_or("Track", |n| n.name.as_str());
        let base = again(name(self.node), "bounced");
        let one = |what: &What| match *what {
            What::Strip => base.clone(),
            What::To(bus) => format!("{} to {}", name(self.node), name(bus)),
            What::Key(k) => format!("{} (key)", name(k)),
        };
        self.prints.iter().map(|p| one(&p.0)).collect()
    }
}

/// "Vox" is "Vox (bounced)", and that is "Vox (bounced 2)".
fn again(name: &str, done: &str) -> String {
    let tail = |s: &str| -> Option<(String, u32)> {
        let (base, last) = s.strip_suffix(')')?.rsplit_once(" (")?;
        let times = match last.strip_prefix(done)?.trim_start() {
            "" => 1,
            n => n.parse::<u32>().ok()?,
        };
        Some((base.to_owned(), times))
    };
    match tail(name) {
        Some((base, n)) => format!("{base} ({done} {})", n.saturating_add(1)),
        None => format!("{name} ({done})"),
    }
}

/// Its settings before the fader stay with what was bounced.
fn after_inserts(l: &Lane) -> bool {
    !matches!(l.target, LaneTarget::Plugin { .. })
}

fn plays(n: &NodeSnapshot) -> bool {
    let here = n.clips.iter().any(|c| !c.muted);
    let inside = n.children.iter().any(|c| c.active && plays(c));
    here || n.frozen.is_some() || inside
}

impl Project {
    /// What it takes to bounce this. An error says why it can't be.
    pub fn plan_bounce(&self, of: &Bounced) -> Result<Bounce> {
        plan(&self.snapshot(), &self.tempo_map(), of)
    }

    /// What it takes to freeze this track or stack: one print, from the
    /// song's start. See [`freezes_as`] for which can be.
    pub fn plan_freeze(&self, id: NodeId) -> Result<ProjectSnapshot> {
        let s = self.snapshot();
        let r = Routes::new(&s);
        let i = r.index(id).ok_or_else(|| no("there's no such track"))?;
        if freezes_as(&s, id) != [id] {
            return Err(no("freeze the tracks inside it instead"));
        }
        if !r.is_on(i) {
            return Err(no(format!("\"{}\" is switched off", r.node(i).name)));
        }
        Ok(print::song(&r, i, What::Strip, &None, Freezes::ButItsOwn))
    }

    /// Put a bounce in: `printed` has a file for each of its songs, or
    /// nothing where all of it was silent. One undo step. If what it's made
    /// of has changed since, the song stays as it is and the error says so.
    /// The song as it was is kept as a Version, marked with the bounce.
    /// Gives the new track. `now_ms` is wall-clock time.
    pub fn bounce(
        &mut self,
        b: &Bounce,
        printed: &[Option<Printed>],
        now_ms: i64,
    ) -> Result<NodeId> {
        if printed.len() != b.prints.len() {
            return Err(no("some of the bounce's files are missing"));
        }
        if printed.iter().all(Option::is_none) {
            return Err(no("it's silent, so there's nothing to bounce"));
        }
        let now = self.plan_bounce(&b.of);
        if now.map_or(true, |now| now != *b) {
            return Err(no(
                "it was changed while it was bounced, so it's left as it is: bounce it again",
            ));
        }
        let s = self.snapshot();
        let from = s.find(b.node).ok_or(ModelError::NoSuchNode(b.node))?;
        let names = b.names(&s);
        let was = self.doc.oplog_frontiers();
        // What was heard for a solo that goes, or isn't its own, gets one.
        let r = Routes::new(&s);
        let top = r.index(b.node).ok_or(ModelError::NoSuchNode(b.node))?;
        let solo = from.solo || r.soloed(top).1;
        let scope = r.scope(top);
        let soloed_to = |bus| r.index(bus).is_some_and(|k| r.soloed_to(&scope, k));
        let made = printed.iter().flatten().next();
        let made = made.map_or(String::new(), |f| f.asset.clone());
        self.together(|p| {
            let version = format!("Before bouncing \u{201c}{}\u{201d}", from.name);
            p.mark_version(&version, now_ms, &was, &made)?;
            // Cut first: what's muted is in the song by its own id.
            if let Some(clips) = p.cut_out(&b.of, &s)? {
                p.set_clips_muted(&clips, true)?;
            }
            let mut last = b.node;
            let mut first = None;
            for (((what, _), file), name) in b.prints.iter().zip(printed).zip(&names) {
                if first.is_some() && file.is_none() {
                    continue;
                }
                let id = p.new_after(last, name)?;
                last = id;
                first = first.or(Some(id));
                match what {
                    What::Strip => {
                        p.take_over(id, from, &s)?;
                        p.set_solo(id, solo)?;
                    }
                    What::To(bus) => {
                        p.set_output(id, Output::Bus(*bus))?;
                        p.set_solo(id, soloed_to(*bus))?;
                    }
                    What::Key(_) => p.set_mute(id, true)?,
                }
                if let Some(f) = file {
                    let clip = Clip {
                        asset: f.asset.clone(),
                        start: f.start,
                        length: f.length,
                        ..Clip::default()
                    };
                    p.add_clip(id, &clip)?;
                }
                let keyed_by = match what {
                    What::Key(k) => Some(*k),
                    What::Strip if !from.kind.is_scope() => Some(b.node),
                    _ => None,
                };
                if let (Some(k), Bounced::Whole(_)) = (keyed_by, &b.of) {
                    p.key_from(&s, k, id)?;
                }
            }
            if let Bounced::Whole(id) = b.of {
                p.set_active(id, false)?;
                p.set_hidden(id, true)?;
            }
            first.ok_or_else(|| no("there's nothing to bounce"))
        })
    }

    /// The clips a bounce of clips or of a range takes the place of, cut out
    /// of their tracks.
    fn cut_out(&mut self, of: &Bounced, s: &ProjectSnapshot) -> Result<Option<Vec<ClipId>>> {
        let (node, from, to) = match of {
            Bounced::Whole(_) => return Ok(None),
            Bounced::Clips(ids) => return Ok(Some(ids.clone())),
            Bounced::Range(node, from, to) => (*node, *from, *to),
        };
        let top = s.find(node).ok_or(ModelError::NoSuchNode(node))?;
        let mut cuts = Vec::new();
        for c in clips_in(top).into_iter().filter(|c| overlaps(c, from, to)) {
            let inside = |at: &i64| c.start < *at && *at < c.end();
            cuts.extend(
                [from, to]
                    .into_iter()
                    .filter(inside)
                    .map(|at| (c.id.clone(), at)),
            );
        }
        if !cuts.is_empty() {
            self.split_clips(&cuts)?;
        }
        // As they are now: this is inside one edit, so not from the cache.
        let now = crate::snapshot_of(&self.doc);
        let top = now.find(node).ok_or(ModelError::NoSuchNode(node))?;
        let within = |c: &&Clip| from <= c.start && c.end() <= to && !c.muted;
        let all = clips_in(top).into_iter().filter(within);
        Ok(Some(all.map(|c| c.id.clone()).collect()))
    }

    /// An empty audio track right after this one.
    fn new_after(&mut self, id: NodeId, name: &str) -> Result<NodeId> {
        let tree = self.tree();
        let parent = match tree.parent(id.into()) {
            Some(loro::TreeParentId::Node(p)) => Some(NodeId::from(p)),
            _ => None,
        };
        let new = self.add_node(parent, NodeKind::AudioTrack, name)?;
        let up = parent.map_or(loro::TreeParentId::Root, |p| {
            loro::TreeParentId::Node(p.into())
        });
        let beside = self.tree().children(up).unwrap_or_default();
        if let Some(at) = beside.iter().position(|n| NodeId::from(*n) == id) {
            self.move_node(new, parent, Some(at + 1))?;
        }
        self.set_input(new, crate::Input::None)?;
        Ok(new)
    }

    /// The fader and all that comes after it.
    fn take_over(&mut self, id: NodeId, from: &NodeSnapshot, s: &ProjectSnapshot) -> Result<()> {
        // A route may still name a bus that's gone.
        let there = |b: NodeId| s.find(b).is_some_and(|n| crate::can_go(from.kind, n.kind));
        // A folder has no fader: what its tracks play goes straight on.
        if from.kind != NodeKind::FolderStack {
            self.set_fader_db(id, from.fader_db)?;
            self.set_pan(id, from.pan)?;
        }
        self.set_mute(id, from.mute)?;
        if let Output::Bus(b) = from.output {
            if there(b) {
                self.set_output(id, from.output)?;
            }
        }
        for s in from.sends.iter().filter(|x| s.find(x.to).is_some()) {
            self.set_send(id, s.to, s.level_db, s.pre)?;
            if !s.on {
                self.set_send_on(id, s.to, false)?;
            }
        }
        let gone = |l: &Lane| matches!(l.target, LaneTarget::Send(b) if s.find(b).is_none());
        for l in from.lanes.iter().filter(|l| after_inserts(l) && !gone(l)) {
            self.add_lane(id, &l.target)?;
            if !l.points.is_empty() {
                self.add_lane_points(id, &l.target, &l.points)?;
            }
            if l.off {
                self.set_lane_off(id, &l.target, true)?;
            }
        }
        Ok(())
    }

    /// Plugins that listened to `was` listen to `now`.
    fn key_from(&mut self, s: &ProjectSnapshot, was: NodeId, now: NodeId) -> Result<()> {
        for (_, n) in s.walk() {
            for (i, ins) in n.inserts.iter().enumerate() {
                if ins.sidechain == Some(was) && n.id != was {
                    self.set_insert_sidechain(n.id, i, Some(now))?;
                }
            }
        }
        Ok(())
    }

    /// Hide a track or stack from the window, or show it again. It sounds as
    /// it did. One undo step.
    pub fn set_hidden(&mut self, id: NodeId, hidden: bool) -> Result<()> {
        let m = self.meta(id)?;
        if hidden {
            m.insert("hidden", true)?;
        } else if m.get("hidden").is_some() {
            m.delete("hidden")?;
        }
        self.doc.commit();
        Ok(())
    }
}

/// The clips on it and on what's switched on inside it.
fn clips_in(n: &NodeSnapshot) -> Vec<&Clip> {
    let inside = n.children.iter().filter(|c| c.active).flat_map(clips_in);
    n.clips.iter().chain(inside).collect()
}

fn overlaps(c: &Clip, from: i64, to: i64) -> bool {
    !c.muted && c.start < to && c.end() > from
}

/// What freezing this freezes: the track; the stack as one, if nothing plays
/// into or out of the middle of it; or else each track in it by itself, so
/// that what they send elsewhere goes on. Nothing for a bus.
pub fn freezes_as(s: &ProjectSnapshot, id: NodeId) -> Vec<NodeId> {
    fn go(r: &Routes, i: usize, out: &mut Vec<NodeId>) {
        let n = r.node(i);
        if n.kind.holds_clips() {
            return out.push(n.id);
        }
        if !n.kind.is_scope() {
            return;
        }
        let scope = r.scope(i);
        let closed =
            !r.is_fed(&scope) && r.plays_out(&scope).is_empty() && r.keys_out(&scope).is_empty();
        if n.kind == NodeKind::SummingStack && closed && plays(n) {
            return out.push(n.id);
        }
        for c in &n.children {
            if let Some(k) = r.index(c.id).filter(|&k| r.is_on(k)) {
                go(r, k, out);
            }
        }
    }
    let r = Routes::new(s);
    let mut out = Vec::new();
    if let Some(i) = r.index(id) {
        go(&r, i, &mut out);
    }
    out
}

/// The song a freeze of this would be made of now: a freeze is out of date
/// once that has changed.
pub(crate) fn freeze_song(s: &ProjectSnapshot, id: NodeId) -> Option<ProjectSnapshot> {
    let r = Routes::new(s);
    let i = r.index(id)?;
    Some(print::song(&r, i, What::Strip, &None, Freezes::Ignored))
}

fn plan(s: &ProjectSnapshot, map: &crate::TempoMap, of: &Bounced) -> Result<Bounce> {
    let r = Routes::new(s);
    let node = match of {
        Bounced::Whole(id) | Bounced::Range(id, ..) => *id,
        Bounced::Clips(ids) => track_of(s, ids)?,
    };
    let top = r.index(node).ok_or(ModelError::NoSuchNode(node))?;
    let n = r.node(top);
    if n.kind == NodeKind::VcaTrack {
        return Err(no("a VCA has no sound of its own to bounce"));
    }
    if !r.is_on(top) {
        return Err(no(format!(
            "\"{}\" is switched off, so there's nothing to hear",
            n.name
        )));
    }
    if n.kind.is_scope() && n.children.is_empty() {
        return Err(no(format!("\"{}\" has no tracks in it", n.name)));
    }
    let scope = r.scope(top);
    let only: Only = match of {
        Bounced::Whole(_) => None,
        Bounced::Clips(ids) => {
            let some = n.clips.iter().map(|c| Clip {
                muted: c.muted || !ids.contains(&c.id),
                ..c.clone()
            });
            Some(HashMap::from([(node, some.collect())]))
        }
        Bounced::Range(_, from, to) => {
            let (from, to) = (*from, *to);
            if from >= to || to <= 0 {
                return Err(no("select a stretch of time first"));
            }
            let mut some: HashMap<NodeId, Vec<Clip>> = HashMap::new();
            for &i in scope.iter().filter(|&&i| r.is_on(i)) {
                let here = r.node(i);
                if here.clips.iter().any(|c| overlaps(c, from, to)) {
                    let cut = here
                        .clips
                        .iter()
                        .flat_map(|c| only_between(c, from, to, map));
                    some.insert(here.id, cut.collect());
                }
            }
            Some(some)
        }
    };
    match &only {
        None if !plays(n) && !r.is_fed(&scope) => {
            return Err(no(format!("there's nothing to hear on \"{}\"", n.name)));
        }
        Some(o) if o.values().flatten().all(|c| c.muted) => {
            return Err(no("there's nothing to hear there"));
        }
        Some(o) => {
            let frozen = |&&i: &&usize| r.node(i).frozen.is_some() && o.contains_key(&r.node(i).id);
            if let Some(&i) = scope.iter().find(frozen) {
                return Err(no(format!(
                    "\"{}\" is frozen: unfreeze it first, or bounce all of it",
                    r.node(i).name
                )));
            }
            if let Some(&k) = r.keys_out(&scope).first() {
                return Err(no(format!(
                    "a plugin on another track listens to \"{}\": bounce all of it instead",
                    r.node(k).name
                )));
            }
        }
        None => {}
    }
    if let Some(i) = r.feeds_others_too(&scope).filter(|_| only.is_none()) {
        return Err(no(format!(
            "\"{}\" plays into it and goes elsewhere too, which would stop: bounce that one, or take its sends off first",
            r.node(i).name
        )));
    }
    let mut whats = vec![What::Strip];
    whats.extend(
        r.plays_out(&scope)
            .into_iter()
            .map(|b| What::To(r.node(b).id)),
    );
    let keys = r.keys_out(&scope).into_iter().filter(|&k| k != top);
    whats.extend(keys.map(|k| What::Key(r.node(k).id)));
    let song = |w: What| (w, print::song(&r, top, w, &only, Freezes::Played));
    Ok(Bounce {
        of: of.clone(),
        node,
        prints: whats.into_iter().map(song).collect(),
    })
}

/// A clip cut at both ends of a stretch, and muted but for what's in it. A
/// cut isn't heard, so it sounds there as it did.
fn only_between(c: &Clip, from: i64, to: i64, map: &crate::TempoMap) -> Vec<Clip> {
    let mut pieces = vec![c.clone()];
    for at in [from, to] {
        let last = pieces[pieces.len() - 1].clone();
        if last.start < at && at < last.end() {
            let (a, mut b) = last.split_at(at, map);
            b.id = ClipId(format!("{}/{}", c.id.0, pieces.len()));
            pieces.pop();
            pieces.extend([a, b]);
        }
    }
    for p in &mut pieces {
        p.muted |= p.start < from || p.end() > to;
    }
    pieces
}

fn track_of(s: &ProjectSnapshot, ids: &[ClipId]) -> Result<NodeId> {
    let first = ids.first().ok_or_else(|| no("say which clips to bounce"))?;
    let walk = s.walk();
    let on = |n: &NodeSnapshot, id: &ClipId| n.clips.iter().any(|c| c.id == *id);
    let node = walk.iter().map(|(_, n)| *n).find(|n| on(n, first));
    let node = node.ok_or_else(|| no(format!("there's no clip {first}")))?;
    if !ids.iter().all(|id| on(node, id)) {
        return Err(no("clips are bounced one track at a time"));
    }
    Ok(node.id)
}

#[cfg(test)]
mod tests;
