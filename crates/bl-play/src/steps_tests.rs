//! The steps, carried out by a stand-in engine: after any run of edits it
//! must hold what building the last song from nothing would. The real engine
//! goes through the same thing in tests/cpp/KeepsPlaying.cpp.

use super::*;
use crate::lanes::Played;
use crate::song::{blank_settings, RowClips};
use crate::take::during_take;
use crate::tree::MAX_BUSSES;
use bl_dsp::StripGains;
use bl_model::{ClickMode, FadeShape, NodeId, TempoMap};
use proptest::prelude::*;

// ---- the stand-in ------------------------------------------------------------

type Id = usize;

/// Its object, kind, values, its MIDI FX's values, and its lanes.
type Instrument = (Id, String, Vec<f32>, Vec<Vec<f32>>, String);

/// The lanes of a plugin, in full.
fn insert_lanes(song: &EngineSong, row: i32, slot: usize) -> String {
    let l = song.lanes_of(row);
    let (own, blend) = (l.insert(slot), l.blend(slot));
    format!("{own:?} {:?} {blend:?}", l.hosted(Some(slot)))
}
fn instrument_lanes(song: &EngineSong, row: i32) -> String {
    let l = song.lanes_of(row);
    format!(
        "{:?} {:?} {:?}",
        l.instrument(),
        l.midi_fx(),
        l.hosted(None)
    )
}

/// A send: its bus, level, tap, and what rides it.
#[derive(Clone, Debug, PartialEq)]
struct Sent(i32, f64, bool, Option<StripGains>, bool);

fn sent(song: &EngineSong, row: usize, k: usize) -> Sent {
    let x = &song.nodes[row].sends[k];
    let rides = song.rides(row, k).then(|| song.send_gains(row, k));
    Sent(song.busses[row][k], x.level_db, x.pre, rides, x.on)
}

#[derive(Clone, Debug, PartialEq)]
struct Plug {
    made: Id,
    kind: String,
    values: Vec<f32>,
    matching: (bool, bool, f32),
    /// Whether there's a tap before it and a trim after it.
    pair: bool,
    key: Option<Id>,
    lanes: String,
}

#[derive(Clone, Debug, Default)]
struct Track {
    made: Id,
    parent: Option<Id>,
    kind: Option<NodeKind>,
    name: String,
    fader: StripGains,
    switches: bool,
    returns: i32,
    meter_pre: bool,
    mono: bool,
    sends: Vec<Sent>,
    plugs: Vec<Plug>,
    instrument: Option<Instrument>,
    output: Option<Id>,
    clips: Vec<(Id, EngineClip)>,
}

#[derive(Clone, Default)]
struct Engine {
    song: Option<EngineSong>,
    /// In order; children anywhere after nothing in particular.
    tracks: Vec<Track>,
    /// Each row's track.
    rows: Vec<Id>,
    master: Vec<Plug>,
    master_set: (StripGains, bool, Option<ClickMode>, f64, u32, Vec<bool>),
    cycle: (i64, i64),
    tempo: Option<Arc<TempoMap>>,
    next: Id,
    fulls: usize,
}

impl Engine {
    fn id(&mut self) -> Id {
        self.next += 1;
        self.next
    }
    fn track(&mut self, id: Id) -> &mut Track {
        self.tracks
            .iter_mut()
            .find(|t| t.made == id)
            .expect("a step named a track that isn't there")
    }

    fn put(&mut self, t: Track, after: Option<Id>) {
        let at = match after {
            Some(a) => {
                let k = self.tracks.iter().position(|x| x.made == a);
                let k = k.expect("placed after a track that isn't there");
                assert_eq!(self.tracks[k].parent, t.parent, "siblings");
                k + 1
            }
            None => 0,
        };
        self.tracks.insert(at, t);
    }

    fn apply(&mut self, new: &EngineSong) -> Plan {
        let old = self.song.take().unwrap_or_else(EngineSong::blank);
        let plan = plan(&old, new);
        if plan.full {
            self.tracks.clear();
            self.rows.clear();
            self.master.clear();
            self.fulls += 1;
        }
        let was = std::mem::take(&mut self.rows);
        for s in plan.steps.iter().filter(|s| s.what == StepKind::Remove) {
            let mut gone = vec![was[s.row as usize]];
            while let Some(id) = gone.pop() {
                let n = self.tracks.len();
                self.tracks.retain(|t| t.made != id);
                assert_eq!(self.tracks.len(), n - 1, "removed twice");
                gone.extend(
                    self.tracks
                        .iter()
                        .filter(|t| t.parent == Some(id))
                        .map(|t| t.made),
                );
            }
        }
        self.rows = plan
            .from
            .iter()
            .map(|&o| usize::try_from(o).map_or(0, |o| was[o]))
            .collect();
        for s in &plan.steps {
            self.step(new, s);
        }
        self.song = Some(new.clone());
        plan
    }

