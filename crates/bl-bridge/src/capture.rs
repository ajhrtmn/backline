//! Recording across the bridge (ADR-0013). The engine hands each block of
//! input to a [`Capture`]; what it recorded comes into the song with
//! `Project::add_capture`. The work is `bl_record`'s and `bl_project`'s.

use crate::ffi::{
    BridgeAround, BridgeHears, BridgeListening, BridgeOnto, BridgeRecordPlan, BridgeWord,
    EnginePlace,
};
use bl_canvas::taking::{Piece, Sound};
use bl_model::Input;
use bl_project::recording::Listening;
use bl_record::{Heard, Hears, Left, Plan, Recording, Tape, Window};
use std::sync::Arc;
use std::thread::JoinHandle;

/// A recording under way, or one a crash cut short that's being put right.
pub struct Capture {
    what: What,
    nodes: Vec<String>,
    /// Held until it's in the song: see [`Under`].
    _under: Arc<Under>,
}

/// What a song knows of a recording that isn't in it yet: while there is
/// one, no other Alternate is opened.
pub(super) enum Under {
    /// It's being recorded.
    Way,
    /// A crash cut it short, and it's being put right.
    Repair,
}

enum What {
    Tape(Tape),
    Mending(JoinHandle<Vec<Recording>>),
    /// What was kept in memory, on its way to the disk.
    Giving(JoinHandle<Option<Recording>>),
}

pub(super) fn heard(was: &EnginePlace) -> Heard {
    Heard {
        clock: was.clock,
        pos: was.position,
        beats: was.beats,
        cycle: (was.cycle_to > was.cycle_from).then_some((was.cycle_from, was.cycle_to)),
    }
}

/// `to` is -1 for no end, as everywhere on the bridge.
fn window(from: i64, to: i64) -> Window {
    let to = if to < 0 { i64::MAX } else { to };
    Window { from, to }
}

/// What the window draws of a recording: its places in the song's rate. Only
/// what's new of each shape is copied.
pub(super) fn drawn(d: &bl_record::Drawing, rate: u32, out: &mut Vec<Sound>) {
    let ratio = f64::from(rate) / f64::from(d.rate.max(1));
    let grain = d.grain.max(1) as f64;
    out.resize_with(d.tracks.len(), Sound::default);
    for ((node, shape), s) in d.tracks.iter().zip(out) {
        if s.node != *node || s.shape.len() > shape.len() {
            *s = Sound {
                node: node.clone(),
                ..Sound::default()
            };
        }
        // The last one may not have been whole.
        s.shape.pop();
        s.shape
            .extend_from_slice(shape.get(s.shape.len()..).unwrap_or(&[]));
        let pieces = d.passes.iter().flatten().filter(|p| p.length > 0);
        s.pieces.clear();
        s.pieces.extend(pieces.map(|p| Piece {
            from: p.pos as f64 * ratio,
            to: (p.pos + p.length) as f64 * ratio,
            first: p.offset as f64 / grain,
            grain: grain * ratio,
        }));
    }
}

impl Capture {
    fn tape(&self) -> Option<&Tape> {
        match &self.what {
            What::Tape(t) => Some(t),
            What::Mending(_) | What::Giving(_) => None,
        }
    }

    fn mending(left: Vec<Left>, under: Arc<Under>) -> Result<Capture, String> {
        let thread = std::thread::Builder::new().name("recovering".into());
        let work = thread.spawn(move || left.iter().map(Left::mend).collect());
        Ok(Capture {
            what: What::Mending(work.map_err(|e| e.to_string())?),
            nodes: Vec::new(),
            _under: under,
        })
    }

    pub(super) fn giving(
        work: JoinHandle<Option<Recording>>,
        nodes: Vec<String>,
        under: Arc<Under>,
    ) -> Capture {
        Capture {
            what: What::Giving(work),
            nodes,
            _under: under,
        }
    }

    pub(super) fn finish(self) -> Result<Vec<Recording>, String> {
        let broke = "the recorder stopped by itself; its files are in Project/Recording";
        match self.what {
            What::Tape(t) => t.finish().map(|r| vec![r]),
            What::Mending(w) => w.join().ok(),
            What::Giving(w) => w.join().ok().flatten().map(|r| vec![r]),
        }
        .ok_or_else(|| broke.into())
    }

