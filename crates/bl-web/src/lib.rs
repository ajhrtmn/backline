//! Backline's core in the browser (plan §2j, web first).
//!
//! The same song model and commands the desktop app and the `backline` CLI
//! use, compiled to `wasm32-unknown-unknown`. The page (`web/`) talks to it
//! through a few plain exports (see [`ffi`]) and needs no generated glue:
//! strings go in and out as UTF-8 bytes in wasm memory.
//!
//! [`Session`] holds the logic and is tested natively; `ffi` only moves bytes.

// The page's exports; only the WebAssembly build (and tests) need them.
#[cfg(any(target_arch = "wasm32", test))]
mod ffi;
mod lanes;
mod sounds;
mod view;

pub use lanes::LaneView;
pub use view::{
    AlternateView, ClipView, CompPart, CrossfadeView, InsertView, ModTargetView, ModulatorView,
    NodeView, ParamView, SendView, SongView, VersionView, MASTER,
};

pub use bl_assets::flaws::{Fault, Flaw, Flaws};
use bl_commands::compare::{self, Side};
use bl_commands::{library::SoundLibrary, start::RecentSong, CommandLog, Context};
use bl_edit::writing::WriteMode;
use bl_model::{LaneTarget, Project, ProjectSnapshot};
pub use bl_project::history::Life;
use bl_templates::{MemoryStore, TemplateStore};

/// What a GUI needs from a song: run a command line, and a view to draw.
/// The page and the native window use [`Session`]; the desktop app uses its
/// open project, so the canvas GUI and the engine share one song.
pub trait Song {
    /// Run one command line; the answer, or a readable error.
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String>;
    /// Everything the GUI draws.
    fn view(&self) -> SongView;
    /// What a bounce or freeze line would render, or why it can't be.
    fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String>;
    /// Hear a take (its track's node id) in place of the track's playlist,
    /// or, with `None`, the playlist again. Nothing in the song changes.
    fn listen(&mut self, _track: &str, _take: Option<&bl_model::TakeId>) {}
    /// A hand is on a control of a strip (its node id, or [`MASTER`]) and
    /// has it at `value`; it took hold of it at `base`. False where it can't
    /// be heard as it moves: then only its command counts.
    fn touch(&mut self, _strip: &str, _what: &LaneTarget, _value: f64, _base: f64) -> bool {
        false
    }
    /// The hand let go. True when what it did is, or will be, written: then
    /// the control's own command isn't to be run.
    fn let_go(&mut self, _strip: &str, _what: &LaneTarget, _now_ms: i64) -> Result<bool, String> {
        Ok(false)
    }
    /// A control was moved at once, with no hand that stays. True as above.
    fn tap(&mut self, _strip: &str, _what: &LaneTarget, _value: f64, _base: f64) -> bool {
        false
    }
    /// What a strip's controls do to its lanes while the song plays.
    /// Only those not in Read.
    fn write_modes(&self) -> Vec<(String, WriteMode)> {
        Vec::new()
    }
    fn set_write_mode(
        &mut self,
        _strip: &str,
        _mode: WriteMode,
        _now_ms: i64,
    ) -> Result<(), String> {
        Err("nothing plays here to write automation with".into())
    }
    /// Controls nobody's hand is on that stand somewhere else than the song
    /// says: strip, setting, value.
    fn standing(&self) -> Vec<(String, LaneTarget, f64)> {
        Vec::new()
    }
    /// Look something up in the sound library, where there is one.
    fn with_library(&mut self, _look: &mut dyn FnMut(&mut dyn SoundLibrary)) -> bool {
        false
    }
    /// Look at the saved strips, patches and templates, where they're kept.
    fn with_templates(&mut self, _look: &mut dyn FnMut(&mut dyn TemplateStore)) -> bool {
        false
    }
    /// Songs opened lately, newest first.
    fn recent_songs(&mut self) -> Vec<RecentSong> {
        Vec::new()
    }
    /// The song as it is, to compare (M6 piece 12). `None` where nothing is.
    fn now(&self) -> Option<ProjectSnapshot> {
        None
    }
    fn versions(&self) -> Vec<bl_model::Version> {
        Vec::new()
    }
    /// What a word in `compare` means here, and what it's called.
    fn compare_side(&self, _what: &str) -> Result<(Side, String), String> {
        Err("there's nothing here to compare".into())
    }
    fn compare_read(&mut self, _side: &Side) -> Result<ProjectSnapshot, String> {
        Err("there's nothing here to compare".into())
    }
    /// Every Alternate with its marks, for the History lane.
    fn history(&mut self) -> Vec<bl_commands::history::Row> {
        Vec::new()
    }
    /// An Alternate to read what it was, away from the screen.
    fn past(&mut self, _alternate: &str) -> Result<bl_project::history::Life, String> {
        Err("there's no history here".into())
    }
    /// Whether a sound of the song isn't where it should be. `false` where
    /// that can't be known.
    fn is_lost(&self, _sound: &str) -> bool {
        false
    }
    /// How the song's files are, at a glance. `None` where it has none.
    fn mending(&self, _now_ms: i64) -> Option<bl_commands::mend::Sheet> {
        None
    }
    /// What it takes to find the sounds nothing uses, away from the screen.
    fn to_clean(&self) -> Result<bl_project::clean::Search, String> {
        Err("save the song to a folder first".into())
    }
    /// The next repair was worked out ahead.
    fn expect_mend(&mut self, _planned: bl_project::mend::Planned) {}
    /// What the next clean-up may go by, if nothing changed since.
    fn expect_clean(&mut self, _found: bl_project::clean::Spares) {}
}

