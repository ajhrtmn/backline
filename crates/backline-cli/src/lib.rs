//! The `backline` command line (ADR-0004): everything the app can do to a
//! song, from a terminal or a script, plus a project health check.
//!
//! ```text
//! backline new "My Song.backline"
//! backline run "My Song.backline" track.add audio "Lead Vox"
//! backline script "My Song.backline" mix.txt
//! backline doctor "My Song.backline"
//! ```
//!
//! It all lives in [`main_with`], which takes its input, output and clock as
//! arguments so tests can drive it without starting a process.

mod doctor;
mod render;

use bl_commands::{quote, CommandLog, Context};
use bl_project::{ProjectBundle, ProjectError};
use std::io::{Read, Write};
use std::path::Path;

/// Exit codes.
pub const OK: i32 = 0;
/// A command failed, or `doctor` found problems.
pub const FAILED: i32 = 1;
/// The command line itself was wrong.
pub const USAGE: i32 = 2;

const USAGE_TEXT: &str = "\
backline: work on a Backline song from the command line

  backline new <folder> [--title <title>]     make a new project folder
  backline info <project>                     what's in a song
  backline run <project> <command...>         run one command and save
  backline script <project> <file | ->        run a file of commands and save
  backline doctor <project>                   check a project and its files, and
                                              say what mends what's wrong
         [--fix | --undo | <a line it said>]  mend it, or take that back
  backline render <project> <file.wav>        its mix by our own engine, which
                                              is new: for trying it out
  backline help [command]                     the song commands, or one of them
  backline --version

Add --stream-safe (or set BACKLINE_STREAM_SAFE=1) to hide paths, names
and emails in everything printed, for live streams.

Song commands are the same ones the app uses (see `backline help`).
`run` and `script` refuse a song that's open in Backline, or that has
unrecovered work from a crash, unless you add --force.
A script stops at its first error and then saves nothing.
`render` leaves a file that's there alone, unless you add --replace.";

/// The CLI's own options. Anything after `run <project> <command>` belongs to
/// the song command instead (so `--in Drums` reaches `track.add`).
const OPTIONS: &[&str] = &[
    "--version",
    "--force",
    "--replace",
    "--clear-cache",
    "--fix",
    "--undo",
    "--stream-safe",
    "--title",
];

/// Run the CLI with `args` (not including the program name). Returns the
/// exit code. With `--stream-safe` (or `BACKLINE_STREAM_SAFE=1`), everything
/// printed has paths, names and emails hidden (plan §2i).
pub fn main_with(
    args: &[String],
    stdin: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    now_ms: i64,
) -> i32 {
    if args.iter().any(|a| a == "--stream-safe") {
        bl_privacy::set_stream_safe(true);
    }
    if !bl_privacy::stream_safe() {
        return main_unfiltered(args, stdin, out, err, now_ms);
    }
    let (mut o, mut e) = (Vec::new(), Vec::new());
    let code = main_unfiltered(args, stdin, &mut o, &mut e, now_ms);
    let _ = out.write_all(bl_privacy::redact(&String::from_utf8_lossy(&o)).as_bytes());
    let _ = err.write_all(bl_privacy::redact(&String::from_utf8_lossy(&e)).as_bytes());
    code
}

struct Parsed<'a> {
    words: Vec<&'a str>,
    flags: Vec<&'a String>,
    title: Option<String>,
}

fn parse(args: &[String]) -> Result<Parsed<'_>, String> {
    let mut p = Parsed {
        words: Vec::new(),
        flags: Vec::new(),
        title: None,
    };
    let mut it = args.iter();
    let mut passthrough = false;
    while let Some(a) = it.next() {
        if passthrough {
            p.words.push(a);
        } else if a == "--title" {
            p.title = Some(it.next().ok_or("--title needs a title")?.clone());
        } else if a.starts_with("--") && a.len() > 2 {
            if !OPTIONS.contains(&a.as_str()) {
                return Err(format!("backline has no {a} option"));
            }
            p.flags.push(a);
        } else {
            p.words.push(a);
            // `run <project> <command ...>`: the rest is the command's.
            passthrough = p.words.len() >= 3 && p.words[0] == "run";
        }
    }
    Ok(p)
}

