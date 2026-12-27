//! What's different between two songs that were one once: two Versions, or an
//! Alternate and the song it was made from (ADR-0015).
//!
//! Two [`ProjectSnapshot`]s in, a list of changes out. Tracks, clips, takes,
//! plugins, sections and points keep their ids for life, on both sides of a
//! fork and after a restore, so something that moved is told from something
//! that was deleted beside something new. Places are compared in musical
//! time: another tempo is one change, not one for every clip.
//!
//! Every field of a song is taken apart by name here: a new one doesn't
//! compile until somebody has said how it's compared.
//!
//! Each change holds both sides of what it's about, so putting the ones of
//! B into A gives B. That needs a few nobody would call a change (which
//! number a clip has in a pile it overlaps nothing in): those are
//! [`Comparison::quiet`].

use crate::{
    ClickMode, Clip, Frozen, Input, Insert, Key, Lane, LaneTarget, MeterChange, NodeId, NodeKind,
    NodeSnapshot, Output, ProjectSnapshot, ScaleLock, Section, Send, SongRange, SongSettings, Take,
    TempoChange,
};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

mod clips;
mod order;
mod plugins;
pub(crate) use clips::parts as clip_parts;
pub use order::steady;
#[cfg(test)]
mod tests;

/// The same thing in the first song and in the second.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Both<T> {
    pub a: T,
    pub b: T,
}

impl<T> Both<T> {
    pub fn new(a: T, b: T) -> Both<T> {
        Both { a, b }
    }

    fn turned(self) -> Both<T> {
        Both {
            a: self.b,
            b: self.a,
        }
    }
}

impl<T> Both<Option<T>> {
    /// What there is of it: as it is in the second song, or was in the first.
    pub fn any(&self) -> Option<&T> {
        self.b.as_ref().or(self.a.as_ref())
    }

    pub fn added(&self) -> bool {
        self.a.is_none()
    }

    pub fn removed(&self) -> bool {
        self.b.is_none()
    }
}

/// Whose change it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Owner {
    Song,
    Master,
    Node(NodeId),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub on: Owner,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Setting(Setting),
    /// Matched by id; the song's start is one too.
    Tempo(Both<Option<TempoChange>>),
    /// Matched by bar.
    Meter(Both<Option<MeterChange>>),
    Section(Both<Option<Section>>),
    /// A track or stack only one song has, with all it holds but its
    /// children, and but the clips that are elsewhere in the other song.
    Node(Both<Option<Box<Placed>>>),
    /// It's in another stack, or elsewhere among its neighbours.
    Order(Both<Spot>),
    Plugin(Box<PluginChange>),
    Send(Both<Option<Send>>),
    /// Which order the sends are in: nothing but the look of a list.
    SendOrder(Both<Vec<NodeId>>),
    Lane(Both<Option<Lane>>),
    Take(Both<Option<Take>>),
    Clip(Box<ClipChange>),
    Freeze(Both<Option<Frozen>>),
}

/// One value of the song, the master or a track.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Title(Both<String>),
    SampleRate(Both<u32>),
    Key(Both<Option<Key>>),
    Click(Both<ClickMode>),
    ClickLevel(Both<f64>),
    CountIn(Both<u8>),
    Loudness(Both<f64>),
    ScaleLock(Both<Option<ScaleLock>>),
    Cycle(Both<Option<SongRange>>),
    Punch(Both<Option<SongRange>>),
    PreRoll(Both<u8>),
    PostRoll(Both<u8>),
    Kind(Both<NodeKind>),
    Name(Both<String>),
    /// In dB; the master's too.
    Fader(Both<f64>),
    Pan(Both<f64>),
    Mute(Both<bool>),
    Solo(Both<bool>),
    /// The master's too.
    Mono(Both<bool>),
    Active(Both<bool>),
    MeterPre(Both<bool>),
    Hidden(Both<bool>),
    Armed(Both<bool>),
    Monitor(Both<bool>),
    Input(Both<Input>),
    Output(Both<Output>),
}

