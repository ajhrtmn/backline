//! Clip editing (M2): stable clip ids, fades, a clip gain line, and the edits
//! the edit window makes (move, trim, split, delete). Each edit is one commit,
//! so one undo step, and edits a clip in place where it can, so two people
//! changing different things about the same clip at once both keep theirs.
//!
//! Clips live in each track's `clips` list as maps. A clip's id is stored in
//! its map (`id`); clips written before ids existed use the id of their map
//! container, which is just as stable, so old songs need no conversion.
//!
//! In a song whose tempo has been changed, a clip that follows it also has a
//! place in quarter notes (`place.rs`): `at`, `beats` and, for MIDI,
//! `offset_beats` and `repeat_beats`. Each is stored with the sample value it
//! replaces, which is left as it was. If the two no longer agree, somebody
//! who hadn't yet heard of the tempo change moved the clip, and the samples
//! they wrote are what counts.

use crate::changes::SongTime;
use crate::notes::{self, MAX_NOTES_PER_CLIP};
use crate::place::grains_from;
use crate::tempo::grain_quarters;
use crate::{
    get_str, limits, Clip, ModelError, NodeId, NodeKind, Project, Recorded, Repeat, Result, TakeId,
};
use loro::{ContainerID, ContainerTrait, LoroList, LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A clip's id: unique in the song and kept for the clip's whole life (a move
/// to another track keeps it; a split gives the right-hand part a new one).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ClipId(pub String);

impl std::fmt::Display for ClipId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for ClipId {
    fn from(s: &str) -> Self {
        ClipId(s.to_string())
    }
}

/// The shape of a fade, the same four curves Tracktion plays
/// (tracktion_AudioFadeCurve.h), so what's drawn is what's heard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FadeShape {
    Linear,
    /// Sine: rises fast, then levels off. A pair of these is equal-power,
    /// which keeps unrelated material at a steady level through a crossfade.
    #[default]
    Convex,
    /// 1 - cosine: starts slow, then rises fast.
    Concave,
    /// Slow at both ends.
    SCurve,
}

impl FadeShape {
    pub const ALL: [FadeShape; 4] = [
        FadeShape::Linear,
        FadeShape::Convex,
        FadeShape::Concave,
        FadeShape::SCurve,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FadeShape::Linear => "linear",
            FadeShape::Convex => "convex",
            FadeShape::Concave => "concave",
            FadeShape::SCurve => "s-curve",
        }
    }

    pub fn parse(s: &str) -> Option<FadeShape> {
        Some(match s.to_ascii_lowercase().as_str() {
            "linear" | "lin" => FadeShape::Linear,
            "convex" | "sine" | "equal-power" | "equalpower" | "power" => FadeShape::Convex,
            "concave" | "exp" | "slow" => FadeShape::Concave,
            "s-curve" | "scurve" | "s" => FadeShape::SCurve,
            _ => return None,
        })
    }

    /// Gain at `alpha` along a fade-in (0 = start, silent; 1 = end, full).
    /// A fade-out is the same curve read backwards: `gain(1 - alpha)`.
    pub fn gain(self, alpha: f64) -> f64 {
        let a = if alpha.is_nan() {
            0.0
        } else {
            alpha.clamp(0.0, 1.0)
        };
        let half_pi = std::f64::consts::FRAC_PI_2;
        match self {
            FadeShape::Linear => a,
            FadeShape::Convex => (a * half_pi).sin(),
            FadeShape::Concave => 1.0 - (a * half_pi).cos(),
            FadeShape::SCurve => (1.0 - a) * (1.0 - (a * half_pi).cos()) + a * (a * half_pi).sin(),
        }
    }
}

/// A fade at one end of a clip: its length in samples and its shape.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Fade {
    pub length: i64,
    pub shape: FadeShape,
    /// A clip cut where it fades: from where to where of the shape is left
    /// here, 0 its silent end and 1 its full one. `None`: all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<[f64; 2]>,
}

impl Fade {
    /// All of a shape over `length` samples.
    pub fn new(length: i64, shape: FadeShape) -> Fade {
        Fade {
            length,
            shape,
            part: None,
        }
    }

    /// The part of the shape it has.
    pub fn span(&self) -> [f64; 2] {
        self.part.unwrap_or([0.0, 1.0])
    }

    /// Gain at `alpha` along it, from its quieter end (0) to its louder (1).
    pub fn gain(&self, alpha: f64) -> f64 {
        let [from, to] = self.span();
        let alpha = if alpha.is_nan() { 0.0 } else { alpha };
        self.shape.gain(from + (to - from) * alpha.clamp(0.0, 1.0))
    }

    /// The part of it from `a` to `b` (0 to 1 along it), `length` samples
    /// long.
    pub(crate) fn cut(&self, length: i64, a: f64, b: f64) -> Fade {
        let [from, to] = self.span();
        let at = |x: f64| from + (to - from) * x;
        Fade {
            length,
            shape: self.shape,
            part: some_part([at(a), at(b)]),
        }
    }
}

/// A part of a fade's shape, or `None` for all of it or nonsense.
fn some_part(p: [f64; 2]) -> Option<[f64; 2]> {
    let [a, b] = p;
    (0.0 <= a && a < b && b <= 1.0 && b - a < 1.0).then_some(p)
}

/// A point on a clip's gain line: where (samples from the clip's start) and
/// how much (dB). Between points the line is a Catmull-Rom spline (SHP-02).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GainPoint {
    pub at: i64,
    pub db: f64,
}

/// Which end of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Most clips one command changes at once.
const AT_ONCE: usize = 10_000;

/// Most points one clip's gain line may hold.
pub const MAX_GAIN_POINTS: usize = 4096;

impl Clip {
    /// One past the clip's last sample.
    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.length)
    }

    /// The clip's level (linear gain) at `at` samples from its start, from its
    /// gain, its gain line and its fades. Used by drawing and by tests.
    pub fn gain_at(&self, at: i64) -> f64 {
        if at < 0 || at >= self.length {
            return 0.0;
        }
        let mut g = db_to_gain(self.gain_db + self.line_db_at(at));
        let (fi, fo) = self.fade_lengths();
        if fi > 0 && at < fi {
            g *= self.fade_in.gain((at as f64 + 0.5) / fi as f64);
        }
        if fo > 0 && at >= self.length - fo {
            let into = at - (self.length - fo);
            g *= self.fade_out.gain(1.0 - (into as f64 + 0.5) / fo as f64);
        }
        g
    }

    /// Fade lengths as played: never longer than the clip together.
    pub fn fade_lengths(&self) -> (i64, i64) {
        let fi = self.fade_in.length.clamp(0, self.length);
        let fo = self.fade_out.length.clamp(0, self.length);
        if fi + fo <= self.length {
            (fi, fo)
        } else {
            // Share the clip between them in proportion.
            let fi2 = ((fi as f64 / (fi + fo) as f64) * self.length as f64).round() as i64;
            (fi2, self.length - fi2)
        }
    }

    /// The gain line's value in dB at `at` (0 with no points).
    pub fn line_db_at(&self, at: i64) -> f64 {
        let p = &self.gain_points;
        match p.len() {
            0 => 0.0,
            1 => p[0].db,
            _ => {
                if at <= p[0].at {
                    return p[0].db;
                }
                if at >= p[p.len() - 1].at {
                    return p[p.len() - 1].db;
                }
                let i = p.partition_point(|q| q.at <= at) - 1;
                let (p1, p2) = (p[i], p[i + 1]);
                let p0 = if i > 0 { p[i - 1] } else { p1 };
                let p3 = if i + 2 < p.len() { p[i + 2] } else { p2 };
                let t = (at - p1.at) as f64 / (p2.at - p1.at).max(1) as f64;
                // Catmull-Rom, then kept between its two neighbours so the line
                // never overshoots past the points you set.
                let v = catmull_rom(p0.db, p1.db, p2.db, p3.db, t);
                v.clamp(p1.db.min(p2.db), p1.db.max(p2.db))
            }
        }
    }
}

fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

pub fn db_to_gain(db: f64) -> f64 {
    if db <= limits::FADER_MIN_DB {
        0.0
    } else {
        10f64.powf(db / 20.0)
    }
}

// ---------------------------------------------------------------- storage

pub(crate) fn container_clip_id(m: &LoroMap) -> ClipId {
    match m.id() {
        ContainerID::Normal { peer, counter, .. } => ClipId(format!("{counter}@{peer}")),
        ContainerID::Root { name, .. } => ClipId(name.to_string()),
    }
}

/// A clip's id: the one stored in it, else its map's.
pub(crate) fn clip_id_of(m: &LoroMap) -> ClipId {
    match get_str(m, "id") {
        Some(s) if !s.is_empty() && s.len() <= 128 => ClipId(s),
        _ => container_clip_id(m),
    }
}

/// A clip map's fields, read in one call (much faster than one lookup per
/// field when a song holds thousands of clips).
type Fields = loro::LoroMapValue;

fn num(v: &Fields, k: &str) -> Option<f64> {
    match v.get(k)? {
        LoroValue::Double(x) if x.is_finite() => Some(*x),
        LoroValue::I64(x) => Some(*x as f64),
        _ => None,
    }
}

fn text<'a>(v: &'a Fields, k: &str) -> Option<&'a str> {
    match v.get(k)? {
        LoroValue::String(s) => Some(s.as_str()),
        _ => None,
    }
}

