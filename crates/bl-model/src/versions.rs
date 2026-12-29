//! Versions: named points in the project's history (git "commits"), stored in
//! the document so they sync to collaborators. See docs/plan.md section 2.

use crate::{frontiers_decode, limits, snapshot_of, ModelError, Project, ProjectSnapshot, Result};
use loro::event::{Diff, DiffBatch};
use loro::{
    Frontiers, LoroDoc, LoroMap, LoroValue, TreeExternalDiff, TreeID, TreeParentId,
    ValueOrContainer, ID,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
    pub author_peer: u64,
    /// The file a bounce made from the song as it was then.
    #[serde(default)]
    pub bounced: Option<String>,
    /// The name of the file the song as it was then was exported to.
    #[serde(default)]
    pub exported: Option<String>,
    /// Backline made it by itself (before a restore, or for a bounce): a
    /// list can leave these out.
    #[serde(default)]
    pub automatic: bool,
}

/// How the safety Version of a restore begins. Those from before they were
/// marked are known by it.
const BEFORE_RESTORING: &str = "Before restoring \u{201c}";

/// A place in a song's history ([`Project::mark`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Mark(Frontiers);

/// A song with its history, saved, to read what it was from: on any thread,
/// and beside the song that's open. Going back in the open document itself
/// leaves it holding megabytes of what it worked out on the way.
#[derive(Debug, Clone)]
pub struct Past(std::sync::Arc<[u8]>);

impl Past {
    /// Find a Version in it.
    pub fn place(&self, version: &str) -> Result<Moment> {
        let whole = Project::load(&self.0, None)?;
        let at = whole.version_frontiers(version)?;
        let all = whole.versions();
        let i = all.iter().position(|v| v.id == version);
        let before = i.and_then(|i| i.checked_sub(1)).map(|i| all[i].id.clone());
        Ok(Moment { whole, at, before })
    }

    pub fn read(&self, version: &str) -> Result<ProjectSnapshot> {
        self.place(version)?.song()
    }

    /// Any moment of its history, by [`Mark::to_bytes`]. An error if it
    /// isn't in it.
    pub fn moment(&self, key: &[u8]) -> Result<Moment> {
        let whole = Project::load(&self.0, None)?;
        let at = frontiers_decode(key)?;
        if whole.doc().frontiers_to_vv(&at).is_none() {
            return Err(ModelError::Invalid(
                "that moment isn't in this song's history".into(),
            ));
        }
        Ok(Moment {
            whole,
            at,
            before: None,
        })
    }
}

/// One Version, in a copy of the song that's only for going there.
pub struct Moment {
    whole: Project,
    at: Frontiers,
    /// The Version made before it, if there is one.
    pub before: Option<String>,
}

impl Moment {
    /// Says which moment of which history it is, and nothing else has it.
    pub fn key(&self) -> Vec<u8> {
        self.at.encode()
    }

    /// The song there. The longer ago, the more there is to take back.
    pub fn song(&self) -> Result<ProjectSnapshot> {
        self.whole.doc().checkout(&self.at)?;
        Ok(snapshot_of(self.whole.doc()))
    }

    /// The song there by itself, without how it came to be or what came
    /// after: small, and read in the same time however old it is.
    pub fn alone(&self) -> Result<Vec<u8>> {
        let only = loro::ExportMode::state_only(Some(&self.at));
        Ok(self.whole.doc().export(only)?)
    }

    /// The song in what [`Self::alone`] gave. As careful as opening one: it
    /// comes from a file.
    pub fn read_alone(bytes: &[u8]) -> Result<ProjectSnapshot> {
        let doc = LoroDoc::from_snapshot(bytes)?;
        Ok(snapshot_of(&doc))
    }
}

/// Every Version of a song that's only for this, the newest first: each is a
/// short way back from the one after it, where [`Project::snapshot_at`]
/// begins at the end every time.
pub struct Walk {
    whole: Project,
    left: Vec<(Version, Frontiers)>,
}

impl Walk {
    /// The next one that `seen` hasn't, which has it then: Alternates share
    /// the Versions from before they were made.
    pub fn next(
        &mut self,
        seen: &mut HashSet<Vec<u8>>,
    ) -> Option<Result<(Version, ProjectSnapshot)>> {
        loop {
            let (v, at) = self.left.pop()?;
            if !seen.insert(at.encode()) {
                continue;
            }
            let there = self.whole.doc().checkout(&at).map_err(Into::into);
            return Some(there.map(|()| (v, snapshot_of(self.whole.doc()))));
        }
    }
}

