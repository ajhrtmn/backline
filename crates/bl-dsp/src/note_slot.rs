//! One instrument with the MIDI FX before it, as every engine runs it: the
//! notes of a block go in, through the MIDI FX, and come out as sound; lanes,
//! hands and modulators move the settings of both.
//!
//! Whoever runs it says for each block how it's [`NoteSet`], as for an insert
//! ([`crate::slot`]). Everything is made beforehand; [`NoteSlot::hear`] and
//! [`NoteSlot::process`] allocate, lock and wait for nothing. A flood of notes
//! past [`MAX_EVENTS`] in a block drops the extra ones (counted); if the end
//! of one had to be dropped, every note is let go after the block, so none
//! can stay.

use crate::automation::{LaneReader, LaneSet};
use crate::midifx::insertion_sort_by_frame;
use crate::{
    instrument_spec, make_instrument, make_midi_fx, peak_of, Beats, Instrument, MidiChain, ModRack,
    NoteEvent, ParamSpec, MAX_BLOCK, MAX_EVENTS,
};

/// How an instrument and its MIDI FX are set, for a block.
pub struct NoteSet<'a> {
    /// Where a setting's knob stands, by its number.
    pub knob: &'a dyn Fn(usize) -> f32,
    /// The same of a MIDI FX: which one, and its setting's number.
    pub fx_knob: &'a dyn Fn(usize, usize) -> f32,
    /// A knob isn't where it was.
    pub moved: bool,
    pub fx_moved: bool,
    pub lanes: &'a LaneSet,
    /// A MIDI FX's setting is one number there ([`fx_setting`]).
    pub fx_lanes: &'a LaneSet,
    /// Those aren't the lanes of the last block.
    pub other_lanes: bool,
    pub other_fx_lanes: bool,
    /// First stop every voice (a jump).
    pub silence: bool,
    /// First let every note go (the song stops).
    pub notes_off: bool,
    /// The tempo as the block starts.
    pub bpm: f32,
    /// Where the song is as the block starts, in frames, and whether it
    /// moves on with it.
    pub at: i64,
    pub rolls: bool,
    /// The beats at a time in the song, in seconds.
    pub beats: &'a dyn Fn(f64) -> Beats,
}

/// A MIDI FX's setting as one number.
pub fn fx_setting(fx: usize, setting: usize) -> usize {
    fx << 16 | setting
}

pub fn fx_and_setting(n: usize) -> (usize, usize) {
    (n >> 16, n & 0xffff)
}

/// See the module. One for each instrument track.
pub struct NoteSlot {
    instrument: Box<dyn Instrument>,
    params: &'static [ParamSpec],
    chain: MidiChain,
    /// How many settings each MIDI FX has.
    fx: Vec<usize>,
    rate: f64,
    bpm: f32,
    /// This block's notes, and room for what the MIDI FX make of them.
    events: Box<[NoteEvent]>,
    count: usize,
    stepped: Box<[NoteEvent]>,
    lost_off: bool,
    dropped: u32,
    rack: ModRack,
    reader: LaneReader,
    fx_reader: LaneReader,
}

/// No sound: for MIDI FX in front of an instrument we don't run (an installed
/// plugin). Counts held notes, for tests.
struct Through {
    held: [bool; 128],
}

impl Instrument for Through {
    fn set(&mut self, _: usize, _: f32) {}
    fn render(&mut self, events: &[NoteEvent], _: &mut [&mut [f32]]) {
        for e in events {
            self.held[e.pitch.min(127) as usize] = e.is_on();
        }
    }
    fn all_notes_off(&mut self) {
        self.held = [false; 128];
    }
    fn silence(&mut self) {
        self.held = [false; 128];
    }
    fn sounding(&self) -> usize {
        0
    }
    fn held(&self) -> usize {
        self.held.iter().filter(|h| **h).count()
    }
}

