//! Why a track can't be heard (alpha piece 4): every reason in the song, from
//! its clips to the master, at a place. It follows the ways the engine plays
//! ([`EngineSong::ways`]), so what it says and what's heard agree.
//!
//! A song often has several reasons at once: all of them are given, or one
//! would be mended and the next be a surprise.

use crate::lanes::Place;
use crate::song::EngineSong;
use crate::tree::is_plain_folder;
use crate::{run_by, song_from, RunBy};
use bl_model::{parts, Clip, ClipId, Input, NodeId, NodeKind, NodeSnapshot, ProjectSnapshot};
use std::collections::HashSet;

/// Quieter than this on its way out is as good as silent, in dB.
pub const FAINT_DB: f64 = -60.0;

/// What keeps a track quiet. `on` is where: the track itself, something it
/// plays through, or (none) the master.
#[derive(Debug, Clone, PartialEq)]
pub struct Reason {
    pub on: Option<NodeId>,
    pub why: Why,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    Off,
    Muted,
    /// These are soloed, and it isn't.
    Soloed(Vec<NodeId>),
    /// The fader is this far down.
    Fader(f64),
    /// Its automation mutes it here.
    MuteLane,
    /// Its automation has the fader this far down here.
    FaderLane(f64),
    /// What it sends to this bus is this far down, and whether automation
    /// says so.
    Send(NodeId, f64, bool),
    /// An instrument track without one, or with one nobody can play.
    NoInstrument,
    InstrumentOff,
    /// It's to be heard live, but listens to nothing.
    NoInput,
    /// Its monitor switch is off, or that of a stack it's in: you don't hear
    /// yourself on it.
    NotMonitored(NodeId),
    /// Nothing is on it yet.
    Empty,
    /// A bus or a stack that nothing plays into.
    NothingIn,
    /// The clips here are muted.
    ClipsMuted(Vec<ClipId>),
    /// This clip's own gain is all the way down here.
    ClipDown(ClipId),
    /// MIDI clips here with no notes in them.
    NoNotes(Vec<ClipId>),
    /// The sounds of the clips here are missing.
    Gone(Vec<String>),
    /// Nothing plays here; the nearest that does is there (song samples).
    Elsewhere(i64),
}

/// The place that's asked about.
pub struct Moment<'a> {
    /// Song samples.
    pub at: i64,
    /// Whether a sound's file is missing.
    pub gone: &'a dyn Fn(&str) -> bool,
}

/// The song the way the engine plays it.
fn played(s: &ProjectSnapshot) -> EngineSong {
    song_from(
        s,
        &s.master_inserts,
        (0, 0),
        &Default::default(),
        &EngineSong::blank(),
    )
}

fn each(all: &mut [NodeSnapshot], f: &mut impl FnMut(&mut NodeSnapshot)) {
    for n in all {
        f(n);
        each(&mut n.children, f);
    }
}

/// With every freeze let go of: what's in a frozen stack can be asked about
/// too, and a fix unfreezes it.
fn thawed(s: &ProjectSnapshot) -> (ProjectSnapshot, EngineSong) {
    let mut s = s.clone();
    each(&mut s.roots, &mut |n| n.frozen = None);
    let e = played(&s);
    (s, e)
}

/// Every reason there is, those nearest to the track first. None: it's heard,
/// as far as the song knows.
pub fn why(s: &ProjectSnapshot, id: NodeId, m: &Moment) -> Vec<Reason> {
    let (s, e) = thawed(s);
    why_in(&s, &e, id, m)
}

/// The same for the song as a whole: the track that's nearest to being heard,
/// with its reasons. None if there are no tracks to play.
pub fn song(s: &ProjectSnapshot, m: &Moment) -> Option<(NodeId, Vec<Reason>)> {
    let (s, e) = thawed(s);
    let mut best: Option<(NodeId, Vec<Reason>)> = None;
    for (_, n) in s.walk().iter().filter(|(_, n)| n.kind.holds_clips()) {
        let reasons = why_in(&s, &e, n.id, m);
        let done = reasons.is_empty();
        if best.as_ref().is_none_or(|b| reasons.len() < b.1.len()) {
            best = Some((n.id, reasons));
        }
        if done {
            break;
        }
    }
    best
}

