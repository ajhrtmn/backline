//! Hands on controls, where the audio thread finds them (ADR-0014 §6).
//!
//! While a hand is on a control its lane steps aside: what plays it looks
//! here first, once a block, by the control's [`Key`]. One table for the
//! whole song, so a control nobody touches costs nothing but a look at how
//! many hands there are (nearly always none). Nobody waits for anybody: the
//! window's thread puts hands in and takes them out, the audio threads read.
//!
//! What's to be written is noted by the [`Stamper`], once a block after
//! everything has played: a [`Stamp`] wherever a hand was found somewhere
//! else than the block before. The writing (`bl_edit::writer`) is made of
//! those.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// At most this many controls held, or written, at once.
pub const MAX_HANDS: usize = 256;

/// Which control: a number all its own. A plugin's settings follow each
/// other, from the plugin's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Key(u64);

impl Key {
    /// Nobody's: no hand is ever on it.
    pub const NONE: Key = Key(0);

    /// The one a name stands for (FNV-1a, mixed once more). In a song with
    /// 100,000 controls the chance that two share one is under 1 in 10^9.
    pub fn of(name: &str) -> Key {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in name.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h = (h ^ (h >> 31)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        Key((h ^ (h >> 29)).max(1))
    }

    /// The nth setting of the plugin this is.
    pub fn setting(self, n: usize) -> Key {
        if self == Key::NONE {
            return self;
        }
        Key(self.0.wrapping_add(n as u64).max(1))
    }

    fn setting_of(self, plugin: Key, most: usize) -> Option<usize> {
        let n = self.0.wrapping_sub(plugin.0);
        (plugin != Key::NONE && n < most as u64).then_some(n as usize)
    }
}

/// What a hand says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hand {
    /// Be this, in the setting's own units.
    At(f32),
    /// Be this far from the lane, along the travel.
    Off(f32),
}

/// As the stamper finds a hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    /// Another number each time a hand is put on something.
    pub ride: u32,
    /// What it does is written.
    pub writes: bool,
    /// Its control says itself where in the song it plays.
    pub says: bool,
    /// Along the travel: where it is, or how far off the lane.
    pub pos: f32,
    /// The song frame its control played the block from, if it said.
    pub at: Option<f64>,
}

const HOLDS: u64 = 1;
const WRITES: u64 = 2;
const TRIMS: u64 = 4;
const SAYS: u64 = 8;
const FLAGS: u32 = 8;

#[derive(Default)]
struct Slot {
    key: AtomicU64,
    /// The ride's number and the flags; 0 while it's free.
    state: AtomicU64,
    /// Where it is along the travel, and the value that is, in one so they
    /// always belong together.
    place: AtomicU64,
    /// The bits of the song frame its control last played from.
    at: AtomicU64,
    /// How far it has been stamped: which run (0 none yet), and the bits of
    /// the song frame where the last block of it ended.
    run: AtomicU64,
    upto: AtomicU64,
}

fn both(pos: f32, value: f32) -> u64 {
    u64::from(pos.to_bits()) << 32 | u64::from(value.to_bits())
}

const NOWHERE: u64 = f64::NAN.to_bits();

/// See the module.
pub struct Hands {
    slots: Box<[Slot]>,
    /// All hands are in the first this many.
    used: AtomicUsize,
    rides: AtomicU64,
    /// Nobody's hand counts for now: something is being made of the song.
    away: AtomicBool,
    /// Nothing is stamped for now: the song's time is changing.
    hushed: AtomicBool,
    /// The bits of the song frame the cycle ends at.
    cycle_end: AtomicU64,
}

impl Default for Hands {
    fn default() -> Hands {
        Hands {
            slots: (0..MAX_HANDS).map(|_| Slot::default()).collect(),
            used: AtomicUsize::new(0),
            rides: AtomicU64::new(0),
            away: AtomicBool::new(false),
            hushed: AtomicBool::new(false),
            cycle_end: AtomicU64::new(f64::INFINITY.to_bits()),
        }
    }
}

