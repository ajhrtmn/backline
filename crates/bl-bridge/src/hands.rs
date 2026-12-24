//! Hands on controls, across the bridge (ADR-0014 §6): the song's table of
//! them (`bl_dsp::hands`), the stamper that notes once a block what they do,
//! and the writer (`bl_edit::writer`) that makes automation of it.
//!
//! The song owns all three. [`HandStamper`] is the engine's handle: it plays
//! last on the master, so whatever moved in a block has been heard by then.

use crate::publish::Published;
use crate::steps::EngineSong;
use bl_dsp::hands::{Hands, Stamp, Stamper, Table};
use bl_edit::writer::{Control, LetGo, Writer};
use bl_edit::writing::WriteMode;
use bl_model::{LaneTarget, Strip, TempoMap, Written};
use std::cell::{RefCell, UnsafeCell};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// Stamps that can wait for the window: a stamp comes where a hand moved,
/// so this is a minute of 16 hands moving at once.
const QUEUE: usize = 1 << 16;

/// What the audio thread needs to note what hands do.
pub(crate) struct Stamping {
    hands: Arc<Hands>,
    /// The audio thread's, and only by whoever holds `busy`.
    own: UnsafeCell<(Stamper, rtrb::Producer<Stamp>)>,
    /// Two engine graphs can overlap for a moment while one replaces the
    /// other: the second to come skips its block.
    busy: AtomicBool,
    /// The song's sample rate.
    rate: AtomicU32,
}

// SAFETY: `own` is touched only in `rt_block`, by one caller at a time
// (`busy`); the rest is atomic.
unsafe impl Sync for Stamping {}
// SAFETY: everything in it can go to another thread.
unsafe impl Send for Stamping {}

impl std::fmt::Debug for Stamping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stamping({} hands)", self.hands.count())
    }
}

impl Stamping {
    fn rt_block(&self, start: f64, length: f64) {
        if self.busy.swap(true, Ordering::Acquire) {
            return;
        }
        // SAFETY: `busy` makes this the only user of it.
        let (stamper, queue) = unsafe { &mut *self.own.get() };
        let rate = f64::from(self.rate.load(Ordering::Relaxed));
        let song = (start >= 0.0 && length > 0.0).then_some((start * rate, length * rate));
        stamper.rt_block(&self.hands, song, |s| queue.push(s).is_ok());
        self.busy.store(false, Ordering::Release);
    }
}

/// The engine's handle on the hands of the song it plays.
pub struct HandStamper(Published<Option<Arc<Stamping>>>);

pub fn hand_stamper_new() -> Box<HandStamper> {
    Box::new(HandStamper(Published::new(Arc::new(None))))
}

impl HandStamper {
    /// Not the audio thread: `song`'s hands from here on.
    pub fn follow(&self, song: &EngineSong) {
        if let Some(s) = &song.stamping {
            s.rate.store(song.rate(), Ordering::Relaxed);
            let to = song.song_settings().cycle_to;
            s.hands.set_cycle_end((to > 0).then_some(to as f64));
        }
        let same = |now: &Option<Arc<Stamping>>| match (now, &song.stamping) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !self.0.rt_read(|now, _| same(now)) {
            self.0.set(Arc::new(song.stamping.clone()));
        }
    }

    /// Audio thread, once a block after everything has played: where in the
    /// song it starts (seconds; under 0 while the song stands) and how long
    /// it is.
    pub fn rt_stamp(&self, start: f64, length: f64) {
        self.0.rt_read(|s, _| {
            if let Some(s) = s {
                s.rt_block(start, length);
            }
        });
    }
}

/// A song's hands, and what's written of them.
pub(crate) struct Desk {
    writer: RefCell<Writer>,
    heard: RefCell<rtrb::Consumer<Stamp>>,
    pub(crate) stamping: Arc<Stamping>,
}

impl Desk {
    pub(crate) fn new(map: Arc<TempoMap>) -> Desk {
        let hands: Arc<Hands> = Arc::default();
        let (put, take) = rtrb::RingBuffer::new(QUEUE);
        let rate = map.rate();
        Desk {
            writer: RefCell::new(Writer::new(hands.clone(), map)),
            heard: RefCell::new(take),
            stamping: Arc::new(Stamping {
                hands,
                own: UnsafeCell::new((Stamper::default(), put)),
                busy: AtomicBool::new(false),
                rate: AtomicU32::new(rate),
            }),
        }
    }

    pub(crate) fn table(&self) -> Table {
        Table(Some(self.stamping.hands.clone()))
    }

