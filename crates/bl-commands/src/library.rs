//! The sound library: folders of loops and samples, searched and starred.
//!
//! [`SoundLibrary`] is a port: this crate says what a library does, and
//! `bl-library` (SQLite) does it. Nothing here changes the song, so none of
//! these commands reach the command log or the undo history.

use crate::registry::CommandSpec;
use crate::time::format_position;
use crate::{Args, CommandError, Outcome, Result, Workspace};
use bl_loops::{Facts, Follow, LoopKey, Song};
use bl_model::Key;

/// Most sounds one search hands back at a time.
pub const MAX_PAGE: usize = 1_000;

/// What to look for. Every part narrows the search; the default finds
/// everything.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundQuery {
    /// Words that must all appear in the name, folder or tags.
    pub text: String,
    /// Only loops (`Some(true)`) or only one-shots (`Some(false)`).
    pub loops: Option<bool>,
    /// Only sounds that sit near this song's tempo and key.
    pub fits: Option<Song>,
    pub favourites: bool,
    /// Only below this folder.
    pub folder: Option<String>,
    /// Slowest and fastest tempo, BPM.
    pub tempo: Option<(f64, f64)>,
    pub key: Option<LoopKey>,
    /// Where the page starts, and how long it is (at most [`MAX_PAGE`]).
    pub offset: usize,
    pub limit: usize,
}

