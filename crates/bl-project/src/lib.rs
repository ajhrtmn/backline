//! A Backline project on disk: the CRDT document plus the readable folder
//! (plan §4b), saved together, with autosave and crash recovery.
//!
//! ```text
//! My Song.backline/
//!   Audio Files/ MIDI Files/ Samples/ Bounces/ Lyrics & Notes/
//!   Project/
//!     song.loro          the CRDT document (full history, for Versions)
//!     assets.json        the asset manifest
//!     Autosave/          rolling autosaves: song-<ms>.loro
//!     Alternates/        parallel versions of the song ([`alternates`])
//!     .session.lock      present while a session has the project open
//! ```
//!
//! **Crash recovery is a merge, not a replace.** An autosave is a CRDT
//! snapshot, so recovering imports it into the saved document: nothing in
//! either is lost, and the result is the union of both.

use crate::alternates::Alternates;
use crate::copies::{Copies, Settings};
use bl_assets::{write_atomic, ProjectFolder, PROJECT_DIR};
use bl_model::{Mark, Project};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

pub mod alternates;
pub mod copies;
pub mod history;
mod join;
pub mod media;
pub mod mixes;
pub mod print;
pub mod recording;
mod rf64;
pub mod shelf;
mod wav;
pub mod waves;

pub const SONG_FILE: &str = "song.loro";
pub const AUTOSAVE_DIR: &str = "Autosave";
pub const LOCK_FILE: &str = ".session.lock";
/// Autosaves kept (at one every 2 minutes, about 40 minutes of history).
pub const KEEP_AUTOSAVES: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Assets(#[from] bl_assets::AssetError),
    #[error(transparent)]
    Model(#[from] bl_model::ModelError),
    #[error("{0} already exists")]
    AlreadyExists(PathBuf),
    #[error("no song file in {0}")]
    NoSong(PathBuf),
    #[error("{0} is already open in another copy of Backline")]
    AlreadyOpen(PathBuf),
    #[error("{0}")]
    Media(String),
    #[error("{0}")]
    Alternate(String),
}

pub type Result<T> = std::result::Result<T, ProjectError>;

/// What `open` found about the previous session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenReport {
    /// The lock file was still there: the last session didn't close cleanly
    /// (a crash, a power cut, or another copy of Backline has it open).
    pub previous_session_unclean: bool,
    /// The newest autosave, if it is newer than the saved song. Offer to
    /// recover it with [`ProjectBundle::recover`].
    pub newer_autosave: Option<PathBuf>,
    /// The Alternate that was open couldn't be, so the song itself is: why.
    pub trouble: Option<String>,
}

/// An exclusive OS file lock on `Project/.session.lock`, held for as long as
/// the project is open. The OS releases it if Backline exits or crashes, so:
/// lock taken + file already there = the last session didn't close cleanly;
/// lock refused = the project is open in another copy of Backline right now.
struct SessionLock {
    file: Option<fs::File>,
    path: PathBuf,
}

impl SessionLock {
    /// Returns the lock and whether a previous session left its file behind.
    fn acquire(project_dir: &Path) -> Result<(Self, bool)> {
        let path = project_dir.join(LOCK_FILE);
        let existed = path.exists();
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(ProjectError::AlreadyOpen(
                    project_dir.parent().unwrap_or(project_dir).to_path_buf(),
                ))
            }
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        use std::io::Write;
        let mut f = &file;
        file.set_len(0)?;
        let _ = writeln!(f, "pid {}", std::process::id());
        Ok((
            SessionLock {
                file: Some(file),
                path,
            },
            existed,
        ))
    }

    /// Unlock and remove the file: the session ended cleanly.
    fn release(mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
    }
}

pub struct ProjectBundle {
    waves: waves::Waves,
    copies: OpenCopies,
    folder: ProjectFolder,
    /// The Alternate that's open; the song itself if it has none.
    project: Project,
    alternates: Alternates,
    /// The marks of those that aren't open, for the History lane.
    known: history::Known,
    /// How far its history was when it was last saved, if nothing newer was
    /// written beside it since.
    saved: RefCell<Option<Mark>>,
    lock: SessionLock,
}

/// The song's stretched copies while its folder is open: the work on them
/// ends before the folder is let go.
struct OpenCopies(Copies);

