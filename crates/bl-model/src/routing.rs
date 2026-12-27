//! Where each track's sound comes from and goes: its input, its output and
//! its sends (Logic-style: one click each in the inspector).
//!
//! Stored in the node's meta map:
//! - `input`: `"none"`, `"3"` (mono input 3) or `"1-2"` (a stereo pair).
//! - `output`: `"main"` or the id of a bus (a summing stack or an aux track).
//! - `sends`: a list of maps `{to, level_db, pre}`.
//!
//! Anything missing or damaged reads as the default; a route that would feed
//! a bus back into itself is refused when it's made. The audio follows these
//! with the mixer (M3).

use crate::{
    get_bool, get_f64, get_str, ModelError, NodeId, NodeKind, NodeSnapshot, Project,
    ProjectSnapshot, Result,
};
use loro::{LoroList, LoroMap, ValueOrContainer};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// The highest input channel number (interfaces with more are rare).
pub const MAX_INPUT: u16 = 256;
/// Sends per track or bus.
pub const MAX_SENDS: usize = 8;
pub const SEND_MIN_DB: f64 = -96.0;
pub const SEND_MAX_DB: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Input {
    #[default]
    None,
    /// One input channel (1-based).
    Mono(u16),
    /// A stereo pair starting at this channel (1-2, 3-4, …).
    Stereo(u16),
    /// Live MIDI from the MIDI inputs switched on on this machine (an
    /// instrument track's input). Which devices are on is a setting of each
    /// computer, not of the song, since collaborators' devices differ.
    Midi,
}

impl Input {
    /// `none`, `3`, `in 3`, `1-2`, `in 1-2`, `midi`.
    pub fn parse(s: &str) -> Option<Input> {
        let s = s.trim().to_ascii_lowercase();
        if matches!(s.as_str(), "midi" | "midi in" | "midi input") {
            return Some(Input::Midi);
        }
        let s = s.strip_prefix("in").map(str::trim).unwrap_or(&s);
        if s == "none" || s == "off" || s == "no input" {
            return Some(Input::None);
        }
        let ok = |n: u16| (1..=MAX_INPUT).contains(&n);
        if let Some((a, b)) = s.split_once('-') {
            let (a, b) = (a.trim().parse::<u16>().ok()?, b.trim().parse::<u16>().ok()?);
            return (ok(a) && b == a + 1).then_some(Input::Stereo(a));
        }
        let n = s.parse::<u16>().ok()?;
        ok(n).then_some(Input::Mono(n))
    }

    pub fn as_stored(self) -> String {
        match self {
            Input::None => "none".into(),
            Input::Mono(n) => n.to_string(),
            Input::Stereo(n) => format!("{}-{}", n, n + 1),
            Input::Midi => "midi".into(),
        }
    }

