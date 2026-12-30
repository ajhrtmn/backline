//! What this run is doing with plugins, written down as it happens, and which
//! plugins are left off on this computer because of what earlier runs wrote.
//!
//! Each running Backline has a file of its own (`run-<pid>-<n>.txt`), locked
//! while it lives: a file nobody holds is of a run that's over. It's removed
//! at a clean end. `plugins-off.json` is the list. Nothing here is the song's:
//! the same song opens whole on a computer where the plugin works.

use crate::blame::{self, Blame, Doing, How, NOW};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIST: &str = "plugins-off.json";
const MOST_OFF: usize = 500;
const MOST_RUNS: usize = 64;
const MAX_BYTES: u64 = 1 << 20;
/// Starts that didn't get to a song before a safe one is offered.
const FAILED: u32 = 2;

/// A plugin this computer had trouble with, or that was switched off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Off {
    pub host: String,
    pub doing: Doing,
    pub how: How,
    pub times: u32,
    /// It was given back: only remembered, for how often it has happened.
    pub back: bool,
}

impl Off {
    /// Why it's off, in a sentence.
    pub fn says(&self) -> String {
        let name = blame::name(&self.host);
        let during = self.doing.during();
        let again = match self.times {
            0 | 1 => String::new(),
            n => format!(" That has happened {n} times."),
        };
        match self.how {
            How::Chosen => format!("{name} was switched off here."),
            How::Crashed => format!("Backline closed {during}: {name}.{again}"),
            How::Hung => format!("{name} stopped answering {during}.{again}"),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct List {
    off: Vec<Off>,
    /// Starts in a row that never got to a song.
    failed: u32,
}

impl List {
    fn read(dir: &Path) -> List {
        let mut bytes = Vec::new();
        let read =
            File::open(dir.join(LIST)).and_then(|f| f.take(MAX_BYTES).read_to_end(&mut bytes));
        let mut l: List = read
            .ok()
            .and_then(|_| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        l.off
            .retain(|o| blame::clean(&o.host).as_deref() == Some(o.host.as_str()));
        l.off.truncate(MOST_OFF);
        l
    }

    fn blame(&mut self, b: &Blame) {
        let at = self.off.iter().position(|o| same(&o.host, &b.host));
        let mut o = at.map(|i| self.off.remove(i)).unwrap_or_default();
        o.host.clone_from(&b.host);
        o.doing = b.doing;
        o.how = b.how;
        o.back = false;
        if b.how != How::Chosen {
            o.times = o.times.saturating_add(1);
        }
        self.off.insert(0, o);
        self.off.truncate(MOST_OFF);
    }
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Written at `at`, wherever others write.
fn put(f: &File, bytes: &[u8], at: u64) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::write_all_at(f, bytes, at);
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while let Some(rest) = bytes.get(done..).filter(|r| !r.is_empty()) {
            match f.seek_write(rest, at + done as u64)? {
                0 => return Err(io::ErrorKind::WriteZero.into()),
                n => done += n,
            }
        }
        Ok(())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (f, bytes, at);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// One line put together without asking for memory: a crash may have left
/// nobody to ask.
struct Line {
    bytes: [u8; NOW],
    len: usize,
}

impl Line {
    fn of(parts: &[&str]) -> Line {
        let mut l = Line {
            bytes: [b' '; NOW],
            len: 0,
        };
        for b in parts.iter().flat_map(|p| p.bytes()) {
            if let Some(to) = l.bytes.get_mut(l.len).filter(|_| l.len < NOW - 1) {
                // A name with a line of its own in it would be two.
                *to = if b == b'\n' || b == b'\r' { b' ' } else { b };
                l.len += 1;
            }
        }
        if let Some(to) = l.bytes.get_mut(l.len) {
            *to = b'\n';
            l.len += 1;
        }
        l
    }

    fn line(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or(&self.bytes)
    }
}

/// Where this run writes down what it's doing. Any thread may, also one that
/// has just crashed.
#[derive(Default)]
pub struct Notes {
    /// None where nothing can be written: then only this run knows.
    file: Option<(File, PathBuf)>,
    tail: AtomicU64,
}

impl Notes {
    fn add(&self, parts: &[&str]) {
        if let Some((f, _)) = &self.file {
            let l = Line::of(parts);
            let at = self.tail.fetch_add(l.len as u64, Ordering::Relaxed);
            let _ = put(f, l.line(), at);
        }
    }

    /// The window's thread goes into a plugin.
    pub fn enter(&self, host: &str, doing: Doing) {
        if let Some((f, _)) = &self.file {
            let _ = put(f, &Line::of(&["in ", doing.word(), " ", host]).bytes, 0);
        }
    }

    /// And is out of it.
    pub fn out(&self) {
        if let Some((f, _)) = &self.file {
            let _ = put(f, b"--\n", 0);
        }
    }

    /// Whose code is in which file, for stacks.
    pub fn loaded(&self, host: &str, module: &str) {
        self.add(&["has ", module, "\t", host]);
    }

    /// Asks for no memory and takes no lock: called as the program crashes.
    pub fn crashed(&self, host: &str, doing: Doing) {
        if host.is_empty() {
            self.add(&["crash"]);
        } else {
            self.add(&["crash ", doing.word(), " ", host]);
        }
    }

    pub fn stack(&self, text: &str) {
        for l in text.lines().take(256) {
            self.add(&["at ", l]);
        }
    }

    pub fn hung(&self, host: &str, doing: Doing) {
        self.add(&["hung ", doing.word(), " ", host]);
    }
}

/// This run of Backline.
pub struct Run {
    dir: PathBuf,
    notes: Arc<Notes>,
    list: List,
    /// Blamed for how the last run ended, newest first.
    new: Vec<Off>,
    safe: bool,
}

fn runs(dir: &Path) -> Vec<PathBuf> {
    let Ok(all) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = all
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            n.starts_with("run-") && n.ends_with(".txt")
        })
        .collect();
    v.sort();
    v.truncate(MOST_RUNS);
    v
}

/// The bytes of a run that's over; `None` while it lives.
fn over(p: &Path) -> Option<Vec<u8>> {
    let f = File::open(p).ok()?;
    f.try_lock().ok()?;
    let mut bytes = Vec::new();
    // What could be read counts.
    let _ = f.take(MAX_BYTES).read_to_end(&mut bytes);
    Some(bytes)
}

impl Run {
    /// Learns from the runs that are over, then starts a file for this one.
    /// `after` is the process this one replaces, which may still be ending.
    pub fn start(dir: &Path, after: u32) -> Run {
        let _ = fs::create_dir_all(dir);
        let mut list = List::read(dir);
        let mut new = Vec::new();
        let old = format!("run-{after}-");
        let waits = Instant::now();
        for p in runs(dir) {
            let his = after != 0
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&old));
            let mut bytes = over(&p);
            while his && bytes.is_none() && p.exists() && waits.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
                bytes = over(&p);
            }
            let Some(bytes) = bytes else {
                continue;
            };
            let last = blame::read(&bytes);
            list.failed = if last.up || last.ended {
                0
            } else {
                list.failed.saturating_add(1)
            };
            if let Some(b) = &last.blame {
                list.blame(b);
                new.retain(|o: &Off| !same(&o.host, &b.host));
                new.extend(list.off.first().cloned());
            }
            let _ = fs::remove_file(&p);
        }
        new.reverse();
        let mut run = Run {
            dir: dir.to_owned(),
            notes: Arc::default(),
            list,
            new,
            safe: false,
        };
        run.save();
        run.notes = Arc::new(Notes {
            file: run.open().ok(),
            tail: AtomicU64::new(NOW as u64),
        });
        run
    }