/// The table a song's controls look in; none for what's made apart from what
/// is heard (a file, a freeze).
#[derive(Clone, Default)]
pub struct Table(pub Option<Arc<Hands>>);

impl PartialEq for Table {
    fn eq(&self, o: &Table) -> bool {
        match (&self.0, &o.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.0.as_ref().map(|h| h.count());
        f.debug_tuple("Table").field(&n).finish()
    }
}

/// How a hand is put on a control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct How {
    /// Its places are offsets from the lane.
    pub trims: bool,
    /// What it does is written.
    pub writes: bool,
    /// The control looks here itself, so it knows where in the song it
    /// plays; without, the song's own place counts.
    pub says: bool,
}

/// One hand put on a control: what to move it and take it off by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grip {
    slot: usize,
    pub ride: u32,
}

impl Hands {
    // ---- the window's thread, one at a time ------------------------------------

    /// Put a hand on a control, at `pos` along its travel, which is `value`.
    /// `None` if there are too many.
    pub fn hold(&self, key: Key, how: How, (pos, value): (f32, f32)) -> Option<Grip> {
        let free = |s: &Slot| s.state.load(Ordering::Relaxed) == 0;
        let slot = self.slots.iter().position(free)?;
        let ride = (self.rides.fetch_add(1, Ordering::Relaxed) as u32).wrapping_add(1);
        let s = &self.slots[slot];
        s.key.store(key.0, Ordering::Relaxed);
        s.place.store(both(pos, value), Ordering::Relaxed);
        s.at.store(NOWHERE, Ordering::Relaxed);
        s.run.store(0, Ordering::Relaxed);
        s.upto.store(NOWHERE, Ordering::Relaxed);
        let flag = |on: bool, f: u64| if on { f } else { 0 };
        let flags =
            HOLDS | flag(how.writes, WRITES) | flag(how.trims, TRIMS) | flag(how.says, SAYS);
        s.state
            .store(u64::from(ride) << FLAGS | flags, Ordering::Release);
        self.used.fetch_max(slot + 1, Ordering::AcqRel);
        Some(Grip { slot, ride })
    }

    fn held(&self, g: Grip) -> Option<(&Slot, u64)> {
        let s = self.slots.get(g.slot)?;
        let state = s.state.load(Ordering::Relaxed);
        (state != 0 && state >> FLAGS == u64::from(g.ride)).then_some((s, state))
    }

    pub fn move_to(&self, g: Grip, (pos, value): (f32, f32)) {
        if let Some((s, _)) = self.held(g) {
            s.place.store(both(pos, value), Ordering::Release);
        }
    }

    /// How far a hand has been stamped: which run of the song, and the song
    /// frame where the last block it was in ended.
    pub fn stamped(&self, g: Grip) -> Option<(u32, f64)> {
        let (s, _) = self.held(g)?;
        // Another run may begin between the two: then look again.
        for _ in 0..8 {
            let run = s.run.load(Ordering::Acquire);
            let upto = f64::from_bits(s.upto.load(Ordering::Acquire));
            if run == s.run.load(Ordering::Acquire) {
                return (run != 0 && upto.is_finite()).then_some((run as u32, upto));
            }
        }
        None
    }

    /// While `on`, no hand counts: what's made now is made of the song.
    pub fn set_away(&self, on: bool) {
        self.away.store(on, Ordering::Release);
    }

    /// While `on`, nothing is stamped. What comes after is a new run.
    pub fn hush(&self, on: bool) {
        self.hushed.store(on, Ordering::Release);
    }

    /// Where in the song (a frame) the cycle goes back; none if it's off.
    pub fn set_cycle_end(&self, at: Option<f64>) {
        let at = at.filter(|a| a.is_finite()).unwrap_or(f64::INFINITY);
        self.cycle_end.store(at.to_bits(), Ordering::Relaxed);
    }

