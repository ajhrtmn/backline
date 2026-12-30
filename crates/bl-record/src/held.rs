//! Which recordings somebody has in hand: one that's being made, put right
//! or taken into the song is no leftover, and nobody else may delete it.
//! Another program can't have the song's folder open (`bl-project`'s lock),
//! so it's enough that this one knows.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

static HELD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn all() -> MutexGuard<'static, Vec<PathBuf>> {
    // A list of paths is whole whatever happened to who held it.
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The same journal, whichever way its folder was reached.
fn one(journal: &Path) -> PathBuf {
    let folder = journal.parent().and_then(|f| f.canonicalize().ok());
    match (folder, journal.file_name()) {
        (Some(f), Some(n)) => f.join(n),
        _ => journal.to_owned(),
    }
}

/// Its recording is in somebody's hand for as long as this lives.
#[derive(Debug)]
pub struct Held(PathBuf);

impl Held {
    pub(crate) fn of(journal: &Path) -> Held {
        let path = one(journal);
        all().push(path.clone());
        Held(path)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut all = all();
        // One of them: another may hold the same.
        if let Some(i) = all.iter().position(|p| *p == self.0) {
            all.swap_remove(i);
        }
    }
}

pub(crate) fn is_held(journal: &Path) -> bool {
    let path = one(journal);
    all().contains(&path)
}
