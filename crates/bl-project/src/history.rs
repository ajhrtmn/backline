//! The song's whole life, for the History lane (M6 piece 14): a row for each
//! Alternate, with a mark for each Version, bounce and export made in it.
//!
//! Only marks are kept, a few words each. An Alternate that isn't open is
//! read from its file for its marks and let go, and once: again only when the
//! file has changed. The song at a mark is read when somebody stops there.

use crate::alternates::{file_of, Alternate};
use crate::{shelf, ProjectBundle, ProjectError, Result};
use bl_assets::write_atomic;
use bl_model::{Moment, Past, Project, ProjectSnapshot, Section, Version};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Where songs as they were are kept ready, in the cache.
const KEPT_DIR: &str = "Versions";
/// At most so much of them.
const MOST_KEPT: u64 = 64 << 20;

/// An Alternate to read what it was, on any thread. A Version never changes
/// and is looked at again and again, so what was read once is kept beside the
/// song: from then on it takes the same time however long ago it was.
#[derive(Debug, Clone)]
pub struct Life {
    past: Past,
    /// The cache, for a song that's in a folder.
    kept: Option<PathBuf>,
}

impl Life {
    /// Of a song that isn't in a folder: nothing is kept.
    pub fn of(p: &Project) -> Result<Life> {
        let past = p.past()?;
        Ok(Life { past, kept: None })
    }

    pub fn read(&self, version: &str) -> Result<ProjectSnapshot> {
        self.at(&self.past.place(version)?)
    }

    pub fn read_moment(&self, moment: &[u8]) -> Result<ProjectSnapshot> {
        self.at(&self.past.moment(moment)?)
    }

    /// The same with the one made before it, if there is one.
    pub fn read_with_before(
        &self,
        version: &str,
    ) -> Result<(ProjectSnapshot, Option<ProjectSnapshot>)> {
        let place = self.past.place(version)?;
        let before = place.before.as_ref().and_then(|b| self.read(b).ok());
        Ok((self.at(&place)?, before))
    }

    fn at(&self, place: &Moment) -> Result<ProjectSnapshot> {
        let Some(dir) = &self.kept else {
            return Ok(place.song()?);
        };
        let file = file_for(dir, &place.key());
        if let Some(s) = kept(&file) {
            return Ok(s);
        }
        let song = place.song()?;
        // Kept only if it reads as the very same song: from then on it's
        // what's shown.
        let alone = place.alone()?;
        if !Moment::read_alone(&alone).is_ok_and(|s| s == song) {
            tracing::warn!("a Version read by itself isn't the same: it isn't kept ready");
            return Ok(song);
        }
        // A full disk or a folder nobody may write to: it's read each time.
        if let Err(e) = fs::create_dir_all(dir)
            .map_err(ProjectError::from)
            .and_then(|()| Ok(write_atomic(&file, &alone)?))
        {
            tracing::warn!("a Version can't be kept ready: {e}");
        }
        Ok(song)
    }
}

const END: &str = "loro";
const DIGITS: usize = 32;
/// A song alone is never as large.
const MOST_BYTES: u64 = 256 << 20;

fn file_for(dir: &Path, key: &[u8]) -> PathBuf {
    let name = blake3::hash(key).to_hex();
    dir.join(format!("{}.{END}", &name.as_str()[..DIGITS]))
}

/// One that was kept, if it's whole. Anything else is made again.
fn kept(file: &Path) -> Option<ProjectSnapshot> {
    if fs::metadata(file).ok()?.len() > MOST_BYTES {
        return None;
    }
    let song = Moment::read_alone(&fs::read(file).ok()?).ok()?;
    shelf::used(file);
    Some(song)
}

/// Clear the longest unused of them.
pub(crate) fn make_room(cache: &Path) {
    let kind = |p: &Path| match shelf::is_named(p, DIGITS, END) {
        true => shelf::Kind::Whole,
        false => shelf::Kind::Other,
    };
    shelf::make_room(&[cache.join(KEPT_DIR)], MOST_KEPT, &kind, &|_| false);
}

/// One Alternate's life.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub alternate: Alternate,
    pub open: bool,
    /// What was made in it, oldest first. Those from before it was forked
    /// are in the row it came from.
    pub marks: Arc<[Version]>,
    /// Its sections as they are.
    pub sections: Arc<[Section]>,
    /// Why it can't be read, if it can't.
    pub problem: Option<String>,
}

