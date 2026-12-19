//! Finding a track or stack the way a person names it: by name ("Kick"), by
//! path when names repeat ("Drums/Kick"), or by id ("3@1").

use crate::{CommandError, Result};
use bl_model::{NodeId, NodeSnapshot, ProjectSnapshot};

/// Every node with its path ("Drums/Kick"), in tree order.
pub(crate) fn with_paths(snap: &ProjectSnapshot) -> Vec<(String, &NodeSnapshot)> {
    fn go<'a>(n: &'a NodeSnapshot, parent: &str, out: &mut Vec<(String, &'a NodeSnapshot)>) {
        let path = if parent.is_empty() {
            n.name.clone()
        } else {
            format!("{parent}/{}", n.name)
        };
        out.push((path.clone(), n));
        // Depth is capped by bl_model::limits::MAX_DEPTH, so this recursion is bounded.
        for c in &n.children {
            go(c, &path, out);
        }
    }
    let mut out = Vec::new();
    for r in &snap.roots {
        go(r, "", &mut out);
    }
    out
}

/// Find one node. Errors say what was looked for and, when a name is shared,
/// list the paths that would tell them apart.
pub(crate) fn node<'a>(snap: &'a ProjectSnapshot, what: &str) -> Result<&'a NodeSnapshot> {
    let all = with_paths(snap);
    if let Ok(id) = what.parse::<NodeId>() {
        if let Some((_, n)) = all.iter().find(|(_, n)| n.id == id) {
            return Ok(n);
        }
    }
    let pick = |matches: Vec<&(String, &'a NodeSnapshot)>| -> Option<Result<&'a NodeSnapshot>> {
        match matches.len() {
            0 => None,
            1 => Some(Ok(matches[0].1)),
            n => Some(Err(CommandError::Failed(format!(
                "{n} tracks are called \"{what}\"; say which with its path: {}",
                matches
                    .iter()
                    .take(5)
                    .map(|(p, _)| crate::quote(p))
                    .collect::<Vec<_>>()
                    .join(", ")
            )))),
        }
    };
    let exact: Vec<_> = all.iter().filter(|(_, n)| n.name == what).collect();
    if let Some(r) = pick(exact) {
        return r;
    }
    let by_path: Vec<_> = all.iter().filter(|(p, _)| p == what).collect();
    if let Some(r) = pick(by_path) {
        return r;
    }
    let loose: Vec<_> = all
        .iter()
        .filter(|(p, n)| n.name.eq_ignore_ascii_case(what) || p.eq_ignore_ascii_case(what))
        .collect();
    if let Some(r) = pick(loose) {
        return r;
    }
    Err(CommandError::Failed(format!(
        "there's no track or stack called \"{what}\""
    )))
}

/// The path of a node, for messages.
pub(crate) fn path_of(snap: &ProjectSnapshot, id: NodeId) -> String {
    with_paths(snap)
        .into_iter()
        .find(|(_, n)| n.id == id)
        .map(|(p, _)| p)
        .unwrap_or_else(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{NodeKind, Project};

    #[test]
    fn names_paths_ids_and_ambiguity() {
        let mut p = Project::new(Some(1)).unwrap();
        let drums = p.add_node(None, NodeKind::SummingStack, "Drums").unwrap();
        let kick = p
            .add_node(Some(drums), NodeKind::AudioTrack, "Kick")
            .unwrap();
        let fx = p.add_node(None, NodeKind::FolderStack, "FX").unwrap();
        let kick2 = p.add_node(Some(fx), NodeKind::AudioTrack, "Kick").unwrap();
        let s = p.snapshot();
        assert_eq!(node(&s, "Drums").unwrap().id, drums);
        assert_eq!(node(&s, "drums").unwrap().id, drums);
        assert_eq!(node(&s, "Drums/Kick").unwrap().id, kick);
        assert_eq!(node(&s, "FX/Kick").unwrap().id, kick2);
        assert_eq!(node(&s, &kick2.to_string()).unwrap().id, kick2);
        let e = node(&s, "Kick").unwrap_err().to_string();
        assert!(e.contains("Drums/Kick") && e.contains("FX/Kick"), "{e}");
        assert!(node(&s, "Snare").is_err());
        assert!(node(&s, "").is_err());
        assert_eq!(path_of(&s, kick), "Drums/Kick");
    }
}
