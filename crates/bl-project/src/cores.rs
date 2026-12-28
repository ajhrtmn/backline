//! Several things at the same time, on a computer's cores: what `bl-engine`
//! asks a crew for.

use bl_engine::Crew;
use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// So many threads at most, this one among them.
pub struct Cores(usize);

impl Cores {
    pub fn new(threads: usize) -> Cores {
        Cores(threads.max(1))
    }

    /// Half of what this computer has: the song may play meanwhile.
    pub fn half() -> Cores {
        let all = std::thread::available_parallelism().map_or(1, NonZero::get);
        Cores::new(all / 2)
    }
}

impl Crew for Cores {
    fn all(&self, jobs: &mut [&mut (dyn FnMut() + Send)]) {
        let next = AtomicUsize::new(0);
        let threads = self.0.min(jobs.len());
        let jobs: Vec<_> = jobs.iter_mut().map(Mutex::new).collect();
        // Each is done by whoever comes to it first, and by nobody else.
        let work = || {
            while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                if let Ok(mut job) = job.try_lock() {
                    job();
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 1..threads {
                s.spawn(work);
            }
            work();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_job_is_done_once_however_many_hands_there_are() {
        for threads in [0, 1, 3, 40] {
            let mut done = [0; 17];
            let mut jobs: Vec<_> = done.iter_mut().map(|d| move || *d += 1).collect();
            let mut jobs: Vec<&mut (dyn FnMut() + Send)> =
                jobs.iter_mut().map(|j| j as _).collect();
            Cores::new(threads).all(&mut jobs);
            drop(jobs);
            assert_eq!(done, [1; 17], "{threads}");
        }
        Cores::half().all(&mut []);
    }
}
