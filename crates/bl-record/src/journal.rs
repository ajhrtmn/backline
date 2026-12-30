//! What a recording's files are, written beside them as it goes: one JSON
//! object a line, so whatever a crash leaves can be read up to its last
//! whole line. Reading one trusts nothing in it.

use crate::passes::{passes, Mark, Punch};
use crate::{held, listener, wav, Held, Recording, Taken};
use bl_assets::bwf::{write_bext, BextInfo};
use bl_assets::flaws::{self, Flaw};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

const ENDING: &str = "recording";
/// 1: every file had all of the input's channels. 2: each has its own.
pub(crate) const VERSION: u32 = 2;
/// More lines than any recording writes: a cycle going round a hundred
/// times a second for hours.
const MOST_LINES: usize = 4_000_000;
const MOST_FILES: usize = 1_024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Head {
    pub version: u32,
    pub rate: u32,
    pub channels: u16,
    pub latency: i64,
    pub date: String,
    pub time: String,
    #[serde(default)]
    pub note: String,
    pub files: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub node: String,
    pub name: String,
    /// Its file's name, in the journal's own folder.
    pub file: String,
    /// 0 in version 1: as many as the input.
    #[serde(default)]
    pub channels: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Line {
    Recording(Head),
    /// The first frame heard that's in the files.
    First(i64),
    Mark(Mark),
    /// Frames that were lost.
    Lost(u64),
    /// Something missing, in frames heard.
    Flaw(Flaw),
    /// All punches so far.
    Punches(Vec<Punch>),
}

/// Everything a recording's thread and its owner know about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Story {
    /// Frames heard before the files begin.
    pub first: Option<i64>,
    pub marks: Vec<Mark>,
    pub punches: Vec<Punch>,
    pub lost: u64,
    /// Where something is missing, in frames heard.
    pub flaws: Vec<Flaw>,
}

impl Story {
    pub fn missing(&mut self, f: Flaw, rate: u32) {
        flaws::add(&mut self.flaws, f, i64::from(rate / 20));
    }

    /// These, and what's missing, in the frames of a file that has so many.
    pub fn flaws(&self, heard: &[Flaw], frames: u64) -> Vec<Flaw> {
        let first = self.first.unwrap_or(0);
        let end = i64::try_from(frames).unwrap_or(i64::MAX);
        let place = |f: &Flaw| {
            let from = f.from.saturating_sub(first).max(0);
            let to = f.end().saturating_sub(first).min(end);
            Flaw {
                what: f.what,
                from,
                frames: to.saturating_sub(from),
            }
        };
        flaws::sane(self.flaws.iter().chain(heard).map(place).collect())
    }

    /// The takes, in frames of the files. `end`: frames heard until Stop.
    pub fn passes(&self, latency: i64, end: i64) -> Vec<crate::Pass> {
        let first = self.first.unwrap_or(0);
        let mut out = passes(&self.marks, latency, end, &self.punches);
        for piece in out.iter_mut().flat_map(|p| &mut p.pieces) {
            piece.offset = piece.offset.saturating_sub(first).max(0);
            piece.since = piece.since.min(piece.offset);
        }
        out
    }

    /// Where in the song the files' first frame is: what other programs
    /// place them by.
    pub fn starts_at(&self, latency: i64) -> u64 {
        let at = self.first.unwrap_or(0).saturating_sub(latency);
        let m = self.marks.iter().rev().find(|m| m.frame <= at);
        m.map_or(0, |m| m.pos.saturating_add(at - m.frame).max(0) as u64)
    }
}

pub(crate) struct Journal {
    file: File,
    pub path: PathBuf,
    pub held: Held,
}

impl Journal {
    pub fn start(folder: &Path, stem: &str, head: &Head) -> io::Result<Journal> {
        let path = folder.join(format!("{stem}.{ENDING}"));
        // Before there's anything to find.
        let held = Held::of(&path);
        let file = File::options().write(true).create_new(true).open(&path)?;
        let mut j = Journal { file, path, held };
        j.say(&[Line::Recording(head.clone())])?;
        Ok(j)
    }

    /// Add lines, all in one write.
    pub fn say(&mut self, lines: &[Line]) -> io::Result<()> {
        let mut text = Vec::new();
        for l in lines {
            serde_json::to_writer(&mut text, l)?;
            text.push(b'\n');
        }
        self.file.write_all(&text)
    }
}

/// A recording that a crash cut short, found in the song's folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    journal: PathBuf,
    head: Head,
    story: Story,
    /// Something was punched in: there are takes to offer. Otherwise only
    /// playing along was heard, and nobody asked for that to be kept.
    pub wanted: bool,
}

/// The recordings left behind in `folder`, oldest first; none that somebody
/// here has in hand.
pub fn left_behind(folder: &Path) -> Vec<Left> {
    let Ok(dir) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut journals: Vec<PathBuf> = dir
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == ENDING))
        .filter(|p| !held::is_held(p))
        .collect();
    journals.sort();
    journals.iter().filter_map(|p| read(p)).collect()
}

