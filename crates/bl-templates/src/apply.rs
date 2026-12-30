//! Putting a template into a song. Everything goes through the model's own
//! checked edits, each function is one undo step, and a failure half way
//! leaves the song as it was.

use crate::capture;
use crate::format::{Plugin, Ref, Template, Track};
use bl_model::{
    Input, Insert, ModelError, Modulator, NodeId, NodeKind, NodeSnapshot, Output, Project,
    ProjectSnapshot, Result, Strip, MAX_MODULATORS, MAX_MOD_TARGETS, MAX_PARAMS,
};
use std::collections::{HashMap, HashSet};

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Added {
    /// The tracks made at the top of the template, in order.
    pub ids: Vec<NodeId>,
    /// Buses the template sends to or listens to that this song doesn't
    /// have: those routes were left out.
    pub missing: Vec<String>,
}

fn bad(m: impl Into<String>) -> ModelError {
    ModelError::Invalid(m.into())
}

/// Which track a reference means in this song.
struct Finder {
    here: HashMap<u32, NodeId>,
    /// Lower-case names, the first of each.
    named: HashMap<String, NodeId>,
    missing: Vec<String>,
}

impl Finder {
    fn new(s: &ProjectSnapshot) -> Finder {
        let mut named = HashMap::new();
        for (_, n) in s.walk() {
            named.entry(n.name.to_lowercase()).or_insert(n.id);
        }
        Finder {
            here: HashMap::new(),
            named,
            missing: Vec::new(),
        }
    }

    fn find(&mut self, r: &Ref) -> Option<NodeId> {
        let (found, what) = match r {
            Ref::Here(n) => (self.here.get(n).copied(), format!("track {n}")),
            Ref::Named(n) => (self.named.get(&n.to_lowercase()).copied(), n.clone()),
        };
        if found.is_none() && !self.missing.contains(&what) && self.missing.len() < 32 {
            self.missing.push(what);
        }
        found
    }
}

/// A name no top-level track has yet: `base`, else `base 2`, `base 3`...
pub fn free_name<'a>(taken: impl IntoIterator<Item = &'a str>, base: &str) -> String {
    let taken: HashSet<String> = taken.into_iter().map(str::to_lowercase).collect();
    if !taken.contains(&base.to_lowercase()) {
        return base.to_owned();
    }
    (2..)
        .map(|k| format!("{base} {k}"))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_default()
}

fn plugin(p: &Plugin, find: &mut Finder) -> Insert {
    let pairs = |m: &std::collections::BTreeMap<String, f64>, most: usize| -> Vec<(String, f64)> {
        m.iter()
            .filter(|(k, v)| !k.is_empty() && v.is_finite())
            .take(most)
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    };
    let mut i = Insert::new(&p.plugin, pairs(&p.settings, MAX_PARAMS));
    i.bypass = p.bypass;
    i.gain_match = p.gain_match;
    i.mix = p.mix.map_or(bl_model::ALL_WET, bl_model::mix_percent);
    i.state = p.state.clone().filter(|h| bl_model::is_state_hash(h));
    i.sidechain = p.sidechain.as_ref().and_then(|r| find.find(r));
    i.modulators = p
        .modulators
        .iter()
        .take(MAX_MODULATORS)
        .map(|m| {
            let mut one = Modulator::new(&m.kind, pairs(&m.settings, MAX_PARAMS));
            one.on = !m.off;
            one.targets = pairs(&m.moves, MAX_MOD_TARGETS)
                .into_iter()
                .map(|(k, v)| (k, v.clamp(-1.0, 1.0)))
                .collect();
            one
        })
        .collect();
    i
}

/// A list's plugins, ready for the model, with sidechains looked up in the
/// song as it is.
pub fn inserts(list: &[Plugin], s: &ProjectSnapshot) -> (Vec<Insert>, Vec<String>) {
    let mut find = Finder::new(s);
    let out = list.iter().map(|p| plugin(p, &mut find)).collect();
    (out, find.missing)
}

/// Add every track of a template at the end of the song, or inside `parent`.
/// Top-level names already taken get a number.
pub fn add(p: &mut Project, t: &Template, parent: Option<NodeId>) -> Result<Added> {
    p.together(|p| {
        let s = p.snapshot();
        let mut find = Finder::new(&s);
        let beside: &[NodeSnapshot] = match parent {
            None => &s.roots,
            Some(id) => s.find(id).map_or(&[], |n| &n.children),
        };
        let mut taken: Vec<String> = beside.iter().map(|n| n.name.clone()).collect();
        let mut made = Vec::new();
        let mut ids = Vec::new();
        for one in &t.tracks {
            let name = free_name(taken.iter().map(String::as_str), &one.name);
            ids.push(make(p, one, &name, parent, &mut find, &mut made)?);
            taken.push(name);
        }
        // Routes last, when everything they can point at is there.
        for (one, id) in made {
            wire(p, one, id, &mut find)?;
        }
        Ok(Added {
            ids,
            missing: find.missing,
        })
    })
}

