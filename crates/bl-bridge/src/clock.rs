//! The song's tempo map where the audio thread can read it (M6, ADR-0011):
//! one for the whole song, shared by every plugin that keeps time with it.
//! A new map is put in once; nothing is copied to the plugins, and none of
//! them is asked to look for changes.
//!
//! Reading never waits: the reader counts itself in, follows a pointer and
//! counts itself out. A map that was replaced is let go only off the audio
//! thread, once nobody has been seen reading since.

use crate::EngineSong;
use bl_dsp::Beats;
use bl_model::TempoMap;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A place read on a line is meant to be on it: this many samples cover the
/// last digits of the arithmetic, and are never heard.
const ON_THE_LINE: f64 = 1e-3;

struct Shared {
    now: AtomicPtr<TempoMap>,
    reading: AtomicUsize,
    /// The map `now` points at, last, after any a reader may still hold.
    kept: Mutex<Vec<Arc<TempoMap>>>,
}

pub struct SongClock(Arc<Shared>);

pub fn song_clock_new() -> Box<SongClock> {
    let map = Arc::new(TempoMap::steady(120.0, Default::default(), 48_000));
    Box::new(SongClock(Arc::new(Shared {
        now: AtomicPtr::new(Arc::as_ptr(&map).cast_mut()),
        reading: AtomicUsize::new(0),
        kept: Mutex::new(vec![map]),
    })))
}

impl SongClock {
    /// Another handle on the same clock.
    pub fn share(&self) -> Box<SongClock> {
        Box::new(SongClock(self.0.clone()))
    }

    /// Not the audio thread: keep the time of `song` from here on.
    pub fn follow(&self, song: &EngineSong) {
        self.set(song.tempo_map().clone());
    }

    pub(crate) fn set(&self, map: Arc<TempoMap>) {
        let s = &*self.0;
        let mut kept = s.kept.lock().unwrap_or_else(|e| e.into_inner());
        s.now.store(Arc::as_ptr(&map).cast_mut(), Ordering::SeqCst);
        kept.push(map);
        // Nobody is in now, and whoever comes in later finds the new map.
        if s.reading.load(Ordering::SeqCst) == 0 {
            let old = kept.len() - 1;
            kept.drain(..old);
        }
    }

    /// The map as text, for comparing what the engine holds.
    pub fn describe(&self) -> String {
        self.rt_read(|m| m.changes_text())
    }

    /// Any thread, the audio thread too.
    pub(crate) fn rt_read<R>(&self, f: impl FnOnce(&TempoMap) -> R) -> R {
        let s = &*self.0;
        s.reading.fetch_add(1, Ordering::SeqCst);
        // SAFETY: `set` keeps every map alive that was in `now` while
        // `reading` was above 0, and it is since the line above.
        let out = f(unsafe { &*s.now.load(Ordering::SeqCst) });
        s.reading.fetch_sub(1, Ordering::SeqCst);
        out
    }

    /// The tempo at a time in the song.
    pub(crate) fn rt_bpm(&self, seconds: f64) -> f64 {
        self.rt_read(|m| m.bpm_at(m.quarter(seconds * f64::from(m.rate()) + ON_THE_LINE)))
    }

    /// A time in the song counted in quarter notes and in bars.
    pub(crate) fn rt_beats(&self, seconds: f64) -> Beats {
        self.rt_read(|m| {
            if m.is_steady() || seconds < 0.0 {
                let quarters = seconds * m.start_bpm() / 60.0;
                return Beats {
                    quarters,
                    bars: quarters / m.start_meter().quarters(),
                };
            }
            let quarters = m.quarter(seconds * f64::from(m.rate()) + ON_THE_LINE);
            let b = m.bar_beat(quarters);
            let into = f64::from(b.beat as i32 - 1) + b.part;
            Beats {
                quarters,
                bars: (b.bar - 1) as f64 + into / f64::from(m.meter_of_bar(b.bar).beats),
            }
        })
    }

    /// Around a time in the song, in seconds: the start of its bar and the
    /// next bar line (this one, when it's on one).
    pub(crate) fn rt_bar(&self, seconds: f64) -> (f64, f64) {
        self.rt_read(|m| {
            let rate = f64::from(m.rate());
            let quarter = m.quarter(seconds.max(0.0) * rate + ON_THE_LINE);
            let bar = m.bar_beat(quarter).bar;
            let start = m.frame(m.bar_quarter(bar)) / rate;
            let next = if (seconds - start) * rate <= 2.0 * ON_THE_LINE {
                start
            } else {
                m.frame(m.bar_quarter(bar + 1)) / rate
            };
            (start, next)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{Meter, MeterChange, TempoChange, TempoId};

    fn changing() -> Arc<TempoMap> {
        let t = |id: &str, at, bpm| TempoChange {
            id: TempoId(id.into()),
            at,
            bpm,
            ramp: false,
        };
        let m = |bar, beats, unit| MeterChange {
            bar,
            meter: Meter { beats, unit },
        };
        Arc::new(TempoMap::new(
            48_000,
            vec![t("start", 0, 120.0), t("a", 4 * 960, 60.0)],
            vec![m(1, 4, 4), m(3, 3, 4)],
        ))
    }

    #[test]
    fn beats_and_bars_follow_the_changes() {
        let c = song_clock_new();
        c.set(changing());
        // Bar 2 starts at 2 s, bar 3 (in 3/4) four slow beats later.
        assert_eq!(c.rt_bpm(1.999), 120.0);
        assert_eq!(c.rt_bpm(2.0), 60.0);
        let b = c.rt_beats(7.5);
        assert!((b.quarters - 9.5).abs() < 1e-4 && (b.bars - 2.5).abs() < 1e-4);
        assert!(c.rt_beats(6.0).bars >= 2.0, "a bar starts on its line");
        let (start, next) = c.rt_bar(7.0);
        assert!((start - 6.0).abs() < 1e-9);
        assert!((next - 9.0).abs() < 1e-9);
        assert!((c.rt_bar(6.0).1 - 6.0).abs() < 1e-9, "on it: now");
        assert_eq!(c.rt_beats(-1.0).quarters, -2.0);
    }

    #[test]
    fn maps_are_let_go_and_never_while_one_is_read() {
        let c = song_clock_new();
        let first = changing();
        let seen = Arc::downgrade(&first);
        c.set(first);
        c.rt_read(|_| {
            c.set(changing());
            assert!(seen.upgrade().is_some(), "still being read");
        });
        c.set(changing());
        assert!(seen.upgrade().is_none(), "gone at the next change");
        assert_eq!(c.0.kept.lock().unwrap().len(), 1);
    }

    #[test]
    fn many_threads_read_while_the_tempo_changes() {
        let c = song_clock_new();
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        let b = c.rt_bpm(3.0);
                        assert!((20.0..=999.0).contains(&b), "{b}");
                    }
                });
            }
            for k in 0..20_000 {
                let bpm = 20.0 + f64::from(k % 900);
                c.set(Arc::new(TempoMap::steady(bpm, Meter::default(), 48_000)));
            }
            stop.store(true, Ordering::Relaxed);
        });
        c.set(changing());
        assert_eq!(c.0.kept.lock().unwrap().len(), 1);
    }
}
