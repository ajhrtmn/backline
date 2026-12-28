//! Instruments (bl-dsp) for the engine: one per instrument track's slot,
//! made when the engine prepares the track's audio and run on the audio
//! thread by the engine's instrument plugin (engine/src/InstrumentPlugin).
//!
//! Settings and the "all notes off" and "silence" requests come from other
//! threads through atomics; the audio thread picks them up at its next
//! block. Note events arrive as a slice the engine fills from a fixed
//! array, so nothing here allocates once made. A flood of events past
//! [`bl_dsp::MAX_EVENTS`] drops the extra note-ons (counted); if note-offs
//! had to be dropped too, every note is released at the end of the block,
//! so a flood can never leave a note stuck.
//!
//! Live notes (musical typing, a MIDI keyboard through the GUI) go in
//! through [`Instr::play_live`], a lock-free queue the audio thread drains
//! at the start of its next block: key-to-sound is at most one block plus
//! the device's own latency.
//!
//! An instrument track's MIDI FX run here too, before the instrument, as a
//! bl-dsp [`MidiChain`] made with the instrument (off the audio thread);
//! their settings and the song's tempo arrive through atomics like the
//! instrument's. All notes off and silence reach them first.
//!
//! Automation lanes hold settings of both in steps of 32 frames lined up
//! with the song, as they do for effects (dsp.rs).

use crate::clock::SongClock;
use crate::ffi::{BridgeModulator, BridgeNoteEvent};
use crate::lanes::{Follower, SettingLanes};
use crate::modulation::Modulation;
use bl_dsp::{Instrument, MidiChain, NoteEvent, MAX_BLOCK, MAX_EVENTS};
use bl_play::{fx_and_setting, fx_setting};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::Mutex;

/// Live notes waiting for the audio thread.
const LIVE_QUEUE: usize = 256;

pub struct Instr {
    rate: f64,
    /// Touched only by the audio thread (rt_render), after creation.
    inst: UnsafeCell<Box<dyn Instrument>>,
    /// Audio thread only, like `inst`: this block's events, sorted.
    scratch: UnsafeCell<Box<[NoteEvent]>>,
    values: Box<[AtomicU32]>,
    dirty: AtomicBool,
    notes_off: AtomicBool,
    silence: AtomicBool,
    sounding: AtomicU32,
    held: AtomicU32,
    dropped: AtomicU32,
    /// Live notes in: the sending side (GUI thread; the lock is never
    /// taken on the audio thread) and the audio thread's side.
    live_in: Mutex<rtrb::Producer<(u8, u8)>>,
    live_out: UnsafeCell<rtrb::Consumer<(u8, u8)>>,
    /// MIDI FX before the instrument; audio thread only, like `inst`.
    chain: UnsafeCell<MidiChain>,
    fx_values: Vec<Box<[AtomicU32]>>,
    fx_dirty: AtomicBool,
    /// Where the song is, or stands, in frames; whether it moves on with
    /// the block; and the tempo the MIDI FX were last given (f32 bits).
    /// Audio thread.
    at: AtomicI64,
    rolls: AtomicBool,
    tempo: AtomicU32,
    /// The lanes that hold its settings and the MIDI FX's, and room for the
    /// notes of a block the MIDI FX play in steps. Audio thread only once
    /// it plays, like `inst`.
    follower: UnsafeCell<Follower>,
    fx_follower: UnsafeCell<Follower>,
    stepped: UnsafeCell<Box<[NoteEvent]>>,
    /// What moves the instrument's settings by itself.
    modulation: Modulation,
}

// SAFETY: `inst` and `scratch` are only used from rt_render (the audio
// thread, one call at a time, as the engine guarantees for a plugin);
// everything other threads touch is atomic.
unsafe impl Sync for Instr {}
unsafe impl Send for Instr {}

/// No sound: for MIDI FX in front of an instrument Backline doesn't run
/// (an installed plugin). Counts held notes, for tests.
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

/// MIDI FX alone, for an installed instrument: add them with
/// [`Instr::add_midi_fx`] and run [`Instr::rt_midi`] each block.
pub fn midi_fx_new(rate: f64) -> Box<Instr> {
    make(Box::new(Through { held: [false; 128] }), &[], rate)
}

