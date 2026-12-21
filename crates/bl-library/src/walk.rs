//! Finding the sound files below a folder.
//!
//! Links to folders aren't followed (they can go round in circles), nor are
//! hidden files (a Mac leaves a "._Loop.aif" beside every file on a shared
//! drive) or the insides of song packages.

use bl_assets::decode::is_audio;
use std::path::{Path, PathBuf};

const MAX_DEPTH: usize = 48;
/// Most files taken from one folder.
pub const MAX_FILES: usize = 1_000_000;
/// Folders that are really one document.
const PACKAGES: [&str; 6] = ["app", "backline", "band", "logicx", "component", "vst3"];

/// One file found, with what tells us whether it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub size: u64,
    /// Seconds since 1970, or 0 when the system doesn't say.
    pub modified: i64,
}

/// Call `each` for every sound file below `root`; it returns false to stop.
/// Gives whether the walk saw everything: after one that didn't, a file that
/// wasn't seen may still be there.
pub fn walk(root: &Path, each: &mut impl FnMut(Found) -> bool) -> bool {
    let mut whole = true;
    let mut found = 0usize;
    let mut todo: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("library: {}: {e}", dir.display());
                whole = false;
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                whole = false;
                continue;
            };
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                whole = false;
                continue;
            };
            if kind.is_dir() {
                if depth < MAX_DEPTH && !is_package(&path) {
                    todo.push((path, depth + 1));
                }
                continue;
            }
            if !is_audio(&path) {
                continue;
            }
            // Follows a link to a file; a broken one is skipped.
            let Some(meta) = std::fs::metadata(&path).ok().filter(|m| m.is_file()) else {
                continue;
            };
            let Some(path) = path.to_str().map(str::to_owned) else {
                tracing::warn!(
                    "library: skipped {}: its name isn't Unicode",
                    path.display()
                );
                continue;
            };
            found += 1;
            if found > MAX_FILES {
                tracing::warn!(
                    "library: stopped at {MAX_FILES} files in {}",
                    root.display()
                );
                return false;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            if !each(Found {
                path,
                size: meta.len(),
                modified,
            }) {
                return false;
            }
        }
    }
    whole
}

fn is_package(dir: &Path) -> bool {
    dir.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PACKAGES.iter().any(|p| e.eq_ignore_ascii_case(p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(root: &Path) -> (Vec<String>, bool) {
        let mut v = Vec::new();
        let whole = walk(root, &mut |f| {
            let p = Path::new(&f.path).strip_prefix(root).unwrap();
            v.push(p.to_string_lossy().replace('\\', "/"));
            true
        });
        v.sort();
        (v, whole)
    }

    #[test]
    fn only_sounds_are_found_and_packages_and_hidden_files_are_passed_by() {
        let d = tempfile::tempdir().unwrap();
        for f in [
            "Kick.wav",
            "Deep/Er/Pad.AIF",
            "Deep/._Pad.aif",
            "Deep/notes.txt",
            "Song.logicx/Media/Take.wav",
            "Mine.backline/Audio Files/Vox.wav",
            ".cache/x.wav",
        ] {
            let p = d.path().join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        assert_eq!(
            names(d.path()),
            (vec!["Deep/Er/Pad.AIF".into(), "Kick.wav".into()], true)
        );
        assert_eq!(names(&d.path().join("gone")), (vec![], false));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_linked_into_itself_ends() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.wav"), b"x").unwrap();
        std::os::unix::fs::symlink(d.path(), d.path().join("round")).unwrap();
        std::os::unix::fs::symlink(d.path().join("nowhere.wav"), d.path().join("b.wav")).unwrap();
        assert_eq!(names(d.path()), (vec!["a.wav".into()], true));
    }
}
