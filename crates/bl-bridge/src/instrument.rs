//! Instruments for the engine: one per instrument track's slot, made when the
//! engine prepares the track's audio and run on the audio thread by the
//! engine's instrument plugin (engine/src/InstrumentPlugin). What plays is
//! bl-dsp's [`NoteSlot`], the instrument with the MIDI FX before it, the same
//! one our own engine runs; here is what other threads say to it.
//!
//! Settings and the "all notes off" and "silence" requests come through
//! atomics; the audio thread picks them up at its next block. Note events
//! arrive as a slice the engine fills from a fixed array, so nothing here
//! allocates once made.
//!
//! Live notes (musical typing, a MIDI keyboard through the GUI) go in
//! through [`Instr::play_live`], a lock-free queue the audio thread drains
//! at the start of its next block: key-to-sound is at most one block plus
//! the device's own latency.

use crate::clock::SongClock;
use crate::ffi::{BridgeModulator, BridgeNoteEvent};
use crate::lanes::SettingLanes;
use crate::modulation::{targets_of, Shown};
use crate::publish::Published;
use bl_dsp::automation::LaneSet;
use bl_dsp::note_slot::{NoteSet, NoteSlot};
use bl_dsp::NoteEvent;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Live notes waiting for the audio thread.
const LIVE_QUEUE: usize = 256;

/// Settings any thread turns and the audio thread reads.
type Knobs = Box<[AtomicU32]>;

pub struct Instr {
    rate: f64,
    /// Touched only by the audio thread, after creation; the versions of the
    /// lanes it saw last beside it.
    slot: UnsafeCell<(NoteSlot, [u64; 2])>,
    values: Knobs,
    dirty: AtomicBool,
    fx_values: Vec<Knobs>,
    fx_dirty: AtomicBool,
    notes_off: AtomicBool,
    silence: AtomicBool,
    sounding: AtomicU32,
    held: AtomicU32,
    /// Live notes that found the queue full, and those left out of a block.
    refused: AtomicU32,
    dropped: AtomicU32,
    /// Live notes in: the sending side (GUI thread; the lock is never
    /// taken on the audio thread) and the audio thread's side.
    live_in: Mutex<rtrb::Producer<(u8, u8)>>,
    live_out: UnsafeCell<rtrb::Consumer<(u8, u8)>>,
    /// Where the song is, or stands, in frames; whether it moves on with
    /// the block. Audio thread.
    at: AtomicI64,
    rolls: AtomicBool,
    /// The lanes that hold its settings and the MIDI FX's.
    lanes: Arc<Published<LaneSet>>,
    fx_lanes: Arc<Published<LaneSet>>,
    clock: SongClock,
    shown: Shown,
}

// SAFETY: `slot` and `live_out` are only used from rt_render and rt_midi (the
// audio thread, one call at a time, as the engine guarantees for a plugin);
// everything other threads touch is atomic.
unsafe impl Sync for Instr {}
unsafe impl Send for Instr {}

/// MIDI FX alone, for an installed instrument: add them with
/// [`Instr::add_midi_fx`] and run [`Instr::rt_midi`] each block.
pub fn midi_fx_new(rate: f64) -> Box<Instr> {
    make(NoteSlot::fx_only(rate), rate)
}

pub fn instrument_new(kind: &str, rate: f64) -> Result<Box<Instr>, String> {
    let slot = NoteSlot::new(kind, rate).ok_or_else(|| format!("no instrument \"{kind}\""))?;
    Ok(make(slot, rate))
}

