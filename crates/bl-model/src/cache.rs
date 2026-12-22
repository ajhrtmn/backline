//! Tracks and clips kept between snapshots. The GUI takes a snapshot after
//! every edit, and reading the document is most of its cost (1,024 tracks and
//! 10,000 clips: 35-60 ms), yet almost all of it is unchanged. Loro tells us
//! what changed: every event names the container it changed and the path down
//! to it, so a change to one clip marks only that track's list and strip for
//! re-reading, and a fader move only the strip. The tree itself (which nodes
//! exist, and where) is always read. Imports (merging someone else's changes)
//! and checkouts throw the whole cache away. The sequence fuzzer compares the
//! cached snapshot with a fresh load, so a stale entry would fail it.

use crate::{Clip, NodeSnapshot, NodeSource};
use loro::{
    ContainerID, ContainerTrait, EventTriggerKind, LoroDoc, LoroList, LoroMap, Subscription, TreeID,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
struct Stale {
    everything: bool,
    containers: HashSet<ContainerID>,
}

/// Something kept, and the last snapshot that used it.
struct Kept<T> {
    value: T,
    used: u64,
}

struct Shelf<T>(HashMap<ContainerID, Kept<T>>);

impl<T: Clone> Shelf<T> {
    fn take(&mut self, id: &ContainerID, now: u64) -> Option<T> {
        let k = self.0.get_mut(id)?;
        k.used = now;
        Some(k.value.clone())
    }

    fn keep(&mut self, id: ContainerID, value: T, now: u64) {
        self.0.insert(id, Kept { value, used: now });
    }
}

struct Shelves {
    /// Counts snapshots.
    now: u64,
    /// Each node's own fields, by its map.
    strips: Shelf<NodeSnapshot>,
    /// Each track's clips, by their list. Shared with the snapshots.
    lists: Shelf<Arc<[Clip]>>,
}

pub(crate) struct SnapshotCache {
    stale: Arc<Mutex<Stale>>,
    kept: Mutex<Shelves>,
    _subscription: Subscription,
}

/// A poisoned lock only means another thread panicked mid-update; the data is
/// a cache, so carry on rather than panic too.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl SnapshotCache {
    pub(crate) fn new(doc: &LoroDoc) -> Self {
        let stale = Arc::new(Mutex::new(Stale::default()));
        let marks = stale.clone();
        let sub = doc.subscribe_root(Arc::new(move |e| {
            let mut s = lock(&marks);
            if e.triggered_by != EventTriggerKind::Local {
                s.everything = true;
                return;
            }
            for d in &e.events {
                if d.is_unknown {
                    s.everything = true;
                }
                s.containers.insert(d.target.clone());
                s.containers.extend(d.path.iter().map(|(c, _)| c.clone()));
            }
        }));
        SnapshotCache {
            stale,
            kept: Mutex::new(Shelves {
                now: 0,
                strips: Shelf(HashMap::new()),
                lists: Shelf(HashMap::new()),
            }),
            _subscription: sub,
        }
    }

    /// Drop what changed since the last snapshot. Call once per snapshot,
    /// after committing, before reading.
    pub(crate) fn refresh(&self) {
        let mut s = lock(&self.stale);
        let mut kept = lock(&self.kept);
        kept.now += 1;
        if s.everything {
            kept.strips.0.clear();
            kept.lists.0.clear();
        } else {
            for c in &s.containers {
                kept.strips.0.remove(c);
                kept.lists.0.remove(c);
            }
        }
        *s = Stale::default();
    }

    /// Drop what the snapshot just taken didn't use: tracks that were
    /// deleted. Call once per snapshot, after reading.
    pub(crate) fn forget_unused(&self) {
        let mut kept = lock(&self.kept);
        let now = kept.now;
        kept.strips.0.retain(|_, k| k.used == now);
        kept.lists.0.retain(|_, k| k.used == now);
    }

    /// How many strips and clip lists are kept.
    #[cfg(test)]
    pub(crate) fn sizes(&self) -> (usize, usize) {
        let kept = lock(&self.kept);
        (kept.strips.0.len(), kept.lists.0.len())
    }
}

/// Kept, or read and kept.
impl NodeSource for SnapshotCache {
    fn strip(&self, id: TreeID, meta: &LoroMap) -> Option<NodeSnapshot> {
        let key = meta.id();
        let mut kept = lock(&self.kept);
        let now = kept.now;
        if let Some(s) = kept.strips.take(&key, now) {
            return Some(s);
        }
        let fresh = crate::read_strip(id, meta)?;
        kept.strips.keep(key, fresh.clone(), now);
        Some(fresh)
    }

    fn clips(&self, list: &LoroList) -> Arc<[Clip]> {
        let key = list.id();
        let mut kept = lock(&self.kept);
        let now = kept.now;
        if let Some(c) = kept.lists.take(&key, now) {
            return c;
        }
        let fresh: Arc<[Clip]> = crate::clips::read_clips(list).into();
        kept.lists.keep(key, fresh.clone(), now);
        fresh
    }
}