impl Song for Session {
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        Session::run(self, line, now_ms)
    }
    fn view(&self) -> SongView {
        Session::view(self)
    }
    fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String> {
        bl_commands::to_print(&self.project, line).map_err(|e| e.to_string())
    }
    fn listen(&mut self, track: &str, take: Option<&bl_model::TakeId>) {
        match take {
            Some(t) => self.listening.insert(track.into(), t.clone()),
            None => self.listening.remove(track),
        };
    }
    fn with_library(&mut self, look: &mut dyn FnMut(&mut dyn SoundLibrary)) -> bool {
        look(&mut self.sounds);
        true
    }
    fn with_templates(&mut self, look: &mut dyn FnMut(&mut dyn TemplateStore)) -> bool {
        look(&mut self.templates);
        true
    }
    fn now(&self) -> Option<ProjectSnapshot> {
        Some(self.project.snapshot())
    }
    fn versions(&self) -> Vec<bl_model::Version> {
        self.project.versions()
    }
    fn compare_side(&self, what: &str) -> Result<(Side, String), String> {
        compare::side(&self.project, what).map_err(|e| e.to_string())
    }
    fn compare_read(&mut self, side: &Side) -> Result<ProjectSnapshot, String> {
        compare::read(&mut self.project, side).map_err(|e| e.to_string())
    }
    fn history(&mut self) -> Vec<bl_commands::history::Row> {
        bl_commands::history::rows(&mut self.project)
    }
    fn past(&mut self, alternate: &str) -> Result<bl_project::history::Life, String> {
        bl_commands::history::past(&self.project, alternate).map_err(|e| e.to_string())
    }
}

/// One song open in the page.
pub struct Session {
    project: Project,
    log: CommandLog,
    sounds: sounds::DemoSounds,
    /// Kept until the page closes.
    templates: MemoryStore,
    /// Takes heard in place of their tracks (by node id); not in the song.
    listening: std::collections::HashMap<String, bl_model::TakeId>,
}

impl Session {
    /// The demo song (a small band), so there's something to look at.
    pub fn demo() -> Result<Self, String> {
        Ok(Self::with(
            bl_model::demo_project(None).map_err(|e| e.to_string())?,
        ))
    }

    pub fn empty() -> Result<Self, String> {
        let mut p = Project::new(None).map_err(|e| e.to_string())?;
        bl_commands::start_song(&mut p).map_err(|e| e.to_string())?;
        Ok(Self::with(p))
    }

    /// A song saved by [`Session::save`] (the page keeps it in browser storage).
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self::with(
            Project::load(bytes, None).map_err(|e| e.to_string())?,
        ))
    }

    fn with(project: Project) -> Self {
        Session {
            project,
            log: CommandLog::default(),
            sounds: Default::default(),
            templates: Default::default(),
            listening: Default::default(),
        }
    }

    pub fn save(&self) -> Result<Vec<u8>, String> {
        self.project.save().map_err(|e| e.to_string())
    }

    /// Run one command line; the answer, or a readable error.
    pub fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        let mut desk = bl_commands::WithLibrary {
            song: &mut self.project,
            library: Some(&mut self.sounds),
            templates: Some(&mut self.templates),
        };
        self.log
            .run(&mut desk, line, &Context { now_ms })
            .map(|o| o.message)
            .map_err(|e| e.to_string())
    }

    /// Everything the page draws.
    pub fn view(&self) -> SongView {
        SongView::of(&self.project).listening_to(&self.listening)
    }

    /// The same, as JSON (for the plain-JavaScript loader and tests).
    pub fn view_json(&self) -> String {
        serde_json::to_string(&self.view()).unwrap_or_else(|_| "{}".into())
    }

    pub fn log_text(&self) -> String {
        self.log.to_text()
    }
}

/// `help` text for one command, or the list for an empty name.
pub fn help(name: &str) -> String {
    let name = name.trim();
    bl_commands::help_text((!name.is_empty()).then_some(name))
        .unwrap_or_else(|| format!("there's no command called \"{name}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_can_run_commands_and_keep_the_song() {
        let mut s = Session::empty().unwrap();
        s.run("track.add stack Drums", 0).unwrap();
        s.run("track.add audio Kick --in Drums", 0).unwrap();
        s.run("fader.set Kick -6", 0).unwrap();
        let e = s.run("fader.set Nobody 0", 0).unwrap_err();
        assert!(e.contains("Nobody"), "{e}");

        let v: serde_json::Value = serde_json::from_str(&s.view_json()).unwrap();
        let nodes = v["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[1]["path"], "Drums/Kick");
        assert_eq!(nodes[1]["depth"], 1);
        assert_eq!(nodes[1]["fader_db"], -6.0);
        assert!(
            nodes[1]["id"].is_string(),
            "ids are strings: peers don't fit in JS numbers"
        );

        let again = Session::load(&s.save().unwrap()).unwrap();
        assert_eq!(again.view_json(), s.view_json());
        assert_eq!(s.log_text().lines().count(), 4, "header + 3 changes");
    }

    #[test]
    fn the_demo_opens_and_garbage_is_refused() {
        assert!(!Session::demo()
            .unwrap()
            .view_json()
            .contains("\"nodes\":[]"));
        assert!(Session::load(b"not a song").is_err());
        assert!(help("").contains("fader.set"));
    }
}
