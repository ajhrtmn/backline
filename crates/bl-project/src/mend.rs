//! Mending a damaged song (alpha piece 3): what's wrong with its folder, in
//! plain words, each with ways to put it right that can be undone.
//!
//! - [`look`] reads a folder that isn't open and changes nothing in it, not
//!   even its lock. [`ProjectBundle::glance`] is for a song that's open: it
//!   asks how long its sounds are and reads none of them.
//! - [`judge`] turns what was found into what's said (no files in it).
//! - [`mend`] and [`ProjectBundle::mend`] do one fix, as files that change
//!   places ([`step`]).
//!
//! What's readable of a document is all or nothing: Loro has one checksum
//! over the whole of it. That's why there is always a second one, the newest
//! autosave ([`crate::autosaves`]). The list of sounds can be made again from
//! the sounds: an asset's id is the start of its fingerprint.

use crate::alternates::{self, copy_of, file_of, looks_like_a_song, Alternates, MAIN};
use crate::{autosaves, autosaves_in, ProjectBundle, ProjectError, Result, SessionLock};
use bl_assets::{Asset, AssetKind, Manifest, ProjectFolder, MANIFEST_FILE, PROJECT_DIR};
use bl_model::{Clip, Insert, NodeKind, Project, ProjectSnapshot};
use judge::{Ahead, Copy, Doc, Does, Found, Sound, SoundState, Source, State, Unset};
use search::{files_in, Want, SOUND_DIRS};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use step::{Made, New, Real, Swap};

pub mod judge;
pub mod search;
pub mod step;

#[cfg(test)]
mod tests;

/// Sounds the person goes on without: they aren't said again.
const LEFT_OUT: &str = "left-out.json";
/// Tracks a song started again from its sounds has at the most.
const MOST_AFRESH: usize = 1_000;
/// Copies beside a document that are looked into.
const MOST_COPIES: usize = 20;

fn no(why: impl Into<String>) -> ProjectError {
    ProjectError::Media(why.into())
}

/// A path as the song's own list has it.
fn within(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

fn doc_path(id: &str) -> String {
    let file = file_of(Path::new(PROJECT_DIR), id);
    file.to_string_lossy().replace('\\', "/")
}

pub(crate) fn read_doc(file: &Path) -> Option<Vec<u8>> {
    looks_like_a_song(file).then(|| std::fs::read(file).ok())?
}

// ------------------------------------------------------------- looking ----

/// The best copy there is of a document that can't be read.
fn best_copy(root: &Path, all: &Alternates, id: &str) -> Option<(Source, Vec<u8>)> {
    let dir = root.join(PROJECT_DIR);
    let kept = autosaves_in(&alternates::autosave_dir(&dir, id)).unwrap_or_default();
    let mut best: Option<(Source, Vec<u8>, Project)> = None;
    // The one with everything the others have, which is the newest unless
    // their names were mixed up; then a song's file under another's name.
    let mut maybe = |file: &Path, from: Source, sure: bool| {
        let Some(bytes) = read_doc(file) else { return };
        let Ok(p) = all.document(id, &bytes) else {
            return;
        };
        let more = |b: &Project| p.same_song(b) && p.has_all_of(b) && !b.has_all_of(&p);
        let better = best.as_ref().is_none_or(|(_, _, b)| more(b));
        if better && (sure || all.is_whose(id, &p)) {
            best = Some((from, bytes, p));
        }
    };
    for file in kept.iter().rev() {
        let at_ms = autosaves::written_ms(file).unwrap_or(0);
        maybe(file, Source::Autosave { at_ms }, false);
    }
    for file in misplaced(root, all, id) {
        let path = within(root, &file).unwrap_or_default();
        maybe(&file, Source::Misplaced { path }, false);
    }
    // One that doesn't say whose it is, where it belongs.
    for file in kept.iter().rev() {
        let at_ms = autosaves::written_ms(file).unwrap_or(0);
        maybe(file, Source::Autosave { at_ms }, true);
    }
    // Those made from it have all that it was when they were.
    for a in all.all().iter().filter(|a| a.id != id) {
        let saves = autosaves_in(&alternates::autosave_dir(&dir, &a.id)).unwrap_or_default();
        let files = std::iter::once(file_of(&dir, &a.id)).chain(saves.into_iter().rev());
        let Some(p) = files
            .filter_map(|f| all.document(&a.id, &read_doc(&f)?).ok())
            .next()
        else {
            continue;
        };
        for was in p.born().into_iter().filter_map(|b| p.made_from(b)) {
            let Some(bytes) = was.save().ok().filter(|_| all.is_whose(id, &was)) else {
                continue;
            };
            let more = |b: &Project| was.same_song(b) && was.has_all_of(b) && !b.has_all_of(&was);
            let better = best.as_ref().is_none_or(|(_, _, b)| more(b));
            if better && all.document(id, &bytes).is_ok() {
                let within = a.name.clone();
                best = Some((Source::Made { within }, bytes, was));
            }
        }
    }
    best.map(|(from, bytes, _)| (from, bytes))
}

/// The files in `Project`, with what repairs put aside, but none of what can
/// be made again: that may be gigabytes.
fn own_files(root: &Path) -> Vec<(PathBuf, u64)> {
    let dir = root.join(PROJECT_DIR);
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        match e.metadata() {
            Ok(m) if m.is_file() => out.push((e.path(), m.len())),
            Ok(m) if m.is_dir() && e.file_name() != crate::media::CACHE_DIR => {
                out.extend(files_in(&e.path()));
            }
            _ => {}
        }
    }
    out
}

