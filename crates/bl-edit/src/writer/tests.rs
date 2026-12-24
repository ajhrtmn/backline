use super::*;
use crate::lanes::{curve, FADER};
use bl_dsp::hands::Stamper;
use bl_model::{LanePoint, NodeId, GRAINS_PER_QUARTER};
use proptest::prelude::*;

const BLOCK: f64 = 512.0;

/// A song, its window and its engine, without any of them.
struct Desktop {
    p: Project,
    w: Writer,
    engine: Stamper,
    /// Stamps on their way, and how many fit.
    queue: Vec<Stamp>,
    room: usize,
    at: f64,
    plays: bool,
    cycle: Option<(f64, f64)>,
    vox: NodeId,
}

impl Desktop {
    fn new() -> Desktop {
        let mut p = Project::new(Some(1)).unwrap();
        let vox = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let comp = Insert::new("compressor", Vec::new());
        p.set_inserts(vox, &[comp]).unwrap();
        let w = Writer::new(Arc::default(), p.tempo_map());
        Desktop {
            p,
            w,
            engine: Stamper::default(),
            queue: Vec::new(),
            room: 1_000,
            at: 0.0,
            plays: false,
            cycle: None,
            vox,
        }
    }

    fn fader(&self) -> Control {
        Control {
            strip: self.vox.into(),
            target: LaneTarget::Fader,
        }
    }

    /// Everything a hand can be on, there or not.
    fn controls(&self) -> Vec<Control> {
        let strip = Strip::Node(self.vox);
        let uid = self.p.snapshot().find(self.vox).map_or(String::new(), |n| {
            n.inserts.first().map_or(String::new(), |i| i.uid.clone())
        });
        let all = [
            LaneTarget::Fader,
            LaneTarget::Pan,
            LaneTarget::Mute,
            LaneTarget::plugin(&uid, "ratio"),
            LaneTarget::plugin(&uid, "nope"),
        ];
        let master = Control {
            strip: Strip::Master,
            target: LaneTarget::Fader,
        };
        let all = all.map(|target| Control { strip, target });
        all.into_iter().chain([master]).collect()
    }

    /// What the engine does with one block.
    fn block(&mut self) {
        if self.plays {
            let h = self.w.hands().clone();
            for c in self.controls() {
                match &c.target {
                    LaneTarget::Plugin { uid, .. } => {
                        h.rt_on_plugin(plugin_key(uid), 32, self.at, |_, _| {});
                    }
                    t => {
                        h.rt_on(control_key(c.strip, t), self.at);
                    }
                }
            }
        }
        let song = self.plays.then_some((self.at, BLOCK));
        let (queue, room) = (&mut self.queue, self.room);
        self.engine.rt_block(self.w.hands(), song, |s| {
            let fits = queue.len() < room;
            if fits {
                queue.push(s);
            }
            fits
        });
        if self.plays {
            self.at += BLOCK;
            if let Some((from, to)) = self.cycle.filter(|c| self.at >= c.1) {
                self.at = from + (self.at - to) % (to - from);
            }
        }
    }

    /// What the window does sixty times a second.
    fn tick(&mut self) -> usize {
        self.w.let_go();
        self.w.hear(self.queue.drain(..));
        let out = self.w.follow(&self.p, self.plays, self.at);
        self.put(out)
    }

    fn put(&mut self, out: Vec<Written>) -> usize {
        if !out.is_empty() {
            self.p.write_lanes(&out).unwrap();
        }
        out.len()
    }

    fn release(&mut self, c: &Control) -> bool {
        self.w.hear(self.queue.drain(..));
        match self.w.release(&self.p, c) {
            LetGo::Own => false,
            LetGo::Writes(out) => {
                self.put(out);
                true
            }
        }
    }

    fn mode(&mut self, m: WriteMode) {
        self.w.hear(self.queue.drain(..));
        let out = self.w.set_mode(&self.p, self.vox.into(), m);
        self.put(out);
    }

    fn lane(&self, t: &LaneTarget) -> Vec<LanePoint> {
        let s = self.p.snapshot();
        let n = s.find(self.vox).unwrap();
        find_lane(&n.lanes, t).map_or(Vec::new(), |l| l.points.to_vec())
    }

