//! A plugin's modulators, between the engine and bl-dsp's slots that run
//! them: what each moves, and where every moved setting stands, kept in
//! atomics for the GUI's knobs to show.

use crate::ffi::BridgeModulator;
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
