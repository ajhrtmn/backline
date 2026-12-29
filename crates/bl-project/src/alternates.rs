//! Alternates (ADR-0015): parallel versions of the whole song, each a
//! document of its own beside the song's, sharing its audio files.
//!
//! ```text
//! Project/
//!   song.loro              the song itself, "Main"
//!   alternates.json        their names, and which one is open
//!   Alternates/<id>.loro   one document each
//!   Autosave/<id>/         their autosaves (the song's are in Autosave/)
//!   Old Copies/            those that were removed
//! ```
//!
//! A song that never had one has none of this. The one that's open is
//! [`ProjectBundle::project`]; those switched away from this session stay in
//! memory with their undo. One is always saved before it's left, so what's in
//! memory of the others is what's on disk.
//!
//! The list is only a help: the documents are the truth. Without it, or with
//! a damaged one, they are found by their files.

use crate::{
    autosaves, autosaves_in, ProjectBundle, ProjectError, Result, AUTOSAVE_DIR, SONG_FILE,
};
use bl_assets::{write_atomic, PROJECT_DIR};
use bl_model::{Mark, Project};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const ALTERNATES_DIR: &str = "Alternates";
pub const LIST_FILE: &str = "alternates.json";
pub const OLD_COPIES: &str = "Old Copies";
/// The id of the song itself.
pub const MAIN: &str = "song";
/// Most a song can have.
pub const MAX_ALTERNATES: usize = 256;
/// Longest name, in characters.
pub const MAX_NAME: usize = 80;
/// A list larger than this isn't one of ours.
const MAX_LIST_BYTES: u64 = 1 << 20;

/// One Alternate, or the song itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alternate {
    /// Names its file. Made from its first name, and never changes.
    pub id: String,
    pub name: String,
    /// For trying something: to be kept or dropped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sketch: bool,
    /// The one it was forked from, if that's known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The Version it was forked at (none: as the song was then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
    #[serde(default)]
    pub made_ms: i64,
    /// The peer id it began under, which only its own history has, and that
    /// of those forked from it. As text: other programs round a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peer: Option<String>,
}

impl Alternate {
    fn main() -> Alternate {
        Alternate {
            id: MAIN.into(),
            name: "Main".into(),
            sketch: false,
            from: None,
            from_version: None,
            made_ms: 0,
            peer: None,
        }
    }

    pub fn is_main(&self) -> bool {
        self.id == MAIN
    }

    fn peer(&self) -> Option<u64> {
        self.peer.as_deref()?.parse().ok()
    }
}

/// `alternates.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct List {
    version: u32,
    /// The id of the one that's open.
    open: String,
    /// The song first.
    alternates: Vec<Alternate>,
}

impl List {
    fn none() -> List {
        List {
            version: 1,
            open: MAIN.into(),
            alternates: vec![Alternate::main()],
        }
    }

    fn get(&self, id: &str) -> Option<&Alternate> {
        self.alternates.iter().find(|a| a.id == id)
    }

    /// Whether `of` was forked from `id`, or from one that was.
    fn comes_from(&self, of: &Alternate, id: &str) -> bool {
        let mut at = of;
        for _ in 0..=self.alternates.len() {
            match at.from.as_deref() {
                Some(up) if up == id => return true,
                Some(up) => match self.get(up) {
                    Some(a) => at = a,
                    None => return false,
                },
                None => return false,
            }
        }
        false
    }
}

/// The song's Alternates, and those of them in memory.
pub(crate) struct Alternates {
    list: List,
    /// Those left this session, with their undo.
    left: HashMap<String, Left>,
    /// The autosave the one that was opened last had, if newer than its file.
    newer: Option<PathBuf>,
    /// The list on disk isn't one we could read: it's put aside, not
    /// written over.
    damaged: bool,
}

/// One that isn't open, and how far its history was when last saved.
struct Left {
    project: Project,
    saved: Option<Mark>,
    /// What a crash left of it, until it's opened and that's offered.
    newer: Option<PathBuf>,
}

