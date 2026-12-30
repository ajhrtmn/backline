//! Adding, renaming, moving and deleting tracks and stacks.

use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::{Args, CommandError, Outcome, Result, Workspace};
use bl_model::{NodeId, NodeKind};

/// The words people use for each kind, then the model's own names.
fn kind(word: &str) -> Option<NodeKind> {
    Some(match word.to_ascii_lowercase().as_str() {
        "audio" => NodeKind::AudioTrack,
        "instrument" | "inst" | "midi" => NodeKind::InstrumentTrack,
        "aux" | "bus" => NodeKind::AuxTrack,
        "vca" => NodeKind::VcaTrack,
        "stack" | "summing" => NodeKind::SummingStack,
        "folder" => NodeKind::FolderStack,
        other => return NodeKind::parse(other),
    })
}

/// `--in <stack>` as a node id, or the top level.
pub(crate) fn parent(ws: &dyn Workspace, a: &Args) -> Result<Option<NodeId>> {
    match a.flag("in") {
        None => Ok(None),
        Some(name) => {
            let s = ws.project().snapshot();
            let n = node(&s, name)?;
            if !n.kind.is_scope() {
                return Err(CommandError::Failed(format!(
                    "\"{}\" is a track; only stacks can hold other tracks",
                    n.name
                )));
            }
            Ok(Some(n.id))
        }
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "track.add",
        aliases: &["add"],
        usage: "track.add <audio|instrument|aux|vca|stack|folder> <name> [--in <stack>]",
        summary: "Add a track or stack at the end of the song, or inside a stack.",
        positional: (2, 2),
        flags: &[("in", true)],
        run: |ws, a, _| {
            let k = kind(a.at(0)).ok_or_else(|| {
                a.wrong(format!(
                    "\"{}\" isn't a kind of track (audio, instrument, aux, vca, stack, folder)",
                    a.at(0)
                ))
            })?;
            let p = parent(ws, a)?;
            let strip = crate::strips::default_for(ws, k);
            let id = ws.project_mut().together(|p2| {
                let id = p2.add_node(p, k, a.at(1))?;
                if let Some(Ok((_, list))) = &strip {
                    p2.set_inserts(id, list)?;
                }
                if k == NodeKind::InstrumentTrack {
                    crate::instruments::give_default(p2, id)?;
                }
                Ok(id)
            })?;
            let s = ws.project().snapshot();
            Ok(Outcome::changed(format!(
                "added {} \"{}\" (id {id}){}",
                k.as_str().replace('_', " "),
                path_of(&s, id),
                match strip {
                    None => String::new(),
                    Some(Ok((name, _))) => format!(" with the {name} strip"),
                    Some(Err(name)) => format!(", without its usual strip: \"{name}\" isn't here"),
                }
            )))
        },
    },
    CommandSpec {
        name: "track.rename",
        aliases: &["rename"],
        usage: "track.rename <track> <new name>",
        summary: "Rename a track or stack.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let old = n.name.clone();
            ws.project_mut().rename(n.id, a.at(1))?;
            Ok(Outcome::changed(format!(
                "renamed \"{old}\" to \"{}\"",
                a.at(1)
            )))
        },
    },
    CommandSpec {
        name: "track.delete",
        aliases: &["delete"],
        usage: "track.delete <track>",
        summary: "Delete a track or stack, and everything inside it (undo brings it back).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let inside = s
                .walk()
                .iter()
                .filter(|(_, x)| x.id == n.id)
                .map(|(_, x)| count(x))
                .sum::<usize>()
                .saturating_sub(1);
            let path = path_of(&s, n.id);
            ws.project_mut().delete_node(n.id)?;
            let also = match inside {
                0 => String::new(),
                1 => " and the track inside it".into(),
                k => format!(" and the {k} tracks inside it"),
            };
            Ok(Outcome::changed(format!("deleted \"{path}\"{also}")))
        },
    },
    CommandSpec {
        name: "track.duplicate",
        aliases: &["track.copy"],
        usage: "track.duplicate <track>",
        summary: "Another track like this one, right below it: its instrument, plugins, sends and settings, but no clips. A stack is copied with the tracks in it.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let copy = bl_templates::apply::duplicate(ws.project_mut(), n.id)?;
            let from = path_of(&s, n.id);
            let s = ws.project().snapshot();
            Ok(Outcome::changed(format!(
                "duplicated \"{from}\" as \"{}\", without clips",
                path_of(&s, copy)
            )))
        },
    },
    CommandSpec {
        name: "track.move",
        aliases: &["move"],
        usage: "track.move <track> [--in <stack> | --top] [--at <position>]",
        summary: "Move a track or stack into a stack, or to the top level; --at 0 puts it first.",
        positional: (1, 1),
        flags: &[("in", true), ("top", false), ("at", true)],
        run: |ws, a, _| {
            if a.has("in") && a.has("top") {
                return Err(a.wrong("use --in or --top, not both"));
            }
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let id = n.id;
            let p = parent(ws, a)?;
            if p == Some(id) {
                return Err(CommandError::Failed(
                    "a stack can't go inside itself".into(),
                ));
            }
            let at = match a.flag("at") {
                None => None,
                Some(v) => Some(
                    v.parse::<usize>()
                        .map_err(|_| a.wrong(format!("--at should be 0 or more, not \"{v}\"")))?,
                ),
            };
            // Clamp the index so "--at 99" means "last". Moving within the same
            // stack, the track itself is one of the siblings; into another, it
            // can go after all of them.
            let walk = s.walk();
            let kids: Vec<_> = match p {
                None => s.roots.iter().map(|x| x.id).collect(),
                Some(pid) => walk
                    .iter()
                    .find(|(_, x)| x.id == pid)
                    .map_or(Vec::new(), |(_, x)| {
                        x.children.iter().map(|c| c.id).collect()
                    }),
            };
            let last = if kids.contains(&id) {
                kids.len().saturating_sub(1)
            } else {
                kids.len()
            };
            let at = at.map(|i| i.min(last));
            ws.project_mut().move_node(id, p, at)?;
            let s = ws.project().snapshot();
            Ok(Outcome::changed(format!(
                "moved to \"{}\"",
                path_of(&s, id)
            )))
        },
    },
];

fn count(n: &bl_model::NodeSnapshot) -> usize {
    1 + n.children.iter().map(count).sum::<usize>()
}
