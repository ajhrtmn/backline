//! Taking a template from a song.

use crate::format::{Kind, ModulatorT, Plugin, Ref, SendT, SongT, Template, Track};
use bl_model::{Input, Insert, NodeId, NodeKind, NodeSnapshot, Output, Project, ProjectSnapshot};
use std::collections::HashMap;

/// The kinds of track that can have a default strip.
const WITH_DEFAULTS: [NodeKind; 4] = [
    NodeKind::AudioTrack,
    NodeKind::InstrumentTrack,
    NodeKind::AuxTrack,
    NodeKind::SummingStack,
];

/// How to write down which track something points at.
struct Names<'a> {
    here: HashMap<NodeId, u32>,
    song: &'a ProjectSnapshot,
}

impl Names<'_> {
    /// `None` when the track is gone.
    fn of(&self, id: NodeId) -> Option<Ref> {
        match self.here.get(&id) {
            Some(n) => Some(Ref::Here(*n)),
            None => self.song.find(id).map(|n| Ref::Named(n.name.clone())),
        }
    }
}

/// Inserts alone, from any track or the master.
pub fn strip(name: &str, inserts: &[Insert], song: &ProjectSnapshot) -> Template {
    let names = Names {
        here: HashMap::new(),
        song,
    };
    let mut t = Template::new(Kind::Strip, name);
    t.inserts = inserts.iter().map(|i| plugin(i, &names)).collect();
    t
}

/// One track, or a stack with everything in it.
pub fn patch(name: &str, node: &NodeSnapshot, song: &ProjectSnapshot) -> Template {
    let mut t = Template::new(Kind::Patch, name);
    t.tracks = tracks(std::slice::from_ref(node), song);
    t
}

/// One track or stack to be put in the same song again: every track of the
/// song has a number, so what it points at is found whatever it's called.
pub(crate) fn again(node: &NodeSnapshot, song: &ProjectSnapshot) -> (Track, HashMap<NodeId, u32>) {
    let names = Names {
        here: numbers(&song.roots),
        song,
    };
    (track(node, &names), names.here)
}

/// A whole song's tracks, master and settings.
pub fn song(name: &str, p: &Project) -> Template {
    let s = p.snapshot();
    let g = &s.settings;
    let mut t = Template::new(Kind::Song, name);
    t.tracks = tracks(&s.roots, &s);
    let names = Names {
        here: numbers(&s.roots),
        song: &s,
    };
    t.song = Some(SongT {
        tempo: s.tempo.start_bpm(),
        meter: g.meter.to_string(),
        key: g.key.map(|k| k.to_string()),
        scale_lock: g.scale_lock.map(|k| k.to_string()),
        click: g.click.as_str().into(),
        click_level_db: g.click_level_db,
        count_in_bars: g.count_in_bars,
        loudness_target: g.loudness_target,
        master_fader_db: g.master_fader_db,
        new_tracks: WITH_DEFAULTS
            .iter()
            .filter_map(|k| Some((k.as_str().to_owned(), p.strip_default(k.as_str())?)))
            .collect(),
        master: p
            .master_inserts()
            .iter()
            .map(|i| plugin(i, &names))
            .collect(),
    });
    t
}

fn numbers(roots: &[NodeSnapshot]) -> HashMap<NodeId, u32> {
    fn go(n: &NodeSnapshot, all: &mut HashMap<NodeId, u32>) {
        let next = all.len() as u32 + 1;
        all.insert(n.id, next);
        for c in &n.children {
            go(c, all);
        }
    }
    let mut all = HashMap::new();
    for n in roots {
        go(n, &mut all);
    }
    all
}

fn tracks(roots: &[NodeSnapshot], song: &ProjectSnapshot) -> Vec<Track> {
    let names = Names {
        here: numbers(roots),
        song,
    };
    roots.iter().map(|n| track(n, &names)).collect()
}

fn track(n: &NodeSnapshot, names: &Names) -> Track {
    Track {
        id: names.here.get(&n.id).copied().unwrap_or(0),
        kind: n.kind.as_str().into(),
        name: n.name.clone(),
        fader_db: n.fader_db,
        pan: n.pan,
        mono: n.mono,
        mute: n.mute,
        off: !n.active,
        input: (n.input != Input::None).then(|| n.input.as_stored()),
        output: match n.output {
            Output::Main => None,
            Output::Bus(b) => names.of(b),
        },
        sends: n
            .sends
            .iter()
            .filter_map(|s| {
                Some(SendT {
                    to: names.of(s.to)?,
                    level_db: s.level_db,
                    pre: s.pre,
                    off: !s.on,
                })
            })
            .collect(),
        instrument: n.instrument.as_ref().map(|i| plugin(i, names)),
        midi_fx: n.midi_fx.iter().map(|i| plugin(i, names)).collect(),
        inserts: n.inserts.iter().map(|i| plugin(i, names)).collect(),
        tracks: n.children.iter().map(|c| track(c, names)).collect(),
    }
}

fn plugin(i: &Insert, names: &Names) -> Plugin {
    Plugin {
        plugin: i.kind.clone(),
        settings: i.params.iter().cloned().collect(),
        bypass: i.bypass,
        gain_match: i.gain_match,
        mix: (i.mix != bl_model::ALL_WET).then_some(i.mix),
        // Delta listen is a way of listening, not part of the sound.
        state: i.state.clone(),
        sidechain: i.sidechain.and_then(|s| names.of(s)),
        modulators: i
            .modulators
            .iter()
            .map(|m| ModulatorT {
                kind: m.kind.clone(),
                off: !m.on,
                settings: m.params.iter().cloned().collect(),
                moves: m.targets.iter().cloned().collect(),
            })
            .collect(),
    }
}