    /// Take the hand off: the lane, or the setting's own value, is back.
    pub fn let_go(&self, g: Grip) {
        if let Some((s, _)) = self.held(g) {
            s.state.store(0, Ordering::Release);
        }
        let last = self
            .slots
            .iter()
            .rposition(|s| s.state.load(Ordering::Relaxed) != 0);
        self.used
            .store(last.map_or(0, |i| i + 1), Ordering::Release);
    }

    /// How many controls are held.
    pub fn count(&self) -> usize {
        let on = |s: &&Slot| s.state.load(Ordering::Relaxed) != 0;
        self.slots.iter().filter(on).count()
    }

    // ---- the audio threads -----------------------------------------------------

    fn rt_used(&self) -> &[Slot] {
        if self.away.load(Ordering::Acquire) {
            return &[];
        }
        &self.slots[..self.used.load(Ordering::Acquire).min(self.slots.len())]
    }

    /// What the hand in a slot says and which ride it is, if it's on `key`.
    fn rt_said(s: &Slot, key: Key) -> Option<(Hand, u64)> {
        let state = s.state.load(Ordering::Acquire);
        if state & HOLDS == 0 {
            return None;
        }
        let place = s.place.load(Ordering::Acquire);
        // Somebody else's by now? The state is put in last, and out first.
        let same = || s.state.load(Ordering::Acquire) >> FLAGS == state >> FLAGS;
        if s.key.load(Ordering::Acquire) != key.0 || !same() {
            return None;
        }
        let hand = if state & TRIMS != 0 {
            Hand::Off(f32::from_bits((place >> 32) as u32))
        } else {
            Hand::At(f32::from_bits(place as u32))
        };
        Some((hand, state >> FLAGS))
    }

    /// What the hand on a control says, if there is one. `at` is where in
    /// the song the control plays its block from. The one put on last wins.
    pub fn rt_on(&self, key: Key, at: f64) -> Option<Hand> {
        let mut out = None;
        let mut latest = 0;
        for s in self.rt_used() {
            if key == Key::NONE || s.key.load(Ordering::Relaxed) != key.0 {
                continue;
            }
            if let Some((h, ride)) = Hands::rt_said(s, key) {
                s.at.store(at.to_bits(), Ordering::Relaxed);
                if out.is_none() || ride > latest {
                    (out, latest) = (Some(h), ride);
                }
            }
        }
        out
    }

    /// The same for every setting of a plugin that is held.
    pub fn rt_on_plugin(
        &self,
        plugin: Key,
        settings: usize,
        at: f64,
        mut on: impl FnMut(usize, Hand),
    ) {
        for s in self.rt_used() {
            let key = Key(s.key.load(Ordering::Relaxed));
            let Some(n) = key.setting_of(plugin, settings) else {
                continue;
            };
            if let Some((h, _)) = Hands::rt_said(s, key) {
                s.at.store(at.to_bits(), Ordering::Relaxed);
                on(n, h);
            }
        }
    }

    /// Every slot in turn, for the one that stamps them once a block, after
    /// everything has played: who's there, and forget where it played.
    pub fn rt_seen(&self, slot: usize) -> Option<Seen> {
        let s = self.slots.get(slot)?;
        let state = s.state.load(Ordering::Acquire);
        if state & HOLDS == 0 {
            return None;
        }
        let at = f64::from_bits(s.at.swap(NOWHERE, Ordering::Relaxed));
        let place = s.place.load(Ordering::Acquire);
        Some(Seen {
            ride: (state >> FLAGS) as u32,
            writes: state & WRITES != 0,
            says: state & SAYS != 0,
            pos: f32::from_bits((place >> 32) as u32),
            at: at.is_finite().then_some(at),
        })
    }

    pub fn rt_count(&self) -> usize {
        self.rt_used().len()
    }
}

/// Where a hand was, at a frame of the song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stamp {
    /// Whose: its [`Grip`]'s.
    pub ride: u32,
    /// Another number whenever the song starts or jumps.
    pub run: u32,
    pub at: f64,
    /// Along the travel: where it is, or how far off the lane.
    pub pos: f32,
}

