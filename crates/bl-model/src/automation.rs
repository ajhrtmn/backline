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
//! drawn point an entry of its own, `[place, value, shape, bend, steps]` (and
//! from where to where if it has only a part of its shape), so two
//! people drawing in one lane both keep their points. Many at once, as a hand
//! on a fader writes them, share entries (see `packed`). If both made a lane for the
//! same setting, it reads as one with the points of both. A lane whose
//! plugin or send is gone is kept: it waits for it to come back.

use crate::inserts::{bad, short};
use crate::{
    get_bool, get_str, limits, NodeId, NodeKind, Project, Result, Strip, GRAINS_PER_TICK, MAX_TICK,
};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod packed;
mod written;
pub use written::{spans_from_bytes, spans_to_bytes, Written, WrittenSpan};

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
/// Points put in at once that go in chunks (see `packed`); fewer get an entry
/// each.
const MANY: usize = 32;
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

impl PointId {
    /// What a point is called that only holds what a cut left, until it's
    /// in a lane and has an id of its own that starts the same.
    pub fn seam() -> PointId {
        PointId("s".into())
    }

    /// Whether an arrangement put the point there, where it cut the line.
    pub fn is_seam(&self) -> bool {
        self.0.starts_with('s')
    }
}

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
    /// From where to where along its shape (0 to 1) the line goes, when
    /// that's not all of it: what's left of a curve that was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<[f64; 2]>,
}

impl LanePoint {
    pub fn new(at: i64, value: f64) -> LanePoint {
        LanePoint {
            at,
            value,
            ..Default::default()
        }
    }

    /// Put in range where that keeps the music, or nothing where it can't be:
    /// it has no value.
    fn tidy(self, target: &LaneTarget) -> Option<LanePoint> {
        let bend = if self.bend.is_finite() {
            self.bend
        } else {
            0.0
        };
        self.value.is_finite().then(|| {
            LanePoint {
                at: self.at.clamp(0, MAX_LANE_PLACE),
                value: target.in_range(self.value),
                bend: bend.clamp(-1.0, 1.0),
                ..self
            }
            .settled()
        })
    }

    /// Every number in it is one.
    pub fn is_finite(&self) -> bool {
        let part = self.part.iter().flatten();
        self.value.is_finite() && self.bend.is_finite() && part.copied().all(f64::is_finite)
    }