/// Files that hold a song where none belongs, or another one's: a disk that
/// was put right by a program can mix up its names.
fn misplaced(root: &Path, all: &Alternates, id: &str) -> Vec<PathBuf> {
    let dir = root.join(PROJECT_DIR);
    // Whose place it lies in, if it's one's.
    let place_of = |f: &Path| {
        let mine = |a: &&alternates::Alternate| {
            let saves = alternates::autosave_dir(&dir, &a.id);
            file_of(&dir, &a.id) == f || f.parent() == Some(&saves)
        };
        all.all().iter().find(mine).map(|a| a.id.clone())
    };
    let at_home = |f: &Path| {
        place_of(f).is_some_and(|of| {
            let p = read_doc(f).and_then(|b| all.document(&of, &b).ok());
            of == id || p.is_some_and(|p| all.is_whose(&of, &p))
        })
    };
    let sounds = SOUND_DIRS.iter().flat_map(|d| files_in(&root.join(d)));
    let mut out: Vec<PathBuf> = (own_files(root).into_iter().chain(sounds))
        .map(|(f, _)| f)
        .filter(|f| looks_like_a_song(f) && !at_home(f))
        .collect();
    out.sort();
    out.truncate(MOST_COPIES);
    out
}

/// A file with something that the song hasn't: an autosave that was turned
/// down once, or the song itself where an older one took its place.
fn ahead(root: &Path, all: &Alternates, id: &str, song: &Project) -> Option<Ahead> {
    let kept = autosaves_in(&alternates::autosave_dir(&root.join(PROJECT_DIR), id));
    // What a repair put aside was put aside on purpose.
    let mended = root.join(PROJECT_DIR).join(step::MENDED_DIR);
    let strays = misplaced(root, all, id).into_iter();
    let strays = strays
        .filter(|f| !f.starts_with(&mended))
        .map(|f| (f, true));
    let kept = kept.unwrap_or_default().into_iter().rev();
    let mut files = strays.chain(kept.map(|f| (f, false)));
    let (file, stray) = files.find(|(f, _)| {
        let p = read_doc(f).and_then(|b| all.document(id, &b).ok());
        p.is_some_and(|p| song.same_song(&p) && all.is_whose(id, &p) && !song.has_all_of(&p))
    })?;
    let a = all.all().iter().find(|a| a.id == id)?;
    Some(Ahead {
        name: (!a.is_main()).then(|| a.name.clone()),
        path: within(root, &file)?,
        at_ms: autosaves::written_ms(&file)
            .or_else(|| written(&file))
            .unwrap_or(0),
        stray,
    })
}

