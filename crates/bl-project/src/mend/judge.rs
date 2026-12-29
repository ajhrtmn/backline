//! What was found in a song's folder, turned into what a person is told: one
//! line for each thing that's wrong, and what can be done about it, the best
//! first. Nothing here reads a file.

/// A document of the song: the song itself, or one of its Alternates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub id: String,
    pub name: String,
    pub main: bool,
    pub state: State,
    /// What it could be taken from, if it isn't whole.
    pub from: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Whole,
    Damaged,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// An autosave, by when it was written.
    Autosave { at_ms: i64 },
    /// Its own file, under another's name.
    Misplaced { path: String },
    /// An Alternate that was made from it, which has all it was then.
    Made { within: String },
}

/// A sound the song has, that isn't as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    pub id: String,
    /// From the song's folder on; empty if only its fingerprint is known.
    pub path: String,
    pub state: SoundState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundState {
    Missing,
    /// The first part of it, out of so many bytes.
    Short {
        has: u64,
        of: u64,
    },
    Changed,
}

/// A file beside the song's that a cloud folder or a hand made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// From the song's folder on.
    pub path: String,
    /// It has something that the song hasn't.
    pub news: bool,
}

/// An autosave, or a file that lies in the wrong place, with something in it
/// that isn't in the song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ahead {
    /// The Alternate it's of; none for the song itself.
    pub name: Option<String>,
    pub path: String,
    pub at_ms: i64,
    /// Not an autosave: the song under another name.
    pub stray: bool,
}

/// An installed plugin whose settings can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unset {
    pub plugin: String,
    /// The track it's on; none for the master.
    pub track: Option<String>,
    pub on: Option<bl_model::NodeId>,
    /// None for the instrument, which comes before the inserts.
    pub slot: Option<usize>,
}

/// All that's known of a song's folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub docs: Vec<Doc>,
    /// The one that was open last.
    pub open: String,
    /// The list of its sounds can't be read, or isn't safe.
    pub list_damaged: bool,
    pub sounds: Vec<Sound>,
    pub copies: Vec<Copy>,
    pub unset: Vec<Unset>,
    pub ahead: Vec<Ahead>,
    /// Sound files in its folders that aren't in its list.
    pub unlisted: usize,
    /// Sound files that are there, listed or not.
    pub files: usize,
}

/// Something that's wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub says: String,
    /// The song can't be opened before this is put right.
    pub stops: bool,
    /// Best first.
    pub fixes: Vec<Fix>,
}

/// One way to put it right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    /// A button's words.
    pub label: String,
    /// What comes of it.
    pub tells: String,
    pub does: Does,
}

/// What mends something. `bl-commands` has a command for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    /// A document from the best copy there is of it.
    Take(String),
    /// An Alternate off the list.
    Drop(String),
    /// The song as this Alternate, when it's closed.
    Open(String),
    /// A new song from the sounds that are there.
    Afresh,
    /// The list of sounds, from the files.
    List,
    /// Every sound that's missing or changed, by its fingerprint: here,
    /// beside the song, and in this folder.
    Find(Option<std::path::PathBuf>),
    /// A sound that changed is what the song plays from now on.
    Keep(String),
    /// Say no more of a sound that's missing.
    Without(String),
    /// A copy's changes into the song, and the copy away.
    Together(String),
    /// A copy as an Alternate.
    Beside(String),
    /// An installed plugin off for now.
    Bypass(Option<bl_model::NodeId>, Option<usize>),
}

fn fix(label: &str, tells: impl Into<String>, does: Does) -> Fix {
    Fix {
        label: label.into(),
        tells: tells.into(),
        does,
    }
}

/// "12 minutes ago".
pub fn ago(then_ms: i64, now_ms: i64) -> String {
    let minutes = now_ms.saturating_sub(then_ms).max(0) / 60_000;
    let of = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match minutes {
        0..=1 => "a moment ago".into(),
        2..=59 => of(minutes, "minute"),
        60..=1_439 => of(minutes / 60, "hour"),
        _ => of(minutes / 1_440, "day"),
    }
}

impl Found {
    fn doc(&self, id: &str) -> Option<&Doc> {
        self.docs.iter().find(|d| d.id == id)
    }

    /// Whether the song can be opened as it is.
    pub fn opens(&self) -> bool {
        let whole = |d: Option<&Doc>| d.is_some_and(|d| d.state == State::Whole);
        let main = self.docs.iter().find(|d| d.main);
        !self.list_damaged && (whole(self.doc(&self.open)) || whole(main))
    }

    /// What to say, what stops the song first.
    pub fn troubles(&self, now_ms: i64) -> Vec<Trouble> {
        let mut out = Vec::new();
        let doc_stops = {
            let mut listed = self.clone();
            listed.list_damaged = false;
            !listed.opens()
        };
        for d in self.docs.iter().filter(|d| d.state != State::Whole) {
            out.push(self.of_doc(d, doc_stops && d.main, now_ms));
        }
        if self.list_damaged {
            out.push(Trouble {
                says: "The list of the song's sounds is damaged.".into(),
                stops: true,
                fixes: vec![fix(
                    "Make the list again",
                    "From the sound files themselves: each is known by what's in it.",
                    Does::List,
                )],
            });
        }
        // The song before what's beside it.
        out.sort_by_key(|t| !t.stops);
        out.extend(self.ahead.iter().map(|a| of_ahead(a, now_ms)));
        out.extend(self.copies.iter().map(of_copy));
        if self.unlisted > 0 {
            out.push(Trouble {
                says: match self.unlisted {
                    1 => "A sound file in the song's folder isn't in its list.".into(),
                    n => format!("{n} sound files in the song's folder aren't in its list."),
                },
                stops: false,
                fixes: vec![fix(
                    "Put them in the list",
                    "Then the song can find them, and Clean up knows them.",
                    Does::List,
                )],
            });
        }
        out.extend(self.sounds.iter().map(of_sound));
        out.extend(self.unset.iter().map(of_plugin));
        out
    }