    /// With only the steps and the part its shape can have.
    pub fn settled(mut self) -> LanePoint {
        self.steps = match (self.shape, self.steps) {
            (LineShape::Stairs, 0) => STAIRS,
            (LineShape::Stairs, n) => n.clamp(2, MAX_STAIRS),
            _ => 0,
        };
        let smooth = match self.shape {
            LineShape::Hold => false,
            LineShape::Linear => self.bend != 0.0,
            _ => true,
        };
        let some = |[a, b]: &[f64; 2]| 0.0 <= *a && a < b && *b <= 1.0 && b - a < 1.0;
        self.part = self.part.filter(|p| smooth && some(p));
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

/// A point from its stored list, or nothing if it has no place or value.
fn point_from(id: &str, v: &LoroValue, target: &LaneTarget) -> Option<LanePoint> {
    let LoroValue::List(f) = v else { return None };
    if id.is_empty() || id.len() > 64 {
        return None;
    }
    let shape = number(f.get(2)).unwrap_or(0.0);
    let shape = LineShape::ALL
        .get(shape.clamp(0.0, 255.0) as usize)
        .copied();
    LanePoint {
        id: PointId(id.into()),
        at: number(f.first())?.clamp(0.0, MAX_LANE_PLACE as f64) as i64,
        value: number(f.get(1))?,
        shape: shape.unwrap_or_default(),
        bend: number(f.get(3)).unwrap_or(0.0),
        steps: number(f.get(4)).unwrap_or(0.0).clamp(0.0, 255.0) as u8,
        part: number(f.get(5)).zip(number(f.get(6))).map(|(a, b)| [a, b]),
    }
    .tidy(target)
}

fn point_value(p: &LanePoint) -> LoroValue {
    let shape = LineShape::ALL.iter().position(|s| *s == p.shape);
    let mut v = vec![
        LoroValue::I64(p.at),
        LoroValue::Double(p.value),
        LoroValue::I64(shape.unwrap_or(0) as i64),
        LoroValue::Double(p.bend),
    ];
    if p.steps > 0 || p.part.is_some() {
        v.push(LoroValue::I64(i64::from(p.steps)));
    }
    v.extend(p.part.into_iter().flatten().map(LoroValue::Double));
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
    let mut have = Have::default();
    if let Some(all) = points_map(m) {
        have.read(all, &target);
    }
    let mut points: Vec<LanePoint> = have.named().points.into_iter().map(|(p, _)| p).collect();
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

/// Where a point is stored.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Home {
    /// An entry of its own, in this one of the maps.
    Own(usize),
    /// In this one of the chunks, at this index.
    In(usize, usize),
}

/// One entry that holds many points.
struct Chunk {
    map: usize,
    id: String,
    /// As they are now, with what was changed since; the ones that are gone
    /// keep their index.
    points: Vec<LanePoint>,
    /// How many of them are still there.
    left: usize,
    /// The ones with an entry of their own that says how they are now.
    changed: HashSet<usize>,
    /// The ones with an entry that says they're gone.
    gone: HashSet<usize>,
}

fn id_in(chunk: &str, i: usize) -> String {
    // By hand: a song can have hundreds of thousands, and `format!` takes
    // three times as long.
    let mut digits = [0u8; 20];
    let (mut n, mut at) = (i, digits.len());
    loop {
        at -= 1;
        digits[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    let mut id = String::with_capacity(chunk.len() + 1 + digits.len() - at);
    id.push_str(chunk);
    id.push('.');
    id.extend(digits[at..].iter().map(|d| char::from(*d)));
    id
}

/// A lane's points, and where in the document each of them is. The ones in
/// chunks have no id until [`Have::named`].
#[derive(Default)]
struct Have {
    maps: Vec<LoroMap>,
    chunks: Vec<Chunk>,
    points: Vec<(LanePoint, Home)>,
}

impl Have {
    fn read(&mut self, all: LoroMap, target: &LaneTarget) {
        let map = self.maps.len();
        let first = self.chunks.len();
        let mut alone = Vec::with_capacity(all.len());
        all.for_each(|id, v| match v {
            ValueOrContainer::Value(LoroValue::Binary(b)) => {
                let named = (1..=60).contains(&id.len()) && !id.contains('.');
                if let (true, Some(points)) = (named, packed::unpack(&b)) {
                    self.chunks.push(Chunk {
                        map,
                        id: id.to_owned(),
                        points,
                        left: 0,
                        changed: HashSet::new(),
                        gone: HashSet::new(),
                    });
                }
            }
            ValueOrContainer::Value(v) => alone.push((id.to_owned(), v)),
            _ => {}
        });
        self.maps.push(all);
        let which: HashMap<String, usize> = match self.chunks.get(first..) {
            Some(new) if !alone.is_empty() => new
                .iter()
                .enumerate()
                .map(|(i, c)| (c.id.clone(), first + i))
                .collect(),
            _ => HashMap::new(),
        };
        for (id, v) in alone {
            let point = point_from(&id, &v, target);
            let of = || {
                let (chunk, i) = id.split_once('.')?;
                let c = *which.get(chunk)?;
                let i: usize = i.parse().ok()?;
                (id_in(chunk, i) == id && i < self.chunks[c].points.len()).then_some((c, i))
            };
            match (of(), point) {
                (Some((c, i)), Some(p)) => {
                    self.chunks[c].points[i] = p;
                    self.chunks[c].changed.insert(i);
                }
                (Some((c, i)), None) => {
                    self.chunks[c].gone.insert(i);
                }
                (None, Some(p)) => self.points.push((p, Home::Own(map))),
                (None, None) => {}
            }
        }
        for (c, chunk) in self.chunks.iter_mut().enumerate().skip(first) {
            for (i, p) in chunk.points.iter_mut().enumerate() {
                if chunk.gone.contains(&i) {
                    continue;
                }
                if let Some(p) = std::mem::take(p).tidy(target) {
                    chunk.left += 1;
                    self.points.push((p, Home::In(c, i)));
                }
            }
        }
    }

    fn named(mut self) -> Have {
        for (p, home) in &mut self.points {
            if let Home::In(c, i) = home {
                p.id = PointId(id_in(&self.chunks[*c].id, *i));
            }
        }
        self
    }

    /// Which of each chunk's points these are.
    fn by_chunk(homes: impl Iterator<Item = Home>) -> HashMap<usize, Vec<usize>> {
        let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
        for h in homes {
            if let Home::In(c, i) = h {
                out.entry(c).or_default().push(i);
            }
        }
        out
    }

    /// Take these of its points out of the document.
    fn remove(&mut self, points: &[usize]) -> Result<()> {
        for &n in points {
            let (p, home) = &self.points[n];
            if let Home::Own(m) = home {
                self.maps[*m].delete(&p.id.0)?;
            }
        }
        for (c, which) in Have::by_chunk(points.iter().map(|&n| self.points[n].1)) {
            let chunk = &mut self.chunks[c];
            let map = &self.maps[chunk.map];
            chunk.left = chunk.left.saturating_sub(which.len());
            if chunk.left == 0 {
                // Nothing is left of it, so nor is what was said about it.
                map.delete(&chunk.id)?;
                for i in chunk.changed.drain().chain(chunk.gone.drain()) {
                    map.delete(&id_in(&chunk.id, i))?;
                }
                continue;
            }
            for i in which {
                map.insert(&id_in(&chunk.id, i), false)?;
                chunk.changed.remove(&i);
                chunk.gone.insert(i);
            }
        }
        Ok(())
    }

    /// Put these in place of the ones they're numbered by.
    fn change(&mut self, points: &[(usize, &LanePoint)]) -> Result<()> {
        let homes = points.iter().map(|(n, _)| self.points[*n].1);
        let mut whole = Have::by_chunk(homes);
        // Most of a chunk at once: the chunk says it itself again.
        whole.retain(|c, which| which.len() > 8 && which.len() * 2 > self.chunks[*c].left);
        for (p, home) in &self.points {
            if let Home::In(c, i) = home {
                if whole.contains_key(c) {
                    self.chunks[*c].points[*i] = p.clone();
                }
            }
        }
        for (n, p) in points {
            match self.points[*n].1 {
                Home::Own(m) => {
                    self.maps[m].insert(&p.id.0, point_value(p))?;
                }
                Home::In(c, i) if whole.contains_key(&c) => {
                    self.chunks[c].points[i] = (*p).clone();
                }
                Home::In(c, _) => {
                    self.maps[self.chunks[c].map].insert(&p.id.0, point_value(p))?;
                }
            }
        }
        for c in whole.into_keys() {
            let chunk = &mut self.chunks[c];
            let map = &self.maps[chunk.map];
            map.insert(&chunk.id, packed::pack(&chunk.points))?;
            for i in chunk.changed.drain() {
                map.delete(&id_in(&chunk.id, i))?;
            }
        }
        Ok(())
    }
}

/// The maps of one lane, as they are in the document.
struct Stored(Vec<LoroMap>);

impl Stored {
    fn points(&self) -> Have {
        let mut have = Have::default();
        for lane in &self.0 {
            if let (Some(target), Some(all)) = (target_of(lane), points_map(lane)) {
                have.read(all, &target);
            }
        }
        have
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
        let new = points
            .iter()
            .map(|p| check_point(p, target))
            .collect::<Result<Vec<_>>>()?;
        let lane = self.stored(strip, target)?;
        // In order, and which of `points` each was.
        let mut new: Vec<(usize, LanePoint)> = new.into_iter().enumerate().collect();
        new.sort_by_key(|(_, p)| p.at);
        if new.windows(2).any(|w| w[0].1.at == w[1].1.at) {
            return Err(bad("two of the points are on the same place"));
        }
        let goes = |p: &LanePoint| {
            clear.is_some_and(|(a, b)| (a..=b).contains(&p.at))
                || new.binary_search_by_key(&p.at, |(_, n)| n.at).is_ok()
        };
        let mut have = lane.points();
        let gone: Vec<usize> = (0..have.points.len())
            .filter(|&n| goes(&have.points[n].0))
            .collect();
        let had = have.points.len();
        full(had - gone.len() + new.len(), had)?;
        let mut ids = vec![PointId::default(); new.len()];
        self.together(|p| {
            have.remove(&gone)?;
            if !new.is_empty() {
                let map = match lane.0.first() {
                    Some(m) => m.clone(),
                    None => p.new_lane(strip, target)?,
                };
                let all = match points_map(&map) {
                    Some(m) => m,
                    None => map.insert_container("points", LoroMap::new())?,
                };
                let fresh = p.fresh_ids("p", new.len());
                if new.len() > MANY {
                    let mut some = Vec::with_capacity(packed::CHUNK);
                    for (chunk, id) in new.chunks_mut(packed::CHUNK).zip(fresh) {
                        some.clear();
                        some.extend(chunk.iter_mut().map(|(_, x)| std::mem::take(x)));
                        all.insert(&id, packed::pack(&some))?;
                        for (i, (n, _)) in chunk.iter().enumerate() {
                            ids[*n] = PointId(id_in(&id, i));
                        }
                    }
                } else {
                    for ((n, x), id) in new.iter().zip(fresh) {
                        all.insert(&id, point_value(x))?;
                        ids[*n] = PointId(id);
                    }
                }
            }
            p.doc().commit();
            Ok(ids)
        })
    }

    /// Make these lanes' points these: the ones with an id a lane knows are
    /// changed, ones without one are new, and the rest goes. One undo step.
    pub fn rewrite_lanes(&mut self, all: &[(Strip, LaneTarget, Vec<LanePoint>)]) -> Result<()> {
        // Ids for all of them at once: nothing's stored until the end.
        let new = all.iter().map(|(_, _, now)| now.len()).sum();
        let mut ids = [self.fresh_ids("s", new), self.fresh_ids("p", new)];
        self.together(|p| {
            for (strip, target, now) in all {
                p.rewrite_lane(*strip, target, now, &mut ids)?;
            }
            Ok(())
        })
    }

    fn rewrite_lane(
        &mut self,
        strip: Strip,
        target: &LaneTarget,
        now: &[LanePoint],
        [seams, fresh]: &mut [impl Iterator<Item = String>; 2],
    ) -> Result<()> {
        let now = now
            .iter()
            .map(|p| check_point(p, target))
            .collect::<Result<Vec<_>>>()?;
        let lane = self.stored(strip, target)?;
        let mut have = lane.points().named();
        full(now.len(), have.points.len())?;
        let by_id: HashMap<&str, &LanePoint> = now.iter().map(|p| (p.id.0.as_str(), p)).collect();
        let (mut gone, mut changes, mut known) = (Vec::new(), Vec::new(), HashSet::new());
        for (n, (p, _)) in have.points.iter().enumerate() {
            match by_id.get(p.id.0.as_str()) {
                None => gone.push(n),
                Some(new) => {
                    known.insert(p.id.0.clone());
                    if **new != *p {
                        changes.push((n, *new));
                    }
                }
            }
        }
        let new = |p: &&LanePoint| !known.contains(&p.id.0);
        let (cut, copied): (Vec<&LanePoint>, Vec<&LanePoint>) =
            now.iter().filter(new).partition(|p| p.id.is_seam());
        have.remove(&gone)?;
        have.change(&changes)?;
        let Some(all) = lane.0.first().and_then(points_map) else {
            return Ok(());
        };
        for (x, id) in cut.iter().zip(seams) {
            all.insert(&id, point_value(x))?;
        }
        for some in copied.chunks(packed::CHUNK) {
            if copied.len() > MANY {
                let some: Vec<LanePoint> = some.iter().map(|p| (*p).clone()).collect();
                all.insert(&fresh.next().unwrap_or_default(), packed::pack(&some))?;
                continue;
            }
            for (x, id) in some.iter().zip(&mut *fresh) {
                all.insert(&id, point_value(x))?;
            }
        }
        Ok(())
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
        let mut have = self.stored(strip.into(), target)?.points().named();
        let ids: HashSet<&PointId> = new.iter().map(|p| &p.id).collect();
        let places: HashSet<i64> = new.iter().map(|p| p.at).collect();
        if places.len() != new.len() || ids.len() != new.len() {
            return Err(bad("two of the points are on the same place"));
        }
        let by_id: HashMap<&PointId, usize> = have
            .points
            .iter()
            .enumerate()
            .filter_map(|(n, (p, _))| ids.contains(&p.id).then_some((&p.id, n)))
            .collect();
        if let Some(p) = new.iter().find(|p| !by_id.contains_key(&p.id)) {
            return Err(bad(format!("the lane has no point {}", p.id)));
        }
        let changes: Vec<(usize, &LanePoint)> = new
            .iter()
            .filter_map(|p| by_id.get(&p.id).map(|&n| (n, p)))
            .filter(|&(n, p)| have.points[n].0 != *p)
            .collect();
        let under: Vec<usize> = (0..have.points.len())
            .filter(|&n| {
                let p = &have.points[n].0;
                places.contains(&p.at) && !ids.contains(&p.id)
            })
            .collect();
        self.together(|p| {
            have.remove(&under)?;
            have.change(&changes)?;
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
        let ids: HashSet<&PointId> = ids.iter().collect();
        let mut have = self.stored(strip.into(), target)?.points().named();
        let gone: Vec<usize> = (0..have.points.len())
            .filter(|&n| ids.contains(&have.points[n].0.id))
            .collect();
        have.remove(&gone)?;
        self.doc().commit();
        Ok(gone.len())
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
