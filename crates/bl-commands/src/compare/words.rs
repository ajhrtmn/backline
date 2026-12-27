//! A comparison in words: grouped by track, a sentence for each change and
//! the place it's about. The same sentences in the window, the command line
//! and the web page.

use super::clips::clip_lines;
use crate::automation::{lane_name, plugin_name, setting_named, setting_text};
use crate::edit::colour_name;
use crate::sections::{place, said};
use bl_dsp::taper::{db_text, pan_text};
use bl_model::compare::{
    Both, Change, ClipChange, Comparison, Owner, Placed, PluginChange, PluginPart, Rack, Setting,
    What,
};
use bl_model::{
    ClickMode, Insert, Lane, LanePoint, NodeId, NodeKind, NodeSnapshot, Output, ProjectSnapshot,
    Section, SongRange, Take, TempoMap, GRAINS_PER_TICK,
};
use std::collections::{HashMap, HashSet};

/// One change, or a few that are alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Where it is, in grains: where it's now, or was if it's gone.
    pub at: Option<i64>,
}

/// What's different about one track, the master or the song itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub on: Owner,
    pub name: String,
    pub lines: Vec<Line>,
}

pub(super) fn line(text: impl Into<String>, at: Option<i64>) -> Line {
    let text = text.into();
    Line { text, at }
}

pub(super) fn tick(grain: i64) -> i64 {
    let g = GRAINS_PER_TICK;
    grain.saturating_add(g / 2).div_euclid(g)
}

/// "bar 17", "bar 17.3".
pub(super) fn bar(map: &TempoMap, grain: i64) -> String {
    format!("bar {}", place(map, tick(grain)))
}

pub(super) fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// The two songs and what their tracks are called.
pub(super) struct Songs<'a> {
    pub both: Both<&'a ProjectSnapshot>,
    nodes: HashMap<NodeId, &'a NodeSnapshot>,
    parents: HashMap<NodeId, NodeId>,
    /// Names more than one track has.
    twice: HashSet<&'a str>,
}

impl<'a> Songs<'a> {
    pub fn new(a: &'a ProjectSnapshot, b: &'a ProjectSnapshot) -> Songs<'a> {
        fn go<'a>(l: &'a [NodeSnapshot], parent: Option<NodeId>, s: &mut Songs<'a>) {
            for n in l {
                if s.nodes.contains_key(&n.id) {
                    go(&n.children, Some(n.id), s);
                    continue;
                }
                s.nodes.insert(n.id, n);
                if let Some(p) = parent {
                    s.parents.insert(n.id, p);
                }
                go(&n.children, Some(n.id), s);
            }
        }
        let mut s = Songs {
            both: Both::new(a, b),
            nodes: HashMap::new(),
            parents: HashMap::new(),
            twice: HashSet::new(),
        };
        // As it is now; for what's gone, as it was.
        go(&b.roots, None, &mut s);
        go(&a.roots, None, &mut s);
        let mut seen = HashSet::new();
        let names = s.nodes.values().map(|n| n.name.as_str());
        s.twice = names.filter(|n| !seen.insert(*n)).collect();
        s
    }

    /// With its stack, if another is called the same.
    pub fn name(&self, id: NodeId) -> String {
        let Some(n) = self.nodes.get(&id) else {
            return "a track that's gone".into();
        };
        let stack = self.parents.get(&id).and_then(|p| self.nodes.get(p));
        match stack.filter(|_| self.twice.contains(n.name.as_str())) {
            Some(p) => format!("{} (in {})", n.name, p.name),
            None => n.name.clone(),
        }
    }

    pub fn owner(&self, on: Owner) -> String {
        match on {
            Owner::Song => "Song".into(),
            Owner::Master => "Master".into(),
            Owner::Node(id) => self.name(id),
        }
    }

    /// A strip's plugins, by lasting id: the second song's first.
    fn plugins(&self, on: Owner) -> Vec<(&str, &str)> {
        fn strip(s: &ProjectSnapshot, on: Owner) -> Vec<&Insert> {
            match on {
                Owner::Song => Vec::new(),
                Owner::Master => s.master_inserts.iter().collect(),
                Owner::Node(id) => s.find(id).map_or(Vec::new(), |n| {
                    let first = n.midi_fx.iter().chain(&n.instrument);
                    first.chain(&n.inserts).collect()
                }),
            }
        }
        let mut all = strip(self.both.b, on);
        all.extend(strip(self.both.a, on));
        all.iter().map(|i| (&*i.uid, &*i.kind)).collect()
    }
}

