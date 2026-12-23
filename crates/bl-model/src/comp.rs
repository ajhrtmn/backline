//! Comping (ADR-0013): a part of a take onto the playlist, playlists set
//! aside and swapped back, and take names and colours.
//!
//! A comp is ordinary clips. A promoted part goes on top of what's there and
//! reaches half a join's crossfade past each end, so it meets whatever is
//! beside it (another promoted part too) in a crossfade centred on the
//! place you chose, and no other clip has to change. Beside a part of the
//! same take it becomes one clip with it: a crossfade of a sound with
//! itself would only be a bump.
//!
//! A take is never changed by any of this. Parts that end up wholly hidden
//! and are untouched copies of a take leave the playlist; the take has them.

use crate::changes::SongTime;
use crate::clips::{check, container_clip_id, layout, read_clip, write_clip, JOIN_CROSSFADE_MS};
use crate::takes::{read_take, take_maps, Take, TakeId, MAX_TAKES, TAKE};
use crate::{
    get_f64, get_str, limits, Clip, ClipId, Edge, Fade, FadeShape, Layout, ModelError, NodeId,
    NodeKind, Project, Result, TempoMap,
};
use loro::{LoroList, LoroMap, ValueOrContainer};
use std::collections::HashSet;

/// What the playlist was called when it was a take, on its track.
const PLAYLIST_NAME: &str = "playlist_name";
const PLAYLIST_COLOUR: &str = "playlist_colour";
/// How far two copies of one sound may be apart and still be the same
/// place: samples round where the song's tempo changes.
const SAME_PLACE: u64 = 1;

/// What a swap did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Swapped {
    /// The take the playlist was set aside as. `None` when it had nothing
    /// that isn't a whole take already.
    pub aside: Option<TakeId>,
    /// The clips on the playlist now.
    pub playing: Vec<ClipId>,
}

/// Everything about a track that comping reads, read once.
struct Lanes {
    time: SongTime,
    meta: LoroMap,
    list: LoroList,
    /// The playlist's audio, with where each clip is in `list`.
    clips: Vec<(usize, Clip)>,
    takes: Vec<Take>,
}

impl Lanes {
    fn take(&self, id: &TakeId) -> Result<&Take> {
        let t = self.takes.iter().find(|t| t.id == *id);
        t.ok_or_else(|| ModelError::Invalid(format!("there's no take {id} on that track")))
    }

    /// An untouched copy of a part of a take: with the take there, nothing
    /// is lost when it goes.
    fn plain(&self, c: &Clip, join: i64) -> bool {
        let Some(t) = c.from_take.as_ref().and_then(|t| self.take(t).ok()) else {
            return false;
        };
        let fade = |f: Fade, own: Fade| f.length == 0 || f == own || f == joined(join);
        t.clips.iter().any(|s| {
            let slack = SAME_PLACE as i64;
            c.start >= s.start - slack
                && c.end() <= s.end() + slack
                && fade(c.fade_in, s.fade_in)
                && fade(c.fade_out, s.fade_out)
                && same_sound(c, s, &self.time.map)
        })
    }

    /// The same clips as a whole take, no more and no less.
    fn is_whole_take(&self, join: i64) -> bool {
        let clips = || self.clips.iter().map(|(_, c)| c);
        clips().all(|c| self.plain(c, join))
            && self.takes.iter().any(|t| {
                t.clips.len() == self.clips.len()
                    && clips().all(|c| {
                        c.from_take.as_ref() == Some(&t.id)
                            && t.clips
                                .iter()
                                .any(|s| (s.start, s.length) == (c.start, c.length))
                    })
            })
    }
}

/// Whether `c` plays what `s` does wherever both are: the same file in the
/// same place at the same level. Fades aren't counted.
fn same_sound(c: &Clip, s: &Clip, map: &TempoMap) -> bool {
    let same = c.asset == s.asset
        && c.gain_db == s.gain_db
        && c.stretch == s.stretch
        && c.own_time == s.own_time
        && c.muted == s.muted
        && !c.is_looped()
        && !s.is_looped()
        && (c.start - c.offset).abs_diff(s.start - s.offset) <= SAME_PLACE;
    if !same || (c.gain_points.is_empty() && s.gain_points.is_empty()) {
        return same;
    }
    cut(s, c.start, c.end(), map).is_ok_and(|s| s.gain_points == c.gain_points)
}

/// The fade a cut edge gets: as long as a join's crossfade, and its shape.
fn joined(length: i64) -> Fade {
    Fade {
        length,
        shape: FadeShape::Convex,
    }
}

