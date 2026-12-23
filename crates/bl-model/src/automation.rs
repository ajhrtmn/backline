//! Automation lanes (ADR-0014): how one setting moves through the song.
//!
//! A lane belongs to a track, a bus or the master and names one setting: the
//! fader, pan, mute, a send, or a setting of a plugin, found by the plugin's
//! lasting id. Its points sit at musical places and hold values in the
//! setting's own units; what's between them is worked out along the
//! setting's control law by `bl_dsp::automation`, for drawing and playing
//! alike.
//!
//! Stored in the strip's map as `auto/<id>`: `{target, off, points}`, each
//! point an entry of its own, `[place, value, shape, bend, steps]`, so two people
//! drawing in one lane both keep their points. If both made a lane for the
//! same setting, it reads as one with the points of both. A lane whose
//! plugin or send is gone is kept: it waits for it to come back.

use crate::inserts::{bad, short};
use crate::{
    get_bool, get_str, limits, NodeId, NodeKind, Project, Result, Strip, GRAINS_PER_TICK, MAX_TICK,
};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Most points in one lane.
pub const MAX_LANE_POINTS: usize = 20_000;
/// Most lanes on one track.
pub const MAX_LANES: usize = 256;
/// Read at most: what two people drew can add up to more than one may.
const MOST_READ: usize = 4;
/// The latest place a point can have, in grains.
pub const MAX_LANE_PLACE: i64 = MAX_TICK * GRAINS_PER_TICK;
/// Most steps in one stretch of stairs, and how many there are unless said.
pub const MAX_STAIRS: u8 = 64;
const STAIRS: u8 = 4;
/// No setting goes further than this either way.
const MAX_VALUE: f64 = 1e9;
pub(crate) const LANE: &str = "auto/";

/// Which setting a lane moves.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LaneTarget {
    /// In dB.
    Fader,
    /// -1 (left) to 1 (right).
    Pan,
    /// 1 is muted, 0 isn't.
    Mute,
    /// The level of the send to this bus, in dB.
    Send(NodeId),
    /// A setting of an insert, an instrument or a MIDI FX, by the plugin's
    /// lasting id (`Insert::uid`).
    Plugin { uid: String, param: String },
}

impl std::fmt::Display for LaneTarget {
    /// As stored.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LaneTarget::Fader => f.write_str("fader"),
            LaneTarget::Pan => f.write_str("pan"),
            LaneTarget::Mute => f.write_str("mute"),
            LaneTarget::Send(to) => write!(f, "send/{to}"),
            LaneTarget::Plugin { uid, param } => write!(f, "plugin/{uid}/{param}"),
        }
    }
}

impl LaneTarget {
    pub fn plugin(uid: &str, param: &str) -> LaneTarget {
        LaneTarget::Plugin {
            uid: uid.into(),
            param: short(param),
        }
    }

    pub fn parse(s: &str) -> Option<LaneTarget> {
        Some(match s {
            "fader" => LaneTarget::Fader,
            "pan" => LaneTarget::Pan,
            "mute" => LaneTarget::Mute,
            _ => {
                if let Some(to) = s.strip_prefix("send/") {
                    return to.parse().ok().map(LaneTarget::Send);
                }
                let (uid, param) = s.strip_prefix("plugin/")?.split_once('/')?;
                let ok = !uid.is_empty() && uid.len() <= 64 && !param.is_empty();
                return ok.then(|| LaneTarget::plugin(uid, param));
            }
        })
    }

    /// The nearest value the setting can have; a plugin's own limits are
    /// for whoever knows the plugin.
    fn in_range(&self, v: f64) -> f64 {
        match self {
            LaneTarget::Fader => limits::fader_db(v),
            LaneTarget::Pan => limits::pan(v),
            LaneTarget::Mute => f64::from(u8::from(v >= 0.5)),
            LaneTarget::Send(_) => crate::routing::send_db(v),
            LaneTarget::Plugin { .. } => v.clamp(-MAX_VALUE, MAX_VALUE),
        }
    }
}

/// How a lane goes from a point to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineShape {
    #[default]
    Linear,
    /// Most of the way early, then levelling off.
    Fast,
    /// Little at first, then all at once.
    Slow,
    /// Slow at both ends.
    SCurve,
    /// Stays, and jumps at the next point.
    Hold,
    /// Even steps, as many as the point says.
    Stairs,
}

