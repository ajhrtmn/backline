//! Finding a track or stack the way a person names it: by name ("Kick"), by
//! path when names repeat ("Drums/Kick"), or by id ("3@1").

use crate::{CommandError, Result};
use bl_model::{NodeId, NodeSnapshot, ProjectSnapshot};
use std::collections::HashMap;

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

/// Which of these, each by its name and its path, somebody means: by name,
/// by path, then either in other capitals. The first of those that fits any
/// decides. `Err` has all it could be; none if there's nothing like it.
fn pick<'a>(all: impl Iterator<Item = (&'a str, &'a str)>, what: &str) -> Fits {
    let (mut named, mut placed, mut loose) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (name, path)) in all.enumerate() {
        if name == what {
            named.push(i);
        }
        if path == what {
            placed.push(i);
        }
        if name.eq_ignore_ascii_case(what) || path.eq_ignore_ascii_case(what) {
            loose.push(i);
        }
    }
    let fits = [named, placed, loose].into_iter().find(|f| !f.is_empty());
    match fits.unwrap_or_default()[..] {
        [one] => Ok(one),
        ref many => Err(many.to_vec()),
    }
}

type Fits = std::result::Result<usize, Vec<usize>>;

/// The track somebody means, among any that know their name and path; `Err`
/// says why it's not clear. `called` is what to call the `i`th for certain.
pub fn one<'a>(
    all: impl Iterator<Item = (&'a str, &'a str)>,
    what: &str,
    called: impl Fn(&[usize]) -> Vec<String>,
) -> std::result::Result<usize, String> {
    pick(all, what).map_err(|could| {
        if could.is_empty() {
            return format!("there's no track or stack called \"{what}\"");
        }
        let some = called(&could[..could.len().min(5)]);
        let some: Vec<String> = some.iter().map(|c| crate::quote(c)).collect();
        let (n, some) = (could.len(), some.join(", "));
        format!("{n} tracks are called \"{what}\"; say which: {some}")
    })
}

/// Find one node. Errors say what was looked for and, when a name is shared,
/// what would tell them apart.
pub(crate) fn node<'a>(snap: &'a ProjectSnapshot, what: &str) -> Result<&'a NodeSnapshot> {
    let all = with_paths(snap);
    if let Ok(id) = what.parse::<NodeId>() {
        if let Some((_, n)) = all.iter().find(|(_, n)| n.id == id) {
            return Ok(n);
        }
    }
    let words = |could: &[usize]| {
        let all = called(snap);
        could.iter().map(|&i| all[i].1.clone()).collect()
    };
    let each = all.iter().map(|(p, n)| (n.name.as_str(), p.as_str()));
    let found = one(each, what, words).map_err(CommandError::Failed)?;
    Ok(all[found].1)
}

/// What a command line can call each node and be understood, in tree order:
/// its path, or its id when the path could be another's or means something
/// else to a command. Whatever writes command lines calls tracks this.
pub fn called(snap: &ProjectSnapshot) -> Vec<(NodeId, String)> {
    const WORDS: [&str; 7] = ["master", "main", "all", "none", "off", "on", "no"];
    let all = with_paths(snap);
    let (mut names, mut paths) = (HashMap::new(), HashMap::new());
    for (p, n) in &all {
        *names.entry(n.name.as_str()).or_insert(0) += 1;
        *paths.entry(p.as_str()).or_insert(0) += 1;
    }
    let sure = |p: &str, n: &NodeSnapshot| {
        // As `node` looks: a name first, then a path.
        let one = match names.get(p) {
            Some(many) => *many == 1 && n.name == p,
            None => paths.get(p) == Some(&1),
        };
        one && p.trim() == p
            && !p.is_empty()
            && !p.starts_with('-')
            && !p.contains(',')
            && !p.contains("..")
            && !p.chars().any(char::is_control)
            && p.parse::<NodeId>().is_err()
            && !WORDS.iter().any(|w| p.eq_ignore_ascii_case(w))
    };
    let words = all.iter().map(|(p, n)| match sure(p, n) {
        true => (n.id, p.clone()),
        false => (n.id, n.id.to_string()),
    });
    words.collect()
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
    /// Same names, nested ones, and names a command reads as something else.
    #[test]
    fn whatever_tracks_are_called_a_line_can_name_each_one() {
        const NAMES: [&str; 14] = [
            "Vox", "Vox", "vox", "master", "main", "off", "--to", "a,b", "a..b", "", " ", "x\"y",
            "3@1", "Vox/Vox",
        ];
        let mut p = Project::new(Some(1)).unwrap();
        for _ in 0..2 {
            for name in NAMES {
                let stack = p.add_node(None, NodeKind::SummingStack, "Vox").unwrap();
                p.rename(stack, name).ok();
                let inside = p.add_node(Some(stack), NodeKind::AudioTrack, "Vox");
                p.rename(inside.unwrap(), name).ok();
            }
        }
        let s = p.snapshot();
        let called = called(&s);
        assert_eq!(called.len(), 56);
        for (id, what) in called {
            let line = format!("mute {} on", crate::quote(&what));
            let words = crate::tokenize(&line).unwrap();
            assert_eq!(words.len(), 3, "{line}");
            assert_eq!(node(&s, &words[1]).unwrap().id, id, "{line}");
        }
    }

    #[test]
    fn a_name_two_have_says_words_that_tell_them_apart() {
        let mut p = Project::new(Some(1)).unwrap();
        let ids = [0, 1].map(|_| p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap());
        let s = p.snapshot();
        let e = node(&s, "Vox").unwrap_err().to_string();
        assert!(ids.iter().all(|id| e.contains(&id.to_string())), "{e}");
    }
}
