//! Mending a damaged song and cleaning one up, by typing (alpha piece 3).
//! The window is a [`Sheet`]: what's wrong, and for each way to put it right
//! the line that does it, the same for a song that's open and one that can't
//! be opened ([`mend_closed`]).

use crate::registry::CommandSpec;
use crate::{find_command, quote, Args, CommandError, Outcome, Result, Workspace};
use bl_model::ProjectSnapshot;
pub use bl_project::clean::{self, Binned, Search, Spare, Spares};
use bl_project::mend::judge::{Does, Found};
pub use bl_project::mend::Planned;
use bl_project::mend::{self, step};
use bl_project::ProjectBundle;
use std::path::{Path, PathBuf};

fn failed(why: impl Into<String>) -> CommandError {
    CommandError::Failed(why.into())
}

fn folder(ws: &mut dyn Workspace) -> Result<&mut ProjectBundle> {
    ws.bundle_mut()
        .ok_or_else(|| failed("save the song to a folder first (File > Save)"))
}

// ------------------------------------------------------------ the window ----

/// Something that's wrong, and what can be done about it, the best first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub says: String,
    /// The song can't be opened before this is put right.
    pub stops: bool,
    pub fixes: Vec<Fix>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub label: String,
    pub tells: String,
    /// What it runs.
    pub line: String,
    /// It can look in a folder that's chosen, added to the line.
    pub looks: bool,
}

/// All that a window about a song's health shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sheet {
    pub root: PathBuf,
    pub rows: Vec<Row>,
    /// What the last repair was called, if it can be taken back, and what
    /// was taken back last.
    pub undo: Option<String>,
    pub redo: Option<String>,
    /// What the repairs' originals take on the disk.
    pub originals: u64,
    pub bin: Vec<Binned>,
}

fn line_of(d: &Does, s: Option<&ProjectSnapshot>) -> String {
    let with = |name: &str, what: &str| format!("{name} {}", quote(what));
    match d {
        Does::Take(id) => with("mend.take", id),
        Does::Drop(id) => with("mend.drop", id),
        Does::Open(id) => with("mend.open", id),
        Does::Afresh => "mend.afresh".into(),
        Does::List => "mend.sounds".into(),
        Does::Find(None) => "mend.find".into(),
        Does::Find(Some(p)) => with("mend.find", &p.to_string_lossy()),
        Does::Keep(id) => with("mend.keep", id),
        Does::Without(id) => with("mend.without", id),
        Does::Together(path) => with("mend.together", path),
        Does::Beside(path) => with("mend.beside", path),
        Does::Bypass(on, slot) => {
            let named = |id| s.map_or(String::new(), |s| crate::lookup::path_of(s, id));
            let track = on.map_or("master".to_owned(), named);
            match slot {
                Some(k) => format!("insert.bypass {} {} on", quote(&track), k + 1),
                None => format!("instrument.bypass {} on", quote(&track)),
            }
        }
    }
}

fn rows(found: &Found, s: Option<&ProjectSnapshot>, now_ms: i64) -> Vec<Row> {
    let all = found.troubles(now_ms).into_iter();
    all.map(|t| Row {
        says: t.says,
        stops: t.stops,
        // A plugin is left out in the song that's open.
        fixes: (t.fixes.into_iter())
            .filter(|f| s.is_some() || !matches!(f.does, Does::Bypass(..)))
            .map(|f| Fix {
                looks: matches!(f.does, Does::Find(_)),
                line: line_of(&f.does, s),
                label: f.label,
                tells: f.tells,
            })
            .collect(),
    })
    .collect()
}

fn sheet_of(root: &Path, rows: Vec<Row>) -> Sheet {
    let made = step::made(root);
    let after = made.iter().rposition(|m| m.done).map_or(0, |i| i + 1);
    let repairs = made.iter().filter(|m| !m.clean);
    Sheet {
        root: root.to_owned(),
        rows,
        undo: made.iter().rev().find(|m| m.done).map(|m| m.says.clone()),
        redo: made.get(after).map(|m| m.says.clone()),
        originals: repairs.map(|m| step::holds(root, m.number)).sum(),
        bin: clean::bin(root),
    }
}