/// `c` from `from` to `to`, its level what it was there. It can be opened
/// further than it was, as far as its file goes.
fn cut(c: &Clip, from: i64, to: i64, map: &TempoMap) -> Result<Clip> {
    let refused = |why: &'static str| ModelError::Invalid(why.into());
    let mut c = c.clone();
    if from > c.start && from < c.end() {
        c = c.split_at(from, map).1;
    } else if from != c.start {
        c.trim_at(Edge::Start, from, map).map_err(refused)?;
    }
    if to < c.end() && to > c.start {
        c = c.split_at(to, map).0;
    } else if to != c.end() {
        c.trim_at(Edge::End, to, map).map_err(refused)?;
    }
    Ok(c)
}

/// One end of a promoted part.
struct End {
    at: i64,
    fade: Fade,
}

/// The playlist as it plays, for finding what's beside a promoted part.
struct Playing<'a> {
    clips: Vec<&'a Clip>,
    layout: Layout,
}

impl<'a> Playing<'a> {
    fn of(clips: impl Iterator<Item = &'a Clip>, rate: u32) -> Self {
        let clips: Vec<&Clip> = clips.filter(|c| !c.muted).collect();
        let layout = layout(
            &clips.iter().map(|c| (*c).clone()).collect::<Vec<_>>(),
            rate,
        );
        Playing { clips, layout }
    }

    /// The piece heard at a place, when it's the same sound as `s`.
    fn piece(&self, at: i64, s: &Clip, map: &TempoMap) -> Option<(usize, &'a Clip)> {
        let k = self.layout.pieces.partition_point(|p| p.end <= at);
        let p = self.layout.pieces.get(k).filter(|p| p.start <= at)?;
        let c = self.clips.iter().find(|c| c.id == p.clip)?;
        same_sound(c, s, map).then_some((k, *c))
    }

    /// Where the piece `k` of clip `c` begins, and how it comes in.
    fn begins(&self, k: usize, c: &Clip) -> End {
        let join = k.checked_sub(1).and_then(|j| self.layout.crossfades.get(j));
        match join.and_then(|x| x.as_ref()) {
            Some(x) => End {
                at: x.start,
                fade: Fade {
                    length: x.length,
                    shape: x.shape,
                },
            },
            None => End {
                at: self.layout.pieces[k].start,
                fade: c.fade_in,
            },
        }
    }

    fn ends(&self, k: usize, c: &Clip) -> End {
        match self.layout.crossfades.get(k).and_then(|x| x.as_ref()) {
            Some(x) => End {
                at: x.start + x.length,
                fade: Fade {
                    length: x.length,
                    shape: x.shape,
                },
            },
            None => End {
                at: self.layout.pieces[k].end,
                fade: c.fade_out,
            },
        }
    }
}

impl Project {
    fn lanes(&self, track: NodeId) -> Result<Lanes> {
        if self.kind(track)? != NodeKind::AudioTrack {
            return Err(ModelError::Invalid("only audio tracks have takes".into()));
        }
        let time = self.song_time();
        let meta = self.meta(track)?;
        let list = self.clip_list(track, true)?;
        let clips = (0..list.len())
            .filter_map(|i| match list.get(i) {
                Some(ValueOrContainer::Container(loro::Container::Map(m))) => {
                    Some((i, read_clip(&m, &time)?))
                }
                _ => None,
            })
            .collect();
        let takes = take_maps(&meta).into_iter();
        let takes = takes
            .filter_map(|(id, m)| read_take(id, &m, &time))
            .collect();
        Ok(Lanes {
            time,
            meta,
            list,
            clips,
            takes,
        })
    }

    /// How long a join's crossfade is, in samples.
    fn join_length(&self) -> i64 {
        let rate = f64::from(self.tempo_map().rate().max(1));
        ((rate * JOIN_CROSSFADE_MS / 1000.0).round() as i64).max(1)
    }

