//! The guard for ears and speakers across the bridge (alpha piece 2).
//!
//! [`Ears`] is what the sound goes through last, right at the device: the
//! guard, the listening level and the test tone (`bl_dsp::guard`). Nothing
//! that's rendered goes through it. Each strip has a [`StripGuard`] before its
//! sends, for what isn't sound at all: that would stay in every reverb and
//! filter it reached. When one shuts, [`Project::who_was_it`] says which track
//! did it and mutes it, by the same command as a hand would.

use crate::ffi::BridgeBlame;
use crate::{EngineSong, Project};
use bl_dsp::guard::{Guard, Listening, DEVICE_CEILING, STRIP_CEILING};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// More channels than any device has.
const MOST_CHANNELS: usize = 256;
/// While something is shut, how often to look again at who it is: a mute
/// takes a moment, and somebody may unmute what's still wrong.
const AGAIN_MS: i64 = 500;
/// A plugin that made what isn't a number is watched for as long after.
const SICK_MS: i64 = 1_000;
/// The test tone: 440 Hz at -14 dB for a second, with soft ends.
const TONE: (f64, f32) = (440.0, 0.2);
const TONE_EDGE_S: f64 = 0.01;

/// The audio thread's own.
struct End {
    rate: f64,
    guard: Guard,
    level: Listening,
    /// Frames of the test tone played, or none.
    tone: Option<u32>,
}

/// What any thread may read.
#[derive(Default)]
struct Shared {
    /// How many guards are shut now, the device's among them.
    shut: AtomicU32,
    /// Goes up each time one shuts.
    times: AtomicU32,
}

#[derive(Default)]
struct Told {
    looked: Option<i64>,
    /// When a plugin last made what isn't a number.
    sick: Option<i64>,
    times: u32,
    /// Said once, until it's heard again.
    master: bool,
    mix: bool,
}

struct Inner {
    /// Audio thread only.
    end: UnsafeCell<End>,
    shared: Arc<Shared>,
    device_shut: AtomicBool,
    /// Linear gain, f32 bits.
    level: AtomicU32,
    tone: AtomicBool,
    told: Mutex<Told>,
}

// SAFETY: `end` is touched only in `rt_hear`, by the device's one thread; the
// rest is atomic or behind a lock the audio thread never takes.
unsafe impl Sync for Inner {}
unsafe impl Send for Inner {}

pub struct Ears(Arc<Inner>);

pub fn ears_new() -> Box<Ears> {
    let (rate, level) = (48_000.0, 1.0f32);
    Box::new(Ears(Arc::new(Inner {
        end: UnsafeCell::new(End {
            rate,
            guard: Guard::new(rate, DEVICE_CEILING),
            level: Listening::new(rate, level),
            tone: None,
        }),
        shared: Arc::default(),
        device_shut: AtomicBool::new(false),
        level: AtomicU32::new(level.to_bits()),
        tone: AtomicBool::new(false),
        told: Mutex::default(),
    })))
}

impl Ears {
    pub fn share(&self) -> Box<Ears> {
        Box::new(Ears(self.0.clone()))
    }