/// How the song that's open is, at a glance: no sound is read.
pub fn sheet(b: &ProjectBundle, now_ms: i64) -> Sheet {
    let song = b.project().snapshot();
    sheet_of(b.root(), rows(&b.glance(), Some(&song), now_ms))
}

/// How a song in a folder is, without opening it, on any thread. With `read`,
/// every sound is read to its end, for as long as `go_on` says so.
pub fn sheet_at(
    root: &Path,
    read: bool,
    now_ms: i64,
    go_on: &dyn Fn() -> bool,
) -> std::result::Result<Option<Sheet>, String> {
    let found = mend::look_while(root, read, go_on).map_err(|e| e.to_string())?;
    let Some(found) = found else { return Ok(None) };
    Ok(Some(sheet_of(root, rows(&found, None, now_ms))))
}

/// The same with every sound read, for a song that may be open: `song` is
/// how it is now, by which its plugins are named.
pub fn sheet_read(
    root: &Path,
    song: Option<&ProjectSnapshot>,
    now_ms: i64,
    go_on: &dyn Fn() -> bool,
) -> std::result::Result<Option<Sheet>, String> {
    let found = mend::look_while(root, true, go_on).map_err(|e| e.to_string())?;
    let Some(found) = found else { return Ok(None) };
    Ok(Some(sheet_of(root, rows(&found, song, now_ms))))
}

// ----------------------------------------------------------- the commands ----

/// What a line of these mends.
fn does_of(name: &str, a: &Args) -> Option<Does> {
    let what = || a.at(0).to_owned();
    Some(match name {
        "mend.take" => Does::Take(what()),
        "mend.drop" => Does::Drop(what()),
        "mend.open" => Does::Open(what()),
        "mend.afresh" => Does::Afresh,
        "mend.sounds" => Does::List,
        "mend.find" => Does::Find(a.get(0).map(PathBuf::from)),
        "mend.keep" => Does::Keep(what()),
        "mend.without" => Does::Without(what()),
        "mend.together" => Does::Together(what()),
        "mend.beside" => Does::Beside(what()),
        _ => return None,
    })
}

/// Run one of these for a song that isn't open.
pub fn mend_closed(root: &Path, line: &str, now_ms: i64) -> Result<String> {
    let words = crate::syntax::words(line)?;
    let name = words.first().map_or("", |w| w.text.as_str());
    let spec = find_command(name).ok_or_else(|| CommandError::Unknown(name.into()))?;
    let a = Args::parse(spec, &words[1..])?;
    let done = match spec.name {
        "mend.undo" => mend::unmend(root, false).map(|m| took_back(&m.says)),
        "mend.redo" => mend::unmend(root, true).map(|m| m.says),
        name => match does_of(name, &a) {
            Some(does) => mend::mend(root, &does, now_ms),
            None => return Err(failed("open the song first")),
        },
    };
    done.map_err(Into::into)
}

/// Whether a command changes files under the song that's open: not while a
/// recording is on its way into them, and the engine reads them again after.
pub fn changes_files(name: &str) -> bool {
    (name.starts_with("mend.") && !matches!(name, "mend.forget" | "mend.window"))
        || matches!(name, "clean.up" | "bin.back")
}

/// The same for a line.
pub fn line_changes_files(line: &str) -> bool {
    let words = crate::syntax::words(line).unwrap_or_default();
    let spec = words.first().and_then(|w| find_command(&w.text));
    spec.is_some_and(|c| changes_files(c.name))
}

/// Whether a line looks through folders, which can take a while: a window does
/// it ahead with [`work_out`], and runs the line then.
pub fn searches(line: &str) -> bool {
    let words = crate::syntax::words(line).unwrap_or_default();
    words.first().is_some_and(|w| w.text == "mend.find")
}

