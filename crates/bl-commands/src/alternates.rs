//! Alternates (ADR-0015): parallel versions of the whole song. Make one,
//! switch between them, and sketch: try something in one that's thrown away
//! or kept.

use crate::registry::CommandSpec;
use crate::{quote, CommandError, Outcome, Result, Workspace};
use bl_project::alternates::Alternate;
use bl_project::ProjectBundle;

fn failed(why: impl Into<String>) -> CommandError {
    CommandError::Failed(why.into())
}

/// The song's folder: Alternates are files in it.
fn folder(ws: &mut dyn Workspace) -> Result<&mut ProjectBundle> {
    ws.bundle_mut().ok_or_else(|| {
        failed("save the song to a folder first: its Alternates are kept in there (File > Save)")
    })
}

/// By name, whatever its capitals (no two are alike), or by id.
pub(crate) fn find(b: &ProjectBundle, what: &str) -> Result<Alternate> {
    let all = b.alternates();
    let name = what.trim().to_lowercase();
    let named = all.iter().find(|a| a.name.to_lowercase() == name);
    let found = named.or_else(|| all.iter().find(|a| a.id == what));
    found.cloned().ok_or_else(|| {
        let some: Vec<_> = all.iter().take(12).map(|a| quote(&a.name)).collect();
        let more = if all.len() > some.len() { ", ..." } else { "" };
        failed(format!(
            "there's no Alternate called \"{what}\" (there are {}{more})",
            some.join(", ")
        ))
    })
}

/// The sketch a command is about: the one named, or the one that's open.
fn sketch(b: &ProjectBundle, named: Option<&str>) -> Result<Alternate> {
    let a = match named {
        Some(n) => find(b, n)?,
        None => b.open_alternate().clone(),
    };
    if a.sketch {
        return Ok(a);
    }
    Err(failed(match named {
        Some(_) => format!("\"{}\" isn't a sketch", a.name),
        None => format!("\"{}\" is open, which isn't a sketch", a.name),
    }))
}

