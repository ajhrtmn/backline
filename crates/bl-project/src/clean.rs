//! Clean up: the sounds in a song's folder that nothing in it uses, and the
//! bin they go into for 30 days.
//!
//! Used means mentioned: by the song as it is, by any of its Alternates or
//! their Versions, or by a second copy of it that's still to be looked at.
//! Whatever mentions a sound keeps it, so a new kind of thing that plays one
//! doesn't have to be told about here. If anything can't be read, nothing is
//! thrown away: it may be what needs them.
//!
//! The bin is the same store as a repair's ([`crate::mend::step`]): files are
//! moved, one power cut or a taken name costs nothing, and it's undone like
//! any repair. None of this is kept in memory, or looked at before it's asked
//! for.

use crate::alternates::file_of;
use crate::mend::step::{self, Made, Real};
use crate::mend::{copies_beside, list_again, read_doc};
use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::{Asset, AssetKind};
use bl_model::{Mark, Project, ProjectSnapshot};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// How long the bin keeps what's in it.
pub const KEPT_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;
/// 2020: a computer that says it's earlier has lost its clock.
const SANE_MS: i64 = 1_577_836_800_000;

/// A sound that could go, or why it can't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spare {
    pub id: String,
    pub path: String,
    pub bytes: u64,
    /// The Versions that still play it, if they're all that does.
    pub versions: Vec<String>,
}

/// What Clean up found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spares {
    /// Nothing uses these.
    pub unused: Vec<Spare>,
    /// Only older Versions use these: they stay.
    pub only_versions: Vec<Spare>,
    /// What the song was then, for [`ProjectBundle::expect_clean`].
    of: Option<Key>,
}

/// Which song, how far on, with which Alternates and sounds: what's unused
/// is the same for as long as this is.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    open: String,
    mark: Mark,
    alternates: Vec<String>,
    sounds: Vec<String>,
}

impl Spares {
    pub fn bytes(of: &[Spare]) -> u64 {
        of.iter().map(|s| s.bytes).sum()
    }
}

/// One clean-up in the bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binned {
    pub number: u32,
    pub at_ms: i64,
    pub paths: Vec<String>,
    pub bytes: u64,
    /// When it's let go of.
    pub until_ms: i64,
}

/// Take from `left` every sound that's mentioned anywhere in this song.
fn mentioned(s: &ProjectSnapshot, left: &mut HashSet<String>) -> Result<()> {
    let text = serde_json::to_string(s).map_err(|e| ProjectError::Media(e.to_string()))?;
    // An id is a word by itself, wherever it's written: "a-0123456789abcdef".
    let part = |c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_');
    for word in text.split(part) {
        left.remove(word);
    }
    // One that isn't made of such letters, from elsewhere.
    let plain = |id: &str| !id.contains(part);
    left.retain(|id| plain(id) || !text.contains(id.as_str()));
    Ok(())
}

/// The same for the second copies of the song that are beside it.
fn in_copies(root: &Path, left: &mut HashSet<String>) -> Result<()> {
    for (file, _) in copies_beside(root) {
        let p = read_doc(&file).and_then(|b| Project::load(&b, None).ok());
        p.map_or(Ok(()), |p| mentioned(&p.snapshot(), left))?;
    }
    Ok(())
}

/// What it takes to find the spares, apart from the song that's open: it may
/// take a while with many Versions, and can on a thread of its own.
pub struct Search {
    root: PathBuf,
    of: Key,
    list: Vec<Asset>,
    /// Every Alternate's document: as it's in memory, or on disk.
    docs: Vec<Option<Vec<u8>>>,
    files: Vec<PathBuf>,
    names: Vec<String>,
}

impl Search {
    /// Look, for as long as `go_on` says so. `None` if it was given up.
    pub fn look(self, go_on: &dyn Fn() -> bool) -> Result<Option<Spares>> {
        let mut left: HashSet<String> = self.list.iter().map(|a| a.id.clone()).collect();
        let mut songs = Vec::new();
        for ((bytes, file), name) in self.docs.into_iter().zip(&self.files).zip(&self.names) {
            let bytes = bytes.or_else(|| read_doc(file));
            let p = bytes.and_then(|b| Project::load(&b, None).ok());
            let p = p.ok_or_else(|| {
                ProjectError::Media(format!(
                    "\"{name}\" can't be read, and may need any of the sounds: mend that first"
                ))
            })?;
            // As they are now, which leaves little to ask the Versions about.
            mentioned(&p.snapshot(), &mut left)?;
            songs.push(p);
            if !go_on() {
                return Ok(None);
            }
        }
        in_copies(&self.root, &mut left)?;
        let now: Vec<String> = left.iter().cloned().collect();
        let mut by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut seen = HashSet::new();
        for past in songs {
            let mut walk = past.walk_versions()?;
            while !now.is_empty() && go_on() {
                let Some(next) = walk.next(&mut seen) else {
                    break;
                };
                let (v, then) = next?;
                let mut unseen: HashSet<String> = now.iter().cloned().collect();
                mentioned(&then, &mut unseen)?;
                for id in now.iter().filter(|id| !unseen.contains(*id)) {
                    left.remove(id);
                    by.entry(id.clone()).or_default().insert(v.name.clone());
                }
            }
        }
        if !go_on() {
            return Ok(None);
        }
        let mut out = Spares {
            of: Some(self.of),
            ..Spares::default()
        };
        for a in self.list {
            let versions = by.remove(&a.id).map(|v| v.into_iter().collect::<Vec<_>>());
            let gone = left.contains(&a.id);
            let spare = Spare {
                id: a.id,
                path: a.path,
                bytes: a.bytes,
                versions: versions.unwrap_or_default(),
            };
            if gone {
                out.unused.push(spare);
            } else if !spare.versions.is_empty() {
                out.only_versions.push(spare);
            }
        }
        Ok(Some(out))
    }
}

