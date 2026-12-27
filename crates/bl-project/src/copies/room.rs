//! The cache's limit: copies the song doesn't play go, the longest unused
//! first.

use super::Shared;
use std::path::PathBuf;
use std::time::SystemTime;

impl Shared {
    /// Clear unused files until the rest take up at most `limit` bytes.
    /// Gives how many went.
    pub(super) fn make_room(&self, limit: u64) -> usize {
        let keep = {
            let st = self.lock();
            let mut keep = st.keep.clone();
            keep.extend(st.away.values().flatten().cloned());
            keep.extend(st.entries.values().map(|e| e.file.clone()));
            let used = st.entries.values().filter_map(|e| e.ready.as_ref());
            keep.extend(used.map(|r| r.file.clone()));
            keep
        };
        let mut unused: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        for dir in [self.cache.clone(), self.cache.join(super::STRETCHED_DIR)] {
            let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
            for f in files {
                let path = f.path();
                let wav = path.extension().is_some_and(|e| e == "wav");
                let Some(m) = f.metadata().ok().filter(|m| m.is_file() && wav) else {
                    continue;
                };
                if !keep.contains(&path) && !crate::print::is_unfinished(&path) {
                    let at = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    unused.push((at, m.len(), path));
                }
            }
        }
        unused.sort();
        let mut size: u64 = unused.iter().map(|f| f.1).sum();
        let mut gone = 0;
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
}
