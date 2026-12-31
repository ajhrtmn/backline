//! Backline's recorder (ADR-0013). Tracktion plays; this hears.
//!
//! - [`tape`]: the audio thread hands over each block of input and where the
//!   song was; a thread of its own writes it to disk.
//! - [`passes`]: which part of that file each take is. Arithmetic only.
//! - [`wav`]: a WAV that can be read at any moment while it's written.
//! - [`journal`]: what a recording's files are, kept beside them, so one cut
//!   short by a crash can be offered at the next start.
//! - [`device`]: which audio device to use, as they come and go. Pure.
//! - [`watch`]: what to say while it records. Pure.
//! - `held`: which recordings somebody has in hand; those are no leftovers.
//! - [`mixdown`]: the whole song's mix, to a file (File > Export as WAV).

pub mod device;
mod ear;
mod held;
pub mod journal;
pub mod kept;
mod listener;
pub mod mixdown;
mod pack;
pub mod passes;
pub mod tape;
pub mod watch;
pub mod wav;

pub use bl_assets::flaws::{Fault, Flaw};
pub use held::Held;
pub use journal::{left_behind, Left};
pub use kept::{Holding, Keeping, Kept, Stretch};
pub use mixdown::{Mixdown, Mixed};
pub use passes::{Pass, Piece, Punch, Window};
pub use tape::{Drawing, For, Heard, Hears, Live, LiveTrack, Plan, Tape};

use std::path::PathBuf;
use std::sync::Arc;

/// A finished recording: its files, and the takes in them.
#[derive(Debug, Clone)]
pub struct Recording {
    pub rate: u32,
    /// When it began ("yyyy-mm-dd", "hh:mm:ss").
    pub date: String,
    pub time: String,
    /// What the plan said to give back.
    pub note: String,
    pub files: Vec<Taken>,
    /// Song positions at `rate`; the same for each of its files.
    pub passes: Vec<Pass>,
    /// Samples the disk was too slow for, silent in the files.
    pub lost: u64,
    /// What went wrong, in words, if something did. What's in `files` is good.
    pub problem: Option<String>,
    /// To be removed once the files are in the song.
    pub journal: PathBuf,
    /// While this is here nobody takes it for a leftover.
    pub held: Option<Arc<Held>>,
}

/// One track's file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub node: String,
    /// "Lead Vox take 03".
    pub name: String,
    pub path: PathBuf,
    pub frames: u64,
    /// Its content's hash, worked out on the recorder's thread.
    pub hash: String,
    /// Where it isn't what was played, in its own frames.
    pub flaws: Vec<Flaw>,
}

impl Recording {
    /// Take its files and its journal off the disk: nothing was recorded, or
    /// it isn't wanted.
    pub fn discard(self) {
        for f in &self.files {
            let _ = std::fs::remove_file(&f.path);
        }
        let _ = std::fs::remove_file(&self.journal);
    }

    /// Its files are in the song now.
    pub fn kept(self) {
        let _ = std::fs::remove_file(&self.journal);
    }
}