impl Left {
    fn is_saved(&self) -> bool {
        self.saved.as_ref() == Some(&self.project.mark())
    }
}

/// An id is a file's name: small letters, digits and dashes, ending in eight
/// digits of chance, so it's never a word Windows keeps for itself.
fn is_id(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    id.len() <= 64
        && id.bytes().all(plain)
        && id.rsplit_once('-').is_some_and(|(word, end)| {
            !word.is_empty() && end.len() == 8 && end.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

fn id_for(name: &str, peer: u64) -> String {
    let mut word = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            word.push(c);
        } else if !word.is_empty() && !word.ends_with('-') {
            word.push('-');
        }
        if word.len() >= 40 {
            break;
        }
    }
    let word = match word.trim_end_matches('-') {
        "" => "alternate",
        w => w,
    };
    format!("{word}-{}", short(peer))
}

/// The digits an id ends in.
fn short(peer: u64) -> String {
    format!("{:08x}", (peer ^ (peer >> 32)) as u32)
}

/// A name as it can be shown on one line, or nothing.
fn clean(name: &str) -> Option<String> {
    let plain = |c: char| if c.is_control() { ' ' } else { c };
    let words: String = name.chars().map(plain).collect();
    let one = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one.chars().take(MAX_NAME).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

fn no(why: impl Into<String>) -> ProjectError {
    ProjectError::Alternate(why.into())
}

impl Alternates {
    pub(crate) fn none() -> Alternates {
        Alternates {
            list: List::none(),
            left: HashMap::new(),
            newer: None,
            damaged: false,
        }
    }

    /// What the folder has. Whatever is wrong with the list, the documents
    /// that are there are found.
    pub(crate) fn read(project: &Path) -> Alternates {
        let (read, damaged) = match read_list(&project.join(LIST_FILE)) {
            Ok(l) => (l, false),
            Err(e) => {
                tracing::warn!("{LIST_FILE}: {e}");
                (None, true)
            }
        };
        let read = read.unwrap_or_else(List::none);
        let mut list = List::none();
        if let Some(name) = read.get(MAIN).and_then(|m| clean(&m.name)) {
            list.alternates[0].name = name;
        }
        let there = fs::read_dir(project.join(ALTERNATES_DIR));
        let files: Vec<String> = there
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| Some(f.file_name().to_str()?.strip_suffix(".loro")?.to_owned()))
            .filter(|id| is_id(id))
            .collect();
        let twice =
            |p: u64, all: &[Alternate]| all.iter().filter(|a| a.peer() == Some(p)).count() > 1;
        let twins: Vec<u64> = (read.alternates.iter())
            .filter_map(Alternate::peer)
            .filter(|p| twice(*p, &read.alternates))
            .collect();
        for mut a in read.alternates {
            if !is_id(&a.id) || list.get(&a.id).is_some() {
                continue;
            }
            if list.alternates.len() > MAX_ALTERNATES {
                break;
            }
            // An id says who began it as well. If the two don't agree, one is
            // damaged: the id is right if there's a file called so.
            // (Two of the same are another matter, and refused as such.)
            let peer = a.peer().filter(|p| !twins.contains(p));
            let theirs = peer.map(short);
            if let Some(began) = theirs.filter(|_| !file_of(project, &a.id).exists()) {
                let its = |id: &&String| id.ends_with(began.as_str()) && list.get(id).is_none();
                if let Some(id) = files.iter().find(its) {
                    a.id.clone_from(id);
                }
            }
            if peer.map(short).is_some_and(|b| !a.id.ends_with(b.as_str())) {
                a.peer = None;
            }
            a.name = clean(&a.name).unwrap_or_else(|| name_of_file(&a.id));
            a.from_version = a.from_version.as_deref().and_then(clean);
            list.alternates.push(a);
        }
        let mut found = files;
        found.retain(|id| list.get(id).is_none());
        // Without a list, one whose file is gone too is known by its autosaves.
        if damaged || !project.join(LIST_FILE).exists() {
            let saves = fs::read_dir(project.join(AUTOSAVE_DIR));
            let dirs = saves.into_iter().flatten().flatten();
            let ids = dirs.filter_map(|f| f.file_name().into_string().ok());
            found.extend(ids.filter(|id| is_id(id) && list.get(id).is_none()));
        }
        found.sort();
        found.dedup();
        let room = (MAX_ALTERNATES + 1).saturating_sub(list.alternates.len());
        for id in found.into_iter().take(room) {
            let name = list.free_name(&name_of_file(&id));
            list.alternates.push(Alternate {
                id,
                name,
                ..Alternate::main()
            });
        }
        if list.get(&read.open).is_some() {
            list.open = read.open;
        }
        Alternates {
            list,
            left: HashMap::new(),
            newer: None,
            damaged,
        }
    }

    pub(crate) fn open_id(&self) -> &str {
        &self.list.open
    }

    /// Main, when the one that was open can't be.
    pub(crate) fn fall_back(&mut self) {
        self.list.open = MAIN.into();
    }

    /// Nothing but the song, and never was.
    fn is_plain(&self) -> bool {
        self.list == List::none() && !self.damaged
    }

    fn write(&mut self, project: &Path) -> Result<()> {
        let file = project.join(LIST_FILE);
        if self.is_plain() && !file.exists() {
            return Ok(());
        }
        if self.damaged && file.exists() {
            put_away(project, &file, "alternates", "json")?;
        }
        write_atomic(
            &file,
            &serde_json::to_vec_pretty(&self.list).map_err(bad_list)?,
        )?;
        self.damaged = false;
        Ok(())
    }

    /// Whether this document can be the one the list says it is. Its own
    /// first peer id must be in its history, and nobody else's may be.
    pub(crate) fn check(&self, a: &Alternate, p: &Project) -> Result<()> {
        let others = || self.list.alternates.iter().filter(|o| o.id != a.id);
        if let Some(own) = a.peer() {
            if let Some(twin) = others().find(|o| o.peer() == Some(own)) {
                return Err(no(format!(
                    "\"{}\" and \"{}\" are one and the same Alternate twice (one peer id), so it isn't opened: \
                     edits in both could never be told apart. Remove one of them",
                    a.name, twin.name
                )));
            }
            // It says so itself, whatever the list has of where it came from.
            if p.born_last() == Some(own) {
                return Ok(());
            }
            if !p.began_as(own) {
                let whose = others().find(|o| o.peer().is_some_and(|q| p.began_as(q)));
                return Err(no(match whose {
                    Some(o) => format!(
                        "the file of \"{}\" holds \"{}\" (its name in {ALTERNATES_DIR} is {}.loro)",
                        a.name, o.name, a.id
                    ),
                    None => format!(
                        "the file of \"{}\" is another song's ({ALTERNATES_DIR}/{}.loro)",
                        a.name, a.id
                    ),
                }));
            }
        }
        // Without the list, the id still says who began it.
        if (a.is_main() || a.peer().is_none()) && !self.is_whose(&a.id, p) {
            return Err(no(format!(
                "the file of \"{}\" holds another Alternate",
                a.name
            )));
        }
        // Unknown for one that was only found by its file.
        if a.is_main() || a.from.is_some() {
            let stranger = others().find(|o| {
                o.peer().is_some_and(|q| p.began_as(q)) && !self.list.comes_from(a, &o.id)
            });
            if let Some(o) = stranger {
                return Err(no(format!(
                    "the file of \"{}\" holds \"{}\"",
                    a.name, o.name
                )));
            }
        }
        Ok(())
    }
}

impl List {
    /// `name`, or with the first number that's free.
    fn free_name(&self, name: &str) -> String {
        let taken = |n: &str| {
            let n = n.to_lowercase();
            self.alternates.iter().any(|a| a.name.to_lowercase() == n)
        };
        if !taken(name) {
            return name.to_owned();
        }
        let short: String = name.chars().take(MAX_NAME - 5).collect();
        (2..)
            .map(|k| format!("{short} {k}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// A name for a new one, or for the one with this id.
    fn name_for(&self, name: &str, id: Option<&str>) -> Result<String> {
        let name =
            clean(name).ok_or_else(|| no("give the Alternate a name, e.g. \"Radio edit\""))?;
        let same = |a: &&Alternate| a.name.to_lowercase() == name.to_lowercase();
        let others = self.alternates.iter().filter(|a| Some(&*a.id) != id);
        match others.into_iter().find(same) {
            Some(a) => Err(no(format!(
                "there's an Alternate called \"{}\" already",
                a.name
            ))),
            None => Ok(name),
        }
    }
}

fn bad_list(e: serde_json::Error) -> ProjectError {
    no(format!("{LIST_FILE}: {e}"))
}

fn read_list(file: &Path) -> Result<Option<List>> {
    let size = match fs::metadata(file) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if size > MAX_LIST_BYTES {
        return Err(no("it's far too large"));
    }
    serde_json::from_slice(&fs::read(file)?)
        .map(Some)
        .map_err(bad_list)
}

/// What an id says of the name it was made from.
fn name_of_file(id: &str) -> String {
    let word = id.rsplit_once('-').map_or(id, |(word, _)| word);
    let words = word.replace('-', " ");
    let mut c = words.chars();
    let first: String = c.next().into_iter().flat_map(char::to_uppercase).collect();
    first + c.as_str()
}

/// Move a file to `Old Copies`, under a name nothing there has.
fn put_away(project: &Path, file: &Path, name: &str, end: &str) -> Result<PathBuf> {
    let dir = project.join(OLD_COPIES);
    fs::create_dir_all(&dir)?;
    let names =
        std::iter::once(format!("{name}.{end}")).chain((2..).map(|k| format!("{name} {k}.{end}")));
    for to in names.map(|n| dir.join(n)) {
        if !to.exists() {
            fs::rename(file, &to)?;
            return Ok(to);
        }
    }
    Err(no("there's no room in Old Copies"))
}

/// Where the document of this one is.
pub(crate) fn file_of(project: &Path, id: &str) -> PathBuf {
    match id {
        MAIN => project.join(SONG_FILE),
        id => project.join(ALTERNATES_DIR).join(format!("{id}.loro")),
    }
}

/// Where its autosaves are.
pub(crate) fn autosave_dir(project: &Path, id: &str) -> PathBuf {
    let all = project.join(AUTOSAVE_DIR);
    match id {
        MAIN => all,
        id => all.join(id),
    }
}

/// Its newest autosave, if that's newer than its document.
pub(crate) fn newer_autosave(project: &Path, id: &str) -> Result<Option<PathBuf>> {
    let saved = fs::metadata(file_of(project, id))?.modified()?;
    let newest = autosaves_in(&autosave_dir(project, id))?.pop();
    let newer = newest.filter(|a| {
        let at = fs::metadata(a).and_then(|m| m.modified());
        at.is_ok_and(|t| t > saved)
    });
    // One with nothing new in it isn't worth a question.
    Ok(match newer {
        Some(a) if autosaves::holds(&a, &fs::read(file_of(project, id))?)? => None,
        other => other,
    })
}

/// No song is as long as this: what says it is isn't read into memory.
const MOST_SONG: u64 = 1 << 30;

/// Whether a file begins as a song does, without reading more of it. Anything
/// may lie where a song was: a recording of hours too.
pub(crate) fn looks_like_a_song(file: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 23];
    let is_file = fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() < MOST_SONG);
    let mut read = || fs::File::open(file)?.read_exact(&mut head);
    is_file && read().is_ok() && head.starts_with(b"loro")
}

impl ProjectBundle {
    /// The song itself first, then its Alternates, oldest first.
    pub fn alternates(&self) -> &[Alternate] {
        &self.alternates.list.alternates
    }

    /// The one that's open.
    pub fn open_alternate(&self) -> &Alternate {
        let list = &self.alternates.list;
        // The song is always first, and what's open is always in the list.
        list.get(&list.open).unwrap_or(&list.alternates[0])
    }

    pub(crate) fn dir(&self) -> PathBuf {
        self.root().join(PROJECT_DIR)
    }

    /// Read one, checked, with the autosave a crash may have left.
    pub(crate) fn read_alternate(
        dir: &Path,
        alternates: &Alternates,
        id: &str,
        peer: Option<u64>,
    ) -> Result<Project> {
        let a = alternates
            .list
            .get(id)
            .ok_or_else(|| no("there's no such Alternate"))?;
        let file = file_of(dir, id);
        // Whatever lies there isn't read to its end before it's seen to be one.
        if file.exists() && !looks_like_a_song(&file) {
            return Err(no(format!("the file of \"{}\" is damaged", a.name)));
        }
        let bytes = fs::read(file).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => no(format!(
                "the file of \"{}\" is missing ({})",
                a.name,
                file_of(Path::new(PROJECT_DIR), id).display()
            )),
            _ => e.into(),
        })?;
        let p = Project::load(&bytes, peer)
            .map_err(|e| no(format!("the file of \"{}\" is damaged ({e})", a.name)))?;
        alternates.check(a, &p)?;
        Ok(p)
    }

    /// Open another one. The one that's left is saved first, and keeps its
    /// undo while the song is open. If anything fails, nothing has changed.
    /// Gives the autosave the other one had from a crash, if it's newer.
    pub fn switch_alternate(&mut self, id: &str) -> Result<Option<PathBuf>> {
        if id == self.alternates.open_id() {
            return Ok(None);
        }
        let next = self.take_left(id)?;
        self.go_to(id, next)?;
        Ok(self.alternates.newer.clone())
    }

    /// One that isn't open, from memory or its file.
    fn take_left(&mut self, id: &str) -> Result<Left> {
        if let Some(l) = self.alternates.left.remove(id) {
            return Ok(l);
        }
        let dir = self.dir();
        let project = Self::read_alternate(&dir, &self.alternates, id, None)?;
        Ok(Left {
            saved: Some(project.mark()),
            project,
            newer: newer_autosave(&dir, id).unwrap_or_default(),
        })
    }

    /// What a crash left of the one that was opened last, if that's newer
    /// than what was saved: to be offered.
    pub fn newer_autosave(&self) -> Option<&Path> {
        self.alternates.newer.as_deref()
    }

    /// `next` is open from here on: the one with this id.
    fn go_to(&mut self, id: &str, next: Left) -> Result<()> {
        let was = self.alternates.list.open.clone();
        self.second_copy();
        let written = self.save_if_changed().and_then(|()| {
            self.alternates.list.open = id.to_owned();
            self.alternates.write(&self.dir())
        });
        if let Err(e) = written {
            self.alternates.list.open = was;
            self.alternates.left.insert(id.to_owned(), next);
            return Err(e);
        }
        let left = Left {
            project: std::mem::replace(&mut self.project, next.project),
            saved: self.saved.replace(next.saved),
            newer: None,
        };
        // Nobody works on it now: only its song and its undo are kept.
        left.project.rest();
        self.alternates.newer = next.newer;
        self.copies().leave(&was);
        self.copies().come_to(id);
        self.alternates.left.insert(was, left);
        Ok(())
    }

    /// Start one from the song as it is now, or as it was at a Version of
    /// it, and open it. Gives its id.
    pub fn new_alternate(
        &mut self,
        name: &str,
        version: Option<&str>,
        sketch: bool,
        now_ms: i64,
    ) -> Result<String> {
        let list = &self.alternates.list;
        if list.alternates.len() > MAX_ALTERNATES {
            return Err(no(format!(
                "a song can have {MAX_ALTERNATES} Alternates: remove one first"
            )));
        }
        let name = if sketch && clean(name).is_none() {
            list.free_name("Sketch")
        } else {
            list.name_for(name, None)?
        };
        let (next, from_version) = match version {
            None => (self.project.fork_now(None)?, None),
            Some(v) => {
                let called = self.project.versions().into_iter().find(|x| x.id == v);
                let next = self.project.fork_alternate(v, None)?;
                (next, called.and_then(|v| clean(&v.name)))
            }
        };
        let id = id_for(&name, next.peer_id());
        if self.alternates.list.get(&id).is_some() {
            return Err(no("that didn't work: try again")); // one in four billion
        }
        let dir = self.dir();
        fs::create_dir_all(dir.join(ALTERNATES_DIR))?;
        write_atomic(file_of(&dir, &id), &next.save()?)?;
        self.alternates.list.alternates.push(Alternate {
            id: id.clone(),
            name,
            sketch,
            from: Some(self.alternates.list.open.clone()),
            from_version,
            made_ms: now_ms,
            peer: Some(next.peer_id().to_string()),
        });
        let saved = Some(next.mark());
        let next = Left {
            project: next,
            saved,
            newer: None,
        };
        if let Err(e) = self.go_to(&id, next) {
            self.alternates.list.alternates.pop();
            self.alternates.left.remove(&id);
            let _ = fs::remove_file(file_of(&dir, &id)); // ours, a moment old
            return Err(e);
        }
        Ok(id)
    }

    /// Change the list, or nothing if it can't be written.
    fn change_list(&mut self, change: impl FnOnce(&mut List)) -> Result<()> {
        let was = self.alternates.list.clone();
        change(&mut self.alternates.list);
        self.alternates.write(&self.dir()).inspect_err(|_| {
            self.alternates.list = was;
        })
    }

    /// The song itself can be renamed too ("Album version").
    pub fn rename_alternate(&mut self, id: &str, name: &str) -> Result<String> {
        let name = self.alternates.list.name_for(name, Some(id))?;
        if self.alternates.list.get(id).is_none() {
            return Err(no("there's no such Alternate"));
        }
        self.change_list(|l| {
            for a in l.alternates.iter_mut().filter(|a| a.id == id) {
                a.name.clone_from(&name);
            }
        })?;
        Ok(name)
    }

    /// A sketch becomes an Alternate like any other.
    pub fn keep_sketch(&mut self, id: &str) -> Result<()> {
        match self.alternates.list.get(id) {
            Some(a) if a.sketch => {}
            Some(a) => {
                return Err(no(format!(
                    "\"{}\" isn't a sketch: it's kept already",
                    a.name
                )))
            }
            None => return Err(no("there's no such Alternate")),
        }
        self.change_list(|l| {
            for a in l.alternates.iter_mut().filter(|a| a.id == id) {
                a.sketch = false;
            }
        })
    }

    /// Take one off the list; its document goes to `Old Copies`. If it's the
    /// open one, the one it came from is opened. Gives where it went, and
    /// what [`Self::switch_alternate`] gives.
    pub fn remove_alternate(&mut self, id: &str) -> Result<(PathBuf, Option<PathBuf>)> {
        let list = &self.alternates.list;
        let gone = list
            .get(id)
            .ok_or_else(|| no("there's no such Alternate"))?
            .clone();
        if gone.is_main() {
            return Err(no(format!(
                "\"{}\" is the song itself: it stays",
                gone.name
            )));
        }
        let up = gone.from.clone().filter(|f| list.get(f).is_some());
        let up = up.unwrap_or_else(|| MAIN.into());
        let newer = if self.alternates.open_id() == id {
            // The one it came from may not open; the song itself then has to.
            match self.switch_alternate(&up) {
                Err(e) if up != MAIN => {
                    tracing::warn!("{e}");
                    self.switch_alternate(MAIN)?
                }
                done => done?,
            }
        } else {
            None
        };
        // Off the list first: a crash in between leaves a file that's found
        // again, not a name without one.
        self.change_list(|l| {
            l.alternates.retain(|a| a.id != id);
            for a in &mut l.alternates {
                if a.from.as_deref() == Some(id) {
                    a.from = Some(up.clone());
                }
            }
        })?;
        self.alternates.left.remove(id);
        self.copies().come_to(id);
        let dir = self.dir();
        let file = file_of(&dir, id);
        let to = if file.exists() {
            put_away(&dir, &file, &bl_assets::safe_file_name(&gone.name), "loro")?
        } else {
            file // it was only a name
        };
        Ok((to, newer))
    }

    /// Do something in one that may not be the one that's open: a bounce goes
    /// where it was begun. It's saved there; the open one is as it was.
    pub fn in_alternate<T>(
        &mut self,
        id: &str,
        what: impl FnOnce(&mut ProjectBundle) -> Result<T>,
    ) -> Result<T> {
        let here = self.alternates.open_id().to_owned();
        if id == here {
            return what(self);
        }
        if self.alternates.list.get(id).is_none() {
            return Err(no("the Alternate it was for isn't there any more"));
        }
        let there = self.take_left(id)?;
        let open = std::mem::replace(&mut self.project, there.project);
        let done = what(self);
        let there = Left {
            project: std::mem::replace(&mut self.project, open),
            saved: there.saved,
            newer: there.newer,
        };
        self.alternates.left.insert(id.to_owned(), there);
        // If that can't be written now, `save` tries again.
        done.and_then(|d| self.save_left().map(|()| d))
    }

    /// Whether it's open, or was left with its undo.
    pub(crate) fn is_in_memory(&self, id: &str) -> bool {
        id == self.alternates.open_id() || self.alternates.left.contains_key(id)
    }

    /// Look at one that may not be open. Read from its file for this and let
    /// go again, unless it's one that was left with its undo.
    pub fn look_at<T>(&self, id: &str, look: impl FnOnce(&Project) -> Result<T>) -> Result<T> {
        if id == self.alternates.open_id() {
            return look(&self.project);
        }
        if let Some(l) = self.alternates.left.get(id) {
            let out = look(&l.project);
            l.project.rest();
            return out;
        }
        look(&Self::read_alternate(
            &self.dir(),
            &self.alternates,
            id,
            None,
        )?)
    }

    /// Save what was done in those that aren't open.
    pub(crate) fn save_left(&mut self) -> Result<()> {
        let dir = self.dir();
        for (id, l) in &mut self.alternates.left {
            if !l.is_saved() {
                let mark = l.project.mark();
                write_atomic(file_of(&dir, id), &l.project.save()?)?;
                l.saved = Some(mark);
            }
        }
        Ok(())
    }

    /// Those that aren't open and have something that isn't on disk.
    pub(crate) fn write_unsaved_left(&self) -> Result<()> {
        for (id, l) in self.alternates.left.iter().filter(|(_, l)| !l.is_saved()) {
            write_atomic(file_of(&self.dir(), id), &l.project.save()?)?;
        }
        Ok(())
    }
}

