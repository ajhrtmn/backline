//! The steps, carried out by a stand-in engine: after any run of edits it
//! must hold what building the last song from nothing would. The real engine
//! goes through the same thing in tests/cpp/KeepsPlaying.cpp.

use super::*;
use proptest::prelude::*;

// ---- the stand-in ------------------------------------------------------------

type Id = usize;

/// Its object, kind, values, and its MIDI FX's values.
type Instrument = (Id, String, Vec<f32>, Vec<Vec<f32>>);

#[derive(Clone, Debug, PartialEq)]
struct Plug {
    made: Id,
    kind: String,
    values: Vec<f32>,
    matching: (bool, bool),
    key: Option<Id>,
}

#[derive(Clone, Debug, Default)]
struct Track {
    made: Id,
    parent: Option<Id>,
    kind: String,
    name: String,
    fader: (f64, f64),
    switches: (bool, bool),
    returns: i32,
    meter_pre: bool,
    mono: bool,
    sends: Vec<(i32, f64, bool)>,
    plugs: Vec<Plug>,
    instrument: Option<Instrument>,
    output: Option<Id>,
    clips: Vec<(Id, BridgeClip)>,
}

#[derive(Clone, Default)]
struct Engine {
    song: Option<EngineSong>,
    /// In order; children anywhere after nothing in particular.
    tracks: Vec<Track>,
    /// Each row's track.
    rows: Vec<Id>,
    master: Vec<Plug>,
    master_set: (f64, bool, u32, f64, u32, Vec<bool>),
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

