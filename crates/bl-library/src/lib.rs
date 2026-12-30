//! The sound library (ADR-0009): folders of loops and samples, indexed in
//! SQLite and searched while you type. The adapter behind
//! `bl_commands::library::SoundLibrary`.
//!
//! Saved strips, patches and song templates ([`Templates`]) and the list of
//! recent songs ([`Recents`]) are kept in the same folder.
//!
//! Two files in the app's folder: `library.json` holds what you chose
//! (folders, favourites) and is looked after; `index.db` is a cache and can
//! be deleted at any time. One background thread looks through folders and
//! listens to files; searches use their own connection and never wait for it.

pub mod blame;
mod choices;
mod index;
mod recents;
pub mod runs;
mod templates;
mod walk;
mod worker;

pub use recents::Recents;
pub use templates::Templates;

use bl_commands::library::{LibraryFolder, LibraryState, SoundLibrary, SoundPage, SoundQuery};
use choices::Choices;
use index::Index;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use worker::{Scan, Shared};

pub struct Library {
    dir: PathBuf,
    choices: Choices,
    /// Folders Backline knows of by itself.
    found: Vec<String>,
    index: Index,
    jobs: Option<Sender<Scan>>,
    thread: Option<std::thread::JoinHandle<()>>,
    shared: Arc<Shared>,
    notice: Option<String>,
}

/// Where Apple's loops live on a Mac; nowhere elsewhere. Without a home it's
/// a test's library, and none of this computer's folders are in it.
pub fn usual_folders(home: Option<&Path>) -> Vec<PathBuf> {
    let Some(home) = home.filter(|_| cfg!(target_os = "macos")) else {
        return Vec::new();
    };
    let loops = "Library/Audio/Apple Loops";
    vec![Path::new("/").join(loops), home.join(loops)]
}

impl Library {
    /// Open the library kept in `dir` and start looking through its folders.
    /// `found` are folders to include without being asked, if they exist.
    pub fn open(dir: &Path, found: &[PathBuf]) -> Result<Library, String> {
        let (choices, notice) = Choices::load(dir);
        let (index, _refill) = Index::open(dir)?;
        let shared = Arc::new(Shared::default());
        let (jobs, inbox) = channel();
        let (own, _) = Index::open(dir)?;
        let thread = std::thread::Builder::new()
            .name("sound library".into())
            .spawn({
                let shared = shared.clone();
                move || worker::run(own, inbox, shared)
            })
            .map_err(|e| e.to_string())?;
        let found = found
            .iter()
            .filter(|p| p.is_dir())
            .filter_map(|p| p.to_str().map(str::to_owned))
            .collect();
        let mut lib = Library {
            dir: dir.to_path_buf(),
            choices,
            found,
            index,
            jobs: Some(jobs),
            thread: Some(thread),
            shared,
            notice,
        };
        lib.index
            .together(|i| i.sync_favourites(lib.choices.favourites.iter()))
            .map_err(|e| e.to_string())?;
        lib.scan()?;
        Ok(lib)
    }

    /// Every folder searched: found ones first, then yours.
    fn roots(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .found
            .iter()
            .filter(|f| !self.choices.left_out.contains(*f))
            .cloned()
            .collect();
        for f in &self.choices.folders {
            if !v.contains(f) {
                v.push(f.clone());
            }
        }
        v
    }

    /// A path as the library knows it, however it was typed: with forward
    /// slashes on Windows, through a link, or in another case where the
    /// disk doesn't mind.
    fn known_as(&self, path: &str) -> String {
        let known =
            |p: &str| self.choices.favourites.contains(p) || self.index.has(p).unwrap_or(false);
        if known(path) {
            return path.to_owned();
        }
        let real = std::fs::canonicalize(path).ok().and_then(|p| plain(&p));
        // The file may be away, so its spelling alone is tried too.
        let spelled = cfg!(windows).then(|| path.replace('/', "\\"));
        [real, spelled]
            .into_iter()
            .flatten()
            .find(|p| known(p))
            .unwrap_or_else(|| path.to_owned())
    }

    /// The same for a folder to search in: one of the library's, one inside
    /// them, or one around them.
    fn folder_known_as(&self, path: &str) -> String {
        let roots = self.roots();
        // What the browser sends, on every key press: no need to ask the disk.
        if roots.iter().any(|r| r == path) {
            return path.to_owned();
        }
        let real = std::fs::canonicalize(path).ok().and_then(|p| plain(&p));
        // The drive may be away, so its spelling alone is tried too.
        let spelled = cfg!(windows).then(|| path.replace('/', "\\"));
        [real, spelled]
            .into_iter()
            .flatten()
            .find(|f| {
                roots
                    .iter()
                    .any(|r| Path::new(f).starts_with(r) || Path::new(r).starts_with(f))
            })
            .unwrap_or_else(|| path.to_owned())
    }

    fn scan(&mut self) -> Result<(), String> {
        let job = Scan {
            number: self.shared.asked.fetch_add(1, Ordering::AcqRel) + 1,
            roots: self.roots(),
            favourites: self.choices.favourites.clone(),
        };
        self.jobs
            .as_ref()
            .and_then(|j| j.send(job).ok())
            .ok_or_else(|| "the library has stopped: restart Backline".to_string())
    }

