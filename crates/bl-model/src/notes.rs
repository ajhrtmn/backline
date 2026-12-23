//! Notes in MIDI clips (M4). A MIDI clip is a clip on an instrument track;
//! its notes live in the clip's `notes` map, keyed by note id, each a list
//! `[pitch, start, length, velocity]`. Times are ticks
//! ([`TICKS_PER_QUARTER`] to a quarter note) from the clip's content origin
//! (`clip.start - clip.offset`), so trimming or splitting a clip moves its
//! window over the notes without rewriting them, as with audio.
//!
//! Notes are edited one map entry at a time, so two people changing
//! different notes of one clip both keep their edits. Clip edits (move,
//! trim, fades) never rewrite the notes.

use crate::{ClipId, ModelError, NodeKind, Project, Result};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Ticks in a quarter note.
pub const TICKS_PER_QUARTER: i64 = 960;
/// Most notes one clip may hold.
pub const MAX_NOTES_PER_CLIP: usize = 65_536;
/// Latest a note may end, in ticks: 100,000 bars of 4/4.
pub const MAX_TICK: i64 = TICKS_PER_QUARTER * 4 * 100_000;

/// A note's id: unique in its clip and kept for the note's life.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NoteId(pub String);

impl std::fmt::Display for NoteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One note. `pitch` is a MIDI note number (60 = middle C).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Empty when passed to [`Project::add_notes`], which assigns one.
    pub id: NoteId,
    pub pitch: u8,
    /// Ticks from the clip's content origin.
    pub start: i64,
    /// Ticks, at least 1.
    pub length: i64,
    /// 1–127.
    pub velocity: u8,
}

impl Note {
    /// A note without an id yet.
    pub fn new(pitch: u8, start: i64, length: i64, velocity: u8) -> Note {
        Note {
            id: NoteId::default(),
            pitch,
            start,
            length,
            velocity,
        }
    }

    /// One past the note's last tick.
    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.length)
    }

    fn check(&self) -> Result<()> {
        if self.pitch > 127 {
            return Err(ModelError::Invalid(format!(
                "note {} is above the highest MIDI note (127)",
                self.pitch
            )));
        }
        if !(1..=127).contains(&self.velocity) {
            return Err(ModelError::Invalid(
                "a note's velocity is from 1 to 127".into(),
            ));
        }
        if self.start < 0 || self.length < 1 || self.end() > MAX_TICK {
            return Err(ModelError::Invalid(
                "a note must start at or after its clip's start and last at least a tick".into(),
            ));
        }
        Ok(())
    }
}

fn int(v: &LoroValue) -> Option<i64> {
    match v {
        LoroValue::I64(x) => Some(*x),
        LoroValue::Double(x) if x.is_finite() => Some(x.clamp(-1e15, 1e15) as i64),
        _ => None,
    }
}

/// A note from its stored list, or `None` when it's damaged. Values are
/// clamped into range rather than refused where that keeps the music
/// (a velocity of 200 plays at 127), refused where it can't (no pitch).
fn note_from(id: &str, v: &LoroValue) -> Option<Note> {
    let LoroValue::List(f) = v else { return None };
    if f.len() < 4 || id.is_empty() || id.len() > 64 {
        return None;
    }
    let pitch = int(&f[0])?;
    let start = int(&f[1])?;
    let length = int(&f[2])?;
    let velocity = int(&f[3])?;
    if !(0..=127).contains(&pitch) || !(0..MAX_TICK).contains(&start) || length < 1 {
        return None;
    }
    Some(Note {
        id: NoteId(id.to_string()),
        pitch: pitch as u8,
        start,
        length: length.min(MAX_TICK - start),
        velocity: velocity.clamp(1, 127) as u8,
    })
}

/// A clip's notes from its `notes` field (deep value), sorted by start,
/// then pitch, then id, and capped at [`MAX_NOTES_PER_CLIP`].
pub(crate) fn read_notes(v: Option<&LoroValue>) -> Vec<Note> {
    let Some(LoroValue::Map(m)) = v else {
        return Vec::new();
    };
    let mut out: Vec<Note> = m
        .iter()
        .filter_map(|(id, v)| note_from(id, v))
        .take(MAX_NOTES_PER_CLIP)
        .collect();
    out.sort_by(|a, b| (a.start, a.pitch, &a.id).cmp(&(b.start, b.pitch, &b.id)));
    out
}

fn note_value(n: &Note) -> LoroValue {
    LoroValue::List(
        vec![
            LoroValue::I64(i64::from(n.pitch)),
            LoroValue::I64(n.start),
            LoroValue::I64(n.length),
            LoroValue::I64(i64::from(n.velocity)),
        ]
        .into(),
    )
}

/// Write `notes` (with their ids) into a new clip map: a clip moved to
/// another track, split or duplicated.
pub(crate) fn write_all_notes(clip: &LoroMap, notes: &[Note]) -> Result<()> {
    if notes.is_empty() {
        return Ok(());
    }
    let m = clip.insert_container("notes", LoroMap::new())?;
    for n in notes.iter().take(MAX_NOTES_PER_CLIP) {
        m.insert(&n.id.0, note_value(n))?;
    }
    Ok(())
}

impl Project {
    /// The `notes` map of a MIDI clip (made when `create`).
    fn notes_map(&self, clip: &ClipId, create: bool) -> Result<LoroMap> {
        let (track, map) = self.clip_map(clip)?;
        if self.kind(track)? != NodeKind::InstrumentTrack {
            return Err(ModelError::Invalid(format!(
                "{clip} is an audio clip; notes go in MIDI clips on instrument tracks"
            )));
        }
        Ok(match map.get("notes") {
            Some(ValueOrContainer::Container(loro::Container::Map(m))) => m,
            _ if create => map.insert_container("notes", LoroMap::new())?,
            _ => LoroMap::new(),
        })
    }

