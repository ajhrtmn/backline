//! Real-time-safe metrics and logging.
//!
//! The audio thread may only call the `rt_*` functions. They never allocate,
//! lock, block or do I/O: counters are atomics and events go into a fixed-size
//! lock-free ring. If the ring is full or busy the event is dropped and counted.
//! A background thread drains the ring into `tracing` (log files) and keeps the
//! most recent lines for the diagnostics panel.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed, Ordering::*};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Tracks with per-track CPU slots. More tracks than this still play; they
/// just share the last slot in the diagnostics panel.
pub const MAX_TRACKS: usize = 1024;
const RING_CAPACITY: usize = 4096;
const RECENT_LINES: usize = 500;

/// Events the audio thread can report. `Copy` and fixed-size: no allocation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RtEvent {
    Xrun { at_sample: u64 },
    Overload { load: f32 },
    PluginLatencyChanged { track: u32, samples: u32 },
    DeviceStopped,
}

impl std::fmt::Display for RtEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RtEvent::Xrun { at_sample } => write!(f, "dropout (xrun) at sample {at_sample}"),
            RtEvent::Overload { load } => write!(
                f,
                "audio thread overload: {:.0}% of the buffer",
                load * 100.0
            ),
            RtEvent::PluginLatencyChanged { track, samples } => {
                write!(
                    f,
                    "plugin latency on track {track} changed to {samples} samples"
                )
            }
            RtEvent::DeviceStopped => write!(f, "audio device stopped"),
        }
    }
}

pub struct Metrics {
    xruns: AtomicU64,
    dropped_events: AtomicU64,
    audio_load_bits: AtomicU32,
    audio_load_peak_bits: AtomicU32,
    ui_frame_ms_bits: AtomicU32,
    full_rebuilds: AtomicU64,
    last_rebuild: Mutex<String>,
    track_ns: Box<[AtomicU32]>,
    producer_busy: AtomicBool,
    producer: std::cell::UnsafeCell<rtrb::Producer<RtEvent>>,
    consumer: Mutex<rtrb::Consumer<RtEvent>>,
    recent: Mutex<VecDeque<String>>,
}

// SAFETY: `producer` is only touched while `producer_busy` is held via a
// compare-exchange (a try-lock that never waits), so at most one thread uses it.
unsafe impl Sync for Metrics {}

static METRICS: OnceLock<Metrics> = OnceLock::new();

pub fn metrics() -> &'static Metrics {
    METRICS.get_or_init(|| {
        let (p, c) = rtrb::RingBuffer::new(RING_CAPACITY);
        Metrics {
            xruns: AtomicU64::new(0),
            dropped_events: AtomicU64::new(0),
            audio_load_bits: AtomicU32::new(0),
            audio_load_peak_bits: AtomicU32::new(0),
            ui_frame_ms_bits: AtomicU32::new(0),
            full_rebuilds: AtomicU64::new(0),
            last_rebuild: Mutex::new(String::new()),
            track_ns: (0..MAX_TRACKS).map(|_| AtomicU32::new(0)).collect(),
            producer_busy: AtomicBool::new(false),
            producer: std::cell::UnsafeCell::new(p),
            consumer: Mutex::new(c),
            recent: Mutex::new(VecDeque::with_capacity(RECENT_LINES)),
        }
    })
}

/// Call once, off the audio thread, before audio starts, so the audio thread
/// never pays for initialisation.
pub fn warm_up() {
    let _ = metrics();
}

// ------------------------------------------------------------ audio thread

/// Push an event. Real-time safe: never waits, never allocates.
pub fn rt_event(e: RtEvent) {
    let m = metrics();
    if m.producer_busy
        .compare_exchange(false, true, Acquire, Relaxed)
        .is_err()
    {
        m.dropped_events.fetch_add(1, Relaxed);
        return;
    }
    // SAFETY: we hold `producer_busy`.
    let ok = unsafe { (*m.producer.get()).push(e).is_ok() };
    m.producer_busy.store(false, Release);
    if !ok {
        m.dropped_events.fetch_add(1, Relaxed);
    }
}

pub fn rt_xrun(at_sample: u64) {
    metrics().xruns.fetch_add(1, Relaxed);
    rt_event(RtEvent::Xrun { at_sample });
}

/// Fraction of the buffer period the audio callback used (1.0 = all of it).
pub fn rt_audio_load(load: f32) {
    let m = metrics();
    m.audio_load_bits.store(load.to_bits(), Relaxed);
    let peak = f32::from_bits(m.audio_load_peak_bits.load(Relaxed));
    if load > peak {
        m.audio_load_peak_bits.store(load.to_bits(), Relaxed);
    }
}

/// Time spent processing one track in the last block.
pub fn rt_track_time(track: usize, nanos: u32) {
    let m = metrics();
    let i = track.min(MAX_TRACKS - 1);
    m.track_ns[i].store(nanos, Relaxed);
}

// ------------------------------------------------------------ other threads

pub fn ui_frame_ms(ms: f32) {
    metrics().ui_frame_ms_bits.store(ms.to_bits(), Relaxed);
}

