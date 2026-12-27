//! Automation lanes (ADR-0014) between the song and what draws or plays
//! them: which setting a lane moves and that setting's control law, the
//! lane made ready to be read ([`curve`]), and a line drawn by hand made
//! into points ([`thinned`]).

use bl_dsp::automation::{Curve, Knot, Part, Shape, Travel};
use bl_dsp::BLEND;
use bl_model::{
    grain_quarters, limits, Insert, Lane, LanePoint, LaneTarget, LineShape, NodeSnapshot, TempoMap,
};

/// The fader's law, a track's and the master's.
pub const FADER: Travel = Travel::Level {
    top: limits::FADER_MAX_DB,
};
/// A send's.
pub const SEND: Travel = Travel::Level { top: 6.0 };

/// The law of one of a plugin's settings. An installed plugin's settings
/// all count from 0 to 1. `None` for a plugin or setting nobody knows.
pub fn plugin_travel(kind: &str, param: &str) -> Option<Travel> {
    if param == BLEND.id {
        // Of an insert; an instrument has nothing going in.
        let there = bl_dsp::hosted_id(kind).is_some() || bl_dsp::spec(kind).is_some();
        return there.then_some(Travel::Setting(&BLEND));
    }
    if bl_dsp::hosted_id(kind).is_some() {
        return Some(Travel::Share);
    }
    let spec = bl_dsp::spec(kind)
        .or_else(|| bl_dsp::instrument_spec(kind))
        .or_else(|| bl_dsp::midi_fx_spec(kind))?;
    if matches!(spec.host, bl_dsp::Host::External(_)) {
        return Some(Travel::Share);
    }
    spec.param(param).map(|(_, p)| Travel::Setting(p))
}

/// The plugin a lane is for, among a strip's.
pub fn plugin_of<'a>(
    target: &LaneTarget,
    mut plugins: impl Iterator<Item = &'a Insert>,
) -> Option<&'a Insert> {
    match target {
        LaneTarget::Plugin { uid, .. } => plugins.find(|i| i.uid == *uid),
        _ => None,
    }
}

/// Every plugin on a track: its MIDI FX, instrument and inserts.
pub fn plugins(n: &NodeSnapshot) -> impl Iterator<Item = &Insert> {
    n.midi_fx.iter().chain(&n.instrument).chain(&n.inserts)
}

/// The law of what a lane moves. `None` while it waits for a plugin that
/// isn't there.
pub fn travel<'a>(
    target: &LaneTarget,
    plugins: impl Iterator<Item = &'a Insert>,
) -> Option<Travel> {
    match target {
        LaneTarget::Fader => Some(FADER),
        LaneTarget::Pan => Some(Travel::Pan),
        LaneTarget::Mute => Some(Travel::Switch),
        LaneTarget::Send(_) => Some(SEND),
        LaneTarget::Plugin { param, .. } => plugin_travel(&plugin_of(target, plugins)?.kind, param),
    }
}

/// How the line goes from a point to the next, wherever they are.
pub fn way(p: &LanePoint) -> Knot {
    let (shape, bend) = (shape(p), p.bend);
    let part = p.part.and_then(|[a, b]| Part::new(shape, bend, a, b));
    Knot {
        frame: 0.0,
        pos: 0.0,
        shape,
        bend,
        part,
    }
}

pub fn shape(p: &LanePoint) -> Shape {
    match p.shape {
        LineShape::Linear => Shape::Linear,
        LineShape::Fast => Shape::Fast,
        LineShape::Slow => Shape::Slow,
        LineShape::SCurve => Shape::SCurve,
        LineShape::Hold => Shape::Hold,
        LineShape::Stairs => Shape::Stairs(p.steps),
    }
}

/// A lane ready to be drawn and played: its places as frames of the song,
/// by the tempo map. `None` if there's nothing in it.
pub fn curve(points: &[LanePoint], travel: Travel, map: &TempoMap) -> Option<Curve> {
    let knot = |p: &LanePoint| Knot {
        frame: map.frame(grain_quarters(p.at)),
        pos: travel.to_pos(p.value),
        ..way(p)
    };
    Curve::new(travel, points.iter().map(knot))
}

/// The curve of a lane that says what its setting is; `None` when it's off
/// or empty.
pub fn playing(lane: &Lane, travel: Travel, map: &TempoMap) -> Option<Curve> {
    lane.plays()
        .then(|| curve(&lane.points, travel, map))
        .flatten()
}

/// The line between two of a drawn line's points, and the point between them
/// that's furthest off it.
struct Chord {
    off: f64,
    far: usize,
    ends: (usize, usize),
}

impl Chord {
    fn new(line: &[(f64, f64)], (a, b): (usize, usize)) -> Option<Chord> {
        let ((x0, y0), (x1, y1)) = (line[a], line[b]);
        let off = |i: usize| {
            let (x, y) = line[i];
            let along = if x1 > x0 { (x - x0) / (x1 - x0) } else { 0.0 };
            (y - (y0 + (y1 - y0) * along)).abs()
        };
        let far = (a + 1..b)
            .map(|i| (i, off(i)))
            .max_by(|p, q| p.1.total_cmp(&q.1))?;
        Some(Chord {
            off: far.1,
            far: far.0,
            ends: (a, b),
        })
    }
}

