//! Versions: named points in the project's history (git "commits"), stored in
//! the document so they sync to collaborators. See docs/plan.md section 2.

use crate::{frontiers_decode, snapshot_of, ModelError, Project, ProjectSnapshot, Result};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
    pub author_peer: u64,
}

impl Project {
    /// Save the current state as a named Version. `now_ms` is wall-clock time
    /// supplied by the caller (keeps this crate deterministic and WASM-friendly).
    pub fn save_version(&mut self, name: &str, now_ms: i64) -> Result<Version> {
        self.doc().commit();
        let frontiers = self.doc().oplog_frontiers();
        let peer = self.peer_id();
        let id = format!("v{}-{}", now_ms, peer);
        let versions = self.doc().get_map("versions");
        let v = versions.insert_container(&id, LoroMap::new())?;
        v.insert("name", name)?;
        v.insert("frontiers", frontiers.encode())?;
        v.insert("created_ms", now_ms)?;
        v.insert("author_peer", peer as i64)?;
        self.doc().commit();
        Ok(Version {
            id,
            name: name.to_string(),
            created_ms: now_ms,
            author_peer: peer,
        })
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
                Some(Version {
                    id: id.to_string(),
                    name: match m.get("name") {
                        Some(LoroValue::String(s)) => s.to_string(),
                        _ => String::new(),
                    },
                    created_ms: match m.get("created_ms") {
                        Some(LoroValue::I64(x)) => *x,
                        _ => 0,
                    },
                    author_peer: match m.get("author_peer") {
                        Some(LoroValue::I64(x)) => *x as u64,
                        _ => 0,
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

    /// The project as it was at a Version, without changing the current state.
    pub fn snapshot_at(&self, version_id: &str) -> Result<ProjectSnapshot> {
        let f = self.version_frontiers(version_id)?;
        let past = self.doc().fork_at(&f)?;
        Ok(snapshot_of(&past))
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
        let safety =
            self.save_version(&format!("Before restoring \u{201c}{name}\u{201d}"), now_ms)?;

        // Remember every Version (reverting would drop the ones made later).
        let LoroValue::Map(saved) = self.doc().get_map("versions").get_deep_value() else {
            return Err(ModelError::NoSuchVersion(version_id.to_string()));
        };

        self.undo.group_start()?;
        let result = (|| -> Result<()> {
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
            self.doc().commit();
            Ok(())
        })();
        self.undo.group_end();
        result?;
        Ok(safety)
    }

    /// Start an Alternate (git "branch") from a Version. The new project shares
    /// all history up to that Version; merge it back with `import`.
    pub fn fork_alternate(&self, version_id: &str, peer: Option<u64>) -> Result<Project> {
        let f = self.version_frontiers(version_id)?;
        let doc = self.doc().fork_at(&f)?;
        if let Some(p) = peer {
            doc.set_peer_id(p)?;
        }
        Ok(Project::wrap(doc))
    }
}
