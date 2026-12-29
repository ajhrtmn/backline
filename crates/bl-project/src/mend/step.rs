//! One repair of a song's folder: files that change places, so that it can
//! be undone and done again, and a power cut in the middle of it can be
//! finished.
//!
//! ```text
//! Project/Mended/0001/
//!   step.json     what it is, which files, and where it was going
//!   old-0 new-0   what isn't in its place now: the old one after a repair,
//!                 the new one after its undo
//! ```
//!
//! Files are moved, never copied, so a repair costs only what's new in it.
//! What's worked on after a repair isn't lost by its undo either: it becomes
//! the "new" one, and doing it again brings it back.

use crate::{ProjectError, Result};
use bl_assets::{AUDIO_DIR, BOUNCES_DIR, MIDI_DIR, PROJECT_DIR, SAMPLES_DIR};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Component, Path, PathBuf};

pub const MENDED_DIR: &str = "Mended";
const NOTE: &str = "step.json";
/// A note larger than this isn't one of ours.
const MOST_NOTE: u64 = 16 << 20;

/// What a repair does to the disk, so that a test can cut the power.
pub trait Disk {
    fn write(&self, file: &Path, bytes: &[u8]) -> io::Result<()>;
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove(&self, file: &Path) -> io::Result<()>;
}

/// The real one.
pub struct Real;

impl Disk for Real {
    fn write(&self, file: &Path, bytes: &[u8]) -> io::Result<()> {
        bl_assets::write_atomic(file, bytes)
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        // Costs nothing where the file system can share what's in a file.
        std::fs::copy(from, to)?;
        // One from a backup may be locked, and its copy with it.
        let mut about = to.metadata()?.permissions();
        if about.readonly() {
            #[cfg(unix)]
            std::os::unix::fs::PermissionsExt::set_mode(&mut about, 0o644);
            #[cfg(not(unix))]
            about.set_readonly(false);
            std::fs::set_permissions(to, about)?;
        }
        std::fs::OpenOptions::new().write(true).open(to)?.sync_all()
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
    fn remove(&self, file: &Path) -> io::Result<()> {
        std::fs::remove_file(file)
    }
}

/// What comes in a file's place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum New {
    Bytes(Vec<u8>),
    /// The same as this file, which stays where it is.
    Like(PathBuf),
    Gone,
}

/// A file of the song, from its folder on with `/` between, and what comes
/// in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap {
    pub path: String,
    pub new: New,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Now {
    /// On its way there: a power cut leaves this.
    Doing,
    Done,
    Undoing,
    Undone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Part {
    path: String,
    had: bool,
    has: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Note {
    says: String,
    at_ms: i64,
    /// Sounds nothing used, put aside (`crate::clean`): they're let go of
    /// after a while, and the list of sounds isn't one of the files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    clean: bool,
    now: Now,
    parts: Vec<Part>,
}

/// A repair that was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub number: u32,
    pub says: String,
    pub at_ms: i64,
    /// It's in place, and not undone.
    pub done: bool,
    /// Sounds nothing used, put aside.
    pub clean: bool,
    /// The files it's about.
    pub paths: Vec<String>,
}

fn no(why: impl Into<String>) -> ProjectError {
    ProjectError::Media(why.into())
}

/// A repair only touches the song's own files, whatever a note from outside
/// says.
pub(crate) fn is_ours(path: &str) -> bool {
    let plain = |c: Component| matches!(c, Component::Normal(_));
    let first = path.split('/').next().unwrap_or("");
    let dirs = [PROJECT_DIR, AUDIO_DIR, MIDI_DIR, SAMPLES_DIR, BOUNCES_DIR];
    dirs.contains(&first)
        && path.len() <= 1_024
        && path.contains('/')
        && !path.contains(['\\', ':', '\0'])
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
        && Path::new(path).components().all(plain)
}

fn is_there(file: &Path) -> bool {
    file.symlink_metadata().is_ok()
}

/// The folder a file is in is one of the song's, not a link out of it.
fn stays_inside(root: &Path, path: &str) -> bool {
    let mut at = root.to_path_buf();
    let dirs = path.rsplit_once('/').map_or("", |(d, _)| d);
    dirs.split('/').all(|d| {
        at.push(d);
        !at.symlink_metadata().is_ok_and(|m| m.is_symlink())
    })
}

fn store(root: &Path) -> PathBuf {
    root.join(PROJECT_DIR).join(MENDED_DIR)
}

fn read_note(dir: &Path) -> Option<Note> {
    let file = dir.join(NOTE);
    let small = file.symlink_metadata().ok()?;
    if !small.is_file() || small.len() > MOST_NOTE {
        return None;
    }
    let note: Note = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    note.parts.iter().all(|p| is_ours(&p.path)).then_some(note)
}

/// Every repair's folder, oldest first.
fn steps(root: &Path) -> Vec<(u32, PathBuf)> {
    let dir = store(root);
    if dir.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return Vec::new();
    }
    let mut all: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
        .collect();
    all.sort();
    all
}