/// The name for a copy: "Vox" makes "Vox 2", and "Audio 1" makes "Audio 2".
fn next_name(s: &ProjectSnapshot, name: &str) -> String {
    let taken: HashSet<String> = s
        .walk()
        .iter()
        .map(|(_, n)| n.name.to_lowercase())
        .collect();
    let numbered = name
        .rsplit_once(' ')
        .and_then(|(base, n)| Some((base, n.parse::<u32>().ok()?)));
    let (base, from) = numbered.map_or((name, 2), |(b, n)| (b, u64::from(n) + 1));
    (from..)
        .map(|k| format!("{base} {k}"))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_default()
}

/// Another track like this one, right below it: its instrument, MIDI FX,
/// inserts, sends, routes and settings, but no clips, takes or lanes, and not
/// armed. A stack is copied with everything in it.
pub fn duplicate(p: &mut Project, id: NodeId) -> Result<NodeId> {
    let s = p.snapshot();
    let node = s.find(id).ok_or_else(|| bad("there's no such track"))?;
    let (parent, at) = place(&s.roots, None, id).ok_or_else(|| bad("there's no such track"))?;
    let (t, numbers) = capture::again(node, &s);
    let mut inside = Vec::new();
    all_in(node, &mut inside);
    let own: HashSet<NodeId> = inside.iter().map(|n| n.id).collect();
    p.together(|p| {
        let mut find = Finder::new(&s);
        find.here = numbers
            .iter()
            .filter(|(id, _)| !own.contains(id))
            .map(|(id, n)| (*n, *id))
            .collect();
        let mut made = Vec::new();
        let copy = make(
            p,
            &t,
            &next_name(&s, &node.name),
            parent,
            &mut find,
            &mut made,
        )?;
        p.move_node(copy, parent, Some(at + 1))?;
        // Both lists go down the stack in the same order.
        for (&(one, new), was) in made.iter().zip(&inside) {
            wire(p, one, new, &mut find)?;
            if was.solo {
                p.set_solo(new, true)?;
            }
            if !was.monitor && (was.kind == NodeKind::AudioTrack || was.kind.is_scope()) {
                p.set_monitor(new, false)?;
            }
            // One you can't see would be copied unseen: only what's in it.
            if was.hidden && was.id != id {
                p.set_hidden(new, true)?;
            }
        }
        Ok(copy)
    })
}

/// What a track is in, and its place there.
fn place(
    beside: &[NodeSnapshot],
    parent: Option<NodeId>,
    id: NodeId,
) -> Option<(Option<NodeId>, usize)> {
    if let Some(at) = beside.iter().position(|n| n.id == id) {
        return Some((parent, at));
    }
    beside
        .iter()
        .find_map(|n| place(&n.children, Some(n.id), id))
}

fn all_in<'a>(n: &'a NodeSnapshot, all: &mut Vec<&'a NodeSnapshot>) {
    all.push(n);
    for c in &n.children {
        all_in(c, all);
    }
}

fn make<'t>(
    p: &mut Project,
    t: &'t Track,
    name: &str,
    parent: Option<NodeId>,
    find: &mut Finder,
    made: &mut Vec<(&'t Track, NodeId)>,
) -> Result<NodeId> {
    let kind = NodeKind::parse(&t.kind)
        .ok_or_else(|| bad(format!("\"{}\" isn't a kind of track", t.kind)))?;
    if !kind.is_scope() && !t.tracks.is_empty() {
        return Err(bad(format!(
            "\"{}\" is a track, so nothing can be inside it",
            t.name
        )));
    }
    let id = p.add_node(parent, kind, name)?;
    if find.here.insert(t.id, id).is_some() {
        return Err(bad(format!("two tracks are both number {}", t.id)));
    }
    made.push((t, id));
    for c in &t.tracks {
        make(p, c, &c.name, Some(id), find, made)?;
    }
    Ok(id)
}

fn wire(p: &mut Project, t: &Track, id: NodeId, find: &mut Finder) -> Result<()> {
    if t.fader_db != 0.0 {
        p.set_fader_db(id, t.fader_db)?;
    }
    if t.pan != 0.0 {
        p.set_pan(id, t.pan)?;
    }
    if t.mute {
        p.set_mute(id, true)?;
    }
    if t.off {
        p.set_active(id, false)?;
    }
    if let Some(i) = t.input.as_deref().and_then(Input::parse) {
        if i.fits(p.kind(id)?) {
            p.set_input(id, i)?;
        }
    }
    if let Some(bus) = t.output.as_ref().and_then(|r| find.find(r)) {
        p.set_output(id, Output::Bus(bus))?;
    }
    sound(p, t, id, find)
}