/// Every change as a sentence, in groups that follow the tracks.
pub fn tell(a: &ProjectSnapshot, b: &ProjectSnapshot, found: &Comparison) -> Vec<Group> {
    let songs = Songs::new(a, b);
    let whole = Whole::of(&found.changes);
    let mut out: Vec<Group> = Vec::new();
    let mut rest = &found.changes[..];
    while let Some(on) = rest.first().map(|c| c.on) {
        let n = rest.iter().take_while(|c| c.on == on).count();
        let (mine, next) = rest.split_at(n);
        rest = next;
        let lines = lines(&songs, on, mine, &whole);
        if !lines.is_empty() {
            let name = songs.owner(on);
            out.push(Group { on, name, lines });
        }
    }
    out
}

fn lines(songs: &Songs, on: Owner, all: &[Change], whole: &Whole) -> Vec<Line> {
    let mut out = Vec::new();
    let mut clips: Vec<&ClipChange> = Vec::new();
    let mut takes: Vec<&Both<Option<Take>>> = Vec::new();
    let maps = Both::new(&*songs.both.a.tempo, &*songs.both.b.tempo);
    for c in all {
        match &c.what {
            What::Clip(x) => clips.push(x),
            What::Take(x) => takes.push(x),
            What::Setting(s) => out.push(line(setting(songs, on, s), None)),
            What::Tempo(x) => out.extend(tempo(&maps, x)),
            What::Meter(x) => {
                let at = |s: &TempoMap| {
                    let bar = x.any().map_or(1, |m| m.bar);
                    bl_model::to_grain(s.bar_quarter(bar))
                };
                let bar = x.any().map_or(1, |m| m.bar);
                let text = match (&x.a, &x.b) {
                    (Some(a), Some(b)) => {
                        format!("meter at bar {bar}: {} to {}", a.meter, b.meter)
                    }
                    (None, Some(b)) => format!("meter {} added at bar {bar}", b.meter),
                    (Some(a), _) => format!("meter {} removed at bar {bar}", a.meter),
                    _ => continue,
                };
                let map = if x.removed() { maps.a } else { maps.b };
                out.push(line(text, Some(at(map))));
            }
            What::Section(x) => out.extend(section(&maps, x)),
            What::Node(x) => out.extend(node(songs, x, whole)),
            What::Order(x) => out.push(line(order(songs, x), None)),
            What::Plugin(p) => out.push(line(plugin(songs, on, p), None)),
            What::Send(x) => out.extend(send(songs, x)),
            What::SendOrder(_) => {}
            What::Lane(x) => out.extend(lane(songs, on, &maps, x)),
            What::Freeze(x) => out.push(line(
                match (&x.a, &x.b) {
                    (None, _) => "frozen",
                    (_, None) => "unfrozen",
                    _ => "frozen again",
                },
                None,
            )),
        }
    }
    out.extend(self::takes(&maps, &takes));
    out.extend(clip_lines(songs, &clips));
    out
}

/// Tracks that came or went in a stack that did: told as one.
pub(super) struct Whole {
    /// How many tracks and clips came or went inside each.
    inside: HashMap<NodeId, (usize, usize)>,
    pub within: HashSet<NodeId>,
}

impl Whole {
    pub fn of(all: &[Change]) -> Whole {
        let mut out = Whole {
            inside: HashMap::new(),
            within: HashSet::new(),
        };
        // Stacks are listed before what's in them.
        let mut top: HashMap<(bool, NodeId), NodeId> = HashMap::new();
        for c in all {
            let What::Node(x) = &c.what else { continue };
            let Some(p) = x.any() else { continue };
            let id = p.node.id;
            let under = p
                .spot
                .parent
                .and_then(|s| top.get(&(x.added(), s)).copied());
            top.insert((x.added(), id), under.unwrap_or(id));
            let in_it = out.inside.entry(under.unwrap_or(id)).or_default();
            in_it.1 += p.node.clips.len();
            if under.is_some() {
                in_it.0 += usize::from(!p.node.kind.is_scope());
                out.within.insert(id);
            }
        }
        out
    }
}