/// When a file was last written, by the disk's clock.
fn written(file: &Path) -> Option<i64> {
    let at = file.metadata().ok()?.modified().ok()?;
    let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// A song that lies where a repair puts something else keeps a name it's
/// found by: it may be the only one there is.
fn keep_strays(root: &Path, all: &Alternates, swaps: &mut Vec<Swap>) {
    let mut taken: BTreeSet<String> = swaps.iter().map(|s| s.path.clone()).collect();
    let strays: BTreeSet<PathBuf> = (all.all().iter())
        .flat_map(|a| misplaced(root, all, &a.id))
        .collect();
    let moved: Vec<PathBuf> = (swaps.iter())
        .filter(|s| s.new != New::Gone)
        .map(|s| root.join(&s.path))
        .filter(|f| strays.contains(f))
        .collect();
    for file in moved {
        let names = (1..).map(|k| format!("{PROJECT_DIR}/Found song {k}.loro"));
        let mut free = names.filter(|p| !taken.contains(p) && !root.join(p).exists());
        if let Some(path) = free.next() {
            taken.insert(path.clone());
            swaps.push(swap(path, New::Like(file)));
        }
    }
}

/// The sounds a song plays.
fn played(s: &ProjectSnapshot, into: &mut BTreeSet<String>) {
    let clips = s.walk().into_iter().flat_map(|(_, n)| n.every_clip());
    let sounds = clips.filter(|c| !c.asset.is_empty());
    into.extend(sounds.map(|c| c.asset.clone()));
}

/// What an id says of a sound's fingerprint, if it's one we made.
fn hash_in(id: &str) -> Option<&str> {
    let hex = id.strip_prefix("a-")?;
    (hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

/// What's wrong with the sounds in the list, and with those that are played
/// but not in it. With `read`, each is read to the end.
fn sounds(
    root: &Path,
    list: &Manifest,
    played: &BTreeSet<String>,
    read: bool,
    go_on: &dyn Fn() -> bool,
) -> Vec<Sound> {
    let left = left_out(root);
    let mut out = Vec::new();
    for a in list.assets.values().take_while(|_| go_on()) {
        let file = root.join(&a.path);
        let state = match file.symlink_metadata() {
            Ok(m) if !m.is_file() => Some(SoundState::Missing),
            Ok(m) if m.len() < a.bytes => Some(SoundState::Short {
                has: m.len(),
                of: a.bytes,
            }),
            Ok(m) if m.len() > a.bytes => Some(SoundState::Changed),
            Ok(_) if read => match bl_assets::hash_file_while(&file, go_on) {
                Ok(h) if h == a.hash => None,
                Ok(_) => Some(SoundState::Changed),
                Err(_) => Some(SoundState::Missing),
            },
            Ok(_) => None,
            Err(_) => Some(SoundState::Missing),
        };
        if let Some(state) = state {
            out.push(Sound {
                id: a.id.clone(),
                path: a.path.clone(),
                state,
            });
        }
    }
    let unknown = played.iter().filter(|id| !list.assets.contains_key(*id));
    out.extend(unknown.map(|id| Sound {
        id: id.clone(),
        path: String::new(),
        state: SoundState::Missing,
    }));
    out.retain(|s| s.state != SoundState::Missing || !left.contains(&s.id));
    out
}

fn left_out(root: &Path) -> BTreeSet<String> {
    let file = root.join(PROJECT_DIR).join(LEFT_OUT);
    let small = file.metadata().is_ok_and(|m| m.len() < 1 << 24);
    let read = small.then(|| std::fs::read(file).ok()).flatten();
    read.and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Files a cloud folder made of a document, with the document each is of.
pub(crate) fn copies_beside(root: &Path) -> Vec<(PathBuf, String)> {
    let dir = root.join(PROJECT_DIR);
    let mut out = Vec::new();
    for (dir, within) in [(dir.join(alternates::ALTERNATES_DIR), true), (dir, false)] {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if let Some(of) = copy_of(&f.path(), within) {
                if f.file_type().is_ok_and(|t| t.is_file()) {
                    out.push((f.path(), of));
                }
            }
        }
    }
    out.sort();
    out.truncate(MOST_COPIES);
    out
}

/// A copy, if it's one of this song: whether there's anything new in it.
fn copy_beside(root: &Path, file: &Path, of: &Project) -> Option<Copy> {
    let p = Project::load(&read_doc(file)?, None).ok()?;
    of.same_song(&p).then(|| Copy {
        path: within(root, file).unwrap_or_default(),
        news: !of.has_all_of(&p),
    })
}

/// Plugins whose settings aren't there. Read as well with `read`.
fn unset(root: &Path, s: &ProjectSnapshot, read: bool) -> Vec<Unset> {
    let mut out = Vec::new();
    let nodes = s.walk();
    let slots = |all: &[Insert]| -> Vec<(Option<usize>, Insert)> {
        (0..).map(Some).zip(all.iter().cloned()).collect()
    };
    let master = (None, None, slots(&s.master_inserts));
    let tracks = nodes.iter().map(|(_, n)| {
        let own = n.instrument.iter().map(|i| (None, i.clone()));
        let all = own.chain(slots(&n.inserts)).collect();
        (Some(n.id), Some(n.name.clone()), all)
    });
    for (on, track, inserts) in std::iter::once(master).chain(tracks) {
        for (slot, i) in inserts.into_iter().filter(|(_, i)| !i.bypass) {
            let Some(hash) = &i.state else { continue };
            let there = match read {
                true => bl_assets::states::read_state(root, hash).is_ok(),
                false => bl_assets::states::has_state(root, hash),
            };
            if !there {
                out.push(Unset {
                    plugin: i.kind.clone(),
                    track: track.clone(),
                    on,
                    slot,
                });
            }
        }
    }
    out
}

/// What there is in a song's folder and what's wrong with it. Changes nothing
/// in it. With `read`, every sound is read to its end; without, a sound that
/// changed but is as long as it was isn't seen.
pub fn look(root: &Path, read: bool) -> Result<Found> {
    look_while(root, read, &|| true).and_then(|f| f.ok_or_else(|| no("it was given up")))
}

/// The same for as long as `go_on` says so, on any thread. `None` if it was
/// given up.
pub fn look_while(root: &Path, read: bool, go_on: &dyn Fn() -> bool) -> Result<Option<Found>> {
    let dir = root.join(PROJECT_DIR);
    if !dir.is_dir() {
        return Err(bl_assets::AssetError::NotAProject(root.into()).into());
    }
    let all = Alternates::read(&dir);
    let (mut list, whole_list) = ProjectFolder::salvage(root);
    let mut found = Found {
        open: all.open_id().into(),
        list_damaged: !whole_list,
        ..Found::default()
    };
    let mut plays = BTreeSet::new();
    let beside = copies_beside(root);
    for a in all.all() {
        let file = file_of(&dir, &a.id);
        let doc = read_doc(&file).and_then(|b| all.document(&a.id, &b).ok());
        let state = match (&doc, file.symlink_metadata()) {
            (Some(_), _) => State::Whole,
            (None, Ok(_)) => State::Damaged,
            (None, Err(_)) => State::Missing,
        };
        if let Some(p) = &doc {
            let song = p.snapshot();
            played(&song, &mut plays);
            if a.id == found.open {
                found.unset = unset(root, &song, read);
            }
            let of = beside.iter().filter(|(_, of)| *of == a.id);
            let copies = of.filter_map(|(f, _)| copy_beside(root, f, p));
            found.copies.extend(copies);
            if read {
                found.ahead.extend(ahead(root, &all, &a.id, p));
            }
        }
        found.docs.push(Doc {
            id: a.id.clone(),
            name: a.name.clone(),
            main: a.is_main(),
            from: match state {
                State::Whole => None,
                _ => best_copy(root, &all, &a.id).map(|(s, _)| s),
            },
            state,
        });
    }
    // Those played but unknown are found again with the list.
    if found.list_damaged {
        plays.clear();
    }
    found.sounds = sounds(root, &list, &plays, read, go_on);
    if read && !found.list_damaged && go_on() {
        found.unlisted = add_unlisted(root, &mut list);
    }
    found.files = SOUND_DIRS
        .iter()
        .flat_map(|d| files_in(&root.join(d)))
        .filter(|(f, _)| bl_assets::decode::is_audio(f))
        .count();
    Ok(go_on().then_some(found))
}

// ------------------------------------------------------------- mending ----

fn list_bytes(m: &Manifest) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(m).map_err(|e| no(e.to_string()))
}

fn swap(path: impl Into<String>, new: New) -> Swap {
    Swap {
        path: path.into(),
        new,
    }
}

fn list_swap(m: &Manifest) -> Result<Swap> {
    let path = format!("{PROJECT_DIR}/{MANIFEST_FILE}");
    Ok(swap(path, New::Bytes(list_bytes(m)?)))
}

/// These files came back or went, and the list goes by that. Says whether it
/// changed.
pub(crate) fn list_again(
    root: &Path,
    list: &mut BTreeMap<String, Asset>,
    paths: &[String],
) -> bool {
    let mut changed = false;
    for path in paths {
        let file = root.join(path);
        let there = file.symlink_metadata().is_ok_and(|m| m.is_file());
        let listed = list
            .values()
            .find(|a| a.path == *path)
            .map(|a| a.id.clone());
        match (there, listed) {
            (false, Some(id)) => {
                list.remove(&id);
            }
            (true, None) => {
                let kinds = [
                    AssetKind::Audio,
                    AssetKind::Sample,
                    AssetKind::Bounce,
                    AssetKind::Midi,
                ];
                let within = |k: &AssetKind| path.starts_with(&format!("{}/", k.dir()));
                let (Some(kind), Ok(hash)) =
                    (kinds.into_iter().find(within), bl_assets::hash_file(&file))
                else {
                    continue;
                };
                let id = format!("a-{}", &hash[..16]);
                let bytes = file.metadata().map_or(0, |m| m.len());
                list.entry(id.clone()).or_insert(Asset {
                    id,
                    hash,
                    path: path.clone(),
                    kind,
                    bytes,
                    flaws: Default::default(),
                });
            }
            _ => continue,
        }
        changed = true;
    }
    changed
}

/// Add every sound file that's in the song's folders and not in its list.
/// Gives how many came in.
fn add_unlisted(root: &Path, list: &mut Manifest) -> usize {
    let known: BTreeSet<String> = list.assets.values().map(|a| a.path.clone()).collect();
    let mut added = 0;
    for kind in [
        AssetKind::Audio,
        AssetKind::Sample,
        AssetKind::Bounce,
        AssetKind::Midi,
    ] {
        for (file, bytes) in files_in(&root.join(kind.dir())) {
            let Some(path) = within(root, &file).filter(|p| step::is_ours(p)) else {
                continue;
            };
            let midi = kind == AssetKind::Midi && path.to_ascii_lowercase().ends_with(".mid");
            if known.contains(&path) || !(midi || search::is_sound(&file)) {
                continue;
            }
            let Ok(hash) = bl_assets::hash_file(&file) else {
                continue;
            };
            let id = format!("a-{}", &hash[..16]);
            // One that's listed and has gone from its place is this one.
            if let Some(a) = list.assets.get(&id) {
                if a.hash != hash || root.join(&a.path).is_file() {
                    continue;
                }
            }
            added += 1;
            let asset = Asset {
                id: id.clone(),
                hash,
                path,
                kind,
                bytes,
                flaws: Default::default(),
            };
            list.assets.insert(id, asset);
        }
    }
    added
}

/// A name for a file that isn't in the song yet.
fn free_path(root: &Path, taken: &BTreeSet<String>, like: &Path) -> String {
    let stem = like.file_stem().unwrap_or_default().to_string_lossy();
    let named = bl_assets::decode::is_audio(like);
    let stem = match named {
        true => bl_assets::safe_file_name(&stem),
        false => "Found sound".into(),
    };
    let end = like.extension().and_then(|e| e.to_str());
    let end = end.filter(|_| named).unwrap_or("wav");
    let dir = AssetKind::Audio.dir();
    let names = std::iter::once(format!("{dir}/{stem}.{end}"))
        .chain((2..).map(|k| format!("{dir}/{stem} {k}.{end}")));
    let mut free = names.filter(|p| !taken.contains(p) && !root.join(p).exists());
    free.next().unwrap_or_default()
}

fn plural(n: usize, one: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    }
}

/// Look for all that's missing or changed.
fn find(
    root: &Path,
    plays: &BTreeSet<String>,
    place: Option<&Path>,
) -> Result<(Vec<Swap>, String)> {
    let (mut list, _) = ProjectFolder::salvage(root);
    // One that's what it was, where only its length in the list isn't.
    let mut put_right = 0;
    for a in list.assets.values_mut() {
        let file = root.join(&a.path);
        let long = file.symlink_metadata().ok().filter(|m| m.is_file());
        let long = long.map(|m| m.len()).filter(|n| *n != a.bytes);
        let same = || bl_assets::hash_file(&file).is_ok_and(|h| h == a.hash);
        if let Some(n) = long.filter(|_| same()) {
            a.bytes = n;
            put_right += 1;
        }
    }
    let bad = sounds(root, &list, plays, true, &|| true);
    let wants: Vec<Want> = bad
        .iter()
        .filter_map(|s| match list.assets.get(&s.id) {
            Some(a) => Some(Want {
                id: a.id.clone(),
                hash: a.hash.clone(),
                bytes: Some(a.bytes),
            }),
            None => Some(Want {
                id: s.id.clone(),
                hash: hash_in(&s.id)?.into(),
                bytes: None,
            }),
        })
        .collect();
    let mut got = std::collections::HashMap::new();
    // Nearest first, and no further once all are found.
    let own = root.join(PROJECT_DIR);
    let mut places = vec![(own.clone(), true)];
    places.extend(SOUND_DIRS.iter().map(|d| (root.join(d), true)));
    places.extend(place.map(|p| (p.to_path_buf(), true)));
    for song in beside_song(root) {
        places.extend(SOUND_DIRS.iter().map(|d| (song.join(d), false)));
    }
    for (dir, any_length) in places {
        let files = || match dir == own {
            true => own_files(root),
            false => files_in(&dir),
        };
        let still: Vec<Want> = wants
            .iter()
            .filter(|w| !got.contains_key(&w.id) && (any_length || w.bytes.is_some()))
            .cloned()
            .collect();
        if !still.is_empty() {
            got.extend(search::find(&still, &files()));
        }
    }
    // Once more here, whatever length the list says: that may be what's wrong.
    let still = wants.iter().filter(|w| !got.contains_key(&w.id));
    let still: Vec<Want> = still
        .filter_map(|w| {
            Some(Want {
                hash: hash_in(&w.id)?.into(),
                bytes: None,
                ..w.clone()
            })
        })
        .collect();
    if !still.is_empty() {
        let mut files = own_files(root);
        files.extend(SOUND_DIRS.iter().flat_map(|d| files_in(&root.join(d))));
        got.extend(search::find(&still, &files));
    }
    if got.is_empty() && put_right == 0 {
        return Err(no(match wants.len() {
            0 => "nothing is missing".to_owned(),
            1 => "it isn't in this song or those beside it: choose a folder to look in".to_owned(),
            n => format!(
                "none of the {n} is in this song or those beside it: choose a folder to look in"
            ),
        }));
    }
    let mut swaps = Vec::new();
    let mut from_outside = Vec::new();
    // First those that are in the song under another name, where only the list
    // was wrong: nothing may come in their place.
    for w in &wants {
        let Some(file) = got.get(&w.id) else { continue };
        let mut a = match list.assets.get(&w.id) {
            Some(a) => a.clone(),
            None => Asset {
                id: w.id.clone(),
                hash: bl_assets::hash_file(file)?,
                path: String::new(),
                kind: AssetKind::Audio,
                bytes: file.metadata()?.len(),
                flaws: Default::default(),
            },
        };
        let dir = format!("{}/", a.kind.dir());
        // What was found is what it is, whatever the list said of it.
        a.bytes = file.metadata()?.len();
        a.hash = bl_assets::hash_file(file)?;
        let here = within(root, file).filter(|p| step::is_ours(p) && p.starts_with(&dir));
        match here {
            Some(path) => a.path = path,
            None => from_outside.push((a.id.clone(), file)),
        }
        list.assets.insert(a.id.clone(), a);
    }
    for (id, file) in from_outside {
        let others = list.assets.values().filter(|a| a.id != id);
        let taken: BTreeSet<String> = others.map(|a| a.path.clone()).collect();
        let Some(a) = list.assets.get_mut(&id) else {
            continue;
        };
        if a.path.is_empty() || taken.contains(&a.path) {
            a.path = free_path(root, &taken, file);
        }
        swaps.push(swap(a.path.clone(), New::Like(file.clone())));
    }
    swaps.push(list_swap(&list)?);
    let left = wants.len() - got.len();
    let says = match left {
        0 if got.is_empty() => "The list is right again".into(),
        0 => format!("Found {}", plural(got.len(), "sound")),
        n => format!("Found {}; {n} still missing", plural(got.len(), "sound")),
    };
    Ok((swaps, says))
}

/// The other songs in the folder this one is in.
fn beside_song(root: &Path) -> Vec<PathBuf> {
    let around = root.parent().and_then(|p| std::fs::read_dir(p).ok());
    let mut out: Vec<PathBuf> = around
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| p != root && p.extension().is_some_and(|e| e == "backline"))
        .collect();
    out.sort();
    out.truncate(500);
    out
}