fn whole(v: &Fields, k: &str) -> Option<i64> {
    // Clamped so hostile values can't overflow later arithmetic.
    num(v, k).map(|x| x.clamp(i64::MIN as f64 / 4.0, i64::MAX as f64 / 4.0) as i64)
}

fn fade_from(v: &Fields, which: &str) -> Fade {
    let (len_key, shape_key) = match which {
        "fade_in" => ("fade_in_len", "fade_in_shape"),
        _ => ("fade_out_len", "fade_out_shape"),
    };
    let length = whole(v, len_key).unwrap_or(0).max(0);
    let shape = text(v, shape_key)
        .and_then(FadeShape::parse)
        .unwrap_or_default();
    let part = match v.get(&format!("{which}_part")) {
        Some(LoroValue::List(l)) => match l.as_slice() {
            [LoroValue::Double(a), LoroValue::Double(b)] => some_part([*a, *b]),
            _ => None,
        },
        _ => None,
    };
    Fade {
        length,
        shape,
        part,
    }
}

/// The gain line's points as stored: in samples, and for a clip that
/// follows the song also in grains.
fn points_from(v: &Fields) -> Vec<(GainPoint, Option<i64>)> {
    let Some(LoroValue::List(items)) = v.get("gain_points") else {
        return Vec::new();
    };
    let mut pts: Vec<(GainPoint, Option<i64>)> = items
        .iter()
        .take(MAX_GAIN_POINTS)
        .filter_map(|v| match v {
            LoroValue::List(pair) if matches!(pair.len(), 2 | 3) => {
                let at = match &pair[0] {
                    LoroValue::I64(x) => *x,
                    LoroValue::Double(x) if x.is_finite() => {
                        x.clamp(-FURTHEST as f64, FURTHEST as f64) as i64
                    }
                    _ => return None,
                };
                let db = match &pair[1] {
                    LoroValue::Double(x) => *x,
                    LoroValue::I64(x) => *x as f64,
                    _ => return None,
                };
                let grain = match pair.get(2) {
                    Some(LoroValue::Double(q)) => grains_from(*q),
                    _ => None,
                };
                (at.abs() <= FURTHEST && db.is_finite()).then(|| {
                    let db = limits::clip_gain_db(db);
                    (GainPoint { at, db }, grain)
                })
            }
            _ => None,
        })
        .collect();
    pts.sort_by_key(|p| (p.1, p.0.at));
    pts.dedup_by_key(|p| (p.1, p.0.at));
    pts
}

/// Read one clip map. `None` for clips that can't be placed (damaged or
/// hostile values), so they never reach the engine.
pub(crate) fn read_clip(m: &LoroMap, time: &SongTime) -> Option<Clip> {
    let LoroValue::Map(v) = m.get_deep_value() else {
        return None;
    };
    clip_from_fields(&v, time, || container_clip_id(m))
}

/// A musical value stored as `[quarter notes, the samples it replaces]`,
/// while those samples are still what the clip says.
fn musical(v: &Fields, k: &str, samples: i64) -> Option<i64> {
    let LoroValue::List(f) = v.get(k)? else {
        return None;
    };
    let quarters = match f.first()? {
        LoroValue::Double(x) => *x,
        LoroValue::I64(x) => *x as f64,
        _ => return None,
    };
    match f.get(1)? {
        LoroValue::I64(s) if *s == samples => grains_from(quarters),
        _ => None,
    }
}

/// `[from, length, the samples they replace]`, in quarter notes; a length
/// of 0 is a clip that no longer repeats.
fn musical_repeat(v: &Fields, samples: Repeat) -> Option<Repeat> {
    let LoroValue::List(f) = v.get("repeat_beats")? else {
        return None;
    };
    let quarters = |i: usize| match f.get(i) {
        Some(LoroValue::Double(x)) => grains_from(*x),
        Some(LoroValue::I64(x)) => grains_from(*x as f64),
        _ => None,
    };
    let was = |i: usize| matches!(f.get(i), Some(LoroValue::I64(_)));
    let same = matches!((f.get(2), f.get(3)), (Some(LoroValue::I64(a)), Some(LoroValue::I64(b)))
        if (*a, *b) == (samples.from, samples.length));
    (was(2) && same).then_some(Repeat {
        from: quarters(0)?.max(0),
        length: quarters(1)?.max(0),
    })
}

/// The lane of a clip read from the song: what's stored in musical time, and
/// for what isn't, its samples at the one tempo the song had before. Learns
/// the tempo of its recording too.
fn lane_of(v: &Fields, c: &mut Clip, points: &[Option<i64>], time: &SongTime) -> Option<Clip> {
    let at = musical(v, "at", c.start);
    let before = match (&time.before, at) {
        (Some(b), _) => b,
        // Its song has gone back to before its first tempo change, but this
        // clip was put on a bar since.
        (None, Some(_)) => &time.map,
        (None, None) => return None,
    };
    let recorded = v.get("recorded").filter(|_| !c.is_midi());
    c.recorded = recorded.and_then(|r| Recorded::from_stored(r, before));
    let samples = c.lane_from_samples(before);
    let mut l = samples.clone();
    if let Some(at) = at {
        l.start = at.max(0);
    }
    l.length = musical(v, "beats", c.length)
        .unwrap_or(samples.length)
        .max(1);
    // From before clips could be stretched: it plays as recorded at the
    // tempo the song has now, so that's what its samples count.
    let unstretched = at.is_some() && !time.recorded && !c.is_midi() && c.recorded.is_none();
    let inside = if unstretched {
        let mut there = c.clone();
        there.start = time.map.grain_sample(l.start).max(0);
        there.length = (time.map.grain_sample(l.end()) - there.start).max(1);
        there.lane_from_samples(&time.map)
    } else {
        samples
    };
    l.offset = musical(v, "offset_beats", c.offset)
        .unwrap_or(inside.offset)
        .max(0);
    l.repeat = musical_repeat(v, c.repeat).unwrap_or(inside.repeat);
    l.fade_in.length = musical(v, "fade_in_beats", c.fade_in.length)
        .unwrap_or(inside.fade_in.length)
        .max(0);
    l.fade_out.length = musical(v, "fade_out_beats", c.fade_out.length)
        .unwrap_or(inside.fade_out.length)
        .max(0);
    l.gain_points = inside.gain_points;
    for (p, grain) in l.gain_points.iter_mut().zip(points) {
        p.at = grain.unwrap_or(p.at);
    }
    l.gain_points.sort_by_key(|p| p.at);
    l.mend();
    if unstretched {
        c.know_tempo(&l, &time.map);
    } else if !c.is_midi() && c.recorded.is_none() {
        c.recorded = Some(Recorded::at(before.clone()));
    }
    Some(l)
}

/// The same clips on their bars in another tempo map.
pub(crate) fn placed_again(
    clips: &std::sync::Arc<[Clip]>,
    time: &SongTime,
) -> std::sync::Arc<[Clip]> {
    if clips.iter().all(|c| c.place.is_none()) {
        return clips.clone();
    }
    let place = |c: &Clip| {
        let mut c = c.clone();
        c.sit(&time.map);
        c
    };
    clips.iter().map(place).collect()
}

/// The song's tempo is about to change for the first time: write down which
/// bar a clip that follows it is on. The rest of its place is worked out
/// from its samples and `before` until it's edited.
pub(crate) fn write_first_place(m: &LoroMap, before: &crate::TempoMap) -> Result<()> {
    if m.get("own_time").is_some() || m.get("at").is_some() {
        return Ok(());
    }
    let Some(ValueOrContainer::Value(LoroValue::I64(start))) = m.get("start") else {
        return Ok(());
    };
    if start >= 0 {
        write_musical(
            &Slots { map: m, new: false },
            "at",
            before.grain_at(start),
            start,
        )?;
    }
    Ok(())
}

/// A clip goes elsewhere as it is: its place, and nothing else.
pub(crate) fn write_start(m: &LoroMap, c: &Clip) -> Result<()> {
    let m = Slots { map: m, new: false };
    match c.place {
        Some(p) => write_musical(&m, "at", p.at, stored(&m, "start", c.start)?),
        None => Ok(m.insert("start", c.start)?),
    }
}

/// Write down what a recording from before clips could be stretched plays
/// at: the song's tempo as it is.
pub(crate) fn write_recorded(m: &LoroMap, time: &SongTime) -> Result<()> {
    match read_clip(m, time) {
        Some(c) if c.recorded.is_some() && c.place.is_some() => write_clip(m, &c),
        _ => Ok(()),
    }
}

fn write_musical(m: &Slots, key: &str, grains: i64, samples: i64) -> Result<()> {
    let v = vec![
        LoroValue::Double(grain_quarters(grains)),
        LoroValue::I64(samples),
    ];
    m.insert(key, LoroValue::List(v.into()))?;
    Ok(())
}