/// Carry a step to the end it was going to. The same thing again does
/// nothing, so it can be cut off anywhere and begun again.
///
/// If a file can't be moved (it's open in another program), those that were
/// go back: a song is never left half of each.
fn go(disk: &dyn Disk, root: &Path, dir: &Path, mut note: Note) -> Result<()> {
    let forth = match note.now {
        Now::Doing => true,
        Now::Undoing => false,
        Now::Done | Now::Undone => return Ok(()),
    };
    let went = shift(disk, root, dir, &note, forth);
    let forth = forth == went.is_ok();
    if went.is_err() {
        // If this can't be done either, the next start goes on with it.
        shift(disk, root, dir, &note, forth)?;
    }
    note.now = if forth { Now::Done } else { Now::Undone };
    if let Err(e) = write_note(disk, dir, &note) {
        // Every file is where it belongs: only that isn't written down, and
        // the next start does so.
        tracing::warn!("{}: {e}", dir.display());
    }
    went
}

fn shift(disk: &dyn Disk, root: &Path, dir: &Path, note: &Note, forth: bool) -> Result<()> {
    for (i, p) in note.parts.iter().enumerate() {
        if !stays_inside(root, &p.path) {
            return Err(no(format!("{} is behind a link", p.path)));
        }
        let place = root.join(&p.path);
        let (old, new) = (dir.join(format!("old-{i}")), dir.join(format!("new-{i}")));
        let (leaves, left, comes, came) = match forth {
            true => (p.had, old, p.has, new),
            false => (p.has, new, p.had, old),
        };
        if leaves && !is_there(&left) && is_there(&place) {
            disk.rename(&place, &left)?;
        }
        if comes && is_there(&came) {
            if let Some(d) = place.parent() {
                std::fs::create_dir_all(d)?;
            }
            // Something came there since, from a cloud folder say. Nothing
            // is ever written over.
            if is_there(&place) {
                let names = (0..).map(|k| dir.join(format!("aside-{i}-{k}")));
                if let Some(aside) = { names }.find(|f| !is_there(f)) {
                    disk.rename(&place, &aside)?;
                }
            }
            disk.rename(&came, &place)?;
        }
    }
    Ok(())
}

/// Clear what's left of a repair that never began: files that were on their
/// way in. One that has put anything aside is let be.
fn sweep(disk: &dyn Disk, dir: &Path) {
    let files = || std::fs::read_dir(dir).into_iter().flatten().flatten();
    let name = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().into_owned();
    if files().any(|e| name(&e) == NOTE || name(&e).starts_with("old-")) {
        return;
    }
    for e in files().filter(|e| name(e).starts_with("new-") || name(e).starts_with(NOTE)) {
        let _ = disk.remove(&e.path());
    }
    let _ = std::fs::remove_dir(dir);
}

fn write_note(disk: &dyn Disk, dir: &Path, note: &Note) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(note).map_err(|e| no(e.to_string()))?;
    Ok(disk.write(&dir.join(NOTE), &bytes)?)
}

/// Make a repair. Until all that's new is safely on the disk, nothing of the
/// song has been touched.
pub fn make(disk: &dyn Disk, root: &Path, says: &str, at_ms: i64, swaps: &[Swap]) -> Result<()> {
    make_as(disk, root, says, at_ms, swaps, false)
}

/// Put sounds aside that nothing uses.
pub fn clean(disk: &dyn Disk, root: &Path, says: &str, at_ms: i64, paths: &[String]) -> Result<()> {
    let gone = |p: &String| Swap {
        path: p.clone(),
        new: New::Gone,
    };
    let swaps: Vec<Swap> = paths.iter().map(gone).collect();
    make_as(disk, root, says, at_ms, &swaps, true)
}