/// The engine's song was built again from nothing instead of step by step
/// (ADR-0010), and why. Counted, and a line in the event log.
pub fn full_rebuild(why: &str) {
    let m = metrics();
    m.full_rebuilds.fetch_add(1, Relaxed);
    *m.last_rebuild.lock().unwrap_or_else(|p| p.into_inner()) = why.to_owned();
    tracing::info!(target: "engine", "full rebuild: {why}");
    remember(format!("engine: full rebuild: {why}"));
}

/// Why the last full rebuild was one ("" before the first).
pub fn last_rebuild_reason() -> String {
    metrics()
        .last_rebuild
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Snapshot {
    pub xruns: u64,
    pub dropped_events: u64,
    pub audio_load: f32,
    pub audio_load_peak: f32,
    pub ui_frame_ms: f32,
    pub full_rebuilds: u64,
}

pub fn snapshot() -> Snapshot {
    let m = metrics();
    Snapshot {
        xruns: m.xruns.load(Relaxed),
        dropped_events: m.dropped_events.load(Relaxed),
        audio_load: f32::from_bits(m.audio_load_bits.load(Relaxed)),
        audio_load_peak: f32::from_bits(m.audio_load_peak_bits.load(Relaxed)),
        ui_frame_ms: f32::from_bits(m.ui_frame_ms_bits.load(Relaxed)),
        full_rebuilds: m.full_rebuilds.load(Relaxed),
    }
}

/// Reset the peak load (the diagnostics panel's "reset" button).
pub fn reset_peak() {
    metrics().audio_load_peak_bits.store(0, Relaxed);
}

pub fn track_times_ns(count: usize) -> Vec<u32> {
    let m = metrics();
    m.track_ns[..count.min(MAX_TRACKS)]
        .iter()
        .map(|a| a.load(Relaxed))
        .collect()
}

/// Move pending audio-thread events into the log and the recent-lines buffer.
/// Returns how many were drained. Called by the drain thread, or by tests.
pub fn drain() -> usize {
    let m = metrics();
    let mut n = 0;
    let mut c = m.consumer.lock().unwrap_or_else(|p| p.into_inner());
    while let Ok(e) = c.pop() {
        match e {
            RtEvent::Xrun { .. } | RtEvent::Overload { .. } => {
                tracing::warn!(target: "audio", "{e}")
            }
            _ => tracing::info!(target: "audio", "{e}"),
        }
        remember(format!("audio: {e}"));
        n += 1;
    }
    n
}

/// Add a line to the diagnostics panel's event log (not for the audio thread).
pub fn remember(line: String) {
    let m = metrics();
    let mut r = m.recent.lock().unwrap_or_else(|p| p.into_inner());
    if r.len() == RECENT_LINES {
        r.pop_front();
    }
    r.push_back(line);
}

/// The most recent event-log lines, oldest first.
pub fn recent(max: usize) -> Vec<String> {
    let r = metrics().recent.lock().unwrap_or_else(|p| p.into_inner());
    r.iter()
        .skip(r.len().saturating_sub(max))
        .cloned()
        .collect()
}

static LOG_GUARD: OnceLock<tracing_appender::non_blocking::WorkerGuard> = OnceLock::new();

/// Start logging to rotating daily files in `dir` (kept for 14 days) and start
/// the thread that drains audio-thread events. Safe to call more than once.
pub fn init_logging(dir: &Path) -> std::io::Result<()> {
    if LOG_GUARD.get().is_some() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("backline")
        .filename_suffix("log")
        .max_log_files(14)
        .build(dir)
        .map_err(std::io::Error::other)?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = tracing_subscriber::EnvFilter::try_from_env("BACKLINE_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(filter)
        .try_init();
    let _ = LOG_GUARD.set(guard);
    warm_up();
    std::thread::Builder::new()
        .name("bl-metrics-drain".into())
        .spawn(|| loop {
            drain();
            std::thread::sleep(Duration::from_millis(50));
        })?;
    tracing::info!("logging started in {}", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_rebuilds_are_counted_with_their_reason() {
        let before = snapshot().full_rebuilds;
        full_rebuild("the tempo changed");
        assert_eq!(snapshot().full_rebuilds, before + 1);
        assert_eq!(last_rebuild_reason(), "the tempo changed");
    }

    // Metrics are process-global, so this is one test that checks in order.
    #[test]
    fn audio_events_reach_the_log() {
        warm_up();
        let before = snapshot().xruns;
        rt_xrun(48_000);
        rt_event(RtEvent::PluginLatencyChanged {
            track: 3,
            samples: 64,
        });
        rt_audio_load(0.42);
        rt_track_time(2, 12_345);
        assert_eq!(snapshot().xruns, before + 1);
        assert!((snapshot().audio_load - 0.42).abs() < 1e-6);
        assert!(drain() >= 2);
        let lines = recent(10);
        assert!(lines
            .iter()
            .any(|l| l.contains("dropout (xrun) at sample 48000")));
        assert!(lines.iter().any(|l| l.contains("track 3 changed to 64")));
        assert_eq!(track_times_ns(3)[2], 12_345);

        // A full ring drops events and counts them instead of blocking.
        let dropped = snapshot().dropped_events;
        for _ in 0..(RING_CAPACITY + 10) {
            rt_event(RtEvent::DeviceStopped);
        }
        assert!(snapshot().dropped_events >= dropped + 10);
        drain();
    }
}