/// One sound in the library.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    /// The whole path: what `audio.import` and the preview take.
    pub path: String,
    pub name: String,
    /// Where it is inside its library folder ("Drums/Kicks").
    pub place: String,
    pub seconds: Option<f64>,
    pub facts: Facts,
    pub favourite: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundPage {
    /// How many match in all.
    pub total: usize,
    pub sounds: Vec<Sound>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryFolder {
    pub path: String,
    pub sounds: usize,
    /// Not there now (a drive that isn't plugged in). Its sounds stay listed.
    pub missing: bool,
    /// Found by Backline (Apple's loops on a Mac), not added by you.
    pub found: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryState {
    pub folders: Vec<LibraryFolder>,
    pub sounds: usize,
    /// Files still to listen to for their tempo and key.
    pub to_hear: usize,
    /// Looking through folders now.
    pub scanning: bool,
    /// Goes up whenever a search might give something new.
    pub revision: u64,
    /// Something worth telling the user once (a file set aside).
    pub notice: Option<String>,
}

/// What the browser needs from a library. Errors are sentences.
pub trait SoundLibrary {
    fn state(&self) -> LibraryState;
    /// Add a folder and start looking through it. Gives its full path.
    fn add_folder(&mut self, path: &str) -> std::result::Result<String, String>;
    /// Forget a folder. The files stay where they are.
    fn remove_folder(&mut self, path: &str) -> std::result::Result<String, String>;
    /// Look through every folder again.
    fn rescan(&mut self) -> std::result::Result<(), String>;
    fn search(&self, q: &SoundQuery) -> std::result::Result<SoundPage, String>;
    /// One sound by its whole path, if the library has it.
    fn sound(&self, path: &str) -> std::result::Result<Option<Sound>, String>;
    /// Star a sound (`Some(true)`), unstar it, or flip. Gives what it is now.
    fn favourite(&mut self, path: &str, on: Option<bool>) -> std::result::Result<bool, String>;
}

/// A library command: it answers, or changes the library, but never the song.
pub fn is_library_command(line: &str) -> bool {
    crate::tokenize(line)
        .ok()
        .and_then(|w| crate::find_command(w.first()?))
        .is_some_and(|c| SPECS.iter().any(|s| s.name == c.name))
}

fn library(ws: &mut dyn Workspace) -> Result<&mut dyn SoundLibrary> {
    ws.library()
        .ok_or_else(|| CommandError::Failed("there's no sound library here".into()))
}

/// "2 bars, 100 BPM, A minor": what a sound is, in words.
pub fn describe(s: &Sound) -> String {
    let f = &s.facts;
    let mut parts = Vec::new();
    if let Some(sec) = s.seconds {
        parts.push(format!("{sec:.1} s"));
    }
    if f.one_shot == Some(true) {
        parts.push("one-shot".into());
    }
    if let Some(t) = f.tempo {
        let t = (t * 10.0).round() / 10.0;
        parts.push(format!("{t} BPM"));
    }
    if let Some(k) = f.key {
        parts.push(k.to_string());
    }
    if f.drums {
        parts.push("drums".into());
    }
    parts.join(" · ")
}

fn query(a: &Args, song: Song) -> Result<SoundQuery> {
    let words: Vec<&str> = (0..a.count()).map(|i| a.at(i)).collect();
    if a.has("loops") && a.has("oneshots") {
        return Err(a.wrong("a sound is a loop or a one-shot: choose one"));
    }
    let tempo = match a.flag("tempo") {
        None => None,
        Some(t) => Some(tempo_range(t).ok_or_else(|| {
            a.wrong(format!(
                "--tempo is a tempo or a range like 90-110, not \"{t}\""
            ))
        })?),
    };
    let key = match a.flag("key") {
        None => None,
        Some(k) => {
            let k: Key = k.parse().map_err(|e| a.wrong(format!("{e}")))?;
            Some(LoopKey::new(k.tonic, Some(k.minor)))
        }
    };
    let limit = match a.flag("limit") {
        None => 50,
        Some(n) => n
            .parse()
            .ok()
            .filter(|n| (1..=MAX_PAGE).contains(n))
            .ok_or_else(|| a.wrong(format!("--limit is 1 to {MAX_PAGE}, not \"{n}\"")))?,
    };
    Ok(SoundQuery {
        text: words.join(" "),
        loops: match (a.has("loops"), a.has("oneshots")) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        },
        fits: a.has("fits").then_some(song),
        favourites: a.has("favourites"),
        folder: a.flag("folder").map(str::to_owned),
        tempo,
        key,
        offset: 0,
        limit,
    })
}

/// "100" is within 1 BPM of it; "90-110" is the range.
fn tempo_range(s: &str) -> Option<(f64, f64)> {
    let ok = |v: &str| crate::args::parse_number(v).filter(|t| *t > 0.0);
    match s.split_once('-') {
        None => ok(s).map(|t| (t - 1.0, t + 1.0)),
        Some((a, b)) => {
            let (a, b) = (ok(a)?, ok(b)?);
            Some((a.min(b), a.max(b)))
        }
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "library",
        aliases: &["library.folders"],
        usage: "library",
        summary: "List the folders in the sound library and how far it has got through them.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let s = library(ws)?.state();
            if s.folders.is_empty() {
                return Ok(Outcome::said(
                    "no folders in the library yet: add one with library.add <folder>",
                ));
            }
            let mut lines: Vec<String> = s
                .folders
                .iter()
                .map(|f| {
                    let mut l = format!("{} · {} sounds", f.path, f.sounds);
                    if f.found {
                        l += " · found by Backline";
                    }
                    if f.missing {
                        l += " · not there now";
                    }
                    l
                })
                .collect();
            if s.scanning {
                lines.push("still looking through the folders".into());
            }
            if s.to_hear > 0 {
                lines.push(format!("{} files still to listen to", s.to_hear));
            }
            if let Some(n) = s.notice {
                lines.push(n);
            }
            Ok(Outcome::said(lines.join("\n")))
        },
    },
    CommandSpec {
        name: "library.add",
        aliases: &[],
        usage: "library.add <folder>",
        summary: "Add a folder of loops and samples to the library. The files stay where they are.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let path = library(ws)?
                .add_folder(a.at(0))
                .map_err(CommandError::Failed)?;
            Ok(Outcome::said(format!("added {path} to the library")))
        },
    },
    CommandSpec {
        name: "library.remove",
        aliases: &[],
        usage: "library.remove <folder>",
        summary: "Take a folder out of the library. Its files aren't touched.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let path = library(ws)?
                .remove_folder(a.at(0))
                .map_err(CommandError::Failed)?;
            Ok(Outcome::said(format!("took {path} out of the library")))
        },
    },
    CommandSpec {
        name: "library.scan",
        aliases: &[],
        usage: "library.scan",
        summary: "Look through the library's folders again for new, changed and deleted files.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            library(ws)?.rescan().map_err(CommandError::Failed)?;
            Ok(Outcome::said("looking through the library's folders"))
        },
    },
    CommandSpec {
        name: "library.search",
        aliases: &["find"],
        usage: "library.search [words...] [--loops | --oneshots] [--fits] [--favourites] [--tempo <90-110>] [--key <Am>] [--folder <folder>] [--limit <n>]",
        summary: "Find sounds by name, folder or tag. --fits keeps those near the song's tempo and key, and every result says how far it moves to fit.",
        positional: (0, 12),
        flags: &[
            ("loops", false),
            ("oneshots", false),
            ("fits", false),
            ("favourites", false),
            ("tempo", true),
            ("key", true),
            ("folder", true),
            ("limit", true),
        ],
        run: |ws, a, _| {
            let song = crate::media::song_for_loops(&ws.project().snapshot(), 0);
            let q = query(a, song)?;
            let page = library(ws)?.search(&q).map_err(CommandError::Failed)?;
            if page.total == 0 {
                return Ok(Outcome::said("nothing in the library matches"));
            }
            let mut lines = vec![format!(
                "{} sound{}{}",
                page.total,
                if page.total == 1 { "" } else { "s" },
                if page.sounds.len() < page.total {
                    format!(", the first {}", page.sounds.len())
                } else {
                    String::new()
                }
            )];
            for s in &page.sounds {
                let fit = bl_loops::fit(&s.facts, &song, Follow::default());
                let star = if s.favourite { "★ " } else { "" };
                let fit = if fit.is_none() {
                    String::new()
                } else {
                    format!(" · plays at {fit}")
                };
                lines.push(format!("{star}{} · {}{fit}\n  {}", s.name, describe(s), s.path));
            }
            Ok(Outcome::said(lines.join("\n")))
        },
    },
    CommandSpec {
        name: "library.favourite",
        aliases: &["library.favorite"],
        usage: "library.favourite <file> [on | off]",
        summary: "Star a sound so it's quick to find again, or unstar it.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let on = match a.get(1) {
                None => None,
                Some(w) if w.eq_ignore_ascii_case("on") => Some(true),
                Some(w) if w.eq_ignore_ascii_case("off") => Some(false),
                Some(w) => return Err(a.wrong(format!("on or off, not \"{w}\""))),
            };
            let now = library(ws)?
                .favourite(a.at(0), on)
                .map_err(CommandError::Failed)?;
            Ok(Outcome::said(if now {
                "a favourite now"
            } else {
                "no longer a favourite"
            }))
        },
    },
];

/// How long a sound lasts, the way the ruler writes it.
pub fn length_text(seconds: f64) -> String {
    format_position((seconds.clamp(0.0, 360_000.0) * 1_000.0) as i64, 1_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_commands_are_known_from_ones_that_change_the_song() {
        assert!(is_library_command("library.favourite x"));
        assert!(is_library_command("find kick"));
        for l in ["", "\"", "track.add audio library", "nothing"] {
            assert!(!is_library_command(l), "{l}");
        }
    }

    #[test]
    fn a_tempo_is_a_number_or_a_range_either_way_round() {
        assert_eq!(tempo_range("100"), Some((99.0, 101.0)));
        assert_eq!(tempo_range("110-90"), Some((90.0, 110.0)));
        for bad in ["", "-", "90-", "fast", "-5", "0", "nan", "90-inf"] {
            assert_eq!(tempo_range(bad), None, "{bad}");
        }
    }
}