    fn open(&self) -> io::Result<(File, PathBuf)> {
        let pid = std::process::id();
        for n in 0..1_000 {
            let p = self.dir.join(format!("run-{pid}-{n}.txt"));
            match OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(f) => {
                    f.lock()?;
                    put(&f, &[b' '; NOW], 0)?;
                    return Ok((f, p));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn save(&self) {
        let to = self.dir.join(LIST);
        if self.list.off.is_empty() && self.list.failed == 0 && !to.exists() {
            return;
        }
        let done = serde_json::to_vec_pretty(&self.list)
            .map_err(|e| e.to_string())
            .and_then(|b| bl_assets::write_atomic(&to, &b).map_err(|e| e.to_string()));
        if let Err(e) = done {
            tracing::warn!("which plugins are off couldn't be written down: {e}");
        }
    }

    /// There's a song you can work on.
    pub fn up(&mut self) {
        self.notes.add(&["up"]);
        if self.list.failed != 0 {
            self.list.failed = 0;
            self.save();
        }
    }

    /// Closed the usual way.
    pub fn end(&self) {
        self.notes.add(&["end"]);
        if let Some((_, p)) = &self.notes.file {
            let _ = fs::remove_file(p);
        }
    }

    pub fn notes(&self) -> Arc<Notes> {
        self.notes.clone()
    }

    /// Whether to offer a start without plugins.
    pub fn offers_safe(&self) -> bool {
        !self.safe && self.list.failed >= FAILED
    }

    /// No plugins at all, for this run only.
    pub fn go_safe(&mut self) {
        self.safe = true;
    }

    pub fn safe(&self) -> bool {
        self.safe
    }

    pub fn is_off(&self, host: &str) -> bool {
        self.safe || self.off().any(|o| same(&o.host, host))
    }

    /// Those that are off, the latest first.
    pub fn off(&self) -> impl Iterator<Item = &Off> {
        self.list.off.iter().filter(|o| !o.back)
    }

    /// What was switched off because of how the last run ended.
    pub fn blamed(&self) -> &[Off] {
        &self.new
    }

    /// Switch one off, or give it back. False if it was so already, or isn't
    /// a plugin's name.
    pub fn turn(&mut self, host: &str, on: bool) -> bool {
        let Some(host) = blame::clean(host) else {
            return false;
        };
        let off = self.off().any(|o| same(&o.host, &host));
        if off != on {
            return false;
        }
        if on {
            for o in self.list.off.iter_mut().filter(|o| same(&o.host, &host)) {
                o.back = true;
            }
            // Never in trouble: nothing to remember.
            self.list.off.retain(|o| !o.back || o.times > 0);
            self.new.retain(|o| !same(&o.host, &host));
        } else {
            self.list.blame(&Blame {
                host,
                doing: Doing::Something,
                how: How::Chosen,
            });
        }
        self.save();
        true
    }
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