/// A new song with the sounds that are there, each where it was recorded.
fn afresh(root: &Path) -> Result<(Vec<Swap>, String)> {
    let (mut list, _) = ProjectFolder::salvage(root);
    add_unlisted(root, &mut list);
    let title = root.file_stem().unwrap_or_default().to_string_lossy();
    let mut p = Project::new(None)?;
    p.set_title(&title)?;
    let rate = p.snapshot().sample_rate;
    let mut all: Vec<&Asset> = (list.assets.values())
        .filter(|a| a.kind == AssetKind::Audio)
        .collect();
    all.sort_by(|a, b| a.path.cmp(&b.path));
    let mut n = 0;
    for a in all.into_iter().take(MOST_AFRESH) {
        let file = root.join(&a.path);
        let Ok(info) = crate::media::info_of(&file) else {
            continue;
        };
        let length = i64::try_from(info.frames_at(rate)).unwrap_or(0);
        if length == 0 {
            continue;
        }
        let stamp = bl_assets::bwf::read_time_reference(&file).ok().flatten();
        let at = i128::from(stamp.unwrap_or(0)) * i128::from(rate) / i128::from(info.sample_rate);
        // A stamp of a day is a clock's, from another program.
        let hours = 12 * 3_600 * i128::from(rate);
        let start = if at < hours { at as i64 } else { 0 };
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let track = p.add_node(None, NodeKind::AudioTrack, &name)?;
        p.add_clip(
            track,
            &Clip {
                asset: a.id.clone(),
                start,
                length,
                ..Default::default()
            },
        )?;
        n += 1;
    }
    let swaps = vec![
        swap(doc_path(MAIN), New::Bytes(p.save()?)),
        list_swap(&list)?,
    ];
    Ok((swaps, format!("A new song with {}", plural(n, "sound"))))
}