pub(super) fn kind(k: NodeKind) -> &'static str {
    match k {
        NodeKind::SummingStack => "stack",
        NodeKind::FolderStack => "folder",
        NodeKind::AudioTrack => "audio track",
        NodeKind::InstrumentTrack => "instrument track",
        NodeKind::AuxTrack => "aux",
        NodeKind::VcaTrack => "VCA",
    }
}

fn node(songs: &Songs, x: &Both<Option<Box<Placed>>>, whole: &Whole) -> Option<Line> {
    let p = x.any()?;
    if whole.within.contains(&p.node.id) {
        return None;
    }
    let (tracks, clips) = whole.inside.get(&p.node.id).copied().unwrap_or_default();
    let mut holds = Vec::new();
    if tracks > 0 {
        holds.push(count(tracks, "track"));
    }
    if clips > 0 {
        holds.push(count(clips, "clip"));
    }
    let holds = match holds.is_empty() {
        true => String::new(),
        false => format!(" with {}", holds.join(" and ")),
    };
    let done = if x.added() { "added" } else { "removed" };
    let of = p.spot.parent.map_or(String::new(), |s| {
        let word = if x.added() { "to" } else { "from" };
        format!(" {word} {}", songs.name(s))
    });
    Some(line(
        format!("{done}{of}: {}{holds}", a_an(kind(p.node.kind))),
        None,
    ))
}

fn a_an(what: &str) -> String {
    let an = what.starts_with(['a', 'e', 'i', 'o', 'u']);
    format!("{} {what}", if an { "an" } else { "a" })
}