/// Look for what a line asks for, on any thread. Changes nothing.
pub fn work_out(
    root: &Path,
    line: &str,
    now_ms: i64,
) -> std::result::Result<mend::Planned, String> {
    let words = crate::syntax::words(line).map_err(|e| e.to_string())?;
    let place = words.get(1).map(|w| PathBuf::from(&w.text));
    mend::work_out(root, &Does::Find(place), now_ms).map_err(|e| e.to_string())
}

/// Do the best there is for everything that keeps a song from opening.
pub fn mend_to_open(root: &Path, now_ms: i64) -> std::result::Result<Vec<String>, String> {
    mend::mend_to_open(root, now_ms).map_err(|e| e.to_string())
}

fn took_back(says: &str) -> String {
    format!("Taken back: {says}")
}

fn run_fix(ws: &mut dyn Workspace, name: &str, a: &Args, now_ms: i64) -> Result<Outcome> {
    let does = does_of(name, a).ok_or_else(|| failed("that mends nothing"))?;
    if matches!(does, Does::Open(_) | Does::Afresh) {
        return Err(failed("that's for a song that can't be opened"));
    }
    Ok(Outcome::changed(folder(ws)?.mend(&does, now_ms)?))
}

/// "1.2 GB".
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..=999 => format!("{bytes} bytes"),
        1_000..=999_999 => format!("{:.0} kB", b / 1e3),
        1_000_000..=999_999_999 => format!("{:.0} MB", b / 1e6),
        _ => format!("{:.1} GB", b / 1e9),
    }
}

fn sounds(n: usize) -> String {
    match n {
        1 => "1 sound".into(),
        n => format!("{n} sounds"),
    }
}

fn some(of: &[Spare]) -> String {
    let mut out = String::new();
    for s in of.iter().take(20) {
        let versions = match &s.versions[..] {
            [] => String::new(),
            all => format!(" ({})", all.join(", ")),
        };
        out += &format!("\n  {} {}{versions}", s.path, size(s.bytes));
    }
    if of.len() > 20 {
        out += &format!("\n  and {} more", of.len() - 20);
    }
    out
}

/// What Clean up found, in words.
fn told(s: &Spares) -> String {
    let mut out = match s.unused.len() {
        0 => "every sound is used".into(),
        n => format!(
            "{} nothing uses, {} (`clean.up` moves them to the bin):{}",
            sounds(n),
            size(Spares::bytes(&s.unused)),
            some(&s.unused)
        ),
    };
    if !s.only_versions.is_empty() {
        out += &format!(
            "\n{} only older Versions use, {}; they stay:{}",
            sounds(s.only_versions.len()),
            size(Spares::bytes(&s.only_versions)),
            some(&s.only_versions)
        );
    }
    out
}

