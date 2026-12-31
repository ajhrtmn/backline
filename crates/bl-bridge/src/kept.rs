//! What was just played, across the bridge (ADR-0013): the engine hands every
//! block of the armed inputs to a [`KeptSound`], which only remembers. Asked
//! for, a stretch of it becomes a [`Capture`] like any other.

use crate::capture::{heard, Capture, Said, Under};
use crate::ffi::{BridgeListening, EnginePlace};
use bl_model::Input;
use bl_record::{Keeping, Kept};

pub struct KeptSound {
    kept: Kept,
    keeping: Keeping,
}

pub(super) fn keep_sound(rate: u32, channels: u32) -> Result<Box<KeptSound>, String> {
    let keeping = Keeping {
        rate,
        channels: u16::try_from(channels).unwrap_or(u16::MAX),
        latency: 0,
        seconds: 0,
        most: 0,
    };
    let kept = Kept::start(keeping)?;
    Ok(Box::new(KeptSound { kept, keeping }))
}

fn inputs(of: &[u32]) -> Vec<u16> {
    let all = of.iter().filter_map(|i| u16::try_from(*i).ok());
    let mut all: Vec<_> = all.collect();
    all.sort_unstable();
    all.dedup();
    all
}

impl KeptSound {
    /// The inputs that are armed, the delay, and how much to keep.
    pub fn keep(&mut self, armed: &[u32], latency: i64, seconds: u32, most: u64) {
        let new = Keeping {
            latency,
            seconds,
            most: usize::try_from(most).unwrap_or(usize::MAX),
            ..self.keeping
        };
        if new != self.keeping {
            self.keeping = new;
            self.kept.keep(new);
        }
        self.kept.want(&inputs(armed));
    }

    pub fn cut(&self) {
        self.kept.cut();
    }

    pub fn seconds(&self) -> f64 {
        self.kept.holding().seconds
    }

    pub fn bytes(&self) -> u64 {
        self.kept.holding().bytes as u64
    }

    /// Whether something was played along with the song that nobody recorded.
    pub fn has_played_along(&self, armed: &[u32]) -> bool {
        let last = self.kept.find(&inputs(armed), 0);
        last.is_some_and(|s| s.was_playing() && s.seconds() >= 3.0)
    }

    /// Audio thread: as [`Capture::rt_capture`]; `input` holds a pointer for
    /// each of the device's channels.
    ///
    /// # Safety
    /// Each of the `channels` pointers is null or to `frames` samples.
    pub unsafe fn rt_keep(
        &self,
        input: *const *const f32,
        channels: u32,
        frames: u32,
        was: EnginePlace,
    ) {
        // SAFETY: the caller's promise is the same.
        unsafe {
            (self.kept).rt_block(input, channels as usize, frames as usize, heard(&was));
        }
    }
}

impl super::Project {
    /// The audio tracks that are armed and have an input.
    pub(super) fn armed_for_sound(&self) -> Vec<String> {
        let snap = self.model().snapshot();
        let nodes = snap.walk().into_iter().map(|(_, n)| n);
        let heard = nodes.filter(|n| {
            n.armed
                && n.kind == bl_model::NodeKind::AudioTrack
                && matches!(n.input, Input::Mono(_) | Input::Stereo(_))
        });
        heard.map(|n| n.id.to_string()).collect()
    }

    /// The last thing played into these tracks that isn't in the song yet,
    /// on its way there. `at`: where to, if the song stood still (the
    /// device's samples). `how.hears` are the device's inputs.
    pub(super) fn capture_kept(
        &self,
        k: &KeptSound,
        tracks: &[String],
        at: i64,
        how: BridgeListening,
    ) -> Said<Box<Capture>> {
        let plan = self.plan_tape(tracks, how)?;
        let armed = plan.tracks.iter().map(|t| t.hears);
        let armed: Vec<u16> = armed
            .flat_map(|h| h.first..h.first.saturating_add(h.channels))
            .collect();
        let found = k.kept.find(&armed, at);
        let found = found.ok_or("Nothing more was played into the armed tracks.")?;
        let work = k.kept.give(found, plan)?;
        Ok(Box::new(Capture::giving(
            work,
            tracks.to_vec(),
            self.under(Under::Way),
        )))
    }
}