    /// Bring a drawing of it up to date; false when there's nothing to draw.
    pub(super) fn draw(&self, d: &mut bl_record::Drawing) -> bool {
        self.tape().map(|t| t.draw(d)).is_some()
    }

    /// The tracks it's recording.
    pub fn nodes(&self) -> Vec<String> {
        self.nodes.clone()
    }

    /// Record from its first frame on, between two places of the song.
    pub fn record(&self, from: i64, to: i64) {
        if let Some(t) = self.tape() {
            t.record(window(from, to));
        }
    }

    pub fn punch_in(&self, from: i64, to: i64) {
        if let Some(t) = self.tape() {
            t.punch_in(window(from, to));
        }
    }

    pub fn punch_out(&self) {
        if let Some(t) = self.tape() {
            t.punch_out();
        }
    }

    /// Whether there's anything in it to keep.
    pub fn is_wanted(&self) -> bool {
        self.tape().is_none_or(Tape::is_wanted)
    }

    /// Why it can't go on, or "".
    pub fn problem(&self) -> String {
        self.tape().and_then(Tape::problem).unwrap_or_default()
    }

    pub fn words(&self, around: &BridgeAround) -> Vec<BridgeWord> {
        let tape = self.tape();
        tape.map_or(Vec::new(), |t| crate::watching::words(&t.live(), around))
    }

    pub fn dropout(&self) {
        if let Some(t) = self.tape() {
            t.dropout();
        }
    }

    pub fn stop(&self) {
        if let Some(t) = self.tape() {
            t.stop();
        }
    }

    pub fn is_done(&self) -> bool {
        match &self.what {
            What::Tape(t) => t.is_done(),
            What::Mending(w) => w.is_finished(),
            What::Giving(w) => w.is_finished(),
        }
    }

    /// Audio thread: a block of input, and where the engine was when it had
    /// played the block before it.
    ///
    /// # Safety
    /// `input` holds `channels` pointers, each null or to `frames` samples.
    pub unsafe fn rt_capture(
        &self,
        input: *const *const f32,
        channels: u32,
        frames: u32,
        was: EnginePlace,
    ) {
        let Some(t) = self.tape() else { return };
        // SAFETY: the caller's promise is the same.
        unsafe { t.rt_block(input, channels as usize, frames as usize, heard(&was)) }
    }
}

pub(super) type Said<T> = Result<T, Box<dyn std::error::Error>>;

impl super::Project {
    pub(super) fn plan_recording(&self, playhead: i64, block: i64) -> Said<BridgeRecordPlan> {
        let p = bl_commands::plan_recording(&self.model().snapshot(), playhead, block)?;
        let cycle = p.cycle.unwrap_or_default();
        Ok(BridgeRecordPlan {
            start: p.start,
            count_in: p.count_in,
            from: p.from,
            to: p.to.unwrap_or(-1),
            stop: p.stop.unwrap_or(-1),
            cycle_from: cycle.0,
            cycle_to: cycle.1,
        })
    }

    pub(super) fn punch_window(&self) -> [i64; 2] {
        let (from, to) = bl_commands::punch_window(&self.model().snapshot());
        [from, to.unwrap_or(-1)]
    }

    pub(super) fn record_onto(&self, on: &str, recent: &[String]) -> Said<BridgeOnto> {
        let on = (!on.is_empty()).then(|| self.find(on)).transpose()?;
        let recent: Vec<_> = recent.iter().filter_map(|n| self.find(n).ok()).collect();
        let onto = bl_commands::record_onto(&self.model().snapshot(), on, &recent)?;
        let ids = |v: &[bl_model::NodeId]| v.iter().map(ToString::to_string).collect();
        Ok(BridgeOnto {
            nodes: ids(&onto.audio),
            notes: ids(&onto.notes),
            said: onto.said,
        })
    }

