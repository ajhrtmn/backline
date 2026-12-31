//! Every user-visible action in Backline as a named command (ADR-0004).
//!
//! The GUI, the `backline` CLI, scripts, macros and tests all change a song
//! the same way: by running a command line such as
//!
//! ```text
//! track.add audio "Lead Vox" --in Vocals
//! fader.set "Lead Vox" -3.5
//! version.save "rough mix for the band"
//! ```
//!
//! A command parses its arguments, checks them, makes its change (one undo
//! step) and returns a short message, or an error a musician could act on.
//! Commands never panic, whatever text they're given; the fuzz tests in
//! `tests/sequences.rs` hold them to that.
//!
//! Layout: [`syntax`] splits a line into words, [`args`] checks them against
//! a command's [`CommandSpec`], [`lookup`] finds tracks by name, path or id,
//! and the command families live in `song`, `tracks`, `mixer`, `versions` and
//! `media`. [`CommandLog`] records what ran so it can be replayed.

pub mod alternates;
mod args;
mod automation;
mod bring;
pub mod compare;
mod comping;
mod edit;
pub mod history;
mod inserts;
mod instruments;
pub mod library;
mod log;
pub mod lookup;
mod media;
pub mod mend;
mod midifx;
mod mixer;
mod modulators;
mod notes;
mod patching;
mod printing;
mod range;
mod recording;
mod registry;
mod routing;
mod scale;
mod sections;
mod song;
mod songcomp;
pub mod start;
mod strips;
mod syntax;
mod taking;
pub mod templates;

mod tempo;
mod time;
mod timing;
mod tracks;
mod versions;
pub mod why;
mod window;

pub use args::Args;
pub use automation::{
    lane_name, lane_place, moved_by, moved_to, paste_word, plugin_setting_name, write_line,
};
pub use comping::find_take;
pub use edit::clip_ids;
pub use log::{CommandLog, ReplayError};
pub use notes::note_ids;
pub use printing::{to_print, ToPrint};
pub use registry::{all_commands, find_command, help_text, CommandSpec};
pub use strips::stock_strips;
pub use syntax::{brief, quote, tokenize};
pub use taking::{
    plan_recording, playable_cycle, punch_window, record_onto, ruler_range, Onto, RecordPlan,
};
pub use time::{format_position, song_place};
pub use window::{
    window_command, AudioChange, HeadersAsk, HistoryTo, ListenAsk, ListeningLevel, LookAsk,
    SoundAsk, TransportAsk, WindowChange, LISTENING_BUTTONS, MOST_KEPT,
};

/// A new song as Backline starts one: the master preset on the master
/// (its limiter off until you want it). Not an undo step.
pub fn start_song(p: &mut bl_model::Project) -> bl_model::Result<()> {
    if let Some(preset) = strips::preset("master") {
        p.next_edit_is_setup();
        p.set_inserts(bl_model::Strip::Master, &preset.inserts())?;
    }
    Ok(())
}

use bl_model::{ModelError, Project};
use bl_project::{ProjectBundle, ProjectError};

/// Longest command line accepted, in bytes.
pub const MAX_LINE: usize = 8 * 1024;
/// The same for a line of written automation: 256 controls with all the
/// points they may have.
pub const MAX_WRITTEN: usize = 48 << 20;
pub const MAX_WRITTEN_WORDS: usize = 3 * 256;
/// The same for a snapshot, which names as many controls and their values.
pub const MAX_FILLED: usize = 128 * 1024;
pub const MAX_FILLED_WORDS: usize = 3 * 256;
/// Most words in one command line.
pub const MAX_WORDS: usize = 64;