impl OpenCopies {
    fn of(folder: &ProjectFolder) -> OpenCopies {
        let cache = folder.root().join(PROJECT_DIR).join(media::CACHE_DIR);
        OpenCopies(Copies::new(cache, Settings::default()))
    }
}

impl Drop for OpenCopies {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl ProjectBundle {
    /// Create a new project folder at `root` (e.g. `.../My Song.backline`).
    pub fn create(root: impl AsRef<Path>, title: &str, peer: Option<u64>) -> Result<Self> {
        let root = root.as_ref();
        if root.join(PROJECT_DIR).join(SONG_FILE).exists() {
            return Err(ProjectError::AlreadyExists(root.to_path_buf()));
        }
        let folder = ProjectFolder::create(root)?;
        let (lock, _) = SessionLock::acquire(&root.join(PROJECT_DIR))?;
        let mut project = Project::new(peer)?;
        project.set_title(title)?;
        let b = ProjectBundle {
            waves: waves::Waves::of(&folder),
            copies: OpenCopies::of(&folder),
            known: Default::default(),
            folder,
            project,
            alternates: Alternates::none(),
            saved: RefCell::default(),
            lock,
        };
        b.save()?;
        Ok(b)
    }

    /// Create a project folder at `root` holding an existing in-memory project
    /// (Save As for an untitled song). History, Versions and undo come along.
    pub fn create_with(root: impl AsRef<Path>, project: Project) -> Result<Self> {
        let root = root.as_ref();
        if root.join(PROJECT_DIR).join(SONG_FILE).exists() {
            return Err(ProjectError::AlreadyExists(root.to_path_buf()));
        }
        let folder = ProjectFolder::create(root)?;
        let (lock, _) = SessionLock::acquire(&root.join(PROJECT_DIR))?;
        let b = ProjectBundle {
            waves: waves::Waves::of(&folder),
            copies: OpenCopies::of(&folder),
            known: Default::default(),
            folder,
            project,
            alternates: Alternates::none(),
            saved: RefCell::default(),
            lock,
        };
        b.save()?;
        Ok(b)
    }

    /// Open an existing project folder.
    pub fn open(root: impl AsRef<Path>, peer: Option<u64>) -> Result<(Self, OpenReport)> {
        let root = root.as_ref();
        let folder = ProjectFolder::open(root)?;
        // Lock first, so a second copy of Backline is refused before reading anything.
        let (lock, unclean) = SessionLock::acquire(&root.join(PROJECT_DIR))?;
        let song = root.join(PROJECT_DIR).join(SONG_FILE);
        let dir = root.join(PROJECT_DIR);
        let mut alternates = Alternates::read(&dir);
        let mut trouble = None;
        let mut loaded = None;
        if alternates.open_id() != alternates::MAIN {
            let id = alternates.open_id().to_owned();
            match Self::read_alternate(&dir, &alternates, &id, peer) {
                Ok(p) => loaded = Some(Ok(p)),
                Err(e) => {
                    tracing::warn!("{e}");
                    trouble = Some(e.to_string());
                    alternates.fall_back();
                }
            }
        }
        let loaded = loaded.unwrap_or_else(|| {
            if !song.exists() {
                return Err(ProjectError::NoSong(root.to_path_buf()));
            }
            Self::read_alternate(&dir, &alternates, alternates::MAIN, peer)
        });
        let project = match loaded {
            Ok(p) => p,
            Err(e) => {
                // Don't leave a lock behind that would look like a crash next time.
                if !unclean {
                    lock.release();
                }
                return Err(e);
            }
        };

        let report = OpenReport {
            previous_session_unclean: unclean,
            newer_autosave: alternates::newer_autosave(&dir, alternates.open_id())?,
            trouble,
        };

        let b = ProjectBundle {
            waves: waves::Waves::of(&folder),
            copies: OpenCopies::of(&folder),
            known: Default::default(),
            folder,
            saved: RefCell::new(Some(project.mark())),
            project,
            alternates,
            lock,
        };
        print::clear_unfinished(&b.cache_dir());
        Ok((b, report))
    }

    /// Bring what can be made again back under its limits, the longest
    /// unused first. Stretched copies, conversions and what was compared by
    /// ear see to that themselves, as they're made.
    pub fn tidy(&self) {
        let cache = self.cache_dir();
        waves::make_room(&cache);
        history::make_room(&cache);
    }

