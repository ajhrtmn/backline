//! Tracks and clips kept between snapshots. The GUI takes a snapshot after
//! every edit, and reading the document is most of its cost (1,024 tracks and
//! 10,000 clips: 35-60 ms), yet almost all of it is unchanged. Loro tells us
//! what changed: every event names the container it changed and the path down
//! to it, so a change to one clip marks only that track's list and strip for
//! re-reading, and a fader move only the strip. The tree itself (which nodes
//! exist, and where) is always read. Imports (merging someone else's changes)
//! and checkouts throw the whole cache away. The tempo map is read again only
//! when the song's own settings change, and shared: while it's the same map,
//! it's the same object, and so is every clip list. When it does change,
//! clips are placed again from what's kept, without reading them. The sequence fuzzer compares the
//! cached snapshot with a fresh load, so a stale entry would fail it.

use crate::changes::{read_time, SongTime};
use crate::{Clip, Lane, NodeSnapshot, NodeSource, ProjectSnapshot, Take};
use loro::event::Diff;
use loro::{
    ContainerID, ContainerTrait, EventTriggerKind, Index, LoroDoc, LoroList, LoroMap, Subscription,
    TreeID,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
struct Stale {
    /// Anything at all since the last snapshot.
    any: bool,
    everything: bool,
    /// The song's settings, its tempo map among them, may have changed.
    time: bool,
    /// Its sections may have.
    sections: bool,
    /// Read again: node maps for their own fields, clip lists, takes and
    /// lanes.
    containers: HashSet<ContainerID>,
    /// Maps whose takes, or automation lanes, aren't all the ones kept.
    takes: HashSet<ContainerID>,
    lanes: HashSet<ContainerID>,
}

impl Stale {
    /// Mark what one change touches, and nothing beside it: a fader is no
    /// reason to look at a track's takes or lanes again, nor a point in a
    /// lane to look at anything but that lane.
    fn mark(&mut self, d: &loro::event::ContainerDiff) {
        let lane = |(_, i): &(ContainerID, Index)| matches!(i, Index::Key(k) if crate::automation::is_lane(k));
        if let Some(i) = d.path.iter().position(lane) {
            self.containers.insert(d.path[i].0.clone());
            self.lanes
                .extend(d.path[..i].iter().map(|(c, _)| c.clone()));
            return;
        }
        let above = d.path.iter().map(|(c, _)| c).filter(|c| *c != d.target);
        for c in above {
            self.containers.insert(c.clone());
            self.takes.insert(c.clone());
        }
        let Diff::Map(m) = &d.diff else {
            self.containers.insert(d.target.clone());
            self.takes.insert(d.target.clone());
            return;
        };
        for k in m.updated.keys() {
            let of = if crate::takes::is_take(k) {
                &mut self.takes
            } else if crate::automation::is_lane(k) {
                &mut self.lanes
            } else {
                &mut self.containers
            };
            if !of.contains(d.target) {
                of.insert(d.target.clone());
            }
        }
    }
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
    lists: Shelf<Placed>,
    /// Each track's takes, by its map; and each take, by its own.
    takes: Shelf<(Arc<[Take]>, SongTime)>,
    take: Shelf<(Take, SongTime)>,
    /// Each strip's lanes, by its map; and each lane, by its own.
    lanes: Shelf<Arc<[Lane]>>,
    lane: Shelf<Lane>,
    /// The song's tempo map, as last read.
    time: Option<SongTime>,
    sections: Option<Arc<[crate::Section]>>,
}

/// A track's clips, and the map their samples were worked out with.
#[derive(Clone)]
struct Placed {
    clips: Arc<[Clip]>,
    by: SongTime,
}

impl SongTime {
    /// Reading a clip again would give the same place on another map.
    fn reads_alike(&self, o: &SongTime) -> bool {
        let known = |t: &SongTime| t.recorded || t.before.is_none();
        self.before == o.before && known(self) && known(o)
    }

    /// Clips placed with either are at the same samples. The maps are
    /// shared while they stay the same, so this is one comparison.
    fn places_alike(&self, o: &SongTime) -> bool {
        Arc::ptr_eq(&self.map, &o.map) && self.before == o.before && self.recorded == o.recorded
    }
}

pub(crate) struct SnapshotCache {
    stale: Arc<Mutex<Stale>>,
    /// The last snapshot, which is also the next while nothing changes: a
    /// command looks at the song the screen has just drawn.
    last: Mutex<Option<ProjectSnapshot>>,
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
        let song = doc.get_map("song").id();
        let sub = doc.subscribe_root(Arc::new(move |e| {
            let mut s = lock(&marks);
            s.any = true;
            if e.triggered_by != EventTriggerKind::Local {
                s.everything = true;
                s.time = true;
                s.sections = true;
                return;
            }
            for d in &e.events {
                if d.is_unknown {
                    s.everything = true;
                    s.time = true;
                    s.sections = true;
                }
                let part = |(_, i): &(ContainerID, Index)| matches!(i, Index::Key(k) if crate::sections::is_section(k));
                s.time |= d.target == &song;
                s.sections |= d.target == &song || d.path.iter().any(part);
                s.mark(d);
            }
        }));
        SnapshotCache {
            stale,
            last: Mutex::new(None),
            kept: Mutex::new(Shelves {
                now: 0,
                strips: Shelf(HashMap::new()),
                lists: Shelf(HashMap::new()),
                takes: Shelf(HashMap::new()),
                take: Shelf(HashMap::new()),
                lanes: Shelf(HashMap::new()),
                lane: Shelf(HashMap::new()),
                time: None,
                sections: None,
            }),
            _subscription: sub,
        }
    }

    /// Keep nothing: the next snapshot reads it all.
    pub(crate) fn forget(&self) {
        *lock(&self.last) = None;
        let mut s = lock(&self.stale);
        (s.any, s.everything, s.time, s.sections) = (true, true, true, true);
        let mut kept = lock(&self.kept);
        kept.strips = Shelf(HashMap::new());
        kept.lists = Shelf(HashMap::new());
        kept.takes = Shelf(HashMap::new());
        kept.take = Shelf(HashMap::new());
        kept.lanes = Shelf(HashMap::new());
        kept.lane = Shelf(HashMap::new());
        (kept.time, kept.sections) = (None, None);
    }

    /// The last snapshot, if nothing changed since. Call after committing.
    pub(crate) fn unchanged(&self) -> Option<ProjectSnapshot> {
        if lock(&self.stale).any {
            return None;
        }
        lock(&self.last).clone()
    }

    pub(crate) fn keep(&self, snapshot: &ProjectSnapshot) {
        *lock(&self.last) = Some(snapshot.clone());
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
            kept.takes.0.clear();
            kept.take.0.clear();
            kept.lanes.0.clear();
            kept.lane.0.clear();
        } else {
            for c in &s.containers {
                kept.strips.0.remove(c);
                kept.lists.0.remove(c);
                kept.take.0.remove(c);
                kept.lane.0.remove(c);
            }
            for c in &s.takes {
                kept.takes.0.remove(c);
            }
            for c in &s.lanes {
                kept.lanes.0.remove(c);
            }
        }
        *s = Stale {
            time: s.time,
            sections: s.sections,
            ..Stale::default()
        };
    }

    /// The song's tempo map: read again only if it may have changed, and
    /// the same object as before if it turns out not to have. Call after
    /// committing.
    pub(crate) fn song_time(&self, doc: &LoroDoc) -> SongTime {
        let changed = std::mem::take(&mut lock(&self.stale).time);
        let mut kept = lock(&self.kept);
        match &kept.time {
            Some(t) if !changed => t.clone(),
            old => {
                let mut fresh = read_time(&doc.get_map("song"));
                if let Some(old) = old {
                    if old.map == fresh.map {
                        fresh.map = old.map.clone();
                    }
                }
                kept.time = Some(fresh.clone());
                fresh
            }
        }
    }

    /// Drop what the snapshot just taken didn't use: tracks that were
    /// deleted. Call once per snapshot, after reading.
    pub(crate) fn forget_unused(&self) {
        let mut kept = lock(&self.kept);
        let now = kept.now;
        kept.strips.0.retain(|_, k| k.used == now);
        kept.lists.0.retain(|_, k| k.used == now);
        kept.takes.0.retain(|_, k| k.used == now);
        kept.lanes.0.retain(|_, k| k.used == now);
        // A take's own entry is only looked at when its track changes, and
        // a lane's too.
        let kept = &mut *kept;
        let (lanes, one) = (&kept.lanes.0, &mut kept.lane.0);
        if one.len() > lanes.values().map(|l| l.value.len()).sum() {
            one.retain(|_, k| k.used == now);
        }
        let (takes, one) = (&kept.takes.0, &mut kept.take.0);
        if one.len() > takes.values().map(|t| t.value.0.len()).sum() {
            one.retain(|_, k| k.used == now);
        }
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

    fn clips(&self, list: &LoroList, time: &SongTime) -> Arc<[Clip]> {
        let key = list.id();
        let mut kept = lock(&self.kept);
        let now = kept.now;
        let clips: Arc<[Clip]> = match kept.lists.take(&key, now) {
            Some(p) if p.by.places_alike(time) => return p.clips,
            // Only the map changed: the same clips, on their bars in it. (The
            // tempo they were first placed at decides which bars, so a change
            // of that has to read them again; so does any change while some
            // recordings don't know their tempo yet.)
            Some(p) if p.by.reads_alike(time) => crate::clips::placed_again(&p.clips, time),
            _ => crate::clips::read_clips(list, time).into(),
        };
        let placed = Placed {
            clips: clips.clone(),
            by: time.clone(),
        };
        kept.lists.keep(key, placed, now);
        clips
    }

    fn takes(&self, meta: &LoroMap, time: &SongTime) -> Arc<[Take]> {
        let key = meta.id();
        let mut kept = lock(&self.kept);
        let now = kept.now;
        if let Some((takes, by)) = kept.takes.take(&key, now) {
            if takes.is_empty() || by.places_alike(time) {
                return takes;
            }
        }
        let read = |(id, m): (crate::TakeId, LoroMap)| {
            let key = m.id();
            let take = match kept.take.take(&key, now) {
                Some((t, by)) if by.places_alike(time) => t,
                Some((t, by)) if by.reads_alike(time) => Take {
                    clips: crate::clips::placed_again(&t.clips, time),
                    ..t
                },
                _ => crate::takes::read_take(id, &m, time)?,
            };
            kept.take.keep(key, (take.clone(), time.clone()), now);
            Some(take)
        };
        let takes: Vec<Take> = crate::takes::take_maps(meta)
            .into_iter()
            .filter_map(read)
            .collect();
        let takes: Arc<[Take]> = crate::takes::in_order(takes).into();
        kept.takes.keep(key, (takes.clone(), time.clone()), now);
        takes
    }

    fn lanes(&self, strip: &LoroMap) -> Arc<[Lane]> {
        let key = strip.id();
        let mut kept = lock(&self.kept);
        let now = kept.now;
        if let Some(lanes) = kept.lanes.take(&key, now) {
            return lanes;
        }
        let read = |m: LoroMap| {
            let key = m.id();
            if let Some(l) = kept.lane.take(&key, now) {
                return Some(l);
            }
            let lane = crate::automation::read_lane(&m)?;
            kept.lane.keep(key, lane.clone(), now);
            Some(lane)
        };
        let maps = crate::automation::lane_maps(strip).into_iter();
        let lanes: Arc<[Lane]> = crate::automation::settle(maps.filter_map(read).collect()).into();
        kept.lanes.keep(key, lanes.clone(), now);
        lanes
    }

    fn time(&self, doc: &LoroDoc) -> SongTime {
        self.song_time(doc)
    }

    fn sections(&self, song: &LoroMap) -> Arc<[crate::Section]> {
        let changed = std::mem::take(&mut lock(&self.stale).sections);
        let mut kept = lock(&self.kept);
        match &kept.sections {
            Some(s) if !changed => s.clone(),
            _ => {
                let fresh: Arc<[crate::Section]> = crate::sections::read_sections(song).into();
                kept.sections = Some(fresh.clone());
                fresh
            }
        }
    }
}