/// Build a clip from its fields; `fallback_id` is asked only when the clip
/// has no stored id (clips written before M2).
fn clip_from_fields(
    v: &Fields,
    time: &SongTime,
    fallback_id: impl FnOnce() -> ClipId,
) -> Option<Clip> {
    // MIDI clips have no file; audio tracks drop file-less clips when read.
    let asset = text(v, "asset").unwrap_or_default().to_string();
    let id = match text(v, "id") {
        Some(s) if !s.is_empty() && s.len() <= 128 => ClipId(s.to_string()),
        _ => fallback_id(),
    };
    let (gain_points, points): (Vec<_>, Vec<_>) = points_from(v).into_iter().unzip();
    let mut c = Clip {
        id,
        asset,
        start: whole(v, "start")?,
        length: whole(v, "length")?,
        offset: whole(v, "offset").unwrap_or(0),
        gain_db: limits::clip_gain_db(num(v, "gain_db").unwrap_or(0.0)),
        fade_in: fade_from(v, "fade_in"),
        fade_out: fade_from(v, "fade_out"),
        gain_points,
        notes: notes::read_notes(v.get("notes")).into(),
        muted: matches!(v.get("muted"), Some(LoroValue::Bool(true))),
        colour: match v.get("colour") {
            Some(LoroValue::I64(k)) if (1..=crate::CLIP_COLOURS.len() as i64).contains(k) => {
                *k as u8
            }
            _ => 0,
        },
        layer: whole(v, "layer").unwrap_or(0).clamp(0, MAX_LAYER),
        stretch: crate::Stretch {
            speed: limits::clip_speed(num(v, "speed").unwrap_or(1.0)),
            transpose: limits::clip_transpose(num(v, "transpose").unwrap_or(0.0)),
        },
        repeat: crate::Repeat {
            from: whole(v, "repeat_from").unwrap_or(0),
            length: whole(v, "repeat_length").unwrap_or(0),
        },
        place: None,
        shape: None,
        recorded: None,
        own_time: num(v, "own_time").map(limits::tempo),
        from_take: text(v, "from_take").and_then(TakeId::stored),
        patches: crate::Patches::read(v),
    };
    // A loop that makes no sense (a damaged song): the clip plays once.
    if !c.loop_ok() {
        c.repeat = crate::Repeat::default();
    }
    if c.length <= 0 || c.start < 0 || c.offset < 0 || c.start.checked_add(c.length).is_none() {
        return None;
    }
    if c.own_time.is_none() {
        if let Some(lane) = lane_of(v, &mut c, &points, time) {
            c.set_lane(&lane, &time.map);
        }
    } else if !c.is_midi() {
        let stored = v.get("recorded");
        c.recorded = stored.and_then(|r| Recorded::from_stored(r, &time.map));
    }
    Some(c)
}

/// A track's clips, read in one call. Only clips without a stored id (from
/// before M2) need their container looked up for one.
pub(crate) fn read_clips(list: &LoroList, time: &SongTime) -> Vec<Clip> {
    let LoroValue::List(items) = list.get_deep_value() else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            LoroValue::Map(v) => clip_from_fields(v, time, || match list.get(i) {
                Some(ValueOrContainer::Container(loro::Container::Map(m))) => container_clip_id(&m),
                _ => ClipId(format!("clip-{i}")),
            }),
            _ => None,
        })
        .collect()
}

pub(crate) fn check(c: &Clip) -> Result<()> {
    if c.length <= 0
        || c.start < 0
        || c.offset < 0
        || !c.gain_db.is_finite()
        || c.start.checked_add(c.length).is_none()
    {
        return Err(ModelError::Invalid(format!("not a valid clip: {c:?}")));
    }
    // A clip on its bars is checked there: its samples only follow.
    let musical = c.place.is_some();
    if !musical && !c.loop_ok() {
        return Err(ModelError::Invalid(
            "that isn't a loop a clip can play".into(),
        ));
    }
    if c.stretch != crate::Stretch::new(c.stretch.speed, c.stretch.transpose) {
        return Err(ModelError::Invalid(format!(
            "a clip plays {} to {} times as fast, up to {} semitones up or down",
            limits::CLIP_SPEED_MIN,
            limits::CLIP_SPEED_MAX,
            limits::CLIP_TRANSPOSE_MAX
        )));
    }
    if c.fade_in.length < 0 || c.fade_out.length < 0 {
        return Err(ModelError::Invalid("a fade can't be negative".into()));
    }
    if c.gain_points.len() > MAX_GAIN_POINTS
        || c.gain_points
            .iter()
            .any(|p| !(-FURTHEST..=FURTHEST).contains(&p.at) || !p.db.is_finite())
    {
        return Err(ModelError::Invalid(
            "gain points need a place near the clip and finite levels".into(),
        ));
    }
    if c.notes.len() > MAX_NOTES_PER_CLIP {
        return Err(ModelError::Invalid(format!(
            "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
        )));
    }
    Ok(())
}

/// Which of a clip's samples its musical place stands for, as stored in `m`:
/// left as they are, so whoever changed them last without knowing of the
/// place can be told apart. A clip new to the song stores what it has now.
fn stored(m: &Slots, key: &str, now: i64) -> Result<i64> {
    match m.get(key) {
        Some(ValueOrContainer::Value(LoroValue::I64(s))) => Ok(s),
        _ => {
            m.insert(key, now)?;
            Ok(now)
        }
    }
}

/// Where the clip is and what of its source it plays.
fn write_geometry(m: &Slots, c: &Clip) -> Result<()> {
    let Some(p) = c.place else {
        m.insert("start", c.start)?;
        m.insert("length", c.length)?;
        m.insert("offset", c.offset)?;
        for key in ["at", "beats", "offset_beats", "repeat_beats"] {
            take_out(m, key)?;
        }
        return write_repeat(m, c);
    };
    write_musical(m, "at", p.at, stored(m, "start", c.start)?)?;
    write_musical(m, "beats", p.length, stored(m, "length", c.length)?)?;
    write_musical(m, "offset_beats", p.offset, stored(m, "offset", c.offset)?)?;
    let had = |key: &str| match m.get(key) {
        Some(ValueOrContainer::Value(LoroValue::I64(s))) => s,
        _ => 0,
    };
    let was = (had("repeat_from"), had("repeat_length"));
    if p.repeat.length > 0 || was.1 != 0 || m.get("repeat_beats").is_some() {
        let v = vec![
            LoroValue::Double(grain_quarters(p.repeat.from)),
            LoroValue::Double(grain_quarters(p.repeat.length)),
            LoroValue::I64(was.0),
            LoroValue::I64(was.1),
        ];
        m.insert("repeat_beats", LoroValue::List(v.into()))?;
    }
    Ok(())
}

fn write_repeat(m: &Slots, c: &Clip) -> Result<()> {
    if c.is_looped() {
        m.insert("repeat_from", c.repeat.from)?;
        m.insert("repeat_length", c.repeat.length)?;
    } else if m.get("repeat_length").is_some() {
        m.delete("repeat_from")?;
        m.delete("repeat_length")?;
    }
    Ok(())
}

/// A clip's map while it's written: one just made has nothing in it to look
/// up, which is most of the work.
struct Slots<'a> {
    map: &'a LoroMap,
    new: bool,
}

impl Slots<'_> {
    fn get(&self, key: &str) -> Option<ValueOrContainer> {
        (!self.new).then(|| self.map.get(key)).flatten()
    }

    fn insert(&self, key: &str, v: impl Into<LoroValue>) -> loro::LoroResult<()> {
        self.map.insert(key, v)
    }

    fn delete(&self, key: &str) -> loro::LoroResult<()> {
        self.map.delete(key)
    }
}

/// Write every field of `c` into `map` (the id is written once, on creation).
pub(crate) fn write_clip(map: &LoroMap, c: &Clip) -> Result<()> {
    write_fields(&Slots { map, new: false }, c)
}

/// The same into the map of a clip that's only just been made.
pub(crate) fn write_new_clip(map: &LoroMap, c: &Clip) -> Result<()> {
    write_fields(&Slots { map, new: true }, c)
}

/// What's left of a clip after a cut: most often only its length changes.
pub(crate) fn write_cut(map: &LoroMap, was: &Clip, c: &Clip) -> Result<()> {
    let shorter = Clip {
        length: c.length,
        ..was.clone()
    };
    if c.place.is_none() && *c == shorter {
        return Ok(map.insert("length", c.length)?);
    }
    write_clip(map, c)
}

fn write_fields(m: &Slots, c: &Clip) -> Result<()> {
    m.insert("asset", c.asset.as_str())?;
    write_geometry(m, c)?;
    m.insert("gain_db", limits::clip_gain_db(c.gain_db))?;
    let (fade_in, fade_out) = c.shape.as_ref().map_or((0, 0), |s| s.fades());
    let grains = |g: i64| c.place.map(|_| g);
    write_fade(m, "fade_in", c.fade_in, grains(fade_in))?;
    write_fade(m, "fade_out", c.fade_out, grains(fade_out))?;
    write_points(m, c)?;
    match &c.recorded {
        Some(r) => m.insert("recorded", r.stored())?,
        None => take_out(m, "recorded")?,
    }
    if c.muted {
        m.insert("muted", true)?;
    } else if m.get("muted").is_some() {
        m.delete("muted")?;
    }
    if c.colour > 0 && usize::from(c.colour) <= crate::CLIP_COLOURS.len() {
        m.insert("colour", i64::from(c.colour))?;
    } else if m.get("colour").is_some() {
        m.delete("colour")?;
    }
    if c.layer > 0 {
        m.insert("layer", c.layer.min(MAX_LAYER))?;
    } else if m.get("layer").is_some() {
        m.delete("layer")?;
    }
    if c.stretch.speed != 1.0 {
        m.insert("speed", limits::clip_speed(c.stretch.speed))?;
    } else if m.get("speed").is_some() {
        m.delete("speed")?;
    }
    if c.stretch.transpose != 0 {
        m.insert("transpose", i64::from(c.stretch.transpose))?;
    } else if m.get("transpose").is_some() {
        m.delete("transpose")?;
    }
    match c.own_time {
        Some(bpm) => m.insert("own_time", limits::tempo(bpm))?,
        None if m.get("own_time").is_some() => m.delete("own_time")?,
        None => {}
    }
    match &c.from_take {
        Some(t) => m.insert("from_take", t.0.as_str())?,
        None => take_out(m, "from_take")?,
    }
    c.patches.write(m.map, m.new)
}

