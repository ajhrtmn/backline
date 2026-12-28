//! Makes a song ready to play: a [`Mix`] from what `bl-play` says is played.
//! All the memory a song takes is asked for here, off the audio path.
//!
//! What a song has in common with the one before it goes on: its plugins
//! with all they've heard, its faders, delays and the sound that's in
//! memory. So a song can change while it plays, and an edit costs what it
//! changed.

use crate::buffer::{Buffer, BLOCK};
use crate::clips::StripClips;
use crate::delay::Delay;
use crate::mix::{Fitted, Kept, Left, Mix, Part, Place, Score, Stage, Step, STRETCH};
use crate::route::{Route, Runs, Wire};
use crate::sound::{Shelf, Sounds};
use bl_dsp::slot::Slot;
use bl_dsp::{GainMatch, GainStage, StripGains};
use bl_model::{NodeId, NodeKind, Strip};
use bl_play::{inserts_of, EngineModulator, EnginePlugin, EngineSend, EngineSong, RunBy};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// An insert, wherever it sits on its strip: its own id (or in old songs its
/// kind), and which of those it is.
type SlotKey = (Strip, String, usize);

/// What a delay is for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Holds {
    Out(Strip),
    Send(NodeId),
    Key(SlotKey),
    /// A strip that waits for the key of one of its slots.
    Wait(SlotKey),
}

/// A plugin in a mix.
struct Had {
    at: Place,
    kind: String,
    modulators: Vec<EngineModulator>,
    /// It has what gain-match and delta listen take.
    can_match: bool,
}

/// Where everything is in a mix, to find it again for the next one.
#[derive(Default)]
struct Layout {
    rate: u32,
    slots: HashMap<SlotKey, Had>,
    stages: HashMap<(Strip, Option<NodeId>), (Place, StripGains)>,
    delays: HashMap<(Strip, Holds, usize), Place>,
    sounds: HashSet<u32>,
}

struct Known {
    number: u32,
    /// None: it isn't there, as far as was heard.
    frames: Option<u64>,
}

/// See the module.
#[derive(Default)]
pub struct Maker {
    me: Arc<()>,
    /// The most parts of a mix that can be played at the same time.
    hands: usize,
    last: Layout,
    made: u64,
    clips: HashMap<NodeId, Arc<StripClips>>,
    /// Every sound there ever was. A number is never used again, so a piece
    /// of sound that comes late can't be taken for another's.
    sounds: HashMap<String, Known>,
    /// Their names, by number.
    names: Vec<Arc<str>>,
    /// How late each kind of plugin is.
    latency: HashMap<String, Option<usize>>,
}

/// Buffers, used again as soon as nobody needs what's in them.
#[derive(Default)]
struct Pool {
    free: Vec<u32>,
    made: u32,
}

impl Pool {
    fn take(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            self.made += 1;
            self.made - 1
        })
    }
}

/// Where sound is led: into a strip, or to one of its slots that listens.
type To = (usize, Option<usize>);

/// A mix as far as it's made.
#[derive(Default)]
struct Making {
    now: Layout,
    kept: Kept,
    parts: Vec<Part>,
    /// What each part leaves for others, and where what's led somewhere is.
    left: Vec<Left>,
    for_others: HashMap<To, Vec<Place>>,
    names: HashMap<u32, Arc<str>>,
    clips: HashMap<NodeId, Arc<StripClips>>,
}

impl Maker {
    pub fn new() -> Maker {
        Maker::default()
    }

    /// One whose mixes can be played by so many at once
    /// ([`crate::Engine::play_together`]).
    pub fn for_hands(hands: usize) -> Maker {
        Maker {
            hands,
            ..Default::default()
        }
    }