fn make_as(
    disk: &dyn Disk,
    root: &Path,
    says: &str,
    at_ms: i64,
    swaps: &[Swap],
    clean: bool,
) -> Result<()> {
    for s in swaps {
        if !is_ours(&s.path) || !stays_inside(root, &s.path) {
            return Err(no(format!("{} isn't a file of the song", s.path)));
        }
    }
    if store(root).symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return Err(no("the song's Mended folder is a link"));
    }
    let before = steps(root);
    before.iter().for_each(|(_, dir)| sweep(disk, dir));
    let number = before.last().map_or(Some(1), |(n, _)| n.checked_add(1));
    let number = number.ok_or_else(|| no("the song's Mended folder isn't in order"))?;
    let dir = store(root).join(format!("{number:04}"));
    std::fs::create_dir_all(&dir)?;
    let note = Note {
        says: says.into(),
        at_ms,
        clean,
        now: Now::Doing,
        parts: Vec::new(),
    };
    let note = match bring(disk, root, &dir, note, swaps) {
        Ok(n) => n,
        Err(e) => {
            sweep(disk, &dir);
            return Err(e);
        }
    };
    go(disk, root, &dir, note).inspect_err(|_| {
        // All is back where it was: there's nothing to make again.
        if read_note(&dir).is_some_and(|n| n.now == Now::Undone) {
            let _ = disk.remove(&dir.join(NOTE));
            sweep(disk, &dir);
        }
    })
}

/// All that's new, on the disk, and then a note of what it's for.
fn bring(disk: &dyn Disk, root: &Path, dir: &Path, mut note: Note, swaps: &[Swap]) -> Result<Note> {
    for (i, s) in swaps.iter().enumerate() {
        let new = dir.join(format!("new-{i}"));
        match &s.new {
            New::Bytes(b) => disk.write(&new, b)?,
            New::Like(f) => disk.copy(f, &new)?,
            New::Gone => {}
        }
        note.parts.push(Part {
            path: s.path.clone(),
            had: is_there(&root.join(&s.path)),
            has: s.new != New::Gone,
        });
    }
    write_note(disk, dir, &note)?;
    Ok(note)
}

/// Whether a power cut left one half done. Changes nothing.
pub fn is_half_done(root: &Path) -> bool {
    let notes = steps(root).into_iter().filter_map(|(_, d)| read_note(&d));
    let half = |n: Note| matches!(n.now, Now::Doing | Now::Undoing);
    { notes }.any(half)
}

/// Finish what a power cut left half done. Says whether there was any.
pub fn finish(disk: &dyn Disk, root: &Path) -> Result<bool> {
    let mut any = false;
    for (_, dir) in steps(root) {
        let Some(note) = read_note(&dir) else {
            continue;
        };
        if matches!(note.now, Now::Doing | Now::Undoing) {
            go(disk, root, &dir, note)?;
            any = true;
        }
    }
    Ok(any)
}

/// The repairs made in this song, oldest first.
pub fn made(root: &Path) -> Vec<Made> {
    let all = steps(root).into_iter();
    all.filter_map(|(number, dir)| {
        let n = read_note(&dir)?;
        Some(Made {
            number,
            says: n.says,
            at_ms: n.at_ms,
            done: matches!(n.now, Now::Doing | Now::Done),
            clean: n.clean,
            paths: n.parts.into_iter().map(|p| p.path).collect(),
        })
    })
    .collect()
}

fn turn(disk: &dyn Disk, root: &Path, number: u32, to: Now) -> Result<()> {
    let dir = store(root).join(format!("{number:04}"));
    let mut note = read_note(&dir).ok_or_else(|| no("that repair's note can't be read"))?;
    // A name may have been given to another sound since: one that's recorded
    // after a clean-up, say. That one stays where the song knows it.
    let taken: Vec<String> = note.parts.iter().map(|p| p.path.clone()).collect();
    for (i, p) in note.parts.iter_mut().enumerate() {
        let (comes, came) = match to {
            Now::Doing => (p.has && !p.had, format!("new-{i}")),
            _ => (p.had && !p.has, format!("old-{i}")),
        };
        let sound = !p.path.starts_with(PROJECT_DIR);
        if !(comes && sound && is_there(&dir.join(came)) && is_there(&root.join(&p.path))) {
            continue;
        }
        let (stem, end) = p.path.rsplit_once('.').unwrap_or((&p.path, "wav"));
        let names = (2..).map(|k| format!("{stem} {k}.{end}"));
        let free = |n: &String| !taken.contains(n) && !is_there(&root.join(n));
        match { names }.find(free) {
            Some(n) if note.clean => p.path = n,
            _ => return Err(no(format!("another sound is called {} now", p.path))),
        }
    }
    note.now = to;
    write_note(disk, &dir, &note)?;
    go(disk, root, &dir, note)
}