    /// The listening level as a linear gain, 0 to 1.
    pub fn set_level(&self, gain: f32) {
        self.0.level.store(gain.to_bits(), Relaxed);
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.0.level.load(Relaxed))
    }

    /// The test tone, through the listening level like everything else.
    pub fn play_tone(&self) {
        self.0.tone.store(true, Relaxed);
    }

    /// Whether the guard at the device keeps everything out now.
    pub fn is_shut(&self) -> bool {
        self.0.device_shut.load(Relaxed)
    }

    /// Something is shut, or a plugin just made what isn't a number (`sick`:
    /// the engine silences that by itself), and it's time to ask who it was.
    pub fn wants_a_look(&self, now_ms: i64, sick: bool) -> bool {
        let shared = &self.0.shared;
        let times = shared.times.load(Relaxed);
        let mut told = self.told();
        if sick {
            told.sick = Some(now_ms);
        }
        let well = |at: i64| !(0..SICK_MS).contains(&now_ms.saturating_sub(at));
        let nothing = shared.shut.load(Relaxed) == 0 && told.sick.is_none_or(well);
        if nothing && told.times == times {
            if told.looked.is_some() {
                *told = Told {
                    times,
                    ..Told::default()
                };
            }
            return false;
        }
        let waited = |at: i64| !(0..AGAIN_MS).contains(&now_ms.saturating_sub(at));
        told.times != times || told.looked.is_none_or(waited)
    }

    fn told(&self) -> std::sync::MutexGuard<'_, Told> {
        self.0.told.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The last of everything, in place: `channels` are the addresses of the
    /// device's channels, 0 for one that's switched off.
    ///
    /// # Safety
    /// The device's audio thread only. Each address that isn't 0 is that of
    /// `frames` writable samples, no two the same.
    pub unsafe fn rt_hear(&self, channels: &[usize], frames: u32, rate: f64) {
        // SAFETY: only the device's thread gets here.
        let end = unsafe { &mut *self.0.end.get() };
        let gain = f32::from_bits(self.0.level.load(Relaxed));
        if end.rate != rate && rate.is_finite() {
            // None of these allocate.
            end.rate = rate;
            end.guard = Guard::new(rate, DEVICE_CEILING);
            end.level = Listening::new(rate, gain);
            end.tone = None;
            self.told_apart(false, false);
        }
        end.level.set(gain);
        let mut ch: [&mut [f32]; MOST_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
        let mut n = 0;
        for &at in channels.iter().filter(|&&at| at != 0) {
            // SAFETY: the caller's promise.
            let c = unsafe { std::slice::from_raw_parts_mut(at as *mut f32, frames as usize) };
            match ch.get_mut(n) {
                Some(place) => {
                    *place = c;
                    n += 1;
                }
                // Never unguarded.
                None => c.fill(0.0),
            }
        }
        let ch = &mut ch[..n];
        if self.0.tone.swap(false, Relaxed) {
            end.tone = Some(0);
        }
        if let Some(from) = end.tone {
            end.tone = tone(ch, from, rate);
        }
        let shut = end.guard.process(ch);
        end.level.process(ch);
        self.told_apart(shut, end.guard.is_shut());
    }

    /// Count the device's guard in, or out again.
    fn told_apart(&self, shut: bool, is_shut: bool) {
        count(&self.0.shared, &self.0.device_shut, shut, is_shut);
    }

    /// A guard for one strip.
    pub fn strip(&self) -> Box<StripGuard> {
        Box::new(StripGuard {
            guard: UnsafeCell::new((48_000.0, Guard::new(48_000.0, STRIP_CEILING))),
            shared: self.0.shared.clone(),
            shut: AtomicBool::new(false),
        })
    }
}

fn count(shared: &Shared, mine: &AtomicBool, shut: bool, is_shut: bool) {
    if mine.load(Relaxed) != is_shut {
        mine.store(is_shut, Relaxed);
        if is_shut {
            shared.shut.fetch_add(1, Relaxed);
        } else {
            shared.shut.fetch_sub(1, Relaxed);
        }
    }
    if shut {
        shared.times.fetch_add(1, Relaxed);
    }
}

/// The tone from frame `from` on, over what's there; where it goes on.
fn tone(ch: &mut [&mut [f32]], from: u32, rate: f64) -> Option<u32> {
    let (hz, gain) = TONE;
    let long = rate.max(1.0);
    let n = ch.iter().map(|c| c.len()).min().unwrap_or(0);
    for i in 0..n {
        let at = f64::from(from) + i as f64;
        if at >= long {
            return None;
        }
        let edge = (at.min(long - at) / (TONE_EDGE_S * rate)).clamp(0.0, 1.0) as f32;
        let x = (at * hz / rate * std::f64::consts::TAU).sin() as f32 * gain * edge;
        ch.iter_mut().for_each(|c| c[i] += x);
    }
    Some(from.saturating_add(n as u32))
}

/// See the module. One wherever a strip's sound first leaves its plugins.
pub struct StripGuard {
    /// Audio thread only: the rate it's for, and the guard.
    guard: UnsafeCell<(f64, Guard)>,
    shared: Arc<Shared>,
    shut: AtomicBool,
}

// SAFETY: `guard` is touched only in `rt_check`, by one audio thread at a
// time, as the engine guarantees for a plugin; the rest is atomic.
unsafe impl Sync for StripGuard {}
unsafe impl Send for StripGuard {}

impl StripGuard {
    pub fn is_shut(&self) -> bool {
        self.shut.load(Relaxed)
    }

    /// One block, in place.
    ///
    /// # Safety
    /// Audio thread only, never two at once. `left` (and `right` unless null
    /// or the same) point at `frames` writable samples for the call.
    pub unsafe fn rt_check(&self, left: *mut f32, right: *mut f32, frames: u32, rate: f64) {
        if left.is_null() || frames == 0 {
            return;
        }
        // SAFETY: see above.
        let (made_for, guard) = unsafe { &mut *self.guard.get() };
        if *made_for != rate && rate.is_finite() {
            (*made_for, *guard) = (rate, Guard::new(rate, STRIP_CEILING));
        }
        // SAFETY: the caller promises `frames` samples behind each.
        let shut = unsafe {
            let l = std::slice::from_raw_parts_mut(left, frames as usize);
            if right.is_null() || right == left {
                guard.process(&mut [l])
            } else {
                let r = std::slice::from_raw_parts_mut(right, frames as usize);
                guard.process(&mut [l, r])
            }
        };
        count(&self.shared, &self.shut, shut, guard.is_shut());
    }
}