impl NoteSlot {
    /// An instrument of ours by its kind. None for one we don't run.
    pub fn new(kind: &str, rate: f64) -> Option<NoteSlot> {
        let params = instrument_spec(kind)?.params;
        Some(NoteSlot::with(make_instrument(kind, rate)?, params, rate))
    }

    /// MIDI FX alone, for an instrument someone else runs
    /// ([`Self::through_fx`]).
    pub fn fx_only(rate: f64) -> NoteSlot {
        NoteSlot::with(Box::new(Through { held: [false; 128] }), &[], rate)
    }

    fn with(instrument: Box<dyn Instrument>, params: &'static [ParamSpec], rate: f64) -> NoteSlot {
        let room = || vec![NoteEvent::off(0, 0); MAX_EVENTS].into_boxed_slice();
        NoteSlot {
            instrument,
            params,
            chain: MidiChain::default(),
            fx: Vec::new(),
            rate,
            bpm: 0.0,
            events: room(),
            count: 0,
            stepped: room(),
            lost_off: false,
            dropped: 0,
            rack: ModRack::new(rate),
            reader: LaneReader::new(rate),
            fx_reader: LaneReader::new(rate),
        }
    }

    /// Before it plays: a MIDI FX after those there are. False for a kind we
    /// don't know, or one too many.
    pub fn add_midi_fx(&mut self, kind: &str) -> bool {
        let made = make_midi_fx(kind, self.rate).zip(crate::midi_fx_spec(kind));
        let Some((fx, spec)) = made else { return false };
        let fits = self.chain.push(fx);
        if fits {
            self.fx.push(spec.params.len());
        }
        fits
    }

    /// Before it plays: a modulator, with the settings it moves and how far.
    /// False for a kind we don't know.
    pub fn add_modulator(&mut self, kind: &str, values: &[f32], targets: &[(usize, f32)]) -> bool {
        self.rack.add(self.params, kind, values, targets)
    }

