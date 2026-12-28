//! A plugin's modulators for the engine: a bl-dsp [`ModRack`] set up before
//! the plugin plays, stepped by whoever runs the plugin on the audio
//! thread, with where each moved setting stands kept in atomics for the
//! GUI's knobs to show.

use crate::clock::{song_clock_new, SongClock};
use crate::ffi::BridgeModulator;
use bl_dsp::{ModRack, ParamSpec};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU32, Ordering};

/// Shown for a setting nothing moves.
const NOT_MOVED: f32 = -1.0;

/// Where each setting of a plugin stands on its travel, by index, for any
/// thread to see.
pub(crate) struct Shown(Box<[AtomicU32]>);

impl Shown {
    pub(crate) fn new(settings: usize) -> Shown {
        let still = |_| AtomicU32::new(NOT_MOVED.to_bits());
        Shown((0..settings).map(still).collect())
    }

    /// Audio thread, after a block: let the GUI see where things stand.
    pub(crate) fn rt_show(&self, moved: impl Iterator<Item = (usize, f32)>) {
        for (i, pos) in moved {
            if let Some(s) = self.0.get(i) {
                s.store(pos.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Any thread: where setting `index` stands on its travel (0..=1), or
    /// -1 if nothing moves it.
    pub(crate) fn position(&self, index: u32) -> f32 {
        self.0
            .get(index as usize)
            .map_or(NOT_MOVED, |s| f32::from_bits(s.load(Ordering::Relaxed)))
    }
}

/// The settings a modulator moves, and how far each.
pub(crate) fn targets_of(m: &BridgeModulator) -> Vec<(usize, f32)> {
    m.targets
        .iter()
        .zip(&m.depths)
        .take(bl_model::MAX_MOD_TARGETS)
        .map(|(i, d)| (*i as usize, *d))
        .collect()
}

pub(crate) struct Modulation {
    params: &'static [ParamSpec],
    /// Touched only by the audio thread once the plugin plays.
    rack: UnsafeCell<ModRack>,
    /// The song's time, for lengths in notes and bars.
    pub(crate) clock: SongClock,
    shown: Shown,
}

// SAFETY: `rack` is only used through `rt_rack`, whose caller promises to be
// the audio thread, one call at a time; everything else shared is atomic.
unsafe impl Sync for Modulation {}
unsafe impl Send for Modulation {}

impl Modulation {
    pub(crate) fn new(params: &'static [ParamSpec], rate: f64) -> Self {
        Modulation {
            params,
            rack: UnsafeCell::new(ModRack::new(rate)),
            clock: *song_clock_new(),
            shown: Shown::new(params.len()),
        }
    }

    /// Before it plays (allocates).
    pub(crate) fn add(&mut self, m: &BridgeModulator) -> Result<(), String> {
        let rack = self.rack.get_mut();
        if rack.add(self.params, &m.kind, &m.values, &targets_of(m)) {
            Ok(())
        } else {
            Err(format!("no modulator \"{}\"", m.kind))
        }
    }

    /// Before it plays: the clock to keep time with.
    pub(crate) fn set_clock(&mut self, clock: &SongClock) {
        self.clock = *clock.share();
    }

    /// # Safety
    /// Audio thread only, and no other reference from this may be alive.
    #[allow(clippy::mut_from_ref)]
    pub(crate) unsafe fn rt_rack(&self) -> &mut ModRack {
        // SAFETY: the caller's promise.
        unsafe { &mut *self.rack.get() }
    }

    /// Audio thread, after a block: let the GUI see where things stand.
    pub(crate) fn rt_show(&self, rack: &ModRack) {
        self.shown.rt_show(rack.positions());
    }

    pub(crate) fn position(&self, index: u32) -> f32 {
        self.shown.position(index)
    }
}
