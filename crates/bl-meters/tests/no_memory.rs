//! A meter is measured and reset by the audio thread, which mustn't wait for
//! memory. In a file of its own: other tests' requests would count here.

use bl_meters::Meter;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;
thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });

// SAFETY: every request goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|a| a.set(a.get() + 1));
        // SAFETY: the caller's promise, handed on.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let _ = ASKED.try_with(|a| a.set(a.get() + 1));
        // SAFETY: as above.
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting;

#[test]
fn a_reset_takes_no_memory_and_leaves_the_meter_as_new() {
    let new = || {
        let mut m = Meter::new(48_000.0, 2);
        m.true_peak_on = true;
        m
    };
    let mut m = new();
    let x: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin()).collect();
    let mut fresh = new();
    let before = ASKED.with(Cell::get);
    for b in x.chunks(480) {
        m.process(&[b, b]);
    }
    m.reset();
    assert_eq!(ASKED.with(Cell::get), before);
    // As if it had heard nothing before.
    for b in x.chunks(480).take(50) {
        m.process(&[b, b]);
        fresh.process(&[b, b]);
    }
    let read = |m: &Meter| {
        (
            m.level.peak_db(),
            m.level.rms_db(),
            m.loudness.momentary(),
            m.loudness.integrated(),
            m.true_peak.max_db(),
        )
    };
    assert_eq!(read(&m), read(&fresh));
}
