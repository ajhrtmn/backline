//! Which plugin to leave off after which crash, and when one that doesn't
//! answer is said to be stuck. Rules only: a run writes down what it was
//! doing ([`crate::runs`]), and this reads it.
//!
//! In order: whoever was named as the crash happened; else the plugin nearest
//! the top of the stack; else, when the program was killed, the plugin the
//! window's thread was in. Otherwise nobody: a plugin is never left off on a
//! guess.

use serde::{Deserialize, Serialize};

/// What a plugin was being asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    Load,
    /// Given its settings from the song.
    Settings,
    /// Asked for its settings, for a save.
    Keep,
    Prepare,
    Play,
    Window,
    Close,
    /// Its code was on the stack; what for isn't known.
    #[default]
    Something,
}

impl Doing {
    pub const ALL: [Doing; 8] = [
        Doing::Load,
        Doing::Settings,
        Doing::Keep,
        Doing::Prepare,
        Doing::Play,
        Doing::Window,
        Doing::Close,
        Doing::Something,
    ];

    /// As the engine counts them (`PluginCalls.h`).
    pub fn numbered(n: u32) -> Doing {
        let at = usize::try_from(n).unwrap_or(usize::MAX);
        Doing::ALL.get(at).copied().unwrap_or_default()
    }

    pub fn word(self) -> &'static str {
        match self {
            Doing::Load => "load",
            Doing::Settings => "settings",
            Doing::Keep => "keep",
            Doing::Prepare => "prepare",
            Doing::Play => "play",
            Doing::Window => "window",
            Doing::Close => "close",
            Doing::Something => "something",
        }
    }

    fn from_word(w: &str) -> Doing {
        let found = Doing::ALL.into_iter().find(|d| d.word() == w);
        found.unwrap_or_default()
    }

    /// After "Backline closed" or "it didn't answer".
    pub fn during(self) -> &'static str {
        match self {
            Doing::Load => "while it was loading",
            Doing::Settings => "while it was given its settings",
            Doing::Keep => "while its settings were being saved",
            Doing::Prepare => "while it was getting ready to play",
            Doing::Play => "while it was playing",
            Doing::Window => "while its window was opening",
            Doing::Close => "while it was being closed",
            Doing::Something => "in its code",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    #[default]
    Crashed,
    /// It didn't answer, and was switched off or the program was ended.
    Hung,
    /// Somebody switched it off.
    Chosen,
}

/// A plugin that's to blame: as songs name it, "VST3:Big Pad".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blame {
    pub host: String,
    pub doing: Doing,
    pub how: How,
}

/// What a run that's over left behind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Last {
    /// It got as far as a song you can work on.
    pub up: bool,
    /// It was closed the usual way.
    pub ended: bool,
    pub blame: Option<Blame>,
}

/// The first bytes of a run's file: what the window's thread is in now, always
/// written over the same place. Lines come after it.
pub const NOW: usize = 512;
/// A plugin's name as songs have it is shorter than this.
pub const LONGEST: usize = 200;
/// Most plugins one run says it has.
const MOST_LOADED: usize = 4_096;
const MOST_FRAMES: usize = 512;

/// A name that can stand in a line of its own; `None` if it's none.
pub fn clean(host: &str) -> Option<String> {
    let s: String = host.chars().filter(|c| !c.is_control()).collect();
    let s = s.trim();
    (!s.is_empty() && s.len() <= LONGEST && s.contains(':')).then(|| s.to_owned())
}

fn named(rest: &str, how: How) -> Option<Blame> {
    let (doing, host) = rest.split_once(' ')?;
    Some(Blame {
        host: clean(host)?,
        doing: Doing::from_word(doing),
        how,
    })
}

/// Whether this line of a stack is in that file: whole names only, so that
/// "Pad" isn't found in "Launchpad".
fn is_in(frame: &str, module: &str) -> bool {
    if module.chars().count() < 2 {
        return false;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let mut from = 0;
    while let Some(at) = frame.get(from..).and_then(|f| f.find(module)) {
        let start = from + at;
        let end = start + module.len();
        let before = frame.get(..start).and_then(|s| s.chars().next_back());
        let after = frame.get(end..).and_then(|s| s.chars().next());
        if edge(before) && edge(after) {
            return true;
        }
        from = end;
    }
    false
}

/// What a run's file says. It may be cut short or damaged: whatever can't be
/// read is left out.
pub fn read(file: &[u8]) -> Last {
    let (now, lines) = file.split_at(file.len().min(NOW));
    let mut last = Last::default();
    let mut loaded: Vec<(&str, String)> = Vec::new();
    let mut frames: Vec<&str> = Vec::new();
    let mut crashed = false;
    let text = String::from_utf8_lossy(lines);
    for line in text.lines() {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "up" => last.up = true,
            "end" => last.ended = true,
            "has" if loaded.len() < MOST_LOADED => {
                if let Some((module, host)) = rest.split_once('\t') {
                    loaded.extend(clean(host).map(|h| (module.trim(), h)));
                }
            }
            "hung" => last.blame = named(rest, How::Hung).or(last.blame),
            "crash" => {
                crashed = true;
                if last.blame.is_none() {
                    last.blame = named(rest, How::Crashed);
                }
            }
            "at" if frames.len() < MOST_FRAMES => frames.push(rest),
            _ => {}
        }
    }
    if last.blame.is_none() {
        let nearest = frames
            .iter()
            .find_map(|f| loaded.iter().find(|(m, _)| is_in(f, m)));
        last.blame = nearest.map(|(_, host)| Blame {
            host: host.clone(),
            doing: Doing::Something,
            how: How::Crashed,
        });
    }
    if last.blame.is_none() && !crashed && !last.ended {
        let now = String::from_utf8_lossy(now);
        let now = now.lines().next().unwrap_or("").trim_matches(['\0', ' ']);
        last.blame = now.strip_prefix("in ").and_then(|r| named(r, How::Hung));
    }
    last
}