fn read(path: &Path) -> Option<Left> {
    let mut lines = BufReader::new(File::open(path).ok()?).split(b'\n');
    let mut next = || {
        let l = lines.next()?.ok()?;
        serde_json::from_slice::<Line>(&l).ok()
    };
    let Some(Line::Recording(head)) = next() else {
        tracing::warn!("{} isn't a recording's journal", path.display());
        return None;
    };
    let inside = |f: &Entry| Path::new(&f.file).file_name() == Some(f.file.as_ref());
    if !(1..=VERSION).contains(&head.version)
        || head.rate == 0
        || head.channels == 0
        || head.files.len() > MOST_FILES
        || !head.files.iter().all(inside)
    {
        tracing::warn!("{} can't be used", path.display());
        return None;
    }
    let mut story = Story::default();
    for _ in 0..MOST_LINES {
        match next() {
            Some(Line::First(f)) => story.first = Some(f),
            Some(Line::Mark(m)) => story.marks.push(m),
            Some(Line::Lost(n)) => story.lost = story.lost.saturating_add(n),
            Some(Line::Flaw(f)) => story.missing(f, head.rate),
            Some(Line::Punches(p)) => story.punches = p,
            // The last line can be cut short; nothing after it is known.
            Some(Line::Recording(_)) | None => break,
        }
    }
    story.marks.sort_by_key(|m| m.frame);
    Some(Left {
        wanted: !story.punches.is_empty() && !head.files.is_empty(),
        journal: path.to_path_buf(),
        head,
        story,
    })
}

impl Left {
    /// The tracks it was for, as "Lead Vox take 03".
    pub fn names(&self) -> Vec<&str> {
        self.head.files.iter().map(|f| f.name.as_str()).collect()
    }

    /// When it began, as "14:03".
    pub fn began(&self) -> &str {
        self.head.time.get(..5).unwrap_or("")
    }

    /// Make its files whole and work out its takes. Reads the files to the
    /// end, so not on the window's thread. A file that's gone or damaged is
    /// left out, and `problem` says so.
    pub fn mend(&self) -> Recording {
        let held = Held::of(&self.journal);
        let folder = self.journal.parent().unwrap_or(Path::new(""));
        let h = &self.head;
        let mut files = Vec::new();
        let mut problem = None;
        for f in &h.files {
            let path = folder.join(&f.file);
            let channels = match f.channels {
                0 => h.channels,
                n => n,
            };
            let done = wav::mend(&path, h.rate, channels).and_then(|frames| {
                stamp(&path, &f.name, h, &self.story)?;
                // Already in the file's own frames.
                let first = self.story.first.unwrap_or(0);
                let mut loud = listener::scan(&path, h.rate, channels)?.flaws;
                for l in &mut loud {
                    l.from = l.from.saturating_add(first);
                }
                Ok((frames, hash(&path)?, self.story.flaws(&loud, frames)))
            });
            match done {
                Ok((frames, hash, flaws)) => files.push(Taken {
                    node: f.node.clone(),
                    name: f.name.clone(),
                    path,
                    frames,
                    hash,
                    flaws,
                }),
                Err(e) => problem = Some(format!("\"{}\" couldn't be read: {e}", f.name)),
            }
        }
        let frames = files.iter().map(|f| f.frames).max().unwrap_or(0);
        let end = i64::try_from(frames).unwrap_or(i64::MAX);
        let end = end.saturating_add(self.story.first.unwrap_or(0));
        Recording {
            rate: h.rate,
            date: h.date.clone(),
            time: h.time.clone(),
            note: h.note.clone(),
            passes: self.story.passes(h.latency, end),
            files,
            lost: self.story.lost,
            problem,
            journal: self.journal.clone(),
            held: Some(held.into()),
        }
    }

    /// Take it off the disk.
    pub fn discard(self) {
        let folder = self.journal.parent().unwrap_or(Path::new(""));
        for f in &self.head.files {
            let _ = fs::remove_file(folder.join(&f.file));
        }
        let _ = fs::remove_file(&self.journal);
    }
}

pub(crate) fn info(name: &str, h: &Head, story: &Story) -> BextInfo {
    BextInfo {
        description: name.into(),
        originator: "Backline".into(),
        originator_reference: String::new(),
        origination_date: h.date.clone(),
        origination_time: h.time.clone(),
        time_reference: story.starts_at(h.latency),
    }
}

fn stamp(path: &Path, name: &str, h: &Head, story: &Story) -> io::Result<()> {
    write_bext(path, &info(name, h, story)).map_err(io::Error::other)
}

pub(crate) fn hash(path: &Path) -> io::Result<String> {
    bl_assets::hash_file(path).map_err(io::Error::other)
}
