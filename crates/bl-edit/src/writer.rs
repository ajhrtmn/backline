//! Who writes automation, and when (ADR-0014 §6): the hands on the controls,
//! what mode each strip is in, and what's done with it when a hand lets go
//! or the song stops.
//!
//! A hand on a control is heard at once ([`bl_dsp::hands`]) and changes
//! nothing in the song. When it's done, what it did becomes [`Written`]: the
//! caller puts that in the song as one undo step. Nothing here waits for the
//! audio thread: how far a hand was heard can be read at any time, so when a
//! hand lets go or the song stops, everything is there to be written.
//!
//! The lane is read when it's written, not when the hand came: whatever was
//! done to it in the meantime (undone, drawn, deleted) stays as it is around
//! what was written.

use crate::lanes;
use crate::writing::{Ride, WriteMode};
use bl_dsp::automation::Travel;
use bl_dsp::hands::{Grip, Hands, How, Key, Stamp};
use bl_model::{
    find_lane, Insert, Lane, LaneTarget, NodeKind, Project, ProjectSnapshot, Strip, TempoMap,
    Written, MAX_LANE_POINTS,
};
use std::sync::Arc;

/// Most points written at once, in all lanes together.
const MOST_AT_ONCE: usize = 1_500_000;

/// One control in the song.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub strip: Strip,
    pub target: LaneTarget,
}

/// The key of a strip's own control, or of a setting of a plugin Backline
/// doesn't run: whose it is ("" the master's) and what, as lanes say it.
pub fn control_key(strip: Strip, target: &LaneTarget) -> Key {
    match strip {
        Strip::Node(id) => Key::of(&format!("{id} {target}")),
        Strip::Master => Key::of(&format!(" {target}")),
    }
}

/// The key of a plugin Backline runs; its settings follow it.
pub fn plugin_key(uid: &str) -> Key {
    if uid.is_empty() {
        Key::NONE
    } else {
        Key::of(uid)
    }
}

/// All the writer looks at of a strip.
struct Desk<'a> {
    song: &'a ProjectSnapshot,
    master: Vec<Insert>,
}

/// What there is to know about a control in the song as it is.
struct Found {
    lane: Option<Lane>,
    travel: Travel,
    /// The setting's own value, where its knob stands. Only an installed
    /// plugin knows its own.
    own: Option<f64>,
    key: Key,
    /// What plays it looks at the hands itself.
    says: bool,
    /// It plays at all: not on a track that's off, nor a frozen plugin.
    heard: bool,
}