/// Where a track sits: in which stack, and right after which neighbour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spot {
    pub parent: Option<NodeId>,
    pub after: Option<NodeId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Without its children.
    pub node: NodeSnapshot,
    pub spot: Spot,
}

/// A clip on its track.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipOn {
    pub track: NodeId,
    pub clip: Clip,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClipChange {
    pub both: Both<Option<ClipOn>>,
    /// What's different, for one that's in both songs.
    pub how: Vec<ClipPart>,
}

/// What can be different about a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClipPart {
    Track,
    /// Somewhere else, as long as it was.
    Place,
    Start,
    End,
    /// Another part of its file or notes, in the same place.
    Slip,
    File,
    Speed,
    /// Short stretches of it played from files of their own.
    Patches,
    /// Whether and what of it repeats.
    Loop,
    /// Whether it follows the song or keeps its own time.
    OwnTime,
    Notes,
    Muted,
    Gain,
    GainLine,
    FadeIn,
    FadeOut,
    Colour,
    /// On top of, or under, another it overlaps.
    Pile,
}

/// Where a plugin sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rack {
    MidiFx,
    Instrument,
    Inserts,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginChange {
    pub rack: Rack,
    /// With its slot, the first being 0.
    pub both: Both<Option<(usize, Insert)>>,
    pub how: Vec<PluginPart>,
}

/// What can be different about a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PluginPart {
    /// Elsewhere among the others.
    Slot,
    Bypass,
    GainMatch,
    Delta,
    Mix,
    /// One of its settings, by id.
    Param(String),
    /// An installed plugin's own settings.
    State,
    Sidechain,
    Modulators,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comparison {
    /// The song's own first, then the master's, then track by track from the
    /// top; a track that's gone is where it was.
    pub changes: Vec<Change>,
    /// Differences nobody sees or hears.
    pub quiet: Vec<Change>,
}

impl Comparison {
    /// The two songs are the same.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    fn add(&mut self, on: Owner, what: What) {
        self.changes.push(Change { on, what });
    }

    fn hush(&mut self, on: Owner, what: What) {
        self.quiet.push(Change { on, what });
    }
}

impl Change {
    /// The same change looked at from the other song.
    pub fn turned(self) -> Change {
        let what = match self.what {
            What::Setting(s) => What::Setting(s.turned()),
            What::Tempo(x) => What::Tempo(x.turned()),
            What::Meter(x) => What::Meter(x.turned()),
            What::Section(x) => What::Section(x.turned()),
            What::Node(x) => What::Node(x.turned()),
            What::Order(x) => What::Order(x.turned()),
            What::Plugin(p) => What::Plugin(Box::new(PluginChange {
                both: p.both.turned(),
                ..*p
            })),
            What::Send(x) => What::Send(x.turned()),
            What::SendOrder(x) => What::SendOrder(x.turned()),
            What::Lane(x) => What::Lane(x.turned()),
            What::Take(x) => What::Take(x.turned()),
            What::Clip(c) => What::Clip(Box::new(ClipChange {
                both: c.both.turned(),
                ..*c
            })),
            What::Freeze(x) => What::Freeze(x.turned()),
        };
        let on = match &what {
            What::Clip(c) => c.both.any().map_or(self.on, |c| Owner::Node(c.track)),
            _ => self.on,
        };
        Change { on, what }
    }
}

/// The settings that are alike but for their type.
macro_rules! turn {
    ($s:expr, $($name:ident)+) => {
        match $s {
            $(Setting::$name(x) => Setting::$name(x.turned()),)+
        }
    };
}

impl Setting {
    fn turned(self) -> Setting {
        turn!(self, Title SampleRate Key Click ClickLevel CountIn Loudness ScaleLock Cycle Punch
            PreRoll PostRoll Kind Name Fader Pan Mute Solo Mono Active MeterPre Hidden Armed
            Monitor Input Output)
    }
}

/// Things in two lists, found again by a key. One that's in a list twice (a
/// damaged song) counts as two.
struct Matched<'a, T> {
    /// In the second list's order; then those only the first has.
    pairs: Vec<Both<Option<(usize, &'a T)>>>,
}

