//! Holds Compare to its word: doing what its list says to the first song
//! gives the second. Written from what the changes mean, not from how
//! they're found.
#![allow(dead_code)]

use bl_model::compare::{
    compare, Both, Change, ClipChange, Comparison, Owner, PluginPart, Rack, Setting, What,
};
use bl_model::{Clip, Insert, Lane, NodeId, NodeSnapshot, ProjectSnapshot, TempoMap};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Put in what's in the second song in place of what was in the first.
fn put<T: Clone, K: PartialEq>(list: &mut Vec<T>, x: &Both<Option<T>>, key: impl Fn(&T) -> K) {
    let was = x.a.as_ref();
    let i = was.map(|a| list.iter().position(|o| key(o) == key(a)).expect("there"));
    match (i, &x.b) {
        (Some(i), Some(b)) => list[i] = b.clone(),
        (Some(i), None) => drop(list.remove(i)),
        (None, Some(b)) => list.push(b.clone()),
        (None, None) => panic!("a change of nothing"),
    }
}

fn shared<T: Clone, K: PartialEq>(list: &mut Arc<[T]>, x: &Both<Option<T>>, key: impl Fn(&T) -> K) {
    let mut l = list.to_vec();
    put(&mut l, x, key);
    *list = l.into();
}

fn racked(old: &[Insert], changes: &[&Change], which: Rack) -> Vec<Insert> {
    let mut stay: BTreeMap<usize, Insert> = old.iter().cloned().enumerate().collect();
    let mut into: BTreeMap<usize, Insert> = BTreeMap::new();
    for c in changes {
        let What::Plugin(p) = &c.what else { continue };
        if p.rack != which {
            continue;
        }
        let moved = p.how.contains(&PluginPart::Slot);
        match (&p.both.a, &p.both.b) {
            (Some((i, a)), Some((_, b))) if !moved => {
                assert_eq!(stay.insert(*i, b.clone()).as_ref(), Some(a));
            }
            (a, b) => {
                if let Some((i, a)) = a {
                    assert_eq!(stay.remove(i).as_ref(), Some(a));
                }
                if let Some((j, b)) = b {
                    assert!(into.insert(*j, b.clone()).is_none(), "two in a slot");
                }
            }
        }
    }
    let mut out: Vec<Insert> = stay.into_values().collect();
    into.into_iter().for_each(|(j, x)| out.insert(j, x));
    out
}

struct Tree {
    nodes: HashMap<NodeId, NodeSnapshot>,
    under: HashMap<Option<NodeId>, Vec<NodeId>>,
}

impl Tree {
    fn of(roots: &[NodeSnapshot]) -> Tree {
        fn go(l: &[NodeSnapshot], parent: Option<NodeId>, t: &mut Tree) {
            for n in l {
                t.under.entry(parent).or_default().push(n.id);
                go(&n.children, Some(n.id), t);
                let children = Vec::new();
                let bare = NodeSnapshot {
                    children,
                    ..n.clone()
                };
                t.nodes.insert(n.id, bare);
            }
        }
        let mut t = Tree {
            nodes: HashMap::new(),
            under: HashMap::new(),
        };
        go(roots, None, &mut t);
        t
    }

    fn lift(&mut self, id: NodeId) {
        self.under.values_mut().for_each(|l| l.retain(|x| *x != id));
    }

    fn set(&mut self, id: NodeId, spot: bl_model::compare::Spot) {
        let l = self.under.entry(spot.parent).or_default();
        let at = spot.after.map_or(0, |a| {
            1 + l
                .iter()
                .position(|x| *x == a)
                .expect("its neighbour is there")
        });
        l.insert(at, id);
    }

    fn roots(&mut self, parent: Option<NodeId>) -> Vec<NodeSnapshot> {
        let ids = self.under.remove(&parent).unwrap_or_default();
        ids.into_iter()
            .map(|id| {
                let children = self.roots(Some(id));
                let n = self.nodes.remove(&id).expect("a node");
                NodeSnapshot { children, ..n }
            })
            .collect()
    }
}