impl<'a> Desk<'a> {
    fn new(p: &Project, song: &'a ProjectSnapshot) -> Desk<'a> {
        Desk {
            song,
            master: p.master_inserts(),
        }
    }

    fn lanes(&self, strip: Strip) -> &[Lane] {
        match strip {
            Strip::Master => &self.song.master_lanes,
            Strip::Node(id) => self.song.find(id).map_or(&[], |n| &n.lanes),
        }
    }

    /// `None` for a control that isn't there, or that no lane can move.
    fn find(&self, c: &Control) -> Option<Found> {
        let n = match c.strip {
            Strip::Master => None,
            Strip::Node(id) => Some(self.song.find(id)?),
        };
        if n.is_some_and(|n| matches!(n.kind, NodeKind::FolderStack | NodeKind::VcaTrack)) {
            return None;
        }
        let lane = find_lane(self.lanes(c.strip), &c.target);
        let plays = lane.is_some_and(Lane::plays);
        let on = n.is_none_or(|n| n.active);
        let own_key = || control_key(c.strip, &c.target);
        let (own, key, says) = match (&c.target, n) {
            (LaneTarget::Fader, None) => (self.song.settings.master_fader_db, own_key(), true),
            (LaneTarget::Fader, Some(n)) => (n.fader_db, own_key(), true),
            (LaneTarget::Pan, Some(n)) => (n.pan, own_key(), true),
            (LaneTarget::Mute, Some(n)) => (f64::from(u8::from(n.mute)), own_key(), true),
            (LaneTarget::Send(to), Some(n)) => {
                let s = n.sends.iter().find(|s| s.to == *to)?;
                let mute = find_lane(&n.lanes, &LaneTarget::Mute);
                let ours = plays || (s.pre && mute.is_some_and(Lane::plays));
                (s.level_db, own_key(), ours)
            }
            (LaneTarget::Plugin { param, .. }, n) => {
                let own = n.into_iter().flat_map(lanes::plugins);
                let all = own.chain(self.master.iter().filter(|_| n.is_none()));
                let i = lanes::plugin_of(&c.target, all).filter(|i| !i.uid.is_empty())?;
                let spec = bl_dsp::spec(&i.kind)
                    .or_else(|| bl_dsp::instrument_spec(&i.kind))
                    .or_else(|| bl_dsp::midi_fx_spec(&i.kind));
                let ours = spec.is_some_and(|s| matches!(s.host, bl_dsp::Host::Backline));
                if *param == bl_dsp::BLEND.id {
                    // Backline blends every insert itself; its number comes
                    // after the settings of a plugin it runs.
                    let nth = spec.filter(|_| ours).map_or(0, |s| s.params.len());
                    return Some(Found {
                        lane: lane.cloned(),
                        travel: lanes::plugin_travel(&i.kind, param)?,
                        own: Some(i.mix),
                        key: plugin_key(&i.uid).setting(nth),
                        says: true,
                        heard: on && n.is_none_or(|n| n.frozen.is_none()),
                    });
                }
                let known = spec.and_then(|s| s.param(param));
                let set = i.params.iter().find(|p| p.0 == *param).map(|p| p.1);
                let own = set.or(known.map(|k| f64::from(k.1.default)));
                let key = match known.filter(|_| ours) {
                    Some((nth, _)) => plugin_key(&i.uid).setting(nth),
                    None => own_key(),
                };
                let travel = lanes::plugin_travel(&i.kind, param)?;
                return Some(Found {
                    lane: lane.cloned(),
                    travel,
                    own,
                    key,
                    says: ours,
                    heard: on && n.is_none_or(|n| n.frozen.is_none()),
                });
            }
            _ => return None,
        };
        Some(Found {
            lane: lane.cloned(),
            travel: lanes::travel(&c.target, std::iter::empty())?,
            own: Some(own),
            key,
            says,
            heard: on,
        })
    }
}

/// Where a setting's own knob stands, whatever its lane does. `None` for
/// one that isn't there.
pub fn own_value(p: &Project, strip: Strip, target: &LaneTarget) -> Option<f64> {
    let song = p.snapshot();
    let target = target.clone();
    let c = Control { strip, target };
    Desk::new(p, &song).find(&c).and_then(|f| f.own)
}

struct Held {
    control: Control,
    grip: Option<Grip>,
    ride: Ride,
    /// The strip's when the hand came.
    mode: WriteMode,
    /// What it does goes into its lane.
    writes: bool,
    /// The hand is on it; if not, it stays where it was let go.
    on: bool,
    /// Moved while the song stands, off its lane: it stays there to be
    /// heard and written from, until the song plays or goes elsewhere.
    aside: bool,
    /// A click, with no hand that stays: it's as in Latch.
    tap: bool,
    /// Where on the travel the hand took hold of it.
    base: f64,
    /// Where it is now: what the ride counts, and its value.
    pos: f64,
    value: f64,
    /// Some of what this hand did is in the song already.
    wrote: bool,
}

impl Held {
    fn to(&mut self, value: f64) {
        let travel = self.ride.travel();
        let pos = travel.to_pos(value);
        self.value = travel.from_pos(pos);
        self.pos = if self.ride.is_trim() {
            pos - self.base
        } else {
            pos
        };
    }

    fn place(&self) -> (f32, f32) {
        (self.pos as f32, self.value as f32)
    }
}

/// What became of a control when its hand let go.
#[derive(Debug, Clone, PartialEq)]
pub enum LetGo {
    /// Nothing was written: the control's own command is to be run.
    Own,
    /// It's in the lane, or will be when the song stops. What there is to
    /// write now.
    Writes(Vec<Written>),
}

/// See the module.
pub struct Writer {
    hands: Arc<Hands>,
    /// The tempo the engine plays by: what stamps are counted in.
    map: Arc<TempoMap>,
    /// Strips in another mode than Read.
    modes: Vec<(Strip, WriteMode)>,
    held: Vec<Held>,
    /// Hands to take off once the engine has what they wrote.
    leaving: Vec<Grip>,
    rolls: bool,
    /// Where the song is, in frames.
    at: f64,
}

impl Writer {
    pub fn new(hands: Arc<Hands>, map: Arc<TempoMap>) -> Writer {
        Writer {
            hands,
            map,
            modes: Vec::new(),
            held: Vec::new(),
            leaving: Vec::new(),
            rolls: false,
            at: 0.0,
        }
    }