    /// The writer, having heard everything so far.
    fn writer(&self) -> std::cell::RefMut<'_, Writer> {
        let mut w = self.writer.borrow_mut();
        let mut heard = self.heard.borrow_mut();
        w.hear(std::iter::from_fn(|| heard.pop().ok()));
        w
    }

    /// The engine plays `song` now.
    pub(crate) fn engine_has(&self, p: &bl_model::Project, song: &EngineSong) {
        let mut w = self.writer();
        w.new_tempo(song.tempo_map());
        w.tidy(p);
        self.stamping.hands.hush(false);
    }

    pub(crate) fn standing(&self) -> Vec<(Control, f64)> {
        let w = self.writer.borrow();
        w.standing().map(|(c, v)| (c.clone(), v)).collect()
    }
}

fn strip_of(node_id: &str) -> Option<Strip> {
    match node_id {
        "master" | bl_web::MASTER => Some(Strip::Master),
        id => id.parse().ok().map(Strip::Node),
    }
}

/// The strip as the window names it.
fn id_of(strip: Strip) -> String {
    match strip {
        Strip::Node(id) => id.to_string(),
        Strip::Master => bl_web::MASTER.to_owned(),
    }
}

impl crate::Project {
    /// Put what was written in the song: one undo step, one line of the log.
    fn write(&mut self, all: Vec<Written>, now_ms: i64) -> Result<bool, String> {
        if all.is_empty() {
            return Ok(false);
        }
        let line = bl_commands::write_line(&all);
        self.run_command(&line, now_ms)
            .map(|_| true)
            .map_err(|e| e.to_string())
    }

    /// The window's clock, as often as it looks: whether the song plays and
    /// the frame it's at. `settled`: the engine has the song as it is. Gives
    /// whether something was written, so the engine is to follow.
    pub(crate) fn follow_hands(
        &mut self,
        playing: bool,
        frame: i64,
        settled: bool,
        now_ms: i64,
    ) -> bool {
        let written = {
            let mut w = self.desk.writer();
            if settled {
                w.let_go();
            }
            w.follow(self.model(), playing, frame.max(0) as f64)
        };
        match self.write(written, now_ms) {
            Ok(changed) => changed,
            Err(e) => {
                tracing::error!("automation couldn't be written: {e}");
                false
            }
        }
    }

    /// Whether what hands do is being written now.
    pub(crate) fn is_writing(&self) -> bool {
        self.desk.writer.borrow().is_writing()
    }

    /// Write what there is now, and take every hand off: before another
    /// song, a freeze, or the end.
    pub(crate) fn finish_writing(&mut self, now_ms: i64) -> bool {
        self.follow_hands(false, 0, true, now_ms)
    }

    pub(crate) fn touch_control(
        &mut self,
        node_id: &str,
        target: &LaneTarget,
        value: f64,
        base: f64,
    ) -> bool {
        let Some(strip) = strip_of(node_id) else {
            return false;
        };
        let target = target.clone();
        let mut w = self.desk.writer.borrow_mut();
        w.touch(self.model(), &Control { strip, target }, value, base)
    }

    pub(crate) fn tap_control(
        &mut self,
        node_id: &str,
        target: &LaneTarget,
        value: f64,
        base: f64,
    ) -> bool {
        let Some(strip) = strip_of(node_id) else {
            return false;
        };
        let target = target.clone();
        let mut w = self.desk.writer.borrow_mut();
        w.tap(self.model(), &Control { strip, target }, value, base)
    }

    pub(crate) fn standing_controls(&self) -> Vec<(String, LaneTarget, f64)> {
        let all = self.desk.standing().into_iter();
        all.map(|(c, v)| (id_of(c.strip), c.target, v)).collect()
    }

    /// Whether it was written, so that its own command isn't to be run.
    pub(crate) fn let_go_of(
        &mut self,
        node_id: &str,
        target: &LaneTarget,
        now_ms: i64,
    ) -> Result<bool, String> {
        let Some(strip) = strip_of(node_id) else {
            return Ok(false);
        };
        let target = target.clone();
        let done = {
            let mut w = self.desk.writer();
            w.release(self.model(), &Control { strip, target })
        };
        match done {
            LetGo::Own => Ok(false),
            LetGo::Writes(all) => self.write(all, now_ms).map(|_| true),
        }
    }

    pub(crate) fn modes(&self) -> Vec<(String, WriteMode)> {
        let w = self.desk.writer.borrow();
        w.modes().iter().map(|m| (id_of(m.0), m.1)).collect()
    }

    pub(crate) fn set_mode_of(
        &mut self,
        node_id: &str,
        mode: WriteMode,
        now_ms: i64,
    ) -> Result<bool, String> {
        let Some(strip) = strip_of(node_id) else {
            return Ok(false);
        };
        let written = {
            let mut w = self.desk.writer();
            w.set_mode(self.model(), strip, mode)
        };
        self.write(written, now_ms)
    }
}
