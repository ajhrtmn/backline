//! Songs that are rendered beside the one that plays: a bounce's, a
//! freeze's, the two that are compared by ear. Their stretched copies are
//! asked for, and kept, for as long as these are.

use super::{engine_song_blank, EngineSong, Project, Session};
use bl_project::copies::Want;
use std::sync::{Arc, Weak};

type Kept = Vec<Arc<[Want]>>;

pub(super) struct Apart {
    pub songs: Vec<EngineSong>,
    kept: Arc<Kept>,
    /// The version of the copies they were last given.
    seen: Option<u64>,
}

/// The copies that songs rendered now play.
#[derive(Default)]
pub(super) struct AllKept(std::cell::RefCell<Vec<Weak<Kept>>>);

impl AllKept {
    pub fn wants(&self) -> Vec<Arc<[Want]>> {
        let mut all = self.0.borrow_mut();
        all.retain(|k| k.strong_count() > 0);
        let there = all.iter().filter_map(Weak::upgrade);
        there
            .flat_map(|k| k.iter().cloned().collect::<Vec<_>>())
            .collect()
    }
}

impl Apart {
    pub fn new(project: &Project, songs: Vec<EngineSong>) -> Apart {
        let kept: Arc<Kept> = Arc::new(songs.iter().flat_map(|s| s.core.wants()).collect());
        if !kept.is_empty() {
            project.apart.0.borrow_mut().push(Arc::downgrade(&kept));
            // Asked for from now on, until it's dropped.
            let now = project.wanted.borrow().clone();
            if let Session::Disk(b) = &project.session {
                project.want(b, now.into_iter());
            }
        }
        Apart {
            songs,
            kept,
            seen: None,
        }
    }

    /// Whether every sound they play is there: nothing rendered may hold a
    /// quick copy. The good ones are made first.
    pub fn ready(&mut self, project: &Project) -> Result<bool, String> {
        if self.kept.is_empty() {
            return Ok(true);
        }
        let copies = project.bundle().map_err(|e| e.to_string())?.copies();
        if self.seen.replace(copies.version()) == Some(copies.version()) {
            return Ok(false);
        }
        let blank = engine_song_blank();
        let mut ready = true;
        for s in &mut self.songs {
            s.core.dress(&crate::port(copies), &blank.core, false);
            for row in 0..s.core.rows().len() {
                ready &= s.core.hurry_copies(row)? == 0 && !s.core.is_rough(row);
            }
        }
        if ready {
            self.seen = None;
        }
        Ok(ready)
    }
}