fn own(s: &Setting, n: &mut NodeSnapshot) {
    match s {
        Setting::Kind(x) => n.kind = x.b,
        Setting::Name(x) => n.name = x.b.clone(),
        Setting::Fader(x) => n.fader_db = x.b,
        Setting::Pan(x) => n.pan = x.b,
        Setting::Mute(x) => n.mute = x.b,
        Setting::Solo(x) => n.solo = x.b,
        Setting::Mono(x) => n.mono = x.b,
        Setting::Active(x) => n.active = x.b,
        Setting::MeterPre(x) => n.meter_pre = x.b,
        Setting::Hidden(x) => n.hidden = x.b,
        Setting::Armed(x) => n.armed = x.b,
        Setting::Monitor(x) => n.monitor = x.b,
        Setting::Input(x) => n.input = x.b,
        Setting::Output(x) => n.output = x.b,
        _ => panic!("{s:?} isn't a track's"),
    }
}

/// The first song with everything on the list done to it.
pub fn applied(a: &ProjectSnapshot, list: &Comparison) -> ProjectSnapshot {
    let all: Vec<&Change> = list.changes.iter().chain(&list.quiet).collect();
    let mut s = a.clone();
    let (mut tempos, mut meters) = (a.tempo.tempos().to_vec(), a.tempo.meters().to_vec());
    for c in &all {
        let set = &mut s.settings;
        match (&c.what, c.on) {
            (What::Tempo(x), _) => put(&mut tempos, x, |t| t.id.clone()),
            (What::Meter(x), _) => put(&mut meters, x, |m| m.bar),
            (What::Section(x), _) => shared(&mut s.sections, x, |s| s.id.clone()),
            (What::Lane(x), Owner::Master) => {
                shared(&mut s.master_lanes, x, |l: &Lane| l.target.clone());
            }
            (What::Setting(x), Owner::Song | Owner::Master) => match x {
                Setting::Title(x) => s.title = x.b.clone(),
                Setting::SampleRate(x) => s.sample_rate = x.b,
                Setting::Key(x) => set.key = x.b,
                Setting::Click(x) => set.click = x.b,
                Setting::ClickLevel(x) => set.click_level_db = x.b,
                Setting::CountIn(x) => set.count_in_bars = x.b,
                Setting::Loudness(x) => set.loudness_target = x.b,
                Setting::ScaleLock(x) => set.scale_lock = x.b,
                Setting::Cycle(x) => set.cycle = x.b,
                Setting::Punch(x) => set.punch = x.b,
                Setting::PreRoll(x) => set.pre_roll_bars = x.b,
                Setting::PostRoll(x) => set.post_roll_bars = x.b,
                Setting::Fader(x) => set.master_fader_db = x.b,
                Setting::Mono(x) => set.master_mono = x.b,
                x => panic!("{x:?} isn't the song's"),
            },
            _ => {}
        }
    }
    s.tempo = Arc::new(TempoMap::new(s.sample_rate, tempos, meters));
    s.settings.meter = s.tempo.start_meter();
    let mut sections = s.sections.to_vec();
    sections.sort_by_key(|x| x.from);
    s.sections = sections.into();
    let of = |on: Owner| -> Vec<&Change> { all.iter().copied().filter(|c| c.on == on).collect() };
    s.master_inserts = racked(&a.master_inserts, &of(Owner::Master), Rack::Inserts).into();

    // The tree: out with what's gone or moved, then in, from the top.
    let mut t = Tree::of(&a.roots);
    for c in &all {
        if let (What::Order(_) | What::Node(Both { b: None, .. }), Owner::Node(id)) =
            (&c.what, c.on)
        {
            t.lift(id);
        }
    }
    for c in &all {
        match (&c.what, c.on) {
            (What::Order(x), Owner::Node(id)) => t.set(id, x.b),
            (
                What::Node(Both {
                    a: None,
                    b: Some(p),
                }),
                Owner::Node(id),
            ) => {
                assert!(p.node.id == id && p.node.children.is_empty());
                assert!(t.nodes.insert(id, p.node.clone()).is_none(), "it was there");
                t.set(id, p.spot);
            }
            _ => {}
        }
    }
    // Clips go from track to track: take them all out, then put them in.
    let carry = |c: &Clip| c.carried(&a.tempo, &s.tempo);
    let new = |id: &NodeId| a.find(*id).is_none();
    let mut clips: HashMap<NodeId, Vec<Clip>> = HashMap::new();
    for (id, n) in &t.nodes {
        clips.insert(
            *id,
            n.clips
                .iter()
                .map(|c| if new(id) { c.clone() } else { carry(c) })
                .collect(),
        );
    }
    let moves = || {
        all.iter().filter_map(|c| match &c.what {
            What::Clip(x) => Some(&**x),
            _ => None,
        })
    };
    for ClipChange { both, .. } in moves() {
        if let Some(x) = &both.a {
            let l = clips.get_mut(&x.track).expect("its track was there");
            let i = l
                .iter()
                .position(|c| c.id == x.clip.id)
                .expect("it was there");
            l.remove(i);
        }
    }
    for ClipChange { both, .. } in moves() {
        if let Some(x) = &both.b {
            clips
                .get_mut(&x.track)
                .expect("its track is there")
                .push(x.clip.clone());
        }
    }
    let ids: Vec<NodeId> = t.nodes.keys().copied().collect();
    for id in ids {
        let n = t.nodes.get_mut(&id).unwrap();
        n.clips = clips.remove(&id).unwrap().into();
        if new(&id) {
            continue;
        }
        let mine = of(Owner::Node(id));
        let mut takes = n.takes.to_vec();
        for t in &mut takes {
            t.clips = t.clips.iter().map(carry).collect();
        }
        n.midi_fx = racked(&n.midi_fx, &mine, Rack::MidiFx);
        n.inserts = racked(&n.inserts, &mine, Rack::Inserts);
        let one: Vec<Insert> = n.instrument.take().into_iter().collect();
        n.instrument = racked(&one, &mine, Rack::Instrument).pop();
        for c in mine {
            match &c.what {
                What::Setting(x) => own(x, n),
                What::Send(x) => put(&mut n.sends, x, |s| s.to),
                What::SendOrder(x) => {
                    let at = |to| x.b.iter().position(|b| *b == to);
                    n.sends.sort_by_key(|s| at(s.to));
                }
                What::Lane(x) => shared(&mut n.lanes, x, |l: &Lane| l.target.clone()),
                What::Take(x) => put(&mut takes, x, |t| t.id.clone()),
                What::Freeze(x) => n.frozen = x.b.clone(),
                _ => {}
            }
        }
        n.takes = takes.into();
    }
    for c in &all {
        if let (What::Node(Both { b: None, .. }), Owner::Node(id)) = (&c.what, c.on) {
            t.nodes.remove(&id);
        }
    }
    s.roots = t.roots(None);
    assert!(t.nodes.is_empty(), "left over: {:?}", t.nodes.keys());
    s
}

