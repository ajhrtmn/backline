//! Versions: named points in the song you can go back to.

use crate::registry::CommandSpec;
use crate::{CommandError, Outcome, Result, Workspace};
use bl_model::Version;

/// A Version by id or by name. If two share a name, the newest wins (and
/// the message says so).
pub(crate) fn find(ws: &dyn Workspace, what: &str) -> Result<(Version, bool)> {
    let all = ws.project().versions();
    if let Some(v) = all.iter().find(|v| v.id == what) {
        return Ok((v.clone(), false));
    }
    let named: Vec<&Version> = all
        .iter()
        .filter(|v| v.name == what || v.name.eq_ignore_ascii_case(what))
        .collect();
    named
        .iter()
        .max_by_key(|v| v.created_ms)
        .map(|v| ((*v).clone(), named.len() > 1))
        .ok_or_else(|| CommandError::Failed(format!("there's no Version called \"{what}\"")))
}

/// Versions a list says what's new in: each has to be read.
const MOST_TOLD: usize = 20;

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "version.save",
        aliases: &["save.version"],
        usage: "version.save <name>",
        summary: "Save the song as it is now as a named Version.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, ctx| {
            let name = a.at(0).trim();
            if name.is_empty() {
                return Err(a.wrong("give the Version a name, e.g. \"rough mix\""));
            }
            let v = ws.project_mut().save_version(name, ctx.now_ms)?;
            Ok(Outcome::changed(format!("saved Version \"{}\"", v.name)))
        },
    },
    CommandSpec {
        name: "version.list",
        aliases: &["versions"],
        usage: "version.list [--yours] [--changes]",
        summary: "List the song's Versions, oldest first, or only those you saved; --changes says what's new in each of the last 20.",
        positional: (0, 0),
        flags: &[("yours", false), ("changes", false)],
        run: |ws, a, _| {
            let mut all = ws.project().versions();
            if all.is_empty() {
                return Ok(Outcome::said(
                    "no Versions yet (try: version.save \"first idea\")",
                ));
            }
            if a.has("yours") {
                all.retain(|v| !v.automatic);
            }
            if all.is_empty() {
                return Ok(Outcome::said("none but those Backline kept by itself"));
            }
            let mut told = match a.has("changes") {
                true => crate::compare::version_summaries(ws.project(), &all, MOST_TOLD),
                false => Default::default(),
            };
            let lines: Vec<String> = all
                .iter()
                .map(|v| {
                    let made = if v.bounced.is_some() {
                        ", kept by a bounce"
                    } else if v.automatic {
                        ", automatic"
                    } else {
                        ""
                    };
                    let new = told.remove(&v.id);
                    let new = new.map_or(String::new(), |t| format!("\n    {t}"));
                    format!("{}  (id {}{made}){new}", v.name, v.id)
                })
                .collect();
            Ok(Outcome::said(lines.join("\n")))
        },
    },
    CommandSpec {
        name: "version.restore",
        aliases: &["restore"],
        usage: "version.restore <name or id>",
        summary: "Go back to a Version; the song as it was is saved as a Version first.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, ctx| {
            let (v, shared) = find(ws, a.at(0))?;
            let safety = ws.project_mut().restore_version(&v.id, ctx.now_ms)?;
            let which = if shared {
                " (the newest with that name)"
            } else {
                ""
            };
            Ok(Outcome::changed(format!(
                "restored \"{}\"{which}; your previous state is saved as \"{}\"",
                v.name, safety.name
            )))
        },
    },
];