impl Mark {
    /// To be kept, and gone back to with [`Past::moment`].
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.encode()
    }

    /// The same as text, for a file of lines.
    pub fn to_hex(&self) -> String {
        let hex =
            |b: &u8| [b >> 4, b & 15].map(|n| char::from(b"0123456789abcdef"[usize::from(n)]));
        self.to_bytes().iter().flat_map(hex).collect()
    }
}

/// What the first commit of an Alternate says.
const BORN: &str = "alternate";

/// An id for a new Version. Several can be made within one millisecond, by
/// a script or by bounces, and none may take another's place.
fn free_id(versions: &LoroMap, now_ms: i64, peer: u64) -> String {
    let mut id = format!("v{now_ms}-{peer}");
    while versions.get(&id).is_some() {
        id.push('b');
    }
    id
}

impl Project {
    /// Save the current state as a named Version. `now_ms` is wall-clock time
    /// supplied by the caller (keeps this crate deterministic and WASM-friendly).
    pub fn save_version(&mut self, name: &str, now_ms: i64) -> Result<Version> {
        self.keep_version_as(name, now_ms, false, false)
    }

    /// One Backline makes by itself, marked so: before a restart, say.
    pub fn save_automatic_version(&mut self, name: &str, now_ms: i64) -> Result<Version> {
        self.keep_version_as(name, now_ms, true, false)
    }

    pub(crate) fn keep_version_as(
        &mut self,
        name: &str,
        now_ms: i64,
        automatic: bool,
        quietly: bool,
    ) -> Result<Version> {
        self.doc().commit();
        let frontiers = self.doc().oplog_frontiers();
        let peer = self.peer_id();
        let versions = self.doc().get_map("versions");
        let id = free_id(&versions, now_ms, peer);
        let v = versions.insert_container(&id, LoroMap::new())?;
        v.insert("name", name)?;
        v.insert("frontiers", frontiers.encode())?;
        v.insert("created_ms", now_ms)?;
        v.insert("author_peer", peer as i64)?;
        if automatic {
            v.insert("automatic", true)?;
        }
        if quietly {
            self.next_edit_is_setup();
        }
        self.doc().commit();
        Ok(Version {
            id,
            name: name.to_string(),
            created_ms: now_ms,
            author_peer: peer,
            bounced: None,
            exported: None,
            automatic,
        })
    }

    /// A Version of the song as it was at `was`, marked with the file a
    /// bounce made from it. Part of the edit it's called in, so taking the
    /// bounce back takes it back too.
    pub(crate) fn mark_version(
        &mut self,
        name: &str,
        now_ms: i64,
        was: &Frontiers,
        asset: &str,
    ) -> Result<()> {
        let peer = self.peer_id();
        let versions = self.doc().get_map("versions");
        let id = free_id(&versions, now_ms, peer);
        let v = versions.insert_container(&id, LoroMap::new())?;
        v.insert("name", name)?;
        v.insert("frontiers", was.encode())?;
        v.insert("created_ms", now_ms)?;
        v.insert("author_peer", peer as i64)?;
        v.insert("bounced", asset)?;
        Ok(())
    }

    /// A Version's [`Moment::key`], without going there.
    pub fn moment_key(&self, version: &str) -> Result<Vec<u8>> {
        Ok(self.version_frontiers(version)?.encode())
    }

    /// This song to read what it was from, on another thread.
    pub fn past(&self) -> Result<Past> {
        Ok(Past(self.save()?.into()))
    }

    /// The song as it was at `was` went out as this file: a Version by
    /// itself. No step for Undo: the file is there either way.
    pub fn mark_exported(&mut self, file: &str, now_ms: i64, was: &Mark) -> Result<()> {
        self.doc().commit();
        let peer = self.peer_id();
        let versions = self.doc().get_map("versions");
        let id = free_id(&versions, now_ms, peer);
        let v = versions.insert_container(&id, LoroMap::new())?;
        let file = limits::name(file);
        v.insert("name", file.as_str())?;
        v.insert("frontiers", was.0.encode())?;
        v.insert("created_ms", now_ms)?;
        v.insert("author_peer", peer as i64)?;
        v.insert("exported", file.as_str())?;
        self.next_edit_is_setup();
        self.doc().commit();
        Ok(())
    }

