//! Compare: what's different between two Versions, two Alternates, or one of
//! them and the song as it is (ADR-0015). `bl_model::compare` finds it; here
//! it's put into words.

mod brief;
mod clips;
mod without;
mod words;

pub use brief::{contents, summary};
pub use words::{tell, Group, Line};

/// What a window plays of the two songs that are compared: both, or for a
/// plugin or a setting its track by itself, with it and without.
pub fn heard(sides: [&Side; 2], songs: [&ProjectSnapshot; 2]) -> [ProjectSnapshot; 2] {
    let of = sides.iter().find_map(|s| match s {
        Side::Without(w) => Some(w),
        _ => None,
    });
    songs.map(|s| of.map_or_else(|| s.clone(), |w| w.heard_in(s)))
}

use crate::registry::CommandSpec;
use crate::{quote, CommandError, Outcome, Result, Workspace};
use bl_model::compare::compare;
use bl_model::{Project, ProjectSnapshot, Version, Without};
use std::collections::HashMap;

/// Lines a listing says; a window shows them all.
const MOST_LINES: usize = 200;

/// One of the two songs a comparison is of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Side {
    /// The song as it is.
    Now,
    /// A Version of the Alternate that's open, by id.
    Version(String),
    /// Another Alternate, by id, as it was saved last.
    Alternate(String),
    /// The song as it is, without one plugin or setting.
    Without(Without),
    /// A Version of any Alternate, open or not: a mark of its history.
    Mark { alternate: String, version: String },
}

impl Side {
    /// The word for it in a command, whatever names there are.
    pub fn word(&self) -> String {
        match self {
            Side::Now => "now".into(),
            Side::Version(id) => format!("version:{id}"),
            Side::Alternate(id) => format!("alt:{id}"),
            Side::Without(w) => without::word(w),
            Side::Mark { alternate, version } => format!("mark:{alternate}/{version}"),
        }
    }
}

/// What a `compare` line asks for: a window shows it instead of running it.
/// `None` for any other line.
pub fn asked(line: &str) -> Option<Result<[String; 2]>> {
    let words = crate::syntax::words(line).ok()?;
    let (name, rest) = words.split_first()?;
    let spec = crate::find_command(&name.text).filter(|c| c.name == "compare")?;
    let now = || "now".to_owned();
    Some(
        crate::Args::parse(spec, rest)
            .map(|a| [a.at(0).to_owned(), a.get(1).map_or_else(now, str::to_owned)]),
    )
}

/// A side as a command names it, and what it's called: `now`, a Version or an
/// Alternate by name or id, `version:Mix 1` or `alt:Mix 1` where both have it.
pub fn side(ws: &dyn Workspace, what: &str) -> Result<(Side, String)> {
    let what = what.trim();
    let after = |p: &str| {
        let head = what.get(..p.len())?;
        head.eq_ignore_ascii_case(p).then(|| what[p.len()..].trim())
    };
    if what.eq_ignore_ascii_case("now") {
        return Ok((Side::Now, "now".into()));
    }
    if let Some(rest) = after("without ") {
        let (w, name) = without::find(ws, rest)?;
        return Ok((Side::Without(w), name));
    }
    if let Some((alternate, version)) = after("mark:").and_then(|m| m.split_once('/')) {
        let all = match ws.bundle() {
            Some(b) => b.look_at(alternate, |p| Ok(p.versions()))?,
            None => ws.project().versions(),
        };
        let v = all.into_iter().find(|v| v.id == version);
        let v = v.ok_or_else(|| CommandError::Failed("there's no such mark any more".into()))?;
        let mark = Side::Mark {
            alternate: alternate.into(),
            version: version.into(),
        };
        return Ok((mark, v.name));
    }
    let version = |name: &str| {
        let (v, _) = crate::versions::find(ws, name)?;
        Ok((Side::Version(v.id), v.name))
    };
    let alternate = |name: &str| {
        let b = ws.bundle().ok_or_else(|| {
            CommandError::Failed("only a song saved to a folder has Alternates".into())
        })?;
        let a = crate::alternates::find(b, name)?;
        let open = a.id == b.open_alternate().id;
        let side = if open {
            Side::Now
        } else {
            Side::Alternate(a.id)
        };
        Ok((side, a.name))
    };
    if let Some(name) = after("version:") {
        return version(name);
    }
    if let Some(name) = after("alt:") {
        return alternate(name);
    }
    match (version(what), alternate(what)) {
        (Ok(_), Ok(_)) => Err(CommandError::Failed(format!(
            "a Version and an Alternate are both called \"{what}\": say {} or {}",
            quote(&format!("version:{what}")),
            quote(&format!("alt:{what}"))
        ))),
        (Ok(x), _) | (_, Ok(x)) => Ok(x),
        _ => Err(CommandError::Failed(format!(
            "there's no Version or Alternate called \"{what}\" (or say now, for the song as it is)"
        ))),
    }
}