macro_rules! mends {
    ($name:literal, $usage:literal, $at:expr, $summary:literal) => {
        CommandSpec {
            name: $name,
            aliases: &[],
            usage: $usage,
            summary: $summary,
            positional: $at,
            flags: &[],
            run: |ws, a, ctx| run_fix(ws, $name, a, ctx.now_ms),
        }
    };
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "mend",
        aliases: &["mend.list"],
        usage: "mend [--read]",
        summary: "What's wrong with the song's folder, and what mends it; with --read, every sound is read to its end.",
        positional: (0, 0),
        flags: &[("read", false)],
        run: |ws, a, ctx| {
            let b = folder(ws)?;
            let song = b.project().snapshot();
            let found = match a.has("read") {
                true => b.examine(),
                false => b.glance(),
            };
            let rows = rows(&found, Some(&song), ctx.now_ms);
            if rows.is_empty() {
                return Ok(Outcome::said("nothing's wrong"));
            }
            let mut out = Vec::new();
            for r in &rows {
                out.push(r.says.clone());
                out.extend(r.fixes.iter().map(|f| format!("  {}: {}", f.label, f.line)));
            }
            Ok(Outcome::said(out.join("\n")))
        },
    },
    mends!("mend.take", "mend.take <id>", (1, 1), "Take a damaged song or Alternate from the best copy there is of it."),
    mends!("mend.drop", "mend.drop <id>", (1, 1), "Go on without a damaged Alternate; its file is kept."),
    mends!("mend.open", "mend.open <id>", (1, 1), "Open a song that's closed as another of its Alternates."),
    mends!("mend.afresh", "mend.afresh", (0, 0), "Start a song again from its sounds, when nothing else is left of it."),
    mends!("mend.sounds", "mend.sounds", (0, 0), "Make the list of the song's sounds again from their files."),
    mends!("mend.find", "mend.find [folder]", (0, 1), "Find the sounds that are missing or changed, by what's in them: here, in the songs beside this one, and in a folder."),
    mends!("mend.keep", "mend.keep <sound>", (1, 1), "Use a sound that changed or was cut off as it is."),
    mends!("mend.without", "mend.without <sound>", (1, 1), "Go on without a missing sound: it's silent, and not asked about again."),
    mends!("mend.together", "mend.together <file>", (1, 1), "Put a second copy of the song together with it."),
    mends!("mend.beside", "mend.beside <file>", (1, 1), "Keep a second copy of the song as an Alternate, to compare."),
    CommandSpec {
        name: "mend.undo",
        aliases: &[],
        usage: "mend.undo",
        summary: "Take the last repair (or clean-up) back.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| Ok(Outcome::changed(took_back(&folder(ws)?.unmend(false)?.says))),
    },
    CommandSpec {
        name: "mend.redo",
        aliases: &[],
        usage: "mend.redo",
        summary: "Make the repair again that was taken back last.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| Ok(Outcome::changed(folder(ws)?.unmend(true)?.says)),
    },
    CommandSpec {
        name: "mend.forget",
        aliases: &[],
        usage: "mend.forget",
        summary: "Let go of the files that repairs replaced, for good.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let free = step::forget(folder(ws)?.root())?;
            Ok(Outcome::said(format!("{} came free", size(free))))
        },
    },
    CommandSpec {
        name: "clean",
        aliases: &["clean.list"],
        usage: "clean",
        summary: "The sounds in the song's folder that nothing uses, and those only older Versions do.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| Ok(Outcome::said(told(&folder(ws)?.spares()?))),
    },
    CommandSpec {
        name: "clean.up",
        aliases: &[],
        usage: "clean.up",
        summary: "Move the sounds that nothing uses into the song's bin, for 30 days.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, ctx| {
            let gone = folder(ws)?.clean_up(ctx.now_ms)?;
            if gone.is_empty() {
                return Ok(Outcome::said("every sound is used"));
            }
            Ok(Outcome::changed(format!(
                "{} in the bin, {}; they're kept for {} days",
                sounds(gone.len()),
                size(Spares::bytes(&gone)),
                clean::KEPT_DAYS
            )))
        },
    },
    CommandSpec {
        name: "bin",
        aliases: &["bin.list"],
        usage: "bin",
        summary: "What's in the song's bin.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, ctx| {
            let all = clean::bin(folder(ws)?.root());
            let one = |b: &Binned| {
                let days = (b.until_ms.saturating_sub(ctx.now_ms) / 86_400_000).max(0);
                let what = sounds(b.paths.len());
                format!("{}: {what}, {}, kept for {days} more days", b.number, size(b.bytes))
            };
            Ok(Outcome::said(match all.len() {
                0 => "the bin is empty".into(),
                _ => all.iter().map(one).collect::<Vec<_>>().join("\n"),
            }))
        },
    },
    CommandSpec {
        name: "bin.back",
        aliases: &[],
        usage: "bin.back <number>",
        summary: "Put what a clean-up moved to the bin back into the song.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let number = a.at(0).trim().parse();
            let number = number.map_err(|_| a.wrong("which one? `bin` lists them by number"))?;
            let n = folder(ws)?.put_back(number)?;
            Ok(Outcome::changed(format!("{} back in the song", sounds(n))))
        },
    },
    CommandSpec {
        name: "bin.empty",
        aliases: &[],
        usage: "bin.empty",
        summary: "Let go of everything in the song's bin, for good.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let free = clean::empty_bin(folder(ws)?.root())?;
            Ok(Outcome::said(format!("{} came free", size(free))))
        },
    },
];
