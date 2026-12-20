//! Clips kept between snapshots. Reading every clip list is most of a
//! snapshot's cost (10,000 clips: 30–75 ms), and after an edit almost all of
//! them are unchanged. Loro tells us what changed: every event names the
//! container it changed and the path down to it, so a change to one clip, or
//! to a track's list of clips, marks only that track's list for re-reading.
//! Imports (merging someone else's changes) and checkouts throw the whole
//! cache away. The sequence fuzzer compares the cached snapshot with a fresh
//! load after every step, so a stale entry would fail it.

use crate::Clip;
use loro::{ContainerID, ContainerTrait, EventTriggerKind, LoroDoc, LoroList, Subscription};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
struct Stale {
    everything: bool,
    containers: HashSet<ContainerID>,
}

pub(crate) struct ClipCache {
    stale: Arc<Mutex<Stale>>,
    lists: Mutex<HashMap<ContainerID, Vec<Clip>>>,
    _subscription: Subscription,
}

/// A poisoned lock only means another thread panicked mid-update; the data is
/// a cache, so carry on rather than panic too.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl ClipCache {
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
        ClipCache {
            stale,
            lists: Mutex::new(HashMap::new()),
            _subscription: sub,
        }
    }

    /// Drop what changed since the last snapshot. Call once per snapshot,
    /// after committing, before reading.
    pub(crate) fn refresh(&self) {
        let mut s = lock(&self.stale);
        let mut lists = lock(&self.lists);
        if s.everything {
            lists.clear();
        } else {
            for c in &s.containers {
                lists.remove(c);
            }
        }
        *s = Stale::default();
    }

    /// A track's clips: kept, or read and kept.
    pub(crate) fn clips(&self, list: &LoroList) -> Vec<Clip> {
        let id = list.id();
        if let Some(c) = lock(&self.lists).get(&id) {
            return c.clone();
        }
        let fresh = crate::clips::read_clips(list);
        lock(&self.lists).insert(id, fresh.clone());
        fresh
    }
}