    fn apply(&mut self, new: &EngineSong) -> BridgePlan {
        let old = self.song.take().unwrap_or_else(|| *engine_song_blank());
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

    fn step(&mut self, new: &EngineSong, s: &BridgeStep) {
        let row = s.row.max(0) as usize;
        let slot = s.slot.max(0) as usize;
        let at = |e: &Engine, r: i32| usize::try_from(r).ok().map(|r| e.rows[r]);
        let n = || &new.nodes[row];
        let fader = |n: &BridgeNode| {
            if n.active {
                (n.fader_db, n.pan)
            } else {
                (0.0, 0.0)
            }
        };
        let switches = |n: &BridgeNode| (n.mute || !n.active, n.solo && n.active);
        let make = |id: Id, i: &BridgeInsert| Plug {
            made: id,
            kind: i.kind.clone(),
            values: i.values.clone(),
            matching: (i.gain_match, i.delta),
            key: None,
        };
        if s.row == MASTER {
            let set = &new.settings;
            match s.what {
                StepKind::Tempo => self.tempo = Some(new.tempo.clone()),
                StepKind::Click => self.master_set.2 = set.click,
                StepKind::ClickLevel => self.master_set.3 = set.click_level_db,
                StepKind::CountIn => self.master_set.4 = set.count_in_bars,
                StepKind::Cycle => self.cycle = (set.cycle_from, set.cycle_to),
                StepKind::Fader => self.master_set.0 = set.master_fader_db,
                StepKind::PluginsOn => {}
                StepKind::Insert => {
                    let i = &set.master_inserts[slot];
                    self.master[slot] = make(self.master[slot].made, i);
                }
                StepKind::Chain => {
                    self.master_set.1 = set.master_mono;
                    let was = std::mem::take(&mut self.master);
                    for (k, i) in s.keep.iter().zip(&set.master_inserts) {
                        let p = match usize::try_from(*k) {
                            Ok(k) => was[k].clone(),
                            Err(_) => make(self.id(), i),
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
                    kind: n().kind.clone(),
                    name: n().name.clone(),
                    fader: fader(n()),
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
                    StepKind::Fader => t.fader = fader(n()),
                    StepKind::Switches => t.switches = switches(n()),
                    StepKind::Output => t.output = other,
                    StepKind::Key => t.plugs[slot].key = other,
                    StepKind::Insert => {
                        let (made, key) = (t.plugs[slot].made, t.plugs[slot].key);
                        t.plugs[slot] = Plug {
                            key,
                            ..make(made, &inserts_of(n())[slot])
                        };
                    }
                    StepKind::Send => {
                        let x = &n().sends[slot];
                        assert_eq!(t.sends[slot].2, x.pre);
                        t.sends[slot] = (new.busses[row][slot], x.level_db, x.pre);
                    }
                    StepKind::Instrument => {
                        let i = t.instrument.as_mut().unwrap();
                        i.2 = n().instrument[0].values.clone();
                        i.3 = playing_fx(n()).iter().map(|f| f.values.clone()).collect();
                    }
                    StepKind::Chain => {
                        let was = std::mem::take(&mut t.plugs);
                        for (k, i) in s.keep.iter().zip(inserts_of(n())) {
                            let p = match usize::try_from(*k) {
                                Ok(k) => was[k].clone(),
                                Err(_) => make(self.id(), i),
                            };
                            t.plugs.push(p);
                        }
                        assert_eq!(s.keep.len(), inserts_of(n()).len());
                        let was = std::mem::take(&mut t.sends);
                        for (k, x) in sends_of(n()).iter().enumerate() {
                            t.sends.push(match usize::try_from(s.keep_sends[k]) {
                                Ok(o) => was[o],
                                Err(_) => (new.busses[row][k], x.level_db, x.pre),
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
                                Some(o) if s.keep_instrument => (o.0, o.1, o.2, fx()),
                                _ => (self.id(), i.kind.clone(), i.values.clone(), fx()),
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
                                have = BridgeClip {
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
            out += &format!("master {} {:?} {:?}\n", p.kind, p.values, p.matching);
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
                    "{depth} {} {} {:?} {:?} ret {} pre {} mono {} {:?} -> {:?} {:?}\n",
                    t.kind,
                    t.name,
                    t.fader,
                    t.switches,
                    t.returns,
                    t.meter_pre,
                    t.mono,
                    t.sends,
                    name(t.output),
                    t.instrument.as_ref().map(|i| (&i.1, &i.2, &i.3)),
                );
                for p in &t.plugs {
                    let key = name(p.key);
                    *out += &format!("  {} {:?} {:?} {key:?}\n", p.kind, p.values, p.matching);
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

fn run(p: &mut super::super::Project, lines: &[&str]) {
    for l in lines {
        p.run_command(l, 0).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
}

fn song(lines: &[&str]) -> Box<super::super::Project> {
    let mut p = super::super::project_new().unwrap();
    run(&mut p, lines);
    p
}

/// The steps from the song before `lines` to the one after, checked.
fn steps_of(before: &[&str], lines: &[&str]) -> BridgePlan {
    let mut p = song(before);
    let mut e = Engine::default();
    let a = p.engine_song(&engine_song_blank());
    e.apply(&a);
    run(&mut p, lines);
    let b = p.engine_song(&a);
    let plan = e.apply(&b);
    assert_eq!(e.describe(), scratch(&b));
    plan
}

fn whats(p: &BridgePlan) -> Vec<StepKind> {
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
    let e = p.engine_song(&engine_song_blank());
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
    let a = p.engine_song(&engine_song_blank());
    run(&mut p, &["fader.set A -3"]);
    let b = p.engine_song(&a);
    assert!(Arc::ptr_eq(&a.clips[0].clips, &b.clips[0].clips));
    run(&mut p, &["clip.add A tone 9s 1s"]);
    let c = p.engine_song(&b);
    assert!(!Arc::ptr_eq(&b.clips[0].clips, &c.clips[0].clips));
    assert!(Arc::ptr_eq(&b.clips[1].clips, &c.clips[1].clips));
}

#[test]
fn during_a_take_only_what_is_safe_goes_in() {
    let mut p = song(BAND);
    let a = p.engine_song(&engine_song_blank());
    let recording = [a.nodes[0].id.clone()];
    let take = |p: &super::super::Project| during_take(&a, &p.engine_song(&a), &recording);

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
    let a = p.engine_song(&engine_song_blank());
    let recording = [a.nodes[0].id.clone()];
    run(&mut p, &["track.delete A"]);
    let s = plan(&a, &during_take(&a, &p.engine_song(&a), &recording));
    assert_eq!(s.steps, []);
}

#[test]
fn routes_that_loop_or_lead_nowhere_still_build() {
    let base = song(&[
        "track.add audio A",
        "track.add audio B",
        "track.add audio C",
    ]);
    let s = base.engine_song(&engine_song_blank());
    let mut nodes = s.nodes.clone();
    for (i, n) in nodes.iter_mut().enumerate() {
        n.kind = "summing_stack".into();
        n.output = ((i + 1) % 3) as i32;
        n.sends = vec![BridgeSend {
            to: if i == 0 { 99 } else { i32::MIN },
            level_db: 0.0,
            pre: false,
        }];
    }
    nodes[1].parent = 77;
    let bad = EngineSong::build(
        s.settings.clone(),
        s.rate,
        s.tempo.clone(),
        nodes,
        s.clips.clone(),
    );
    assert_eq!(bad.order.len(), 3, "every track is somewhere");
    let mut e = Engine::default();
    e.apply(&s);
    e.apply(&bad);
    assert_eq!(e.describe(), scratch(&bad));
}

#[test]
fn more_busses_than_the_engine_has_leaves_the_last_ones_out() {
    let base = song(&["track.add audio A"]);
    let s = base.engine_song(&engine_song_blank());
    let mut nodes = vec![s.nodes[0].clone()];
    for k in 0..40 {
        let mut n = s.nodes[0].clone();
        n.id = format!("bus{k}");
        n.kind = "aux_track".into();
        nodes.push(n);
    }
    nodes[0].sends = (1..=40)
        .map(|to| BridgeSend {
            to,
            level_db: 0.0,
            pre: false,
        })
        .collect();
    let clips = vec![s.clips[0].clone(); 41];
    let many = EngineSong::build(s.settings.clone(), s.rate, s.tempo.clone(), nodes, clips);
    assert_eq!(
        many.busses[0].iter().filter(|&&b| b >= 0).count(),
        MAX_BUSSES
    );
    assert_eq!(many.busses[0][39], -1);
}

// ---- any run of edits --------------------------------------------------------

/// Any song at all, valid or not: rows are drawn from a small pool of ids so
/// runs of them share tracks, plugins and clips.
fn any_song() -> impl Strategy<Value = EngineSong> {
    let insert = (0..5u8, 0..3u8, 0..2u8, any::<[bool; 3]>(), 0..8u8, 0..2u8).prop_map(
        |(uid, kind, value, [bypass, gain_match, delta], key, mods)| BridgeInsert {
            kind: format!("k{kind}"),
            bypass,
            values: vec![value as f32],
            host: kind,
            host_name: String::new(),
            ids: vec!["v".into()],
            gain_match,
            delta,
            state: String::new(),
            sidechain: format!("n{key}"),
            uid: if uid == 0 {
                String::new()
            } else {
                format!("u{uid}")
            },
            modulators: (0..mods)
                .map(|_| BridgeModulator {
                    kind: "lfo".into(),
                    values: vec![value as f32],
                    targets: vec![0],
                    depths: vec![0.5],
                })
                .collect(),
        },
    );
    let note = (0..3u8, 0..4u8).prop_map(|(p, s)| BridgeNote {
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
        .prop_map(|(asset, start, length, gain, notes)| BridgeClip {
            node: 0,
            asset: asset.into(),
            start,
            length,
            offset: 0,
            loop_start: 0,
            loop_length: 0,
            gain_db: gain as f64,
            fade_in: 0,
            fade_in_shape: String::new(),
            fade_out: 0,
            fade_out_shape: String::new(),
            notes,
            gain_line: Vec::new(),
            gain_line_step: 64,
            gain_line_origin: 0,
        });
    let row = (
        (0..8u8, 0..5usize, any::<[bool; 6]>(), 0..3u8),
        (-1..8i32, -1..8i32),
        prop::collection::vec((-1..9i32, 0..2u8, any::<bool>()), 0..3),
        prop::collection::vec(insert.clone(), 0..4),
        prop::collection::vec(insert.clone(), 0..2),
        prop::collection::vec(insert.clone(), 0..3),
        prop::collection::vec(clip, 0..5),
    )
        .prop_map(
            |(
                (id, kind, b, fader),
                (parent, output),
                sends,
                inserts,
                instrument,
                midi_fx,
                clips,
            )| {
                let node = BridgeNode {
                    id: format!("n{id}"),
                    kind: [
                        "audio_track",
                        "summing_stack",
                        "folder_stack",
                        "aux_track",
                        "instrument_track",
                    ][kind]
                        .into(),
                    name: format!("n{id}"),
                    depth: 0,
                    parent,
                    fader_db: fader as f64,
                    pan: 0.0,
                    mute: b[0],
                    solo: b[1],
                    armed: b[2],
                    mono: b[3],
                    meter_pre: b[4],
                    active: b[5] || id % 2 == 0,
                    output,
                    sends: sends
                        .into_iter()
                        .map(|(to, l, pre)| BridgeSend {
                            to,
                            level_db: l as f64,
                            pre,
                        })
                        .collect(),
                    inserts,
                    instrument,
                    midi_fx,
                };
                (node, RowClips::new(None, (clips, Vec::new())))
            },
        );
    (
        prop::collection::vec(row, 0..8),
        (0..2u8, 0..2u32, 0..20u8),
        prop::collection::vec(insert, 0..3),
    )
        .prop_map(|(mut rows, (fader, click, tempo), master_inserts)| {
            let mut seen = std::collections::HashSet::new();
            rows.retain(|r| seen.insert(r.0.id.clone()));
            let (nodes, clips) = rows.into_iter().unzip();
            let settings = BridgeSettings {
                click,
                master_mono: click == 1,
                master_fader_db: fader as f64,
                master_inserts,
                cycle_to: i64::from(tempo % 3) * 48_000,
                ..blank_settings()
            };
            let bpm = if tempo == 0 { 90.0 } else { 120.0 };
            let map = Arc::new(TempoMap::steady(bpm, Default::default(), 48_000));
            EngineSong::build(settings, 48000, map, nodes, clips)
        })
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

    #[test]
    fn during_a_take_nothing_is_made_moved_or_taken_away(
        a in any_song(), b in any_song(), recorded in 0..8u8,
    ) {
        let id = format!("n{recorded}");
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