/// Each thing once. A solo elsewhere is one thing, however many it silences.
fn add(all: &mut Vec<Reason>, r: Reason) {
    let solo = |r: &Reason| matches!(r.why, Why::Soloed(_));
    if !all.contains(&r) && !(solo(&r) && all.iter().any(solo)) {
        all.push(r);
    }
}

fn why_in(s: &ProjectSnapshot, e: &EngineSong, id: NodeId, m: &Moment) -> Vec<Reason> {
    let mut out = Vec::new();
    let mut say = |on: Option<NodeId>, why: Why| add(&mut out, Reason { on, why });
    // What's off isn't built, so nothing more is known of it: go on as if it
    // were switched on, until all of its way is.
    let mut on: Option<(ProjectSnapshot, EngineSong)> = None;
    loop {
        let (s, e) = on.as_ref().map_or((s, e), |o| (&o.0, &o.1));
        let off = off_on_the_way(s, e, id);
        if off.is_empty() {
            break;
        }
        for x in &off {
            say(Some(*x), Why::Off);
        }
        let mut s = s.clone();
        each(&mut s.roots, &mut |n| n.active |= off.contains(&n.id));
        let e = played(&s);
        on = Some((s, e));
    }
    let (s, e) = on.as_ref().map_or((s, e), |o| (&o.0, &o.1));
    let Some(row) = e.row_of(id) else { return out };
    let clip = s.find(id).and_then(|n| clip_level(s, n, m));
    let own = clip.as_ref().map_or(0.0, |c| c.1);
    let heard = Levels::of(e, m.at).loudest(row) + own > FAINT_DB;
    if !heard {
        let way = way_out(e, row);
        for &r in &way {
            let n = &e.nodes[r];
            for m in muted_by(e, r, None) {
                say(Some(m), Why::Muted);
            }
            if mute_lane(e, r, m.at) {
                say(Some(n.id), Why::MuteLane);
            }
        }
        let quiet = bl_model::silenced(s);
        if way.iter().any(|&r| quiet.get(r).copied().unwrap_or(false)) {
            say(Some(id), Why::Soloed(soloed(s)));
        }
        let mut levels = Vec::new();
        for r in way.iter().filter(|&&r| carries(e, r)) {
            levels.push(fader_reason(e, Some(*r), m.at));
        }
        levels.push(fader_reason(e, None, m.at));
        levels.extend(clip.map(|(c, db)| (on_it(id, Why::ClipDown(c)), db)));
        for r in too_low(levels, 0.0) {
            say(r.on, r.why);
        }
    }
    let mut asked = HashSet::from([id]);
    // What it has to play comes last: the mixer is mended first.
    if let Some(n) = s.find(id) {
        for r in content(s, e, n, m, &out, &mut asked) {
            add(&mut out, r);
        }
    }
    // A solo inside what's off counts once that's on, and may leave nothing
    // silenced.
    let off: Vec<NodeId> = (out.iter())
        .filter(|r| r.why == Why::Off)
        .filter_map(|r| r.on)
        .collect();
    if !off.is_empty() {
        let rows: Vec<usize> = out.iter().filter_map(|r| e.row_of(r.on?)).collect();
        let still = |r: usize| silenced_once_on(s, r, &off);
        if !still(row) && !rows.into_iter().any(still) {
            out.retain(|r| !matches!(r.why, Why::Soloed(_)));
        }
    }
    out
}

/// What its sound goes through on its way out, itself first.
pub fn through(s: &ProjectSnapshot, id: NodeId) -> Vec<NodeId> {
    let e = played(s);
    let way = e.row_of(id).map(|row| way_out(&e, row));
    let ids = way.iter().flatten().map(|&r| e.nodes[r].id);
    ids.collect()
}

/// The rows its sound goes through, itself first, to the last before the
/// master.
fn way_out(e: &EngineSong, row: usize) -> Vec<usize> {
    let ways = e.ways();
    let next = |&r: &usize| ways[r].to;
    std::iter::successors(Some(row), next)
        .take(ways.len())
        .collect()
}

