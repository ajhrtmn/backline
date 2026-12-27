//! Sections (M6 piece 10): the parts a song is made of, "Verse", "Chorus",
//! each a stretch of musical time with a name and a colour.
//!
//! Stored in the `song` map as `section/<id>`: `{at: [from, to], name,
//! colour}`, places in ticks, so two people naming and moving one both keep
//! what they did. Sections never overlap: where two people's do, the later
//! one starts and the one before it ends there, and one with nothing left
//! isn't shown.
//!
//! What's here is only the marking. Moving a section with everything in it
//! is an [`crate::Arrangement`].

use crate::{get_f64, get_str, limits, ModelError, Project, Result, MAX_TICK};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};

/// Most sections one song may hold.
pub const MAX_SECTIONS: usize = 1_000;
const SECTION: &str = "section/";

/// A section's id: unique in the song, for its whole life.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SectionId(pub String);

impl std::fmt::Display for SectionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub id: SectionId,
    /// Ticks from the song's start.
    pub from: i64,
    /// Its first tick after.
    pub to: i64,
    pub name: String,
    /// As a clip's: 1 to 6, or 0 for none.
    pub colour: u8,
    /// Which song what's in it was chosen from, in one that's put together
    /// from several (M6 piece 15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SectionSource>,
}

/// An Alternate as it was at one moment: that never changes, whatever is
/// done in it later.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SectionSource {
    /// Its id.
    pub alternate: String,
    /// [`crate::Mark::to_bytes`].
    pub moment: Vec<u8>,
}

/// A moment is a few numbers for each person who worked on the song.
const MOST_MOMENT: usize = 4_096;

fn read_source(m: &LoroMap) -> Option<SectionSource> {
    let LoroValue::List(l) = crate::value(m, "source")? else {
        return None;
    };
    let [LoroValue::String(alternate), LoroValue::Binary(moment)] = l.as_slice() else {
        return None;
    };
    let fits = (1..=64).contains(&alternate.len()) && moment.len() <= MOST_MOMENT;
    fits.then(|| SectionSource {
        alternate: alternate.to_string(),
        moment: moment.to_vec(),
    })
}

impl Section {
    pub fn length(&self) -> i64 {
        self.to - self.from
    }
}

/// What to change about a section; `None` leaves it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SectionEdit {
    /// From where to where, in ticks.
    pub place: Option<(i64, i64)>,
    pub name: Option<String>,
    pub colour: Option<u8>,
}

/// Whether an entry of the song's map is a section.
pub(crate) fn is_section(key: &str) -> bool {
    key.starts_with(SECTION)
}

fn colour(c: u8) -> u8 {
    if usize::from(c) <= crate::CLIP_COLOURS.len() {
        c
    } else {
        0
    }
}

fn read_one(id: &str, m: &LoroMap) -> Option<Section> {
    if id.is_empty() || id.len() > 64 {
        return None;
    }
    let LoroValue::List(at) = crate::value(m, "at")? else {
        return None;
    };
    let place = |i: usize| match at.get(i)? {
        LoroValue::I64(x) => Some((*x).clamp(0, MAX_TICK)),
        _ => None,
    };
    let (from, to) = (place(0)?, place(1)?);
    (from < to).then(|| Section {
        id: SectionId(id.into()),
        from,
        to,
        name: limits::name(&get_str(m, "name").unwrap_or_default()),
        colour: colour(get_f64(m, "colour").unwrap_or(0.0) as u8),
        source: read_source(m),
    })
}

/// In order and apart, whatever was stored.
fn settle(mut all: Vec<Section>) -> Vec<Section> {
    all.sort_by(|a, b| (a.from, &a.id).cmp(&(b.from, &b.id)));
    for i in 1..all.len() {
        let next = all[i].from;
        let before = &mut all[i - 1];
        before.to = before.to.min(next);
    }
    all.retain(|s| s.from < s.to);
    all.truncate(MAX_SECTIONS);
    all
}

/// The song's sections, in order.
pub(crate) fn read_sections(song: &LoroMap) -> Vec<Section> {
    let mut all = Vec::new();
    song.for_each(|k, v| {
        let Some(id) = k.strip_prefix(SECTION) else {
            return;
        };
        if let ValueOrContainer::Container(loro::Container::Map(m)) = v {
            all.extend(read_one(id, &m));
        }
    });
    settle(all)
}

fn write_source(m: &LoroMap, source: Option<&SectionSource>) -> Result<()> {
    match source {
        Some(s) => {
            let v = vec![
                LoroValue::String(s.alternate.as_str().into()),
                LoroValue::Binary(s.moment.clone().into()),
            ];
            m.insert("source", v)?;
        }
        None if m.get("source").is_some() => m.delete("source")?,
        None => {}
    }
    Ok(())
}

fn no(why: impl Into<String>) -> ModelError {
    ModelError::Invalid(why.into())
}