fn matched<'a, T, K: Hash + Eq>(a: &'a [T], b: &'a [T], key: impl Fn(&T) -> K) -> Matched<'a, T> {
    let mut left: HashMap<K, std::collections::VecDeque<usize>> = HashMap::with_capacity(a.len());
    for (i, x) in a.iter().enumerate() {
        left.entry(key(x)).or_default().push_back(i);
    }
    let mut gone = vec![true; a.len()];
    let mut pairs: Vec<_> = b
        .iter()
        .enumerate()
        .map(|(j, y)| {
            let i = left.get_mut(&key(y)).and_then(|l| l.pop_front());
            let was = i.map(|i| {
                gone[i] = false;
                (i, &a[i])
            });
            Both::new(was, Some((j, y)))
        })
        .collect();
    let only = a.iter().enumerate().filter(|(i, _)| gone[*i]);
    pairs.extend(only.map(|x| Both::new(Some(x), None)));
    Matched { pairs }
}

impl<'a, T: Clone + PartialEq> Matched<'a, T> {
    /// Those that aren't the same in both.
    fn different(self) -> impl Iterator<Item = Both<Option<T>>> + use<'a, T> {
        let own = |x: Option<(usize, &T)>| x.map(|(_, x)| x.clone());
        self.pairs
            .into_iter()
            .filter(|p| p.a.map(|x| x.1) != p.b.map(|x| x.1))
            .map(move |p| Both::new(own(p.a), own(p.b)))
    }
}

/// What it takes to get from the first song to the second. A pure function:
/// nothing is read but these two.
pub fn compare(a: &ProjectSnapshot, b: &ProjectSnapshot) -> Comparison {
    let mut out = Comparison::default();
    song(a, b, &mut out);
    let songs = Both::new(a, b);
    let index = Both::new(Index::of(a), Index::of(b));
    let mut moves = clips::between(&songs, &index, &mut out.quiet);
    let kept = order::kept_in_place(&index);
    for id in in_order(&index) {
        let on = Owner::Node(id);
        match (index.a.at.get(&id), index.b.at.get(&id)) {
            (Some(x), Some(y)) => {
                if !kept.contains(&id) {
                    out.add(on, What::Order(Both::new(x.spot, y.spot)));
                }
                node(&songs, on, x.node, y.node, &mut out);
            }
            (x, y) => {
                let whole = |x: Option<&Seat>, elsewhere: &Index| {
                    x.map(|x| {
                        Box::new(Placed {
                            node: clips::without_travellers(x.node, elsewhere),
                            spot: x.spot,
                        })
                    })
                };
                let both = Both::new(whole(x, &index.b), whole(y, &index.a));
                out.add(on, What::Node(both));
            }
        }
        out.changes.extend(moves.remove(&id).unwrap_or_default());
    }
    out
}

/// A node, and where it sits.
struct Seat<'a> {
    node: &'a NodeSnapshot,
    spot: Spot,
}

/// Where everything is in a song.
struct Index<'a> {
    at: HashMap<NodeId, Seat<'a>>,
    /// From the top, stacks before what's in them.
    order: Vec<NodeId>,
    clips: HashSet<&'a str>,
}

impl<'a> Index<'a> {
    fn of(s: &'a ProjectSnapshot) -> Index<'a> {
        fn go<'a>(nodes: &'a [NodeSnapshot], parent: Option<NodeId>, out: &mut Index<'a>) {
            let mut after = None;
            for node in nodes {
                let spot = Spot { parent, after };
                // A tree holds each node once: one that's there again (a
                // damaged song) is left out, and so on both sides.
                if out.at.contains_key(&node.id) {
                    continue;
                }
                out.at.insert(node.id, Seat { node, spot });
                out.order.push(node.id);
                out.clips.extend(node.clips.iter().map(|c| &*c.id.0));
                after = Some(node.id);
                go(&node.children, Some(node.id), out);
            }
        }
        let mut out = Index {
            at: HashMap::new(),
            order: Vec::new(),
            clips: HashSet::new(),
        };
        go(&s.roots, None, &mut out);
        out
    }
}