/// Layers stay well inside i64 even after a lifetime of moves.
const MAX_LAYER: i64 = 1 << 52;

impl Project {
    /// The next layer on a track: where a clip placed or moved there goes.
    /// A counter kept with the track, so placing a clip doesn't read the
    /// others (two people placing at once may share one; the later start
    /// then wins).
    pub(crate) fn next_layer(&self, track: NodeId) -> Result<i64> {
        let m = self.meta(track)?;
        let top = match m.get("clip_layer") {
            Some(ValueOrContainer::Value(LoroValue::I64(v))) => v.clamp(0, MAX_LAYER),
            _ => 0,
        };
        let next = top.saturating_add(1).min(MAX_LAYER);
        m.insert("clip_layer", next)?;
        Ok(next)
    }
}

fn take_out(m: &Slots, key: &str) -> Result<()> {
    if m.get(key).is_some() {
        m.delete(key)?;
    }
    Ok(())
}

/// A fade; `grains` is its length in a clip that follows the song.
fn write_fade(m: &Slots, which: &str, f: Fade, grains: Option<i64>) -> Result<()> {
    let (length, beats) = (format!("{which}_len"), format!("{which}_beats"));
    m.insert(&format!("{which}_shape"), f.shape.as_str())?;
    let part = format!("{which}_part");
    match f.part.and_then(some_part) {
        Some(p) => m.insert(&part, p.map(LoroValue::Double).to_vec())?,
        None => take_out(m, &part)?,
    }
    match grains {
        Some(g) => {
            let was = stored(m, &length, f.length.max(0))?;
            if g == 0 && was == 0 {
                return take_out(m, &beats);
            }
            write_musical(m, &beats, g, was)
        }
        None => {
            m.insert(&length, f.length.max(0))?;
            take_out(m, &beats)
        }
    }
}

fn write_points(m: &Slots, c: &Clip) -> Result<()> {
    if c.gain_points.is_empty() {
        return take_out(m, "gain_points");
    }
    let grains = c.shape.as_ref().filter(|_| c.place.is_some());
    let grains = grains.map_or(&[][..], |s| s.points());
    let list: Vec<LoroValue> = c
        .gain_points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mut v = vec![
                LoroValue::I64(p.at),
                LoroValue::Double(limits::clip_gain_db(p.db)),
            ];
            v.extend(
                grains
                    .get(i)
                    .map(|g| LoroValue::Double(grain_quarters(g.at))),
            );
            LoroValue::List(v.into())
        })
        .collect();
    m.insert("gain_points", LoroValue::List(list.into()))?;
    Ok(())
}

fn gone(id: &ClipId) -> ModelError {
    ModelError::Invalid(format!("there's no clip {id}"))
}

/// Where a clip is: its track, the track's clip list, its index and its map.
struct Found {
    track: NodeId,
    list: LoroList,
    index: usize,
    map: LoroMap,
}

impl Project {
    pub(crate) fn clip_list(&self, track: NodeId, create: bool) -> Result<LoroList> {
        let k = self.kind(track)?;
        if !k.holds_clips() {
            return Err(ModelError::NotATrack(track, k));
        }
        let m = self.meta(track)?;
        Ok(match m.get("clips") {
            Some(ValueOrContainer::Container(loro::Container::List(l))) => l,
            _ if create => m.insert_container("clips", LoroList::new())?,
            _ => LoroList::new(),
        })
    }

    /// Every clip on every track: its list, its place there and its map.
    fn clip_maps(&self) -> Vec<(LoroList, usize, LoroMap)> {
        let tree = self.tree();
        let mut out = Vec::new();
        for tid in tree.nodes() {
            if tree.is_node_deleted(&tid).unwrap_or(true) {
                continue;
            }
            let Ok(meta) = tree.get_meta(tid) else {
                continue;
            };
            let Some(ValueOrContainer::Container(loro::Container::List(list))) = meta.get("clips")
            else {
                continue;
            };
            for index in 0..list.len() {
                if let Some(ValueOrContainer::Container(loro::Container::Map(map))) =
                    list.get(index)
                {
                    out.push((list.clone(), index, map));
                }
            }
        }
        out
    }

    fn find_clip(&self, id: &ClipId) -> Result<Found> {
        let tree = self.tree();
        for tid in tree.nodes() {
            if tree.is_node_deleted(&tid).unwrap_or(true) {
                continue;
            }
            let Ok(meta) = tree.get_meta(tid) else {
                continue;
            };
            let Some(ValueOrContainer::Container(loro::Container::List(list))) = meta.get("clips")
            else {
                continue;
            };
            for index in 0..list.len() {
                if let Some(ValueOrContainer::Container(loro::Container::Map(map))) =
                    list.get(index)
                {
                    if clip_id_of(&map) == *id {
                        return Ok(Found {
                            track: tid.into(),
                            list,
                            index,
                            map,
                        });
                    }
                }
            }
        }
        Err(gone(id))
    }

    /// Put a clip on a track. Returns its id.
    pub fn add_clip(&mut self, track: NodeId, clip: &Clip) -> Result<ClipId> {
        check(clip)?;
        let kind = self.kind(track)?;
        if kind == NodeKind::AudioTrack && clip.asset.is_empty() {
            return Err(ModelError::Invalid("an audio clip needs a file".into()));
        }
        if kind != NodeKind::InstrumentTrack && !clip.notes.is_empty() {
            return Err(ModelError::Invalid(
                "notes go in MIDI clips on instrument tracks".into(),
            ));
        }
        let notes = notes::with_ids(self, &clip.notes);
        let list = self.clip_list(track, true)?;
        let mut clip = clip.clone();
        let time = self.song_time();
        clip.settle_in(&time.map, time.before.is_some());
        clip.layer = self.next_layer(track)?;
        let m = list.push_container(LoroMap::new())?;
        let id = container_clip_id(&m);
        m.insert("id", id.0.as_str())?;
        write_new_clip(&m, &clip)?;
        notes::write_all_notes(&m, &notes)?;
        self.doc.commit();
        Ok(id)
    }

    /// A clip's track and its map, for the notes in it.
    pub(crate) fn clip_map(&self, id: &ClipId) -> Result<(NodeId, LoroMap)> {
        let f = self.find_clip(id)?;
        Ok((f.track, f.map))
    }

    /// A clip and the track it's on.
    pub fn clip(&self, id: &ClipId) -> Result<(NodeId, Clip)> {
        let f = self.find_clip(id)?;
        let c = read_clip(&f.map, &self.song_time())
            .ok_or_else(|| ModelError::Invalid(format!("clip {id} is damaged")))?;
        Ok((f.track, c))
    }

    /// Change a clip and write it back in place: one undo step, or none at
    /// all if it's as it was.
    fn update_clip(
        &mut self,
        id: &ClipId,
        change: impl FnOnce(&mut Clip, &crate::TempoMap) -> Result<()>,
    ) -> Result<Clip> {
        let time = self.song_time();
        let f = self.find_clip(id)?;
        let was = read_clip(&f.map, &time)
            .ok_or_else(|| ModelError::Invalid(format!("clip {id} is damaged")))?;
        let mut c = was.clone();
        change(&mut c, &time.map)?;
        c.keep_shape(&time.map);
        check(&c)?;
        if c == was {
            return Ok(c);
        }
        write_clip(&f.map, &c)?;
        self.doc.commit();
        Ok(c)
    }

    /// Write a clip back as it has been changed, where it is.
    pub(crate) fn replace_clip(&mut self, c: &Clip) -> Result<()> {
        let c = c.clone();
        self.update_clip(&c.id.clone(), |was, _| {
            *was = c;
            Ok(())
        })
        .map(|_| ())
    }

