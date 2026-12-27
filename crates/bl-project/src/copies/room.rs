//! The cache's limit: copies the song doesn't play go, the longest unused
//! first.

use super::Shared;
use crate::shelf::{make_room, Kind};
use std::path::Path;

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
        let dirs = [self.cache.clone(), self.cache.join(super::STRETCHED_DIR)];
        let kind = |p: &Path| match p.extension().is_some_and(|e| e == "wav") {
            true if !crate::print::is_unfinished(p) => Kind::Whole,
            _ => Kind::Other,
        };
        make_room(&dirs, limit, &kind, &|p| keep.contains(p))
    }
}