fn make(slot: NoteSlot, rate: f64) -> Box<Instr> {
    let (live_in, live_out) = rtrb::RingBuffer::new(LIVE_QUEUE);
    let none = crate::lanes::setting_lanes_new();
    let params = slot.params().iter();
    Box::new(Instr {
        rate,
        values: params
            .map(|p| AtomicU32::new(p.default.to_bits()))
            .collect(),
        shown: Shown::new(slot.params().len()),
        slot: UnsafeCell::new((slot, [0; 2])),
        dirty: AtomicBool::new(true),
        fx_values: Vec::new(),
        fx_dirty: AtomicBool::new(false),
        notes_off: AtomicBool::new(false),
        silence: AtomicBool::new(false),
        sounding: AtomicU32::new(0),
        held: AtomicU32::new(0),
        refused: AtomicU32::new(0),
        dropped: AtomicU32::new(0),
        live_in: Mutex::new(live_in),
        live_out: UnsafeCell::new(live_out),
        at: AtomicI64::new(0),
        rolls: AtomicBool::new(false),
        lanes: none.own,
        fx_lanes: none.fx,
        clock: *crate::clock::song_clock_new(),
    })
}

fn turned(knob: Option<&AtomicU32>) -> f32 {
    knob.map_or(0.0, |v| f32::from_bits(v.load(Ordering::Relaxed)))
}

impl Instr {
    /// Before it plays (not the audio thread): add a MIDI FX after the
    /// ones already added, with its settings in catalogue order.
    pub fn add_midi_fx(&mut self, kind: &str, values: &[f32]) -> Result<(), String> {
        let spec = bl_dsp::midi_fx_spec(kind).ok_or_else(|| format!("no MIDI FX \"{kind}\""))?;
        if !self.slot.get_mut().0.add_midi_fx(kind) {
            return Err(format!("at most {} MIDI FX", bl_dsp::MAX_MIDI_FX));
        }
        let own = |(i, p): (usize, &bl_dsp::ParamSpec)| {
            AtomicU32::new(values.get(i).copied().unwrap_or(p.default).to_bits())
        };
        self.fx_values
            .push(spec.params.iter().enumerate().map(own).collect());
        self.fx_dirty.store(true, Ordering::Release);
        Ok(())
    }

    /// Before it plays: add a modulator.
    pub fn add_modulator(&mut self, m: &BridgeModulator) -> Result<(), String> {
        let slot = &mut self.slot.get_mut().0;
        if slot.add_modulator(&m.kind, &m.values, &targets_of(m)) {
            Ok(())
        } else {
            Err(format!("no modulator \"{}\"", m.kind))
        }
    }

    /// Before it plays: the song's time, for what keeps time with it.
    pub fn set_clock(&mut self, clock: &SongClock) {
        self.clock = *clock.share();
    }

    /// Before it plays: the lanes it and its MIDI FX follow.
    pub fn set_lanes(&mut self, lanes: &SettingLanes) {
        self.lanes = lanes.own.clone();
        self.fx_lanes = lanes.fx.clone();
    }

    /// Audio thread, before a block: where the song is. Stopped, only the
    /// tempo there counts, for MIDI FX timed in beats, and what lanes say.
    pub fn rt_place(&self, sample: i64, playing: bool) {
        self.at
            .store(sample.clamp(-(1 << 52), 1 << 52), Ordering::Relaxed);
        self.rolls.store(playing, Ordering::Relaxed);
    }

    pub fn modulated(&self, index: u32) -> f32 {
        self.shown.position(index)
    }