    pub fn hands(&self) -> &Arc<Hands> {
        &self.hands
    }

    pub fn mode(&self, strip: Strip) -> WriteMode {
        let m = self.modes.iter().find(|m| m.0 == strip);
        m.map_or(WriteMode::Read, |m| m.1)
    }

    /// Every strip not in Read.
    pub fn modes(&self) -> &[(Strip, WriteMode)] {
        &self.modes
    }

    /// Whether no control is held.
    pub fn is_idle(&self) -> bool {
        self.held.is_empty() && self.leaving.is_empty()
    }

    /// Whether anything is being written now.
    pub fn is_writing(&self) -> bool {
        self.rolls && self.held.iter().any(|h| h.writes)
    }

    /// Where a control stands that nobody's hand is on any more, but that
    /// stays where it was let go until the song stops.
    pub fn stands(&self, c: &Control) -> Option<f64> {
        let h = self.held.iter().find(|h| h.control == *c)?;
        (!h.on && h.grip.is_some()).then_some(h.value)
    }

    /// Every such control and its value.
    pub fn standing(&self) -> impl Iterator<Item = (&Control, f64)> {
        let stays = self.held.iter().filter(|h| !h.on && h.grip.is_some());
        stays.map(|h| (&h.control, h.value))
    }

    /// Every control held whose player doesn't look at the hands itself,
    /// and what it should be; none for one that was just let go.
    pub fn apart(&self, p: &Project) -> Vec<(Control, f64)> {
        if self.held.is_empty() {
            return Vec::new();
        }
        let song = p.snapshot();
        let desk = Desk::new(p, &song);
        let held = self.held.iter().filter(|h| h.grip.is_some());
        held.filter_map(|h| {
            let f = desk.find(&h.control).filter(|f| !f.says)?;
            let value = match f.lane.filter(|l| h.ride.is_trim() && l.plays()) {
                Some(l) => {
                    let c = lanes::curve(&l.points, f.travel, &self.map)?;
                    f.travel.from_pos(c.pos(self.at, &mut 0) + h.pos)
                }
                None => h.value,
            };
            Some((h.control.clone(), value))
        })
        .collect()
    }

    // ---- hands -------------------------------------------------------------------

    /// A hand is on a control and has it at `value`; it took hold of it at
    /// `base`. False if it can't be heard this way: then the control works
    /// as if nobody wrote anything.
    pub fn touch(&mut self, p: &Project, c: &Control, value: f64, base: f64) -> bool {
        if value.is_nan() || base.is_nan() {
            return false;
        }
        if let Some(h) = self.held.iter_mut().find(|h| h.control == *c) {
            h.on = true;
            h.aside = false;
            h.to(value);
            if let Some(g) = h.grip {
                self.hands.move_to(g, h.place());
            }
            return true;
        }
        let song = p.snapshot();
        let desk = Desk::new(p, &song);
        self.hold(&desk, c, value, base, true)
    }

    fn hold(&mut self, desk: &Desk, c: &Control, value: f64, base: f64, on: bool) -> bool {
        let Some(f) = desk.find(c).filter(|f| f.heard) else {
            return false;
        };
        let mode = self.mode(c.strip);
        let writes = mode != WriteMode::Read && !f.lane.as_ref().is_some_and(|l| l.off);
        let ride = Ride::new(f.travel, writes && mode == WriteMode::Trim);
        let mut h = Held {
            control: c.clone(),
            grip: None,
            mode,
            writes,
            on,
            aside: false,
            tap: false,
            base: f.travel.to_pos(base),
            pos: 0.0,
            value,
            wrote: false,
            ride,
        };
        h.to(value);
        let how = How {
            // With no lane to push it's simply where the hand has it.
            trims: h.ride.is_trim() && f.lane.is_some_and(|l| l.plays()),
            writes,
            says: f.says,
        };
        h.grip = self.hands.hold(f.key, how, h.place());
        if h.grip.is_none() {
            return false;
        }
        self.held.push(h);
        true
    }