impl LineShape {
    pub const ALL: [LineShape; 6] = [
        LineShape::Linear,
        LineShape::Fast,
        LineShape::Slow,
        LineShape::SCurve,
        LineShape::Hold,
        LineShape::Stairs,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            LineShape::Linear => "linear",
            LineShape::Fast => "fast",
            LineShape::Slow => "slow",
            LineShape::SCurve => "s-curve",
            LineShape::Hold => "hold",
            LineShape::Stairs => "stairs",
        }
    }

    pub fn parse(s: &str) -> Option<LineShape> {
        let s = s.to_ascii_lowercase();
        let named = LineShape::ALL.into_iter().find(|x| x.as_str() == s);
        named.or(match s.as_str() {
            "stair" | "steps" => Some(LineShape::Stairs),
            "line" | "straight" => Some(LineShape::Linear),
            "scurve" | "s" => Some(LineShape::SCurve),
            "jump" => Some(LineShape::Hold),
            _ => None,
        })
    }
}

/// A point's id: unique in the song, for its whole life.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PointId(pub String);

impl std::fmt::Display for PointId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LanePoint {
    /// Empty when it's new: the lane gives it one.
    pub id: PointId,
    /// Grains from the song's start (see [`crate::GRAINS_PER_QUARTER`]).
    pub at: i64,
    /// In the setting's own units.
    pub value: f64,
    /// From here to the next point.
    pub shape: LineShape,
    /// -1 (later) to 1 (sooner): bends that shape.
    pub bend: f64,
    /// How many steps stairs have, from 2 to [`MAX_STAIRS`]; 0 for any other
    /// shape.
    #[serde(default)]
    pub steps: u8,
}

impl LanePoint {
    pub fn new(at: i64, value: f64) -> LanePoint {
        LanePoint {
            at,
            value,
            ..Default::default()
        }
    }

    /// With only the steps its shape has.
    fn settled(mut self) -> LanePoint {
        self.steps = match (self.shape, self.steps) {
            (LineShape::Stairs, 0) => STAIRS,
            (LineShape::Stairs, n) => n.clamp(2, MAX_STAIRS),
            _ => 0,
        };
        self
    }
}

/// One lane, as plain data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub target: LaneTarget,
    /// The setting keeps its fixed value.
    pub off: bool,
    /// In order. Two people can each have put one on the same place; then
    /// the line arrives at the first and leaves from the last.
    pub points: Arc<[LanePoint]>,
}

impl Lane {
    /// It says what the setting is: it isn't off, and has points.
    pub fn plays(&self) -> bool {
        !self.off && !self.points.is_empty()
    }
}

/// The lane for a setting, if there is one.
pub fn find_lane<'a>(lanes: &'a [Lane], target: &LaneTarget) -> Option<&'a Lane> {
    lanes.iter().find(|l| l.target == *target)
}

/// Whether an entry of a strip's map is one of its lanes.
pub(crate) fn is_lane(key: &str) -> bool {
    key.starts_with(LANE)
}

/// The lanes' maps in a strip's map, in the order they were made. More than
/// one can be for the same setting.
pub(crate) fn lane_maps(strip: &LoroMap) -> Vec<LoroMap> {
    let mut out = Vec::new();
    strip.for_each(|k, v| {
        if let (true, ValueOrContainer::Container(loro::Container::Map(m))) = (is_lane(k), v) {
            out.push((k.to_owned(), m));
        }
    });
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.truncate(MAX_LANES * MOST_READ);
    out.into_iter().map(|(_, m)| m).collect()
}

fn number(v: Option<&LoroValue>) -> Option<f64> {
    match v? {
        LoroValue::Double(x) => Some(*x).filter(|x| x.is_finite()),
        LoroValue::I64(x) => Some(*x as f64),
        _ => None,
    }
}