/// Take back the last repair that's in place.
pub fn undo(disk: &dyn Disk, root: &Path) -> Result<Made> {
    let last = made(root).into_iter().rev().find(|m| m.done);
    let last = last.ok_or_else(|| no("there's no repair to take back"))?;
    turn(disk, root, last.number, Now::Undoing)?;
    // Where things are now: a name may have been taken.
    Ok(made(root)
        .into_iter()
        .find(|m| m.number == last.number)
        .unwrap_or(last))
}

/// Make the repair again that was taken back last, if none was made since.
pub fn redo(disk: &dyn Disk, root: &Path) -> Result<Made> {
    let all = made(root);
    let after = all.iter().rposition(|m| m.done).map_or(0, |i| i + 1);
    let next = all.get(after);
    let next = next.ok_or_else(|| no("there's no repair to make again"))?;
    turn(disk, root, next.number, Now::Doing)?;
    Ok(next.clone())
}

/// Take back one clean-up, whatever was done since.
pub fn put_back(disk: &dyn Disk, root: &Path, number: u32) -> Result<Made> {
    let is_it = |m: &Made| m.number == number && m.clean && m.done;
    if !made(root).iter().any(is_it) {
        return Err(no("there's no such clean-up in the bin"));
    }
    turn(disk, root, number, Now::Undoing)?;
    let now = made(root).into_iter().find(|m| m.number == number);
    now.ok_or_else(|| no("that clean-up's note can't be read"))
}

/// The bytes a step holds.
pub fn holds(root: &Path, number: u32) -> u64 {
    let dir = std::fs::read_dir(store(root).join(format!("{number:04}")));
    let files = dir.into_iter().flatten().flatten();
    let size = files.filter_map(|e| e.metadata().ok()).map(|m| m.len());
    size.sum()
}

/// Let go of what the repairs replaced: the person said so. Gives the bytes
/// that came free.
pub fn forget(root: &Path) -> Result<u64> {
    let of: Vec<u32> = made(root)
        .iter()
        .filter(|m| !m.clean)
        .map(|m| m.number)
        .collect();
    forget_these(root, &of)
}