/// One call into a plugin that hasn't come back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Call {
    pub host: String,
    pub doing: Doing,
    pub ms: u64,
    /// On the window's thread.
    pub window: bool,
}

/// What the watch sees, twice a second.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// How long the window's thread has done nothing.
    pub still_ms: u64,
    pub calls: Vec<Call>,
    /// Plugins whose own window is open.
    pub windows: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck {
    pub blame: Blame,
    /// False when it's only the one plugin with a window open.
    pub sure: bool,
}

impl Stuck {
    /// What the question says: a title, and what it's about.
    pub fn says(&self) -> [String; 2] {
        let name = name(&self.blame.host);
        if self.sure {
            let during = self.blame.doing.during();
            [
                format!("{name} isn't answering"),
                format!("It stopped {during}, and Backline can't go on until it answers."),
            ]
        } else {
            [
                "Backline isn't answering".into(),
                format!("It may be {name}, whose window is open."),
            ]
        }
    }
}

/// How long each may take. Loading a big library is slow and not stuck.
const PLAY_MS: u64 = 3_000;
const ANSWER_MS: u64 = 5_000;
const LOAD_MS: u64 = 20_000;
const GUESS_MS: u64 = 10_000;
/// The watch looks twice a second. A longer gap means the computer slept, or
/// was so busy that nobody got a turn: not any plugin's doing.
const GAP_MS: u64 = 2_000;

#[derive(Debug, Clone, Default)]
pub struct Watch {
    looked: Option<u64>,
    /// Nothing before this counts.
    since: u64,
    /// "Wait" was the answer this many times: ask half as often each time.
    waits: u32,
}

impl Watch {
    /// The plugin that's stuck, if one is.
    pub fn look(&mut self, now_ms: u64, seen: &Seen) -> Option<Stuck> {
        let gap = now_ms.saturating_sub(self.looked.unwrap_or(now_ms));
        self.looked = Some(now_ms);
        if gap > GAP_MS {
            self.since = now_ms;
        }
        let counted = now_ms.saturating_sub(self.since);
        if seen.calls.is_empty() && seen.still_ms < ANSWER_MS {
            self.waits = 0;
        }
        let patience = 1u64 << self.waits.min(10);
        let long = |ms: u64, limit: u64| {
            let limit = limit.saturating_mul(patience);
            ms.min(if self.since == 0 { ms } else { counted }) >= limit
        };
        let stuck = seen.calls.iter().filter(|c| {
            if c.window {
                let limit = if c.doing == Doing::Load {
                    LOAD_MS
                } else {
                    ANSWER_MS
                };
                // A window of its own that asks something keeps ours alive.
                long(c.ms, limit) && long(seen.still_ms, ANSWER_MS)
            } else {
                long(c.ms, PLAY_MS)
            }
        });
        if let Some(c) = stuck.max_by_key(|c| c.ms) {
            return Some(Stuck {
                blame: Blame {
                    host: c.host.clone(),
                    doing: c.doing,
                    how: How::Hung,
                },
                sure: true,
            });
        }
        match seen.windows.as_slice() {
            [only] if long(seen.still_ms, GUESS_MS) => Some(Stuck {
                blame: Blame {
                    host: only.clone(),
                    doing: Doing::Something,
                    how: How::Hung,
                },
                sure: false,
            }),
            _ => None,
        }
    }

    /// Somebody chose to wait.
    pub fn wait(&mut self) {
        self.waits = self.waits.saturating_add(1);
    }
}

/// A plugin that's being asked to load while the window goes on: it has a
/// question of its own open somewhere (a licence, a sign-in).
pub fn asks(seen: &Seen) -> Option<&str> {
    let c = seen.calls.iter().find(|c| {
        c.window
            && matches!(c.doing, Doing::Load | Doing::Settings | Doing::Window)
            && c.ms >= 1_500
    })?;
    (seen.still_ms < 500).then_some(c.host.as_str())
}

/// "Big Pad", of "VST3:Big Pad".
pub fn name(host: &str) -> &str {
    host.split_once(':').map_or(host, |(_, n)| n)
}

#[cfg(test)]
#[path = "blame_tests.rs"]
mod tests;