/// Whether running `line` leaves the Alternate that's open for another, or
/// takes the place of a lot of what's in it: what
/// is still on its way into the song (hands on controls, settings of
/// installed plugins) is to be in it before.
pub fn leaves_song(line: &str) -> bool {
    crate::tokenize(line)
        .ok()
        .and_then(|w| crate::find_command(w.first()?))
        .is_some_and(|c| {
            crate::mend::changes_files(c.name)
                || matches!(
                    c.name,
                    "bring"
                        | "section.choose"
                        | "song.comp"
                        | "alt.new"
                        | "alt.switch"
                        | "alt.remove"
                        | "sketch"
                        | "sketch.drop"
                )
        })
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "alt.new",
        aliases: &["alternate.new"],
        usage: "alt.new <name> [--from <version>]",
        summary: "Start an Alternate from the song as it is now, or from a Version, and open it.",
        positional: (1, 1),
        flags: &[("from", true)],
        run: |ws, a, ctx| {
            folder(ws)?;
            let from = match a.flag("from") {
                Some(v) => Some(crate::versions::find(ws, v)?.0),
                None => None,
            };
            let b = folder(ws)?;
            let was = b.open_alternate().name.clone();
            let id = from.as_ref().map(|v| v.id.as_str());
            b.new_alternate(a.at(0), id, false, ctx.now_ms)?;
            let at = from.map_or(String::new(), |v| format!(" at \"{}\"", v.name));
            let name = &b.open_alternate().name;
            Ok(Outcome::changed(format!(
                "\"{name}\" is open, made from \"{was}\"{at}"
            )))
        },
    },
    CommandSpec {
        name: "alt.switch",
        aliases: &["alternate.switch", "alt"],
        usage: "alt.switch <name>",
        summary: "Open another Alternate; the one that's open is saved first.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let b = folder(ws)?;
            let to = find(b, a.at(0))?;
            if to.id == b.open_alternate().id {
                return Ok(Outcome::said(format!("\"{}\" is open already", to.name)));
            }
            b.switch_alternate(&to.id)?;
            Ok(Outcome::changed(format!("\"{}\" is open", to.name)))
        },
    },
    CommandSpec {
        name: "alt.rename",
        aliases: &["alternate.rename"],
        usage: "alt.rename <name> <new name>",
        summary: "Give an Alternate another name.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let b = folder(ws)?;
            let which = find(b, a.at(0))?;
            let name = b.rename_alternate(&which.id, a.at(1))?;
            Ok(Outcome::changed(format!(
                "\"{}\" is \"{name}\" now",
                which.name
            )))
        },
    },
    CommandSpec {
        name: "alt.remove",
        aliases: &["alternate.remove", "alt.delete"],
        usage: "alt.remove <name>",
        summary: "Take an Alternate off the list; its file is kept in Old Copies.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let b = folder(ws)?;
            let which = find(b, a.at(0))?;
            remove(b, &which)
        },
    },
    CommandSpec {
        name: "alt.list",
        aliases: &["alternates"],
        usage: "alt.list",
        summary: "List the song's Alternates and which one is open.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let b = folder(ws)?;
            let (all, open) = (b.alternates(), &b.open_alternate().id);
            let line = |a: &Alternate| {
                let mark = if a.id == *open { "* " } else { "  " };
                let from = a
                    .from
                    .as_ref()
                    .and_then(|f| all.iter().find(|x| x.id == *f));
                let mut said = format!("{mark}{}", a.name);
                if a.sketch {
                    said.push_str("  (sketch)");
                }
                if let Some(f) = from {
                    said.push_str(&format!("  from {}", f.name));
                }
                if let Some(v) = &a.from_version {
                    said.push_str(&format!(" at \"{v}\""));
                }
                said
            };
            let lines: Vec<_> = all.iter().map(line).collect();
            Ok(Outcome::said(lines.join("\n")))
        },
    },
    CommandSpec {
        name: "sketch",
        aliases: &["sketch.new"],
        usage: "sketch [name]",
        summary: "Try something in an Alternate to throw away or keep: the song stays as it is.",
        positional: (0, 1),
        flags: &[],
        run: |ws, a, ctx| {
            let b = folder(ws)?;
            b.new_alternate(a.get(0).unwrap_or(""), None, true, ctx.now_ms)?;
            let name = &b.open_alternate().name;
            Ok(Outcome::changed(format!(
                "\"{name}\" is open: try anything, then sketch.keep or sketch.drop"
            )))
        },
    },
    CommandSpec {
        name: "sketch.keep",
        aliases: &[],
        usage: "sketch.keep [name] [--as <new name>]",
        summary: "Keep a sketch (the open one, or the one named) as an Alternate.",
        positional: (0, 1),
        flags: &[("as", true)],
        run: |ws, a, _| {
            let b = folder(ws)?;
            let which = sketch(b, a.get(0))?;
            let name = match a.flag("as") {
                Some(n) => b.rename_alternate(&which.id, n)?,
                None => which.name,
            };
            b.keep_sketch(&which.id)?;
            Ok(Outcome::changed(format!(
                "\"{name}\" is kept as an Alternate"
            )))
        },
    },
    CommandSpec {
        name: "sketch.drop",
        aliases: &[],
        usage: "sketch.drop [name]",
        summary:
            "Throw a sketch away and go back to where it began; its file is kept in Old Copies.",
        positional: (0, 1),
        flags: &[],
        run: |ws, a, _| {
            let b = folder(ws)?;
            let which = sketch(b, a.get(0))?;
            remove(b, &which)
        },
    },
];

fn remove(b: &mut ProjectBundle, which: &Alternate) -> Result<Outcome> {
    let was = b.open_alternate().id.clone();
    b.remove_alternate(&which.id)?;
    let now = b.open_alternate();
    let opened = if now.id == was {
        String::new()
    } else {
        format!(", and \"{}\" is open", now.name)
    };
    Ok(Outcome::changed(format!(
        "\"{}\" is gone from the list{opened}; its file is in the song's Old Copies",
        which.name
    )))
}
