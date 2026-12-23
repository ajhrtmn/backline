//! A value the audio thread can read while others replace it: the song's
//! tempo map, a plugin's lanes, a fader's gains.
//!
//! Reading never waits: the reader counts itself in, follows a pointer and
//! counts itself out. A value that was replaced is let go only off the audio
//! thread, once nobody has been seen reading since.

use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

pub(crate) struct Published<T> {
    now: AtomicPtr<T>,
    reading: AtomicUsize,
    version: AtomicU64,
    /// What `now` points at, last, after any a reader may still hold.
    kept: Mutex<Vec<Arc<T>>>,
}

impl<T> Published<T> {
    pub(crate) fn new(value: Arc<T>) -> Published<T> {
        Published {
            now: AtomicPtr::new(Arc::as_ptr(&value).cast_mut()),
            reading: AtomicUsize::new(0),
            version: AtomicU64::new(1),
            kept: Mutex::new(vec![value]),
        }
    }

    /// Not the audio thread: this from here on.
    pub(crate) fn set(&self, value: Arc<T>) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        self.now
            .store(Arc::as_ptr(&value).cast_mut(), Ordering::SeqCst);
        self.version.fetch_add(1, Ordering::SeqCst);
        kept.push(value);
        // Nobody is in now, and whoever comes in later finds the new one.
        if self.reading.load(Ordering::SeqCst) == 0 {
            let old = kept.len() - 1;
            kept.drain(..old);
        }
    }

    /// Any thread, the audio thread too. `f` also gets a number that isn't
    /// what it was if the value was replaced since; read before the value,
    /// so a change is never missed (it may be told twice).
    pub(crate) fn rt_read<R>(&self, f: impl FnOnce(&T, u64) -> R) -> R {
        self.reading.fetch_add(1, Ordering::SeqCst);
        let version = self.version.load(Ordering::SeqCst);
        // SAFETY: `set` keeps every value alive that was in `now` while
        // `reading` was above 0, and it is since the line above.
        let out = f(unsafe { &*self.now.load(Ordering::SeqCst) }, version);
        self.reading.fetch_sub(1, Ordering::SeqCst);
        out
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.kept.lock().unwrap().len()
    }
}