pub fn instrument_new(kind: &str, rate: f64) -> Result<Box<Instr>, String> {
    let spec = bl_dsp::instrument_spec(kind).ok_or_else(|| format!("no instrument \"{kind}\""))?;
    let inst =
        bl_dsp::make_instrument(kind, rate).ok_or_else(|| format!("couldn't make \"{kind}\""))?;
    Ok(make(inst, spec.params, rate))
}

fn make(inst: Box<dyn Instrument>, params: &'static [bl_dsp::ParamSpec], rate: f64) -> Box<Instr> {
    let (live_in, live_out) = rtrb::RingBuffer::new(LIVE_QUEUE);
    Box::new(Instr {
        rate,
        modulation: Modulation::new(params, rate),
        live_in: Mutex::new(live_in),
        live_out: UnsafeCell::new(live_out),
        inst: UnsafeCell::new(inst),
        scratch: UnsafeCell::new(vec![NoteEvent::off(0, 0); MAX_EVENTS].into_boxed_slice()),
        values: params
            .iter()
            .map(|p| AtomicU32::new(p.default.to_bits()))
            .collect(),
        dirty: AtomicBool::new(true),
        notes_off: AtomicBool::new(false),
        silence: AtomicBool::new(false),
        sounding: AtomicU32::new(0),
        held: AtomicU32::new(0),
        dropped: AtomicU32::new(0),
        chain: UnsafeCell::new(MidiChain::default()),
        fx_values: Vec::new(),
        fx_dirty: AtomicBool::new(false),
        at: AtomicI64::new(0),
        rolls: AtomicBool::new(false),
        tempo: AtomicU32::new(0),
        follower: UnsafeCell::new(Follower::new(rate)),
        fx_follower: UnsafeCell::new(Follower::new(rate)),
        stepped: UnsafeCell::new(vec![NoteEvent::off(0, 0); MAX_EVENTS].into_boxed_slice()),
    })
}

impl Instr {
    /// Before it plays (not the audio thread): add a MIDI FX after the
    /// ones already added, with its settings in catalogue order.
    pub fn add_midi_fx(&mut self, kind: &str, values: &[f32]) -> Result<(), String> {
        let spec = bl_dsp::midi_fx_spec(kind).ok_or_else(|| format!("no MIDI FX \"{kind}\""))?;
        let rate = self.rate;
        let fx =
            bl_dsp::make_midi_fx(kind, rate).ok_or_else(|| format!("couldn't make \"{kind}\""))?;
        if !self.chain.get_mut().push(fx) {
            return Err(format!("at most {} MIDI FX", bl_dsp::MAX_MIDI_FX));
        }
        self.fx_values.push(
            spec.params
                .iter()
                .enumerate()
                .map(|(i, p)| AtomicU32::new(values.get(i).copied().unwrap_or(p.default).to_bits()))
                .collect(),
        );
        self.fx_dirty.store(true, Ordering::Release);
        Ok(())
    }

    /// Before it plays: add a modulator.
    pub fn add_modulator(&mut self, modulator: &BridgeModulator) -> Result<(), String> {
        self.modulation.add(modulator)
    }

    /// Before it plays: the song's time, for what keeps time with it.
    pub fn set_clock(&mut self, clock: &SongClock) {
        self.modulation.set_clock(clock);
    }

    /// Before it plays: the lanes it and its MIDI FX follow.
    pub fn set_lanes(&mut self, lanes: &SettingLanes) {
        self.follower.get_mut().lanes = lanes.own.clone();
        self.fx_follower.get_mut().lanes = lanes.fx.clone();
    }

    /// Audio thread, before a block: where the song is. Stopped, only the
    /// tempo there counts, for MIDI FX timed in beats, and what lanes say.
    pub fn rt_place(&self, sample: i64, playing: bool) {
        self.at
            .store(sample.clamp(-(1 << 52), 1 << 52), Ordering::Relaxed);
        self.rolls.store(playing, Ordering::Relaxed);
        if playing {
            // SAFETY: audio thread, between blocks (see the type's note).
            unsafe { self.modulation.rt_rack() }.place(sample);
        }
    }

