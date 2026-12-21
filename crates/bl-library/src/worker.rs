//! The library's own thread: it looks through the folders, then listens to
//! the files that don't say their tempo or key. Low priority work that can
//! stop between any two files. If it is interrupted, what it had finished
//! is kept and the next start carries on.

use crate::index::{Entry, Index};
use crate::walk::{walk, Found};
use bl_assets::loops::{self, Look};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// Files written to the index at once.
const BATCH: usize = 256;
/// Files listened to between writes.
const LISTEN_BATCH: usize = 16;

/// What the thread and the library share.
#[derive(Default)]
pub struct Shared {
    pub stop: AtomicBool,
    /// Scans asked for, and the newest one finished.
    pub asked: AtomicU64,
    pub done: AtomicU64,
    /// Listening is still going on.
    pub listening: AtomicBool,
    pub revision: AtomicU64,
    /// Files that moved: old path to new, for the favourites.
    pub moved: Mutex<Vec<(String, String)>>,
}

impl Shared {
    pub fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub fn scanning(&self) -> bool {
        self.done.load(Ordering::Acquire) < self.asked.load(Ordering::Acquire)
    }
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

/// Look through these folders; every one of them, always the whole list.
pub struct Scan {
    /// Which one this is, counted by `Shared::asked`.
    pub number: u64,
    pub roots: Vec<String>,
    pub favourites: BTreeSet<String>,
}

pub fn run(mut index: Index, jobs: Receiver<Scan>, shared: Arc<Shared>) {
    let mut next = jobs.recv().ok();
    while let Some(mut job) = next.take() {
        // Only the newest list matters.
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        shared.changed();
        if let Err(e) = drop_others(&mut index, &job.roots) {
            tracing::warn!("library: {e}");
        }
        for root in &job.roots {
            if shared.stopping() {
                return;
            }
            if let Err(e) = scan(&mut index, root, &job, &shared) {
                tracing::warn!("library: {root}: {e}");
            }
        }
        // In this order, so there's never a moment that looks finished.
        shared.listening.store(true, Ordering::Release);
        shared.done.store(job.number, Ordering::Release);
        shared.changed();
        next = listen(&mut index, &jobs, &shared);
        shared.listening.store(false, Ordering::Release);
        shared.changed();
        if next.is_none() && !shared.stopping() {
            next = jobs.recv().ok();
        }
        if shared.stopping() {
            return;
        }
    }
}

/// Forget folders that are no longer in the library: here, on the thread that
/// adds, so a scan under way can't bring one back.
fn drop_others(index: &mut Index, roots: &[String]) -> rusqlite::Result<()> {
    index.together(|i| {
        for (root, _) in i.roots()? {
            if !roots.contains(&root) {
                i.forget_root(&root)?;
            }
        }
        Ok(())
    })
}

fn scan(index: &mut Index, root: &str, job: &Scan, shared: &Shared) -> rusqlite::Result<()> {
    if !Path::new(root).is_dir() {
        // A drive that isn't plugged in: its sounds stay in the index.
        return Ok(());
    }
    let mut gone: HashSet<String> = index.paths(root)?.into_iter().collect();
    let mut batch: Vec<Found> = Vec::with_capacity(BATCH);
    let mut trouble = None;
    let whole = walk(Path::new(root), &mut |f| {
        gone.remove(&f.path);
        batch.push(f);
        if batch.len() >= BATCH {
            if let Err(e) = add(index, root, &batch, job, shared) {
                trouble = Some(e);
                return false;
            }
            batch.clear();
        }
        !shared.stopping()
    });
    if let Some(e) = trouble {
        return Err(e);
    }
    add(index, root, &batch, job, shared)?;
    if whole {
        // Only after seeing everything: a folder that couldn't be read must
        // not empty the library.
        index.together(|i| gone.iter().try_for_each(|p| i.forget(p)))?;
    }
    shared.changed();
    Ok(())
}

fn add(
    index: &mut Index,
    root: &str,
    files: &[Found],
    job: &Scan,
    shared: &Shared,
) -> rusqlite::Result<()> {
    // Reading files happens outside the change, so a search never waits on a
    // slow drive.
    let mut fresh: Vec<(&Found, String, Look, Option<String>)> = Vec::new();
    for f in files {
        if shared.stopping() {
            return Ok(());
        }
        let known = index.known(&f.path)?;
        if known.is_some_and(|k| k.size == f.size && k.modified == f.modified && k.root == root) {
            continue;
        }
        let Some(print) = fingerprint(Path::new(&f.path), f.size) else {
            continue;
        };
        // The same file somewhere it no longer is: it moved.
        let from = index
            .same_print(&print)?
            .into_iter()
            .find(|p| *p != f.path && !Path::new(p).exists());
        let look = match &from {
            Some(p) => index.look_of(p)?,
            None => None,
        };
        let look = match look {
            Some(l) => l,
            None => match loops::glance(Path::new(&f.path)) {
                Ok(l) => l,
                Err(e) => {
                    tracing::debug!("library: {}: {e}", f.path);
                    // Listed all the same would only disappoint: it can't play.
                    continue;
                }
            },
        };
        fresh.push((f, print, look, from));
    }
    if fresh.is_empty() {
        return Ok(());
    }
    index.together(|i| {
        for (f, print, look, from) in &fresh {
            let mut favourite = job.favourites.contains(&f.path);
            if let Some(from) = from {
                favourite |= job.favourites.contains(from);
                i.forget(from)?;
            }
            i.put(&Entry {
                path: &f.path,
                root,
                size: f.size,
                modified: f.modified,
                print,
                look,
                favourite,
            })?;
        }
        Ok(())
    })?;
    let moves = fresh
        .iter()
        .filter_map(|(f, _, _, from)| Some((from.clone()?, f.path.clone())));
    if let Ok(mut m) = shared.moved.lock() {
        m.extend(moves);
    }
    shared.changed();
    Ok(())
}

/// Listen until there's nothing left, or there is a new job.
fn listen(index: &mut Index, jobs: &Receiver<Scan>, shared: &Shared) -> Option<Scan> {
    let mut after = 0;
    loop {
        let files = match index.next_to_hear(after, LISTEN_BATCH) {
            Ok(f) if f.is_empty() => return None,
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("library: {e}");
                return None;
            }
        };
        let mut heard = Vec::new();
        for (id, path) in files {
            match jobs.try_recv() {
                Ok(next) => return Some(next),
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {}
            }
            if shared.stopping() {
                return None;
            }
            after = after.max(id);
            let known = index.known(&path).ok().flatten();
            let Some(known) = known else { continue };
            if !Path::new(&path).exists() {
                continue; // its drive is away: another day
            }
            let look = loops::listen(Path::new(&path)).unwrap_or_else(|e| {
                tracing::debug!("library: {path}: {e}");
                // Don't try again every start: it is known by its name only.
                Look {
                    listened: true,
                    ..index.look_of(&path).ok().flatten().unwrap_or_default()
                }
            });
            heard.push((path, known, look));
        }
        let wrote = index.together(|i| {
            for (path, known, look) in &heard {
                let print = i.print_of(path)?.unwrap_or_default();
                i.put(&Entry {
                    path,
                    root: &known.root,
                    size: known.size,
                    modified: known.modified,
                    print: &print,
                    look,
                    favourite: false,
                })?;
            }
            Ok(())
        });
        if let Err(e) = wrote {
            tracing::warn!("library: {e}");
            return None;
        }
        if !heard.is_empty() {
            shared.changed();
        }
    }
}

/// Enough to know a file again after it moved: its size, start and end.
fn fingerprint(path: &Path, size: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    const PART: u64 = 16 * 1024;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    h.update(&size.to_le_bytes());
    let mut part = Vec::new();
    f.by_ref().take(PART).read_to_end(&mut part).ok()?;
    h.update(&part);
    if size > PART * 2 {
        part.clear();
        f.seek(SeekFrom::End(-(PART as i64))).ok()?;
        f.take(PART).read_to_end(&mut part).ok()?;
        h.update(&part);
    }
    Some(h.finalize().to_hex()[..32].to_string())
}
