//! The sound library across the bridge: the shell opens it once and hands it
//! to every project it opens. Message thread only.

use bl_library::Library;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

pub type Shelf = Rc<RefCell<Library>>;

pub struct Sounds(pub(crate) Shelf);

pub fn library_open(dir: &str, home: &str) -> Result<Box<Sounds>, String> {
    let home = (!home.is_empty()).then(|| Path::new(home));
    let lib = Library::open(Path::new(dir), &bl_library::usual_folders(home))?;
    Ok(Box::new(Sounds(Rc::new(RefCell::new(lib)))))
}

impl crate::Project {
    pub fn use_library(&mut self, sounds: &Sounds) {
        self.sounds = Some(sounds.0.clone());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn commands_reach_the_library_the_shell_opened() {
        let d = tempfile::tempdir().unwrap();
        let sounds = d.path().join("Sounds");
        std::fs::create_dir_all(&sounds).unwrap();
        let mut p = crate::project_new().unwrap();
        assert!(p.run_command("library", 0).is_err(), "none handed over yet");
        let shelf = super::library_open(d.path().join("App").to_str().unwrap(), "").unwrap();
        p.use_library(&shelf);
        let line = format!(
            "library.add {}",
            bl_commands::quote(sounds.to_str().unwrap())
        );
        assert!(p.run_command(&line, 0).unwrap().starts_with("added "));
        assert!(p.run_command("library", 0).unwrap().contains("0 sounds"));
        assert_eq!(p.command_log().lines().count(), 1, "not part of the song");
        // Another song, the same library.
        let mut q = crate::project_demo().unwrap();
        q.use_library(&shelf);
        assert!(q.run_command("library", 0).unwrap().contains("Sounds"));
    }
}