/// The files that change for a fix, and what it's called once it's done.
fn plan(root: &Path, does: &Does, now_ms: i64) -> Result<(Vec<Swap>, String)> {
    let (mut swaps, says) = changes(root, does, now_ms)?;
    let all = Alternates::read(&root.join(PROJECT_DIR));
    keep_strays(root, &all, &mut swaps);
    Ok((swaps, says))
}

fn changes(root: &Path, does: &Does, now_ms: i64) -> Result<(Vec<Swap>, String)> {
    let dir = root.join(PROJECT_DIR);
    let all = Alternates::read(&dir);
    let named = |id: &str| {
        let a = all.all().iter().find(|a| a.id == id);
        a.ok_or_else(|| no("there's no such Alternate"))
    };
    let whole = |id: &str| {
        let doc = read_doc(&file_of(&dir, id)).map(|b| all.document(id, &b));
        doc.unwrap_or_else(|| Err(no("that song can't be read: mend it first")))
    };
    let the_copy = |path: &str| {
        let file = root.join(path);
        let mut known = copies_beside(root);
        for a in all.all() {
            let kept = autosaves_in(&alternates::autosave_dir(&dir, &a.id));
            known.extend(
                kept.unwrap_or_default()
                    .into_iter()
                    .map(|f| (f, a.id.clone())),
            );
            let strays = misplaced(root, &all, &a.id).into_iter();
            let its = |f: &PathBuf| {
                let p = read_doc(f).and_then(|b| all.document(&a.id, &b).ok());
                p.is_some_and(|p| all.is_whose(&a.id, &p))
            };
            known.extend(strays.filter(its).map(|f| (f, a.id.clone())));
        }
        let known = known.into_iter().find(|(f, _)| *f == file);
        let (file, of) = known.ok_or_else(|| no("there's no such copy of the song"))?;
        let bytes = read_doc(&file).ok_or_else(|| no("that copy can't be read"))?;
        Ok::<_, ProjectError>((Project::load(&bytes, None)?, bytes, of))
    };
    let listed = |id: &str| {
        let (list, _) = ProjectFolder::salvage(root);
        let a = list.assets.get(id).cloned();
        a.map(|a| (list, a))
            .ok_or_else(|| no("there's no such sound in the song's list"))
    };
    Ok(match does {
        Does::Take(id) => {
            let a = named(id)?;
            if whole(id).is_ok() {
                return Err(no(format!("\"{}\" is whole already", a.name)));
            }
            let (from, bytes) = best_copy(root, &all, id)
                .ok_or_else(|| no(format!("there's no copy left of \"{}\"", a.name)))?;
            let how = match from {
                Source::Autosave { at_ms } => format!("as it was {}", judge::ago(at_ms, now_ms)),
                Source::Made { within } => format!("as it was when \"{within}\" was made from it"),
                Source::Misplaced { path } => format!("found as {path}"),
            };
            let what = match a.is_main() {
                true => "The song".to_owned(),
                false => format!("\"{}\"", a.name),
            };
            let new = vec![swap(doc_path(id), New::Bytes(bytes))];
            (new, format!("{what} is back, {how}"))
        }
        Does::Drop(id) => {
            let a = named(id)?;
            if a.is_main() {
                return Err(no("the song itself stays"));
            }
            let list = swap(
                format!("{PROJECT_DIR}/{}", alternates::LIST_FILE),
                New::Bytes(all.without(id)?),
            );
            let new = vec![swap(doc_path(id), New::Gone), list];
            (new, format!("The song goes on without \"{}\"", a.name))
        }
        Does::Open(id) => {
            whole(id)?;
            let path = format!("{PROJECT_DIR}/{}", alternates::LIST_FILE);
            let new = vec![swap(path, New::Bytes(all.opening(id)?))];
            (new, format!("The song opens as \"{}\"", named(id)?.name))
        }
        Does::Afresh => {
            if whole(MAIN).is_ok() {
                return Err(no("the song can be read: there's no need to start again"));
            }
            afresh(root)?
        }
        Does::List => {
            let (mut list, _) = ProjectFolder::salvage(root);
            add_unlisted(root, &mut list);
            let says = format!("The list has {}", plural(list.assets.len(), "sound"));
            (vec![list_swap(&list)?], says)
        }
        Does::Find(place) => {
            let mut plays = BTreeSet::new();
            for a in all.all() {
                if let Ok(p) = whole(&a.id) {
                    played(&p.snapshot(), &mut plays);
                }
            }
            find(root, &plays, place.as_deref())?
        }
        Does::Keep(id) => {
            let (mut list, mut a) = listed(id)?;
            let file = root.join(&a.path);
            if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err(no("that sound isn't there"));
            }
            a.hash = bl_assets::hash_file(&file)?;
            a.bytes = file.metadata()?.len();
            let says = format!("\"{}\" is used as it is", a.path);
            list.assets.insert(a.id.clone(), a);
            (vec![list_swap(&list)?], says)
        }
        Does::Without(id) => {
            let mut left = left_out(root);
            left.insert(id.clone());
            let bytes = serde_json::to_vec(&left).map_err(|e| no(e.to_string()))?;
            let path = format!("{PROJECT_DIR}/{LEFT_OUT}");
            let new = vec![swap(path, New::Bytes(bytes))];
            (new, "The song goes on without that sound".into())
        }
        Does::Together(path) => {
            let (copy, bytes, of) = the_copy(path)?;
            let mut p = whole(&of)?;
            if !p.same_song(&copy) {
                return Err(no("that's another song"));
            }
            // An autosave stays where it is: it's thinned out with the others.
            let mut new = match path.contains("/Autosave/") {
                true => Vec::new(),
                false => vec![swap(path.clone(), New::Gone)],
            };
            if p.has_all_of(&copy) {
                if new.is_empty() {
                    return Err(no("everything in it is in the song already"));
                }
                return Ok((new, "The old copy is put away".into()));
            }
            p.import(&bytes)?;
            all.document(&of, &p.save()?)?;
            // Sounds that were added there are in the folder, not in the list.
            let (mut list, _) = ProjectFolder::salvage(root);
            let mut plays = BTreeSet::new();
            played(&p.snapshot(), &mut plays);
            if plays.iter().any(|id| !list.assets.contains_key(id)) {
                add_unlisted(root, &mut list);
                new.push(list_swap(&list)?);
            }
            new.push(swap(doc_path(&of), New::Bytes(p.save()?)));
            (new, "The two are one song again".into())
        }
        Does::Beside(path) => {
            let (copy, _, of) = the_copy(path)?;
            let p = copy.fork_now(None)?;
            let (id, name, list) = all.with("Other copy", &of, &p, now_ms)?;
            let new = vec![
                swap(doc_path(&id), New::Bytes(p.save()?)),
                swap(
                    format!("{PROJECT_DIR}/{}", alternates::LIST_FILE),
                    New::Bytes(list),
                ),
                swap(path.clone(), New::Gone),
            ];
            (new, format!("It's the Alternate \"{name}\" now"))
        }
        Does::Bypass(..) => return Err(no("open the song first")),
    })
}