/// What commands work on: a song in memory, or one in a project folder.
/// Commands that need files (importing audio, saving) say so when there's
/// no folder.
pub trait Workspace {
    fn project(&self) -> &Project;
    fn project_mut(&mut self) -> &mut Project;
    fn bundle(&self) -> Option<&ProjectBundle> {
        None
    }
    fn bundle_mut(&mut self) -> Option<&mut ProjectBundle> {
        None
    }
    /// The sound library, where there is one.
    fn library(&mut self) -> Option<&mut dyn library::SoundLibrary> {
        None
    }
    /// Where saved strips, patches and song templates are, if anywhere.
    fn templates(&mut self) -> Option<&mut dyn bl_templates::TemplateStore> {
        None
    }
}

/// A song with the sound library and the saved templates beside it, for
/// running commands that use them.
pub struct WithLibrary<'a> {
    pub song: &'a mut dyn Workspace,
    pub library: Option<&'a mut dyn library::SoundLibrary>,
    pub templates: Option<&'a mut dyn bl_templates::TemplateStore>,
}

impl Workspace for WithLibrary<'_> {
    fn project(&self) -> &Project {
        self.song.project()
    }
    fn project_mut(&mut self) -> &mut Project {
        self.song.project_mut()
    }
    fn bundle(&self) -> Option<&ProjectBundle> {
        self.song.bundle()
    }
    fn bundle_mut(&mut self) -> Option<&mut ProjectBundle> {
        self.song.bundle_mut()
    }
    fn library(&mut self) -> Option<&mut dyn library::SoundLibrary> {
        match &mut self.library {
            Some(l) => Some(&mut **l),
            None => None,
        }
    }
    fn templates(&mut self) -> Option<&mut dyn bl_templates::TemplateStore> {
        match &mut self.templates {
            Some(t) => Some(&mut **t),
            None => None,
        }
    }
}

impl Workspace for Project {
    fn project(&self) -> &Project {
        self
    }
    fn project_mut(&mut self) -> &mut Project {
        self
    }
}

impl Workspace for ProjectBundle {
    fn project(&self) -> &Project {
        ProjectBundle::project(self)
    }
    fn project_mut(&mut self) -> &mut Project {
        ProjectBundle::project_mut(self)
    }
    fn bundle(&self) -> Option<&ProjectBundle> {
        Some(self)
    }
    fn bundle_mut(&mut self) -> Option<&mut ProjectBundle> {
        Some(self)
    }
}

/// What a command may know about the world. Passed in, never read from the
/// system, so the same command log always gives the same song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    /// Wall-clock time in ms since 1970, for Version timestamps.
    pub now_ms: i64,
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// One line or a short listing, for a person to read.
    pub message: String,
    /// Whether the song changed (and so whether the command is logged).
    pub changed: bool,
}

impl Outcome {
    pub(crate) fn changed(message: impl Into<String>) -> Self {
        Outcome {
            message: message.into(),
            changed: true,
        }
    }
    pub(crate) fn said(message: impl Into<String>) -> Self {
        Outcome {
            message: message.into(),
            changed: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The line couldn't be split into words (an open quote, too long).
    #[error("{0}")]
    Syntax(String),
    #[error("there's no command called \"{0}\" (type `help` to see them all)")]
    Unknown(String),
    /// Wrong arguments; carries the command's usage line.
    #[error("{message}\n  usage: {usage}")]
    Usage { message: String, usage: String },
    /// The command was understood but couldn't be done.
    #[error("{0}")]
    Failed(String),
}

impl From<ModelError> for CommandError {
    fn from(e: ModelError) -> Self {
        CommandError::Failed(e.to_string())
    }
}

impl From<ProjectError> for CommandError {
    fn from(e: ProjectError) -> Self {
        CommandError::Failed(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CommandError>;

/// Run one command line. Blank lines and lines starting with `#` do nothing.
pub fn run(ws: &mut dyn Workspace, line: &str, ctx: &Context) -> Result<Outcome> {
    let words = syntax::words(line)?;
    let Some((name, rest)) = words.split_first() else {
        return Ok(Outcome::said(""));
    };
    let name = &name.text;
    let spec = find_command(name).ok_or_else(|| CommandError::Unknown(name.clone()))?;
    let args = Args::parse(spec, rest)?;
    (spec.run)(ws, &args, ctx)
}