    /// Put a take's sound between two places on the playlist, on top: all
    /// of the take without a range. Gives the new clips; none when that is
    /// what plays there already. One undo step.
    pub fn promote(
        &mut self,
        track: NodeId,
        take: &TakeId,
        range: Option<(i64, i64)>,
    ) -> Result<Vec<ClipId>> {
        let l = self.lanes(track)?;
        let t = l.take(take)?;
        let (rate, join) = (l.time.map.rate(), self.join_length());
        let map = &l.time.map;
        let (from, to) = range.unwrap_or((0, i64::MAX));
        if to <= from {
            return Err(ModelError::Invalid(
                "that range ends before it starts".into(),
            ));
        }

        // The parts of the take heard in the range, bottom to top.
        let in_take = Playing::of(t.clips.iter(), rate);
        let pieces = in_take.layout.pieces.iter();
        let heard: Vec<(i64, i64, &ClipId)> = pieces
            .filter(|p| p.start < to && p.end > from)
            .map(|p| (p.start.max(from), p.end.min(to), &p.clip))
            .collect();
        if heard.is_empty() {
            return Err(ModelError::Invalid(format!(
                "\"{}\" has no sound there",
                t.name
            )));
        }
        let parts: HashSet<&ClipId> = heard.iter().map(|h| h.2).collect();
        let mut parts: Vec<&Clip> = t.clips.iter().filter(|c| parts.contains(&c.id)).collect();
        parts.sort_by_key(|c| (c.layer, c.start, c.id.clone()));

        let now = Playing::of(l.clips.iter().map(|(_, c)| c), rate);
        let part = |id: &ClipId| parts.iter().find(|c| c.id == *id).copied();
        let already = heard.iter().all(|(a, b, id)| {
            part(id).is_some_and(|s| {
                let there = now.piece(*a, s, map);
                there.is_some_and(|(k, c)| {
                    now.layout.pieces[k].end >= *b && c.from_take.as_ref() == Some(take)
                })
            })
        });
        if already {
            return Ok(Vec::new());
        }

        let reach = (join / 2).max(1);
        // A take begins and ends wherever recording did, which can be in the
        // middle of a sound.
        let or_join = |f: Fade| if f.length > 0 { f } else { joined(join) };
        let mut new = Vec::with_capacity(parts.len());
        for s in parts {
            let start = if s.start < from {
                let beside = from.saturating_sub(reach + 1);
                match now.piece(beside, s, map) {
                    Some((k, c)) => now.begins(k, c),
                    None => End {
                        at: s.start.max(from - reach),
                        fade: joined(join),
                    },
                }
            } else {
                End {
                    at: s.start,
                    fade: or_join(s.fade_in),
                }
            };
            let end = if s.end() > to {
                match now.piece(to.saturating_add(reach), s, map) {
                    Some((k, c)) => now.ends(k, c),
                    None => End {
                        at: s.end().min(to.saturating_add(reach)),
                        fade: joined(join),
                    },
                }
            } else {
                End {
                    at: s.end(),
                    fade: or_join(s.fade_out),
                }
            };
            let mut c = cut(s, start.at, end.at, map)?;
            (c.fade_in, c.fade_out) = (start.fade, end.fade);
            c.keep_shape(map);
            c.from_take = Some(take.clone());
            if c.colour == 0 {
                c.colour = t.colour;
            }
            check(&c)?;
            new.push(c);
        }

        self.together(|p| {
            for c in &mut new {
                c.layer = p.next_layer(track)?;
            }
            let mut ids = Vec::with_capacity(new.len());
            for c in &mut new {
                let m = l.list.push_container(LoroMap::new())?;
                c.id = container_clip_id(&m);
                m.insert("id", c.id.0.as_str())?;
                write_clip(&m, c)?;
                ids.push(c.id.clone());
            }
            // What the new ones hide, and a take still has.
            let all = l.clips.iter().map(|(_, c)| c).chain(&new);
            let after = Playing::of(all, rate).layout;
            let shown: HashSet<&ClipId> = after.pieces.iter().map(|p| &p.clip).collect();
            let under = |c: &Clip| new.iter().any(|n| n.start < c.end() && c.start < n.end());
            for (i, c) in l.clips.iter().rev() {
                if !c.muted && under(c) && !shown.contains(&c.id) && l.plain(c, join) {
                    l.list.delete(*i, 1)?;
                }
            }
            p.doc.commit();
            Ok(ids)
        })
    }