/// The same clip, whether or not its song had to write down its bars yet.
fn like(x: &Clip, y: &Clip) -> Result<(), String> {
    let (mut p, mut q) = (x.clone(), y.clone());
    if p.place.is_none() || q.place.is_none() {
        (p.place, q.place) = (None, None);
        (p.shape, q.shape) = (None, None);
    }
    if p.recorded.is_none() || q.recorded.is_none() {
        (p.recorded, q.recorded) = (None, None);
    }
    // A clip years long ends where musical time does.
    const YEARS: i64 = 1 << 40;
    for c in [&mut p, &mut q] {
        let far = |v: &mut i64| *v = (*v).min(YEARS);
        [&mut c.start, &mut c.length, &mut c.offset]
            .into_iter()
            .for_each(far);
    }
    (p == q)
        .then_some(())
        .ok_or(format!("clip\n{p:?}\nbut\n{q:?}"))
}

fn alike(x: &[Clip], y: &[Clip]) -> Result<(), String> {
    fn by_id(l: &[Clip]) -> BTreeMap<&str, &Clip> {
        l.iter().map(|c| (&*c.id.0, c)).collect()
    }
    let (p, q) = (by_id(x), by_id(y));
    if !p.keys().eq(q.keys()) || x.len() != y.len() {
        return Err(format!("clips {:?} but {:?}", p.keys(), q.keys()));
    }
    p.values().zip(q.values()).try_for_each(|(x, y)| like(x, y))
}