    /// Make `song` ready. `sounds` is only asked how long the sounds are
    /// that weren't there before. The mixes of one maker belong into one
    /// engine, each after the one before it ([`crate::Engine::put`]).
    pub fn make(&mut self, song: &EngineSong, sounds: &mut dyn Sounds) -> Box<Mix> {
        if self.last.rate != song.rate() {
            // Nothing of it fits any more, nor how long the sounds are.
            self.last = Layout::default();
            self.latency.clear();
            self.clips.clear();
            self.sounds.values_mut().for_each(|k| k.frames = None);
        }
        self.ask_how_late(song);
        let route = Route::of(song, |row| self.runs(song, row));

        let mut m = Making::default();
        m.now.rate = song.rate();
        let shares = route.shares(self.hands);
        for strips in shares.iter().flatten() {
            self.part(song, &route, strips, sounds, &mut m);
        }
        let strips = m.parts.iter().flat_map(|p| p.strips.iter().cloned());
        let score = Score {
            strips: strips.collect(),
            names: std::mem::take(&mut m.names),
        };
        m.now.sounds = score.names.keys().copied().collect();
        let both = m.now.sounds.intersection(&self.last.sounds);
        m.kept.sounds = both.copied().collect();
        let shelf = self.shelf(&m.now.sounds);
        // Other parts lead into the master too: its own comes last.
        let out = m.for_others.get(&(route.master(), None));
        let passed = every_insert(song).filter(|i| !i.bypass && self.late(i).is_none());
        let passed = passed.map(|i| i.kind.clone()).collect();

        self.made += 1;
        let mix = Mix {
            maker: self.me.clone(),
            number: self.made,
            goes_on: self.last.rate != 0,
            parts: m.parts,
            left: m.left,
            out: out.and_then(|o| o.last()).copied().unwrap_or_default(),
            rounds: shares.iter().map(Vec::len).collect(),
            shelf,
            score: Arc::new(score),
            tempo: song.tempo_map().clone(),
            kept: m.kept,
            latency: route.stops[route.master()].leaves,
            lacks: self.lacks(song, &route),
            passed,
        };
        self.last = m.now;
        self.clips = m.clips;
        Box::new(mix)
    }

    /// Find out how late each kind of plugin in the song is.
    fn ask_how_late(&mut self, song: &EngineSong) {
        let rate = f64::from(song.rate());
        for i in every_insert(song).filter(|i| i.run_by == RunBy::Backline) {
            if !self.latency.contains_key(&i.kind) {
                let late = Slot::new(&i.kind, rate).map(|s| s.latency());
                self.latency.insert(i.kind.clone(), late);
            }
        }
    }

    /// How late a plugin is; none for one we don't run.
    fn late(&self, i: &EnginePlugin) -> Option<usize> {
        match i.run_by {
            RunBy::Backline => self.latency.get(&i.kind).copied().flatten(),
            _ => None,
        }
    }

    /// The slots of a row, or (none) the master, that run.
    fn runs(&self, song: &EngineSong, row: Option<usize>) -> Vec<Runs> {
        let runs = |(slot, i): (usize, &EnginePlugin)| {
            let latency = self.late(i)?;
            // Bypassed, one that's late stays, so its strip stays where it
            // was. On the master there's nothing to stay in time with.
            let out = i.bypass && (latency == 0 || row.is_none());
            (!out).then(|| Runs {
                slot,
                latency,
                key: row.and_then(|r| song.key_row(r, slot)),
            })
        };
        let inserts = inserts(song, row).iter().enumerate();
        inserts.filter_map(runs).collect()
    }

    /// Room for these sounds, by their numbers.
    fn shelf(&self, used: &HashSet<u32>) -> Shelf {
        let mut frames = vec![0; self.names.len()];
        for k in self.sounds.values().filter(|k| used.contains(&k.number)) {
            frames[k.number as usize] = k.frames.unwrap_or(0);
        }
        Shelf::new(frames.into_iter())
    }

    /// The sounds that would be heard and aren't there. Those of other
    /// strips weren't looked for.
    fn lacks(&self, song: &EngineSong, route: &Route) -> Vec<String> {
        let heard = (0..song.rows().len()).filter(|r| route.stops[*r].plays);
        let names = heard.flat_map(|r| song.clips_of(r)).map(|c| &c.asset);
        let gone = |a: &&String| self.sounds.get(*a).is_some_and(|k| k.frames.is_none());
        let lacks: BTreeSet<&String> = names.filter(gone).collect();
        lacks.into_iter().cloned().collect()
    }