    /// Set the playlist aside as a take and play another in its place: a
    /// take, whole, or (`None`) an empty one to start again on. A playlist
    /// set aside before leaves the takes when it comes back, and the one
    /// that played goes where it was; a recorded take stays a take. One
    /// undo step.
    pub fn swap_playlist(&mut self, track: NodeId, take: Option<&TakeId>) -> Result<Swapped> {
        let l = self.lanes(track)?;
        let t = take.map(|t| l.take(t)).transpose()?;
        let join = self.join_length();
        let keep = !l.clips.is_empty() && !l.is_whole_take(join);
        let leaves = t.is_some_and(|t| t.aside);
        if keep && !leaves && l.takes.len() >= MAX_TAKES {
            return Err(full());
        }
        self.together(|p| {
            let mut out = Swapped::default();
            if let Some(t) = t.filter(|t| t.aside) {
                l.meta.delete(&format!("{TAKE}{}", t.id))?;
            }
            if keep {
                let number = t.filter(|t| t.aside).map(|t| t.number);
                out.aside = Some(p.write_aside(&l, number)?);
            }
            for (i, _) in l.clips.iter().rev() {
                l.list.delete(*i, 1)?;
            }
            let mut clips: Vec<&Clip> = t.iter().flat_map(|t| t.clips.iter()).collect();
            clips.sort_by_key(|c| (c.layer, c.start, c.id.clone()));
            for c in clips {
                let mut c = c.clone();
                c.layer = p.next_layer(track)?;
                if leaves {
                    // Its parts say themselves which takes they're from.
                } else {
                    c.from_take = take.cloned();
                }
                let m = l.list.push_container(LoroMap::new())?;
                let id = container_clip_id(&m);
                m.insert("id", id.0.as_str())?;
                write_clip(&m, &c)?;
                out.playing.push(id);
            }
            let named = t.filter(|t| t.aside);
            set_or_clear(
                &l.meta,
                PLAYLIST_NAME,
                named.map(|t| t.name.as_str().into()),
            )?;
            let colour = named.map(|t| t.colour).filter(|c| *c > 0);
            set_or_clear(
                &l.meta,
                PLAYLIST_COLOUR,
                colour.map(|c| i64::from(c).into()),
            )?;
            p.doc.commit();
            Ok(out)
        })
    }

    /// Keep a copy of the playlist as it is among the takes, and go on with
    /// the playlist. One undo step.
    pub fn keep_playlist(&mut self, track: NodeId, name: Option<&str>) -> Result<TakeId> {
        let l = self.lanes(track)?;
        if l.clips.is_empty() {
            return Err(ModelError::Invalid(
                "there's nothing on that track to keep".into(),
            ));
        }
        if l.takes.len() >= MAX_TAKES {
            return Err(full());
        }
        self.together(|p| {
            let id = p.write_aside(&l, None)?;
            if let Some(name) = name {
                p.name_take(track, &id, name)?;
            }
            p.doc.commit();
            Ok(id)
        })
    }

    /// The playlist as a take, in place `number` or after the others.
    fn write_aside(&self, l: &Lanes, number: Option<i64>) -> Result<TakeId> {
        let used = |n: u32| l.takes.iter().any(|t| t.name == format!("Comp {n}"));
        let fresh = || (1..).find(|n| !used(*n)).unwrap_or(1);
        let name = get_str(&l.meta, PLAYLIST_NAME)
            .filter(|n| !n.is_empty() && !l.takes.iter().any(|t| !t.aside && t.name == *n))
            .unwrap_or_else(|| format!("Comp {}", fresh()));
        let last = l.takes.iter().map(|t| t.number).max().unwrap_or(0);
        let colour = get_f64(&l.meta, PLAYLIST_COLOUR).unwrap_or(0.0) as u8;
        self.write_take(
            &l.meta,
            &Take {
                name,
                colour,
                number: number.unwrap_or(last + 1),
                aside: true,
                clips: l.clips.iter().map(|(_, c)| c.clone()).collect(),
                ..Default::default()
            },
        )
    }

    pub fn name_take(&mut self, track: NodeId, take: &TakeId, name: &str) -> Result<()> {
        let name = limits::name(name);
        if name.trim().is_empty() {
            return Err(ModelError::Invalid("a take needs a name".into()));
        }
        self.take_map(track, take)?.insert("name", name.as_str())?;
        self.doc.commit();
        Ok(())
    }

    /// 0 follows the track; clips promoted from it take its colour along.
    pub fn colour_take(&mut self, track: NodeId, take: &TakeId, colour: u8) -> Result<()> {
        if usize::from(colour) > crate::CLIP_COLOURS.len() {
            return Err(ModelError::Invalid("there's no such colour".into()));
        }
        self.take_map(track, take)?
            .insert("colour", i64::from(colour))?;
        self.doc.commit();
        Ok(())
    }

    fn take_map(&self, track: NodeId, take: &TakeId) -> Result<LoroMap> {
        let found = take_maps(&self.meta(track)?)
            .into_iter()
            .find(|(id, _)| id == take);
        found
            .map(|(_, m)| m)
            .ok_or_else(|| ModelError::Invalid(format!("there's no take {take} on that track")))
    }
}

fn full() -> ModelError {
    ModelError::Invalid(format!("a track holds at most {MAX_TAKES} takes"))
}

fn set_or_clear(m: &LoroMap, key: &str, value: Option<loro::LoroValue>) -> Result<()> {
    match value {
        Some(v) => m.insert(key, v)?,
        None if m.get(key).is_some() => m.delete(key)?,
        None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests;