/// A point from its stored list: put in range where that keeps the music,
/// left out where it can't be (no place or value).
fn point_from(id: &str, v: &LoroValue, target: &LaneTarget) -> Option<LanePoint> {
    let LoroValue::List(f) = v else { return None };
    if id.is_empty() || id.len() > 64 {
        return None;
    }
    let shape = number(f.get(2)).unwrap_or(0.0);
    let shape = LineShape::ALL
        .get(shape.clamp(0.0, 255.0) as usize)
        .copied();
    let point = LanePoint {
        id: PointId(id.into()),
        at: (number(f.first())?.clamp(0.0, MAX_LANE_PLACE as f64)) as i64,
        value: target.in_range(number(f.get(1))?),
        shape: shape.unwrap_or_default(),
        bend: number(f.get(3)).unwrap_or(0.0).clamp(-1.0, 1.0),
        steps: number(f.get(4)).unwrap_or(0.0).clamp(0.0, 255.0) as u8,
    };
    Some(point.settled())
}

fn point_value(p: &LanePoint) -> LoroValue {
    let shape = LineShape::ALL.iter().position(|s| *s == p.shape);
    let mut v = vec![
        LoroValue::I64(p.at),
        LoroValue::Double(p.value),
        LoroValue::I64(shape.unwrap_or(0) as i64),
        LoroValue::Double(p.bend),
    ];
    if p.steps > 0 {
        v.push(LoroValue::I64(i64::from(p.steps)));
    }
    LoroValue::List(v.into())
}

fn points_map(lane: &LoroMap) -> Option<LoroMap> {
    match lane.get("points") {
        Some(ValueOrContainer::Container(loro::Container::Map(m))) => Some(m),
        _ => None,
    }
}

fn target_of(lane: &LoroMap) -> Option<LaneTarget> {
    LaneTarget::parse(&get_str(lane, "target")?)
}

fn in_order(points: &mut Vec<LanePoint>) {
    points.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    points.truncate(MAX_LANE_POINTS * MOST_READ);
}

/// What one lane's map holds, or `None` if it's damaged beyond reading.
pub(crate) fn read_lane(m: &LoroMap) -> Option<Lane> {
    let target = target_of(m)?;
    let mut points = Vec::new();
    if let Some(all) = points_map(m) {
        points.reserve(all.len());
        all.for_each(|id, v| {
            if let ValueOrContainer::Value(v) = v {
                points.extend(point_from(id, &v, &target));
            }
        });
    }
    in_order(&mut points);
    Some(Lane {
        target,
        off: get_bool(m, "off").unwrap_or(false),
        points: points.into(),
    })
}

/// A strip's lanes, one for each setting, those of one kind together.
pub(crate) fn settle(mut lanes: Vec<Lane>) -> Vec<Lane> {
    // Stable, so of two for one setting the first made is first.
    lanes.sort_by(|a, b| a.target.cmp(&b.target));
    lanes.dedup_by(|next, first| {
        let same = next.target == first.target;
        if same && !next.points.is_empty() {
            let mut both = first.points.to_vec();
            both.extend(next.points.iter().cloned());
            in_order(&mut both);
            first.points = both.into();
        }
        if same {
            // Off only if it is for both.
            first.off &= next.off;
        }
        same
    });
    lanes
}

fn check_point(p: &LanePoint, target: &LaneTarget) -> Result<LanePoint> {
    if !p.value.is_finite() || !p.bend.is_finite() {
        return Err(bad("a point needs a number for its value"));
    }
    if !(0..=MAX_LANE_PLACE).contains(&p.at) {
        return Err(bad(
            "a point goes between the song's start and its 400,000th quarter note",
        ));
    }
    Ok(LanePoint {
        value: target.in_range(p.value),
        bend: p.bend.clamp(-1.0, 1.0),
        ..p.clone()
    }
    .settled())
}

/// The maps of one lane, as they are in the document.
struct Stored(Vec<LoroMap>);

impl Stored {
    fn points(&self) -> Vec<(LoroMap, LanePoint)> {
        let mut out = Vec::new();
        for lane in &self.0 {
            let (Some(target), Some(all)) = (target_of(lane), points_map(lane)) else {
                continue;
            };
            all.for_each(|id, v| {
                if let ValueOrContainer::Value(v) = v {
                    out.extend(point_from(id, &v, &target).map(|p| (all.clone(), p)));
                }
            });
        }
        out
    }
}

impl Project {
    fn strip_map(&self, strip: Strip) -> Result<LoroMap> {
        match strip {
            Strip::Node(id) => self.meta(id),
            Strip::Master => Ok(self.doc().get_map("song")),
        }
    }