    pub(super) fn inputs_of(&self, nodes: &[String]) -> Said<Vec<BridgeHears>> {
        let snap = self.model().snapshot();
        let all = snap.walk();
        let of = |node: &String| {
            let id = self.find(node)?;
            let n = all.iter().find(|(_, n)| n.id == id);
            let n = n.ok_or("That track is gone.")?.1;
            let (first, channels) = match n.input {
                Input::Mono(c) => (c, 1),
                Input::Stereo(c) => (c, 2),
                Input::None | Input::Midi => {
                    let why = "has no input. Pick one in the inspector or the mixer.";
                    return Err(format!("\"{}\" {why}", n.name).into());
                }
            };
            Ok(BridgeHears {
                first: u32::from(first).saturating_sub(1),
                channels,
            })
        };
        nodes.iter().map(of).collect()
    }

    pub(super) fn monitored(&self, nodes: &[String]) -> Vec<bool> {
        let ids: Vec<_> = nodes.iter().map(|n| self.find(n).ok()).collect();
        let found: Vec<_> = ids.iter().flatten().copied().collect();
        let mut heard = self.model().snapshot().monitored(&found).into_iter();
        let of = |id: Option<_>| id.is_some() && heard.next().unwrap_or(false);
        ids.into_iter().map(of).collect()
    }

    pub(super) fn plan_tape(&self, tracks: &[String], how: BridgeListening) -> Said<Plan> {
        let ids: Result<Vec<_>, _> = tracks.iter().map(|t| self.find(t)).collect();
        let plan = self.bundle()?.plan_recording(
            &ids?,
            Listening {
                rate: how.rate,
                channels: u16::try_from(how.channels).unwrap_or(u16::MAX),
                hears: (how.hears.iter())
                    .map(|h| Hears {
                        first: u16::try_from(h.first).unwrap_or(u16::MAX),
                        channels: u16::try_from(h.channels).unwrap_or(u16::MAX),
                    })
                    .collect(),
                latency: how.latency,
                input_latency: how.input_latency,
                date: how.date,
                time: how.time,
            },
        )?;
        Ok(plan)
    }

    pub(super) fn start_capture(
        &self,
        tracks: &[String],
        how: BridgeListening,
    ) -> Said<Box<Capture>> {
        let plan = self.plan_tape(tracks, how)?;
        Ok(Box::new(Capture {
            what: What::Tape(Tape::start(plan)?),
            nodes: tracks.to_vec(),
            _under: self.under(Under::Way),
        }))
    }

    pub(super) fn under(&self, what: Under) -> Arc<Under> {
        let it = Arc::new(what);
        *self.recording.borrow_mut() = Arc::downgrade(&it);
        it
    }

    /// Bring it into the song (waits for the disk if it has to). What to say.
    #[allow(clippy::boxed_local)] // the bridge hands over a box
    pub(super) fn add_capture(&mut self, c: Box<Capture>) -> Said<String> {
        let wanted = c.is_wanted();
        let recordings = c.finish()?;
        if !wanted {
            recordings.into_iter().for_each(Recording::discard);
            return Ok(String::new());
        }
        let super::Session::Disk(b) = &mut self.session else {
            return Err("the song isn't in a folder any more".into());
        };
        // One that can't come in stays on the disk; the others still do.
        let all: Vec<_> = recordings
            .into_iter()
            .map(|r| b.add_recording(r).map(|b| b.says()))
            .collect();
        let said: Result<Vec<String>, _> = all.into_iter().collect();
        Ok(said?.join(". "))
    }

    /// What a crash cut short, in words; "" if nothing.
    pub(super) fn unfinished_recordings(&self) -> String {
        let left = self
            .bundle()
            .map_or(Vec::new(), |b| b.unfinished_recordings());
        let names: Vec<String> = left
            .iter()
            .map(|l| format!("\"{}\" ({})", l.names().join("\", \""), l.began()))
            .collect();
        names.join(", ")
    }

    /// Start putting those right: they're then as one just recorded.
    pub(super) fn recover_recordings(&self) -> Said<Box<Capture>> {
        let left = self.bundle()?.unfinished_recordings();
        Ok(Box::new(Capture::mending(left, self.under(Under::Repair))?))
    }

    /// Delete them.
    pub(super) fn discard_recordings(&self) -> Said<usize> {
        let left = self.bundle()?.unfinished_recordings();
        let n = left.len();
        left.into_iter().for_each(Left::discard);
        Ok(n)
    }
}