    fn step(&mut self, new: &EngineSong, s: &Step) {
        let row = s.row.max(0) as usize;
        let slot = s.slot.max(0) as usize;
        let at = |e: &Engine, r: i32| usize::try_from(r).ok().map(|r| e.rows[r]);
        let n = || &new.nodes[row];
        let switches = |n: &EngineNode| n.mute || !n.active || n.silenced;
        let make = |id: Id, k: usize, i: &EnginePlugin| Plug {
            made: id,
            kind: i.kind.clone(),
            values: i.values.clone(),
            matching: (i.gain_match, i.delta, i.mix),
            pair: new.wraps(s.row, k),
            key: None,
            lanes: insert_lanes(new, s.row, k),
        };
        if s.row == MASTER {
            let set = &new.settings;
            match s.what {
                StepKind::Tempo => self.tempo = Some(new.tempo.clone()),
                StepKind::Click => self.master_set.2 = Some(set.click),
                StepKind::ClickLevel => self.master_set.3 = set.click_level_db,
                StepKind::CountIn => self.master_set.4 = set.count_in_bars,
                StepKind::Cycle => self.cycle = (set.cycle_from, set.cycle_to),
                StepKind::Fader => self.master_set.0 = new.gains(MASTER),
                StepKind::PluginsOn => {}
                StepKind::Insert => {
                    let i = &set.master_inserts[slot];
                    let was = self.master[slot].clone();
                    let now = Plug {
                        pair: was.pair,
                        ..make(was.made, slot, i)
                    };
                    assert!(now.pair || !new.wraps(MASTER, slot));
                    assert_eq!(s.lanes, was.lanes != now.lanes, "says when lanes changed");
                    self.master[slot] = now;
                }
                StepKind::Chain => {
                    self.master_set.1 = set.master_mono;
                    let was = std::mem::take(&mut self.master);
                    for (at, (k, i)) in s.keep.iter().zip(&set.master_inserts).enumerate() {
                        let p = match usize::try_from(*k) {
                            Ok(k) => Plug {
                                pair: new.wraps(MASTER, at),
                                ..was[k].clone()
                            },
                            Err(_) => make(self.id(), at, i),
                        };
                        self.master.push(p);
                    }
                }
                w => panic!("{w:?} on the master"),
            }
            return;
        }
        match s.what {
            StepKind::Remove => {}
            StepKind::Add => {
                let t = Track {
                    made: self.id(),
                    parent: at(self, s.other),
                    kind: Some(n().kind),
                    name: n().name.clone(),
                    fader: new.gains(s.row),
                    switches: switches(n()),
                    returns: -1,
                    ..Default::default()
                };
                assert!(t.parent != Some(0), "in a track that isn't made yet");
                self.rows[row] = t.made;
                self.put(t, at(self, s.after));
            }
            StepKind::Move => {
                let id = self.rows[row];
                let k = self.tracks.iter().position(|t| t.made == id).unwrap();
                let t = self.tracks.remove(k);
                assert_eq!(
                    t.parent,
                    at(self, s.other),
                    "a kept track stays in its folder"
                );
                self.put(t, at(self, s.after));
            }
            _ => {
                let id = self.rows[row];
                assert!(id != 0, "{s:?} on a track that isn't made");
                let other = at(self, s.other);
                let mut t = self.track(id).clone();
                match s.what {
                    StepKind::Name => t.name = n().name.clone(),
                    StepKind::Fader => t.fader = new.gains(s.row),
                    StepKind::Switches => t.switches = switches(n()),
                    StepKind::Output => t.output = other,
                    StepKind::Key => t.plugs[slot].key = other,
                    StepKind::Insert => {
                        let Plug {
                            made, key, pair, ..
                        } = t.plugs[slot];
                        assert!(pair || !new.wraps(s.row, slot), "there's a pair");
                        let now = Plug {
                            key,
                            pair,
                            ..make(made, slot, &inserts_of(n())[slot])
                        };
                        let moved = t.plugs[slot].lanes != now.lanes;
                        assert_eq!(s.lanes, moved, "says when lanes changed");
                        t.plugs[slot] = now;
                    }
                    StepKind::Send => {
                        let now = sent(new, row, slot);
                        assert_eq!(t.sends[slot].2, now.2);
                        assert_eq!(t.sends[slot].3.is_some(), now.3.is_some());
                        t.sends[slot] = now;
                    }
                    StepKind::Instrument => {
                        let i = t.instrument.as_mut().unwrap();
                        i.2 = n().instrument[0].values.clone();
                        i.3 = playing_fx(n()).iter().map(|f| f.values.clone()).collect();
                        let now = instrument_lanes(new, s.row);
                        // MIDI FX may be kept beside an instrument made just now.
                        assert!(s.lanes || i.4 == now, "says when lanes changed");
                        i.4 = now;
                    }
                    StepKind::Chain => {
                        let was = std::mem::take(&mut t.plugs);
                        for (at, (k, i)) in s.keep.iter().zip(inserts_of(n())).enumerate() {
                            let p = match usize::try_from(*k) {
                                Ok(k) => Plug {
                                    pair: new.wraps(s.row, at),
                                    ..was[k].clone()
                                },
                                Err(_) => make(self.id(), at, i),
                            };
                            t.plugs.push(p);
                        }
                        assert_eq!(s.keep.len(), inserts_of(n()).len());
                        let was = std::mem::take(&mut t.sends);
                        for (k, kept) in s.keep_sends.iter().enumerate() {
                            let now = sent(new, row, k);
                            t.sends.push(match usize::try_from(*kept) {
                                // What rides it is put in or taken out here.
                                Ok(o) if was[o].3.is_some() == now.3.is_some() => was[o].clone(),
                                Ok(o) => Sent(was[o].0, was[o].1, was[o].2, now.3, was[o].4),
                                Err(_) => now,
                            });
                        }
                        t.returns = new.returns[row];
                        t.meter_pre = n().active && n().meter_pre;
                        t.mono = n().active && n().mono;
                        let old = t.instrument.take();
                        t.instrument = instrument_of(n()).map(|i| {
                            let fx = || playing_fx(n()).iter().map(|f| f.values.clone()).collect();
                            match old {
                                Some(o) if s.keep_instrument && s.keep_midi_fx => o,
                                Some(o) if s.keep_instrument => (o.0, o.1, o.2, fx(), o.4),
                                _ => {
                                    let lanes = instrument_lanes(new, s.row);
                                    (self.id(), i.kind.clone(), i.values.clone(), fx(), lanes)
                                }
                            }
                        });
                    }
                    StepKind::Clips => {
                        let was = std::mem::take(&mut t.clips);
                        assert_eq!(s.clips.len(), new.clips_of(row).len());
                        let mut used = vec![false; was.len()];
                        for (c, want) in s.clips.iter().zip(new.clips_of(row)) {
                            let Ok(o) = usize::try_from(c.from) else {
                                t.clips.push((self.id(), want.clone()));
                                continue;
                            };
                            assert!(!std::mem::replace(&mut used[o], true), "used twice");
                            let (made, mut have) = was[o].clone();
                            // The notes as the engine would: some out, some in.
                            let (a, out) = (c.notes_at as usize, c.notes_out as usize);
                            let new_notes = want.notes[a..a + c.notes_in as usize].to_vec();
                            have.notes.splice(a..a + out, new_notes);
                            assert_eq!(c.same, same_clip(&was[o].1, want));
                            let (placed, line, _) = clip_changes(&was[o].1, want);
                            assert_eq!((c.placed, c.line), (placed, line));
                            assert_eq!(c.file, was[o].1.asset != want.asset);
                            if !c.same {
                                let notes = std::mem::take(&mut have.notes);
                                have = EngineClip {
                                    notes,
                                    ..want.clone()
                                };
                            }
                            t.clips.push((made, have));
                        }
                    }
                    w => panic!("{w:?} on a track"),
                }
                *self.track(id) = t;
            }
        }
    }