/// What's switched off that it is, is in or plays through.
fn off_on_the_way(s: &ProjectSnapshot, e: &EngineSong, id: NodeId) -> Vec<NodeId> {
    let Some(row) = e.row_of(id) else {
        return Vec::new();
    };
    let mut off = Vec::new();
    for r in way_out(e, row) {
        // On the screen's tree: a stack that's off switches off all in it.
        let mut at = Some(r);
        for _ in 0..=e.nodes.len() {
            let Some(k) = at else { break };
            let id = e.nodes[k].id;
            if s.find(id).is_some_and(|n| !n.active) && !off.contains(&id) {
                off.push(id);
            }
            at = usize::try_from(e.nodes[k].parent).ok();
        }
    }
    off
}

/// Whose mute buttons keep a row quiet, before its sound gets to `bus`.
fn muted_by(e: &EngineSong, row: usize, bus: Option<usize>) -> Vec<NodeId> {
    let rows = e.above(row).flatten().take_while(|r| Some(*r) != bus);
    let all = rows.flat_map(|r| std::iter::once(r).chain(folders_of(e, r)));
    all.filter(|&r| e.nodes[r].mute)
        .map(|r| e.nodes[r].id)
        .collect()
}

/// The plain folders a row is in: the engine may not have it in there, but
/// they mute it (`tree::mute_with_folders`).
fn folders_of(e: &EngineSong, row: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = row;
    for _ in 0..=e.nodes.len() {
        let above = usize::try_from(e.nodes[at].parent).ok();
        let above = above.filter(|&p| e.nodes[at].output < 0 && is_plain_folder(e.nodes[p].kind));
        let Some(p) = above else { break };
        out.push(p);
        at = p;
    }
    out
}

fn mute_lane(e: &EngineSong, row: usize, at: i64) -> bool {
    let [_, _, mute] = e.lanes_of(row as i32).strip();
    mute.is_some_and(|c| c.value(at as f64, &mut 0) >= 0.5)
}

/// Where a fader stands at a place, and whether its lane says so. -1 is the
/// master's.
fn fader(e: &EngineSong, row: i32, at: i64) -> (f64, bool) {
    let [level, ..] = e.lanes_of(row).strip();
    match level {
        Some(c) => (c.value(at as f64, &mut 0), true),
        None => (e.gains(row).level_db, false),
    }
}

/// A fader as a reason, and how far down it is. No row: the master's.
fn fader_reason(e: &EngineSong, row: Option<usize>, at: i64) -> (Reason, f64) {
    let (db, lane) = fader(e, row.map_or(-1, |r| r as i32), at);
    let why = if lane { Why::FaderLane } else { Why::Fader };
    let on = row.map(|r| e.nodes[r].id);
    (Reason { on, why: why(db) }, db)
}

fn on_it(id: NodeId, why: Why) -> Reason {
    Reason { on: Some(id), why }
}

/// Which of these keep it at or under [`FAINT_DB`], `rest` counted in: the
/// lowest first, as many as it takes to be heard once they're at 0 dB.
fn too_low(mut all: Vec<(Reason, f64)>, rest: f64) -> Vec<Reason> {
    let mut left = rest + all.iter().map(|x| x.1).sum::<f64>();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out = Vec::new();
    for (reason, db) in all {
        if left > FAINT_DB || db >= 0.0 {
            break;
        }
        left -= db;
        out.push(reason);
    }
    out
}