/// What the lane shows of one, all its Versions among it.
#[derive(Clone, Default)]
struct Seen {
    versions: Arc<[Version]>,
    sections: Arc<[Section]>,
}

/// The same of each closed Alternate's file, and which file that was.
#[derive(Default)]
pub(crate) struct Known(HashMap<String, (u64, SystemTime, Seen)>);

impl ProjectBundle {
    /// Every Alternate with its marks: the song first.
    pub fn history(&mut self) -> Vec<Row> {
        let all = self.alternates().to_vec();
        let open = self.open_alternate().id.clone();
        self.known.0.retain(|id, _| all.iter().any(|a| a.id == *id));
        let mut read: HashMap<String, std::result::Result<Seen, String>> = HashMap::new();
        for a in &all {
            let seen = self.seen_of(&a.id).map_err(|e| e.to_string());
            read.insert(a.id.clone(), seen);
        }
        // Which Versions each row began with: all its parent has too.
        let before = |a: &Alternate| -> HashSet<&str> {
            let from = a.from.as_ref().and_then(|f| read.get(f));
            let there = from.and_then(|r| r.as_ref().ok());
            there
                .into_iter()
                .flat_map(|l| l.versions.iter().map(|v| v.id.as_str()))
                .collect()
        };
        all.iter()
            .map(|a| {
                let (own, problem) = match read.get(&a.id) {
                    Some(Ok(l)) => {
                        let before = before(a);
                        let new = |v: &&Version| !before.contains(v.id.as_str());
                        (l.versions.iter().filter(new).cloned().collect(), None)
                    }
                    Some(Err(e)) => (Arc::default(), Some(e.clone())),
                    None => (Arc::default(), None),
                };
                Row {
                    alternate: a.clone(),
                    open: a.id == open,
                    marks: own,
                    sections: match read.get(&a.id) {
                        Some(Ok(l)) => l.sections.clone(),
                        _ => Arc::default(),
                    },
                    problem,
                }
            })
            .collect()
    }

    fn seen_of(&mut self, id: &str) -> Result<Seen> {
        let look = |p: &Project| {
            Ok(Seen {
                versions: p.versions().into(),
                sections: p.sections().into(),
            })
        };
        if self.is_in_memory(id) {
            return self.look_at(id, look);
        }
        let file = fs::metadata(file_of(&self.dir(), id)).ok();
        let stamp = file.and_then(|m| Some((m.len(), m.modified().ok()?)));
        if let (Some((len, at)), Some(k)) = (stamp, self.known.0.get(id)) {
            if (k.0, k.1) == (len, at) {
                return Ok(k.2.clone());
            }
        }
        let seen = self.look_at(id, look)?;
        if let Some((len, at)) = stamp {
            self.known.0.insert(id.into(), (len, at, seen.clone()));
        }
        Ok(seen)
    }

    /// The song as it was at a Version of any of its Alternates.
    pub fn song_at(&self, alternate: &str, version: &str) -> Result<ProjectSnapshot> {
        // One that's kept ready needs nothing of the song but its name.
        let key = self.look_at(alternate, |p| Ok(p.moment_key(version)?))?;
        if let Some(s) = kept(&file_for(&self.cache_dir().join(KEPT_DIR), &key)) {
            return Ok(s);
        }
        self.past(alternate)?.read(version)
    }

    /// The song as it was at any moment of one of its Alternates
    /// ([`bl_model::Mark::to_bytes`]).
    pub fn song_at_moment(&self, alternate: &str, moment: &[u8]) -> Result<ProjectSnapshot> {
        if let Some(s) = kept(&file_for(&self.cache_dir().join(KEPT_DIR), moment)) {
            return Ok(s);
        }
        self.past(alternate)?.read_moment(moment)
    }

    /// One of its Alternates, to read what it was on another thread.
    pub fn past(&self, alternate: &str) -> Result<Life> {
        let past = self.look_at(alternate, |p| Ok(p.past()?))?;
        let kept = Some(self.cache_dir().join(KEPT_DIR));
        Ok(Life { past, kept })
    }

    /// The song as it was at `was` in this Alternate, which needn't be open
    /// any more, went out as a file.
    pub fn mark_exported(
        &mut self,
        alternate: &str,
        file: &str,
        now_ms: i64,
        was: &bl_model::Mark,
    ) -> Result<()> {
        self.in_alternate(alternate, |b| {
            let p: &mut Project = b.project_mut();
            p.mark_exported(file, now_ms, was)
                .map_err(ProjectError::from)
        })
    }
}