impl ProjectBundle {
    fn key(&self) -> Key {
        Key {
            open: self.open_alternate().id.clone(),
            mark: self.project().mark(),
            alternates: self.alternates().iter().map(|a| a.id.clone()).collect(),
            sounds: self.folder().manifest().assets.keys().cloned().collect(),
        }
    }

    /// What a search on a thread found, for the next clean-up to go by if
    /// the song is still the same.
    pub fn expect_clean(&mut self, found: Spares) {
        self.spares = Some(found);
    }

    pub fn to_search(&self) -> Result<Search> {
        let dir = self.dir();
        let all = self.alternates();
        let in_memory = |id: &str| match self.is_in_memory(id) {
            true => Ok(Some(self.look_at(id, |p| Ok(p.save()?))?)),
            false => Ok(None),
        };
        let docs: Result<Vec<_>> = all.iter().map(|a| in_memory(&a.id)).collect();
        // A mix that was exported is for somebody else.
        let sounds = self.folder().manifest().assets.values();
        Ok(Search {
            root: self.root().to_owned(),
            of: self.key(),
            list: sounds
                .filter(|a| a.kind != AssetKind::Bounce)
                .cloned()
                .collect(),
            docs: docs?,
            files: all.iter().map(|a| file_of(&dir, &a.id)).collect(),
            names: all.iter().map(|a| a.name.clone()).collect(),
        })
    }

    /// The sounds that nothing uses, and those only older Versions do.
    /// Changes nothing.
    pub fn spares(&self) -> Result<Spares> {
        let found = self.to_search()?.look(&|| true)?;
        Ok(found.unwrap_or_default())
    }

    /// Move the sounds that nothing uses into the bin. Gives them.
    pub fn clean_up(&mut self, now_ms: i64) -> Result<Vec<Spare>> {
        self.save_if_changed()?;
        self.save_left()?;
        let found = self.spares.take();
        let mut spare = match found.filter(|s| s.of.as_ref() == Some(&self.key())) {
            Some(s) => s.unused,
            None => self.spares()?.unused,
        };
        // A cloud folder's other copy may have come in since.
        let mut left = spare.iter().map(|s| s.id.clone()).collect();
        in_copies(self.root(), &mut left)?;
        spare.retain(|s| left.contains(&s.id));
        let root = self.root().to_owned();
        spare.retain(|s| {
            root.join(&s.path)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
        });
        if spare.is_empty() {
            return Ok(spare);
        }
        let paths: Vec<String> = spare.iter().map(|s| s.path.clone()).collect();
        let says = match spare.len() {
            1 => "Cleaned up 1 sound".into(),
            n => format!("Cleaned up {n} sounds"),
        };
        step::clean(&Real, &root, &says, now_ms, &paths)?;
        for s in &spare {
            self.folder_mut().list_mut().remove(&s.id);
        }
        self.folder().save()?;
        Ok(spare)
    }

    /// Put a clean-up's sounds back. Gives how many.
    pub fn put_back(&mut self, number: u32) -> Result<usize> {
        let made = step::put_back(&Real, self.root(), number)?;
        self.relist(&made)?;
        Ok(made.paths.len())
    }

    /// After a clean-up was made or taken back: the list goes by what's there.
    pub(crate) fn relist(&mut self, made: &Made) -> Result<()> {
        let root = self.root().to_owned();
        if list_again(&root, self.folder_mut().list_mut(), &made.paths) {
            self.folder().save()?;
        }
        Ok(())
    }
}

/// What's in a song's bin, the newest first.
pub fn bin(root: &Path) -> Vec<Binned> {
    let all = step::made(root).into_iter().rev();
    all.filter(|m| m.clean && m.done)
        .map(|m| Binned {
            number: m.number,
            at_ms: m.at_ms,
            bytes: step::holds(root, m.number),
            until_ms: m.at_ms.saturating_add(KEPT_DAYS * DAY_MS),
            paths: m.paths,
        })
        .collect()
}

/// Let go of everything in the bin for good. Gives the bytes that came free.
pub fn empty_bin(root: &Path) -> Result<u64> {
    let all: Vec<u32> = bin(root).iter().map(|b| b.number).collect();
    step::forget_these(root, &all)
}

/// Let go of what has been in the bin for its time. A clock that was wrong
/// when something went in never shortens that.
pub(crate) fn empty_the_old(root: &Path, now_ms: i64) {
    let all = step::made(root);
    let clean = all.iter().filter(|m| m.clean);
    let old: Vec<u32> = clean
        .filter(|m| m.at_ms >= SANE_MS && now_ms.saturating_sub(m.at_ms) > KEPT_DAYS * DAY_MS)
        .map(|m| m.number)
        .collect();
    if let Err(e) = step::forget_these(root, &old) {
        tracing::warn!("the bin wasn't emptied: {e}");
    }
}

#[cfg(test)]
mod tests;