/// Every node of both songs from the top: as in the second, and those only
/// the first has after what they came after there.
fn in_order(index: &Both<Index>) -> Vec<NodeId> {
    let mut then: HashMap<Option<NodeId>, Vec<NodeId>> = HashMap::new();
    let mut last = None;
    for id in &index.a.order {
        if index.b.at.contains_key(id) {
            last = Some(*id);
        } else {
            then.entry(last).or_default().push(*id);
        }
    }
    let mut out = then.remove(&None).unwrap_or_default();
    for id in &index.b.order {
        out.push(*id);
        out.extend(then.remove(&Some(*id)).unwrap_or_default());
    }
    out
}

/// Say which of these are different: the setting's name, then the two
/// values.
macro_rules! settings {
    ($out:expr, $on:expr, $($name:ident: $a:expr, $b:expr;)+) => {
        $(if $a != $b {
            $out.add($on, What::Setting(Setting::$name(Both::new($a.clone(), $b.clone()))));
        })+
    };
}

fn song(a: &ProjectSnapshot, b: &ProjectSnapshot, out: &mut Comparison) {
    let ProjectSnapshot {
        title,
        sample_rate,
        tempo,
        settings,
        master_lanes,
        master_inserts,
        sections,
        roots: _, // node by node
    } = a;
    let SongSettings {
        meter: _, // the tempo map has it
        key,
        click,
        click_level_db,
        count_in_bars,
        master_mono,
        master_fader_db,
        loudness_target,
        scale_lock,
        cycle,
        punch,
        pre_roll_bars,
        post_roll_bars,
    } = settings;
    let s = &b.settings;
    let on = Owner::Song;
    settings! { out, on,
        Title: title, &b.title;
        SampleRate: sample_rate, &b.sample_rate;
        Key: key, &s.key;
        ScaleLock: scale_lock, &s.scale_lock;
        Click: click, &s.click;
        ClickLevel: click_level_db, &s.click_level_db;
        CountIn: count_in_bars, &s.count_in_bars;
        PreRoll: pre_roll_bars, &s.pre_roll_bars;
        PostRoll: post_roll_bars, &s.post_roll_bars;
        Cycle: cycle, &s.cycle;
        Punch: punch, &s.punch;
    }
    if !Arc::ptr_eq(tempo, &b.tempo) {
        let changes = matched(tempo.tempos(), b.tempo.tempos(), |t| t.id.clone());
        for t in changes.different() {
            out.add(on, What::Tempo(t));
        }
        let changes = matched(tempo.meters(), b.tempo.meters(), |m| m.bar);
        for m in changes.different() {
            out.add(on, What::Meter(m));
        }
    }
    if !Arc::ptr_eq(sections, &b.sections) {
        for s in matched(sections, &b.sections, |s| s.id.clone()).different() {
            // Where it was chosen from is nothing to see or hear.
            let bare = |s: &Option<Section>| s.clone().map(|s| Section { source: None, ..s });
            match bare(&s.a) == bare(&s.b) {
                true => out.hush(on, What::Section(s)),
                false => out.add(on, What::Section(s)),
            }
        }
    }
    let on = Owner::Master;
    settings! { out, on,
        Fader: master_fader_db, &s.master_fader_db;
        Mono: master_mono, &s.master_mono;
        Loudness: loudness_target, &s.loudness_target;
    }
    plugins::rack(on, Rack::Inserts, master_inserts, &b.master_inserts, out);
    lanes(on, master_lanes, &b.master_lanes, out);
}