fn main_unfiltered(
    args: &[String],
    stdin: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    now_ms: i64,
) -> i32 {
    let ctx = Context { now_ms };
    let Parsed {
        words,
        flags,
        title,
    } = match parse(args) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(err, "error: {e}\n\n{USAGE_TEXT}");
            return USAGE;
        }
    };
    let has = |f: &str| flags.iter().any(|a| a.as_str() == f);

    let result: Result<i32, String> = match words.as_slice() {
        [] if has("--version") => {
            let _ = writeln!(out, "backline {}", env!("CARGO_PKG_VERSION"));
            Ok(OK)
        }
        [] | ["help"] => {
            let _ = writeln!(
                out,
                "{USAGE_TEXT}\n\n{}",
                bl_commands::help_text(None).unwrap_or_default()
            );
            Ok(OK)
        }
        ["help", name] => match bl_commands::help_text(Some(name)) {
            Some(h) => {
                let _ = writeln!(out, "{h}");
                Ok(OK)
            }
            None => Err(format!("there's no command called \"{name}\"")),
        },
        ["new", folder] => new_project(folder, title, out),
        ["info", project] => with_project(project, false, &flags, out, |b, out| {
            run_line(b, "info", &ctx, out).map(|_| false)
        }),
        ["run", project, command @ ..] if !command.is_empty() => {
            // Re-quote each word so names with spaces survive the shell.
            let line = command
                .iter()
                // The shell took the quotes: what looks like an option is one.
                .map(
                    |w| match w.starts_with("--") && !w.contains(char::is_whitespace) {
                        true => w.to_string(),
                        false => quote(w),
                    },
                )
                .collect::<Vec<_>>()
                .join(" ");
            with_project(project, true, &flags, out, |b, out| {
                run_line(b, &line, &ctx, out)
            })
        }
        ["script", project, file] => {
            let text = if *file == "-" {
                let mut s = String::new();
                stdin.read_to_string(&mut s).map(|_| s)
            } else {
                std::fs::read_to_string(file)
            };
            match text {
                Err(e) => Err(format!("can't read {file}: {e}")),
                Ok(text) => with_project(project, true, &flags, out, |b, out| {
                    run_script(b, &text, &ctx, out)
                }),
            }
        }
        ["render", project, file] => with_project(project, false, &flags, out, |b, out| {
            render::to_file(b, Path::new(file), has("--replace"), out).map(|_| false)
        }),
        ["doctor", project, line @ ..] => {
            let root = Path::new(project);
            let line = line.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ");
            let line = if has("--undo") { "mend.undo" } else { &line };
            let mended = match line {
                "" if has("--fix") => doctor::fix(root, now_ms, out),
                "" => Ok(()),
                line => match bl_commands::mend::mend_closed(root, line, now_ms) {
                    Ok(said) => writeln!(out, "done {said}").map_err(|e| e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
            };
            mended.map(|()| doctor::check(root, has("--clear-cache"), now_ms, out))
        }
        _ => {
            let _ = writeln!(err, "{USAGE_TEXT}");
            return USAGE;
        }
    };
    match result {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            FAILED
        }
    }
}

fn new_project(folder: &str, title: Option<String>, out: &mut dyn Write) -> Result<i32, String> {
    let path = Path::new(folder);
    let title = title.unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_string()
    });
    let b = ProjectBundle::create(path, &title, None).map_err(|e| e.to_string())?;
    b.close().map_err(|e| e.to_string())?;
    let _ = writeln!(
        out,
        "made \"{title}\" in {}",
        bl_privacy::display_path(path)
    );
    Ok(OK)
}

/// Open the project, hand it to `work`, save if it changed anything, and
/// close. `work` returns whether to save. A project that's open elsewhere is
/// refused; one with unrecovered crash work is refused unless `--force`.
fn with_project(
    project: &str,
    writes: bool,
    flags: &[&String],
    out: &mut dyn Write,
    work: impl FnOnce(&mut ProjectBundle, &mut dyn Write) -> Result<bool, String>,
) -> Result<i32, String> {
    let force = flags.iter().any(|f| f.as_str() == "--force");
    let (mut b, report) = ProjectBundle::open(project, None).map_err(|e| match e {
        ProjectError::AlreadyOpen(_) => {
            format!("{project} is open in Backline right now; close it there first")
        }
        other => other.to_string(),
    })?;
    if writes && !force {
        if let Some(a) = &report.newer_autosave {
            b.abandon(); // leave everything as found
            return Err(format!(
                "{project} has work from a session that didn't close cleanly ({}). \
                 Open it in Backline to recover it, or add --force to go ahead without it.",
                bl_privacy::display_path(a)
            ));
        }
    }
    let unclean = report.previous_session_unclean;
    let result = work(&mut b, out);
    match result {
        Ok(true) => {
            b.save().map_err(|e| format!("couldn't save: {e}"))?;
            b.release();
            Ok(OK)
        }
        Ok(false) => {
            // Nothing changed: leave a crash marker for the app to see.
            if unclean {
                b.abandon();
            } else {
                b.release();
            }
            Ok(OK)
        }
        Err(e) => {
            if unclean {
                b.abandon();
            } else {
                b.release();
            }
            Err(e)
        }
    }
}

fn run_line(
    b: &mut ProjectBundle,
    line: &str,
    ctx: &Context,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let o = bl_commands::run(b, line, ctx).map_err(|e| e.to_string())?;
    if !o.message.is_empty() {
        let _ = writeln!(out, "{}", o.message);
    }
    Ok(o.changed)
}

fn run_script(
    b: &mut ProjectBundle,
    text: &str,
    ctx: &Context,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let mut log = CommandLog::default();
    for (i, line) in text.lines().enumerate() {
        match log.run(b, line, ctx) {
            Ok(o) if !o.message.is_empty() => {
                let _ = writeln!(out, "{}", o.message);
            }
            Ok(_) => {}
            Err(e) => {
                return Err(format!(
                    "line {}: {e}\n(nothing was saved; {} earlier changes were dropped)",
                    i + 1,
                    log.lines().len()
                ))
            }
        }
    }
    let _ = writeln!(out, "{} changes saved", log.lines().len());
    Ok(!log.lines().is_empty())
}