/// What mending a damaged song needs of the list (`crate::mend`).
impl Alternates {
    pub(crate) fn all(&self) -> &[Alternate] {
        &self.list.alternates
    }

    /// The document of one, if these bytes are it.
    pub(crate) fn document(&self, id: &str, bytes: &[u8]) -> Result<Project> {
        let a = self
            .list
            .get(id)
            .ok_or_else(|| no("there's no such Alternate"))?;
        let p = Project::load(bytes, None)?;
        self.check(a, &p)?;
        Ok(p)
    }

    /// Whether a document says itself that it's this one, by the id that's
    /// made from who began it: for when the list doesn't know.
    pub(crate) fn is_whose(&self, id: &str, p: &Project) -> bool {
        match id {
            MAIN => {
                let born: Vec<String> = p.born().into_iter().map(short).collect();
                let named = |id: &str| born.iter().any(|b| id.ends_with(b.as_str()));
                !self.list.alternates.iter().any(|a| named(&a.id))
            }
            // One made from it has its history too, and was born later.
            id => p.born_last().is_some_and(|b| id.ends_with(&short(b))),
        }
    }

    /// The list without this one, as its file has it.
    pub(crate) fn without(&self, id: &str) -> Result<Vec<u8>> {
        let mut list = self.list.clone();
        let up = list.get(id).and_then(|a| a.from.clone());
        list.alternates.retain(|a| a.id != id || a.is_main());
        for a in &mut list.alternates {
            if a.from.as_deref() == Some(id) {
                a.from.clone_from(&up);
            }
        }
        if list.open == id {
            list.open = MAIN.into();
        }
        serde_json::to_vec_pretty(&list).map_err(bad_list)
    }