    /// Stars follow files that moved. Called now and then from the app's
    /// timer; gives whether anything changed.
    pub fn tidy(&mut self) -> bool {
        let moved = match self.shared.moved.lock() {
            Ok(mut m) => std::mem::take(&mut *m),
            Err(_) => return false,
        };
        let mut changed = false;
        for (from, to) in moved {
            if self.choices.favourites.remove(&from) {
                self.choices.favourites.insert(to);
                changed = true;
            }
        }
        if changed {
            if let Err(e) = self.choices.save(&self.dir) {
                tracing::warn!("library: {e}");
            }
        }
        changed
    }

    /// Wait until everything has been looked at and listened to, for tests
    /// and the command line. Gives false after `limit`.
    pub fn settle(&mut self, limit: std::time::Duration) -> bool {
        let start = std::time::Instant::now();
        // Files on a drive that is away stay unheard; the thread rests then too.
        while self.shared.scanning() || self.shared.listening.load(Ordering::Acquire) {
            if start.elapsed() > limit {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.tidy();
        true
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.tidy();
    }
}

impl SoundLibrary for Library {
    fn state(&self) -> LibraryState {
        let counts = self.index.roots().unwrap_or_default();
        let folders: Vec<LibraryFolder> = self
            .roots()
            .into_iter()
            .map(|path| LibraryFolder {
                sounds: counts.iter().find(|(r, _)| *r == path).map_or(0, |c| c.1),
                missing: !Path::new(&path).is_dir(),
                found: self.found.contains(&path) && !self.choices.folders.contains(&path),
                path,
            })
            .collect();
        LibraryState {
            sounds: folders.iter().map(|f| f.sounds).sum(),
            folders,
            to_hear: self.index.to_hear().unwrap_or(0),
            scanning: self.shared.scanning(),
            revision: self.shared.revision.load(Ordering::Acquire),
            notice: self.notice.clone(),
        }
    }

    fn add_folder(&mut self, path: &str) -> Result<String, String> {
        let full = std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))?;
        if !full.is_dir() {
            return Err(format!("{path} is a file: add the folder it's in"));
        }
        let full = plain(&full).ok_or_else(|| format!("{path}: its name isn't Unicode"))?;
        if Path::new(&full).parent().is_none() {
            return Err("that's the whole disk: choose the folder your sounds are in".into());
        }
        if self.choices.left_out.contains(&full) && self.found.contains(&full) {
            let mut c = self.choices.clone();
            c.left_out.remove(&full);
            c.save(&self.dir)?;
            self.choices = c;
            self.scan()?;
            return Ok(full);
        }
        for r in self.roots() {
            if r == full {
                return Err(format!("{full} is in the library already"));
            }
            if Path::new(&full).starts_with(&r) {
                return Err(format!("{full} is in the library already, inside {r}"));
            }
        }
        let mut c = self.choices.clone();
        // A folder around ones you added takes their place.
        c.folders.retain(|f| !Path::new(f).starts_with(&full));
        c.folders.push(full.clone());
        c.save(&self.dir)?;
        self.choices = c;
        self.scan()?;
        Ok(full)
    }

    fn remove_folder(&mut self, path: &str) -> Result<String, String> {
        // It may be gone from the disk, so match what was stored as well.
        let full = std::fs::canonicalize(path).ok().and_then(|p| plain(&p));
        let root = self
            .roots()
            .into_iter()
            .find(|r| r == path || Some(r) == full.as_ref())
            .ok_or_else(|| format!("{path} isn't one of the library's folders"))?;
        let mut c = self.choices.clone();
        c.folders.retain(|f| *f != root);
        if self.found.contains(&root) {
            c.left_out.insert(root.clone());
        }
        c.save(&self.dir)?;
        self.choices = c;
        // Gone from searches now; the thread makes sure they stay gone.
        self.index.forget_root(&root).map_err(|e| e.to_string())?;
        self.scan()?;
        self.shared.changed();
        Ok(root)
    }

    fn rescan(&mut self) -> Result<(), String> {
        self.scan()
    }

    fn search(&self, q: &SoundQuery) -> Result<SoundPage, String> {
        let found = match &q.folder {
            Some(f) => self.index.search(&SoundQuery {
                folder: Some(self.folder_known_as(f)),
                ..q.clone()
            }),
            None => self.index.search(q),
        };
        found.map_err(|e| e.to_string())
    }

    fn sound(&self, path: &str) -> Result<Option<bl_commands::library::Sound>, String> {
        self.index
            .sound(&self.known_as(path))
            .map_err(|e| e.to_string())
    }

    fn favourite(&mut self, path: &str, on: Option<bool>) -> Result<bool, String> {
        self.tidy();
        let path = &*self.known_as(path);
        let starred = self.choices.favourites.contains(path);
        if !starred && !self.index.has(path).map_err(|e| e.to_string())? {
            return Err(format!("{path} isn't in the library"));
        }
        let on = on.unwrap_or(!starred);
        if on != starred {
            let mut c = self.choices.clone();
            if on {
                c.favourites.insert(path.to_owned());
            } else {
                c.favourites.remove(path);
            }
            c.save(&self.dir)?;
            self.choices = c;
        }
        self.index
            .set_favourite(path, on)
            .map_err(|e| e.to_string())?;
        self.shared.changed();
        Ok(on)
    }
}

/// A full path as people write it: Windows' `\\?\` in front is dropped.
fn plain(p: &Path) -> Option<String> {
    let s = p.to_str()?;
    Some(match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_owned(),
        _ => s.to_owned(),
    })
}