    fn level(&self, at: f64) -> f64 {
        let c = curve(&self.lane(&LaneTarget::Fader), FADER, &self.p.tempo_map()).unwrap();
        c.value(at, &mut 0)
    }
}

fn hand(k: usize) -> f64 {
    -12.0 + 9.0 * (k as f64 * 0.21).sin()
}

/// Plays 200 blocks with the hand on from the 40th to the 119th; what it did
/// is in the lane, and only that.
fn ride(mode: WriteMode, drawn: bool) -> Desktop {
    let mut d = Desktop::new();
    if drawn {
        let q = |n: i64, v| LanePoint::new(n * GRAINS_PER_QUARTER, v);
        let points = [q(0, -20.0), q(2, -10.0), q(8, -30.0)];
        d.p.add_lane_points(d.vox, &LaneTarget::Fader, &points)
            .unwrap();
    }
    d.mode(mode);
    let was = d.p.snapshot();
    let old = drawn.then(|| curve(&d.lane(&LaneTarget::Fader), FADER, &d.p.tempo_map()).unwrap());
    let old = |at: f64| old.as_ref().map_or(0.0, |c| c.value(at, &mut 0));
    let fader = d.fader();
    d.plays = true;
    d.tick();
    let base = old(40.0 * BLOCK);
    let mut asked = Vec::new();
    for k in 0..200 {
        if (40..120).contains(&k) {
            // With trim the fader starts where its lane has it.
            let v = if mode == WriteMode::Trim {
                base + hand(k) - hand(40)
            } else {
                hand(k)
            };
            assert!(d.w.touch(&d.p, &fader, v, base));
            asked.push((k as f64 * BLOCK, v));
        }
        if k == 120 {
            assert!(d.release(&fader));
        }
        d.block();
        d.tick();
    }
    let before_stop = d.p.snapshot() != was;
    assert_eq!(before_stop, !mode.stays(), "{mode:?}");
    let end = d.at;
    d.plays = false;
    d.block();
    d.tick();
    d.tick();
    assert!(d.w.is_idle() && d.w.hands().count() == 0);

    for &(at, v) in &asked {
        let v = if mode == WriteMode::Trim {
            FADER.from_pos(FADER.to_pos(old(at)) + FADER.to_pos(v) - FADER.to_pos(base))
        } else {
            v
        };
        let got = d.level(at);
        assert!((got - v).abs() < 0.1, "{mode:?} at {at}: {got} for {v}");
    }
    let last = asked.last().unwrap().1;
    let back = 4_800.0 + 64.0;
    for k in 0..400 {
        let at = f64::from(k) * BLOCK;
        // Write holds a lane from where the song started; what stays ends
        // where the song does, and goes back to a lane that has points.
        let held = mode == WriteMode::Write && drawn;
        let should = if at < 39.9 * BLOCK {
            Some(if held { old(0.0) } else { old(at) })
        } else if at < 120.0 * BLOCK {
            None
        } else if !mode.stays() {
            (at > 120.0 * BLOCK + back).then(|| old(at))
        } else if at <= end || !drawn {
            Some(last)
        } else {
            (at > end + back).then(|| old(at))
        };
        if let Some(v) = should {
            assert!(
                (d.level(at) - v).abs() < 0.1,
                "{mode:?} at {at}: {} not {v}",
                d.level(at)
            );
        }
    }
    // One undo step.
    assert!(d.p.undo().unwrap());
    assert_eq!(d.p.snapshot(), was, "{mode:?}");
    d
}

#[test]
fn every_mode_writes_the_hand_and_only_the_hand() {
    for mode in WriteMode::ALL.into_iter().filter(|m| *m != WriteMode::Read) {
        ride(mode, true);
        // With no lane there's one afterwards.
        if mode != WriteMode::Trim {
            ride(mode, false);
        }
    }
}

#[test]
fn playing_with_no_hand_on_anything_writes_nothing() {
    for mode in WriteMode::ALL {
        let mut d = Desktop::new();
        let q = |n: i64, v| LanePoint::new(n * GRAINS_PER_QUARTER, v);
        if mode != WriteMode::Write {
            d.p.add_lane_points(d.vox, &LaneTarget::Fader, &[q(1, -3.0), q(3, -9.0)])
                .unwrap();
        }
        d.mode(mode);
        let was = d.p.save().unwrap();
        for k in 0..100 {
            d.plays = k < 90;
            d.tick();
            d.block();
        }
        d.tick();
        assert_eq!(d.p.save().unwrap(), was, "{mode:?}");
    }
}

