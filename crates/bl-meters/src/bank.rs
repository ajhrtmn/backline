//! A bank of meters shared by the audio thread, which feeds them, and the
//! GUI, which reads them: one slot per track and one for the master.
//!
//! The audio thread never waits: each slot has a busy flag, and a block that
//! finds its slot busy (being prepared) is skipped. Readings are published
//! through atomics about 30 times a second, so the GUI never locks either.

use crate::{Meter, Reading, FLOOR_DB};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// The most slots a bank holds (tracks and stacks, plus the master).
pub const MAX_SLOTS: usize = 4096;

/// Readings are published this often (the GUI draws at most about this fast).
const PUBLISH_HZ: f64 = 30.0;

const FIELDS: usize = 9;

struct Slot {
    busy: AtomicBool,
    /// Owned by whoever holds `busy`.
    meter: UnsafeCell<Option<Meter>>,
    /// Samples since the last publish, and how many make a publish.
    since: UnsafeCell<u32>,
    every: AtomicU32,
    reset: AtomicBool,
    live: AtomicBool,
    published: [AtomicU64; FIELDS],
}

// SAFETY: `meter` and `since` are only touched by the thread that won `busy`.
unsafe impl Sync for Slot {}

impl Slot {
    fn new() -> Self {
        Slot {
            busy: AtomicBool::new(false),
            meter: UnsafeCell::new(None),
            since: UnsafeCell::new(0),
            every: AtomicU32::new(1600),
            reset: AtomicBool::new(false),
            live: AtomicBool::new(false),
            published: std::array::from_fn(|_| AtomicU64::new(FLOOR_DB.to_bits())),
        }
    }

    fn try_lock(&self) -> bool {
        self.busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    }

    fn unlock(&self) {
        self.busy.store(false, Ordering::Release);
    }

    fn publish(&self, r: &Reading) {
        let v = [
            r.peak_db,
            r.peak_hold_db,
            r.rms_db,
            r.true_peak_db,
            r.true_peak_max_db,
            r.momentary_lufs,
            r.short_term_lufs,
            r.integrated_lufs,
            r.range_lu,
        ];
        for (a, x) in self.published.iter().zip(v) {
            a.store(x.to_bits(), Ordering::Relaxed);
        }
        self.live.store(true, Ordering::Release);
    }
}

pub struct MeterBank {
    slots: Box<[Slot]>,
}