    /// What it holds, without which object is which.
    fn describe(&self) -> String {
        let name = |id: Option<Id>| {
            id.map(|id| {
                let t = self.tracks.iter().find(|t| t.made == id);
                t.map_or("GONE".into(), |t| t.name.clone())
            })
        };
        let mut out = format!("{:?} {:?} {:?}\n", self.master_set, self.cycle, self.tempo);
        for p in &self.master {
            let lanes = &p.lanes;
            out += &format!(
                "master {} {:?} {:?} {lanes}\n",
                p.kind, p.values, p.matching
            );
        }
        fn go(
            e: &Engine,
            parent: Option<Id>,
            depth: usize,
            out: &mut String,
            name: &dyn Fn(Option<Id>) -> Option<String>,
        ) {
            for t in e.tracks.iter().filter(|t| t.parent == parent) {
                *out += &format!(
                    "{depth} {:?} {} {:?} {:?} ret {} pre {} mono {} {:?} -> {:?} {:?}\n",
                    t.kind,
                    t.name,
                    t.fader,
                    t.switches,
                    t.returns,
                    t.meter_pre,
                    t.mono,
                    t.sends,
                    name(t.output),
                    t.instrument.as_ref().map(|i| (&i.1, &i.2, &i.3, &i.4)),
                );
                for p in &t.plugs {
                    let key = name(p.key);
                    let (kind, lanes) = (&p.kind, &p.lanes);
                    *out += &format!("  {kind} {:?} {:?} {key:?} {lanes}\n", p.values, p.matching);
                }
                let mut clips: Vec<String> =
                    t.clips.iter().map(|c| format!("  {:?}\n", c.1)).collect();
                clips.sort();
                *out += &clips.concat();
                go(e, Some(t.made), depth + 1, out, name);
            }
        }
        go(self, None, 0, &mut out, &name);
        out
    }
}

fn scratch(song: &EngineSong) -> String {
    let mut e = Engine::default();
    e.apply(song);
    e.describe()
}

// ---- songs -------------------------------------------------------------------

/// A song in memory, edited as a musician does.
struct Song {
    p: bl_model::Project,
    log: bl_commands::CommandLog,
}

impl Song {
    fn run_command(&mut self, line: &str, now_ms: i64) -> Result<(), String> {
        let ctx = bl_commands::Context { now_ms };
        let ran = self.log.run(&mut self.p, line, &ctx);
        ran.map(drop).map_err(|e| e.to_string())
    }
    fn engine_song(&self, last: &EngineSong) -> EngineSong {
        let (s, inserts) = (self.p.snapshot(), self.p.master_inserts());
        let cycle = bl_commands::playable_cycle(&s, 0).unwrap_or_default();
        crate::song_from(&s, &inserts, cycle, &Default::default(), last)
    }
}