    pub fn params(&self) -> &'static [ParamSpec] {
        self.params
    }

    pub fn has_midi_fx(&self) -> bool {
        !self.fx.is_empty()
    }

    /// Voices sounding, in their release too.
    pub fn sounding(&self) -> usize {
        self.instrument.sounding()
    }

    /// Notes on, with no end yet.
    pub fn held(&self) -> usize {
        self.instrument.held()
    }

    /// Notes left out because a block had too many.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// The settings that are moved, and where each stands on its travel.
    pub fn positions(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.rack.positions()
    }

    /// A note of the next block. Audio thread.
    pub fn hear(&mut self, e: NoteEvent) {
        match self.events.get_mut(self.count) {
            Some(slot) => {
                *slot = NoteEvent {
                    frame: e.frame,
                    pitch: e.pitch.min(127),
                    velocity: e.velocity.min(127),
                };
                self.count += 1;
            }
            None if e.is_on() => self.dropped = self.dropped.saturating_add(1),
            None => self.lost_off = true,
        }
    }

    /// Play a block over what's in `channels`: one or two of `frames`, or
    /// none, then the notes count all the same. Audio thread.
    pub fn process(&mut self, set: &NoteSet, frames: usize, channels: &mut [&mut [f32]]) {
        let let_go = self.prepare(set, frames);
        let NoteSlot {
            instrument,
            events,
            count,
            rack,
            reader,
            ..
        } = self;
        let (knob, lanes) = (set.knob, set.lanes);
        if set.other_lanes {
            reader.forget();
        }
        if set.moved || set.other_lanes {
            for i in 0..self.params.len() {
                if reader.value(lanes, i).is_none() {
                    instrument.set(i, knob(i));
                }
            }
        }
        let mut at = set.at;
        reader.hold(lanes, at, |i| instrument.set(i, knob(i)));
        let held = reader.follows(lanes);
        if set.rolls {
            rack.place(at);
        }
        if let_go {
            rack.notes_off(); // the instrument knows already
        }
        let events = &mut events[..std::mem::take(count)];
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let n = n.min(frames);
        if n == 0 {
            instrument.render(events, &mut []);
        }
        let (mut done, mut next) = (0, 0);
        while done < n {
            let mut len = if rack.is_empty() {
                (n - done).min(MAX_BLOCK)
            } else {
                rack.step_len(n - done)
            };
            if held {
                reader.step(lanes, at, |i, v| {
                    if !rack.moves(i) {
                        instrument.set(i, v);
                    }
                });
                if set.rolls {
                    len = reader.run(lanes, at, len);
                }
            }
            let first = next;
            while next < events.len() && (events[next].frame as usize) < done + len {
                events[next].frame -= done as u32;
                next += 1;
            }
            let now = &events[first..next];
            if !rack.is_empty() {
                now.iter().for_each(|e| rack.note(e.is_on()));
                let base = |i: usize| {
                    let lane = reader.value(lanes, i).filter(|_| held);
                    lane.unwrap_or_else(|| knob(i))
                };
                rack.step(len, set.beats, base, |i, v| instrument.set(i, v));
            }
            // What it plays is what its modulators hear, a step later.
            let part = done..done + len;
            let mut play = |ch: &mut [&mut [f32]]| {
                instrument.render(now, ch);
                if !rack.is_empty() {
                    rack.hear(peak_of(ch), len);
                }
            };
            match channels {
                [l, r, ..] => play(&mut [&mut l[part.clone()], &mut r[part]]),
                [l] => play(&mut [&mut l[part]]),
                [] => {}
            }
            done += len;
            if set.rolls {
                at += len as i64;
            }
        }
        if std::mem::take(&mut self.lost_off) {
            self.let_all_go();
        }
    }

    /// The block's notes through the MIDI FX only, in order; whether every
    /// note is to be let go before them, and whether after them. Audio
    /// thread.
    pub fn through_fx(&mut self, set: &NoteSet, frames: usize) -> (&[NoteEvent], bool, bool) {
        let before = self.prepare(set, frames);
        let after = std::mem::take(&mut self.lost_off);
        if after {
            self.chain.all_notes_off();
        }
        let n = std::mem::take(&mut self.count);
        (&self.events[..n], before, after)
    }

    fn let_all_go(&mut self) {
        self.chain.all_notes_off();
        self.instrument.all_notes_off();
        self.rack.notes_off();
    }

    /// What was asked for first, then the block's notes in order and through
    /// the MIDI FX. True if every note was let go before them.
    fn prepare(&mut self, set: &NoteSet, frames: usize) -> bool {
        if self.has_midi_fx() && self.bpm != set.bpm {
            self.bpm = set.bpm;
            self.chain.set_tempo(set.bpm);
        }
        if set.silence {
            self.chain.reset();
            self.instrument.silence();
        }
        if set.notes_off {
            self.chain.all_notes_off();
            self.instrument.all_notes_off();
        }
        let last = (frames as u32).saturating_sub(1);
        let events = &mut self.events[..self.count];
        events.iter_mut().for_each(|e| e.frame = e.frame.min(last));
        insertion_sort_by_frame(events);
        if self.has_midi_fx() {
            self.fx(set, frames as u32);
        }
        set.silence || set.notes_off
    }

    /// The notes through the MIDI FX, in steps where lanes move their
    /// settings.
    fn fx(&mut self, set: &NoteSet, frames: u32) {
        let NoteSlot {
            chain,
            fx,
            events,
            count,
            stepped,
            lost_off,
            dropped,
            fx_reader: reader,
            ..
        } = self;
        let lanes = set.fx_lanes;
        if set.other_fx_lanes {
            reader.forget();
        }
        if set.fx_moved || set.other_fx_lanes {
            for (slot, settings) in fx.iter().enumerate() {
                for i in 0..*settings {
                    if reader.value(lanes, fx_setting(slot, i)).is_none() {
                        chain.set(slot, i, (set.fx_knob)(slot, i));
                    }
                }
            }
        }
        let mut at = set.at;
        reader.hold(lanes, at, |k| {
            let (slot, i) = fx_and_setting(k);
            if fx.get(slot).is_some_and(|many| i < *many) {
                chain.set(slot, i, (set.fx_knob)(slot, i));
            }
        });
        let moving = set.rolls && !lanes.lanes.is_empty();
        let (mut made, mut next, mut done) = (0, 0, 0);
        loop {
            let left = frames - done;
            reader.step(lanes, at, |k, v| {
                let (slot, i) = fx_and_setting(k);
                chain.set(slot, i, v);
            });
            let len = if moving && left > 0 {
                reader.run(lanes, at, left as usize) as u32
            } else {
                left
            };
            let last = done + len >= frames;
            let first = next;
            while next < *count && (last || events[next].frame < done + len) {
                events[next].frame -= done;
                next += 1;
            }
            let out = chain.process(&events[first..next], len);
            *lost_off |= out.lost_off();
            for e in out.as_slice() {
                match stepped.get_mut(made) {
                    Some(slot) => {
                        *slot = NoteEvent {
                            frame: e.frame + done,
                            ..*e
                        };
                        made += 1;
                    }
                    None if e.is_on() => *dropped = dropped.saturating_add(1),
                    None => *lost_off = true,
                }
            }
            done += len;
            at += i64::from(len);
            if last {
                break;
            }
        }
        *count = made;
        events[..made].copy_from_slice(&stepped[..made]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(s: &mut NoteSlot, frames: usize, notes: &[NoteEvent], how: (bool, bool)) -> Vec<f32> {
        let none = LaneSet::default();
        let mut out = vec![0.0; frames];
        notes.iter().for_each(|e| s.hear(*e));
        let set = NoteSet {
            knob: &|i| crate::instrument_spec("synth").unwrap().params[i].default,
            fx_knob: &|_, _| 12.0,
            moved: true,
            fx_moved: true,
            lanes: &none,
            fx_lanes: &none,
            other_lanes: false,
            other_fx_lanes: false,
            silence: how.0,
            notes_off: how.1,
            bpm: 120.0,
            at: 0,
            rolls: true,
            beats: &|s| Beats::steady(s, 120.0, 4.0),
        };
        s.process(&set, frames, &mut [&mut out]);
        out
    }

    #[test]
    fn a_note_sounds_from_its_frame_on_and_a_jump_ends_it() {
        assert!(NoteSlot::new("kazoo", 48_000.0).is_none());
        let mut s = NoteSlot::new("synth", 48_000.0).unwrap();
        assert!(!s.add_midi_fx("kazoo") && s.add_midi_fx("transpose"));
        let x = play(&mut s, 512, &[NoteEvent::on(64, 60, 100)], (false, false));
        assert!(x[..64].iter().all(|x| *x == 0.0) && x[64..].iter().any(|x| x.abs() > 1e-4));
        assert_eq!((s.held(), s.sounding()), (1, 1));
        let x = play(&mut s, 512, &[], (true, false));
        assert!(s.held() == 0 && x.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn a_flood_of_notes_leaves_none_behind() {
        let mut s = NoteSlot::new("synth", 48_000.0).unwrap();
        let on = |k: usize| NoteEvent::on((k % 512) as u32, (k % 128) as u8, 90);
        let mut all: Vec<_> = (0..3_000).map(on).collect();
        all.extend((0..128).map(|p| NoteEvent::off(9_999, p)));
        play(&mut s, 512, &all, (false, false));
        assert!(s.dropped() > 0 && s.held() == 0);
        // The next block is an ordinary one again.
        play(&mut s, 512, &[NoteEvent::on(0, 60, 90)], (false, false));
        assert_eq!(s.held(), 1);
        play(&mut s, 0, &[NoteEvent::off(0, 60)], (false, false));
        assert_eq!(s.held(), 0, "an empty block's notes count too");
    }
}