    fn of_doc(&self, d: &Doc, stops: bool, now_ms: i64) -> Trouble {
        let how = match d.state {
            State::Missing => "is missing",
            _ => "is damaged",
        };
        let says = match d.main {
            true => format!("The song's own file {how}."),
            false => format!("The file of the Alternate \"{}\" {how}.", d.name),
        };
        let mut fixes = Vec::new();
        let take = Does::Take(d.id.clone());
        match &d.from {
            Some(Source::Autosave { at_ms }) => fixes.push(fix(
                "Take it from the autosave",
                format!("As it was {}, with its Versions.", ago(*at_ms, now_ms)),
                take,
            )),
            Some(Source::Misplaced { path }) => fixes.push(fix(
                "Put it back in its place",
                format!("It's there under another name: {path}"),
                take,
            )),
            Some(Source::Made { within }) => fixes.push(fix(
                &format!("Take it from \"{within}\""),
                format!("As it was when \"{within}\" was made from it, with its Versions."),
                take,
            )),
            None => {}
        }
        if !d.main {
            fixes.push(fix(
                "Go on without it",
                "It's taken off the list. Its file is kept.",
                Does::Drop(d.id.clone()),
            ));
        } else if d.from.is_none() {
            let mut other = self.docs.iter().rev().filter(|o| o.state == State::Whole);
            // One that's open already is no way out.
            if let Some(o) = other.find(|o| stops || o.id != self.open) {
                fixes.push(fix(
                    &format!("Open \"{}\" instead", o.name),
                    "An Alternate that was made from it, and is whole.",
                    Does::Open(o.id.clone()),
                ));
            }
            fixes.push(fix(
                "Start again from its sounds",
                match self.files {
                    0 => "A new, empty song: there are no sound files.".into(),
                    files => format!(
                        "A new song with {}, each on a track, where it was recorded.",
                        match files {
                            1 => "the sound file that's there".into(),
                            n => format!("the {n} sound files that are there"),
                        }
                    ),
                },
                Does::Afresh,
            ));
        }
        Trouble { says, stops, fixes }
    }
}

fn of_ahead(a: &Ahead, now_ms: i64) -> Trouble {
    let whose = match &a.name {
        Some(n) => format!("\"{n}\""),
        None => "the song".into(),
    };
    Trouble {
        says: match a.stray {
            true => format!("{} has work that {whose} hasn't.", a.path),
            false => format!("An autosave has work that {whose} hasn't."),
        },
        stops: false,
        fixes: vec![fix(
            "Bring it in",
            format!(
                "What was done up to {} is put together with what's there.",
                ago(a.at_ms, now_ms)
            ),
            Does::Together(a.path.clone()),
        )],
    }
}

fn of_copy(c: &Copy) -> Trouble {
    let name = c.path.rsplit('/').next().unwrap_or(&c.path);
    let mut fixes = Vec::new();
    if c.news {
        fixes.push(fix(
            "Put them together",
            "What was done in either is in the song then.",
            Does::Together(c.path.clone()),
        ));
        fixes.push(fix(
            "Keep it as an Alternate",
            "To compare the two, and bring over what you want.",
            Does::Beside(c.path.clone()),
        ));
    } else {
        fixes.push(fix(
            "Put it away",
            "Everything in it is in the song already.",
            Does::Together(c.path.clone()),
        ));
    }
    Trouble {
        says: match c.news {
            true => format!("There's a second copy of the song, with changes of its own: {name}"),
            false => format!("There's an old copy of the song beside it: {name}"),
        },
        stops: false,
        fixes,
    }
}

fn of_sound(s: &Sound) -> Trouble {
    let name = match s.path.rsplit('/').next() {
        Some(n) if !n.is_empty() => format!("\"{n}\""),
        _ => "A sound the song plays".into(),
    };
    let find = fix(
        "Find it",
        "Looks in this song and those beside it for the very same sound.",
        Does::Find(None),
    );
    let without = fix(
        "Go on without it",
        "It's silent where it plays, and this isn't said again.",
        Does::Without(s.id.clone()),
    );
    let keep = |tells: &str| fix("Use it as it is", tells, Does::Keep(s.id.clone()));
    let (says, fixes) = match s.state {
        SoundState::Missing => (format!("{name} is missing."), vec![find, without]),
        SoundState::Short { has, of } => (
            format!("{name} is cut off: {}% of it is there.", percent(has, of)),
            vec![find, keep("The rest of it is silent.")],
        ),
        SoundState::Changed => (
            format!("{name} isn't the sound it was."),
            vec![find, keep("The song plays what's in the file now.")],
        ),
    };
    Trouble {
        says,
        stops: false,
        fixes,
    }
}

fn percent(has: u64, of: u64) -> u64 {
    let p = u128::from(has) * 100 / u128::from(of.max(1));
    p.min(99) as u64
}

fn of_plugin(u: &Unset) -> Trouble {
    let on = match &u.track {
        Some(t) => format!("on \"{t}\""),
        None => "on the master".into(),
    };
    Trouble {
        says: format!("The settings of \"{}\" {on} can't be read.", u.plugin),
        stops: false,
        fixes: vec![fix(
            "Leave it out for now",
            "It's bypassed; turn it on again whenever you like.",
            Does::Bypass(u.on, u.slot),
        )],
    }
}