impl Drop for StripGuard {
    fn drop(&mut self) {
        if *self.shut.get_mut() {
            self.shared.shut.fetch_sub(1, Relaxed);
        }
    }
}

const FIND_IT: &str = "Turn its plugins off one at a time to find which one it is, then unmute it.";

impl Project {
    /// After [`Ears::wants_a_look`]: which tracks made something shut, by
    /// the engine's song, how loud each row was just now (dB) and which rows'
    /// guards are shut, the master's last. They're muted, as one would by hand.
    pub fn who_was_it(
        &mut self,
        ears: &Ears,
        song: &EngineSong,
        peaks: &[f64],
        shut: &[bool],
        now_ms: i64,
    ) -> BridgeBlame {
        let rows = song.core.rows();
        let is_shut = |i: usize| shut.get(i).copied().unwrap_or(false);
        let mut said = Vec::new();
        let mut muted = false;
        let mut found: Vec<(usize, bool)> = (0..rows.len())
            .filter(|&i| is_shut(i))
            .map(|i| (i, false))
            .collect();
        let mut told = ears.told();
        told.looked = Some(now_ms);
        told.times = ears.0.shared.times.load(Relaxed);
        if ears.is_shut() {
            match song.core.loudest_source(peaks) {
                Some(i) if found.iter().any(|f| f.0 == i) => {}
                Some(i) => found.push((i, true)),
                None if !std::mem::replace(&mut told.mix, true) => said.push(
                    "Everything together is more than 18 dB too loud, so it's silent to protect \
                     your ears. Turn the tracks or the master down, or the master's plugins off: \
                     the sound comes back by itself."
                        .to_owned(),
                ),
                None => {}
            }
        } else {
            told.mix = false;
        }
        if !is_shut(rows.len()) {
            told.master = false;
        } else if !std::mem::replace(&mut told.master, true) {
            said.push(
                "A plugin on the master makes something that isn't sound, so nothing is heard. \
                 Turn the master's plugins off one at a time: the sound comes back by itself."
                    .to_owned(),
            );
        }
        drop(told);
        // The engine can be a moment behind the song.
        found.retain(|&(i, _)| !rows[i].mute);
        for (i, loud) in found {
            let n = &rows[i];
            let now = self.model().snapshot();
            let Some(there) = now.find(n.id) else {
                continue;
            };
            if there.mute {
                continue;
            }
            let name = there.name.clone();
            match self.run_command(&format!("mute {} on", n.id), now_ms) {
                Ok(_) => {
                    muted = true;
                    let what = if loud {
                        "suddenly got far too loud, so it's muted to protect your ears"
                    } else {
                        "makes something that isn't sound, so it's muted"
                    };
                    said.push(format!("\"{name}\" {what}. The rest plays on. {FIND_IT}"));
                }
                Err(e) => said.push(format!("\"{name}\" can't be muted now: {e}")),
            }
            tracing::warn!("the guard shut for a track (too loud: {loud})");
        }
        BridgeBlame {
            said: bl_privacy::redact(&said.join(" ")),
            muted,
        }
    }
}

/// Whether a device's name has one of these in it.
fn has(name: &str, words: &[&str]) -> bool {
    let name = name.to_lowercase();
    words.iter().any(|w| name.contains(w))
}

/// Whether these are the computer's own speakers and a microphone in the same
/// room: heard through them, it would howl. By their names, which is all a
/// computer says. What isn't known isn't guessed at.
pub fn would_howl(output: &str, input: &str) -> bool {
    const PLUGGED_IN: &[&str] = &["headphone", "headset", "earphone", "airpods", "hdmi"];
    const SPEAKERS: &[&str] = &["speaker", "built-in output", "lautsprecher", "haut-parleur"];
    /// What the sound chips in computers call themselves; an interface's
    /// outputs are "Speakers" too on Windows.
    const CHIPS: &[&str] = &[
        "realtek",
        "high definition audio",
        "conexant",
        "cirrus",
        "synaptics",
        "idt",
        "soundwire",
        "smart sound",
        "amd audio",
        "macbook",
        "imac",
        "mac mini",
        "mac studio",
        "built-in",
        "internal",
        "integrated",
    ];
    const MICROPHONE: &[&str] = &[
        "mic",
        "built-in input",
        "internal",
        "array",
        "webcam",
        "camera",
    ];
    has(output, SPEAKERS)
        && has(output, CHIPS)
        && !has(output, PLUGGED_IN)
        && has(input, MICROPHONE)
        && !has(input, PLUGGED_IN)
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