    /// A control was moved without a hand that stays on it: a click on a
    /// switch, a typed value, a double-click. While the song plays and the
    /// strip writes, it's written from here until the song stops. Otherwise
    /// (false) its own command is to be run.
    pub fn tap(&mut self, p: &Project, c: &Control, value: f64, base: f64) -> bool {
        if !self.rolls || self.mode(c.strip) == WriteMode::Read {
            return false;
        }
        if !self.touch(p, c, value, base) {
            return false;
        }
        let Some(i) = self.held.iter().position(|h| h.control == *c) else {
            return false;
        };
        let h = &mut self.held[i];
        (h.on, h.tap) = (false, true);
        if h.writes && h.grip.is_some() {
            return true;
        }
        let h = self.held.swap_remove(i);
        self.leaving.extend(h.grip);
        false
    }

    /// The hand let go of a control. First hand over every stamp there is.
    pub fn release(&mut self, p: &Project, c: &Control) -> LetGo {
        let Some(i) = self.held.iter().position(|h| h.control == *c) else {
            return LetGo::Own;
        };
        let h = &mut self.held[i];
        let heard = !h.ride.is_empty();
        if !self.rolls && !h.wrote && h.grip.is_some() {
            // Heard until the song plays; its command puts it in the song.
            (h.on, h.aside) = (false, true);
            return LetGo::Own;
        }
        if !h.writes || h.grip.is_none() || !self.rolls || !heard {
            let h = self.held.swap_remove(i);
            self.leaving.extend(h.grip);
            return if h.wrote {
                LetGo::Writes(Vec::new())
            } else {
                LetGo::Own
            };
        }
        if h.mode.stays() || h.tap {
            h.on = false;
            return LetGo::Writes(Vec::new());
        }
        let h = self.held.swap_remove(i);
        LetGo::Writes(self.finish(p, vec![h]))
    }

    /// Where the hands were found, as the audio thread noted it.
    pub fn hear(&mut self, stamps: impl IntoIterator<Item = Stamp>) {
        for s in stamps {
            let mine = |h: &&mut Held| h.grip.is_some_and(|g| g.ride == s.ride);
            if let Some(h) = self.held.iter_mut().find(mine) {
                h.ride.seen(s.run, s.at, f64::from(s.pos), &self.map);
            }
        }
    }

    /// Up to where it was heard last.
    fn catch_up(&self, h: &mut Held) {
        let Some((run, upto)) = h.grip.and_then(|g| self.hands.stamped(g)) else {
            return;
        };
        if h.ride.is_in(run) {
            h.ride.seen(run, upto, h.pos, &self.map);
        }
    }

    /// These are done: what they wrote.
    fn finish(&mut self, p: &Project, mut done: Vec<Held>) -> Vec<Written> {
        let song = p.snapshot();
        let desk = Desk::new(p, &song);
        let most = (MOST_AT_ONCE / done.len().max(1)).min(MAX_LANE_POINTS);
        let mut out = Vec::new();
        for h in &mut done {
            self.catch_up(h);
            self.leaving.extend(h.grip);
            // Gone, or its lane was turned off while it was held.
            let found = desk.find(&h.control);
            let Some(f) = found.filter(|f| !f.lane.as_ref().is_some_and(|l| l.off)) else {
                continue;
            };
            if h.ride.is_empty() || *h.ride.travel() != f.travel {
                continue;
            }
            let points = f.lane.as_ref().map_or(&[][..], |l| &l.points);
            // Where nobody knows, it's where the hand found it.
            let own = f.own.unwrap_or_else(|| f.travel.from_pos(h.base));
            let spans = h
                .ride
                .spans(points, own, !(h.mode.stays() || h.tap), &self.map, most);
            if !spans.is_empty() {
                out.push(Written {
                    strip: h.control.strip,
                    target: h.control.target.clone(),
                    spans,
                });
            }
        }
        out
    }

    /// What's being written is written now: on some strips (`None`: all).
    /// Hands still on their controls hold on, but write no more.
    pub fn stop_writing(&mut self, p: &Project, strip: Option<Strip>) -> Vec<Written> {
        let done = |h: &Held| h.writes && !h.aside && strip.is_none_or(|s| h.control.strip == s);
        let (mut mine, others): (Vec<Held>, Vec<Held>) =
            std::mem::take(&mut self.held).into_iter().partition(done);
        self.held = others;
        // Never heard and still in someone's hand: as if just taken.
        let (new, old): (Vec<Held>, Vec<Held>) = mine
            .drain(..)
            .partition(|h| h.on && h.ride.is_empty() && !h.wrote);
        self.held.extend(new);
        let still: Vec<(Control, f64)> = old
            .iter()
            .filter(|h| h.on)
            .map(|h| (h.control.clone(), h.value))
            .collect();
        let travels: Vec<Travel> = old
            .iter()
            .filter(|h| h.on)
            .map(|h| *h.ride.travel())
            .collect();
        let out = self.finish(p, old);
        for ((control, value), travel) in still.into_iter().zip(travels) {
            self.held.push(Held {
                control,
                grip: None,
                ride: Ride::new(travel, false),
                mode: WriteMode::Read,
                writes: false,
                on: true,
                aside: false,
                tap: false,
                base: 0.0,
                pos: 0.0,
                value,
                wrote: true,
            });
        }
        out
    }