/// What the stamper knows of a slot from the block before.
#[derive(Debug, Clone, Copy, Default)]
struct Last {
    ride: u32,
    run: u32,
    /// The block it was last found in, in song frames.
    from: f64,
    to: f64,
    pos: f32,
    /// The last place that was stamped.
    stamped: f64,
    /// There was no room for where it is now.
    behind: bool,
}

/// Notes what the hands do, once a block. Belongs to one audio thread.
pub struct Stamper {
    last: Box<[Last]>,
    runs: u32,
}

impl Default for Stamper {
    fn default() -> Stamper {
        Stamper {
            last: vec![Last::default(); MAX_HANDS].into(),
            runs: 0,
        }
    }
}

/// Blocks this close (frames) follow each other: places come from seconds.
const NEXT_TO: f64 = 2.0;

impl Stamper {
    /// Forget where everyone was: the next block starts new runs. Not while
    /// the audio runs.
    pub fn reset(&mut self) {
        self.last.fill(Last::default());
    }

    /// Audio thread, once a block after everything has played. `song`: the
    /// song frames the block starts at and how many it has; none while the
    /// song stands. `push` gives false when there's no room: then the same
    /// is tried again a block later.
    pub fn rt_block(
        &mut self,
        hands: &Hands,
        song: Option<(f64, f64)>,
        mut push: impl FnMut(Stamp) -> bool,
    ) {
        let song = song.filter(|_| !hands.hushed.load(Ordering::Acquire));
        let used = hands.rt_count();
        let cycle_end = f64::from_bits(hands.cycle_end.load(Ordering::Relaxed));
        for (i, last) in self.last.iter_mut().enumerate() {
            if i >= used && last.ride == 0 {
                continue;
            }
            let seen = if i < used { hands.rt_seen(i) } else { None };
            let Some(s) = seen.filter(|s| s.writes) else {
                *last = Last::default();
                continue;
            };
            let Some((start, frames)) = song else {
                // The song stands. Where this one got to is told already.
                *last = Last::default();
                continue;
            };
            // Before its control has played from it nothing was heard.
            let at = match (s.says, s.at) {
                (false, _) => start,
                (true, Some(at)) => at,
                (true, None) => continue,
            };
            // A block that goes over the cycle's end ends there, for this.
            let clip = |from: f64, to: f64| {
                if from < cycle_end && to > cycle_end {
                    cycle_end
                } else {
                    to
                }
            };
            let stamp = |run, at, pos| Stamp {
                ride: s.ride,
                run,
                at,
                pos,
            };
            if last.ride == s.ride && (at - last.to).abs() < NEXT_TO {
                let moved = s.pos.to_bits() != last.pos.to_bits();
                if moved || last.behind {
                    // If it stood still until the block before this one, say so.
                    let stood = !last.behind && last.from > last.stamped;
                    if stood && push(stamp(last.run, last.from, last.pos)) {
                        last.stamped = last.from;
                    }
                    last.behind =
                        (stood && last.stamped < last.from) || !push(stamp(last.run, at, s.pos));
                    if !last.behind {
                        last.stamped = at;
                    }
                    last.pos = s.pos;
                }
            } else {
                if last.ride == s.ride {
                    // The song jumped: that's as far as the run went.
                    let end = clip(last.from, last.to);
                    if !push(stamp(last.run, end, last.pos)) {
                        continue;
                    }
                    *last = Last::default();
                }
                let run = self.runs.wrapping_add(1).max(1);
                if !push(stamp(run, at, s.pos)) {
                    continue;
                }
                self.runs = run;
                *last = Last {
                    ride: s.ride,
                    run,
                    pos: s.pos,
                    stamped: at,
                    ..Last::default()
                };
            }
            (last.from, last.to) = (at, at + frames);
            Self::told(hands, i, last.run, clip(at, last.to));
        }
    }