    /// Any thread: set a MIDI FX's setting, picked up at the next block.
    pub fn set_fx_param(&self, slot: u32, index: u32, value: f32) {
        let knobs = self.fx_values.get(slot as usize);
        if let Some(v) = knobs.and_then(|f| f.get(index as usize)) {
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
        let fits = q.push((pitch.min(127), velocity.min(127))).is_ok();
        if !fits {
            self.refused.fetch_add(1, Ordering::Relaxed);
        }
        fits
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
        let refused = self.refused.load(Ordering::Relaxed);
        self.dropped.load(Ordering::Relaxed).saturating_add(refused)
    }

    /// Audio thread: the block's notes, live ones first, and how all of it
    /// is set, for `play`.
    ///
    /// # Safety
    /// Audio thread only, never two at once.
    unsafe fn rt_block<R>(
        &self,
        events: &[BridgeNoteEvent],
        play: impl FnOnce(&mut NoteSlot, &NoteSet) -> R,
    ) -> R {
        // SAFETY: only the audio thread gets here (see the type's note).
        let (slot, seen) = unsafe { &mut *self.slot.get() };
        // SAFETY: as above.
        let live = unsafe { &mut *self.live_out.get() };
        while let Ok((pitch, velocity)) = live.pop() {
            slot.hear(NoteEvent {
                frame: 0,
                pitch,
                velocity,
            });
        }
        for e in events {
            slot.hear(NoteEvent {
                frame: e.frame,
                pitch: e.pitch,
                velocity: e.velocity,
            });
        }
        let at = self.at.load(Ordering::Relaxed);
        let bpm = match slot.has_midi_fx() {
            true => self.clock.rt_bpm(at as f64 / self.rate) as f32,
            false => 0.0,
        };
        let out = self.fx_lanes.rt_read(|fx_lanes, fx_version| {
            self.lanes.rt_read(|lanes, version| {
                let was = std::mem::replace(seen, [version, fx_version]);
                let set = NoteSet {
                    knob: &|i| turned(self.values.get(i)),
                    fx_knob: &|fx, i| turned(self.fx_values.get(fx).and_then(|v| v.get(i))),
                    moved: self.dirty.swap(false, Ordering::Acquire),
                    fx_moved: self.fx_dirty.swap(false, Ordering::Acquire),
                    lanes,
                    fx_lanes,
                    other_lanes: was[0] != version,
                    other_fx_lanes: was[1] != fx_version,
                    silence: self.silence.swap(false, Ordering::Relaxed),
                    notes_off: self.notes_off.swap(false, Ordering::Relaxed),
                    bpm,
                    at,
                    rolls: self.rolls.load(Ordering::Relaxed),
                    beats: &|s| self.clock.rt_beats(s),
                };
                play(slot, &set)
            })
        });
        self.shown.rt_show(slot.positions());
        self.sounding
            .store(slot.sounding() as u32, Ordering::Relaxed);
        self.held.store(slot.held() as u32, Ordering::Relaxed);
        self.dropped.store(slot.dropped(), Ordering::Relaxed);
        out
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
        let run = |slot: &mut NoteSlot, set: &NoteSet| {
            let (notes, release_first, mut release_after) = slot.through_fx(set, frames as usize);
            let mut count = 0;
            let mut left_out = 0;
            for e in notes {
                match out.get_mut(count) {
                    Some(slot) => {
                        *slot = BridgeNoteEvent {
                            frame: e.frame,
                            pitch: e.pitch,
                            velocity: e.velocity,
                        };
                        count += 1;
                    }
                    None if e.is_on() => left_out += 1,
                    None => release_after = true,
                }
            }
            self.refused.fetch_add(left_out, Ordering::Relaxed);
            crate::ffi::BridgeMidiOut {
                count: count as u32,
                release_first,
                release_after,
            }
        };
        // SAFETY: the caller's promise.
        unsafe { self.rt_block(events, run) }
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
        let n = frames as usize;
        let run = |slot: &mut NoteSlot, set: &NoteSet| {
            if left.is_null() || n == 0 {
                // No audio to write: the notes still count.
                return slot.process(set, n, &mut []);
            }
            // SAFETY: the caller promises `frames` samples behind each pointer.
            unsafe {
                let l = std::slice::from_raw_parts_mut(left, n);
                if right.is_null() || right == left {
                    slot.process(set, n, &mut [l]);
                } else {
                    let r = std::slice::from_raw_parts_mut(right, n);
                    slot.process(set, n, &mut [l, r]);
                }
            }
        };
        // SAFETY: the caller's promise.
        unsafe { self.rt_block(events, run) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_dsp::MAX_EVENTS;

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
