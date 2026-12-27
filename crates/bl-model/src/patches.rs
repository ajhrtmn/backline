//! Drawn-out clicks (M6 piece 16): short stretches of a clip's recording
//! played from a small file of their own instead. The recording is never
//! touched. A patch says where in the recording it goes, in its frames at
//! the song's rate, so a cut, a loop, a stretch or a take keeps it; its
//! samples are in a file named by their content, as a plugin's state is.
//!
//! Each patch is an entry of its own in the clip: drawing one writes one,
//! however many there are, and two people's patches are both kept.

use crate::{Clip, ClipId, ModelError, Project, Result};
use loro::{LoroMap, LoroValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// The most a clip has. A click takes one.
pub const MAX_PATCHES: usize = 4_096;
/// The longest a patch in a song may say it is, in frames. (One that's
/// drawn is at most a second.)
pub const MAX_PATCH_FRAMES: i64 = 1 << 20;
/// Further into a recording than any goes.
const FURTHEST: i64 = 1 << 48;
const KEY: &str = "patch/";

type Fields = loro::LoroMapValue;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Patch {
    /// The first of the recording's frames it replaces.
    pub from: i64,
    pub length: i64,
    /// What its samples hash to: the name of its file.
    pub file: String,
    /// Where patches lie over each other, the highest is heard.
    pub layer: i64,
}

impl Patch {
    pub fn end(&self) -> i64 {
        self.from.saturating_add(self.length)
    }

    fn ok(&self) -> bool {
        (0..FURTHEST).contains(&self.from)
            && (1..=MAX_PATCH_FRAMES).contains(&self.length)
            && crate::is_state_hash(&self.file)
    }

    fn key(&self) -> String {
        format!("{KEY}{}/{}/{}", self.from, self.length, self.file)
    }

    fn stored(key: &str, v: &LoroValue) -> Option<Patch> {
        let mut parts = key.strip_prefix(KEY)?.splitn(3, '/');
        let p = Patch {
            from: parts.next()?.parse().ok()?,
            length: parts.next()?.parse().ok()?,
            file: parts.next()?.to_owned(),
            layer: match v {
                LoroValue::I64(n) => *n,
                _ => return None,
            },
        };
        // One way to write each, or a patch could be there twice.
        (p.ok() && p.key() == key).then_some(p)
    }
}

/// Frames `from..to` of a recording that are heard from patch `patch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patched {
    pub from: i64,
    pub to: i64,
    pub patch: usize,
}

/// A clip's patches. Most have none, which costs nothing.
#[derive(Debug, Clone, Default)]
pub struct Patches(Option<Arc<Set>>);

#[derive(Debug, PartialEq)]
struct Set {
    /// Of `all`, so that looking one up needn't read them.
    hash: u64,
    /// The lowest first.
    all: Vec<Patch>,
    /// What's heard of them, in the recording's order, none over another.
    heard: Vec<Patched>,
}

impl PartialEq for Patches {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || (a.hash == b.hash && a.all == b.all),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}

impl Eq for Patches {}

impl Hash for Patches {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.as_ref().map_or(0, |s| s.hash).hash(h);
    }
}

impl Serialize for Patches {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.all().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Patches {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(Patches::new(Vec::deserialize(d)?))
    }
}