impl MeterBank {
    /// A bank of `slots` meters (at most [`MAX_SLOTS`]); none measures until
    /// it is prepared.
    pub fn new(slots: usize) -> Self {
        MeterBank {
            slots: (0..slots.min(MAX_SLOTS)).map(|_| Slot::new()).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Make slot `slot` measure `channels` channels at `rate` Hz. Allocates:
    /// call when the audio for this slot is being set up, not while it plays.
    /// Waits (briefly) if the audio thread is in the middle of a block.
    pub fn prepare(&self, slot: usize, rate: f64, channels: usize, true_peak: bool) {
        let Some(s) = self.slots.get(slot) else {
            return;
        };
        let mut m = if true_peak {
            Meter::new(rate, channels)
        } else {
            Meter::strip(rate, channels)
        };
        m.true_peak_on = true_peak;
        let every = (crate::clamp_setup(rate, channels).0 / PUBLISH_HZ)
            .round()
            .clamp(1.0, u32::MAX as f64) as u32;
        while !s.try_lock() {
            std::hint::spin_loop();
        }
        // SAFETY: we hold `busy`.
        unsafe {
            *s.meter.get() = Some(m);
            *s.since.get() = 0;
        }
        s.every.store(every, Ordering::Relaxed);
        s.unlock();
    }

    /// Audio thread: measure one block for slot `slot`. Never blocks or
    /// allocates; a slot being prepared skips the block.
    pub fn process(&self, slot: usize, channels: &[&[f32]]) {
        let Some(s) = self.slots.get(slot) else {
            return;
        };
        if !s.try_lock() {
            return;
        }
        // SAFETY: we hold `busy`.
        let (meter, since) = unsafe { (&mut *s.meter.get(), &mut *s.since.get()) };
        if let Some(m) = meter {
            if s.reset.swap(false, Ordering::Relaxed) {
                m.reset();
            }
            m.process(channels);
            let n = channels.iter().map(|c| c.len()).min().unwrap_or(0) as u32;
            *since = since.saturating_add(n);
            if *since >= s.every.load(Ordering::Relaxed) {
                *since = 0;
                s.publish(&m.reading());
            }
        }
        s.unlock();
    }

    /// The latest published reading for slot `slot`, or `None` if it hasn't
    /// measured anything yet.
    pub fn reading(&self, slot: usize) -> Option<Reading> {
        let s = self.slots.get(slot)?;
        if !s.live.load(Ordering::Acquire) {
            return None;
        }
        let v: [f64; FIELDS] =
            std::array::from_fn(|i| f64::from_bits(s.published[i].load(Ordering::Relaxed)));
        Some(Reading {
            peak_db: v[0],
            peak_hold_db: v[1],
            rms_db: v[2],
            true_peak_db: v[3],
            true_peak_max_db: v[4],
            momentary_lufs: v[5],
            short_term_lufs: v[6],
            integrated_lufs: v[7],
            range_lu: v[8],
        })
    }

    /// Forget peaks, holds and integrated loudness everywhere (done by the
    /// audio thread at its next block, so it never waits).
    pub fn reset_all(&self) {
        for s in self.slots.iter() {
            s.reset.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, amp: f32) -> Vec<f32> {
        (0..n).map(|i| amp * (i as f32 * 0.0577).sin()).collect()
    }

    #[test]
    fn a_prepared_slot_measures_and_publishes() {
        let bank = MeterBank::new(3);
        assert_eq!(bank.reading(1), None, "nothing before it measures");
        bank.prepare(1, 48_000.0, 2, false);
        let x = tone(512, 0.5);
        for _ in 0..200 {
            bank.process(1, &[&x, &x]);
        }
        let r = bank.reading(1).expect("published");
        assert!((r.peak_db - (-6.02)).abs() < 0.2, "{r:?}");
        assert!(r.momentary_lufs > -20.0 && r.momentary_lufs < 0.0, "{r:?}");
        assert_eq!(bank.reading(0), None, "other slots untouched");
    }

    #[test]
    fn unknown_slots_and_unprepared_ones_are_ignored() {
        let bank = MeterBank::new(2);
        let x = tone(64, 1.0);
        bank.process(7, &[&x]);
        bank.process(0, &[&x]);
        bank.prepare(99, 48_000.0, 2, true);
        assert_eq!(bank.reading(0), None);
        assert_eq!(bank.reading(99), None);
        assert_eq!(MeterBank::new(usize::MAX).len(), MAX_SLOTS);
    }

    #[test]
    fn reset_is_done_by_the_audio_thread_at_its_next_block() {
        let bank = MeterBank::new(1);
        bank.prepare(0, 48_000.0, 1, true);
        let loud = tone(4800, 0.9);
        let quiet = vec![0.0f32; 4800];
        bank.process(0, &[&loud]);
        bank.reset_all();
        for _ in 0..20 {
            bank.process(0, &[&quiet]);
        }
        let r = bank.reading(0).unwrap();
        assert!(
            r.true_peak_max_db < -100.0,
            "the old peak was forgotten: {r:?}"
        );
    }

    #[test]
    fn the_gui_reads_while_the_audio_thread_writes() {
        use std::sync::Arc;
        let bank = Arc::new(MeterBank::new(4));
        for s in 0..4 {
            bank.prepare(s, 48_000.0, 2, s == 3);
        }
        let audio = {
            let bank = bank.clone();
            std::thread::spawn(move || {
                let x = tone(256, 0.25);
                for i in 0..4000 {
                    bank.process(i % 4, &[&x, &x]);
                }
            })
        };
        for _ in 0..2000 {
            for s in 0..4 {
                if let Some(r) = bank.reading(s) {
                    assert!(r.peak_db.is_finite());
                }
            }
            bank.prepare(2, 44_100.0, 2, false); // the message thread re-preparing mid-play
        }
        audio.join().unwrap();
    }
}