/// Two songs are the same in all anyone could tell.
pub fn same(x: &ProjectSnapshot, y: &ProjectSnapshot) -> Result<(), String> {
    let bare = |s: &ProjectSnapshot| ProjectSnapshot {
        roots: Vec::new(),
        master_lanes: sorted(&s.master_lanes),
        ..s.clone()
    };
    let differ = |p: String, q: String| Err(format!("\n{p}\nbut\n{q}"));
    if bare(x) != bare(y) {
        return differ(format!("{:?}", bare(x)), format!("{:?}", bare(y)));
    }
    let (p, q) = (x.walk(), y.walk());
    if p.len() != q.len() {
        return Err(format!("{} nodes but {}", p.len(), q.len()));
    }
    for ((d, m), (e, n)) in p.iter().zip(&q) {
        alike(&m.clips, &n.clips).map_err(|e| format!("{}: {e}", m.name))?;
        let (mut was, mut is) = (m.takes.to_vec(), n.takes.to_vec());
        was.sort_by(|a, b| a.id.cmp(&b.id));
        is.sort_by(|a, b| a.id.cmp(&b.id));
        for (s, t) in was.iter_mut().zip(&mut is) {
            alike(&s.clips, &t.clips)?;
            (s.clips, t.clips) = Default::default();
        }
        if was != is {
            return differ(format!("{was:?}"), format!("{is:?}"));
        }
        let bare = |n: &NodeSnapshot| NodeSnapshot {
            children: Vec::new(),
            clips: Arc::default(),
            takes: Arc::default(),
            lanes: sorted(&n.lanes),
            ..n.clone()
        };
        if d != e || bare(m) != bare(n) {
            return differ(format!("{d} {:?}", bare(m)), format!("{e} {:?}", bare(n)));
        }
    }
    Ok(())
}

fn sorted(l: &Arc<[Lane]>) -> Arc<[Lane]> {
    let mut l = l.to_vec();
    l.sort_by(|a, b| a.target.cmp(&b.target));
    l.into()
}

/// Everything a comparison promises, of any two songs that were one once.
pub fn holds(a: &ProjectSnapshot, b: &ProjectSnapshot) -> Result<Comparison, String> {
    let there = compare(a, b);
    same(&applied(a, &there), b).map_err(|e| format!("done to A it isn't B: {e}"))?;
    // Said in words, all of it: no sentence is empty or stops half way.
    let told = bl_commands::compare::tell(a, b, &there);
    if told.is_empty() != there.is_empty() {
        return Err(format!("told {told:?} of {there:?}"));
    }
    // A track can be called ":".
    let odd = |s: &ProjectSnapshot| {
        let t = Tree::of(&s.roots);
        let odd = t.nodes.values().any(|n| n.name.contains([':', ',']));
        odd
    };
    let odd = odd(a) || odd(b);
    for l in told.iter().flat_map(|g| &g.lines) {
        let t = l.text.trim();
        let half = t.ends_with([':', ',']) || t.contains(", ,");
        if t.is_empty() || (half && !odd) {
            return Err(format!("half a sentence: {l:?}"));
        }
    }
    let brief = bl_commands::compare::summary(a, b, &there);
    if (brief == "nothing changed") != there.is_empty() || brief.trim().is_empty() {
        return Err(format!("{brief:?} for {there:?}"));
    }
    let back = compare(b, a);
    same(&applied(b, &back), a).map_err(|e| format!("done to B it isn't A: {e}"))?;
    let text = |l: Vec<Change>| {
        let mut l: Vec<String> = l.into_iter().map(|c| format!("{c:?}")).collect();
        l.sort();
        l
    };
    let turned = there.changes.iter().cloned().map(Change::turned).collect();
    let (x, y) = (text(turned), text(back.changes));
    if x != y {
        let odd = |x: &[String], y: &[String]| x.iter().find(|c| !y.contains(c)).cloned();
        return Err(format!("no mirror:\n{:?}\n{:?}", odd(&x, &y), odd(&y, &x)));
    }
    Ok(there)
}