    /// Whether a track of `kind` can listen to this (audio inputs on audio
    /// tracks, MIDI on instrument tracks, nothing anywhere).
    pub fn fits(self, kind: NodeKind) -> bool {
        match self {
            Input::None => true,
            Input::Midi => kind == NodeKind::InstrumentTrack,
            Input::Mono(_) | Input::Stereo(_) => kind == NodeKind::AudioTrack,
        }
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Input::None => f.write_str("No input"),
            Input::Mono(n) => write!(f, "In {n}"),
            Input::Stereo(n) => write!(f, "In {}-{}", n, n + 1),
            Input::Midi => f.write_str("MIDI in"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Output {
    #[default]
    Main,
    Bus(NodeId),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Send {
    pub to: NodeId,
    pub level_db: f64,
    /// Taken before the fader (for headphone mixes) instead of after it.
    pub pre: bool,
    /// Off, nothing goes there; its level and its lane wait.
    pub on: bool,
}

/// What a node may be routed into.
pub fn is_bus(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::SummingStack | NodeKind::AuxTrack)
}

pub(crate) fn send_db(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(SEND_MIN_DB, SEND_MAX_DB)
    } else {
        0.0
    }
}

pub(crate) fn read_input(m: &LoroMap, kind: NodeKind) -> Input {
    match get_str(m, "input") {
        // A damaged or mismatched input (MIDI on an audio track) reads as none.
        Some(s) => Input::parse(&s)
            .filter(|i| i.fits(kind))
            .unwrap_or_default(),
        // New audio tracks listen to input 1 and instrument tracks to MIDI,
        // as in most DAWs.
        None if kind == NodeKind::AudioTrack => Input::Mono(1),
        None if kind == NodeKind::InstrumentTrack => Input::Midi,
        None => Input::None,
    }
}

pub(crate) fn read_output(m: &LoroMap) -> Output {
    get_str(m, "output")
        .filter(|s| s != "main")
        .and_then(|s| s.parse::<NodeId>().ok())
        .map_or(Output::Main, Output::Bus)
}

pub(crate) fn read_sends(m: &LoroMap) -> Vec<Send> {
    let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get("sends") else {
        return Vec::new();
    };
    let mut out: Vec<Send> = Vec::new();
    for i in 0..l.len().min(MAX_SENDS * 4) {
        let Some(ValueOrContainer::Container(loro::Container::Map(s))) = l.get(i) else {
            continue;
        };
        let Some(to) = get_str(&s, "to").and_then(|t| t.parse::<NodeId>().ok()) else {
            continue;
        };
        if out.iter().any(|o| o.to == to) || out.len() >= MAX_SENDS {
            continue;
        }
        out.push(Send {
            to,
            level_db: send_db(get_f64(&s, "level_db").unwrap_or(0.0)),
            pre: get_bool(&s, "pre").unwrap_or(false),
            on: get_bool(&s, "on").unwrap_or(true),
        });
    }
    out
}

/// Every place each node's sound goes: its output (or what it sits in that
/// sums), and its sends. `moved`: with this one inside that other.
fn feeds(snap: &ProjectSnapshot, moved: Option<(NodeId, NodeId)>) -> HashMap<NodeId, Vec<NodeId>> {
    let walk = snap.walk();
    let nodes: HashMap<NodeId, &NodeSnapshot> = walk.iter().map(|(_, n)| (n.id, *n)).collect();
    let mut parents: HashMap<NodeId, NodeId> = HashMap::new();
    for (_, n) in &walk {
        parents.extend(n.children.iter().map(|c| (c.id, n.id)));
    }
    parents.extend(moved);
    // A folder with sends of its own sums what's in it to have something to
    // send.
    let sums = |id: &NodeId| {
        let n = nodes.get(id);
        n.is_some_and(|n| n.kind == NodeKind::SummingStack || !n.sends.is_empty())
    };
    let out = |n: &NodeSnapshot| {
        let mut out: Vec<NodeId> = n.sends.iter().map(|s| s.to).collect();
        match n.output {
            Output::Bus(b) => out.push(b),
            Output::Main => {
                let above = std::iter::successors(parents.get(&n.id), |p| parents.get(p));
                out.extend(above.take(nodes.len()).find(|p| sums(p)));
            }
        }
        out
    };
    walk.iter().map(|(_, n)| (n.id, out(n))).collect()
}

fn arrives(
    feeds: &HashMap<NodeId, Vec<NodeId>>,
    from: NodeId,
    at: impl Fn(NodeId) -> bool,
) -> bool {
    let mut seen = HashSet::new();
    let mut todo = vec![from];
    while let Some(n) = todo.pop() {
        if at(n) {
            return true;
        }
        if seen.insert(n) {
            todo.extend(feeds.get(&n).into_iter().flatten());
        }
    }
    false
}

/// True if sound leaving `from` could arrive back at `to`'s input path, i.e.
/// routing `to` into `from` would make a loop.
pub(crate) fn reaches(snap: &ProjectSnapshot, from: NodeId, to: NodeId) -> bool {
    arrives(&feeds(snap, None), from, |n| n == to)
}

/// Whether moving `id` into `parent` would feed something back into itself:
/// a bus into the stack that sends to it.
pub(crate) fn move_loops(snap: &ProjectSnapshot, id: NodeId, parent: NodeId) -> bool {
    let Some(n) = snap.find(id) else {
        return false;
    };
    let feeds = feeds(snap, Some((id, parent)));
    let mut inside = vec![n];
    while let Some(n) = inside.pop() {
        inside.extend(&n.children);
        let next = feeds.get(&n.id).into_iter().flatten();
        if next.copied().any(|b| arrives(&feeds, b, |x| x == n.id)) {
            return true;
        }
    }
    false
}

/// Whether a node's output can go to such a bus. A plain folder only sits
/// somewhere: the engine has nothing of it to send to an aux.
pub fn can_go(from: NodeKind, bus: NodeKind) -> bool {
    from != NodeKind::FolderStack || bus == NodeKind::SummingStack
}

/// Whether `id` sits in a folder and its sound goes where the folder's does.
fn plays_into(folder: &NodeSnapshot, id: NodeId) -> bool {
    folder.children.iter().any(|c| {
        let through = c.output == Output::Main;
        through && (c.id == id || c.kind == NodeKind::FolderStack && plays_into(c, id))
    })
}

impl Project {
    fn check_route(&self, from: NodeId, bus: NodeId) -> Result<()> {
        if from == bus {
            return Err(ModelError::Invalid("a track can't feed itself".into()));
        }
        let k = self.kind(bus)?;
        if !is_bus(k) {
            return Err(ModelError::Invalid(format!(
                "only busses (summing stacks and aux tracks) take a route, not a {}",
                k.as_str().replace('_', " ")
            )));
        }
        let snap = self.snapshot();
        // The bus's own sound must never come back to `from`, nor to what's
        // in it: a folder sums once it has a send.
        let feeds = feeds(&snap, None);
        let folder = snap
            .find(from)
            .filter(|n| n.kind == NodeKind::FolderStack && n.sends.is_empty());
        let comes_back = arrives(&feeds, bus, |n| {
            n == from || folder.is_some_and(|f| plays_into(f, n))
        });
        if comes_back {
            return Err(ModelError::Invalid(
                "that would feed the bus back into itself".into(),
            ));
        }
        Ok(())
    }

    /// Set where a track listens. Stacks and busses have no input.
    pub fn set_input(&mut self, id: NodeId, input: Input) -> Result<()> {
        let k = self.kind(id)?;
        if !k.holds_clips() && input != Input::None {
            return Err(ModelError::NotATrack(id, k));
        }
        if !input.fits(k) {
            return Err(ModelError::Invalid(if input == Input::Midi {
                "only instrument tracks listen to MIDI".into()
            } else {
                "an instrument track listens to MIDI (track.input <track> midi), not an audio input"
                    .into()
            }));
        }
        self.meta(id)?.insert("input", input.as_stored())?;
        self.doc.commit();
        Ok(())
    }

    /// Send a node's output to the main bus or to a bus. A folder can go in
    /// a summing stack, but not to a bus.
    pub fn set_output(&mut self, id: NodeId, out: Output) -> Result<()> {
        let m = self.meta(id)?;
        match out {
            Output::Main => m.insert("output", "main")?,
            Output::Bus(b) => {
                self.check_route(id, b)?;
                if !can_go(self.kind(id)?, self.kind(b)?) {
                    return Err(ModelError::Invalid(
                        "a folder has no sound of its own: send the tracks in it there, or make it a summing stack".into(),
                    ));
                }
                m.insert("output", b.to_string())?
            }
        }
        self.doc.commit();
        Ok(())
    }

    /// Add a send to a bus, or change the one that's there (off, it stays off).
    pub fn set_send(&mut self, id: NodeId, to: NodeId, level_db: f64, pre: bool) -> Result<()> {
        if !level_db.is_finite() {
            return Err(ModelError::Invalid("a send level needs a number".into()));
        }
        let m = self.meta(id)?;
        let existing = read_sends(&m);
        if !existing.iter().any(|s| s.to == to) {
            if existing.len() >= MAX_SENDS {
                return Err(ModelError::Invalid(format!(
                    "a track has at most {MAX_SENDS} sends"
                )));
            }
            self.check_route(id, to)?;
        }
        let mut sends = existing;
        match sends.iter_mut().find(|s| s.to == to) {
            Some(s) => {
                s.level_db = send_db(level_db);
                s.pre = pre;
            }
            None => sends.push(Send {
                to,
                level_db: send_db(level_db),
                pre,
                on: true,
            }),
        }
        write_sends(&m, &sends)?;
        self.doc.commit();
        Ok(())
    }

    /// Switch a send off, or on again.
    pub fn set_send_on(&mut self, id: NodeId, to: NodeId, on: bool) -> Result<()> {
        let m = self.meta(id)?;
        let mut sends = read_sends(&m);
        let Some(s) = sends.iter_mut().find(|s| s.to == to) else {
            return Err(ModelError::Invalid("there's no send to that bus".into()));
        };
        s.on = on;
        write_sends(&m, &sends)?;
        self.doc.commit();
        Ok(())
    }

    /// Take a send away. Removing one that isn't there is an error.
    pub fn remove_send(&mut self, id: NodeId, to: NodeId) -> Result<()> {
        let m = self.meta(id)?;
        let mut sends = read_sends(&m);
        let before = sends.len();
        sends.retain(|s| s.to != to);
        if sends.len() == before {
            return Err(ModelError::Invalid("there's no send to that bus".into()));
        }
        write_sends(&m, &sends)?;
        self.doc.commit();
        Ok(())
    }
}

fn write_sends(m: &LoroMap, sends: &[Send]) -> Result<()> {
    let l = m.insert_container("sends", LoroList::new())?;
    for s in sends {
        let e = l.push_container(LoroMap::new())?;
        e.insert("to", s.to.to_string())?;
        e.insert("level_db", s.level_db)?;
        e.insert("pre", s.pre)?;
        if !s.on {
            e.insert("on", false)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_read_like_a_patchbay() {
        assert_eq!(Input::parse("3"), Some(Input::Mono(3)));
        assert_eq!(Input::parse("In 1-2"), Some(Input::Stereo(1)));
        assert_eq!(Input::parse("none"), Some(Input::None));
        for bad in ["0", "1-3", "2-1", "257", "-1", "", "in", "1-2-3", "x"] {
            assert_eq!(Input::parse(bad), None, "{bad}");
        }
        assert_eq!(Input::parse(" MIDI "), Some(Input::Midi));
        for i in [Input::None, Input::Mono(7), Input::Stereo(3), Input::Midi] {
            assert_eq!(Input::parse(&i.as_stored()), Some(i));
        }
        assert_eq!(Input::Stereo(3).to_string(), "In 3-4");
    }

    #[test]
    fn a_bus_isnt_moved_into_what_sends_to_it() {
        let mut p = Project::new(Some(1)).unwrap();
        let drums = p.add_node(None, NodeKind::SummingStack, "Drums").unwrap();
        let fx = p.add_node(None, NodeKind::FolderStack, "FX").unwrap();
        let room = p.add_node(Some(fx), NodeKind::AuxTrack, "Room").unwrap();
        let hall = p.add_node(None, NodeKind::AuxTrack, "Hall").unwrap();
        p.set_send(drums, room, -6.0, false).unwrap();
        for id in [room, fx] {
            let why = p.move_node(id, Some(drums), None).unwrap_err().to_string();
            assert!(why.contains("back into itself"), "{why}");
        }
        p.move_node(hall, Some(drums), None).unwrap();
        // Sent somewhere else, it isn't heard in there.
        p.move_node(hall, None, None).unwrap();
        p.set_output(room, Output::Bus(hall)).unwrap();
        p.move_node(room, Some(drums), None).unwrap();
    }

    #[test]
    fn a_folder_with_a_send_sums_whats_in_it() {
        let mut p = Project::new(Some(1)).unwrap();
        let folder = p.add_node(None, NodeKind::FolderStack, "F").unwrap();
        let within = p
            .add_node(Some(folder), NodeKind::FolderStack, "G")
            .unwrap();
        let room = p
            .add_node(Some(within), NodeKind::AuxTrack, "Room")
            .unwrap();
        let hall = p.add_node(None, NodeKind::AuxTrack, "Hall").unwrap();
        assert!(p.set_send(folder, room, 0.0, true).is_err());
        p.set_send(folder, hall, 0.0, true).unwrap();
        assert!(p.set_send(hall, room, 0.0, true).is_err());
        assert!(p.set_send(folder, room, 0.0, true).is_err());
        assert!(p.move_node(hall, Some(within), None).is_err());
    }

    #[test]
    fn routes_go_to_busses_and_never_loop() {
        let mut p = Project::new(Some(1)).unwrap();
        let drums = p.add_node(None, NodeKind::SummingStack, "Drums").unwrap();
        let kick = p
            .add_node(Some(drums), NodeKind::AudioTrack, "Kick")
            .unwrap();
        let verb = p.add_node(None, NodeKind::AuxTrack, "Verb").unwrap();
        let delay = p.add_node(None, NodeKind::AuxTrack, "Delay").unwrap();
        let vox = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();

        assert_eq!(
            p.snapshot().find(kick).unwrap().input,
            Input::Mono(1),
            "audio tracks start on input 1"
        );
        p.set_input(vox, Input::Stereo(3)).unwrap();
        assert!(
            p.set_input(drums, Input::Mono(1)).is_err(),
            "stacks have no input"
        );

        p.set_send(vox, verb, -12.0, false).unwrap();
        p.set_send(vox, verb, -6.0, true).unwrap();
        let s = p.snapshot().find(vox).unwrap().sends.clone();
        assert_eq!(
            s,
            vec![Send {
                to: verb,
                level_db: -6.0,
                pre: true,
                on: true
            }],
            "a second send to the same bus changes it"
        );
        p.set_send(verb, delay, 0.0, false).unwrap();
        assert!(
            p.set_send(delay, verb, 0.0, false).is_err(),
            "verb → delay → verb loops"
        );
        assert!(p.set_output(delay, Output::Bus(verb)).is_err());
        assert!(p.set_send(vox, vox, 0.0, false).is_err());
        assert!(
            p.set_send(vox, kick, 0.0, false).is_err(),
            "only busses take sends"
        );
        // The stack's own sound can't go back into one of its tracks' busses that feed it.
        p.set_output(verb, Output::Bus(drums)).unwrap();
        assert!(
            p.set_send(drums, verb, 0.0, false).is_err(),
            "drums → verb → drums loops"
        );
        assert!(p.set_output(drums, Output::Bus(drums)).is_err());

        p.set_send(vox, delay, 99.0, false).unwrap();
        assert_eq!(
            p.snapshot().find(vox).unwrap().sends[1].level_db,
            SEND_MAX_DB
        );
        p.remove_send(vox, verb).unwrap();
        assert!(p.remove_send(vox, verb).is_err());
        assert!(p.set_send(vox, delay, f64::NAN, false).is_err());

        // Survives a save and load, and a deleted bus just leaves a dangling id behind.
        let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(q.snapshot().find(vox).unwrap().sends.len(), 1);
        assert_eq!(q.snapshot().find(vox).unwrap().input, Input::Stereo(3));
    }

    #[test]
    fn a_send_switched_off_keeps_its_level_and_stays_off_when_that_changes() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        let b = p.add_node(None, NodeKind::AuxTrack, "B").unwrap();
        assert!(p.set_send_on(t, b, false).is_err(), "there's none");
        p.set_send(t, b, -9.0, true).unwrap();
        p.set_send_on(t, b, false).unwrap();
        let is = |p: &Project| p.snapshot().find(t).unwrap().sends[0];
        assert_eq!(
            (is(&p).on, is(&p).level_db, is(&p).pre),
            (false, -9.0, true)
        );
        p.set_send(t, b, -3.0, true).unwrap();
        assert!(!is(&p).on);
        let mut q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert!(!is(&q).on);
        q.set_send_on(t, b, true).unwrap();
        assert_eq!((is(&q).on, is(&q).level_db), (true, -3.0));
        // Nonsense in its place is a send that's on.
        let m = q.meta(t).unwrap();
        let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get("sends") else {
            panic!("no sends");
        };
        let Some(ValueOrContainer::Container(loro::Container::Map(s))) = l.get(0) else {
            panic!("no send");
        };
        s.insert("on", "maybe").unwrap();
        assert!(is(&q).on);
    }

    #[test]
    fn sends_are_capped() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        let busses: Vec<_> = (0..=MAX_SENDS)
            .map(|i| {
                p.add_node(None, NodeKind::AuxTrack, &format!("B{i}"))
                    .unwrap()
            })
            .collect();
        for b in &busses[..MAX_SENDS] {
            p.set_send(t, *b, 0.0, false).unwrap();
        }
        assert!(p.set_send(t, busses[MAX_SENDS], 0.0, false).is_err());
    }

    #[test]
    fn instrument_tracks_listen_to_midi_and_audio_tracks_to_audio() {
        let mut p = Project::new(Some(1)).unwrap();
        let k = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let a = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        let s = p.snapshot();
        assert_eq!(s.find(k).unwrap().input, Input::Midi, "by default");
        assert_eq!(s.find(a).unwrap().input, Input::Mono(1));
        assert!(p.set_input(a, Input::Midi).is_err());
        assert!(p.set_input(k, Input::Stereo(1)).is_err());
        p.set_input(k, Input::None).unwrap();
        assert_eq!(p.snapshot().find(k).unwrap().input, Input::None);
        // A hostile document: MIDI written onto an audio track reads as none.
        p.meta(a).unwrap().insert("input", "midi").unwrap();
        p.meta(k).unwrap().insert("input", "3").unwrap();
        let s = p.snapshot();
        assert_eq!(s.find(a).unwrap().input, Input::None);
        assert_eq!(s.find(k).unwrap().input, Input::None);
    }
}