    /// The list with this one as the one that's open.
    pub(crate) fn opening(&self, id: &str) -> Result<Vec<u8>> {
        let mut list = self.list.clone();
        list.open = id.into();
        serde_json::to_vec_pretty(&list).map_err(bad_list)
    }

    /// The list with one more, made from `from`: its id, its name, and the
    /// list as its file has it.
    pub(crate) fn with(
        &self,
        name: &str,
        from: &str,
        p: &Project,
        now_ms: i64,
    ) -> Result<(String, String, Vec<u8>)> {
        let mut list = self.list.clone();
        if list.alternates.len() > MAX_ALTERNATES {
            return Err(no("the song has as many Alternates as it can"));
        }
        let name = list.free_name(&clean(name).unwrap_or_else(|| "Other copy".into()));
        let id = id_for(&name, p.peer_id());
        list.alternates.push(Alternate {
            id: id.clone(),
            name: name.clone(),
            from: Some(from.into()),
            made_ms: now_ms,
            peer: Some(p.peer_id().to_string()),
            ..Alternate::main()
        });
        let bytes = serde_json::to_vec_pretty(&list).map_err(bad_list)?;
        Ok((id, name, bytes))
    }
}

/// The Alternate (or the song) that a file beside the documents was copied
/// from, going by its name: "song (conflicted copy).loro", "song 2.loro". None
/// for the documents themselves.
pub(crate) fn copy_of(file: &Path, within_alternates: bool) -> Option<String> {
    let stem = file.file_name()?.to_str()?.strip_suffix(".loro")?;
    if !within_alternates {
        return (stem != MAIN && stem.starts_with(MAIN)).then(|| MAIN.into());
    }
    if is_id(stem) {
        return None;
    }
    // An id ends in eight digits after its last dash.
    let ends = stem.match_indices('-').map(|(i, _)| i + 9);
    let mut ids = ends.filter_map(|i| stem.get(..i)).filter(|id| is_id(id));
    ids.next_back().map(str::to_owned)
}

impl ProjectBundle {
    /// The list and the documents on disk were changed: read the list again,
    /// and let go of those in memory that `paths` names.
    /// The one that's open stays so, whatever the list says: what's in memory
    /// must never be saved as another.
    pub(crate) fn reread_alternates(&mut self, paths: &[String]) -> Result<()> {
        let dir = self.dir();
        let mut read = Alternates::read(&dir);
        let open = self.alternates.open_id().to_owned();
        if read.list.get(&open).is_none() {
            return Err(no("the one that's open isn't in the list any more"));
        }
        let other = read.list.open != open;
        read.list.open = open;
        if other {
            read.write(&dir)?;
        }
        let left = std::mem::take(&mut self.alternates.left);
        let there = |id: &str| {
            let file = file_of(Path::new(PROJECT_DIR), id);
            let file = file.to_string_lossy().replace('\\', "/");
            !paths.contains(&file)
        };
        read.left = left
            .into_iter()
            .filter(|(id, _)| there(id) && read.list.get(id).is_some())
            .collect();
        self.alternates = read;
        Ok(())
    }
}
