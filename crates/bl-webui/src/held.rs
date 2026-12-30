//! The system's allocator with a count of what each thread holds, so that a
//! test can say "nothing is left over" to the byte. For tests only.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static HELD: Cell<i64> = const { Cell::new(0) };
}

pub struct Counted;

fn count(bytes: i64) {
    // A thread that's ending has nothing to count with any more.
    let _ = HELD.try_with(|h| h.set(h.get() + bytes));
}

/// What this thread has asked for and not given back, in bytes.
pub fn held() -> i64 {
    HELD.with(Cell::get)
}

// SAFETY: every request goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(l.size() as i64);
        // SAFETY: the caller's promise, handed on.
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(l.size() as i64);
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        count(new as i64 - l.size() as i64);
        // SAFETY: as above.
        unsafe { System.realloc(p, l, new) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count(-(l.size() as i64));
        // SAFETY: as above.
        unsafe { System.dealloc(p, l) }
    }
}