/// The part of a track that makes its sound: what a patch puts on a track
/// that's already there.
fn sound(p: &mut Project, t: &Track, id: NodeId, find: &mut Finder) -> Result<()> {
    let kind = p.kind(id)?;
    if t.mono {
        p.set_mono(id, true)?;
    }
    if kind == NodeKind::InstrumentTrack {
        let i = t.instrument.as_ref().map(|i| plugin(i, find));
        p.set_instrument(id, i.as_ref())?;
        let fx: Vec<Insert> = t.midi_fx.iter().map(|i| plugin(i, find)).collect();
        p.set_midi_fx(id, &fx)?;
    }
    if !t.inserts.is_empty() {
        let list: Vec<Insert> = t.inserts.iter().map(|i| plugin(i, find)).collect();
        p.set_inserts(id, &list)?;
    }
    for s in &t.sends {
        if let Some(to) = find.find(&s.to) {
            p.set_send(id, to, s.level_db, s.pre)?;
            if s.off {
                p.set_send_on(id, to, false)?;
            }
        }
    }
    Ok(())
}

/// Put a one-track patch's sound on a track: its instrument, MIDI FX,
/// inserts, sends and mono switch take the place of what's there. Its
/// name, clips, fader, pan, input and output stay.
pub fn put_on(p: &mut Project, t: &Template, id: NodeId) -> Result<Added> {
    let [one] = t.tracks.as_slice() else {
        return Err(bad("a patch holds one track or stack, and this doesn't"));
    };
    let from = NodeKind::parse(&one.kind)
        .ok_or_else(|| bad(format!("\"{}\" isn't a kind of track", one.kind)))?;
    if from.is_scope() {
        return Err(bad(format!(
            "\"{}\" is a whole stack: add it to the song instead (patch.add)",
            t.name
        )));
    }
    let to = p.kind(id)?;
    if one.instrument.is_some() && to != NodeKind::InstrumentTrack {
        return Err(bad(format!(
            "\"{}\" has an instrument, so it goes on an instrument track",
            t.name
        )));
    }
    if to == NodeKind::InstrumentTrack && from != NodeKind::InstrumentTrack {
        return Err(bad(format!(
            "\"{}\" has no instrument, so it would leave this track silent: use its inserts as a strip instead",
            t.name
        )));
    }
    p.together(|p| {
        let s = p.snapshot();
        let mut find = Finder::new(&s);
        if let Some(n) = s.find(id) {
            for old in &n.sends {
                p.remove_send(id, old.to)?;
            }
            if n.mono {
                p.set_mono(id, false)?;
            }
            if !n.inserts.is_empty() {
                p.set_inserts(id, &[])?;
            }
        }
        sound(p, one, id, &mut find)?;
        Ok(Added {
            ids: vec![id],
            missing: find.missing,
        })
    })
}

/// Make an empty song from a song template: settings, master and tracks.
/// What can't be read of a setting keeps its usual value.
pub fn fill(p: &mut Project, t: &Template) -> Result<Added> {
    let Some(g) = &t.song else {
        return Err(bad(format!("\"{}\" isn't a song template", t.name)));
    };
    p.together(|p| {
        p.set_tempo(g.tempo)?;
        if let Ok(m) = g.meter.parse() {
            p.set_meter(m)?;
        }
        p.set_key(g.key.as_deref().and_then(|k| k.parse().ok()))?;
        p.set_scale_lock(g.scale_lock.as_deref().and_then(|k| k.parse().ok()))?;
        if let Some(c) = bl_model::ClickMode::parse(&g.click) {
            p.set_click(c)?;
        }
        p.set_click_level(g.click_level_db)?;
        p.set_count_in(g.count_in_bars)?;
        p.set_loudness_target(g.loudness_target)?;
        p.set_master_fader_db(g.master_fader_db)?;
        for (kind, strip) in &g.new_tracks {
            if NodeKind::parse(kind).is_some() {
                p.set_strip_default(kind, Some(strip))?;
            }
        }
        let mut added = add(p, t, None)?;
        // The master can listen to a track, so it comes after them.
        let (list, missing) = inserts(&g.master, &p.snapshot());
        p.set_inserts(Strip::Master, &list)?;
        added.missing.extend(missing);
        Ok(added)
    })
}
