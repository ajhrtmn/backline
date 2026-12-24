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
    ClipView, CompPart, CrossfadeView, InsertView, ModTargetView, ModulatorView, NodeView,
    ParamView, SendView, SongView, VersionView, MASTER,
};

use bl_commands::{library::SoundLibrary, start::RecentSong, CommandLog, Context};
use bl_model::Project;
use bl_templates::{MemoryStore, TemplateStore};

/// What a GUI needs from a song: run a command line, and a view to draw.
/// The page and the native window use [`Session`]; the desktop app uses its
/// open project, so the canvas GUI and the engine share one song.
pub trait Song {
    /// Run one command line; the answer, or a readable error.
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String>;
    /// Everything the GUI draws.
    fn view(&self) -> SongView;
    /// Hear a take (its track's node id) in place of the track's playlist,
    /// or, with `None`, the playlist again. Nothing in the song changes.
    fn listen(&mut self, _track: &str, _take: Option<&bl_model::TakeId>) {}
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
}

impl Song for Session {
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        Session::run(self, line, now_ms)
    }
    fn view(&self) -> SongView {
        Session::view(self)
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