#[test]
fn in_read_and_while_the_song_stands_the_control_works_as_ever() {
    let mut d = Desktop::new();
    let fader = d.fader();
    for (mode, plays) in [
        (WriteMode::Read, true),
        (WriteMode::Touch, false),
        (WriteMode::Write, false),
    ] {
        d.mode(mode);
        d.plays = plays;
        d.tick();
        assert!(d.w.touch(&d.p, &fader, -3.0, 0.0));
        d.block();
        assert_eq!(d.w.hands().count(), 1, "it's heard");
        assert!(!d.release(&fader), "its own command is to be run");
        d.plays = false;
        d.tick();
        d.at += 512.0;
        d.tick();
        d.tick();
        assert_eq!(d.w.hands().count(), 0);
    }
}

/// A click has no hand that stays: from there until the song stops.
#[test]
fn a_click_is_written_until_the_song_stops() {
    let mut d = Desktop::new();
    let mute = d.controls().swap_remove(2);
    assert!(!d.w.tap(&d.p, &mute, 1.0, 0.0), "the song stands");
    d.mode(WriteMode::Touch);
    d.plays = true;
    d.tick();
    for k in 0..60 {
        d.block();
        if k == 9 || k == 29 {
            assert!(d.w.tap(&d.p, &mute, f64::from(k == 9), 0.0));
        }
        d.tick();
    }
    d.plays = false;
    assert_eq!(d.tick(), 1);
    let c = curve(&d.lane(&LaneTarget::Mute), Travel::Switch, &d.p.tempo_map()).unwrap();
    let at = |k: i32| c.value(f64::from(k) * BLOCK + 32.0, &mut 0);
    let is: Vec<f64> = [5, 9, 10, 29, 30, 50, 80].map(at).to_vec();
    assert_eq!(is, [0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
}

/// Moved while the song stands, a control with a lane stays where it was
/// put, heard and shown, until the song plays or goes elsewhere.
#[test]
fn set_aside_while_the_song_stands() {
    let mut d = Desktop::new();
    let fader = d.fader();
    let _ = d.w.touch(&d.p, &fader, -7.0, 0.0);
    assert!(!d.release(&fader));
    d.tick();
    d.tick();
    assert_eq!(d.w.stands(&fader).map(f64::round), Some(-7.0));
    assert_eq!(d.w.hands().count(), 1);
    d.plays = true;
    d.tick();
    d.tick();
    assert_eq!((d.w.stands(&fader), d.w.hands().count()), (None, 0));
}

#[test]
fn a_lane_that_is_off_is_not_written() {
    let mut d = Desktop::new();
    let fader = d.fader();
    d.p.add_lane_points(d.vox, &fader.target, &[LanePoint::new(0, -5.0)])
        .unwrap();
    d.p.set_lane_off(d.vox, &fader.target, true).unwrap();
    for m in [WriteMode::Touch, WriteMode::Write] {
        d.mode(m);
        d.plays = true;
        d.tick();
        d.w.touch(&d.p, &fader, -1.0, 0.0);
        d.block();
        assert!(!d.release(&fader), "{m:?}");
        d.plays = false;
        assert_eq!(d.tick(), 0);
    }
}

#[derive(Debug, Clone)]
enum Do {
    Hold(usize, f64),
    Release(usize),
    Play(bool),
    Blocks(usize),
    Tick,
    Jump(f64),
    Cycle(Option<(f64, f64)>),
    Mode(usize),
    Undo,
    Redo,
    Room(usize),
    Tempo(f64),
    LaneOff(usize, bool),
    LaneGone(usize),
    PluginGone,
    TrackGone,
}

fn doing() -> impl Strategy<Value = Do> {
    let place = 0.0..400_000.0f64;
    prop_oneof![
        8 => (0..6usize, prop_oneof![-80.0..12.0f64, 0.0..1.0f64, Just(f64::NEG_INFINITY), Just(f64::NAN)]).prop_map(|(c, v)| Do::Hold(c, v)),
        4 => (0..6usize).prop_map(Do::Release),
        3 => any::<bool>().prop_map(Do::Play),
        8 => (1..20usize).prop_map(Do::Blocks),
        8 => Just(Do::Tick),
        2 => place.clone().prop_map(Do::Jump),
        1 => proptest::option::of((place, 600.0..40_000.0f64).prop_map(|(a, n)| (a, a + n))).prop_map(Do::Cycle),
        3 => (0..5usize).prop_map(Do::Mode),
        2 => Just(Do::Undo),
        1 => Just(Do::Redo),
        1 => prop_oneof![Just(0), 0..4usize, Just(1_000)].prop_map(Do::Room),
        1 => (20.0..300.0f64).prop_map(Do::Tempo),
        1 => (0..6usize, any::<bool>()).prop_map(|(c, off)| Do::LaneOff(c, off)),
        1 => (0..6usize).prop_map(Do::LaneGone),
        1 => Just(Do::PluginGone),
        1 => Just(Do::TrackGone),
    ]
}

proptest! {
    #[test]
    fn whatever_is_done_no_control_stays_in_write(all in proptest::collection::vec(doing(), 1..120)) {
        let mut d = Desktop::new();
        let controls = d.controls();
        let mut on = [false; 6];
        for x in all {
            match x {
                Do::Hold(c, v) => {
                    on[c] = d.w.touch(&d.p, &controls[c], v, -3.0) || on[c];
                }
                Do::Release(c) => {
                    d.release(&controls[c]);
                    on[c] = false;
                }
                Do::Play(yes) => d.plays = yes,
                Do::Blocks(n) => (0..n).for_each(|_| d.block()),
                Do::Tick => { d.tick(); }
                Do::Jump(at) => d.at = at,
                Do::Cycle(c) => {
                    d.cycle = c;
                    d.w.hands().set_cycle_end(c.map(|c| c.1));
                }
                Do::Mode(m) => d.mode(WriteMode::ALL[m]),
                Do::Undo => { d.p.undo().unwrap(); }
                Do::Redo => { d.p.redo().unwrap(); }
                Do::Room(n) => d.room = n,
                Do::Tempo(bpm) => {
                    d.p.set_tempo(bpm).unwrap();
                    d.w.hands().hush(true);
                    d.block();
                    d.w.hear(d.queue.drain(..));
                    d.w.new_tempo(&d.p.tempo_map());
                    d.w.hands().hush(false);
                }
                Do::LaneOff(c, off) => {
                    let _ = d.p.set_lane_off(controls[c].strip, &controls[c].target, off);
                }
                Do::LaneGone(c) => {
                    let _ = d.p.remove_lane(controls[c].strip, &controls[c].target);
                }
                Do::PluginGone => {
                    let _ = d.p.set_inserts(d.vox, &[]);
                    d.w.tidy(&d.p);
                }
                Do::TrackGone => {
                    let _ = d.p.delete_node(d.vox);
                    d.w.tidy(&d.p);
                }
            }
            prop_assert!(d.w.hands().count() <= 12, "hands pile up");
        }
        // The song stops and every hand lets go: nothing is held, once the
        // song goes elsewhere.
        d.plays = false;
        d.block();
        d.tick();
        for (c, on) in controls.iter().zip(on) {
            if on {
                d.release(c);
            }
        }
        prop_assert!(!d.w.is_writing());
        d.at += 1.0;
        d.tick();
        d.tick();
        prop_assert!(d.w.is_idle(), "still held");
        prop_assert_eq!(d.w.hands().count(), 0);
        let s = d.p.snapshot();
        for l in s.walk().iter().flat_map(|n| n.1.lanes.iter()).chain(s.master_lanes.iter()) {
            prop_assert!(l.points.windows(2).all(|w| w[0].at <= w[1].at));
            prop_assert!(l.points.iter().all(|p| p.value.is_finite()));
        }
        // And playing it writes nothing more, unless a strip is in Write.
        d.mode(WriteMode::Latch);
        let was = d.p.save().unwrap();
        d.plays = true;
        d.tick();
        (0..10).for_each(|_| d.block());
        d.plays = false;
        d.tick();
        prop_assert_eq!(d.p.save().unwrap(), was);
    }
}