fn node(
    songs: &Both<&ProjectSnapshot>,
    on: Owner,
    a: &NodeSnapshot,
    b: &NodeSnapshot,
    out: &mut Comparison,
) {
    let NodeSnapshot {
        id: _,
        kind,
        name,
        fader_db,
        pan,
        mute,
        solo,
        mono,
        active,
        meter_pre,
        hidden,
        armed,
        monitor,
        input,
        output,
        sends,
        inserts,
        instrument,
        midi_fx,
        clips: _, // over all tracks: they go from one to another
        takes,
        lanes: auto,
        children: _, // by themselves
        frozen,
        origin: _, // which track it is, not how it is
    } = a;
    settings! { out, on,
        Kind: kind, &b.kind;
        Name: name, &b.name;
        Active: active, &b.active;
        Hidden: hidden, &b.hidden;
        Fader: fader_db, &b.fader_db;
        Pan: pan, &b.pan;
        Mute: mute, &b.mute;
        Solo: solo, &b.solo;
        Mono: mono, &b.mono;
        Armed: armed, &b.armed;
        Monitor: monitor, &b.monitor;
        MeterPre: meter_pre, &b.meter_pre;
        Input: input, &b.input;
        Output: output, &b.output;
    }
    plugins::rack(on, Rack::MidiFx, midi_fx, &b.midi_fx, out);
    let one = |i: &Option<Insert>| i.clone().into_iter().collect::<Vec<_>>();
    if *instrument != b.instrument {
        let (a, b) = (one(instrument), one(&b.instrument));
        plugins::rack(on, Rack::Instrument, &a, &b, out);
    }
    plugins::rack(on, Rack::Inserts, inserts, &b.inserts, out);
    if *sends != b.sends {
        self::sends(on, sends, &b.sends, out);
    }
    lanes(on, auto, &b.lanes, out);
    if !Arc::ptr_eq(takes, &b.takes) {
        for t in matched(takes, &b.takes, |t| t.id.clone()).pairs {
            let same = match (t.a, t.b) {
                (Some((_, x)), Some((_, y))) => clips::same_take(songs, x, y),
                _ => false,
            };
            if !same {
                let own = |t: Option<(usize, &Take)>| t.map(|(_, t)| t.clone());
                out.add(on, What::Take(Both::new(own(t.a), own(t.b))));
            }
        }
    }
    if *frozen != b.frozen {
        out.add(
            on,
            What::Freeze(Both::new(frozen.clone(), b.frozen.clone())),
        );
    }
}

fn sends(on: Owner, a: &[Send], b: &[Send], out: &mut Comparison) {
    for s in matched(a, b, |s| s.to).different() {
        out.add(on, What::Send(s));
    }
    // Where they'd be if only what's listed was done.
    let has = |l: &[Send], to: NodeId| l.iter().any(|s| s.to == to);
    let stay = a.iter().filter(|s| has(b, s.to));
    let new = b.iter().filter(|s| !has(a, s.to));
    let plain = stay.chain(new).map(|s| s.to);
    if !plain.eq(b.iter().map(|s| s.to)) {
        let ids = |l: &[Send]| l.iter().map(|s| s.to).collect();
        out.hush(on, What::SendOrder(Both::new(ids(a), ids(b))));
    }
}

/// Whether two lanes give the same line. A point's id is nothing to see.
fn same_line(a: &Lane, b: &Lane) -> bool {
    let Lane {
        target,
        off,
        points,
    } = a;
    let plain = |l: &[crate::LanePoint]| {
        let bare = l.iter().map(|p| crate::LanePoint {
            id: Default::default(),
            ..p.clone()
        });
        bare.collect::<Vec<_>>()
    };
    *target == b.target
        && *off == b.off
        && points.len() == b.points.len()
        && (Arc::ptr_eq(points, &b.points) || plain(points) == plain(&b.points))
}

fn lanes(on: Owner, a: &Arc<[Lane]>, b: &Arc<[Lane]>, out: &mut Comparison) {
    if Arc::ptr_eq(a, b) {
        return;
    }
    for l in matched(a, b, |l: &Lane| -> LaneTarget { l.target.clone() }).different() {
        match (&l.a, &l.b) {
            (Some(x), Some(y)) if same_line(x, y) => out.hush(on, What::Lane(l)),
            _ => out.add(on, What::Lane(l)),
        }
    }
}