/// Why a section can't be from here to there beside these.
fn check_place(all: &[Section], own: Option<&SectionId>, (from, to): (i64, i64)) -> Result<()> {
    if from < 0 || to > MAX_TICK {
        return Err(no(
            "a section goes between the song's start and its 400,000th quarter note",
        ));
    }
    if to <= from {
        return Err(no("a section has to end after it starts"));
    }
    let over = |s: &&Section| s.from < to && from < s.to && Some(&s.id) != own;
    match all.iter().find(over) {
        Some(s) => Err(no(format!(
            "\"{}\" is there already, and sections don't overlap",
            s.name
        ))),
        None => Ok(()),
    }
}

impl Project {
    fn sections_map(&self) -> LoroMap {
        self.doc().get_map("song")
    }

    /// The song's sections, in order; they never overlap.
    pub fn sections(&self) -> Vec<Section> {
        read_sections(&self.sections_map())
    }

    /// Mark a stretch of the song as a section. Nothing in it changes.
    pub fn add_section(&mut self, from: i64, to: i64, name: &str, c: u8) -> Result<SectionId> {
        let all = self.sections();
        check_place(&all, None, (from, to))?;
        if all.len() >= MAX_SECTIONS {
            return Err(no(format!("a song holds at most {MAX_SECTIONS} sections")));
        }
        let new = Section {
            id: SectionId(self.fresh_id("c")),
            from,
            to,
            name: name.into(),
            colour: c,
            source: None,
        };
        self.write_section(&new)?;
        self.doc().commit();
        Ok(new.id)
    }

    /// Name, colour or place a section again. Only the marking: what plays
    /// there stays.
    pub fn edit_section(&mut self, id: &SectionId, edit: &SectionEdit) -> Result<()> {
        let all = self.sections();
        let was = find(&all, id)?;
        if let Some(place) = edit.place {
            check_place(&all, Some(id), place)?;
        }
        let m = self.section_map(id)?;
        let place = edit.place.filter(|p| *p != (was.from, was.to));
        if let Some((from, to)) = place {
            m.insert("at", vec![LoroValue::I64(from), LoroValue::I64(to)])?;
        }
        if let Some(name) = edit.name.as_deref().map(limits::name) {
            if name != was.name {
                m.insert("name", name.as_str())?;
            }
        }
        if let Some(c) = edit.colour.map(colour).filter(|c| *c != was.colour) {
            m.insert("colour", i64::from(c))?;
        }
        self.doc().commit();
        Ok(())
    }

    /// Take the marking away; what's in the section stays where it is.
    pub fn remove_section(&mut self, id: &SectionId) -> Result<()> {
        find(&self.sections(), id)?;
        self.sections_map().delete(&format!("{SECTION}{id}"))?;
        self.doc().commit();
        Ok(())
    }

    fn section_map(&self, id: &SectionId) -> Result<LoroMap> {
        match self.sections_map().get(&format!("{SECTION}{id}")) {
            Some(ValueOrContainer::Container(loro::Container::Map(m))) => Ok(m),
            _ => Err(no("there's no such section")),
        }
    }

    pub(crate) fn write_section(&self, s: &Section) -> Result<()> {
        let key = format!("{SECTION}{}", s.id);
        let m = self.sections_map().insert_container(&key, LoroMap::new())?;
        m.insert("at", vec![LoroValue::I64(s.from), LoroValue::I64(s.to)])?;
        m.insert("name", limits::name(&s.name).as_str())?;
        m.insert("colour", i64::from(colour(s.colour)))?;
        write_source(&m, s.source.as_ref())
    }

    /// Say where what's in sections is from, or that it's from nowhere else.
    /// Changes nothing that's heard.
    /// `quietly`: it's no step for Undo.
    pub fn set_section_sources(
        &mut self,
        all: &[(SectionId, Option<SectionSource>)],
        quietly: bool,
    ) -> Result<()> {
        for (id, source) in all {
            let m = self.section_map(id)?;
            if read_source(&m) != *source {
                write_source(&m, source.as_ref())?;
            }
        }
        if quietly {
            self.next_edit_is_setup();
        }
        self.doc().commit();
        Ok(())
    }

    /// Make the song's sections these: known ones are moved, new ones (with
    /// an empty id) made, and the rest goes.
    pub(crate) fn set_sections(&mut self, now: &[Section]) -> Result<()> {
        let song = self.sections_map();
        let mut stored = Vec::new();
        song.for_each(|k, _| stored.extend(k.strip_prefix(SECTION).map(str::to_owned)));
        stored.sort();
        for id in stored {
            if !now.iter().any(|s| s.id.0 == id) {
                song.delete(&format!("{SECTION}{id}"))?;
            }
        }
        let was = self.sections();
        let mut fresh = self.fresh_ids("c", now.len());
        for s in now {
            if s.id.0.is_empty() {
                let id = SectionId(fresh.next().unwrap_or_default());
                self.write_section(&Section { id, ..s.clone() })?;
            } else if !was.contains(s) {
                let at = vec![LoroValue::I64(s.from), LoroValue::I64(s.to)];
                self.section_map(&s.id)?.insert("at", at)?;
            }
        }
        self.doc().commit();
        Ok(())
    }
}

pub(crate) fn find<'a>(all: &'a [Section], id: &SectionId) -> Result<&'a Section> {
    all.iter()
        .find(|s| s.id == *id)
        .ok_or_else(|| no("there's no such section"))
}

#[cfg(test)]
mod tests;