    /// Let go of what's only kept to be quick, in a song nobody is working on
    /// just now. Its undo stays, and so does everything in it; the next look
    /// reads it anew.
    pub fn rest(&self) {
        self.doc().commit();
        self.cache.forget();
        self.doc().free_diff_calculator();
        self.doc().free_history_cache();
        self.doc().compact_change_store();
    }

    /// All Versions, oldest first.
    pub fn versions(&self) -> Vec<Version> {
        let LoroValue::Map(all) = self.doc().get_map("versions").get_deep_value() else {
            return Vec::new();
        };
        let mut out: Vec<Version> = all
            .iter()
            .filter_map(|(id, v)| {
                let LoroValue::Map(m) = v else { return None };
                let name = match m.get("name") {
                    Some(LoroValue::String(s)) => s.to_string(),
                    _ => String::new(),
                };
                let marked = matches!(m.get("automatic"), Some(LoroValue::Bool(true)));
                Some(Version {
                    id: id.to_string(),
                    automatic: marked
                        || name.starts_with(BEFORE_RESTORING)
                        || m.get("bounced").is_some()
                        || m.get("exported").is_some(),
                    name,
                    created_ms: match m.get("created_ms") {
                        Some(LoroValue::I64(x)) => *x,
                        _ => 0,
                    },
                    author_peer: match m.get("author_peer") {
                        Some(LoroValue::I64(x)) => *x as u64,
                        _ => 0,
                    },
                    bounced: match m.get("bounced") {
                        Some(LoroValue::String(s)) if s.len() <= 128 => Some(s.to_string()),
                        _ => None,
                    },
                    exported: match m.get("exported") {
                        Some(LoroValue::String(s)) => Some(limits::name(s)),
                        _ => None,
                    },
                })
            })
            .collect();
        out.sort_by(|a, b| a.created_ms.cmp(&b.created_ms).then(a.id.cmp(&b.id)));
        out
    }

    fn version_frontiers(&self, id: &str) -> Result<loro::Frontiers> {
        let versions = self.doc().get_map("versions");
        let Some(ValueOrContainer::Container(loro::Container::Map(m))) = versions.get(id) else {
            return Err(ModelError::NoSuchVersion(id.to_string()));
        };
        match m.get("frontiers") {
            Some(ValueOrContainer::Value(LoroValue::Binary(b))) => frontiers_decode(&b),
            _ => Err(ModelError::NoSuchVersion(id.to_string())),
        }
    }

    /// Go through all of its Versions. The song is of no other use then.
    pub fn walk_versions(self) -> Result<Walk> {
        let all = self.versions().into_iter();
        let left = all.map(|v| Ok((self.version_frontiers(&v.id)?, v)));
        let left: Result<Vec<_>> = left.map(|r| r.map(|(at, v)| (v, at))).collect();
        Ok(Walk {
            left: left?,
            whole: self,
        })
    }

    /// The project as it was at a Version, without changing the current state.
    pub fn snapshot_at(&self, version_id: &str) -> Result<ProjectSnapshot> {
        self.version_frontiers(version_id)?;
        Past(self.save()?.into()).read(version_id)
    }

