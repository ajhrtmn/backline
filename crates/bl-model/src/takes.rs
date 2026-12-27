//! A track's takes (ADR-0013): what was recorded there or set aside, beside
//! the playlist, which is the track's `clips` and what plays. The engine
//! never sees them.
//!
//! Each take is an entry of its own in the node's map, `take/<id>`:
//! `{name, pass, colour, number, clips}`, so two people recording on one
//! track at once both keep theirs. Its clips are stored as any clips are.
//!
//! Recording never deletes anything: what a new take covers on the playlist
//! stays there, whole, under it, and becomes a take too if it wasn't one.

use crate::changes::SongTime;
use crate::clips::{check, container_clip_id, read_clips, write_clip};
use crate::{
    get_f64, get_str, limits, Clip, ClipId, ModelError, NodeId, NodeKind, Project, Result, TempoMap,
};
use loro::{LoroList, LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Most takes on one track.
pub const MAX_TAKES: usize = 200;
/// Read at most: two people's takes can add up to more than one may make.
const MOST_READ: usize = 4 * MAX_TAKES;
pub(crate) const TAKE: &str = "take/";

/// A take's id: unique in the song, for its whole life.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TakeId(pub String);

impl TakeId {
    pub(crate) fn stored(s: &str) -> Option<TakeId> {
        (!s.is_empty() && s.len() <= 64).then(|| TakeId(s.into()))
    }
}

impl std::fmt::Display for TakeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One take, as plain data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Take {
    pub id: TakeId,
    pub name: String,
    /// Which time round the cycle it was; 0 for one recorded straight, or
    /// clips that were set aside.
    pub pass: u32,
    /// As a clip's: 0 follows the track.
    pub colour: u8,
    /// Its place among the track's takes: later ones have higher numbers.
    pub number: i64,
    /// A playlist that was set aside, not something recorded: it leaves the
    /// takes when it's swapped back in.
    #[serde(default)]
    pub aside: bool,
    pub clips: Arc<[Clip]>,
}

/// A part of a take on its way into the song.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TakePart {
    /// In song samples; its `offset` counts from the file's start.
    pub clip: Clip,
    /// How much of the file is from before this part's time round the
    /// cycle, in song samples.
    pub lead: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewTake {
    pub name: String,
    pub pass: u32,
    pub parts: Vec<TakePart>,
}

/// What a recording brings to one track.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recordings {
    /// In the order they were played.
    pub takes: Vec<NewTake>,
    /// Which of them goes on the playlist.
    pub play: usize,
    /// What to call the take made of the clips they cover.
    pub covered_name: String,
    /// The song's time while it was recorded, if that has changed since:
    /// then what was played on a beat is still on it.
    pub made_at: Option<Arc<TempoMap>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddedTakes {
    pub takes: Vec<TakeId>,
    /// The new clips on the playlist.
    pub playing: Vec<ClipId>,
    /// The take made of what they cover.
    pub covered: Option<TakeId>,
    /// Takes there was no more room for. The file still has them.
    pub left_out: usize,
}

/// Whether an entry of a node's map is one of its takes.
pub(crate) fn is_take(key: &str) -> bool {
    key.starts_with(TAKE)
}

/// The takes in a node's map, in no order.
pub(crate) fn take_maps(meta: &LoroMap) -> Vec<(TakeId, LoroMap)> {
    let mut out = Vec::new();
    meta.for_each(|k, v| {
        let Some(id) = k.strip_prefix(TAKE).and_then(TakeId::stored) else {
            return;
        };
        if let ValueOrContainer::Container(loro::Container::Map(m)) = v {
            out.push((id, m));
        }
    });
    out
}

pub(crate) fn read_take(id: TakeId, m: &LoroMap, time: &SongTime) -> Option<Take> {
    let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get("clips") else {
        return None;
    };
    let whole = |k: &str| get_f64(m, k).filter(|x| x.is_finite()).unwrap_or(0.0);
    let mut clips = read_clips(&l, time);
    // Takes are audio: a clip without its file is damaged.
    clips.retain(|c| !c.asset.is_empty());
    Some(Take {
        id,
        name: limits::name(&get_str(m, "name").unwrap_or_default()),
        pass: whole("pass").clamp(0.0, f64::from(u32::MAX)) as u32,
        colour: Some(whole("colour") as u8)
            .filter(|c| usize::from(*c) <= crate::CLIP_COLOURS.len())
            .unwrap_or(0),
        number: whole("number").clamp(0.0, 1e15) as i64,
        aside: matches!(
            m.get("aside"),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        ),
        clips: clips.into(),
    })
}

/// Oldest first, and no more than can be shown.
pub(crate) fn in_order(mut takes: Vec<Take>) -> Vec<Take> {
    takes.sort_by(|a, b| (a.number, &a.id).cmp(&(b.number, &b.id)));
    takes.truncate(MOST_READ);
    takes
}

impl Project {
    /// Put a finished recording on a track, as one undo step: each pass a
    /// take, the one that plays on the playlist, on top, and what it covers
    /// kept as a take as well.
    pub fn add_recordings(&mut self, track: NodeId, new: &Recordings) -> Result<AddedTakes> {
        let kind = self.kind(track)?;
        if kind != NodeKind::AudioTrack {
            return Err(ModelError::Invalid(
                "audio can only be recorded onto an audio track".into(),
            ));
        }
        if new.play >= new.takes.len() {
            return Err(ModelError::Invalid("there's nothing to add".into()));
        }
        let time = self.song_time();
        let made_at = new.made_at.as_ref().filter(|m| **m != time.map);
        let settled = |p: &TakePart| -> Result<Clip> {
            let mut c = p.clip.clone();
            if c.asset.is_empty() {
                return Err(ModelError::Invalid("an audio clip needs a file".into()));
            }
            check(&c)?;
            let follows = time.before.is_some();
            c.settle_recorded(p.lead, made_at.unwrap_or(&time.map), follows);
            if made_at.is_some() {
                c.sit(&time.map);
            }
            Ok(c)
        };
        // Everything that can be refused is, before anything changes.
        let clips = |t: &NewTake| t.parts.iter().map(settled).collect::<Result<Vec<Clip>>>();
        let laid = new.takes.iter().map(clips).collect::<Result<Vec<_>>>()?;

        self.together(|p| {
            let meta = p.meta(track)?;
            let list = p.clip_list(track, true)?;
            let have = take_maps(&meta);
            let mut number = have
                .iter()
                .filter_map(|(_, m)| get_f64(m, "number"))
                .fold(0.0, f64::max) as i64;
            let mut room = MAX_TAKES.saturating_sub(have.len());
            let known = |c: &Clip| {
                let t = c.from_take.as_ref();
                t.is_some_and(|t| have.iter().any(|(id, _)| id == t))
            };
            let mut out = AddedTakes::default();

            // What's under the new clips, and isn't a take's already.
            let over = |c: &Clip| {
                let on = |n: &Clip| n.start < c.end() && c.start < n.end();
                !c.is_midi() && !known(c) && laid.get(new.play).is_some_and(|l| l.iter().any(on))
            };
            let mut covered = Vec::new();
            for i in 0..list.len() {
                let Some(ValueOrContainer::Container(loro::Container::Map(m))) = list.get(i) else {
                    continue;
                };
                if let Some(c) = crate::clips::read_clip(&m, &time).filter(|c| over(c)) {
                    covered.push((m, c));
                }
            }
            if !covered.is_empty() && room > 0 {
                room -= 1;
                number += 1;
                // Known by no take, whatever they say.
                let own = |c: &Clip| Clip {
                    from_take: None,
                    ..c.clone()
                };
                let id = p.write_take(
                    &meta,
                    &Take {
                        name: new.covered_name.clone(),
                        number,
                        clips: covered.iter().map(|(_, c)| own(c)).collect(),
                        ..Default::default()
                    },
                )?;
                for (m, _) in &covered {
                    m.insert("from_take", id.0.as_str())?;
                }
                out.covered = Some(id);
            }

            // With too little room, the one that plays and the newest.
            let mut keep: Vec<usize> = (0..laid.len()).rev().filter(|&i| i != new.play).collect();
            keep.insert(0, new.play);
            keep.truncate(room);
            keep.sort_unstable();
            out.left_out = laid.len() - keep.len();
            let mut playing = None;
            for i in keep {
                let (Some(t), Some(clips)) = (new.takes.get(i), laid.get(i)) else {
                    continue;
                };
                number += 1;
                let id = p.write_take(
                    &meta,
                    &Take {
                        name: t.name.clone(),
                        pass: t.pass,
                        number,
                        clips: clips.as_slice().into(),
                        ..Default::default()
                    },
                )?;
                if i == new.play {
                    playing = Some(id.clone());
                }
                out.takes.push(id);
            }

            for c in laid.get(new.play).into_iter().flatten() {
                let mut c = c.clone();
                c.layer = p.next_layer(track)?;
                c.from_take = playing.clone();
                let m = list.push_container(LoroMap::new())?;
                let id = container_clip_id(&m);
                m.insert("id", id.0.as_str())?;
                write_clip(&m, &c)?;
                out.playing.push(id);
            }
            p.doc.commit();
            Ok(out)
        })
    }

    /// A new take: `t` with an id of its own, and its clips too. Which of
    /// them are on top, and which takes they came from, is kept.
    pub(crate) fn write_take(&self, meta: &LoroMap, t: &Take) -> Result<TakeId> {
        self.write_take_as(meta, t, None)
    }

    /// The same under an id it had in another Alternate, if nothing here has
    /// that.
    pub(crate) fn write_take_as(
        &self,
        meta: &LoroMap,
        t: &Take,
        id: Option<TakeId>,
    ) -> Result<TakeId> {
        let id = id.unwrap_or_else(|| TakeId(self.fresh_id("k")));
        let m = meta.insert_container(&format!("{TAKE}{id}"), LoroMap::new())?;
        m.insert("name", limits::name(&t.name).as_str())?;
        m.insert("number", t.number)?;
        if t.pass > 0 {
            m.insert("pass", i64::from(t.pass))?;
        }
        if t.colour > 0 {
            m.insert("colour", i64::from(t.colour))?;
        }
        if t.aside {
            m.insert("aside", true)?;
        }
        let list = m.insert_container("clips", LoroList::new())?;
        for c in t.clips.iter() {
            let m = list.push_container(LoroMap::new())?;
            m.insert("id", container_clip_id(&m).0.as_str())?;
            write_clip(&m, c)?;
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests;