fn order(songs: &Songs, x: &Both<bl_model::compare::Spot>) -> String {
    let after = match x.b.after {
        Some(n) => format!("after {}", songs.name(n)),
        None => "to the top".into(),
    };
    match (x.a.parent, x.b.parent) {
        (a, b) if a == b => format!("moved {after}"),
        (_, Some(p)) => format!("moved into {}", songs.name(p)),
        (Some(p), None) => format!("moved out of {}", songs.name(p)),
        (None, None) => format!("moved {after}"),
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn dash(x: &Both<f64>) -> String {
    format!("{} to {} dB", db_text(x.a), db_text(x.b))
}

fn range(songs: &Songs, what: &str, x: &Both<Option<SongRange>>) -> String {
    let at = |r: &SongRange, s: &ProjectSnapshot| said(&s.tempo, tick(r.from), tick(r.to));
    match (&x.a, &x.b) {
        (Some(a), Some(b)) if (a.from, a.to) == (b.from, b.to) => {
            format!("{what} {}", on_off(b.on))
        }
        (_, Some(b)) => format!("{what} set to {}", at(b, songs.both.b)),
        (Some(a), None) => format!("{what} removed ({})", at(a, songs.both.a)),
        _ => format!("{what} changed"),
    }
}

fn setting(songs: &Songs, on: Owner, s: &Setting) -> String {
    let none = |k: Option<String>| k.unwrap_or_else(|| "none".into());
    let click = |c: ClickMode| match c {
        ClickMode::Off => "off",
        ClickMode::Recording => "while recording",
        ClickMode::Always => "always",
    };
    let to = |o: Output| match o {
        Output::Main => "the master".to_string(),
        Output::Bus(id) => songs.name(id),
    };
    match s {
        Setting::Title(x) => format!("title \"{}\" to \"{}\"", x.a, x.b),
        Setting::SampleRate(x) => format!("sample rate {} to {} Hz", x.a, x.b),
        Setting::Key(x) => {
            let k = |k: Option<bl_model::Key>| none(k.map(|k| k.to_string()));
            format!("key {} to {}", k(x.a), k(x.b))
        }
        Setting::ScaleLock(x) => match x.b {
            Some(l) => format!("scale lock {l}"),
            None => "scale lock off".into(),
        },
        Setting::Click(x) => format!("click {}", click(x.b)),
        Setting::ClickLevel(x) => format!("click level {}", dash(x)),
        Setting::CountIn(x) => format!("count-in {} to {}", x.a, count(x.b.into(), "bar")),
        Setting::PreRoll(x) => format!("pre-roll {} to {}", x.a, count(x.b.into(), "bar")),
        Setting::PostRoll(x) => format!("post-roll {} to {}", x.a, count(x.b.into(), "bar")),
        Setting::Loudness(x) => format!("loudness target {} to {} LUFS", x.a, x.b),
        Setting::Cycle(x) => range(songs, "cycle", x),
        Setting::Punch(x) => range(songs, "punch", x),
        Setting::Kind(x) => format!("{} to {}", a_an(kind(x.a)), a_an(kind(x.b))),
        Setting::Name(x) => format!("renamed from \"{}\" to \"{}\"", x.a, x.b),
        Setting::Fader(x) => format!("fader {}", dash(x)),
        Setting::Pan(x) => format!("pan {} to {}", pan_text(x.a), pan_text(x.b)),
        Setting::Mute(x) => (if x.b { "muted" } else { "no longer muted" }).into(),
        Setting::Solo(x) => (if x.b { "soloed" } else { "no longer soloed" }).into(),
        Setting::Mono(x) if on == Owner::Master => format!("mono listening {}", on_off(x.b)),
        Setting::Mono(x) => (if x.b { "mono" } else { "stereo" }).into(),
        Setting::Active(x) => format!("switched {}", on_off(x.b)),
        Setting::MeterPre(x) => {
            let at = if x.b { "before" } else { "after" };
            format!("meter reads {at} the fader")
        }
        Setting::Hidden(x) => (if x.b { "hidden" } else { "shown" }).into(),
        Setting::Armed(x) => (if x.b { "armed" } else { "no longer armed" }).into(),
        Setting::Monitor(x) => format!("monitoring {}", on_off(x.b)),
        Setting::Input(x) => format!("input {} to {}", x.a, x.b),
        Setting::Output(x) => format!("output {} to {}", to(x.a), to(x.b)),
    }
}

fn tempo(maps: &Both<&TempoMap>, x: &Both<Option<bl_model::TempoChange>>) -> Option<Line> {
    let at = |t: &bl_model::TempoChange, m: &TempoMap| bar(m, t.at * GRAINS_PER_TICK);
    let bpm = |v: f64| (v * 100.0).round() / 100.0;
    let grain = x.any()?.at * GRAINS_PER_TICK;
    let text = match (&x.a, &x.b) {
        (Some(a), Some(b)) => {
            let mut said = Vec::new();
            if a.at != b.at {
                said.push(format!("moved to {}", at(b, maps.b)));
            }
            if a.bpm != b.bpm {
                said.push(format!("{} to {} BPM", bpm(a.bpm), bpm(b.bpm)));
            }
            if a.ramp != b.ramp {
                said.push((if b.ramp { "ramps now" } else { "holds now" }).into());
            }
            match a.at == 0 && b.at == 0 {
                true => format!("tempo {}", said.join(", ")),
                false => format!("tempo at {}: {}", at(a, maps.a), said.join(", ")),
            }
        }
        (None, Some(b)) => format!("tempo {} BPM added at {}", bpm(b.bpm), at(b, maps.b)),
        (Some(a), None) => format!("tempo {} BPM removed at {}", bpm(a.bpm), at(a, maps.a)),
        _ => return None,
    };
    Some(line(text, Some(grain)))
}

pub(super) fn section_name(s: &Section) -> String {
    match s.name.trim() {
        "" => "a section".into(),
        n => n.into(),
    }
}

fn section(maps: &Both<&TempoMap>, x: &Both<Option<Section>>) -> Option<Line> {
    let at = |s: &Section, m: &TempoMap| said(m, s.from, s.to);
    let grain = x.any()?.from * GRAINS_PER_TICK;
    let text = match (&x.a, &x.b) {
        (Some(a), Some(b)) => {
            let mut said = Vec::new();
            if a.from != b.from && a.length() == b.length() {
                let (from, to) = (place(maps.a, a.from), place(maps.b, b.from));
                said.push(format!("moved from bar {from} to bar {to}"));
            } else if (a.from, a.to) != (b.from, b.to) {
                said.push(format!("{} to {}", at(a, maps.a), at(b, maps.b)));
            }
            if a.name != b.name {
                said.push(format!("renamed from \"{}\"", a.name));
            }
            if a.colour != b.colour {
                said.push(format!("colour {}", section_colour(b.colour)));
            }
            format!("section {}: {}", section_name(b), said.join(", "))
        }
        (None, Some(b)) => format!("section {} added at {}", section_name(b), at(b, maps.b)),
        (Some(a), None) => format!("section {} removed from {}", section_name(a), at(a, maps.a)),
        _ => return None,
    };
    Some(line(text, Some(grain)))
}

fn section_colour(c: u8) -> &'static str {
    match c {
        0 => "none",
        c => colour_name(c),
    }
}

fn send(songs: &Songs, x: &Both<Option<bl_model::Send>>) -> Option<Line> {
    let to = songs.name(x.any()?.to);
    let side = |pre: bool| if pre { "before" } else { "after" };
    let text = match (&x.a, &x.b) {
        (Some(a), Some(b)) => {
            let mut said = Vec::new();
            if a.level_db != b.level_db {
                let (a, b) = (db_text(a.level_db), db_text(b.level_db));
                said.push(format!("{a} to {b} dB"));
            }
            if a.on != b.on {
                said.push(on_off(b.on).into());
            }
            if a.pre != b.pre {
                said.push(format!("{} the fader", side(b.pre)));
            }
            format!("send to {to}: {}", said.join(", "))
        }
        (None, Some(b)) => format!("send to {to} added at {} dB", db_text(b.level_db)),
        _ => format!("send to {to} removed"),
    };
    Some(line(text, None))
}

fn plugin(songs: &Songs, on: Owner, p: &PluginChange) -> String {
    let Some((slot, now)) = p.both.any() else {
        return String::new();
    };
    let slot = slot + 1;
    let name = plugin_name(&now.kind);
    let rack = match p.rack {
        Rack::MidiFx => " (MIDI FX)",
        Rack::Instrument => " (instrument)",
        Rack::Inserts => "",
    };
    let (a, b) = match (&p.both.a, &p.both.b) {
        (Some(a), Some(b)) => (a, b),
        (None, _) if p.rack == Rack::Inserts => return format!("{name} added in slot {slot}"),
        (None, _) => return format!("{name}{rack} added"),
        (_, None) if p.rack == Rack::Inserts => return format!("{name} removed from slot {slot}"),
        (_, None) => return format!("{name}{rack} removed"),
    };
    // Two of a kind are told apart by where they are.
    let kinds = songs.plugins(on);
    let same = kinds.iter().filter(|k| k.1 == now.kind).count() > 2;
    let which = if same {
        format!(" in slot {slot}")
    } else {
        String::new()
    };
    let mut said = Vec::new();
    let params = p.how.iter().filter(|h| matches!(h, PluginPart::Param(_)));
    let many = params.count();
    if many > MOST_SETTINGS {
        said.push(format!("{many} settings"));
    }
    for h in &p.how {
        said.push(match h {
            PluginPart::Param(_) if many > MOST_SETTINGS => continue,
            PluginPart::Param(id) => param(&a.1, &b.1, id),
            PluginPart::Slot => format!("moved from slot {} to {}", a.0 + 1, b.0 + 1),
            PluginPart::Bypass => (if b.1.bypass {
                "bypassed"
            } else {
                "no longer bypassed"
            })
            .into(),
            PluginPart::GainMatch => format!("gain match {}", on_off(b.1.gain_match)),
            PluginPart::Delta => format!("delta listen {}", on_off(b.1.delta)),
            PluginPart::Mix => format!("blend {} to {} %", a.1.mix, b.1.mix),
            PluginPart::State => "its own settings changed".into(),
            PluginPart::Sidechain => match b.1.sidechain {
                Some(id) => format!("listens to {}", songs.name(id)),
                None => "no sidechain".into(),
            },
            PluginPart::Modulators => {
                let (x, y) = (a.1.modulators.len(), b.1.modulators.len());
                match x.cmp(&y) {
                    std::cmp::Ordering::Equal => "modulation changed".into(),
                    std::cmp::Ordering::Less => format!("{} added", count(y - x, "modulator")),
                    _ => format!("{} removed", count(x - y, "modulator")),
                }
            }
        });
    }
    format!("{name}{which}{rack}: {}", said.join(", "))
}

/// Settings of one plugin told one by one.
const MOST_SETTINGS: usize = 6;

fn param(a: &Insert, b: &Insert, id: &str) -> String {
    let Some(p) = setting_named(&b.kind, id) else {
        return format!("{id} changed");
    };
    let value = |i: &Insert| setting_text(p, i.param(id).unwrap_or(p.default.into()));
    format!("{} {} to {}", p.name, value(a), value(b))
}

fn lane(songs: &Songs, on: Owner, maps: &Both<&TempoMap>, x: &Both<Option<Lane>>) -> Option<Line> {
    let l = x.any()?;
    let plugins = songs.plugins(on).into_iter();
    let name = lane_name(&l.target, plugins, |id| Some(songs.name(id)));
    let first = |l: &Lane| l.points.first().map(|p| p.at);
    let (a, b) = match (&x.a, &x.b) {
        (Some(a), Some(b)) => (a, b),
        (None, _) => {
            let of = match l.points.len() {
                0 => String::new(),
                n => format!(", {}", count(n, "point")),
            };
            return Some(line(format!("{name} automation added{of}"), first(l)));
        }
        _ => return Some(line(format!("{name} automation removed"), first(l))),
    };
    let mut said = Vec::new();
    let mut at = None;
    if a.points != b.points {
        // Where the lines part and meet again.
        let bare = |p: &LanePoint| LanePoint {
            id: Default::default(),
            ..p.clone()
        };
        let same = |x: &(&LanePoint, &LanePoint)| bare(x.0) == bare(x.1);
        let (p, q) = (&a.points, &b.points);
        let head = p.iter().zip(q.iter()).take_while(same).count();
        let left = p.len().min(q.len()) - head;
        let ends = p.iter().rev().zip(q.iter().rev());
        let tail = ends.take(left).take_while(same).count();
        let inside = p[head..p.len() - tail]
            .iter()
            .chain(&q[head..q.len() - tail]);
        let ats: Vec<i64> = inside.map(|p| p.at).collect();
        if let (Some(from), Some(to)) = (ats.iter().min(), ats.iter().max()) {
            at = Some(*from);
            said.push(match from == to {
                true => format!("changed at {}", bar(maps.b, *from)),
                false => format!(
                    "changed from {} to {}",
                    bar(maps.b, *from),
                    bar(maps.b, *to)
                ),
            });
        }
    }
    if a.off != b.off {
        said.push(on_off(!b.off).into());
    }
    Some(line(
        format!("{name} automation {}", said.join(", ")),
        at.or(first(b)),
    ))
}

fn takes(maps: &Both<&TempoMap>, all: &[&Both<Option<Take>>]) -> Vec<Line> {
    let start = |x: &Both<Option<Take>>| {
        let map = if x.removed() { maps.a } else { maps.b };
        let c = x.any()?.clips.first()?;
        Some(c.grains(map).0)
    };
    let mut out = Vec::new();
    for (word, one) in [("added", true), ("removed", false)] {
        let of: Vec<_> = all
            .iter()
            .filter(|x| if one { x.added() } else { x.removed() })
            .collect();
        if of.len() > MOST_NAMED {
            let text = format!("{} takes {word}", of.len());
            out.push(line(text, of.iter().find_map(|x| start(x))));
            continue;
        }
        for x in of {
            let name = x.any().map_or("", |t| &t.name);
            out.push(line(format!("take \"{name}\" {word}"), start(x)));
        }
    }
    let both = |x: &&&Both<Option<Take>>| !x.added() && !x.removed();
    let changed = all.iter().filter(both).count();
    if changed > MOST_NAMED {
        let at = all.iter().filter(both).find_map(|x| start(x));
        out.push(line(format!("{changed} takes changed"), at));
        return out;
    }
    for x in all {
        let (Some(a), Some(b)) = (&x.a, &x.b) else {
            continue;
        };
        let mut said = Vec::new();
        if a.name != b.name {
            said.push(format!("renamed from \"{}\"", a.name));
        }
        if a.colour != b.colour {
            said.push(format!("colour {}", colour_name(b.colour)));
        }
        if a.clips != b.clips {
            said.push("its clips changed".into());
        }
        if said.is_empty() {
            said.push("its place in the list".into());
        }
        out.push(line(
            format!("take \"{}\": {}", b.name, said.join(", ")),
            start(x),
        ));
    }
    out
}

/// Of so many alike each is told by itself.
pub(super) const MOST_NAMED: usize = 3;
