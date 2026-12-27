//! Folders of things that can be made again: what's read often is kept ready
//! there, and each has a limit. When it's over, the longest unused go first.
//!
//! A new store of this kind says three things: which files are its own, how
//! much it may take up, and what's in use and stays. Nothing that can't be
//! made again belongs on a shelf (an installed plugin's settings, say, which
//! an old Version may still need).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Half-written files of a program that ended are cleared after so long.
const LITTER: Duration = Duration::from_secs(24 * 3600);
/// Reading one again within this says nothing new about when it was used:
/// not a write for every read.
const SAME_USE: Duration = Duration::from_secs(3600);

/// How a file on a shelf is seen by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Whole,
    /// Being written, or left by a program that ended.
    Part,
    /// Not ours: never touched.
    Other,
}

/// Clear what's unused until the rest takes up at most `limit` bytes. What
/// `keep` says yes to stays and isn't counted. Gives how many went.
pub fn make_room(
    dirs: &[PathBuf],
    limit: u64,
    kind: &dyn Fn(&Path) -> Kind,
    keep: &dyn Fn(&Path) -> bool,
) -> usize {
    let now = SystemTime::now();
    let mut unused: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    let mut gone = 0;
    for dir in dirs {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            let Some(m) = f.metadata().ok().filter(|m| m.is_file()) else {
                continue;
            };
            let at = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            match kind(&path) {
                Kind::Whole if !keep(&path) => unused.push((at, m.len(), path)),
                Kind::Part if now.duration_since(at).is_ok_and(|d| d > LITTER) => {
                    gone += usize::from(std::fs::remove_file(&path).is_ok());
                }
                _ => {}
            }
        }
    }
    unused.sort();
    let mut size: u64 = unused.iter().map(|f| f.1).sum();
    for (_, bytes, path) in unused {
        if size <= limit {
            break;
        }
        // One another program holds open stays for now.
        if std::fs::remove_file(&path).is_ok() {
            size -= bytes;
            gone += 1;
        }
    }
    if gone > 0 {
        tracing::info!("cleared {gone} unused files from the cache");
    }
    gone
}

/// It was used just now, so it's among the last to go.
pub fn used(path: &Path) {
    let now = SystemTime::now();
    let known = std::fs::metadata(path).and_then(|m| m.modified());
    let lately = known.is_ok_and(|at| now.duration_since(at).is_ok_and(|d| d < SAME_USE));
    if !lately {
        // Not being able to say so only makes it go sooner.
        if let Ok(f) = std::fs::File::options().append(true).open(path) {
            let _ = f.set_modified(now);
        }
    }
}

/// A file name as a shelf gives them: so many hex digits, then `.end`.
pub fn is_named(path: &Path, digits: usize, end: &str) -> bool {
    let name = path.file_name().and_then(|n| n.to_str());
    let stem = name.and_then(|n| n.strip_suffix(end)?.strip_suffix('.'));
    stem.is_some_and(|s| s.len() == digits && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(dir: &Path, name: &str, bytes: usize, hours_old: u64) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, vec![0; bytes]).unwrap();
        let f = std::fs::File::options().append(true).open(&p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(hours_old * 3600))
            .unwrap();
        p
    }

    fn kind(p: &Path) -> Kind {
        match p.extension().and_then(|e| e.to_str()) {
            Some("x") => Kind::Whole,
            Some("part") => Kind::Part,
            _ => Kind::Other,
        }
    }

    #[test]
    fn the_longest_unused_go_first_and_only_ours() {
        let d = tempfile::tempdir().unwrap();
        let old = put(d.path(), "old.x", 100, 90);
        let kept = put(d.path(), "kept.x", 5_000, 99);
        let mid = put(d.path(), "mid.x", 100, 50);
        let new = put(d.path(), "new.x", 100, 1);
        let theirs = put(d.path(), "notes.txt", 9_000, 999);
        let litter = put(d.path(), "1.part", 10, 30);
        let writing = put(d.path(), "2.part", 10, 0);
        std::fs::create_dir(d.path().join("folder.x")).unwrap();
        let dirs = [d.path().to_path_buf(), d.path().join("isn't there")];
        let keep = |p: &Path| p == kept;
        assert_eq!(make_room(&dirs, 250, &kind, &keep), 2);
        assert!(!old.exists() && !litter.exists());
        assert!([&kept, &mid, &new, &theirs, &writing]
            .iter()
            .all(|p| p.exists()));
        // One that's used again outlives a newer one that isn't.
        used(&mid);
        assert_eq!(make_room(&dirs, 100, &kind, &keep), 1);
        assert!(mid.exists() && !new.exists());
        assert_eq!(make_room(&dirs, 100, &kind, &keep), 0);
        assert_eq!(make_room(&dirs, 0, &kind, &|_| false), 2);
    }

    #[test]
    fn names_are_checked() {
        let is = |n: &str| is_named(Path::new(n), 4, "loro");
        assert!(is("00af.loro"));
        for no in [
            "00af.lor",
            "00a.loro",
            "00ag.loro",
            "00af",
            ".loro",
            "00af.loro.part",
        ] {
            assert!(!is(no), "{no}");
        }
    }
}