/// The loudest clip that sounds here, by its own gain and the line on it.
fn clip_level(s: &ProjectSnapshot, n: &NodeSnapshot, m: &Moment) -> Option<(ClipId, f64)> {
    if n.kind != NodeKind::AudioTrack {
        return None;
    }
    let to = m.at.saturating_add(i64::from(s.tempo.rate()));
    let sounding: Vec<Clip> = n.clips.iter().filter(|c| !c.muted).cloned().collect();
    let here = parts(&sounding, s.tempo.rate()).into_iter();
    here.filter(|p| p.start < to && p.end > m.at)
        .map(|p| (&sounding[p.clip], p.start.max(m.at), p.end.min(to)))
        .filter(|(c, ..)| !(m.gone)(&c.asset))
        .map(|(c, from, end)| (c.id.clone(), loudest(c, from, end)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// It has a fader that its sound goes through.
fn carries(e: &EngineSong, row: usize) -> bool {
    !is_plain_folder(e.nodes[row].kind)
}

/// How loud each row's sound comes out of the speakers, by its loudest way.
struct Levels<'a> {
    e: &'a EngineSong,
    ways: Vec<crate::Way>,
    at: i64,
    master: f64,
    /// Worked out already; while it's being worked out, silent.
    known: Vec<Option<f64>>,
}

const SILENT: f64 = f64::NEG_INFINITY;

impl<'a> Levels<'a> {
    fn of(e: &'a EngineSong, at: i64) -> Levels<'a> {
        Levels {
            ways: e.ways(),
            at,
            master: fader(e, -1, at).0,
            known: vec![None; e.nodes.len()],
            e,
        }
    }

    /// Of what goes into a row's fader.
    fn loudest(&mut self, row: usize) -> f64 {
        if let Some(db) = self.known[row] {
            return db;
        }
        self.known[row] = Some(SILENT);
        let (e, way) = (self.e, self.ways[row]);
        let muted = mute_lane(e, row, self.at);
        let own = match (carries(e, row), muted) {
            (_, true) => SILENT,
            (true, _) => fader(e, row as i32, self.at).0,
            (false, _) => 0.0,
        };
        let on = match way.to {
            _ if own == SILENT || !(way.heard && passes(e, row)) => SILENT,
            Some(to) => self.loudest(to),
            None => self.master,
        };
        let mut most = own + on;
        if way.sends {
            for (k, s) in crate::steps::sends_of(&e.nodes[row]).iter().enumerate() {
                let made = e.send_busses(row).get(k).is_some_and(|b| *b >= 0);
                let Some(to) = usize::try_from(s.to).ok().filter(|_| s.on && made) else {
                    continue;
                };
                let lane = e.lanes_of(row as i32).at(&Place::Send(k));
                let level = lane.map_or(s.level_db, |c| c.value(self.at as f64, &mut 0));
                let before = if s.pre && !muted { 0.0 } else { own };
                most = most.max(before + level + self.loudest(to));
            }
        }
        self.known[row] = Some(most);
        most
    }
}

/// A stack that plays into a muted bus sends on, but isn't heard there: the
/// bus itself says so ([`EngineSong::ways`]). Its own switches count here.
fn passes(e: &EngineSong, row: usize) -> bool {
    let n = &e.nodes[row];
    !n.mute && n.active && !n.silenced
}

/// Whether it has anything to play here, and if not, why. `known` is what's
/// been found already.
fn content(
    s: &ProjectSnapshot,
    e: &EngineSong,
    n: &NodeSnapshot,
    m: &Moment,
    known: &[Reason],
    asked: &mut HashSet<NodeId>,
) -> Vec<Reason> {
    let say = |why| Reason {
        on: Some(n.id),
        why,
    };
    // Something in a slot that makes a sound by itself.
    let makes =
        |i: &bl_model::Insert| !i.bypass && bl_dsp::spec(&i.kind).is_some_and(|p| p.generator);
    if n.inserts.iter().any(makes) {
        return Vec::new();
    }
    if !n.kind.holds_clips() {
        return played_in(s, e, n, m, known, asked);
    }
    let mut out = Vec::new();
    if n.kind == NodeKind::InstrumentTrack {
        match &n.instrument {
            Some(i) if run_by(&i.kind) == RunBy::Nobody => out.push(say(Why::NoInstrument)),
            None => out.push(say(Why::NoInstrument)),
            Some(i) if i.bypass => out.push(say(Why::InstrumentOff)),
            Some(_) => {}
        }
    }
    out.extend(clips(s, n, m).into_iter().map(say));
    out
}

fn clips(s: &ProjectSnapshot, n: &NodeSnapshot, m: &Moment) -> Vec<Why> {
    if n.clips.is_empty() {
        // Nothing to play: then it's you that's to be heard.
        let audio = n.kind == NodeKind::AudioTrack;
        let mut out = Vec::new();
        if audio && n.input == Input::None {
            out.push(Why::NoInput);
        }
        if !n.armed {
            out.push(Why::Empty);
        }
        if audio {
            let mut off = Vec::new();
            unmonitored(&s.roots, n.id, &mut off);
            out.extend(off.into_iter().map(Why::NotMonitored));
        }
        return out;
    }
    // What starts within a second is as good as here.
    let to = m.at.saturating_add(i64::from(s.tempo.rate()));
    let here = |c: &&Clip| c.start < to && c.end() > m.at;
    let sounding: Vec<Clip> = n.clips.iter().filter(|c| !c.muted).cloned().collect();
    let mut gone = Vec::new();
    let mut blank = Vec::new();
    let mut plays = false;
    let mut any = false;
    let mut look = |c: &Clip, from: i64| {
        any = true;
        if c.is_midi() {
            match has_notes(s, c, from) {
                Some(true) => plays = true,
                Some(false) => {}
                None => blank.push(c.id.clone()),
            }
        } else if (m.gone)(&c.asset) {
            gone.push(c.asset.clone());
        } else {
            plays = true;
        }
    };
    if n.kind == NodeKind::AudioTrack {
        for p in parts(&sounding, s.tempo.rate()) {
            if p.start < to && p.end > m.at {
                look(&sounding[p.clip], p.start.max(m.at));
            }
        }
    } else {
        for c in sounding.iter().filter(here) {
            look(c, c.start.max(m.at));
        }
    }
    if plays {
        return Vec::new();
    }
    let mut out = Vec::new();
    gone.sort();
    gone.dedup();
    let muted: Vec<ClipId> = (n.clips.iter().filter(here))
        .filter(|c| c.muted)
        .map(|c| c.id.clone())
        .collect();
    if !gone.is_empty() {
        out.push(Why::Gone(gone));
    }
    if !blank.is_empty() {
        out.push(Why::NoNotes(blank));
    }
    if !muted.is_empty() && !any {
        out.push(Why::ClipsMuted(muted));
    }
    if out.is_empty() {
        // The next one, or the first of all. If they're all muted, there's
        // one of those there, and that's said once it's here.
        let list = if sounding.is_empty() {
            &n.clips[..]
        } else {
            &sounding
        };
        let next = list.iter().filter(|c| c.start >= to).map(|c| c.start).min();
        let first = list.iter().map(|c| c.start).min();
        if let Some(at) = next.or(first) {
            out.push(Why::Elsewhere(at.max(0)));
        }
    }
    out
}

/// How loud a clip gets between two places, in dB.
fn loudest(c: &Clip, from: i64, to: i64) -> f64 {
    let steps = 32;
    let along = |k: i64| from + (to - from).max(0) * k / steps;
    let db = |k: i64| c.gain_db + c.line_db_at(along(k) - c.start);
    (0..=steps).map(db).fold(SILENT, f64::max)
}

/// Whether a MIDI clip has notes from a place on; none if it has none at all.
fn has_notes(s: &ProjectSnapshot, c: &Clip, from: i64) -> Option<bool> {
    if c.notes.is_empty() {
        return None;
    }
    let clock = c.note_clock(&s.tempo);
    let now = clock.source_tick(clock.tick(from as f64));
    Some(c.is_looped() || c.notes.iter().any(|n| (n.start + n.length) as f64 > now))
}

/// The monitor switches that are off, its own and of all it's in. Whether
/// it's in here.
fn unmonitored(all: &[NodeSnapshot], id: NodeId, off: &mut Vec<NodeId>) -> bool {
    all.iter().any(|n| {
        let here = n.id == id || unmonitored(&n.children, id, off);
        if here && !n.monitor {
            off.push(n.id);
        }
        here
    })
}

/// What plays into a bus or a stack: nothing, or something that's quiet for
/// reasons of its own. None if anything gets there.
fn played_in(
    s: &ProjectSnapshot,
    e: &EngineSong,
    bus: &NodeSnapshot,
    m: &Moment,
    known: &[Reason],
    asked: &mut HashSet<NodeId>,
) -> Vec<Reason> {
    let nothing = vec![Reason {
        on: Some(bus.id),
        why: Why::NothingIn,
    }];
    let Some(row) = e.row_of(bus.id) else {
        return nothing;
    };
    // What the bus itself takes away; if that's everything, it was said.
    let after = Levels::of(e, m.at).loudest(row);
    let after = if after > FAINT_DB { after } else { 0.0 };
    let ways = e.ways();
    let mut best: Option<Vec<Reason>> = None;
    for (r, n) in e.nodes.iter().enumerate().filter(|(r, _)| *r != row) {
        let inside = is_plain_folder(e.nodes[row].kind) && right_in(e, r, row);
        let mut routes: Vec<Option<usize>> = Vec::new();
        if ways[r].to == Some(row) || inside {
            routes.push(None);
        }
        let sends = n.sends.iter().enumerate();
        let sends = sends.filter(|(_, x)| x.on && x.to == row as i32);
        routes.extend(sends.map(|(k, _)| Some(k)));
        for route in routes {
            // Only what isn't known already counts: mending that is no more
            // work.
            let mut own = known.to_vec();
            for r in stops(s, e, (r, route, row), after, m) {
                add(&mut own, r);
            }
            if best.as_ref().is_some_and(|b| b.len() <= own.len()) || !asked.insert(n.id) {
                continue;
            }
            if let Some(node) = s.find(n.id) {
                for r in content(s, e, node, m, &own.clone(), asked) {
                    add(&mut own, r);
                }
            }
            asked.remove(&n.id);
            if best.as_ref().is_none_or(|b| own.len() < b.len()) {
                best = Some(own);
            }
        }
    }
    best.unwrap_or(nothing)
}

/// What keeps a row's sound from the bus it plays into, or (`send`) sends to: `bus`.
fn stops(
    s: &ProjectSnapshot,
    e: &EngineSong,
    (row, send, bus): (usize, Option<usize>, usize),
    after: f64,
    m: &Moment,
) -> Vec<Reason> {
    let n = &e.nodes[row];
    let mut out = Vec::new();
    let mut say = |on, why| add(&mut out, Reason { on: Some(on), why });
    let mut off = Vec::new();
    let mut k = Some(row);
    for _ in 0..=e.nodes.len() {
        let Some(r) = k else { break };
        let id = e.nodes[r].id;
        if s.find(id).is_some_and(|x| !x.active) {
            off.push(id);
        }
        k = usize::try_from(e.nodes[r].parent).ok();
    }
    for id in &off {
        say(*id, Why::Off);
    }
    for m in muted_by(e, row, Some(bus)) {
        say(m, Why::Muted);
    }
    if mute_lane(e, row, m.at) {
        say(n.id, Why::MuteLane);
    }
    if silenced_once_on(s, row, &off) {
        say(n.id, Why::Soloed(soloed(s)));
    }
    let sent = send.and_then(|k| Some((k, n.sends.get(k)?)));
    let mut levels = Vec::new();
    if let Some((k, x)) = sent {
        let lane = e.lanes_of(row as i32).at(&Place::Send(k));
        let db = lane.map_or(x.level_db, |c| c.value(m.at as f64, &mut 0));
        let why = Why::Send(e.nodes[bus].id, db, lane.is_some());
        levels.push((on_it(n.id, why), db));
    }
    if carries(e, row) && !sent.is_some_and(|(_, x)| x.pre) {
        levels.push(fader_reason(e, Some(row), m.at));
    }
    let clip = s.find(n.id).and_then(|n| clip_level(s, n, m));
    levels.extend(clip.map(|(c, db)| (on_it(n.id, Why::ClipDown(c)), db)));
    for r in too_low(levels, after) {
        add(&mut out, r);
    }
    out
}

/// Whether a solo elsewhere silences a row. What's off counts as silenced, so
/// that's asked with these switched on.
fn silenced_once_on(s: &ProjectSnapshot, row: usize, off: &[NodeId]) -> bool {
    let of = |s: &ProjectSnapshot| bl_model::silenced(s).get(row).copied().unwrap_or(false);
    if off.is_empty() {
        return of(s);
    }
    let mut on = s.clone();
    each(&mut on.roots, &mut |n| n.active |= off.contains(&n.id));
    of(&on)
}

fn soloed(s: &ProjectSnapshot) -> Vec<NodeId> {
    let walk = s.walk();
    let solos = walk.iter().filter(|(_, n)| n.solo);
    solos.map(|(_, n)| n.id).collect()
}

/// In this folder, with nothing but folders in between: what's in a stack in
/// it is heard through the stack.
fn right_in(e: &EngineSong, row: usize, folder: usize) -> bool {
    let up = |r: usize| usize::try_from(e.nodes[r].parent).ok();
    let mut at = row;
    for _ in 0..=e.nodes.len() {
        match up(at).filter(|_| e.nodes[at].output < 0) {
            Some(p) if p == folder => return true,
            Some(p) if is_plain_folder(e.nodes[p].kind) => at = p,
            _ => return false,
        }
    }
    false
}
