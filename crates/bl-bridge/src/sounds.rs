//! The library's folder across the bridge (sounds, saved strips, patches and
//! templates, recent songs): the shell opens it once and hands it
//! to every project it opens. Message thread only.

use bl_library::{Library, Recents, Templates};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

pub type Shelf = Rc<RefCell<Library>>;

/// Everything kept in the library's folder.
#[derive(Clone)]
pub struct Kept {
    pub sounds: Shelf,
    pub templates: Templates,
    pub recents: Recents,
}

pub struct Sounds(pub(crate) Kept);

pub fn library_open(dir: &str, home: &str) -> Result<Box<Sounds>, String> {
    let home = (!home.is_empty()).then(|| Path::new(home));
    let dir = Path::new(dir);
    let lib = Library::open(dir, &bl_library::usual_folders(home))?;
    Ok(Box::new(Sounds(Kept {
        sounds: Rc::new(RefCell::new(lib)),
        templates: Templates::at(dir),
        recents: Recents::at(dir),
    })))
}

impl crate::Project {
    pub fn use_library(&mut self, sounds: &Sounds) {
        self.kept = Some(sounds.0.clone());
    }

    /// Put this song at the top of the start page's list, as it is now.
    pub fn note_recent(&self, now_ms: i64) {
        let (Some(k), Ok(b)) = (&self.kept, self.bundle()) else {
            return;
        };
        if let Err(e) = k.recents.note(b.root(), b.project(), now_ms) {
            tracing::warn!("{e}");
        }
    }
}

/// A new song in its own folder, set up from a template (yours or stock),
/// with nothing to undo. If the template can't be used, no folder is left.
pub fn project_create_from(
    path: &str,
    title: &str,
    template: &str,
    sounds: &Sounds,
) -> Result<Box<crate::Project>, String> {
    let root = Path::new(path);
    let was_there = root.exists();
    let mut p = crate::project_create_at(path, title).map_err(|e| e.to_string())?;
    p.use_library(sounds);
    let filled = p.with_desk(|desk| bl_commands::templates::fill_song(desk, template));
    match filled.map_err(|e| e.to_string()).and_then(|said| {
        p.save_to_disk().map_err(|e| e.to_string())?;
        Ok(said)
    }) {
        Ok(said) => {
            if !said.is_empty() {
                tracing::info!("new song from \"{template}\": {said}");
            }
            Ok(p)
        }
        Err(e) => {
            // Only what was just made here goes, and only if it's a folder
            // this call created.
            drop(p);
            if !was_there {
                let _ = std::fs::remove_dir_all(root);
            }
            Err(e)
        }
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

    #[test]
    fn a_new_song_from_a_template_is_whole_saved_and_first_on_the_recent_list() {
        let d = tempfile::tempdir().unwrap();
        let kept = super::library_open(d.path().join("App").to_str().unwrap(), "").unwrap();
        let mut old = crate::project_demo().unwrap();
        old.use_library(&kept);
        old.note_recent(1); // in no folder yet: nothing to list
        assert!(kept.0.recents.list().is_empty());
        old.run_command("template.save Mine", 0).unwrap();
        for (n, from) in ["Mine", "Band"].into_iter().enumerate() {
            let at = d.path().join(format!("{from}.backline"));
            let mut p =
                super::project_create_from(at.to_str().unwrap(), from, from, &kept).unwrap();
            assert!(!p.nodes().is_empty(), "{from}");
            let nodes = p.nodes().len();
            let _ = p.run_command("undo", 0);
            assert_eq!(p.nodes().len(), nodes, "a new song has nothing to undo");
            p.note_recent(10 + n as i64);
            drop(p); // a folder opens once at a time
            let again = crate::project_open_at(at.to_str().unwrap()).unwrap();
            assert_eq!(again.nodes().len(), nodes);
        }
        let titles: Vec<_> = kept.0.recents.list().into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Band", "Mine"]);
    }

    #[test]
    fn a_template_that_cant_be_used_leaves_no_folder_behind() {
        let d = tempfile::tempdir().unwrap();
        let kept = super::library_open(d.path().join("App").to_str().unwrap(), "").unwrap();
        for bad in ["Nope", "", "../../etc"] {
            let at = d.path().join("New.backline");
            assert!(super::project_create_from(at.to_str().unwrap(), "New", bad, &kept).is_err());
            assert!(!at.exists(), "{bad:?}");
        }
        // Someone's own folder is never removed.
        let own = d.path().join("Own");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("notes.txt"), "mine").unwrap();
        let _ = super::project_create_from(own.to_str().unwrap(), "Own", "Nope", &kept);
        assert_eq!(
            std::fs::read_to_string(own.join("notes.txt")).unwrap(),
            "mine"
        );
    }
}