fn run(p: &mut Song, lines: &[&str]) {
    for l in lines {
        p.run_command(l, 0).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
}

fn song(lines: &[&str]) -> Song {
    let mut p = bl_model::Project::new(None).unwrap();
    bl_commands::start_song(&mut p).unwrap();
    let log = Default::default();
    let mut p = Song { p, log };
    run(&mut p, lines);
    p
}

/// The steps from the song before `lines` to the one after, checked.
fn steps_of(before: &[&str], lines: &[&str]) -> Plan {
    let mut p = song(before);
    let mut e = Engine::default();
    let a = p.engine_song(&EngineSong::blank());
    e.apply(&a);
    run(&mut p, lines);
    let b = p.engine_song(&a);
    let plan = e.apply(&b);
    assert_eq!(e.describe(), scratch(&b));
    plan
}

fn whats(p: &Plan) -> Vec<StepKind> {
    p.steps.iter().map(|s| s.what).collect()
}

const BAND: &[&str] = &[
    "track.add audio A",
    "track.add audio B",
    "clip.add A tone 0s 2s",
    "clip.add A tone 4s 2s",
    "clip.add B tone 0s 2s",
    "insert.add A compressor",
    "insert.add A tone",
    "insert.add B tone",
];

#[test]
fn a_fader_move_is_one_step() {
    let p = steps_of(BAND, &["fader.set A -6"]);
    assert!(!p.full);
    assert_eq!(whats(&p), [StepKind::Fader]);
}

#[test]
fn nothing_changed_is_no_steps() {
    assert_eq!(steps_of(BAND, &[]).steps, []);
}

#[test]
fn a_moved_clip_keeps_the_one_beside_it() {
    let p = steps_of(BAND, &["clip.add A tone 8s 1s"]);
    assert_eq!(whats(&p), [StepKind::Clips]);
    let c = &p.steps[0].clips;
    assert_eq!(c.iter().filter(|c| c.same).count(), 2);
    assert_eq!(c.iter().filter(|c| c.from < 0).count(), 1);
}

#[test]
fn a_new_plugin_keeps_the_others_on_the_strip() {
    let p = steps_of(BAND, &["insert.add A limiter"]);
    let chain = p.steps.iter().find(|s| s.what == StepKind::Chain).unwrap();
    assert_eq!(chain.keep, [0, 1, -1]);
    assert_eq!(
        p.steps.iter().filter(|s| s.row == 1).count(),
        0,
        "B is left alone"
    );
}

#[test]
fn a_send_switched_off_is_a_value_and_says_nothing_whoever_rides_it() {
    let on: Vec<&str> = [BAND, &["track.add aux Verb", "send.set A Verb -6"]].concat();
    assert_eq!(
        whats(&steps_of(&on, &["send.on A Verb off"])),
        [StepKind::Send]
    );
    let ridden: Vec<&str> = [&on[..], &["auto.draw A send:Verb 0s=-inf,1s=0"]].concat();
    assert_eq!(
        whats(&steps_of(&ridden, &["send.on A Verb off"])),
        [StepKind::Send]
    );
    // During a take too.
    let mut p = song(&ridden);
    let a = p.engine_song(&EngineSong::blank());
    assert!(a.send_gains(0, 0).level.is_some());
    run(&mut p, &["send.on A Verb off"]);
    let held = during_take(&a, &p.engine_song(&a), &[a.nodes[1].id]);
    assert_eq!(
        held.send_gains(0, 0),
        StripGains::fixed(f64::NEG_INFINITY, 0.0)
    );
}

#[test]
fn a_blend_only_changes_the_chain_where_it_first_needs_to() {
    // One of Backline's blends by itself.
    let p = steps_of(BAND, &["insert.mix A 1 40"]);
    assert_eq!(whats(&p), [StepKind::Insert]);
    // One it doesn't run needs a tap before it and a trim after it, once.
    let on: Vec<&str> = [BAND, &["insert.add A chorus"]].concat();
    let p = steps_of(&on, &["insert.mix A 3 40"]);
    assert!(whats(&p).contains(&StepKind::Chain));
    let on: Vec<&str> = [&on[..], &["insert.mix A 3 40"]].concat();
    for then in ["insert.mix A 3 41", "insert.mix A 3 100"] {
        assert_eq!(whats(&steps_of(&on, &[then])), [StepKind::Insert], "{then}");
    }
}

#[test]
fn a_blend_that_needs_a_new_chain_waits_for_the_take_to_end() {
    let before: Vec<&str> = [BAND, &["insert.add A chorus"]].concat();
    let mut p = song(&before);
    let a = p.engine_song(&EngineSong::blank());
    let take = |b: &EngineSong| plan(&a, &during_take(&a, b, &[a.nodes[1].id]));
    run(&mut p, &["insert.mix A 3 40"]);
    assert_eq!(take(&p.engine_song(&a)).steps, []);
    run(
        &mut p,
        &["insert.mix A 3 100", "auto.draw A 3.blend 0s=0,1s=100"],
    );
    assert_eq!(take(&p.engine_song(&a)).steps, []);
    run(&mut p, &["insert.mix A 1 40"]);
    let held = during_take(&a, &p.engine_song(&a), &[a.nodes[1].id]);
    assert_eq!(
        held.nodes[0].inserts[0].mix, 40.0,
        "ours only takes a value"
    );
}

#[test]
fn a_new_tempo_or_meter_is_a_step_of_its_own() {
    // The first thing done, then the clips it moved: nothing is made again.
    let p = steps_of(BAND, &["tempo 93"]);
    assert!(!p.full, "{}", p.why);
    assert_eq!(p.steps[0].what, StepKind::Tempo);
    assert!(whats(&p)[1..].iter().all(|w| *w == StepKind::Clips));
    for line in ["tempo.add 9.1 80", "meter.add 5 3/4", "meter 3/4"] {
        let p = steps_of(BAND, &[line]);
        assert!(!p.full && p.steps[0].what == StepKind::Tempo, "{line}");
    }
}

#[test]
fn tempo_steps_are_in_the_engines_beats() {
    let mut p = song(BAND);
    run(
        &mut p,
        &["meter 6/8", "tempo.add 2.1 90", "meter.add 3 3/4"],
    );
    let e = p.engine_song(&EngineSong::blank());
    let near = |v: f64| (v * 1e6).round() / 1e6;
    let t: Vec<_> = e
        .tempo_steps()
        .iter()
        .map(|t| (t.beat, near(t.bpm)))
        .collect();
    // The first is said again where the second starts.
    assert_eq!(t, [(0.0, 120.0), (6.0, 120.0), (6.0, 90.0)]);
    let m: Vec<_> = e
        .meter_steps()
        .iter()
        .map(|m| (m.beat, m.beats, m.unit))
        .collect();
    assert_eq!(m, [(0.0, 6, 8), (12.0, 3, 4)]);
}

#[test]
fn clips_worked_out_once_are_shared() {
    let mut p = song(BAND);
    let a = p.engine_song(&EngineSong::blank());
    run(&mut p, &["fader.set A -3"]);
    let b = p.engine_song(&a);
    assert!(Arc::ptr_eq(&a.clips[0].clips, &b.clips[0].clips));
    run(&mut p, &["clip.add A tone 9s 1s"]);
    let c = p.engine_song(&b);
    assert!(!Arc::ptr_eq(&b.clips[0].clips, &c.clips[0].clips));
    assert!(Arc::ptr_eq(&b.clips[1].clips, &c.clips[1].clips));
}

#[test]
fn a_lane_is_one_step_on_what_it_moves_and_is_worked_out_once() {
    let draw = "auto.draw A fader 0s=-6,1s=0";
    let p = steps_of(BAND, &[draw]);
    assert_eq!(whats(&p), [StepKind::Fader]);
    let p = steps_of(BAND, &["auto.draw A 1.threshold 0s=-30,1s=-10"]);
    assert_eq!(whats(&p), [StepKind::Insert]);
    assert!(p.steps[0].lanes && p.steps[0].slot == 0);
    // A lane that's off, or empty, does nothing; nor does one that waits.
    let off = [draw, "auto.on A fader off"];
    assert_eq!(steps_of(BAND, &off).steps, []);
    assert_eq!(steps_of(BAND, &["auto.add A pan"]).steps, []);

    let mut p = song(BAND);
    run(&mut p, &[draw, "auto.draw B fader 0s=-6,1s=0:stairs"]);
    let a = p.engine_song(&EngineSong::blank());
    let curve = |s: &EngineSong, row| s.gains(row).level.unwrap();
    run(
        &mut p,
        &["insert.remove A 1", "auto.draw A pan 0s=L50,1s=R50"],
    );
    let b = p.engine_song(&a);
    assert!(Arc::ptr_eq(&curve(&a, 0), &curve(&b, 0)));
    // A new tempo leaves lanes in seconds alone only where time is.
    run(&mut p, &["tempo 77"]);
    let c = p.engine_song(&b);
    let s = plan(&b, &c);
    assert!(!s.full && s.steps[0].what == StepKind::Tempo, "{}", s.why);
    let faders = s.steps.iter().filter(|s| s.what == StepKind::Fader);
    assert_eq!(faders.count(), 2, "both lanes moved with the bars");
}

#[test]
fn a_mute_lane_takes_the_switchs_place() {
    let mut p = song(BAND);
    run(&mut p, &["mute A on", "auto.draw A mute 0s=on,1s=off"]);
    let a = p.engine_song(&EngineSong::blank());
    assert!(!a.nodes[0].mute && a.gains(0).mute.is_some());
    run(&mut p, &["auto.on A mute off"]);
    let b = p.engine_song(&a);
    assert!(b.nodes[0].mute && b.gains(0).mute.is_none());
    let s = plan(&a, &b);
    assert_eq!(whats(&s), [StepKind::Fader, StepKind::Switches]);
}

#[test]
fn a_ridden_send_is_put_in_the_chain_once() {
    let before: Vec<&str> = [BAND, &["track.add aux Verb", "send.set A Verb -6"]].concat();
    let p = steps_of(&before, &["auto.draw A send:Verb 0s=-inf,1s=0"]);
    let chain = p.steps.iter().find(|s| s.what == StepKind::Chain).unwrap();
    assert_eq!(
        (chain.keep_sends.as_slice(), chain.keep.as_slice()),
        (&[0][..], &[0, 1][..])
    );
    let drawn = [&before[..], &["auto.draw A send:Verb 0s=-inf,1s=0"]].concat();
    let p = steps_of(&drawn, &["auto.draw A send:Verb 0.5s=-3"]);
    assert_eq!(whats(&p), [StepKind::Send]);
    // While recording, what would change the chain waits.
    let mut p = song(&before);
    let a = p.engine_song(&EngineSong::blank());
    run(&mut p, &["auto.draw A send:Verb 0s=-inf,1s=0"]);
    let held = during_take(&a, &p.engine_song(&a), &[a.nodes[1].id]);
    assert_eq!(plan(&a, &held).steps, []);
    run(
        &mut p,
        &["auto.remove A send:Verb", "auto.draw A fader 0s=-6"],
    );
    let held = during_take(&a, &p.engine_song(&a), &[a.nodes[1].id]);
    assert_eq!(whats(&plan(&a, &held)), [StepKind::Fader]);
}

/// Found by the nightly: with the same bus number and level, the engine went on
/// writing what hands did to the send of the track it went to before.
#[test]
fn a_send_to_another_track_on_the_same_bus_is_told_to_the_engine() {
    let add = ["track.add aux Verb", "track.add aux Room"];
    let before: Vec<&str> = [BAND, &add, &["send.set A Verb -6"]].concat();
    let p = steps_of(&before, &["send.remove A Verb", "send.set A Room -6"]);
    assert!(whats(&p).contains(&StepKind::Send), "{:?}", whats(&p));
}

/// Found by the nightly: the side of the fader was only looked at for a send
/// that goes somewhere.
#[test]
fn during_a_take_a_send_to_nowhere_keeps_its_side_of_the_fader() {
    let mut p = song(BAND);
    run(&mut p, &["track.add aux Verb", "send.set A Verb -6 --pre"]);
    let nowhere = |s: EngineSong, pre: bool| {
        let mut nodes = s.nodes.clone();
        (nodes[0].sends[0].to, nodes[0].sends[0].pre) = (99, pre);
        let lanes = (s.lanes.clone(), s.master_lanes.clone());
        EngineSong::build(
            s.settings.clone(),
            s.rate,
            s.tempo.clone(),
            nodes,
            s.clips.clone(),
            lanes,
        )
    };
    let a = nowhere(p.engine_song(&EngineSong::blank()), true);
    run(&mut p, &["auto.draw A mute 0s=on"]);
    let b = nowhere(p.engine_song(&EngineSong::blank()), false);
    let held = during_take(&a, &b, &[]);
    assert_eq!(plan(&a, &held).steps, []);
}

#[test]
fn during_a_take_only_what_is_safe_goes_in() {
    let mut p = song(BAND);
    let a = p.engine_song(&EngineSong::blank());
    let recording = [a.nodes[0].id];
    let take = |p: &Song| during_take(&a, &p.engine_song(&a), &recording);

    run(&mut p, &["fader.set A -6", "clip.add B tone 8s 1s"]);
    let s = plan(&a, &take(&p));
    assert_eq!(whats(&s), [StepKind::Fader, StepKind::Clips]);
    assert_eq!(s.steps[1].row, 1);
    let wanted = p.engine_song(&a);
    assert_eq!(plan(&take(&p), &wanted).steps, [], "nothing is left over");

    run(
        &mut p,
        &[
            "clip.add A tone 8s 1s", // the track being recorded
            "insert.add B limiter",
            "track.add audio C",
            "tempo 90",
        ],
    );
    let s = plan(&a, &take(&p));
    assert!(!s.full);
    assert_eq!(
        whats(&s),
        [StepKind::Fader],
        "clips wait too: the tempo moved them"
    );
    let left = plan(&take(&p), &p.engine_song(&a));
    assert!(whats(&left).contains(&StepKind::Tempo) && whats(&left).contains(&StepKind::Add));
}

#[test]
fn a_deleted_track_waits_for_the_take_even_when_its_the_one_recorded() {
    let mut p = song(BAND);
    let a = p.engine_song(&EngineSong::blank());
    let recording = [a.nodes[0].id];
    run(&mut p, &["track.delete A"]);
    let s = plan(&a, &during_take(&a, &p.engine_song(&a), &recording));
    assert_eq!(s.steps, []);
}

#[test]
fn a_folder_in_a_stack_is_passed_over_and_its_mute_isnt() {
    let mut p = song(&[
        "track.add stack Band",
        "track.add folder Amps",
        "track.add stack Gtrs",
        "track.add audio Lead",
        "track.move Lead --in Gtrs",
        "track.move Gtrs --in Amps",
        "track.move Amps --in Band",
    ]);
    let row = |s: &EngineSong, name: &str| s.nodes.iter().position(|n| n.name == name).unwrap();
    let s = p.engine_song(&EngineSong::blank());
    let parent = |name| s.parents[row(&s, name)];
    assert_eq!(parent("Gtrs"), row(&s, "Band") as i32);
    assert_eq!(parent("Amps"), row(&s, "Band") as i32);
    assert_eq!(parent("Lead"), row(&s, "Gtrs") as i32);
    assert!(s.nodes.iter().all(|n| !n.silenced));
    run(&mut p, &["mute Amps"]);
    let m = p.engine_song(&s);
    assert!(m.nodes[row(&m, "Gtrs")].silenced);
    assert!(!m.nodes[row(&m, "Band")].silenced);
    let mut e = Engine::default();
    e.apply(&s);
    e.apply(&m);
    assert_eq!(e.describe(), scratch(&m));
    // Its inserts aren't played. With a send it sums, and holds what's in it.
    run(&mut p, &["insert.add Amps eq"]);
    let i = p.engine_song(&m);
    assert_eq!(i.parents[row(&i, "Gtrs")], row(&i, "Band") as i32);
    run(&mut p, &["track.add aux Room", "send.set Amps Room -6"]);
    let i = p.engine_song(&m);
    assert_eq!(i.parents[row(&i, "Gtrs")], row(&i, "Amps") as i32);
    e.apply(&i);
    assert_eq!(e.describe(), scratch(&i));
}

#[test]
fn routes_that_loop_or_lead_nowhere_still_build() {
    let base = song(&[
        "track.add audio A",
        "track.add audio B",
        "track.add audio C",
    ]);
    let s = base.engine_song(&EngineSong::blank());
    let mut nodes = s.nodes.clone();
    for (i, n) in nodes.iter_mut().enumerate() {
        n.kind = NodeKind::SummingStack;
        n.output = ((i + 1) % 3) as i32;
        n.sends = vec![EngineSend {
            to: if i == 0 { 99 } else { i32::MIN },
            level_db: 0.0,
            pre: false,
            on: true,
        }];
    }
    nodes[1].parent = 77;
    let mut bad = EngineSong::build(
        s.settings.clone(),
        s.rate,
        s.tempo.clone(),
        nodes,
        s.clips.clone(),
        Default::default(),
    );
    bad.hands = s.hands.clone(); // still the same song's
    assert_eq!(bad.order.len(), 3, "every track is somewhere");
    let mut e = Engine::default();
    e.apply(&s);
    e.apply(&bad);
    assert_eq!(e.describe(), scratch(&bad));
}

#[test]
fn more_busses_than_the_engine_has_leaves_the_last_ones_out() {
    let base = song(&["track.add audio A"]);
    let s = base.engine_song(&EngineSong::blank());
    let mut nodes = vec![s.nodes[0].clone()];
    for k in 0..40 {
        let mut n = s.nodes[0].clone();
        n.id = id(100 + k);
        n.kind = NodeKind::AuxTrack;
        nodes.push(n);
    }
    nodes[0].sends = (1..=40)
        .map(|to| EngineSend {
            to,
            level_db: 0.0,
            pre: false,
            on: true,
        })
        .collect();
    let clips = vec![s.clips[0].clone(); 41];
    let many = EngineSong::build(
        s.settings.clone(),
        s.rate,
        s.tempo.clone(),
        nodes,
        clips,
        Default::default(),
    );
    assert_eq!(
        many.busses[0].iter().filter(|&&b| b >= 0).count(),
        MAX_BUSSES
    );
    assert_eq!(many.busses[0][39], -1);
}

// ---- any run of edits --------------------------------------------------------

fn id(counter: i32) -> NodeId {
    NodeId { peer: 1, counter }
}

/// Any song at all, valid or not: rows are drawn from a small pool of ids so
/// runs of them share tracks, plugins and clips.
fn any_song() -> impl Strategy<Value = EngineSong> {
    let mix = prop::sample::select(vec![100.0, 100.0, 50.0, 0.0]);
    let insert = (
        0..5u8,
        0..3u8,
        0..2u8,
        any::<[bool; 3]>(),
        0..8u8,
        (0..2u8, prop::sample::select(vec!["", "", "s1", "s2"])),
        mix,
    )
        .prop_map(
            |(uid, kind, value, [bypass, gain_match, delta], key, (mods, state), mix)| {
                EnginePlugin {
                    kind: format!("k{kind}"),
                    bypass,
                    values: vec![value as f32],
                    run_by: [RunBy::Backline, RunBy::Engine, RunBy::Installed][usize::from(kind)],
                    gain_match,
                    delta,
                    mix,
                    state: state.into(),
                    sidechain: Some(id(key.into())),
                    uid: if uid == 0 {
                        String::new()
                    } else {
                        format!("u{uid}")
                    },
                    modulators: (0..mods)
                        .map(|_| EngineModulator {
                            kind: "lfo".into(),
                            values: vec![value as f32],
                            targets: vec![0],
                            depths: vec![0.5],
                        })
                        .collect(),
                }
            },
        );
    let note = (0..3u8, 0..4u8).prop_map(|(p, s)| EngineNote {
        pitch: 60 + p,
        velocity: 100,
        start_beats: s as f64,
        length_beats: 1.0,
    });
    let clip = (
        // Recordings, and copies of one: good, and a quick piece.
        prop::sample::select(vec!["a0", "a1", "a0@x", "a0@y", "a0@y~9"]),
        0..4i64,
        1..3i64,
        0..2u8,
        prop::collection::vec(note, 0..5),
    )
        .prop_map(|(asset, start, length, gain, notes)| EngineClip {
            asset: asset.into(),
            start,
            length,
            offset: 0,
            loop_start: 0,
            loop_length: 0,
            gain_db: gain as f64,
            fade_in: 0,
            fade_in_shape: FadeShape::Linear,
            fade_out: 0,
            fade_out_shape: FadeShape::Linear,
            notes,
            gain_line: Vec::new(),
            gain_line_step: 64,
            gain_line_origin: 0,
            fade_in_part: dress::WHOLE,
            fade_out_part: dress::WHOLE,
        });
    // Lanes on anything, there or not.
    let lane = (0..10u8, 0..3usize, 0..3u8).prop_map(|(what, n, points)| {
        let place = match what {
            0 => Place::Fader,
            1 => Place::Pan,
            2 => Place::Mute,
            3 => Place::Send(n),
            4 => Place::Insert(n, 0),
            5 => Place::Hosted(n, "v".into()),
            6 => Place::Instrument(0),
            7 => Place::HostedInstrument("v".into()),
            8 => Place::Blend(n),
            _ => Place::MidiFx(n, 0),
        };
        Played::of(place, points)
    });
    let lanes = prop::collection::vec(lane, 0..4).prop_map(|l| {
        let mut seen = Vec::new();
        l.into_iter()
            .filter(|p| {
                !seen.contains(&p.place) && {
                    seen.push(p.place.clone());
                    true
                }
            })
            .collect::<Vec<_>>()
    });
    let row = (
        (0..8u8, 0..5usize, any::<[bool; 6]>(), 0..3u8),
        (-1..8i32, -1..8i32),
        prop::collection::vec((-1..9i32, 0..4u8, any::<bool>()), 0..3),
        prop::collection::vec(insert.clone(), 0..4),
        prop::collection::vec(insert.clone(), 0..2),
        prop::collection::vec(insert.clone(), 0..3),
        prop::collection::vec(clip, 0..5),
        lanes.clone(),
    )
        .prop_map(
            |(
                (n, kind, b, fader),
                (parent, output),
                sends,
                inserts,
                instrument,
                midi_fx,
                clips,
                lanes,
            )| {
                let node = EngineNode {
                    id: id(n.into()),
                    kind: [
                        NodeKind::AudioTrack,
                        NodeKind::SummingStack,
                        NodeKind::FolderStack,
                        NodeKind::AuxTrack,
                        NodeKind::InstrumentTrack,
                    ][kind],
                    name: format!("n{n}"),
                    depth: 0,
                    parent,
                    fader_db: fader as f64,
                    pan: 0.0,
                    mute: b[0] && !lanes.iter().any(|l| l.place == Place::Mute),
                    solo: b[1],
                    silenced: b[1],
                    armed: b[2],
                    mono: b[3],
                    meter_pre: b[4],
                    active: b[5] || n % 2 == 0,
                    output,
                    sends: sends
                        .into_iter()
                        .map(|(to, l, pre)| EngineSend {
                            to,
                            level_db: (l % 2) as f64,
                            pre,
                            on: l < 2,
                        })
                        .collect(),
                    inserts,
                    instrument,
                    midi_fx,
                };
                (node, (RowClips::new(None, (clips, Vec::new())), lanes))
            },
        );
    (
        prop::collection::vec(row, 0..8),
        (0..2u8, any::<bool>(), 0..20u8, 0..2u8),
        prop::collection::vec(insert, 0..3),
        lanes,
    )
        .prop_map(
            |(mut rows, (fader, click, tempo, alternate), master_inserts, master)| {
                let mut seen = std::collections::HashSet::new();
                rows.retain(|r| seen.insert(r.0.id));
                let (nodes, rest): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
                let (clips, played): (Vec<_>, Vec<_>) = rest.into_iter().unzip();
                let settings = EngineSettings {
                    click: if click {
                        ClickMode::Recording
                    } else {
                        ClickMode::Off
                    },
                    master_mono: click,
                    master_fader_db: fader as f64,
                    master_inserts,
                    cycle_to: i64::from(tempo % 3) * 48_000,
                    ..blank_settings()
                };
                let bpm = if tempo == 0 { 90.0 } else { 120.0 };
                let map = Arc::new(TempoMap::steady(bpm, Default::default(), 48_000));
                let ready = |l| RowLanes::new(l, &map, None);
                let lanes = (played.into_iter().map(ready).collect(), ready(master));
                let mut s = EngineSong::build(settings, 48000, map.clone(), nodes, clips, lanes);
                s.set_alternate(["", "b"][usize::from(alternate)]);
                s
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    #[test]
    fn the_steps_always_end_where_building_from_nothing_does(
        songs in prop::collection::vec(any_song(), 1..6),
    ) {
        let mut e = Engine::default();
        for s in &songs {
            e.apply(s);
            prop_assert_eq!(e.describe(), scratch(s));
            // And once there, there's nothing more to do.
            prop_assert_eq!(plan(s, s).steps, vec![]);
        }
    }

    /// An installed plugin whose settings the other Alternate doesn't name
    /// is made anew there: what it was set to is this one's.
    #[test]
    fn no_installed_plugin_takes_its_settings_to_another_alternate(
        a in any_song(), b in any_song(),
    ) {
        let crossed = a.alternate != b.alternate;
        for s in plan(&a, &b).steps.iter().filter(|s| s.what == StepKind::Chain) {
            let row = usize::try_from(s.row).ok();
            let ins = row.map_or(&b.settings.master_inserts, |r| &b.nodes[r].inserts);
            for (i, keep) in ins.iter().zip(&s.keep) {
                let named = i.run_by != RunBy::Installed || !i.state.is_empty();
                prop_assert!(!crossed || named || *keep < 0, "{i:?}");
            }
            if let Some(i) = row.and_then(|r| instrument_of(&b.nodes[r])) {
                let named = i.run_by != RunBy::Installed || !i.state.is_empty();
                prop_assert!(!crossed || named || !s.keep_instrument, "{i:?}");
            }
        }
    }

    #[test]
    fn during_a_take_nothing_is_made_moved_or_taken_away(
        a in any_song(), b in any_song(), recorded in 0..8u8,
    ) {
        let id = id(recorded.into());
        let held = during_take(&a, &b, std::slice::from_ref(&id));
        let p = plan(&a, &held);
        prop_assert!(!p.full);
        for s in &p.steps {
            prop_assert!(!matches!(
                s.what,
                StepKind::Remove | StepKind::Add | StepKind::Move | StepKind::Chain
                    | StepKind::Output | StepKind::Key | StepKind::ClickLevel
            ), "{:?}", s);
            if s.what == StepKind::Clips {
                prop_assert!(a.nodes[s.row as usize].id != id);
            }
        }
        // Then the take ends, and everything arrives.
        let mut e = Engine::default();
        e.apply(&a);
        e.apply(&held);
        e.apply(&b);
        prop_assert_eq!(e.describe(), scratch(&b));
    }
}

/// Found by the long run of M6's close (seed 26299): with a tempo map a MIDI
/// clip counts from its own start, whether or not it has notes yet.
#[test]
fn an_empty_midi_clip_that_was_cut_is_placed_anew_by_a_meter_change() {
    let cut = [
        "track.add instrument Pad",
        "clip.new Pad 8.25s 5.25s",
        "clip.split Pad#1 9.75s",
    ];
    for change in ["meter.add 3 7/8", "tempo.add 3.1 90", "tempo 100"] {
        let mut p = song(&cut);
        let was = p.engine_song(&EngineSong::blank());
        run(&mut p, &[change]);
        let places = |s: &EngineSong| -> Vec<_> {
            let all = s.clips_of(0).iter();
            all.map(|c| (c.start, c.length, c.offset)).collect()
        };
        let anew = p.engine_song(&EngineSong::blank());
        assert_eq!(places(&p.engine_song(&was)), places(&anew), "{change}");
    }
}