    pub fn root(&self) -> &Path {
        self.folder.root()
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn project_mut(&mut self) -> &mut Project {
        &mut self.project
    }
    pub fn folder(&self) -> &ProjectFolder {
        &self.folder
    }
    pub fn folder_mut(&mut self) -> &mut ProjectFolder {
        &mut self.folder
    }

    /// Save the document and manifest. Crash-safe: each file is written to a
    /// temp file, flushed, then renamed into place.
    pub fn save(&self) -> Result<()> {
        let mark = self.project.mark();
        let file = alternates::file_of(&self.dir(), self.alternates.open_id());
        write_atomic(file, &self.project.save()?)?;
        self.saved.replace(Some(mark));
        self.write_unsaved_left()?;
        self.folder.save()?;
        Ok(())
    }

    /// The same, if there's anything to save.
    pub(crate) fn save_if_changed(&self) -> Result<()> {
        let file = alternates::file_of(&self.dir(), self.alternates.open_id());
        let same = self.saved.borrow().as_ref() == Some(&self.project.mark());
        if same && file.exists() {
            return Ok(());
        }
        self.save()
    }

    /// Write a rolling autosave and prune old ones. `now_ms` comes from the
    /// caller's clock. Returns the autosave's path.
    pub fn autosave(&self, now_ms: i64) -> Result<PathBuf> {
        let dir = alternates::autosave_dir(&self.dir(), self.alternates.open_id());
        fs::create_dir_all(&dir)?;
        // What's saved has to be newer than this once it's left.
        self.saved.replace(None);
        // Names sort in time order and the oldest are pruned, so a clock that
        // jumps backwards (or a negative time) must never make the newest
        // autosave look oldest: always name it after the last one.
        let last = autosaves_in(&dir)?
            .last()
            .and_then(|p| {
                p.file_stem()?
                    .to_str()?
                    .strip_prefix("song-")?
                    .parse::<i64>()
                    .ok()
            })
            .unwrap_or(-1);
        let stamp = now_ms.max(last + 1).clamp(0, 999_999_999_999_999);
        let path = dir.join(format!("song-{stamp:015}.loro"));
        write_atomic(&path, &self.project.save()?)?;
        let all = autosaves_in(&dir)?;
        if all.len() > KEEP_AUTOSAVES {
            for old in &all[..all.len() - KEEP_AUTOSAVES] {
                let _ = fs::remove_file(old);
            }
        }
        Ok(path)
    }

    /// Merge an autosave into the open project (CRDT import: lossless), then
    /// save. One of another Alternate is refused: merged, there'd be no
    /// telling them apart again.
    pub fn recover(&mut self, autosave: impl AsRef<Path>) -> Result<()> {
        let bytes = fs::read(autosave)?;
        let of = self.open_alternate();
        self.alternates.check(of, &Project::load(&bytes, None)?)?;
        self.project.import(&bytes)?;
        self.save()
    }

    /// Release the lock and hand back the document, without saving. Call
    /// after a successful [`Self::save`].
    pub fn release(self) -> Project {
        let ProjectBundle {
            project,
            lock,
            copies,
            waves,
            ..
        } = self;
        drop(copies);
        drop(waves);
        lock.release();
        project
    }

    /// Let go of the project the way a crash would: the OS lock is dropped but
    /// the lock file stays, so the next open reports an unclean session. For
    /// crash tests, and nothing is saved.
    pub fn abandon(self) -> Project {
        let ProjectBundle {
            project,
            lock,
            copies,
            waves,
            ..
        } = self;
        drop(copies);
        drop(waves);
        drop(lock);
        project
    }

    /// Save and release the lock, handing back the document (still usable in
    /// memory). Dropping a bundle without closing it leaves the lock behind,
    /// which the next `open` reports as an unclean session.
    pub fn close(self) -> Result<Project> {
        self.save()?;
        // Nobody waits for a song that's been closed.
        self.tidy();
        let ProjectBundle {
            project,
            lock,
            copies,
            waves,
            ..
        } = self;
        drop(copies);
        drop(waves);
        lock.release();
        Ok(project)
    }
}

/// Autosaves of a project folder's song, oldest first.
pub fn autosaves(root: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    autosaves_in(&root.as_ref().join(PROJECT_DIR).join(AUTOSAVE_DIR))
}

fn autosaves_in(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut v: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("song-") && n.ends_with(".loro"))
        })
        .collect();
    v.sort(); // zero-padded timestamps sort in time order
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::NodeKind;

    fn names(b: &ProjectBundle) -> Vec<String> {
        b.project()
            .snapshot()
            .walk()
            .into_iter()
            .map(|(_, n)| n.name.clone())
            .collect()
    }

    #[test]
    fn create_save_close_open_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("My Song.backline");
        let mut b = ProjectBundle::create(&root, "My Song", Some(1)).unwrap();
        b.project_mut()
            .add_node(None, NodeKind::AudioTrack, "Gtr")
            .unwrap();
        b.close().unwrap();

        let (b, report) = ProjectBundle::open(&root, Some(2)).unwrap();
        assert_eq!(report, OpenReport::default());
        assert_eq!(b.project().snapshot().title, "My Song");
        assert_eq!(names(&b), vec!["Gtr"]);
        assert!(root.join("Audio Files").is_dir());
        assert!(matches!(
            ProjectBundle::create(&root, "again", None),
            Err(ProjectError::AlreadyExists(_))
        ));
    }

    #[test]
    fn a_project_cannot_be_open_twice() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Twice.backline");
        let first = ProjectBundle::create(&root, "Twice", None).unwrap();
        assert!(matches!(
            ProjectBundle::open(&root, None),
            Err(ProjectError::AlreadyOpen(_))
        ));
        // Closing releases it; the next open is clean.
        first.close().unwrap();
        let (again, report) = ProjectBundle::open(&root, None).unwrap();
        assert!(!report.previous_session_unclean);
        // A crash (drop without close) releases the OS lock but leaves the
        // file, so the next open succeeds and reports it.
        drop(again);
        let (_third, report) = ProjectBundle::open(&root, None).unwrap();
        assert!(report.previous_session_unclean);
    }

    #[test]
    fn a_failed_open_leaves_no_lock_behind() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Broken.backline");
        ProjectBundle::create(&root, "Broken", None)
            .unwrap()
            .close()
            .unwrap();
        fs::write(root.join(PROJECT_DIR).join(SONG_FILE), b"not a song").unwrap();
        assert!(ProjectBundle::open(&root, None).is_err());
        assert!(!root.join(PROJECT_DIR).join(LOCK_FILE).exists());
    }

    #[test]
    fn crash_is_detected_and_autosave_recovered_without_loss() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("S.backline");
        let mut b = ProjectBundle::create(&root, "S", Some(1)).unwrap();
        b.project_mut()
            .add_node(None, NodeKind::AudioTrack, "Saved")
            .unwrap();
        b.save().unwrap();

        // Work after the last save, caught only by an autosave...
        std::thread::sleep(std::time::Duration::from_millis(20));
        b.project_mut()
            .add_node(None, NodeKind::AudioTrack, "Autosaved")
            .unwrap();
        b.autosave(1_000).unwrap();
        // ...then the app dies without closing.
        drop(b);

        let (mut b, report) = ProjectBundle::open(&root, Some(1)).unwrap();
        assert!(report.previous_session_unclean);
        let auto = report.newer_autosave.expect("newer autosave offered");
        assert_eq!(names(&b), vec!["Saved"]);

        b.recover(&auto).unwrap();
        assert_eq!(names(&b), vec!["Saved", "Autosaved"]);
        b.close().unwrap();

        let (_, report) = ProjectBundle::open(&root, None).unwrap();
        assert!(!report.previous_session_unclean);
        assert_eq!(report.newer_autosave, None, "recovered work is now saved");
    }

    #[test]
    fn autosaves_are_pruned() {
        let d = tempfile::tempdir().unwrap();
        let b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
        for i in 0..(KEEP_AUTOSAVES as i64 + 5) {
            b.autosave(i).unwrap();
        }
        let all = autosaves(b.root()).unwrap();
        assert_eq!(all.len(), KEEP_AUTOSAVES);
        assert!(all[0].to_string_lossy().contains("song-000000000000005"));
    }

    #[test]
    fn opening_a_folder_without_a_song_fails_cleanly() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Empty.backline");
        ProjectFolder::create(&root).unwrap();
        assert!(matches!(
            ProjectBundle::open(&root, None),
            Err(ProjectError::NoSong(_))
        ));
    }
}