pub(crate) fn forget_these(root: &Path, numbers: &[u32]) -> Result<u64> {
    let mut free = 0;
    for (_, dir) in steps(root).into_iter().filter(|(n, _)| numbers.contains(n)) {
        // Only what we put there, so nothing else can go with it.
        let Some(note) = read_note(&dir) else {
            continue;
        };
        if matches!(note.now, Now::Doing | Now::Undoing) {
            continue;
        }
        // A folder lay where a file belongs: not ours to clear.
        if (0..note.parts.len()).any(|i| dir.join(format!("old-{i}")).is_dir()) {
            continue;
        }
        for i in 0..note.parts.len() {
            for f in [dir.join(format!("old-{i}")), dir.join(format!("new-{i}"))] {
                if let Ok(m) = f.symlink_metadata() {
                    std::fs::remove_file(&f)?;
                    free += m.len();
                }
            }
        }
        std::fs::remove_file(dir.join(NOTE))?;
        let _ = std::fs::remove_dir(&dir);
    }
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::fs;

    /// The power goes after so many writes.
    struct Cut(Cell<usize>);

    impl Cut {
        fn next(&self) -> io::Result<()> {
            match self.0.get().checked_sub(1) {
                Some(n) => {
                    self.0.set(n);
                    Ok(())
                }
                None => Err(io::Error::other("the power went")),
            }
        }
    }

    impl Disk for Cut {
        fn write(&self, f: &Path, b: &[u8]) -> io::Result<()> {
            if let Err(e) = self.next() {
                // What was half written is beside it, as `write_atomic` leaves it.
                let mut torn = f.as_os_str().to_owned();
                torn.push(".tmp");
                fs::write(torn, &b[..b.len() / 2])?;
                return Err(e);
            }
            fs::write(f, b)
        }
        fn copy(&self, a: &Path, b: &Path) -> io::Result<()> {
            if let Err(e) = self.next() {
                let half = fs::read(a)?;
                fs::write(b, &half[..half.len() / 2])?;
                return Err(e);
            }
            fs::copy(a, b).map(drop)
        }
        fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
            self.next()?;
            fs::rename(a, b)
        }
        fn remove(&self, f: &Path) -> io::Result<()> {
            self.next()?;
            fs::remove_file(f)
        }
    }

    /// Everything in the song but the repairs' own folder.
    fn all(root: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for d in [PROJECT_DIR, AUDIO_DIR] {
            for f in fs::read_dir(root.join(d)).into_iter().flatten().flatten() {
                if f.file_type().unwrap().is_file() {
                    let name = f.file_name().into_string().unwrap();
                    out.insert(format!("{d}/{name}"), fs::read(f.path()).unwrap());
                }
            }
        }
        out
    }

    fn song() -> (tempfile::TempDir, Vec<Swap>) {
        let d = tempfile::tempdir().unwrap();
        for dir in [PROJECT_DIR, AUDIO_DIR] {
            fs::create_dir(d.path().join(dir)).unwrap();
        }
        fs::write(d.path().join("Project/song.loro"), "broken").unwrap();
        fs::write(d.path().join("Project/song 2.loro"), "a copy").unwrap();
        fs::write(d.path().join("elsewhere.wav"), "sound").unwrap();
        let swap = |path: &str, new| Swap {
            path: path.into(),
            new,
        };
        let swaps = vec![
            swap("Project/song.loro", New::Bytes(b"whole".to_vec())),
            swap("Project/song 2.loro", New::Gone),
            swap(
                "Audio Files/a.wav",
                New::Like(d.path().join("elsewhere.wav")),
            ),
        ];
        (d, swaps)
    }

    #[test]
    fn a_repair_is_undone_and_done_again_with_what_was_worked_on_since() {
        let (d, swaps) = song();
        let root = d.path();
        let was = all(root);
        make(&Real, root, "Mended", 1, &swaps).unwrap();
        let mended = all(root);
        assert_eq!(mended.len(), 2);
        assert_eq!(mended["Project/song.loro"], b"whole");
        fs::write(root.join("Project/song.loro"), "whole and more").unwrap();
        undo(&Real, root).unwrap();
        assert_eq!(all(root), was);
        assert!(undo(&Real, root).is_err());
        redo(&Real, root).unwrap();
        assert_eq!(all(root)["Project/song.loro"], b"whole and more");
        assert!(redo(&Real, root).is_err());
        assert!(forget(root).unwrap() > 0);
        assert!(made(root).is_empty() && all(root).len() == 2);
    }

    #[test]
    fn the_power_going_at_any_write_leaves_the_old_or_the_new() {
        let mut cuts = 0;
        for after in 0.. {
            let (d, swaps) = song();
            let root = d.path();
            let was = all(root);
            let cut = Cut(Cell::new(after));
            let made_it = make(&cut, root, "Mended", 1, &swaps).is_ok();
            // The next start may lose the power as well.
            let _ = finish(&Cut(Cell::new(1)), root);
            finish(&Real, root).unwrap();
            let now = all(root);
            let new = now.get("Project/song.loro").is_some_and(|b| b == b"whole");
            assert!(new || now == was, "cut after {after}: {now:?}");
            assert!(new || !made_it);
            if new {
                assert_eq!(now.len(), 2);
                // And the same on the way back.
                for back in 0..12 {
                    let _ = undo(&Cut(Cell::new(back)), root);
                    finish(&Real, root).unwrap();
                    let _ = redo(&Cut(Cell::new(back)), root);
                    finish(&Real, root).unwrap();
                }
                while undo(&Real, root).is_ok() {}
                assert_eq!(all(root), was);
            }
            cuts = after;
            if made_it {
                break;
            }
        }
        assert!(cuts >= 7, "only {cuts} writes");
    }

    #[test]
    fn a_note_from_outside_reaches_nothing_but_the_song() {
        for bad in [
            "../x",
            "Project/../../x",
            "/etc/passwd",
            "Project",
            "Project//x",
            "C:/x",
            "Project\\..\\x",
            "Elsewhere/x",
            "",
        ] {
            assert!(!is_ours(bad), "{bad}");
        }
        let (d, _) = song();
        let dir = store(d.path()).join("0001");
        fs::create_dir_all(&dir).unwrap();
        let note = r#"{"says":"","at_ms":0,"now":"doing","parts":[{"path":"../x","had":true,"has":true}]}"#;
        for text in [note, "{", "", "[]", "\u{0}"] {
            fs::write(dir.join(NOTE), text).unwrap();
            assert!(!finish(&Real, d.path()).unwrap());
            assert!(made(d.path()).is_empty());
            assert_eq!(forget(d.path()).unwrap(), 0);
        }
    }
}