    /// Whether `target` is a setting `strip` can have, whether or not it's
    /// there now.
    fn check_target(&self, strip: Strip, target: &LaneTarget) -> Result<()> {
        let own_sound = match strip {
            Strip::Master => {
                let ok = matches!(target, LaneTarget::Fader | LaneTarget::Plugin { .. });
                return ok
                    .then_some(())
                    .ok_or_else(|| bad("the master has a fader and plugins to automate"));
            }
            Strip::Node(id) => {
                !matches!(self.kind(id)?, NodeKind::FolderStack | NodeKind::VcaTrack)
            }
        };
        if own_sound {
            Ok(())
        } else {
            Err(bad(
                "it only holds tracks and has no sound of its own; automate the tracks in it, or make it a summing stack",
            ))
        }
    }

    fn stored(&self, strip: Strip, target: &LaneTarget) -> Result<Stored> {
        let mut all = lane_maps(&self.strip_map(strip)?);
        all.retain(|m| target_of(m).as_ref() == Some(target));
        Ok(Stored(all))
    }

    /// A strip's lanes (as in the snapshot, without taking one).
    pub fn lanes_of(&self, strip: impl Into<Strip>) -> Result<Vec<Lane>> {
        let maps = lane_maps(&self.strip_map(strip.into())?);
        Ok(settle(maps.iter().filter_map(read_lane).collect()))
    }

    /// Give a setting a lane, with nothing in it yet. Returns whether it
    /// was new.
    pub fn add_lane(&mut self, strip: impl Into<Strip>, target: &LaneTarget) -> Result<bool> {
        let strip = strip.into();
        self.check_target(strip, target)?;
        if !self.stored(strip, target)?.0.is_empty() {
            return Ok(false);
        }
        self.new_lane(strip, target)?;
        self.doc().commit();
        Ok(true)
    }

    fn new_lane(&self, strip: Strip, target: &LaneTarget) -> Result<LoroMap> {
        let map = self.strip_map(strip)?;
        if lane_maps(&map).len() >= MAX_LANES {
            return Err(bad(format!("a track holds at most {MAX_LANES} lanes")));
        }
        let key = format!("{LANE}{}", self.fresh_id("a"));
        let m = map.insert_container(&key, LoroMap::new())?;
        m.insert("target", target.to_string().as_str())?;
        m.insert_container("points", LoroMap::new())?;
        Ok(m)
    }

    /// Take a lane away, points and all: the setting keeps its fixed value.
    pub fn remove_lane(&mut self, strip: impl Into<Strip>, target: &LaneTarget) -> Result<()> {
        let map = self.strip_map(strip.into())?;
        let mut keys = Vec::new();
        map.for_each(|k, v| {
            if let (true, ValueOrContainer::Container(loro::Container::Map(m))) = (is_lane(k), v) {
                if target_of(&m).as_ref() == Some(target) {
                    keys.push(k.to_owned());
                }
            }
        });
        if keys.is_empty() {
            return Err(bad("that setting has no lane"));
        }
        for k in keys {
            map.delete(&k)?;
        }
        self.doc().commit();
        Ok(())
    }

    /// Let the setting's fixed value stand, or the lane move it again.
    pub fn set_lane_off(
        &mut self,
        strip: impl Into<Strip>,
        target: &LaneTarget,
        off: bool,
    ) -> Result<()> {
        let lane = self.stored(strip.into(), target)?;
        if lane.0.is_empty() {
            return Err(bad("that setting has no lane"));
        }
        for m in &lane.0 {
            if get_bool(m, "off").unwrap_or(false) != off {
                m.insert("off", off)?;
            }
        }
        self.doc().commit();
        Ok(())
    }

    /// Put points in a lane, which is made if there isn't one. A point that
    /// was already on one of their places goes. One undo step; returns
    /// their ids, in order.
    pub fn add_lane_points(
        &mut self,
        strip: impl Into<Strip>,
        target: &LaneTarget,
        points: &[LanePoint],
    ) -> Result<Vec<PointId>> {
        self.write_points(strip.into(), target, None, points)
    }

    /// Draw a stretch of a lane anew: what was from `from` up to and with
    /// `to` goes, and `points` come. One undo step.
    pub fn draw_lane(
        &mut self,
        strip: impl Into<Strip>,
        target: &LaneTarget,
        (from, to): (i64, i64),
        points: &[LanePoint],
    ) -> Result<Vec<PointId>> {
        self.write_points(strip.into(), target, Some((from, to)), points)
    }