    pub fn modulated(&self, index: u32) -> f32 {
        self.modulation.position(index)
    }

    /// Any thread: set a MIDI FX's setting, picked up at the next block.
    pub fn set_fx_param(&self, slot: u32, index: u32, value: f32) {
        if let Some(v) = self
            .fx_values
            .get(slot as usize)
            .and_then(|f| f.get(index as usize))
        {
            v.store(value.to_bits(), Ordering::Relaxed);
            self.fx_dirty.store(true, Ordering::Release);
        }
    }

    /// Any thread: the audio thread picks it up at its next block.
    pub fn set_param(&self, index: u32, value: f32) {
        if let Some(v) = self.values.get(index as usize) {
            v.store(value.to_bits(), Ordering::Relaxed);
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// Any thread: release every note at the next block (transport stop).
    pub fn all_notes_off_soon(&self) {
        self.notes_off.store(true, Ordering::Relaxed);
    }

    /// Any thread: stop every voice at the next block (a jump, panic).
    pub fn silence_soon(&self) {
        self.silence.store(true, Ordering::Relaxed);
    }

    /// Any thread but the audio thread: play (velocity > 0) or release a
    /// note at the start of the next block. Returns false when the queue
    /// is full (the note is dropped and counted).
    pub fn play_live(&self, pitch: u8, velocity: u8) -> bool {
        let mut q = self.live_in.lock().unwrap_or_else(|e| e.into_inner());
        if q.push((pitch.min(127), velocity.min(127))).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    /// Voices sounding after the last block (for tests and the meter).
    pub fn sounding(&self) -> u32 {
        self.sounding.load(Ordering::Relaxed)
    }

    /// Notes held after the last block.
    pub fn held(&self) -> u32 {
        self.held.load(Ordering::Relaxed)
    }

    /// Note-ons dropped because a block carried too many events.
    pub fn dropped_events(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Audio thread: settings, requests, this block's events (live first,
    /// capped, sorted) and the MIDI FX; the notes to play end up in
    /// `scratch[..n]`. Returns `n`, whether every note was released before
    /// them, and whether note-offs were lost (release all after them).
    ///
    /// # Safety
    /// As [`Instr::rt_render`].
    unsafe fn rt_prepare(&self, events: &[BridgeNoteEvent], frames: u32) -> (usize, bool, bool) {
        // SAFETY: only the audio thread gets here (see the type's note).
        let inst = unsafe { &mut *self.inst.get() };
        // SAFETY: as `inst`.
        let scratch = unsafe { &mut *self.scratch.get() };
        // SAFETY: as `inst`.
        let chain = unsafe { &mut *self.chain.get() };
        if !self.fx_values.is_empty() {
            let at = self.at.load(Ordering::Relaxed) as f64 / self.rate;
            let bpm = self.modulation.clock.rt_bpm(at) as f32;
            if self.tempo.swap(bpm.to_bits(), Ordering::Relaxed) != bpm.to_bits() {
                chain.set_tempo(bpm);
            }
        }
        let mut release_first = false;
        if self.silence.swap(false, Ordering::Relaxed) {
            chain.reset();
            inst.silence();
            release_first = true;
        }
        if self.notes_off.swap(false, Ordering::Relaxed) {
            chain.all_notes_off();
            inst.all_notes_off();
            release_first = true;
        }

        // This block's events, capped; note-offs that don't fit release all.
        // Live notes first, at the block's first frame.
        let mut n = 0;
        let mut lost_offs = false;
        // SAFETY: as `inst`.
        let live = unsafe { &mut *self.live_out.get() };
        let live_events =
            std::iter::from_fn(|| live.pop().ok()).map(|(pitch, velocity)| BridgeNoteEvent {
                frame: 0,
                pitch,
                velocity,
            });
        let block: &[BridgeNoteEvent] = events;
        for e in live_events.chain(block.iter().copied()) {
            let ev = NoteEvent {
                frame: e.frame.min(frames.saturating_sub(1)),
                pitch: e.pitch.min(127),
                velocity: e.velocity.min(127),
            };
            if let Some(slot) = scratch.get_mut(n) {
                *slot = ev;
                n += 1;
            } else if ev.is_on() {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            } else {
                lost_offs = true;
            }
        }
        {
            let evs = &mut scratch[..n];
            if !evs.windows(2).all(|w| w[0].frame <= w[1].frame) {
                evs.sort_unstable_by_key(|e| e.frame); // in place, no allocation
            }
        }
        if !chain.is_empty() {
            // The MIDI FX turn this block's notes into the ones to play.
            // SAFETY: as `inst`.
            let lost = unsafe { self.rt_fx(chain, scratch, &mut n, frames) };
            lost_offs |= lost;
        }
        (n, release_first, lost_offs)
    }

    /// Audio thread: `events[..n]` through the MIDI FX, in steps where lanes
    /// move their settings. Returns whether a note-off was lost.
    ///
    /// # Safety
    /// As [`Instr::rt_render`].
    unsafe fn rt_fx(
        &self,
        chain: &mut MidiChain,
        events: &mut [NoteEvent],
        n: &mut usize,
        frames: u32,
    ) -> bool {
        // SAFETY: only the audio thread gets here (see the type's note).
        let follower = unsafe { &mut *self.fx_follower.get() };
        // SAFETY: as above.
        let stepped = unsafe { &mut *self.stepped.get() };
        let lanes = follower.lanes.clone();
        lanes.rt_read(|set, version| {
            let other_lanes = follower.changed(version);
            if self.fx_dirty.swap(false, Ordering::Acquire) || other_lanes {
                for (slot, vals) in self.fx_values.iter().enumerate() {
                    for (i, v) in vals.iter().enumerate() {
                        if follower.reader.value(set, fx_setting(slot, i)).is_none() {
                            chain.set(slot, i, f32::from_bits(v.load(Ordering::Relaxed)));
                        }
                    }
                }
            }
            let mut at = self.at.load(Ordering::Relaxed);
            let rolls = self.rolls.load(Ordering::Relaxed);
            follower.reader.hold(set, at, |k| {
                let (slot, i) = fx_and_setting(k);
                let own = self.fx_values.get(slot).and_then(|v| v.get(i));
                if let Some(v) = own {
                    chain.set(slot, i, f32::from_bits(v.load(Ordering::Relaxed)));
                }
            });
            let moving = rolls && !set.lanes.is_empty();
            let (mut lost, mut made, mut next, mut done) = (false, 0, 0, 0);
            loop {
                let left = frames - done;
                follower.reader.step(set, at, |k, v| {
                    let (slot, i) = fx_and_setting(k);
                    chain.set(slot, i, v);
                });
                let len = if moving && left > 0 {
                    follower.reader.run(set, at, left as usize) as u32
                } else {
                    left
                };
                let last = done + len >= frames;
                let first = next;
                while next < *n && (last || events[next].frame < done + len) {
                    events[next].frame -= done;
                    next += 1;
                }
                let out = chain.process(&events[first..next], len);
                lost |= out.lost_off();
                for e in out.as_slice() {
                    match stepped.get_mut(made) {
                        Some(slot) => {
                            *slot = NoteEvent {
                                frame: e.frame + done,
                                ..*e
                            };
                            made += 1;
                        }
                        None if e.is_on() => {
                            self.dropped.fetch_add(1, Ordering::Relaxed);
                        }
                        None => lost = true,
                    }
                }
                done += len;
                at += i64::from(len);
                if last {
                    break;
                }
            }
            *n = made.min(events.len());
            events[..*n].copy_from_slice(&stepped[..*n]);
            lost
        })
    }

    /// Audio thread, for MIDI FX in front of an instrument Backline doesn't
    /// run: the block's notes through the MIDI FX, into `out` (frame
    /// order). Returns how many, and when every note should be released.
    ///
    /// # Safety
    /// Audio thread only, never two at once.
    pub unsafe fn rt_midi(
        &self,
        events: &[BridgeNoteEvent],
        out: &mut [BridgeNoteEvent],
        frames: u32,
    ) -> crate::ffi::BridgeMidiOut {
        // SAFETY: the caller's promise.
        let (n, release_first, lost_offs) = unsafe { self.rt_prepare(events, frames) };
        // SAFETY: as in rt_prepare.
        let scratch = unsafe { &*self.scratch.get() };
        let mut count = 0;
        let mut release_after = lost_offs;
        for e in &scratch[..n] {
            match out.get_mut(count) {
                Some(slot) => {
                    *slot = BridgeNoteEvent {
                        frame: e.frame,
                        pitch: e.pitch,
                        velocity: e.velocity,
                    };
                    count += 1;
                }
                None if e.is_on() => {
                    self.dropped.fetch_add(1, Ordering::Relaxed);
                }
                None => release_after = true,
            }
        }
        if lost_offs {
            // SAFETY: as in rt_prepare.
            unsafe { &mut *self.chain.get() }.all_notes_off();
        }
        crate::ffi::BridgeMidiOut {
            count: count as u32,
            release_first,
            release_after,
        }
    }

    /// # Safety
    /// Audio thread only, never two at once. `left` (and `right` unless
    /// null) point at `frames` writable samples for the call.
    pub unsafe fn rt_render(
        &self,
        events: &[BridgeNoteEvent],
        left: *mut f32,
        right: *mut f32,
        frames: u32,
    ) {
        // SAFETY: only the audio thread gets here (see the type's note).
        let (n, release_first, lost_offs) = unsafe { self.rt_prepare(events, frames) };
        // SAFETY: as in rt_prepare.
        let inst = unsafe { &mut *self.inst.get() };
        // SAFETY: as `inst`.
        let scratch = unsafe { &mut *self.scratch.get() };
        // SAFETY: as `inst`.
        let chain = unsafe { &mut *self.chain.get() };
        // SAFETY: as `inst`.
        let rack = unsafe { self.modulation.rt_rack() };
        // SAFETY: as `inst`.
        let follower = unsafe { &mut *self.follower.get() };
        let lanes = follower.lanes.clone();
        lanes.rt_read(|set, version| {
            let knob = |i: usize| f32::from_bits(self.values[i].load(Ordering::Relaxed));
            let other_lanes = follower.changed(version);
            if self.dirty.swap(false, Ordering::Acquire) || other_lanes {
                for i in 0..self.values.len() {
                    if follower.reader.value(set, i).is_none() {
                        inst.set(i, knob(i));
                    }
                }
            }
            let rolls = self.rolls.load(Ordering::Relaxed);
            let mut at = self.at.load(Ordering::Relaxed);
            follower.reader.hold(set, at, |i| inst.set(i, knob(i)));
            let held = follower.reader.follows(set);
            if release_first {
                rack.notes_off(); // already applied to the instrument
            }
            let evs = &mut scratch[..n];

            let total = frames as usize;
            if left.is_null() || total == 0 {
                // No audio to write: the notes still count.
                inst.render(evs, &mut []);
            } else {
                let mut done = 0;
                let mut next = 0;
                while done < total {
                    let mut len = if rack.is_empty() {
                        (total - done).min(MAX_BLOCK)
                    } else {
                        rack.step_len(total - done)
                    };
                    if held {
                        follower.reader.step(set, at, |i, v| {
                            if !rack.moves(i) {
                                inst.set(i, v);
                            }
                        });
                        if rolls {
                            len = follower.reader.run(set, at, len);
                        }
                    }
                    let first = next;
                    while next < evs.len() && (evs[next].frame as usize) < done + len {
                        evs[next].frame -= done as u32;
                        next += 1;
                    }
                    let chunk = &evs[first..next];
                    if !rack.is_empty() {
                        for e in chunk {
                            rack.note(e.is_on());
                        }
                        let base = |i: usize| {
                            let lane = follower.reader.value(set, i).filter(|_| held);
                            lane.unwrap_or_else(|| knob(i))
                        };
                        rack.step(
                            len,
                            |s| self.modulation.clock.rt_beats(s),
                            base,
                            |i, v| inst.set(i, v),
                        );
                    }
                    // What it plays is what its modulators hear, a step later.
                    let mut hear = |ch: &[&mut [f32]]| {
                        if !rack.is_empty() {
                            rack.hear(bl_dsp::peak_of(ch), len);
                        }
                    };
                    // SAFETY: the caller promises `frames` samples behind each pointer.
                    unsafe {
                        let l = std::slice::from_raw_parts_mut(left.add(done), len);
                        if right.is_null() || right == left {
                            let mut ch = [l];
                            inst.render(chunk, &mut ch);
                            hear(&ch);
                        } else {
                            let r = std::slice::from_raw_parts_mut(right.add(done), len);
                            let mut ch = [l, r];
                            inst.render(chunk, &mut ch);
                            hear(&ch);
                        }
                    }
                    done += len;
                    if rolls {
                        at += len as i64;
                    }
                }
            }
        });
        if lost_offs {
            chain.all_notes_off();
            inst.all_notes_off();
            rack.notes_off();
        }
        self.modulation.rt_show(rack);
        self.sounding
            .store(inst.sounding() as u32, Ordering::Relaxed);
        self.held.store(inst.held() as u32, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(frame: u32, pitch: u8, velocity: u8) -> BridgeNoteEvent {
        BridgeNoteEvent {
            frame,
            pitch,
            velocity,
        }
    }

    fn render(i: &Instr, events: &[BridgeNoteEvent], frames: usize) -> Vec<f32> {
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        unsafe { i.rt_render(events, l.as_mut_ptr(), r.as_mut_ptr(), frames as u32) };
        l
    }

    #[test]
    fn an_instrument_plays_notes_from_the_engine() {
        let i = instrument_new("synth", 48_000.0).unwrap();
        assert!(instrument_new("kazoo", 48_000.0).is_err());
        let out = render(&i, &[ev(64, 60, 100)], 512);
        assert!(out[..64].iter().all(|v| *v == 0.0));
        assert!(out[64..].iter().any(|v| v.abs() > 1e-4));
        assert_eq!((i.held(), i.sounding()), (1, 1));
        render(&i, &[ev(0, 60, 0)], 512);
        assert_eq!(i.held(), 0);
    }

    #[test]
    fn a_flood_of_events_never_sticks_a_note() {
        let i = instrument_new("synth", 48_000.0).unwrap();
        let mut flood: Vec<BridgeNoteEvent> = (0..MAX_EVENTS as u32)
            .map(|f| ev(f % 256, (f % 128) as u8, 100))
            .collect();
        flood.extend((0..128).map(|p| ev(255, p, 0)));
        render(&i, &flood, 256);
        assert_eq!(i.held(), 0, "lost note-offs release everything");
        let more: Vec<BridgeNoteEvent> = (0..MAX_EVENTS as u32 + 10)
            .map(|_| ev(0, 60, 100))
            .collect();
        render(&i, &more, 64);
        assert_eq!(i.dropped_events(), 10);
    }

    #[test]
    fn out_of_order_and_out_of_range_events_are_tidied() {
        let i = instrument_new("synth", 48_000.0).unwrap();
        render(
            &i,
            &[ev(200, 64, 100), ev(10, 255, 255), ev(9_999, 70, 1)],
            256,
        );
        assert_eq!(i.held(), 3);
        // A long block is split, and its events land in the right part.
        let out = render(&i, &[ev(70_000, 40, 100)], 80_000);
        assert!(out.iter().all(|v| v.is_finite()));
        assert_eq!(i.held(), 4);
    }

    #[test]
    fn a_live_note_sounds_from_the_next_blocks_first_frame() {
        let i = instrument_new("synth", 48_000.0).unwrap();
        assert!(i.play_live(60, 100));
        let out = render(&i, &[], 128);
        assert!(
            out[..3].iter().any(|v| v.abs() > 1e-6),
            "sound in the first frames"
        );
        assert_eq!(i.held(), 1);
        assert!(i.play_live(60, 0));
        render(&i, &[], 128);
        assert_eq!(i.held(), 0);
        // A full queue drops (and counts) rather than blocking.
        let sent = (0..LIVE_QUEUE + 5).filter(|_| i.play_live(61, 100)).count();
        assert_eq!(sent, LIVE_QUEUE);
        assert_eq!(i.dropped_events(), 5);
        render(&i, &[], 128);
        assert!(i.play_live(61, 0));
        render(&i, &[], 128);
        assert_eq!(
            i.held(),
            0,
            "repeats of one pitch take one voice; one off frees it"
        );
    }

    #[test]
    fn midi_fx_change_the_notes_before_the_instrument() {
        let mut i = instrument_new("synth", 48_000.0).unwrap();
        i.add_midi_fx("chord", &[0.0, 0.0]).unwrap();
        assert!(i.add_midi_fx("kazoo", &[]).is_err());
        render(&i, &[ev(0, 60, 100)], 128);
        assert_eq!(i.held(), 3, "one key, a major triad");
        i.set_fx_param(0, 0, 4.0); // power chord now; the held triad still ends
        render(&i, &[ev(0, 60, 0)], 128);
        assert_eq!(i.held(), 0);
        let mut j = instrument_new("synth", 48_000.0).unwrap();
        j.add_midi_fx("arp", &[]).unwrap();
        render(&j, &[ev(0, 60, 100), ev(0, 67, 100)], 128);
        assert_eq!(j.held(), 1, "an arpeggio plays one note at a time");
        j.all_notes_off_soon();
        render(&j, &[], 128);
        assert_eq!(j.held(), 0);
        // The keys are still down, but all notes off forgot them: no restart.
        render(&j, &[], 48_000);
        assert_eq!(j.held(), 0);
        for _ in 0..bl_dsp::MAX_MIDI_FX - 1 {
            j.add_midi_fx("transpose", &[]).unwrap();
        }
        assert!(j.add_midi_fx("transpose", &[]).is_err(), "capped");
        j.set_fx_param(9, 9, 1.0); // ignored
    }

    fn midi(
        i: &Instr,
        events: &[BridgeNoteEvent],
        frames: u32,
    ) -> (Vec<BridgeNoteEvent>, crate::ffi::BridgeMidiOut) {
        let mut out = [ev(0, 0, 0); 16];
        // SAFETY: the test is the only "audio thread".
        let r = unsafe { i.rt_midi(events, &mut out, frames) };
        (out[..r.count as usize].to_vec(), r)
    }

    #[test]
    fn midi_fx_alone_send_their_notes_on_for_an_installed_synth() {
        let mut i = midi_fx_new(48_000.0);
        // No MIDI FX: the notes pass through, in order, clamped to the block.
        let (out, r) = midi(&i, &[ev(9, 60, 100), ev(3, 200, 90), ev(99, 61, 0)], 64);
        assert_eq!(
            out.iter().map(|e| (e.frame, e.pitch)).collect::<Vec<_>>(),
            [(3, 127), (9, 60), (63, 61)]
        );
        assert!(!r.release_first && !r.release_after);
        i.add_midi_fx("chord", &[]).unwrap();
        let (out, _) = midi(&i, &[ev(0, 60, 100)], 64);
        assert!(out.len() >= 3, "a chord from one note: {out:?}");
        assert!(out.iter().all(|e| e.velocity > 0));
        // Stop: every note is released before this block's.
        i.all_notes_off_soon();
        let (_, r) = midi(&i, &[], 64);
        assert!(r.release_first);
        // More notes than the engine's array holds: the rest are released.
        let flood: Vec<_> = (0..40)
            .map(|k| ev(k, 30 + (k % 20) as u8, if k < 20 { 100 } else { 0 }))
            .collect();
        let (out, r) = midi(&i, &flood, 64);
        assert_eq!(out.len(), 16);
        assert!(
            r.release_after,
            "note-offs that didn't fit release everything"
        );
    }

    #[test]
    fn notes_off_and_silence_reach_the_audio_thread() {
        let i = instrument_new("synth", 48_000.0).unwrap();
        render(&i, &[ev(0, 60, 100), ev(0, 64, 100)], 128);
        i.all_notes_off_soon();
        render(&i, &[], 128);
        assert_eq!((i.held(), i.sounding()), (0, 2));
        i.silence_soon();
        render(&i, &[], 128);
        assert_eq!(i.sounding(), 0);
        // No audio buffers: events still apply.
        unsafe {
            i.rt_render(
                &[ev(0, 60, 100)],
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(i.held(), 1);
        i.set_param(999, 1.0); // ignored
        i.set_param(5, f32::NAN); // clamped by the synth
        assert!(render(&i, &[], 256).iter().all(|v| v.is_finite()));
    }

    #[test]
    fn modulated_instruments_never_stick_a_note_or_go_wild() {
        // Every instrument, everything on it moved by every modulator, with
        // jumps, odd block sizes and a jumble of notes (seeded).
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for spec in bl_dsp::INSTRUMENTS {
            let mut i = instrument_new(spec.kind, 48_000.0).unwrap();
            let movable: Vec<u32> = (0..spec.params.len() as u32)
                .filter(|k| spec.params[*k as usize].can_modulate())
                .collect();
            for (k, m) in bl_dsp::MODULATORS.iter().cycle().take(4).enumerate() {
                let mut values = m.defaults();
                if let Some((n, _)) = m.param("trigger") {
                    values[n] = 2.0; // notes
                }
                let targets: Vec<u32> = movable.iter().copied().skip(k * 3).take(8).collect();
                i.add_modulator(&BridgeModulator {
                    kind: m.kind.into(),
                    values,
                    depths: targets
                        .iter()
                        .map(|t| if t % 2 == 0 { 1.0 } else { -1.0 })
                        .collect(),
                    targets,
                })
                .unwrap();
            }
            let clock = crate::clock::song_clock_new();
            let meter = bl_model::Meter { beats: 7, unit: 8 };
            clock.set(bl_model::TempoMap::steady(137.0, meter, 48_000).into());
            i.set_clock(&clock);
            for _ in 0..400 {
                let n = 1 + next(700) as usize;
                let mut events: Vec<_> = (0..next(6))
                    .map(|_| ev(next(n as u64) as u32, next(128) as u8, (next(3) * 60) as u8))
                    .collect();
                events.sort_by_key(|e| e.frame);
                if next(4) > 0 {
                    i.rt_place(next(1 << 40) as i64 - (1 << 39), next(2) == 0);
                }
                let l = render(&i, &events, n);
                assert!(
                    l.iter().all(|x| x.is_finite() && x.abs() < 64.0),
                    "{}",
                    spec.kind
                );
            }
            i.all_notes_off_soon();
            render(&i, &[], 64);
            assert_eq!(i.held(), 0, "{}: a note is stuck", spec.kind);
            i.silence_soon();
            render(&i, &[], 4_800);
            assert_eq!(i.sounding(), 0, "{}", spec.kind);
        }
    }

    #[test]
    fn a_note_sets_off_an_envelope_on_the_instruments_level() {
        // Attack a second long on the level: the note fades in.
        let mut i = instrument_new("keys", 48_000.0).unwrap();
        let spec = bl_dsp::instrument_spec("keys").unwrap();
        let (level, p) = spec.param("level").unwrap();
        let env = bl_dsp::modulator_spec("envelope").unwrap();
        let mut values = env.defaults();
        for (id, v) in [("trigger", 2.0), ("attack", 1_000.0), ("sustain", 100.0)] {
            values[env.param(id).unwrap().0] = v;
        }
        i.add_modulator(&BridgeModulator {
            kind: "envelope".into(),
            values,
            targets: vec![level as u32],
            depths: vec![0.5],
        })
        .unwrap();
        i.set_param(level as u32, p.min);
        render(&i, &[], 4_800);
        assert!(i.modulated(level as u32).abs() < 1e-6, "waiting for a note");
        render(&i, &[ev(100, 60, 100)], 24_000);
        let half = i.modulated(level as u32);
        assert!((half - 0.25).abs() < 0.01, "{half}");
        render(&i, &[], 48_000);
        assert!((i.modulated(level as u32) - 0.5).abs() < 0.001);
        i.all_notes_off_soon();
        render(&i, &[], 48_000);
        assert!(i.modulated(level as u32) < 0.01, "let go");
    }
}