    /// These strips, one after the other, each after all that lead into it.
    fn part(
        &mut self,
        song: &EngineSong,
        route: &Route,
        strips: &[usize],
        sounds: &mut dyn Sounds,
        m: &mut Making,
    ) {
        for &at in strips {
            let Some(n) = song.rows().get(at) else {
                continue;
            };
            let its = self.clips(song, at, sounds);
            for number in its.sounds() {
                let name = || self.names[number as usize].clone();
                m.names.entry(number).or_insert_with(name);
            }
            m.clips.insert(n.id, its);
        }
        let part = m.parts.len() as u32;
        let mut p = Share {
            song,
            route,
            last: &self.last,
            now: &mut m.now,
            kept: &mut m.kept,
            clips: &m.clips,
            for_others: &m.for_others,
            part,
            steps: Vec::new(),
            pool: Pool::default(),
            fed: HashMap::new(),
            slots: Vec::new(),
            stages: Vec::new(),
            delays: Vec::new(),
            strips: Vec::new(),
        };
        strips.iter().for_each(|at| p.strip(*at));

        // What's left over is for other parts; the master's, for whoever
        // listens.
        let mut left: Vec<(To, u32)> = p.fed.drain().collect();
        left.sort_unstable();
        for (k, (_, from)) in left.iter().enumerate() {
            let left = k as u32;
            p.steps.push(Step::Leave { from: *from, left });
        }
        let room = |n: usize| (0..n).map(|_| Buffer::new()).collect::<Box<[Buffer]>>();
        let made = Part {
            steps: p.steps,
            buffers: room(p.pool.made as usize),
            slots: p.slots,
            stages: p.stages,
            delays: p.delays,
            strips: p.strips,
            scratch: Box::new(Buffer::new()),
            env: Box::new([0.0; BLOCK]),
            late: 0,
        };
        m.parts.push(made);
        m.left.push(left.iter().map(|_| room(STRETCH)).collect());
        for (k, (to, _)) in left.into_iter().enumerate() {
            let at = k as u32;
            m.for_others.entry(to).or_default().push(Place { part, at });
        }
    }

    /// A row's clips: the same ones as last time if nothing about them
    /// changed.
    fn clips(&mut self, song: &EngineSong, row: usize, sounds: &mut dyn Sounds) -> Arc<StripClips> {
        let none = Arc::default();
        let source = song.shared_clips(row).unwrap_or(&none);
        let had = self.clips.get(&song.rows()[row].id);
        if let Some(c) = had.filter(|c| c.are_of(source) && !c.lacks) {
            return c.clone();
        }
        let mut find = |name: &str| {
            if !self.sounds.contains_key(name) {
                let known = Known {
                    number: self.names.len() as u32,
                    frames: None,
                };
                self.names.push(name.into());
                self.sounds.insert(name.into(), known);
            }
            let known = self.sounds.get_mut(name)?;
            known.frames = known.frames.or_else(|| sounds.frames(name));
            Some((known.number, known.frames?))
        };
        Arc::new(StripClips::new(source, &mut find))
    }
}

/// What's in the slots of a row, or (none) the master's.
fn inserts(song: &EngineSong, row: Option<usize>) -> &[EnginePlugin] {
    match row {
        Some(r) => song.rows().get(r).map_or(&[], inserts_of),
        None => &song.settings().master_inserts,
    }
}

fn every_insert(song: &EngineSong) -> impl Iterator<Item = &EnginePlugin> {
    let rows = song.rows().iter().flat_map(inserts_of);
    rows.chain(&song.settings().master_inserts)
}

/// A part as far as it's made.
struct Share<'a> {
    song: &'a EngineSong,
    route: &'a Route,
    last: &'a Layout,
    now: &'a mut Layout,
    kept: &'a mut Kept,
    clips: &'a HashMap<NodeId, Arc<StripClips>>,
    /// What the parts before it left.
    for_others: &'a HashMap<To, Vec<Place>>,
    /// Its number.
    part: u32,
    steps: Vec<Step>,
    pool: Pool,
    /// Where what's led somewhere adds up.
    fed: HashMap<To, u32>,
    slots: Vec<Fitted>,
    stages: Vec<Stage>,
    delays: Vec<Option<Delay>>,
    strips: Vec<(Arc<StripClips>, i64)>,
}