/// Where missing sounds were found: looked for ahead, on a thread, so that
/// the song that's open needn't wait while whole folders are read.
pub struct Planned {
    does: Does,
    swaps: Vec<Swap>,
    says: String,
    /// The list of sounds it was worked out for.
    list: Option<Vec<u8>>,
}

fn list_now(root: &Path) -> Option<Vec<u8>> {
    std::fs::read(root.join(PROJECT_DIR).join(MANIFEST_FILE)).ok()
}

/// Look for a song's missing sounds without changing anything. The same fix
/// is then made at once ([`ProjectBundle::expect`]).
pub fn work_out(root: &Path, does: &Does, now_ms: i64) -> Result<Planned> {
    let list = list_now(root);
    let (swaps, says) = plan(root, does, now_ms)?;
    Ok(Planned {
        does: does.clone(),
        swaps,
        says,
        list,
    })
}

/// Work on a folder that isn't open, and leave its lock as it was.
fn closed<T>(root: &Path, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let (lock, unclean) = SessionLock::acquire(&root.join(PROJECT_DIR))?;
    let done = step::finish(&Real, root).and_then(|_| work());
    if !unclean {
        lock.release();
    }
    done
}

/// Finish a repair the power went in the middle of.
pub(crate) fn finish(root: &Path) -> Result<()> {
    closed(root, || Ok(()))
}