impl PartialEq for Chord {
    fn eq(&self, o: &Chord) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Chord {}
impl PartialOrd for Chord {
    fn partial_cmp(&self, o: &Chord) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Chord {
    fn cmp(&self, o: &Chord) -> std::cmp::Ordering {
        self.off.total_cmp(&o.off).then(o.far.cmp(&self.far))
    }
}

/// The points a line drawn by hand needs: `(x, y)` in any units, x never
/// going back, so that straight lines between the ones kept pass within
/// `near` of them all (Douglas-Peucker), and no more than `most`. The ones
/// furthest off go first, so a line that needs more is followed as closely
/// as that many can.
pub fn thinned(line: &[(f64, f64)], near: f64, most: usize) -> Vec<usize> {
    if line.len() <= 2 {
        return (0..line.len()).collect();
    }
    let near = if near.is_finite() && near > 0.0 {
        near
    } else {
        1e-6
    };
    let last = line.len() - 1;
    let mut kept = vec![0, last];
    let mut todo = std::collections::BinaryHeap::new();
    todo.extend(Chord::new(line, (0, last)));
    while let Some(c) = todo.pop() {
        // Not above, so a number that isn't one ends it too.
        if c.off.is_nan() || c.off <= near || kept.len() >= most {
            break;
        }
        kept.push(c.far);
        todo.extend(Chord::new(line, (c.ends.0, c.far)));
        todo.extend(Chord::new(line, (c.far, c.ends.1)));
    }
    kept.sort_unstable();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{Meter, TempoChange, TempoId, GRAINS_PER_QUARTER};

    #[test]
    fn a_lane_follows_the_tempo_and_its_settings_law() {
        let change = |id: &str, at, bpm| TempoChange {
            id: TempoId(id.into()),
            at,
            bpm,
            ramp: false,
        };
        let map = TempoMap::new(
            48_000,
            vec![change("start", 0, 120.0), change("a", 960, 60.0)],
            vec![bl_model::MeterChange {
                bar: 1,
                meter: Meter::default(),
            }],
        );
        let points = [
            LanePoint::new(0, 0.0),
            LanePoint::new(GRAINS_PER_QUARTER, -6.0),
            LanePoint::new(2 * GRAINS_PER_QUARTER, -144.0),
        ];
        let c = curve(&points, FADER, &map).unwrap();
        let frames: Vec<f64> = c.knots().iter().map(|k| k.frame.round()).collect();
        assert_eq!(frames, [0.0, 24_000.0, 72_000.0]);
        let mut h = 0;
        assert!((c.value(24_000.0, &mut h) + 6.0).abs() < 1e-6);
        assert_eq!(c.value(72_000.0, &mut h), f64::NEG_INFINITY);
    }

    #[test]
    fn a_plugins_law_is_found_and_a_missing_one_waits() {
        let mut ins = Insert::new("compressor", vec![]);
        ins.uid = "7@1".into();
        let on = LaneTarget::plugin("7@1", "ratio");
        assert!(matches!(
            travel(&on, [&ins].into_iter()),
            Some(Travel::Setting(p)) if p.id == "ratio"
        ));
        assert!(travel(&on, std::iter::empty()).is_none());
        let odd = LaneTarget::plugin("7@1", "nope");
        assert!(travel(&odd, [&ins].into_iter()).is_none());
        ins.kind = "ext:VST3:Something".into();
        assert_eq!(travel(&odd, [&ins].into_iter()), Some(Travel::Share));
        ins.kind = "from a later Backline".into();
        assert!(travel(&on, [&ins].into_iter()).is_none());
    }

    #[test]
    fn a_drawn_line_keeps_its_corners_and_few_points() {
        let line: Vec<(f64, f64)> = (0..=1000)
            .map(f64::from)
            .map(|x| (x, if x < 400.0 { x / 400.0 } else { 1.0 }))
            .collect();
        assert_eq!(thinned(&line, 0.01, 99), [0, 400, 1000]);
        let wild: Vec<(f64, f64)> = (0..5000)
            .map(|i| (f64::from(i), f64::from(i * 7919 % 101) / 100.0))
            .collect();
        let few = thinned(&wild, 0.0, 200);
        assert!(few.len() <= 200 && few[0] == 0 && few.last() == Some(&4999));
        assert_eq!(thinned(&[], 0.1, 9), Vec::<usize>::new());
        assert_eq!(thinned(&[(0.0, 1.0)], 0.1, 9), [0]);
        // Straight up and down in one place, and numbers that aren't.
        let odd = [
            (1.0, 0.0),
            (1.0, f64::NAN),
            (1.0, 1.0),
            (f64::NAN, 0.5),
            (1.0, 0.0),
        ];
        assert!(thinned(&odd, f64::NAN, 3).len() <= 5);
    }
}