impl Share<'_> {
    /// Everything about one strip, in the order its sound goes.
    fn strip(&mut self, at: usize) {
        let buffer = self.arrive((at, None));
        let Some(node) = self.song.rows().get(at) else {
            self.slots(at, buffer);
            self.fader(at, buffer);
            if self.song.settings().master_mono {
                self.steps.push(Step::Mono(buffer));
            }
            self.fed.insert((at, None), buffer);
            return;
        };
        if let Some(its) = self.clips.get(&node.id).filter(|c| !c.is_empty()) {
            let strip = self.strips.len() as u32;
            let late = self.route.stops[at].late as i64;
            self.strips.push((its.clone(), late));
            self.steps.push(Step::Clips { strip, to: buffer });
        }
        self.slots(at, buffer);
        // A folder that sends has no fader of its own, nor a switch.
        let folder = matches!(node.kind, NodeKind::FolderStack | NodeKind::VcaTrack);
        if folder {
            self.sends(at, buffer, |_| true);
        } else {
            if node.mono {
                self.steps.push(Step::Mono(buffer));
            }
            self.sends(at, buffer, |s| s.pre);
            self.fader(at, buffer);
            self.sends(at, buffer, |s| !s.pre);
        }
        self.out(at, buffer);
        self.pool.free.push(buffer);
    }

    fn slots(&mut self, at: usize, buffer: u32) {
        let stop = &self.route.stops[at];
        for (k, runs) in stop.slots.iter().enumerate() {
            let (wait, late) = stop.around[k];
            let key = self.slot_key(at, runs.slot);
            if wait > 0 {
                let holds = Holds::Wait(key.clone());
                let delay = self.delay((self.name(at), holds, wait));
                self.steps.push(Step::Wait { delay, buffer });
            }
            let listens = runs.key.map(|_| self.arrive((at, Some(k))));
            let slot = self.slot(at, runs.slot, key);
            self.steps.push(Step::Slot {
                slot,
                buffer,
                key: listens,
                late: late as i64,
            });
            self.pool.free.extend(listens);
        }
    }

    fn fader(&mut self, at: usize, buffer: u32) {
        let gains = self.song.gains(self.row(at).map_or(-1, |r| r as i32));
        let stage = self.stage((self.name(at), None), gains);
        self.steps.push(Step::Gain {
            stage,
            buffer,
            late: self.route.stops[at].leaves as i64,
        });
    }

    /// Those of its sends.
    fn sends(&mut self, at: usize, buffer: u32, which: impl Fn(&EngineSend) -> bool) {
        let (song, route) = (self.song, self.route);
        for l in route.out_of(at) {
            let Wire::Send(n) = l.wire else { continue };
            if !which(&song.rows()[at].sends[n]) {
                continue;
            }
            let to = song.rows()[l.to].id;
            let stage = self.stage((self.name(at), Some(to)), song.send_gains(at, n));
            let delay = self.hold((self.name(at), Holds::Send(to), l.delay));
            let to = self.leads_to((l.to, None));
            self.steps.push(Step::Send {
                stage,
                from: buffer,
                to,
                delay,
                late: route.stops[at].leaves as i64,
            });
        }
    }

    /// On to where it plays into, and to the plugins that listen to it.
    fn out(&mut self, at: usize, buffer: u32) {
        let route = self.route;
        for l in route.out_of(at) {
            let (holds, to) = match l.wire {
                Wire::Send(_) => continue,
                Wire::Out => (Holds::Out(self.name(l.to)), (l.to, None)),
                Wire::Key(k) => {
                    let slot = route.stops[l.to].slots[k].slot;
                    (Holds::Key(self.slot_key(l.to, slot)), (l.to, Some(k)))
                }
            };
            let delay = self.hold((self.name(at), holds, l.delay));
            let to = self.leads_to(to);
            self.steps.push(Step::Add {
                from: buffer,
                to,
                delay,
            });
        }
    }

    /// The row of a strip; none is the master.
    fn row(&self, at: usize) -> Option<usize> {
        Some(at).filter(|r| *r < self.song.rows().len())
    }

    /// What a strip is called, whatever its row is.
    fn name(&self, at: usize) -> Strip {
        match self.song.rows().get(at) {
            Some(n) => Strip::Node(n.id),
            None => Strip::Master,
        }
    }

    /// What an insert is called, whatever its slot is.
    fn slot_key(&self, at: usize, slot: usize) -> SlotKey {
        let inserts = inserts(self.song, self.row(at));
        let name = |i: &EnginePlugin| match i.uid.is_empty() {
            true => format!("kind:{}", i.kind),
            false => i.uid.clone(),
        };
        let me = inserts.get(slot).map_or_else(String::new, name);
        let same = inserts[..slot.min(inserts.len())].iter();
        let nth = same.filter(|i| name(i) == me).count();
        (self.name(at), me, nth)
    }

    /// The place of the next of a list this long.
    fn place(&self, many: usize) -> Place {
        Place {
            part: self.part,
            at: many as u32,
        }
    }

    /// A buffer, quiet from here on.
    fn start(&mut self) -> u32 {
        let b = self.pool.take();
        self.steps.push(Step::Start(b));
        b
    }

    /// Where what's led there adds up.
    fn leads_to(&mut self, to: To) -> u32 {
        if let Some(b) = self.fed.get(&to) {
            return *b;
        }
        let b = self.start();
        self.fed.insert(to, b);
        b
    }

    /// All that was led there, by this part and those before it.
    fn arrive(&mut self, to: To) -> u32 {
        let b = self.fed.remove(&to).unwrap_or_else(|| self.start());
        for from in self.for_others.get(&to).into_iter().flatten() {
            self.steps.push(Step::Take {
                part: from.part,
                left: from.at,
                to: b,
            });
        }
        b
    }

    fn slot(&mut self, at: usize, slot: usize, key: SlotKey) -> u32 {
        let (song, row) = (self.song, self.row(at));
        let i = &inserts(song, row)[slot];
        let at = self.place(self.slots.len());
        let had = self.last.slots.get(&key);
        let goes_on = had.filter(|h| h.kind == i.kind && h.modulators == i.modulators);
        let rate = f64::from(song.rate());
        let could_match = goes_on.is_some_and(|h| h.can_match);
        let can_match = could_match || i.gain_match || i.delta;
        let matcher = || Box::new(GainMatch::new(rate));
        let slot_of = match goes_on {
            Some(had) => {
                self.kept.slots.push((had.at, at));
                None
            }
            None => Slot::new(&i.kind, rate).map(|mut s| {
                for m in &i.modulators {
                    let targets = m.targets.iter().map(|t| *t as usize);
                    let targets: Vec<_> = targets.zip(m.depths.iter().copied()).collect();
                    s.add_modulator(&m.kind, &m.values, &targets);
                }
                Box::new(s)
            }),
        };
        let mut fitted = Fitted {
            fresh: slot_of.is_some(),
            matcher: (can_match && !could_match).then(matcher),
            slot: slot_of,
            knobs: i.values.iter().copied().chain([i.mix]).collect(),
            lanes: {
                let row = row.map_or(-1, |r| r as i32);
                let lanes = song.lanes_of(row).insert(slot);
                song.lane_set(lanes, song.insert(row, slot))
            },
            bypass: i.bypass,
            gain_match: i.gain_match,
            delta: i.delta,
            news: true,
        };
        if let Some(s) = &mut fitted.slot {
            s.match_with(&mut fitted.matcher);
        }
        self.slots.push(fitted);
        let had = Had {
            at,
            kind: i.kind.clone(),
            modulators: i.modulators.clone(),
            can_match,
        };
        self.now.slots.insert(key, had);
        at.at
    }

    fn stage(&mut self, key: (Strip, Option<NodeId>), gains: StripGains) -> u32 {
        let at = self.place(self.stages.len());
        let had = self.last.stages.get(&key);
        let rate = f64::from(self.now.rate);
        self.stages.push(Stage {
            stage: had.is_none().then(|| Box::new(GainStage::new(rate))),
            changed: had.is_some_and(|(_, was)| *was != gains),
            gains: gains.clone(),
        });
        if let Some((was, _)) = had {
            self.kept.stages.push((*was, at));
        }
        self.now.stages.insert(key, (at, gains));
        at.at
    }

    /// A delay, if there's anything to hold back.
    fn hold(&mut self, key: (Strip, Holds, usize)) -> Option<u32> {
        (key.2 > 0).then(|| self.delay(key))
    }

    fn delay(&mut self, key: (Strip, Holds, usize)) -> u32 {
        let at = self.place(self.delays.len());
        match self.last.delays.get(&key) {
            Some(was) => {
                self.kept.delays.push((*was, at));
                self.delays.push(None);
            }
            None => self.delays.push(Some(Delay::new(key.2))),
        }
        self.now.delays.insert(key, at);
        at.at
    }
}
