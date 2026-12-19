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
//!     .session.lock      present while a session has the project open
//! ```
//!
//! **Crash recovery is a merge, not a replace.** An autosave is a CRDT
//! snapshot, so recovering imports it into the saved document: nothing in
//! either is lost, and the result is the union of both.

use bl_assets::{write_atomic, ProjectFolder, PROJECT_DIR};
use bl_model::Project;
use std::fs;
use std::path::{Path, PathBuf};

pub mod media;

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
    #[error("{0}")]
    Media(String),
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
}

pub struct ProjectBundle {
    folder: ProjectFolder,
    project: Project,
}

impl ProjectBundle {
    /// Create a new project folder at `root` (e.g. `.../My Song.backline`).
    pub fn create(root: impl AsRef<Path>, title: &str, peer: Option<u64>) -> Result<Self> {
        let root = root.as_ref();
        if root.join(PROJECT_DIR).join(SONG_FILE).exists() {
            return Err(ProjectError::AlreadyExists(root.to_path_buf()));
        }
        let folder = ProjectFolder::create(root)?;
        let mut project = Project::new(peer)?;
        project.set_title(title)?;
        let b = ProjectBundle { folder, project };
        b.save()?;
        b.take_lock()?;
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
        let b = ProjectBundle { folder, project };
        b.save()?;
        b.take_lock()?;
        Ok(b)
    }

    /// Open an existing project folder.
    pub fn open(root: impl AsRef<Path>, peer: Option<u64>) -> Result<(Self, OpenReport)> {
        let root = root.as_ref();
        let folder = ProjectFolder::open(root)?;
        let song = root.join(PROJECT_DIR).join(SONG_FILE);
        if !song.exists() {
            return Err(ProjectError::NoSong(root.to_path_buf()));
        }
        let project = Project::load(&fs::read(&song)?, peer)?;

        let lock = root.join(PROJECT_DIR).join(LOCK_FILE);
        let saved_at = fs::metadata(&song)?.modified()?;
        let newer_autosave = autosaves(root)?.into_iter().next_back().filter(|a| {
            fs::metadata(a)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t > saved_at)
        });
        let report = OpenReport {
            previous_session_unclean: lock.exists(),
            newer_autosave,
        };

        let b = ProjectBundle { folder, project };
        b.take_lock()?;
        Ok((b, report))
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

    fn project_dir(&self) -> PathBuf {
        self.root().join(PROJECT_DIR)
    }

    fn take_lock(&self) -> Result<()> {
        write_atomic(
            self.project_dir().join(LOCK_FILE),
            format!("pid {}\n", std::process::id()).as_bytes(),
        )?;
        Ok(())
    }

    /// Save the document and manifest. Crash-safe: each file is written to a
    /// temp file, flushed, then renamed into place.
    pub fn save(&self) -> Result<()> {
        write_atomic(self.project_dir().join(SONG_FILE), &self.project.save()?)?;
        self.folder.save()?;
        Ok(())
    }

    /// Write a rolling autosave and prune old ones. `now_ms` comes from the
    /// caller's clock. Returns the autosave's path.
    pub fn autosave(&self, now_ms: i64) -> Result<PathBuf> {
        let dir = self.project_dir().join(AUTOSAVE_DIR);
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("song-{now_ms:015}.loro"));
        write_atomic(&path, &self.project.save()?)?;
        let all = autosaves(self.root())?;
        if all.len() > KEEP_AUTOSAVES {
            for old in &all[..all.len() - KEEP_AUTOSAVES] {
                let _ = fs::remove_file(old);
            }
        }
        Ok(path)
    }

    /// Merge an autosave into the open project (CRDT import: lossless), then save.
    pub fn recover(&mut self, autosave: impl AsRef<Path>) -> Result<()> {
        let bytes = fs::read(autosave)?;
        self.project.import(&bytes)?;
        self.save()
    }

    /// Save and release the lock, handing back the document (still usable in
    /// memory). Dropping a bundle without closing it leaves the lock behind,
    /// which the next `open` reports as an unclean session.
    pub fn close(self) -> Result<Project> {
        self.save()?;
        let _ = fs::remove_file(self.project_dir().join(LOCK_FILE));
        Ok(self.project)
    }
}

/// Autosaves for a project folder, oldest first.
pub fn autosaves(root: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    let dir = root.as_ref().join(PROJECT_DIR).join(AUTOSAVE_DIR);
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