    /// Move a clip to `start`, and onto `to_track` if given. The clip keeps its id.
    pub fn move_clip(&mut self, id: &ClipId, start: i64, to_track: Option<NodeId>) -> Result<()> {
        if start < 0 {
            return Err(ModelError::Invalid(
                "a clip can't start before the song does".into(),
            ));
        }
        let f = self.find_clip(id)?;
        match to_track {
            Some(t) if t != f.track => {
                // Audio clips stay on audio tracks, MIDI on instrument tracks.
                let (from, into) = (self.kind(f.track)?, self.kind(t)?);
                if into.holds_clips() && from != into {
                    let (clip, track) = if from == NodeKind::AudioTrack {
                        ("an audio clip", "an instrument (MIDI) track")
                    } else {
                        ("a MIDI clip", "an audio track")
                    };
                    return Err(ModelError::Invalid(format!("{clip} can't go on {track}")));
                }
                let time = self.song_time();
                let mut c = read_clip(&f.map, &time)
                    .ok_or_else(|| ModelError::Invalid(format!("clip {id} is damaged")))?;
                c.move_to(start, &time.map);
                check(&c)?;
                let dest = self.clip_list(t, true)?;
                c.layer = self.next_layer(t)?;
                let m = dest.push_container(LoroMap::new())?;
                m.insert("id", id.0.as_str())?;
                write_clip(&m, &c)?;
                notes::write_all_notes(&m, &c.notes)?;
                f.list.delete(f.index, 1)?;
                self.doc.commit();
                Ok(())
            }
            _ => {
                let top = self.next_layer(f.track)?;
                self.update_clip(id, |c, map| {
                    c.move_to(start, map);
                    c.layer = top;
                    Ok(())
                })
                .map(|_| ())
            }
        }
    }

    /// Trim one edge to `at` (a song position). Trimming the start keeps the
    /// audio where it was in time: the source offset moves with it.
    pub fn trim_clip(&mut self, id: &ClipId, edge: Edge, at: i64) -> Result<()> {
        self.update_clip(id, |c, map| {
            c.trim_at(edge, at, map)
                .map_err(|why| ModelError::Invalid(why.into()))
        })
        .map(|_| ())
    }

    /// Repeat a clip up to `end` (a song position), or, dragged back to its
    /// first pass, stop it repeating (§2m).
    pub fn loop_clip(&mut self, id: &ClipId, end: i64) -> Result<()> {
        self.update_clip(id, |c, map| {
            c.loop_at(end, map)
                .map_err(|why| ModelError::Invalid(why.into()))
        })
        .map(|_| ())
    }

    /// Pull an audio clip's edge to `at` and stretch its sound to fit.
    /// Gives how many times as long it is now.
    pub fn stretch_clip(&mut self, id: &ClipId, edge: Edge, at: i64) -> Result<f64> {
        let mut times = 1.0;
        self.update_clip(id, |c, map| {
            times = c.stretch_at(edge, at, map).map_err(ModelError::Invalid)?;
            Ok(())
        })?;
        Ok(times)
    }

    /// Split a clip at `at` (a song position strictly inside it). The left
    /// part keeps the id and the fade-in; the right part gets a new id and
    /// the fade-out. Returns the right part's id.
    pub fn split_clip(&mut self, id: &ClipId, at: i64) -> Result<ClipId> {
        let mut made = self.split_clips(&[(id.clone(), at)])?;
        made.pop().ok_or_else(|| gone(id))
    }

    /// Split many clips, each at any number of places: one undo step, and one
    /// look through the song however many there are. If any of them can't be,
    /// none is. The right parts' ids, in the order the places were given.
    pub fn split_clips(&mut self, cuts: &[(ClipId, i64)]) -> Result<Vec<ClipId>> {
        if cuts.len() > AT_ONCE {
            return Err(ModelError::Invalid(format!(
                "at most {AT_ONCE} cuts at once"
            )));
        }
        let time = self.song_time();
        let mut places: HashMap<&ClipId, Vec<usize>> = HashMap::new();
        for (k, (id, _)) in cuts.iter().enumerate() {
            places.entry(id).or_default().push(k);
        }
        // What goes where, before anything is written.
        let mut plan = Vec::new();
        for (list, index, map) in self.clip_maps() {
            let Some(mut here) = places.remove(&clip_id_of(&map)) else {
                continue;
            };
            let mut left = read_clip(&map, &time).ok_or_else(|| {
                ModelError::Invalid(format!("clip {} is damaged", cuts[here[0]].0))
            })?;
            let was = left.clone();
            here.sort_by_key(|k| cuts[*k].1);
            here.dedup_by_key(|k| cuts[*k].1);
            let mut parts = Vec::new();
            // From the end, so what's left keeps its place.
            for k in here.into_iter().rev() {
                let at = cuts[k].1;
                if at <= left.start || at >= left.end() {
                    return Err(ModelError::Invalid(
                        "split inside the clip, not at or past its edges".into(),
                    ));
                }
                let (l, right) = left.split_at(at, &time.map);
                parts.push((k, right));
                left = l;
            }
            plan.push((list, index, map, was, left, parts));
        }
        if let Some(id) = places.keys().next() {
            return Err(gone(id));
        }
        let mut made: Vec<Option<ClipId>> = vec![None; cuts.len()];
        self.together(|_| {
            // The last in a list first: the others stay where they are.
            for (list, index, map, was, left, parts) in plan.iter().rev() {
                write_cut(map, was, left)?;
                for (k, right) in parts {
                    let m = list.insert_container(index + 1, LoroMap::new())?;
                    let id = container_clip_id(&m);
                    m.insert("id", id.0.as_str())?;
                    write_new_clip(&m, right)?;
                    notes::write_all_notes(&m, &right.notes)?;
                    made[*k] = Some(id);
                }
            }
            Ok(())
        })?;
        Ok(made.into_iter().flatten().collect())
    }

    /// Change several clips and write them back: one undo step, and unknown
    /// ids are refused before anything changes.
    pub(crate) fn change_clips(
        &mut self,
        ids: &[ClipId],
        change: impl Fn(&mut Clip),
    ) -> Result<()> {
        if ids.len() > AT_ONCE {
            return Err(ModelError::Invalid(format!(
                "at most {AT_ONCE} clips at once"
            )));
        }
        for id in ids {
            self.find_clip(id)?;
        }
        self.together(|p| {
            for id in ids {
                p.update_clip(id, |c, _| {
                    change(c);
                    Ok(())
                })?;
            }
            Ok(())
        })
    }