    /// Bring the whole song back to how it was at a Version. Nothing is lost:
    /// a Version named "Before restoring …" is saved first, the restore is new
    /// history (collaborators receive it like any edit), one Undo takes it
    /// back, and every Version stays in the list, including later ones.
    /// Returns the safety Version.
    pub fn restore_version(&mut self, version_id: &str, now_ms: i64) -> Result<Version> {
        let target = self.version_frontiers(version_id)?;
        let name = self
            .versions()
            .into_iter()
            .find(|v| v.id == version_id)
            .map(|v| v.name)
            .unwrap_or_default();
        let safety = self.keep_version_as(
            &format!("{BEFORE_RESTORING}{name}\u{201d}"),
            now_ms,
            true,
            false,
        )?;

        // Remember every Version (reverting would drop the ones made later).
        let LoroValue::Map(saved) = self.doc().get_map("versions").get_deep_value() else {
            return Err(ModelError::NoSuchVersion(version_id.to_string()));
        };

        // What was deleted since comes back first, as it was, and only then
        // changes to what it was at the Version. In one go, Loro would change
        // it while it's deleted, and Undo doesn't put that back: a track would
        // come back without its clips, and the Undo after that would fail.
        self.undo.start_joined();
        let before = self.doc().oplog_frontiers();
        let mut result = self.revive_for(&target);
        if result.is_ok() {
            result = self.undo.group_start().map_err(Into::into);
        }
        let result = result.and_then(|()| {
            self.doc().revert_to(&target)?;
            let versions = self.doc().get_map("versions");
            for (id, v) in saved.iter() {
                if versions.get(id).is_some() {
                    continue;
                }
                let LoroValue::Map(fields) = v else { continue };
                let m = versions.insert_container(id, LoroMap::new())?;
                for (k, x) in fields.iter() {
                    m.insert(k, x.clone())?;
                }
            }
            Ok(())
        });
        self.doc().commit();
        self.undo.group_end();
        self.undo.end_joined();
        if result.is_err() && self.doc().oplog_frontiers() != before {
            self.undo()?;
        }
        result?;
        Ok(safety)
    }

    /// Bring back what was deleted since `target`, each as it was when it
    /// went.
    fn revive_for(&self, target: &Frontiers) -> Result<()> {
        let now = self.doc().state_frontiers();
        let wanted = created_in(&self.doc().diff(&now, target)?);
        let mut back: Vec<TreeID> = wanted.into_iter().map(|(n, _)| n).collect();
        // What went right after each other comes back in one go.
        let tree = self.tree();
        let gone = back.iter().filter_map(|n| self.gone(*n));
        let went = gone.filter_map(|n| Some((tree.get_last_move_id(&n)?, n)));
        let went: HashMap<ID, TreeID> = went.collect();
        let still = |by: ID| {
            let node = went.get(&by)?;
            (tree.get_last_move_id(node) == Some(by)).then_some(by)
        };
        let next_to = |by: ID, step| still(ID::new(by.peer, by.counter.checked_add(step)?));

        let mut waited = HashSet::new();
        while let Some(&node) = back.last() {
            let by = self.gone(node).and_then(|g| tree.get_last_move_id(&g));
            let Some(by) = by else {
                back.pop();
                continue;
            };
            let first = std::iter::successors(Some(by), |b| next_to(*b, -1)).last();
            let last = std::iter::successors(Some(by), |b| next_to(*b, 1)).last();
            let (first, last) = (first.unwrap_or(by), last.unwrap_or(by));
            let Some(diff) = self.before(first, last) else {
                back.pop();
                continue;
            };
            // One that was in something else that's gone waits for that.
            let made = created_in(&diff);
            let here: HashSet<TreeID> = made.iter().map(|(n, _)| *n).collect();
            let home = made.iter().find_map(|(_, parent)| match parent {
                TreeParentId::Node(up) if !here.contains(up) => self.gone(*up).and(Some(*up)),
                _ => None,
            });
            if let Some(up) = home.filter(|_| waited.insert(first)) {
                back.push(up);
                continue;
            }
            self.doc().apply_diff(diff)?;
            self.doc().commit();
            if self.gone(node).and_then(|g| tree.get_last_move_id(&g)) == Some(by) {
                back.pop();
            }
        }
        Ok(())
    }

    /// The one that was deleted, if `node` isn't in the song: itself, or
    /// something it was in.
    fn gone(&self, node: TreeID) -> Option<TreeID> {
        let tree = self.tree();
        let mut at = node;
        for _ in 0..=limits::MAX_DEPTH * 2 {
            match tree.parent(at)? {
                TreeParentId::Node(up) => at = up,
                TreeParentId::Deleted => return Some(at),
                _ => return None,
            }
        }
        None
    }

    /// What it takes to get from just after one edit to just before another.
    fn before(&self, first: ID, last: ID) -> Option<DiffBatch> {
        let change = self.doc().get_change(first)?;
        let before = if first.counter > change.id.counter {
            ID::new(first.peer, first.counter - 1).into()
        } else {
            change.deps
        };
        self.doc().diff(&last.into(), &before).ok()
    }

