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

use crate::ffi::BridgeNoteEvent;
use bl_dsp::{Instrument, NoteEvent, MAX_BLOCK, MAX_EVENTS};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

/// Live notes waiting for the audio thread.
const LIVE_QUEUE: usize = 256;

pub struct Instr {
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
}

// SAFETY: `inst` and `scratch` are only used from rt_render (the audio
// thread, one call at a time, as the engine guarantees for a plugin);
// everything other threads touch is atomic.
unsafe impl Sync for Instr {}
unsafe impl Send for Instr {}

pub fn instrument_new(kind: &str, rate: f64) -> Result<Box<Instr>, String> {
    let spec = bl_dsp::instrument_spec(kind).ok_or_else(|| format!("no instrument \"{kind}\""))?;
    let inst =
        bl_dsp::make_instrument(kind, rate).ok_or_else(|| format!("couldn't make \"{kind}\""))?;
    let (live_in, live_out) = rtrb::RingBuffer::new(LIVE_QUEUE);
    Ok(Box::new(Instr {
        live_in: Mutex::new(live_in),
        live_out: UnsafeCell::new(live_out),
        inst: UnsafeCell::new(inst),
        scratch: UnsafeCell::new(vec![NoteEvent::off(0, 0); MAX_EVENTS].into_boxed_slice()),
        values: spec
            .params
            .iter()
            .map(|p| AtomicU32::new(p.default.to_bits()))
            .collect(),
        dirty: AtomicBool::new(true),
        notes_off: AtomicBool::new(false),
        silence: AtomicBool::new(false),
        sounding: AtomicU32::new(0),
        held: AtomicU32::new(0),
        dropped: AtomicU32::new(0),
    }))
}

impl Instr {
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
        let inst = unsafe { &mut *self.inst.get() };
        // SAFETY: as `inst`.
        let scratch = unsafe { &mut *self.scratch.get() };
        if self.dirty.swap(false, Ordering::Acquire) {
            for (i, v) in self.values.iter().enumerate() {
                inst.set(i, f32::from_bits(v.load(Ordering::Relaxed)));
            }
        }
        if self.silence.swap(false, Ordering::Relaxed) {
            inst.silence();
        }
        if self.notes_off.swap(false, Ordering::Relaxed) {
            inst.all_notes_off();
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
        let evs = &mut scratch[..n];
        if !evs.windows(2).all(|w| w[0].frame <= w[1].frame) {
            evs.sort_unstable_by_key(|e| e.frame); // in place, no allocation
        }

        let total = frames as usize;
        if left.is_null() || total == 0 {
            // No audio to write: the notes still count.
            inst.render(evs, &mut []);
        } else {
            let mut done = 0;
            let mut next = 0;
            while done < total {
                let len = (total - done).min(MAX_BLOCK);
                let first = next;
                while next < evs.len() && (evs[next].frame as usize) < done + len {
                    evs[next].frame -= done as u32;
                    next += 1;
                }
                let chunk = &evs[first..next];
                // SAFETY: the caller promises `frames` samples behind each pointer.
                unsafe {
                    let l = std::slice::from_raw_parts_mut(left.add(done), len);
                    if right.is_null() || right == left {
                        inst.render(chunk, &mut [l]);
                    } else {
                        let r = std::slice::from_raw_parts_mut(right.add(done), len);
                        inst.render(chunk, &mut [l, r]);
                    }
                }
                done += len;
            }
        }
        if lost_offs {
            inst.all_notes_off();
        }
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
}