    /// Every clip in the song, as its map: those of takes too.
    pub(crate) fn each_clip(&self, mut f: impl FnMut(&LoroMap) -> Result<()>) -> Result<()> {
        let tree = self.tree();
        for tid in tree.nodes() {
            // A deleted track's clips can't be written to. If the track
            // comes back, they're placed by the tempo they were made in.
            if tree.is_node_deleted(&tid).unwrap_or(true) {
                continue;
            }
            let Ok(meta) = tree.get_meta(tid) else {
                continue;
            };
            let takes = crate::takes::take_maps(&meta).into_iter().map(|(_, m)| m);
            for holder in std::iter::once(meta).chain(takes) {
                let Some(ValueOrContainer::Container(loro::Container::List(list))) =
                    holder.get("clips")
                else {
                    continue;
                };
                for i in 0..list.len() {
                    if let Some(ValueOrContainer::Container(loro::Container::Map(m))) = list.get(i)
                    {
                        f(&m)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn delete_clip(&mut self, id: &ClipId) -> Result<()> {
        let f = self.find_clip(id)?;
        f.list.delete(f.index, 1)?;
        self.doc.commit();
        Ok(())
    }

    /// Delete many clips, in one look through the song.
    pub(crate) fn delete_clips(&mut self, ids: &[ClipId]) -> Result<()> {
        let ids: std::collections::HashSet<&ClipId> = ids.iter().collect();
        let mut hit = self.clip_maps();
        hit.retain(|(_, _, m)| ids.contains(&clip_id_of(m)));
        if hit.len() < ids.len() {
            return Err(ModelError::Invalid("a clip is gone".into()));
        }
        // The last in a list first: the others stay where they are.
        for (list, index, _) in hit.iter().rev() {
            list.delete(*index, 1)?;
        }
        Ok(())
    }

    /// Put a clip over or under others where they overlap.
    pub(crate) fn put_on_layer(&mut self, id: &ClipId, layer: i64) -> Result<()> {
        let f = self.find_clip(id)?;
        f.map.insert("layer", layer.clamp(0, MAX_LAYER))?;
        Ok(())
    }

    /// Set the fade at one end. Lengths are kept within the clip.
    pub fn set_fade(
        &mut self,
        id: &ClipId,
        edge: Edge,
        length: i64,
        shape: FadeShape,
    ) -> Result<()> {
        if length < 0 {
            return Err(ModelError::Invalid("a fade can't be negative".into()));
        }
        self.update_clip(id, |c, _| {
            let fade = Fade::new(length.min(c.length), shape);
            match edge {
                Edge::Start => c.fade_in = fade,
                Edge::End => c.fade_out = fade,
            }
            Ok(())
        })
        .map(|_| ())
    }

    pub fn set_clip_gain(&mut self, id: &ClipId, db: f64) -> Result<()> {
        if !db.is_finite() {
            return Err(ModelError::Invalid(format!(
                "clip gain {db} is not a number"
            )));
        }
        self.update_clip(id, |c, _| {
            c.gain_db = limits::clip_gain_db(db);
            Ok(())
        })
        .map(|_| ())
    }

    /// Mute or unmute clips (§2m): one undo step for them all. Unknown ids
    /// are refused before anything changes.
    pub fn set_clips_muted(&mut self, ids: &[ClipId], muted: bool) -> Result<()> {
        self.set_clips_flag(ids, "muted", muted.then_some(LoroValue::Bool(true)))
    }

    /// Colour clips: 0 follows the track, 1–6 a band colour. One undo step.
    pub fn set_clips_colour(&mut self, ids: &[ClipId], colour: u8) -> Result<()> {
        if usize::from(colour) > crate::CLIP_COLOURS.len() {
            return Err(ModelError::Invalid(format!(
                "clip colours are 0 to {}",
                crate::CLIP_COLOURS.len()
            )));
        }
        self.set_clips_flag(
            ids,
            "colour",
            (colour > 0).then_some(LoroValue::I64(i64::from(colour))),
        )
    }

    /// Set (or clear, with `None`) one field on several clips, refusing
    /// unknown ids before anything changes. One undo step.
    fn set_clips_flag(
        &mut self,
        ids: &[ClipId],
        key: &str,
        value: Option<LoroValue>,
    ) -> Result<()> {
        if ids.len() > AT_ONCE {
            return Err(ModelError::Invalid(format!(
                "at most {AT_ONCE} clips at once"
            )));
        }
        for id in ids {
            self.find_clip(id)?;
        }
        for id in ids {
            let (_, m) = self.clip_map(id)?;
            match &value {
                Some(v) => {
                    m.insert(key, v.clone())?;
                }
                None if m.get(key).is_some() => m.delete(key)?,
                None => {}
            }
        }
        self.doc.commit();
        Ok(())
    }

    /// Replace a clip's gain line. Points are sorted, one per position, and
    /// those far outside the clip dropped (see [`shift_points`]).
    pub fn set_gain_points(&mut self, id: &ClipId, points: &[GainPoint]) -> Result<()> {
        if points.len() > MAX_GAIN_POINTS {
            return Err(ModelError::Invalid(format!(
                "at most {MAX_GAIN_POINTS} gain points per clip"
            )));
        }
        let far = |p: &GainPoint| !(-FURTHEST..=FURTHEST).contains(&p.at);
        if points.iter().any(|p| !p.db.is_finite() || far(p)) {
            return Err(ModelError::Invalid(
                "gain points need a place near the clip and a level".into(),
            ));
        }
        self.update_clip(id, |c, _| {
            let mut pts: Vec<GainPoint> = points
                .iter()
                .map(|p| GainPoint {
                    at: p.at,
                    db: limits::clip_gain_db(p.db),
                })
                .collect();
            pts.sort_by_key(|p| p.at);
            dedup(&mut pts);
            shift_points(&mut pts, 0, c.length);
            c.gain_points = pts;
            Ok(())
        })
        .map(|_| ())
    }
}

impl Clip {
    /// Its two parts either side of `at`, at every sample as loud as it was:
    /// the left keeps the fade-in, the right the fade-out, a fade the cut
    /// goes through is in both, and so is the gain line around it.
    pub(crate) fn cut_in_two(&self, at: i64) -> (Clip, Clip) {
        let cut = at - self.start;
        let rest = self.length - cut;
        let (fi, fo) = self.fade_lengths();
        let mut left = self.clone();
        left.length = cut;
        let mut right = self.clone();
        right.start = at;
        right.offset = self.source_at(cut);
        right.length = rest;
        left.settle();
        right.settle();
        let (into, whole) = (cut as f64 / fi.max(1) as f64, Fade::default());
        (left.fade_in, right.fade_in) = if cut < fi {
            let part = |n, a, b| self.fade_in.cut(n, a, b);
            (part(cut, 0.0, into), part(fi - cut, into, 1.0))
        } else {
            (self.fade_in, whole)
        };
        // A fade-out counts from the clip's end.
        let into = rest as f64 / fo.max(1) as f64;
        (left.fade_out, right.fade_out) = if rest < fo {
            let part = |n, a, b| self.fade_out.cut(n, a, b);
            (part(fo - rest, into, 1.0), part(rest, 0.0, into))
        } else {
            (whole, self.fade_out)
        };
        // As long as they were played.
        if cut >= fi {
            left.fade_in.length = fi;
        }
        if rest >= fo {
            right.fade_out.length = fo;
        }
        shift_points(&mut left.gain_points, 0, left.length);
        shift_points(&mut right.gain_points, -cut, right.length);
        (left, right)
    }
}

/// The furthest a gain line's point is from its clip's start, in samples.
const FURTHEST: i64 = 1 << 48;
/// How many points of a gain line are kept beyond each end of its clip: the
/// two its curve needs to go on as it was where the clip was cut.
const BEYOND: usize = 2;

/// Move points by `delta`, and drop those beyond 0..=length but for the
/// nearest two each way.
pub(crate) fn shift_points(pts: &mut Vec<GainPoint>, delta: i64, length: i64) {
    for p in pts.iter_mut() {
        p.at = p.at.saturating_add(delta);
    }
    let before = pts.partition_point(|p| p.at < 0);
    let after = pts.partition_point(|p| p.at <= length);
    pts.truncate(after + BEYOND);
    pts.drain(..before.saturating_sub(BEYOND));
}

fn dedup(pts: &mut Vec<GainPoint>) {
    pts.sort_by_key(|p| p.at);
    pts.dedup_by_key(|p| p.at);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{crossfades, layout, Crossfade};

    #[test]
    fn clips_move_only_between_tracks_of_their_kind() {
        let mut p = Project::new(Some(1)).unwrap();
        let a = p.add_node(None, NodeKind::AudioTrack, "A").unwrap();
        let b = p.add_node(None, NodeKind::AudioTrack, "B").unwrap();
        let m = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let s = p.add_node(None, NodeKind::SummingStack, "Bus").unwrap();
        let clip = Clip {
            asset: "take.wav".into(),
            start: 0,
            length: 100,
            ..Default::default()
        };
        let id = p.add_clip(a, &clip).unwrap();
        p.move_clip(&id, 10, Some(b)).unwrap();
        let err = p.move_clip(&id, 10, Some(m)).unwrap_err().to_string();
        assert!(err.contains("audio clip"), "{err}");
        assert!(
            p.move_clip(&id, 10, Some(s)).is_err(),
            "stacks hold no clips"
        );
        assert_eq!(
            p.clip(&id).unwrap().0,
            b,
            "a refused move leaves the clip where it was"
        );
        let midi = p.add_clip(m, &clip).unwrap();
        let err = p.move_clip(&midi, 0, Some(a)).unwrap_err().to_string();
        assert!(err.contains("MIDI clip"), "{err}");
    }
    use crate::NodeKind;

    fn song_with_clip() -> (Project, NodeId, ClipId) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let id = p
            .add_clip(
                t,
                &Clip {
                    asset: "a".into(),
                    start: 1000,
                    length: 10_000,
                    offset: 500,
                    ..Default::default()
                },
            )
            .unwrap();
        (p, t, id)
    }

    fn only_clip(p: &Project) -> Clip {
        let all: Vec<Clip> = p
            .snapshot()
            .roots
            .iter()
            .flat_map(|n| n.clips.to_vec())
            .collect();
        assert_eq!(all.len(), 1);
        all[0].clone()
    }

    #[test]
    fn ids_are_stable_and_unique() {
        let (mut p, t, a) = song_with_clip();
        let b = p
            .add_clip(
                t,
                &Clip {
                    asset: "b".into(),
                    start: 0,
                    length: 10,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_ne!(a, b);
        let snap = p.snapshot();
        let ids: Vec<_> = snap.roots[0].clips.iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids, vec![a.clone(), b]);
        // Reloading keeps them.
        let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(q.clip(&a).unwrap().1.start, 1000);
    }

    #[test]
    fn clips_from_before_ids_get_a_stable_one() {
        let (mut p, t, _) = song_with_clip();
        // Write a clip the way M1 did: no id field.
        let list = p.clip_list(t, true).unwrap();
        let m = list.push_container(LoroMap::new()).unwrap();
        m.insert("asset", "old").unwrap();
        m.insert("start", 50_000i64).unwrap();
        m.insert("length", 100i64).unwrap();
        p.doc.commit();
        let old = p.snapshot().roots[0]
            .clips
            .iter()
            .find(|c| c.asset == "old")
            .unwrap()
            .id
            .clone();
        assert_eq!(old, container_clip_id(&m));
        let again = Project::load(&p.save().unwrap(), Some(3)).unwrap();
        assert!(again.clip(&old).is_ok(), "the id survives a reload");
        p.move_clip(&old, 60_000, None).unwrap();
        assert_eq!(p.clip(&old).unwrap().1.start, 60_000, "and edits find it");
    }

    #[test]
    fn trim_start_keeps_the_audio_in_place() {
        let (mut p, _, id) = song_with_clip();
        p.trim_clip(&id, Edge::Start, 3000).unwrap();
        let c = only_clip(&p);
        assert_eq!((c.start, c.length, c.offset), (3000, 8000, 2500));
        // Trimming back out, as far as the audio goes.
        p.trim_clip(&id, Edge::Start, 500).unwrap();
        assert_eq!(only_clip(&p).offset, 0);
        assert!(
            p.trim_clip(&id, Edge::Start, 499).is_err(),
            "no audio before the source's start"
        );
        assert!(
            p.trim_clip(&id, Edge::Start, 11_000).is_err(),
            "can't trim the clip away"
        );
        p.trim_clip(&id, Edge::End, 6000).unwrap();
        assert_eq!(only_clip(&p).end(), 6000);
        assert!(p.trim_clip(&id, Edge::End, 500).is_err());
    }

    #[test]
    fn split_keeps_both_halves_and_the_fades_at_their_ends() {
        let (mut p, _, id) = song_with_clip();
        p.set_fade(&id, Edge::Start, 100, FadeShape::Linear)
            .unwrap();
        p.set_fade(&id, Edge::End, 200, FadeShape::SCurve).unwrap();
        let right = p.split_clip(&id, 4000).unwrap();
        let (_, l) = p.clip(&id).unwrap();
        let (_, r) = p.clip(&right).unwrap();
        assert_eq!((l.start, l.length, l.offset), (1000, 3000, 500));
        assert_eq!((r.start, r.length, r.offset), (4000, 7000, 3500));
        assert_eq!((l.fade_in.length, l.fade_out.length), (100, 0));
        assert_eq!((r.fade_in.length, r.fade_out.length), (0, 200));
        assert!(
            p.split_clip(&id, 1000).is_err() && p.split_clip(&id, 4000).is_err(),
            "edges aren't inside"
        );
        // One undo puts it back together.
        assert!(p.undo().unwrap());
        let c = only_clip(&p);
        assert_eq!((c.id, c.length), (id, 10_000));
    }

    #[test]
    fn moving_to_another_track_keeps_the_id() {
        let (mut p, _, id) = song_with_clip();
        let other = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        p.move_clip(&id, 5000, Some(other)).unwrap();
        let (track, c) = p.clip(&id).unwrap();
        assert_eq!((track, c.start), (other, 5000));
        assert!(p.move_clip(&id, -1, None).is_err());
        let stack = p.add_node(None, NodeKind::SummingStack, "Bus").unwrap();
        assert!(
            p.move_clip(&id, 0, Some(stack)).is_err(),
            "stacks hold no clips"
        );
        assert_eq!(
            p.clip(&id).unwrap().0,
            other,
            "a refused move changes nothing"
        );
    }

    #[test]
    fn hostile_values_are_refused_or_kept_in_range() {
        let (mut p, _, id) = song_with_clip();
        assert!(p.set_fade(&id, Edge::Start, -5, FadeShape::Linear).is_err());
        p.set_fade(&id, Edge::Start, i64::MAX, FadeShape::Linear)
            .unwrap();
        assert_eq!(
            only_clip(&p).fade_in.length,
            10_000,
            "a fade is never longer than its clip"
        );
        assert!(p.set_clip_gain(&id, f64::NAN).is_err());
        p.set_clip_gain(&id, 1e9).unwrap();
        assert_eq!(only_clip(&p).gain_db, limits::CLIP_GAIN_MAX_DB);
        assert!(p
            .set_gain_points(
                &id,
                &[GainPoint {
                    at: i64::MIN,
                    db: 0.0
                }]
            )
            .is_err());
        assert!(p
            .set_gain_points(
                &id,
                &[GainPoint {
                    at: 1,
                    db: f64::INFINITY
                }]
            )
            .is_err());
        assert!(p.delete_clip(&ClipId("nope".into())).is_err());
        assert!(p
            .add_clip(
                p.snapshot().roots[0].id,
                &Clip {
                    asset: "x".into(),
                    start: i64::MAX,
                    length: 10,
                    ..Default::default()
                }
            )
            .is_err());
    }

    #[test]
    fn the_gain_line_is_smooth_and_never_overshoots() {
        let (mut p, _, id) = song_with_clip();
        let pts = [
            GainPoint { at: 0, db: 0.0 },
            GainPoint {
                at: 2000,
                db: -12.0,
            },
            GainPoint { at: 4000, db: 6.0 },
            GainPoint { at: 9000, db: 0.0 },
        ];
        p.set_gain_points(&id, &pts).unwrap();
        let c = only_clip(&p);
        for pt in &pts {
            assert!(
                (c.line_db_at(pt.at) - pt.db).abs() < 1e-9,
                "passes through its points"
            );
        }
        for at in (0..10_000).step_by(37) {
            let v = c.line_db_at(at);
            assert!((-12.0..=6.0).contains(&v), "overshoot {v} at {at}");
        }
        // Splitting keeps the level at the cut on both sides.
        let right = p.split_clip(&id, 1000 + 3000).unwrap();
        let (_, l) = p.clip(&id).unwrap();
        let (_, r) = p.clip(&right).unwrap();
        assert!((l.line_db_at(l.length) - r.line_db_at(0)).abs() < 1e-9);
    }

    #[test]
    fn a_clip_cut_anywhere_is_as_loud_at_every_sample_as_it_was() {
        // Fades that take up most of it, a line between points far apart, at
        // one tempo and over a tempo change; cut again and again.
        for steady in [true, false] {
            let (mut p, _, id) = song_with_clip();
            if !steady {
                p.add_tempo(crate::TICKS_PER_QUARTER / 8, 93.7, false)
                    .unwrap();
            }
            let c = only_clip(&p);
            p.set_fade(&id, Edge::Start, c.length / 2, FadeShape::Convex)
                .unwrap();
            p.set_fade(&id, Edge::End, c.length / 3, FadeShape::SCurve)
                .unwrap();
            let line = [(0, -3.0), (900, 6.0), (4000, -20.0), (9000, 0.0)];
            let line = line.map(|(at, db)| GainPoint { at, db });
            p.set_gain_points(&id, &line).unwrap();
            let whole = only_clip(&p);
            let mut seed = 7u64;
            for _ in 0..60 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let at = whole.start + 1 + (seed >> 33) as i64 % (whole.length - 1);
                let s = p.snapshot();
                let clips = &s.roots[0].clips;
                let hit = clips.iter().find(|c| c.start < at && at < c.end());
                if let Some(c) = hit {
                    p.split_clip(&c.id, at).unwrap();
                }
            }
            let s = p.snapshot();
            let clips = &s.roots[0].clips;
            assert!(clips.len() > 40);
            for c in clips.iter() {
                assert!(c.gain_points.len() <= 6);
                for at in c.start..c.end() {
                    let (is, was) = (c.gain_at(at - c.start), whole.gain_at(at - whole.start));
                    assert!(
                        (is - was).abs() < 1e-7,
                        "{is} was {was} at {at}, steady {steady}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_line_trimmed_away_comes_back_and_nonsense_parts_are_no_part() {
        let (mut p, _, id) = song_with_clip();
        let line = [(1000, -3.0), (6000, 6.0), (9000, 0.0)];
        let line = line.map(|(at, db)| GainPoint { at, db });
        p.set_gain_points(&id, &line).unwrap();
        let was = only_clip(&p);
        p.trim_clip(&id, Edge::End, was.start + 3000).unwrap();
        assert!((only_clip(&p).line_db_at(2000) - was.line_db_at(2000)).abs() < 1e-9);
        p.trim_clip(&id, Edge::End, was.end()).unwrap();
        assert_eq!(only_clip(&p).gain_points, was.gain_points);
        for bad in [
            [0.0, 1.0],
            [0.5, 0.5],
            [0.7, 0.2],
            [-1.0, 0.5],
            [0.5, 2.0],
            [f64::NAN, 1.0],
            [0.0, f64::INFINITY],
        ] {
            assert_eq!(some_part(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn fade_shapes_match_tracktion() {
        for s in FadeShape::ALL {
            assert!(s.gain(0.0).abs() < 1e-12, "{s:?} starts silent");
            assert!(
                (s.gain(1.0) - 1.0).abs() < 1e-12,
                "{s:?} ends at full level"
            );
            let mut last = -1.0;
            for i in 0..=100 {
                let g = s.gain(i as f64 / 100.0);
                assert!(g >= last - 1e-12, "{s:?} only rises");
                last = g;
            }
            assert_eq!(FadeShape::parse(s.as_str()), Some(s));
        }
        assert!((FadeShape::Convex.gain(0.5) - (std::f64::consts::FRAC_PI_4).sin()).abs() < 1e-12);
        assert_eq!(FadeShape::Linear.gain(f64::NAN), 0.0);
    }

    /// M2 exit test: a crossfade stays flat within 0.1 dB. Equal-power
    /// (convex) for unrelated material, linear for the same material (a
    /// split clip rejoined), each measured on a real signal.
    #[test]
    fn crossfades_are_flat_within_a_tenth_of_a_db() {
        // A 1 s crossfade between two steady tones at unrelated frequencies,
        // measured in 100 ms windows. Their levels don't vary, so any change
        // in level is the fade curve's own.
        let rate = 48_000.0;
        let n = 48_000usize;
        let window = 4_800;
        let tone = |hz: f64| -> Vec<f64> {
            (0..n)
                .map(|i| (std::f64::consts::TAU * hz * i as f64 / rate).sin())
                .collect()
        };
        let a = tone(1000.0);
        let b = tone(1370.0);
        let ms = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64;
        let worst = |shape: FadeShape, same: bool| -> f64 {
            let other = if same { &a } else { &b };
            let mut worst = 0.0f64;
            for w in (0..n).step_by(window) {
                let r = w..(w + window).min(n);
                let mixed: Vec<f64> = r
                    .clone()
                    .map(|i| {
                        let alpha = (i as f64 + 0.5) / n as f64;
                        a[i] * shape.gain(1.0 - alpha) + other[i] * shape.gain(alpha)
                    })
                    .collect();
                let expected = (ms(&a[r.clone()]) + ms(&other[r.clone()])) / 2.0;
                let db = 10.0 * (ms(&mixed) / expected).log10();
                if db.abs() > worst.abs() {
                    worst = db;
                }
            }
            worst
        };
        // The same material (a split clip rejoined): linear is flat.
        let same = worst(FadeShape::Linear, true);
        // Unrelated material: equal-power (convex) is flat.
        let unrelated = worst(FadeShape::Convex, false);
        assert!(
            same.abs() < 0.1,
            "linear crossfade of the same material moved {same:.3} dB"
        );
        assert!(
            unrelated.abs() < 0.1,
            "equal-power crossfade moved {unrelated:.3} dB"
        );
        // And the wrong pairing is not flat, so the test can tell them apart.
        assert!(
            worst(FadeShape::Linear, false).abs() > 1.0,
            "a linear crossfade of unrelated material should dip"
        );
    }

    #[test]
    fn overlapping_clips_make_a_crossfade() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let a = p
            .add_clip(
                t,
                &Clip {
                    asset: "a".into(),
                    start: 0,
                    length: 1000,
                    ..Default::default()
                },
            )
            .unwrap();
        let b = p
            .add_clip(
                t,
                &Clip {
                    asset: "b".into(),
                    start: 800,
                    length: 1000,
                    ..Default::default()
                },
            )
            .unwrap();
        p.add_clip(
            t,
            &Clip {
                asset: "c".into(),
                start: 5000,
                length: 10,
                ..Default::default()
            },
        )
        .unwrap();
        // At 10 kHz the join's crossfade is 100 samples. B went on last, so
        // it's on top: A plays on under it for the crossfade, after the join.
        let clips = |p: &Project| p.snapshot().roots[0].clips.clone();
        let x = crossfades(&clips(&p), 10_000);
        assert_eq!(
            x,
            vec![Crossfade {
                out_clip: a.clone(),
                in_clip: b.clone(),
                start: 800,
                length: 100,
                shape: FadeShape::Convex
            }]
        );
        let l = layout(&clips(&p), 10_000);
        let spans: Vec<(i64, i64)> = l.pieces.iter().map(|q| (q.start, q.end)).collect();
        assert_eq!(spans, [(0, 800), (800, 1800), (5000, 5010)]);
        assert_eq!(l.crossfades.len(), 2);
        assert!(l.crossfades[1].is_none(), "apart: no crossfade");
        // Move A (in place): now it's on top, B shows only after it, and the
        // crossfade sits before the join, where B has audio under A.
        p.move_clip(&a, 0, None).unwrap();
        let l = layout(&clips(&p), 10_000);
        let spans: Vec<(i64, i64)> = l.pieces.iter().map(|q| (q.start, q.end)).collect();
        assert_eq!(spans, [(0, 1000), (1000, 1800), (5000, 5010)]);
        assert_eq!(
            l.crossfades[0],
            Some(Crossfade {
                out_clip: a.clone(),
                in_clip: b.clone(),
                start: 900,
                length: 100,
                shape: FadeShape::Convex
            })
        );
        // The top clip's own fade-in, where it starts over another, is the
        // crossfade's length and shape (as long as there's audio under it).
        p.move_clip(&b, 800, None).unwrap();
        p.set_fade(&b, Edge::Start, 150, FadeShape::SCurve).unwrap();
        let x = crossfades(&clips(&p), 10_000);
        assert_eq!(
            (x[0].start, x[0].length, x[0].shape),
            (800, 150, FadeShape::SCurve)
        );
        p.set_fade(&b, Edge::Start, 900, FadeShape::SCurve).unwrap();
        assert_eq!(
            crossfades(&clips(&p), 10_000)[0].length,
            200,
            "only 200 of A under B"
        );
    }

    #[test]
    fn the_later_placed_clip_wins_and_hides_without_cutting() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        let add = |p: &mut Project, s: i64, l: i64| {
            p.add_clip(
                t,
                &Clip {
                    asset: "a".into(),
                    start: s,
                    length: l,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let long = add(&mut p, 0, 3000);
        let short = add(&mut p, 1000, 500);
        let clips = |p: &Project| p.snapshot().roots[0].clips.clone();
        // The short one on top splits what plays of the long one.
        let l = layout(&clips(&p), 1000);
        let who: Vec<(&str, i64, i64)> = l
            .pieces
            .iter()
            .map(|q| {
                (
                    if q.clip == long { "long" } else { "short" },
                    q.start,
                    q.end,
                )
            })
            .collect();
        assert_eq!(
            who,
            [
                ("long", 0, 1000),
                ("short", 1000, 1500),
                ("long", 1500, 3000)
            ]
        );
        assert!(l
            .crossfades
            .iter()
            .all(|x| x.as_ref().is_some_and(|x| x.length == 10)));
        // Move the long one (in place): it goes on top; the short one is
        // hidden, not cut, and comes back when the long one moves away.
        p.move_clip(&long, 0, None).unwrap();
        assert_eq!(layout(&clips(&p), 1000).pieces.len(), 1);
        assert_eq!(clips(&p).len(), 2);
        p.move_clip(&long, 4000, None).unwrap();
        let l = layout(&clips(&p), 1000);
        assert_eq!(l.pieces.len(), 2);
        assert_eq!(l.pieces[0].clip, short);
        // Layers survive save and load, and undo.
        let again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(layout(&again.snapshot().roots[0].clips, 1000), l);
        p.undo().unwrap();
        p.undo().unwrap();
        assert_eq!(layout(&clips(&p), 1000).pieces[1].clip, short);
        // Butting clips: no audio under either, no crossfade.
        let mut q = Project::new(Some(1)).unwrap();
        let t2 = q.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        for s in [0, 100] {
            q.add_clip(
                t2,
                &Clip {
                    asset: "a".into(),
                    start: s,
                    length: 100,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        assert!(crossfades(&q.snapshot().roots[0].clips, 48_000).is_empty());
    }

    #[test]
    fn layouts_of_hostile_piles_stay_sane_and_quick() {
        let mut seed = 0x9e37_79b9u64;
        let mut next = |m: i64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % m as u64) as i64
        };
        for round in 0..60 {
            let clips: Vec<Clip> = (0..40)
                .map(|i| Clip {
                    id: ClipId(format!("c{i}")),
                    asset: "a".into(),
                    start: next(3000),
                    length: 1 + next(800),
                    layer: next(5),
                    fade_in: Fade::new(next(2) * next(900), FadeShape::Linear),
                    ..Default::default()
                })
                .collect();
            let l = layout(&clips, 1000 + round as u32);
            assert_eq!(l.crossfades.len(), l.pieces.len().saturating_sub(1));
            for w in l.pieces.windows(2) {
                assert!(w[0].start < w[0].end && w[0].end <= w[1].start, "{w:?}");
            }
            for (k, x) in l.crossfades.iter().enumerate() {
                let Some(x) = x else { continue };
                let (a, b) = (&l.pieces[k], &l.pieces[k + 1]);
                assert!(
                    x.length > 0 && x.start >= a.start && x.start + x.length <= b.end,
                    "{x:?}"
                );
                // The hidden side has audio there.
                let out = clips.iter().find(|c| c.id == x.out_clip).unwrap();
                let inn = clips.iter().find(|c| c.id == x.in_clip).unwrap();
                assert!(out.start <= x.start && x.start + x.length <= out.end());
                assert!(inn.start <= x.start && x.start + x.length <= inn.end());
            }
            // Crossfades inside one piece don't overlap.
            for k in 1..l.pieces.len().saturating_sub(1) {
                if let (Some(a), Some(b)) = (&l.crossfades[k - 1], &l.crossfades[k]) {
                    assert!(
                        a.start + a.length <= b.start
                            || b.start + b.length <= a.start
                            || a.start + a.length <= l.pieces[k].start
                            || b.start >= l.pieces[k].end,
                        "{a:?} {b:?}"
                    );
                }
            }
        }
        let many: Vec<Clip> = (0..20_000)
            .map(|i| Clip {
                id: ClipId(format!("c{i}")),
                asset: "a".into(),
                start: i * 100,
                length: 250,
                ..Default::default()
            })
            .collect();
        let t = std::time::Instant::now();
        let l = layout(&many, 48_000);
        assert_eq!(l.pieces.len(), 20_000);
        if !cfg!(debug_assertions) {
            assert!(t.elapsed().as_millis() < 200);
        }
    }
}

#[cfg(test)]
mod together_tests {
    use super::*;
    use crate::NodeKind;

    #[test]
    fn several_edits_undo_as_one_and_a_failure_changes_nothing() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let a = p
            .add_clip(
                t,
                &Clip {
                    asset: "a".into(),
                    start: 0,
                    length: 10,
                    ..Default::default()
                },
            )
            .unwrap();
        let b = p
            .add_clip(
                t,
                &Clip {
                    asset: "b".into(),
                    start: 10,
                    length: 10,
                    ..Default::default()
                },
            )
            .unwrap();
        let start = p.snapshot();
        p.together(|p| {
            p.move_clip(&a, 100, None)?;
            p.move_clip(&b, 200, None)
        })
        .unwrap();
        assert_eq!(p.clip(&b).unwrap().1.start, 200);
        assert!(p.undo().unwrap());
        assert_eq!(p.snapshot(), start, "one undo takes back both moves");

        let r = p.together(|p| {
            p.move_clip(&a, 100, None)?;
            p.move_clip(&b, -5, None)
        });
        assert!(r.is_err());
        assert_eq!(
            p.snapshot(),
            start,
            "a failed group leaves the song as it was"
        );
    }
}
