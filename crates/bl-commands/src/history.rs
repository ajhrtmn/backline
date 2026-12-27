//! The song's life (M6 piece 14): every Alternate with its Versions, bounces
//! and exports, as the History lane shows it and `history.list` says it. For
//! one person's song it's how the work went: what was made when, and what was
//! new in it.

use crate::compare::version_summary;
use crate::registry::CommandSpec;
use crate::{quote, CommandError, Outcome, Result, Workspace};
use bl_model::Version;
use bl_project::alternates::MAIN;
use bl_project::history::Life;

/// What a mark stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// Saved by hand.
    Version,
    /// Kept by Backline itself, before a restore say.
    Automatic,
    Bounce,
    Export,
}

impl MarkKind {
    pub fn word(self) -> &'static str {
        match self {
            MarkKind::Version => "Version",
            MarkKind::Automatic => "automatic",
            MarkKind::Bounce => "bounce",
            MarkKind::Export => "export",
        }
    }
}

/// One moment of the song, a few words of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub id: String,
    pub name: String,
    pub at_ms: i64,
    pub kind: MarkKind,
}

impl Mark {
    fn of(v: &Version) -> Mark {
        let kind = match (&v.exported, &v.bounced, v.automatic) {
            (Some(_), ..) => MarkKind::Export,
            (None, Some(_), _) => MarkKind::Bounce,
            (None, None, true) => MarkKind::Automatic,
            (None, None, false) => MarkKind::Version,
        };
        Mark {
            id: v.id.clone(),
            name: v.name.clone(),
            at_ms: v.created_ms,
            kind,
        }
    }
}

/// An Alternate's marks, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub open: bool,
    pub sketch: bool,
    pub marks: Vec<Mark>,
    /// As they are, for choosing by.
    pub sections: std::sync::Arc<[bl_model::Section]>,
    pub problem: Option<String>,
}

/// The song first, then its Alternates. One that isn't in a folder has only
/// itself.
pub fn rows(ws: &mut dyn Workspace) -> Vec<Row> {
    if let Some(b) = ws.bundle_mut() {
        let all = b.history().into_iter();
        return all
            .map(|r| Row {
                id: r.alternate.id,
                name: r.alternate.name,
                open: r.open,
                sketch: r.alternate.sketch,
                marks: r.marks.iter().map(Mark::of).collect(),
                sections: r.sections,
                problem: r.problem,
            })
            .collect();
    }
    vec![Row {
        id: MAIN.into(),
        name: "Main".into(),
        open: true,
        sketch: false,
        marks: ws.project().versions().iter().map(Mark::of).collect(),
        sections: ws.project().sections().into(),
        problem: None,
    }]
}

/// An Alternate to read what it was, on any thread.
pub fn past(ws: &dyn Workspace, alternate: &str) -> Result<Life> {
    match ws.bundle() {
        Some(b) => Ok(b.past(alternate)?),
        None if alternate == MAIN => Ok(Life::of(ws.project())?),
        None => Err(CommandError::Failed(
            "only a song saved to a folder has Alternates".into(),
        )),
    }
}

/// Marks whose changes a listing says: each has to be read.
const MOST_TOLD: usize = 20;

pub(crate) const SPECS: &[CommandSpec] = &[CommandSpec {
    name: "history.list",
    aliases: &[],
    usage: "history.list [--changes]",
    summary: "List the song's life: every Alternate's Versions, bounces and exports, oldest first. --changes says what was new in each of the last 20.",
    positional: (0, 0),
    flags: &[("changes", false)],
    run: |ws, a, _| {
        let rows = rows(ws);
        let all: usize = rows.iter().map(|r| r.marks.len()).sum();
        if all == 0 {
            return Ok(Outcome::said(
                "nothing yet: version.save, a bounce or an export makes a mark",
            ));
        }
        let mut told: Vec<(i64, &str)> = rows
            .iter()
            .flat_map(|r| r.marks.iter().map(|m| (m.at_ms, m.id.as_str())))
            .collect();
        told.sort_unstable();
        let told = match a.has("changes") {
            true => &told[all.saturating_sub(MOST_TOLD)..],
            false => &[],
        };
        let mut said = Vec::new();
        for r in &rows {
            let open = if r.open { "* " } else { "  " };
            let is = if r.sketch { "  (sketch)" } else { "" };
            said.push(format!("{open}{}{is}", r.name));
            if let Some(p) = &r.problem {
                said.push(format!("    can't be read: {p}"));
            }
            let known = |id: &str| told.iter().any(|t| t.1 == id);
            let song = match r.marks.iter().any(|m| known(&m.id)) {
                true => past(ws, &r.id).ok(),
                false => None,
            };
            for m in &r.marks {
                said.push(format!("    {}  ({})", quote(&m.name), m.kind.word()));
                let new = song.as_ref().filter(|_| known(&m.id));
                if let Some((this, before)) = new.and_then(|p| p.read_with_before(&m.id).ok()) {
                    let new = version_summary(before.as_ref(), &this);
                    said.push(format!("      {new}"));
                }
            }
        }
        Ok(Outcome::said(said.join("\n")))
    },
}];