    fn told(hands: &Hands, slot: usize, run: u32, upto: f64) {
        let s = &hands.slots[slot];
        if s.run.load(Ordering::Relaxed) != u64::from(run) {
            // In between, neither number goes with the other.
            s.run.store(0, Ordering::Release);
            s.upto.store(upto.to_bits(), Ordering::Release);
            s.run.store(u64::from(run), Ordering::Release);
        } else {
            s.upto.store(upto.to_bits(), Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: How = How {
        trims: false,
        writes: true,
        says: false,
    };

    fn stamps(s: &mut Stamper, h: &Hands, song: Option<(f64, f64)>) -> Vec<(u32, f64, f32)> {
        let mut out = Vec::new();
        s.rt_block(h, song, |x| {
            out.push((x.run, x.at, x.pos));
            true
        });
        out
    }

    #[test]
    fn a_hand_is_stamped_where_it_moves_and_where_it_stood() {
        let (h, mut s) = (Hands::default(), Stamper::default());
        let g = h.hold(Key::of("a"), AT, (0.5, 0.0)).unwrap();
        assert!(stamps(&mut s, &h, None).is_empty(), "the song stands");
        assert_eq!(h.stamped(g), None);
        let block = |i: i32| Some((f64::from(i) * 64.0, 64.0));
        assert_eq!(stamps(&mut s, &h, block(0)), [(1, 0.0, 0.5)]);
        for i in 1..5 {
            assert!(stamps(&mut s, &h, block(i)).is_empty(), "nothing new");
        }
        assert_eq!(h.stamped(g), Some((1, 320.0)), "but it's known how far");
        h.move_to(g, (0.6, 0.0));
        let moved = stamps(&mut s, &h, block(5));
        assert_eq!(moved, [(1, 256.0, 0.5), (1, 320.0, 0.6)]);
        h.move_to(g, (0.7, 0.0));
        assert_eq!(stamps(&mut s, &h, block(6)), [(1, 384.0, 0.7)]);
        // A jump: how far it came, and a new run.
        let jumped = stamps(&mut s, &h, Some((9_000.0, 64.0)));
        assert_eq!(jumped, [(1, 448.0, 0.7), (2, 9_000.0, 0.7)]);
        assert_eq!(h.stamped(g), Some((2, 9_064.0)));
        // Stopping says nothing; playing on is a new run.
        assert!(stamps(&mut s, &h, None).is_empty());
        assert_eq!(h.stamped(g), Some((2, 9_064.0)));
        assert_eq!(stamps(&mut s, &h, Some((9_064.0, 64.0)))[0].0, 3);
        // Hushed is as standing.
        h.hush(true);
        assert!(stamps(&mut s, &h, Some((9_128.0, 64.0))).is_empty());
        h.hush(false);
        assert_eq!(stamps(&mut s, &h, Some((9_192.0, 64.0)))[0].0, 4);
        // Going over the cycle's end stops there.
        h.set_cycle_end(Some(9_280.0));
        stamps(&mut s, &h, Some((9_256.0, 64.0)));
        assert_eq!(h.stamped(g), Some((4, 9_280.0)));
        let back = stamps(&mut s, &h, Some((40.0, 64.0)));
        assert_eq!(back, [(4, 9_280.0, 0.7), (5, 40.0, 0.7)]);
        h.let_go(g);
        assert!(stamps(&mut s, &h, Some((104.0, 64.0))).is_empty());
    }

    #[test]
    fn one_that_says_where_it_plays_is_stamped_there() {
        let (h, mut s) = (Hands::default(), Stamper::default());
        let how = How { says: true, ..AT };
        h.hold(Key::of("a"), how, (0.5, 0.0)).unwrap();
        // Its control hasn't played from it yet.
        assert!(stamps(&mut s, &h, Some((0.0, 64.0))).is_empty());
        h.rt_on(Key::of("a"), 1_064.0);
        assert_eq!(stamps(&mut s, &h, Some((64.0, 64.0))), [(1, 1_064.0, 0.5)]);
    }

    #[test]
    fn with_no_room_the_same_is_tried_again_and_nothing_sticks() {
        let (h, mut s) = (Hands::default(), Stamper::default());
        let g = h.hold(Key::of("a"), AT, (0.0, 0.0)).unwrap();
        let mut got: Vec<Stamp> = Vec::new();
        for i in 0..400 {
            h.move_to(g, (i as f32 / 400.0, 0.0));
            let room = i % 7 == 0 || i > 390;
            let from = if i < 200 { i } else { i + 1_000 };
            s.rt_block(&h, Some((f64::from(from) * 64.0, 64.0)), |x| {
                if room {
                    got.push(x);
                }
                room
            });
        }
        assert_eq!(got.last().unwrap().pos, 399.0 / 400.0);
        assert_eq!(h.stamped(g), Some((2, 1_400.0 * 64.0)));
        for w in got.windows(2) {
            assert!(w[1].run > w[0].run || w[1].at > w[0].at, "{w:?}");
        }
        for x in &got {
            // Each says where the hand was in that block, or just before.
            let i = x.at / 64.0 - if x.run == 2 { 1_000.0 } else { 0.0 };
            let off = f64::from(x.pos) * 400.0 - i;
            assert!((-1.01..=0.01).contains(&off), "{x:?} {off}");
        }
    }

    #[test]
    fn a_hand_is_found_by_its_control_and_only_while_its_on() {
        let h = Hands::default();
        let (fader, comp) = (Key::of("7 fader"), Key::of("plugin 3@1"));
        assert_eq!(h.rt_on(fader, 0.0), None);
        let a = h.hold(fader, AT, (0.5, -9.0)).unwrap();
        let trim = How {
            trims: true,
            ..How::default()
        };
        let b = h.hold(comp.setting(3), trim, (-0.1, 0.0)).unwrap();
        assert_eq!(h.rt_on(fader, 96.0), Some(Hand::At(-9.0)));
        let mut on = Vec::new();
        h.rt_on_plugin(comp, 8, 32.0, |n, x| on.push((n, x)));
        assert_eq!(on, [(3, Hand::Off(-0.1))]);
        h.rt_on_plugin(comp, 3, 0.0, |_, _| panic!("it has only three"));
        let seen = h.rt_seen(0).unwrap();
        assert_eq!((seen.writes, seen.pos, seen.at), (true, 0.5, Some(96.0)));
        assert_eq!(h.rt_seen(0).unwrap().at, None, "said once a block");
        assert!(!h.rt_seen(1).unwrap().writes);
        h.move_to(a, (0.6, -6.0));
        assert_eq!(h.rt_on(fader, 0.0), Some(Hand::At(-6.0)));
        h.set_away(true);
        assert_eq!(h.rt_on(fader, 0.0), None, "not while a file is made");
        h.set_away(false);
        h.let_go(a);
        assert_eq!((h.rt_on(fader, 0.0), h.count()), (None, 1));
        h.let_go(b);
        assert_eq!((h.rt_count(), h.count()), (0, 0));
        // An old grip does nothing to who came after.
        let c = h.hold(fader, AT, (0.1, -40.0)).unwrap();
        h.let_go(a);
        h.move_to(a, (0.9, 6.0));
        assert_eq!(h.rt_on(fader, 0.0), Some(Hand::At(-40.0)));
        h.let_go(c);
    }

    #[test]
    fn there_are_only_so_many_and_nobody_is_on_no_control() {
        let h = Hands::default();
        let all: Vec<Grip> = (0..MAX_HANDS)
            .map(|i| h.hold(Key::of(&i.to_string()), AT, (0.0, 0.0)).unwrap())
            .collect();
        assert!(h.hold(Key::of("x"), AT, (0.0, 0.0)).is_none());
        for g in all {
            h.let_go(g);
        }
        h.hold(Key::NONE, AT, (0.0, 0.0)).unwrap();
        assert_eq!(h.rt_on(Key::NONE, 0.0), None);
        assert_eq!(Key::NONE.setting(4), Key::NONE);
    }

    #[test]
    fn keys_are_apart() {
        let mut all = std::collections::HashSet::new();
        for t in 0..2_000 {
            for c in ["fader", "pan", "mute", "send/3@1", "plugin/7@1/gain"] {
                assert!(all.insert(Key::of(&format!("{t}@1 {c}"))));
            }
        }
    }
}