impl Patches {
    /// Those that make sense, at most [`MAX_PATCHES`].
    pub fn new(mut all: Vec<Patch>) -> Patches {
        all.retain(Patch::ok);
        if all.is_empty() {
            return Patches::default();
        }
        all.sort_unstable_by(|a, b| {
            let of = |p: &Patch| (p.layer, p.from, p.length);
            of(a).cmp(&of(b)).then_with(|| a.file.cmp(&b.file))
        });
        all.dedup();
        let over = all.len().saturating_sub(MAX_PATCHES);
        all.drain(..over);
        let heard = heard(&all);
        let mut h = DefaultHasher::new();
        all.hash(&mut h);
        let hash = h.finish();
        Patches(Some(Arc::new(Set { hash, all, heard })))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn all(&self) -> &[Patch] {
        self.0.as_ref().map_or(&[], |s| &s.all)
    }

    /// What's heard of them in frames `from..to`, in order and cut to them.
    pub fn heard_in(&self, from: i64, to: i64) -> impl Iterator<Item = (Patched, &Patch)> {
        let (all, heard) = match &self.0 {
            Some(s) => (&s.all[..], &s.heard[..]),
            None => (&[][..], &[][..]),
        };
        let first = heard.partition_point(|h| h.to <= from);
        heard[first..]
            .iter()
            .take_while(move |h| h.from < to)
            .filter_map(move |h| {
                let cut = Patched {
                    from: h.from.max(from),
                    to: h.to.min(to),
                    ..*h
                };
                (cut.from < cut.to).then_some((cut, all.get(h.patch)?))
            })
    }

    /// Those that touch frames `from..to`: the same ones if all do.
    pub fn around(&self, from: i64, to: i64) -> Patches {
        let touches = |p: &&Patch| p.from < to && p.end() > from;
        if self.all().iter().all(|p| touches(&p)) {
            return self.clone();
        }
        Patches::new(self.all().iter().filter(touches).cloned().collect())
    }

    /// With one more on top. What it hides altogether goes.
    fn with(&self, from: i64, length: i64, file: &str) -> Result<Patches> {
        let top = self.all().last().map_or(0, |p| p.layer.saturating_add(1));
        let p = Patch {
            from,
            length,
            file: file.to_owned(),
            layer: top,
        };
        if !p.ok() {
            return Err(ModelError::Invalid("that isn't a patch".into()));
        }
        let mut all = self.all().to_vec();
        all.retain(|q| q.from < p.from || q.end() > p.end());
        if all.len() >= MAX_PATCHES {
            return Err(ModelError::Invalid(format!(
                "a clip has at most {MAX_PATCHES} patches: join it into a new recording first"
            )));
        }
        all.push(p);
        Ok(Patches::new(all))
    }

    /// Without those that touch frames `from..to`.
    fn without(&self, from: i64, to: i64) -> Patches {
        let stays = |p: &&Patch| p.end() <= from || p.from >= to;
        Patches::new(self.all().iter().filter(stays).cloned().collect())
    }

    pub(crate) fn read(v: &Fields) -> Patches {
        // Only the patches have such a name, and nearly no clip has any.
        let all: Vec<Patch> = v
            .iter()
            .filter(|(k, _)| k.starts_with(KEY))
            .filter_map(|(k, v)| Patch::stored(k, v))
            .collect();
        Patches::new(all)
    }

    /// Into a clip's map: only what isn't there yet, and out goes what is
    /// no longer. `new` has nothing in it.
    pub(crate) fn write(&self, m: &LoroMap, new: bool) -> Result<()> {
        let mut there = HashSet::new();
        if !new {
            m.for_each(|k, _| {
                if k.starts_with(KEY) {
                    there.insert(k.to_owned());
                }
            });
        }
        for p in self.all() {
            let key = p.key();
            m.insert(&key, p.layer)?;
            there.remove(&key);
        }
        for k in there {
            m.delete(&k)?;
        }
        Ok(())
    }
}

/// Which patch is heard where: at every edge the highest of those there.
fn heard(all: &[Patch]) -> Vec<Patched> {
    let mut edges: Vec<(i64, bool, usize)> = Vec::with_capacity(all.len() * 2);
    for (i, p) in all.iter().enumerate() {
        edges.push((p.from, true, i));
        edges.push((p.end(), false, i));
    }
    edges.sort_unstable();
    let mut here = BTreeSet::new();
    let mut out: Vec<Patched> = Vec::with_capacity(all.len());
    let mut at = 0;
    for (place, starts, i) in edges {
        if let Some(&patch) = here.last().filter(|_| place > at) {
            match out.last_mut().filter(|l| l.to == at && l.patch == patch) {
                Some(l) => l.to = place,
                None => out.push(Patched {
                    from: at,
                    to: place,
                    patch,
                }),
            }
        }
        at = place;
        if starts {
            here.insert(i);
        } else {
            here.remove(&i);
        }
    }
    out
}

impl Project {
    /// Play `length` frames of a clip's recording, from `from` on, from the
    /// patch kept as `file`. One undo step.
    pub fn patch_clip(&mut self, id: &ClipId, from: i64, length: i64, file: &str) -> Result<()> {
        let (_, c) = self.clip(id)?;
        has_sound(&c)?;
        let patches = c.patches.with(from, length, file)?;
        self.put_patches(id, &c.patches, &patches)
    }

    /// Hear the recording itself again in its frames `from..to`: the patches
    /// there go. How many did.
    pub fn unpatch_clip(&mut self, id: &ClipId, from: i64, to: i64) -> Result<usize> {
        let (_, c) = self.clip(id)?;
        let left = c.patches.without(from, to);
        let gone = c.patches.all().len() - left.all().len();
        if gone > 0 {
            self.put_patches(id, &c.patches, &left)?;
        }
        Ok(gone)
    }

    /// Only what's different: a clip may have thousands.
    fn put_patches(&mut self, id: &ClipId, was: &Patches, now: &Patches) -> Result<()> {
        let (_, m) = self.clip_map(id)?;
        let (old, new): (HashSet<_>, HashSet<_>) =
            (was.all().iter().collect(), now.all().iter().collect());
        self.together(|_| {
            for p in old.difference(&new) {
                m.delete(&p.key())?;
            }
            for p in new.difference(&old) {
                m.insert(&p.key(), p.layer)?;
            }
            Ok(())
        })
    }
}

fn has_sound(c: &Clip) -> Result<()> {
    if c.is_midi() || c.asset.is_empty() {
        return Err(ModelError::Invalid(
            "notes have no wave to draw on: only audio clips do".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