    // ---- the song ------------------------------------------------------------------

    /// Whether the song plays, and where it is (frames). Call it as often as
    /// it's known; first hand over the stamps. Gives what's to be written.
    pub fn follow(&mut self, p: &Project, rolls: bool, at: f64) -> Vec<Written> {
        let moved = std::mem::replace(&mut self.at, at) != at;
        if rolls || moved {
            let leaving = &mut self.leaving;
            self.held.retain(|h| {
                if h.aside {
                    leaving.extend(h.grip);
                }
                !h.aside
            });
        }
        if rolls == self.rolls {
            return Vec::new();
        }
        self.rolls = rolls;
        if !rolls {
            return self.stop_writing(p, None);
        }
        let all: Vec<Strip> = self.modes.iter().map(|m| m.0).collect();
        for s in all {
            self.write_all(p, s);
        }
        Vec::new()
    }

    /// In Write every lane of the strip is written from here, touched or
    /// not: it stays as it is now.
    fn write_all(&mut self, p: &Project, strip: Strip) {
        if self.mode(strip) != WriteMode::Write || !self.rolls {
            return;
        }
        let song = p.snapshot();
        let desk = Desk::new(p, &song);
        for l in desk.lanes(strip).iter().filter(|l| l.plays()) {
            let c = Control {
                strip,
                target: l.target.clone(),
            };
            if self.held.iter().any(|h| h.control == c) {
                continue;
            }
            let Some(f) = desk.find(&c) else { continue };
            if let Some(line) = lanes::curve(&l.points, f.travel, &self.map) {
                let v = line.value(self.at, &mut 0);
                self.hold(&desk, &c, v, v, false);
            }
        }
    }

    /// Another mode for a strip. What it was writing is written as it was.
    pub fn set_mode(&mut self, p: &Project, strip: Strip, mode: WriteMode) -> Vec<Written> {
        if self.mode(strip) == mode {
            return Vec::new();
        }
        let out = self.stop_writing(p, Some(strip));
        self.modes.retain(|m| m.0 != strip);
        if mode != WriteMode::Read {
            self.modes.push((strip, mode));
        }
        if out.is_empty() {
            self.write_all(p, strip);
        }
        out
    }

    /// The engine plays by another tempo from now on. First hand over the
    /// stamps: they're counted in the old one.
    pub fn new_tempo(&mut self, map: &Arc<TempoMap>) {
        if self.map == *map {
            return;
        }
        let mut held = std::mem::take(&mut self.held);
        for h in &mut held {
            self.catch_up(h);
            h.ride.rest(&self.map);
        }
        self.held = held;
        self.map = map.clone();
    }

    /// Hands whose control is gone from the song hold nothing.
    pub fn tidy(&mut self, p: &Project) {
        if self.held.is_empty() {
            return;
        }
        let song = p.snapshot();
        let desk = Desk::new(p, &song);
        let leaving = &mut self.leaving;
        self.held.retain(|h| {
            let there = desk.find(&h.control).is_some();
            if !there {
                leaving.extend(h.grip);
            }
            there
        });
        let there = |s: &Strip| match s {
            Strip::Master => true,
            Strip::Node(id) => song.find(*id).is_some(),
        };
        self.modes.retain(|m| there(&m.0));
    }

    /// The engine has what was written: the lanes are heard again.
    pub fn let_go(&mut self) {
        for g in self.leaving.drain(..) {
            self.hands.let_go(g);
        }
    }

    /// The hands on controls `keep` doesn't say are gone (a window closed).
    pub fn lost(&self, keep: impl Fn(&Control) -> bool) -> Vec<Control> {
        let gone = self.held.iter().filter(|h| h.on && !keep(&h.control));
        gone.map(|h| h.control.clone()).collect()
    }
}

#[cfg(test)]
mod tests;