    /// An id nothing else in the song has: this peer's next operation
    /// counter, which no earlier change of this peer used.
    pub(crate) fn fresh_id(&self, prefix: &str) -> String {
        let peer = self.doc().peer_id();
        let next = self
            .doc()
            .oplog_vv()
            .get(&peer)
            .copied()
            .unwrap_or_default();
        format!("{prefix}{next}@{peer}")
    }

    /// Fresh note ids: this peer's next operation counters, which no
    /// earlier note (or other change) of this peer used.
    fn fresh_note_ids(&self, n: usize) -> Vec<NoteId> {
        self.fresh_ids("n", n).map(NoteId).collect()
    }

    /// As many new ids: this peer's next operation counters. Good for things
    /// that take at least one operation each to write.
    pub(crate) fn fresh_ids(&self, prefix: &'static str, n: usize) -> impl Iterator<Item = String> {
        let peer = self.doc().peer_id();
        let next = self
            .doc()
            .oplog_vv()
            .get(&peer)
            .copied()
            .unwrap_or_default();
        (0..n).map(move |i| format!("{prefix}{}@{peer}", i64::from(next) + i as i64))
    }

    /// Add notes to a MIDI clip (one undo step). Returns their ids, in order.
    pub fn add_notes(&mut self, clip: &ClipId, notes: &[Note]) -> Result<Vec<NoteId>> {
        for n in notes {
            n.check()?;
        }
        let map = self.notes_map(clip, true)?;
        if map.len() + notes.len() > MAX_NOTES_PER_CLIP {
            return Err(ModelError::Invalid(format!(
                "a clip holds at most {MAX_NOTES_PER_CLIP} notes; split it or use another clip"
            )));
        }
        let ids = self.fresh_note_ids(notes.len());
        for (n, id) in notes.iter().zip(&ids) {
            map.insert(&id.0, note_value(n))?;
        }
        self.doc().commit();
        Ok(ids)
    }

    /// Change notes in place, found by their ids (one undo step). Every id
    /// must already be in the clip.
    pub fn edit_notes(&mut self, clip: &ClipId, notes: &[Note]) -> Result<()> {
        let map = self.notes_map(clip, false)?;
        for n in notes {
            n.check()?;
            if map.get(&n.id.0).is_none() {
                return Err(ModelError::Invalid(format!("{clip} has no note {}", n.id)));
            }
        }
        for n in notes {
            map.insert(&n.id.0, note_value(n))?;
        }
        self.doc().commit();
        Ok(())
    }

    /// Remove notes by id (one undo step). Ids not in the clip are skipped;
    /// returns how many were removed.
    pub fn remove_notes(&mut self, clip: &ClipId, ids: &[NoteId]) -> Result<usize> {
        let map = self.notes_map(clip, false)?;
        let mut gone = 0;
        for id in ids {
            if map.get(&id.0).is_some() {
                map.delete(&id.0)?;
                gone += 1;
            }
        }
        self.doc().commit();
        Ok(gone)
    }
}

/// Give notes without an id a fresh one (a clip being placed with notes).
pub(crate) fn with_ids(p: &Project, notes: &[Note]) -> Vec<Note> {
    let mut fresh = p.fresh_note_ids(notes.len()).into_iter();
    notes
        .iter()
        .map(|n| {
            let mut n = n.clone();
            if n.id.0.is_empty() {
                n.id = fresh.next().unwrap_or_default();
            }
            n
        })
        .collect()
}

const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// A pitch's name, with middle C (60) as C4: `pitch_name(61)` is "C#4".
pub fn pitch_name(pitch: u8) -> String {
    let p = pitch.min(127);
    format!("{}{}", NAMES[usize::from(p % 12)], i32::from(p / 12) - 1)
}

/// A pitch from a note number ("60") or a name with octave ("C4", "Eb3",
/// "f#-1"; middle C is C4). `None` if it isn't one or is outside 0–127.
pub fn parse_pitch(s: &str) -> Option<u8> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        return u8::try_from(n).ok().filter(|n| *n <= 127);
    }
    let mut chars = s.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base: i64 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (shift, octave) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') if rest.len() > 1 => (-1, &rest[1..]),
        _ => (0, rest),
    };
    if octave.is_empty() || octave.len() > 3 {
        return None;
    }
    let octave: i64 = octave.parse().ok()?;
    let n = (octave + 1) * 12 + base + shift;
    u8::try_from(n).ok().filter(|n| *n <= 127)
}

/// A clip's notes, shared between copies of it until one is changed: a
/// tempo change works out every clip's samples again, and must not copy
/// every note in the song to do it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Notes(Arc<Vec<Note>>);

impl std::ops::Deref for Notes {
    type Target = Vec<Note>;
    fn deref(&self) -> &Vec<Note> {
        &self.0
    }
}

impl std::ops::DerefMut for Notes {
    fn deref_mut(&mut self) -> &mut Vec<Note> {
        Arc::make_mut(&mut self.0)
    }
}

impl From<Vec<Note>> for Notes {
    fn from(v: Vec<Note>) -> Self {
        Notes(Arc::new(v))
    }
}

impl<'a> IntoIterator for &'a Notes {
    type Item = &'a Note;
    type IntoIter = std::slice::Iter<'a, Note>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// As the plain list: freeze fingerprints are made from this text.
impl std::fmt::Debug for Notes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests;