/// That side as a song. An Alternate is read from its file.
pub fn read(ws: &mut dyn Workspace, side: &Side) -> Result<ProjectSnapshot> {
    match side {
        Side::Now => Ok(ws.project().snapshot()),
        Side::Version(id) => match ws.bundle() {
            Some(b) => Ok(b.song_at(&b.open_alternate().id, id)?),
            None => Ok(ws.project().snapshot_at(id)?),
        },
        Side::Without(w) => {
            let s = w.of(&ws.project().snapshot());
            s.ok_or_else(|| CommandError::Failed("that plugin isn't there any more".into()))
        }
        // Looked at and let go: it isn't opened for this.
        Side::Alternate(id) => {
            let b = ws.bundle();
            let b = b.ok_or_else(|| CommandError::Failed("this song has no folder".into()))?;
            Ok(b.look_at(id, |p| Ok(p.snapshot()))?)
        }
        Side::Mark { alternate, version } => match ws.bundle() {
            Some(b) => Ok(b.song_at(alternate, version)?),
            None => Ok(ws.project().snapshot_at(version)?),
        },
    }
}

/// The Version `id` was made after: what its summary is compared with. All
/// of a song's Versions are asked, also those a list leaves out.
pub fn version_before<'a>(all: &'a [Version], id: &str) -> Option<&'a Version> {
    let at = all.iter().position(|v| v.id == id)?;
    all.get(at.checked_sub(1)?)
}

/// What's new in a Version since the one before it, or what's in the first.
/// Nothing of it is stored: a Version never changes, so neither does this,
/// and songs from before there were summaries have them too.
pub fn version_summary(before: Option<&ProjectSnapshot>, this: &ProjectSnapshot) -> String {
    match before {
        Some(b) => summary(b, this, &compare(b, this)),
        None => contents(this),
    }
}

/// The summaries of the last `most` of `these`, by Version. One that can't be
/// read has none.
pub(crate) fn version_summaries(
    p: &Project,
    these: &[Version],
    most: usize,
) -> HashMap<String, String> {
    let all = p.versions();
    let mut last: Option<(String, Option<ProjectSnapshot>)> = None;
    let mut out = HashMap::new();
    for v in &these[these.len().saturating_sub(most)..] {
        let before = version_before(&all, &v.id);
        let was = match (before, last.take()) {
            (Some(b), Some((id, s))) if id == b.id => s,
            (Some(b), _) => p.snapshot_at(&b.id).ok(),
            (None, _) => None,
        };
        let this = p.snapshot_at(&v.id).ok();
        // A first Version has nothing before it; one whose neighbour is
        // unreadable isn't a first one.
        if let Some(s) = this.as_ref().filter(|_| was.is_some() || before.is_none()) {
            out.insert(v.id.clone(), version_summary(was.as_ref(), s));
        }
        last = Some((v.id.clone(), this));
    }
    out
}

pub(crate) const SPECS: &[CommandSpec] = &[COMPARE];

const COMPARE: CommandSpec = CommandSpec {
    name: "compare",
    aliases: &["diff"],
    usage: "compare <version or alternate> [another, or now]",
    summary:
        "List what's different between two Versions or Alternates, or one and the song as it is.",
    positional: (1, 2),
    flags: &[],
    run: |ws, a, _| {
        let (from, from_name) = side(ws, a.at(0))?;
        let (to, to_name) = side(ws, a.get(1).unwrap_or("now"))?;
        let (x, y) = (read(ws, &from)?, read(ws, &to)?);
        let found = compare(&x, &y);
        let head = format!("from \"{from_name}\" to \"{to_name}\"");
        if found.is_empty() {
            return Ok(Outcome::said(format!("{head}: nothing is different")));
        }
        let groups = tell(&x, &y, &found);
        let total: usize = groups.iter().map(|g| g.lines.len()).sum();
        let mut said = format!("{head}: {}", summary(&x, &y, &found));
        let mut left = MOST_LINES;
        for g in &groups {
            if left == 0 {
                break;
            }
            said.push_str(&format!("\n{}", g.name));
            for l in g.lines.iter().take(left) {
                said.push_str(&format!("\n  {}", l.text));
            }
            left = left.saturating_sub(g.lines.len());
        }
        if total > MOST_LINES {
            said.push_str(&format!("\nand {} more", total - MOST_LINES));
        }
        Ok(Outcome::said(said))
    },
};