/// Mend a song that isn't open. Says what came of it.
pub fn mend(root: &Path, does: &Does, now_ms: i64) -> Result<String> {
    closed(root, || {
        let (swaps, says) = plan(root, does, now_ms)?;
        step::make(&Real, root, &says, now_ms, &swaps)?;
        Ok(says)
    })
}

/// Take the last repair back, or make it again, in a song that isn't open.
pub fn unmend(root: &Path, again: bool) -> Result<Made> {
    closed(root, || {
        let made = match again {
            false => step::undo(&Real, root)?,
            true => step::redo(&Real, root)?,
        };
        if made.clean {
            put_in_order(root, &made)?;
        }
        Ok(made)
    })
}

/// The list of a song that isn't open, after a clean-up was taken back or
/// made again.
fn put_in_order(root: &Path, made: &Made) -> Result<()> {
    let (mut list, whole) = ProjectFolder::salvage(root);
    if whole && list_again(root, &mut list.assets, &made.paths) {
        let file = root.join(PROJECT_DIR).join(MANIFEST_FILE);
        bl_assets::write_atomic(file, &list_bytes(&list)?)?;
    }
    Ok(())
}

/// Do the best fix of everything that keeps the song from opening. Gives what
/// was done.
pub fn mend_to_open(root: &Path, now_ms: i64) -> Result<Vec<String>> {
    let mut done = Vec::new();
    // The song and its list, each once at the most.
    for _ in 0..3 {
        let troubles = look(root, false)?.troubles(now_ms);
        let Some(t) = troubles.into_iter().find(|t| t.stops) else {
            break;
        };
        let best = t.fixes.first().ok_or_else(|| no(t.says.clone()))?;
        done.push(mend(root, &best.does, now_ms)?);
    }
    Ok(done)
}

impl ProjectBundle {
    /// What's wrong with the song that's open, without reading its sounds.
    pub fn glance(&self) -> Found {
        self.found(false)
    }

    /// The same, with every sound read to its end.
    pub fn examine(&self) -> Found {
        self.found(true)
    }