    fn write_points(
        &mut self,
        strip: Strip,
        target: &LaneTarget,
        clear: Option<(i64, i64)>,
        points: &[LanePoint],
    ) -> Result<Vec<PointId>> {
        self.check_target(strip, target)?;
        let mut new = points
            .iter()
            .map(|p| check_point(p, target))
            .collect::<Result<Vec<_>>>()?;
        let lane = self.stored(strip, target)?;
        let places: std::collections::HashSet<i64> = new.iter().map(|p| p.at).collect();
        if places.len() != new.len() {
            return Err(bad("two of the points are on the same place"));
        }
        let goes = |p: &LanePoint| {
            places.contains(&p.at) || clear.is_some_and(|(a, b)| (a..=b).contains(&p.at))
        };
        let (gone, stay): (Vec<_>, Vec<_>) = lane.points().into_iter().partition(|(_, p)| goes(p));
        full(stay.len() + new.len(), stay.len() + gone.len())?;
        self.together(|p| {
            for (m, x) in &gone {
                m.delete(&x.id.0)?;
            }
            if !new.is_empty() {
                let map = match lane.0.first() {
                    Some(m) => m.clone(),
                    None => p.new_lane(strip, target)?,
                };
                let all = match points_map(&map) {
                    Some(m) => m,
                    None => map.insert_container("points", LoroMap::new())?,
                };
                for (x, id) in new.iter_mut().zip(p.fresh_ids("p", points.len())) {
                    x.id = PointId(id);
                    all.insert(&x.id.0, point_value(x))?;
                }
            }
            p.doc().commit();
            Ok(new.into_iter().map(|p| p.id).collect())
        })
    }

    /// Change points in place, found by their ids. One that's moved onto
    /// another's place takes it over. One undo step.
    pub fn edit_lane_points(
        &mut self,
        strip: impl Into<Strip>,
        target: &LaneTarget,
        points: &[LanePoint],
    ) -> Result<()> {
        let new = points
            .iter()
            .map(|p| check_point(p, target))
            .collect::<Result<Vec<_>>>()?;
        let have = self.stored(strip.into(), target)?.points();
        let ids: std::collections::HashSet<&PointId> = new.iter().map(|p| &p.id).collect();
        let places: std::collections::HashSet<i64> = new.iter().map(|p| p.at).collect();
        if places.len() != new.len() || ids.len() != new.len() {
            return Err(bad("two of the points are on the same place"));
        }
        let by_id: std::collections::HashMap<&PointId, (&LoroMap, &LanePoint)> =
            have.iter().map(|(m, p)| (&p.id, (m, p))).collect();
        if let Some(p) = new.iter().find(|p| !by_id.contains_key(&p.id)) {
            return Err(bad(format!("the lane has no point {}", p.id)));
        }
        self.together(|p| {
            for (m, x) in &have {
                if places.contains(&x.at) && !ids.contains(&x.id) {
                    m.delete(&x.id.0)?;
                }
            }
            for x in &new {
                if let Some((m, _)) = by_id.get(&x.id).filter(|(_, was)| *was != x) {
                    m.insert(&x.id.0, point_value(x))?;
                }
            }
            p.doc().commit();
            Ok(())
        })
    }

    /// Remove points by id; ones that aren't there are passed over. Returns
    /// how many went. The lane stays.
    pub fn remove_lane_points(
        &mut self,
        strip: impl Into<Strip>,
        target: &LaneTarget,
        ids: &[PointId],
    ) -> Result<usize> {
        let ids: std::collections::HashSet<&PointId> = ids.iter().collect();
        let mut gone = 0;
        for (m, p) in self.stored(strip.into(), target)?.points() {
            if ids.contains(&p.id) {
                m.delete(&p.id.0)?;
                gone += 1;
            }
        }
        self.doc().commit();
        Ok(gone)
    }
}

/// A lane two people overfilled can still be edited, only not grow.
fn full(points: usize, had: usize) -> Result<()> {
    if points > MAX_LANE_POINTS && points > had {
        return Err(bad(format!(
            "a lane holds at most {MAX_LANE_POINTS} points"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