    /// Start an Alternate (git "branch") from a Version. The new project shares
    /// all history up to that Version; merge it back with `import`.
    pub fn fork_alternate(&self, version_id: &str, peer: Option<u64>) -> Result<Project> {
        let f = self.version_frontiers(version_id)?;
        self.as_alternate(self.doc().fork_at(&f)?, peer)
    }

    /// Start an Alternate from the song as it is now.
    pub fn fork_now(&self, peer: Option<u64>) -> Result<Project> {
        self.doc().commit();
        self.as_alternate(self.doc().fork(), peer)
    }

    /// A copy that goes on by itself does so under a peer id of its own: two
    /// that make edits under the same one would give different edits the
    /// same number, and could never be brought together again.
    fn as_alternate(&self, doc: LoroDoc, peer: Option<u64>) -> Result<Project> {
        match peer {
            Some(p) if p == self.peer_id() || self.has_edits_by(p) => {
                return Err(ModelError::Invalid(
                    "an Alternate needs a peer id nobody has used".into(),
                ))
            }
            Some(p) => doc.set_peer_id(p)?,
            // Loro picks a new one for a copy; this doesn't rely on it.
            None if doc.peer_id() == self.peer_id() => {
                doc.set_peer_id(LoroDoc::new().peer_id())?;
            }
            None => {}
        }
        // Its first edit, so its history says whose it is (`began_as`),
        // whatever is undone or restored later.
        let born = doc.peer_id().to_string();
        doc.get_map("alternate").insert("born", born)?;
        doc.set_next_commit_message(BORN);
        doc.commit();
        Ok(Project::wrap(doc))
    }

    /// Whether anything in this song's history was made under this peer id.
    pub fn has_edits_by(&self, peer: u64) -> bool {
        self.doc().commit();
        self.doc().oplog_vv().get(&peer).is_some_and(|n| *n > 0)
    }

    /// Whether this song is, or was made from, the Alternate that began
    /// under this peer id.
    pub fn began_as(&self, peer: u64) -> bool {
        self.doc().commit();
        let first = self.doc().get_change(ID::new(peer, 0));
        first.is_some_and(|c| c.message.as_deref() == Some(BORN))
    }

    /// Whether both were one song once: some of their history is the same.
    pub fn same_song(&self, other: &Project) -> bool {
        let (mine, theirs) = (self.doc().oplog_vv(), other.doc().oplog_vv());
        mine.iter()
            .any(|(p, n)| *n > 0 && theirs.get(p).is_some_and(|m| *m > 0))
    }

    /// Whether everything that was done in `other` is in this one.
    pub fn has_all_of(&self, other: &Project) -> bool {
        other.doc().commit();
        self.doc().commit();
        self.doc().oplog_vv().includes_vv(&other.doc().oplog_vv())
    }

    /// The peer ids that Alternates in its history began under, its own among
    /// them.
    pub fn born(&self) -> Vec<u64> {
        let peers: Vec<u64> = self.doc().oplog_vv().keys().copied().collect();
        peers.into_iter().filter(|p| self.began_as(*p)).collect()
    }

    /// The peer id this very Alternate began under: the last one born in its
    /// history. None for a song that was never forked.
    pub fn born_last(&self) -> Option<u64> {
        let at = |p: &u64| self.doc().get_change(ID::new(*p, 0)).map(|c| c.lamport);
        self.born().into_iter().max_by_key(at)
    }

    /// The song an Alternate was made from, as it was then, if its history
    /// has one that began under this peer id.
    pub fn made_from(&self, born: u64) -> Option<Project> {
        if !self.began_as(born) {
            return None;
        }
        let then = self.doc().get_change(ID::new(born, 0))?.deps;
        self.doc().fork_at(&then).ok().map(Project::wrap)
    }

    /// How far its history goes: the same as before if nothing was edited.
    pub fn mark(&self) -> Mark {
        self.doc().commit();
        Mark(self.doc().oplog_frontiers())
    }
}

/// The nodes a change of the song makes or brings back, and what they go in.
fn created_in(diff: &DiffBatch) -> Vec<(TreeID, TreeParentId)> {
    let mut out = Vec::new();
    for (_, d) in diff.iter() {
        let Diff::Tree(d) = d else { continue };
        for item in &d.diff {
            if let TreeExternalDiff::Create { parent, .. } = item.action {
                out.push((item.target, parent));
            }
        }
    }
    out
}
