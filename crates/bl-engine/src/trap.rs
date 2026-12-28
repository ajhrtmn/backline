//! Catches the audio path asking for memory. Whoever has a deadline mustn't:
//! the answer can take as long as it likes.
//!
//! A program that wants to know puts this in front of its allocator:
//!
//! ```ignore
//! #[global_allocator]
//! static MEMORY: bl_engine::Trap = bl_engine::Trap;
//! ```
//!
//! Then, in a debug build, [`crate::Engine::play`] panics if it asked for
//! memory or gave any back, and shows where. Optimised, both cost nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// This thread is on the audio path.
    static ON_IT: Cell<bool> = const { Cell::new(false) };
    /// How often it asked, there.
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

/// See the module.
pub struct Trap;

fn asked() {
    if !cfg!(debug_assertions) || !ON_IT.try_with(Cell::get).unwrap_or(false) {
        return;
    }
    let before = ASKED.try_with(|a| a.replace(a.get() + 1)).unwrap_or(1);
    if before == 0 {
        // The first time it says where. That takes memory itself.
        let _ = ON_IT.try_with(|o| o.set(false));
        eprintln!("{}", std::backtrace::Backtrace::force_capture());
        let _ = ON_IT.try_with(|o| o.set(true));
    }
}

// SAFETY: every request goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Trap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        asked();
        // SAFETY: the caller's promise, handed on.
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        asked();
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        asked();
        // SAFETY: as above.
        unsafe { System.realloc(p, l, new) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        asked();
        // SAFETY: as above.
        unsafe { System.dealloc(p, l) }
    }
}

/// Run `f` as the audio path.
pub(crate) fn on_the_audio_path<R>(f: impl FnOnce() -> R) -> R {
    if !cfg!(debug_assertions) {
        return f();
    }
    let before = ASKED.with(Cell::get);
    let outer = ON_IT.with(|o| o.replace(true));
    let done = f();
    ON_IT.with(|o| o.set(outer));
    let times = ASKED.with(Cell::get) - before;
    assert!(times == 0, "the audio path asked for memory {times} times");
    done
}