    fn found(&self, read: bool) -> Found {
        let root = self.root();
        let dir = self.dir();
        let song = self.project().snapshot();
        let mut plays = BTreeSet::new();
        played(&song, &mut plays);
        if read {
            for a in self.alternates() {
                let _ = self.look_at(&a.id, |p| {
                    played(&p.snapshot(), &mut plays);
                    Ok(())
                });
            }
        }
        let docs = self.alternates().iter().map(|a| {
            let file = file_of(&dir, &a.id);
            let whole = match read {
                true => self.look_at(&a.id, |_| Ok(())).is_ok(),
                // One in memory is written again when the song is saved.
                false => self.is_in_memory(&a.id) || looks_like_a_song(&file),
            };
            let state = match whole {
                true => State::Whole,
                false if file.exists() => State::Damaged,
                false => State::Missing,
            };
            let from = match state {
                State::Whole => None,
                _ => best_copy(root, &self.alternates, &a.id).map(|(s, _)| s),
            };
            Doc {
                id: a.id.clone(),
                name: a.name.clone(),
                main: a.is_main(),
                state,
                from,
            }
        });
        let docs = docs.collect();
        let copies = copies_beside(root).into_iter().filter_map(|(f, of)| {
            let look = |p: &Project| Ok(copy_beside(root, &f, p));
            self.look_at(&of, look).ok().flatten()
        });
        let ahead = self.alternates().iter().filter(|_| read).filter_map(|a| {
            let look = |p: &Project| Ok(ahead(root, &self.alternates, &a.id, p));
            self.look_at(&a.id, look).ok().flatten()
        });
        Found {
            ahead: ahead.collect(),
            unlisted: match read {
                true => add_unlisted(root, &mut self.folder().manifest().clone()),
                false => 0,
            },
            docs,
            open: self.open_alternate().id.clone(),
            list_damaged: false,
            sounds: sounds(root, self.folder().manifest(), &plays, read, &|| true),
            copies: copies.collect(),
            unset: unset(root, &song, read),
            files: 0,
        }
    }

    /// Mend something in the song that's open. Its undo stays, but for a
    /// document that was taken from somewhere else.
    pub fn mend(&mut self, does: &Does, now_ms: i64) -> Result<String> {
        if let Does::Bypass(on, slot) = does {
            let strip = on.map_or(bl_model::Strip::Master, bl_model::Strip::Node);
            match (slot, on) {
                (Some(slot), _) => self.project_mut().set_insert_bypass(strip, *slot, true)?,
                (None, Some(track)) => self.project_mut().set_instrument_bypass(*track, true)?,
                (None, None) => return Err(no("the master has no instrument")),
            }
            return Ok("It's left out for now".into());
        }
        // What's on disk is what's worked on from here.
        self.save_if_changed()?;
        self.save_left()?;
        let copy = match does {
            Does::Together(path) => read_doc(&self.root().join(path)),
            _ => None,
        };
        // The song may have changed since: what was found may not be all.
        let ahead = self.planned.take().filter(|p| {
            p.does == *does && matches!(does, Does::Find(_)) && p.list == list_now(self.root())
        });
        let (swaps, says) = match ahead {
            Some(p) => (p.swaps, p.says),
            None => plan(self.root(), does, now_ms)?,
        };
        step::make(&Real, self.root(), &says, now_ms, &swaps)?;
        let paths: Vec<String> = swaps.into_iter().map(|s| s.path).collect();
        if let Err(e) = self.arrive(&paths, copy) {
            // What's in memory and what's on disk are never two things.
            step::undo(&Real, self.root())?;
            self.arrive(&paths, None)?;
            return Err(e);
        }
        Ok(says)
    }

    /// The next repair was worked out ahead.
    pub fn expect(&mut self, planned: Planned) {
        self.planned = Some(planned);
    }

    /// Take the last repair back, or make it again.
    pub fn unmend(&mut self, again: bool) -> Result<Made> {
        self.save_if_changed()?;
        self.save_left()?;
        let was = self.folder().manifest().clone();
        let made = match again {
            false => step::undo(&Real, self.root())?,
            true => step::redo(&Real, self.root())?,
        };
        if made.clean {
            self.relist(&made)?;
            return Ok(made);
        }
        // The song may have been damaged before: then it can't be the one
        // that's open.
        if let Err(e) = self.arrive(&made.paths, None) {
            match again {
                false => step::redo(&Real, self.root())?,
                true => step::undo(&Real, self.root())?,
            };
            self.arrive(&made.paths, None)?;
            tracing::info!("{e}");
            return Err(no(
                "the song couldn't be opened as it was before that: close it, then take it back",
            ));
        }
        // What was recorded since isn't in a list from before.
        let mut plays = BTreeSet::new();
        played(&self.project().snapshot(), &mut plays);
        let root = self.root().to_owned();
        let since = was.assets.into_values().filter(|a| {
            plays.contains(&a.id)
                && self.folder().get(&a.id).is_none()
                && root.join(&a.path).is_file()
        });
        let since: Vec<Asset> = since.collect();
        if !since.is_empty() {
            let list = self.folder_mut().list_mut();
            list.extend(since.into_iter().map(|a| (a.id.clone(), a)));
            self.folder().save()?;
        }
        Ok(made)
    }

    /// These files of the song were changed: read what's in memory of them
    /// again. `copy` is what came into the open one, which keeps its undo.
    fn arrive(&mut self, paths: &[String], copy: Option<Vec<u8>>) -> Result<()> {
        let open = self.open_alternate().id.clone();
        let list = format!("{PROJECT_DIR}/{MANIFEST_FILE}");
        let folder = match paths.contains(&list) {
            true => Some(ProjectFolder::open(self.root())?),
            false => None,
        };
        if paths.contains(&doc_path(&open)) {
            let dir = self.dir();
            match copy {
                Some(bytes) => self.project_mut().import(&bytes)?,
                None => {
                    let p = Self::read_alternate(&dir, &self.alternates, &open, None)?;
                    *self.project_mut() = p;
                }
            }
            let mark = self.project().mark();
            self.saved.replace(Some(mark));
        }
        if let Some(f) = folder {
            *self.folder_mut() = f;
        }
        if paths
            .iter()
            .any(|p| p.ends_with(".loro") || p.ends_with(alternates::LIST_FILE))
        {
            self.reread_alternates(paths)?;
        }
        Ok(())
    }
}
