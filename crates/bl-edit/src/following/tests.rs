use super::*;
use bl_model::{Clip, LanePoint, LineShape, NodeKind, GRAINS_PER_QUARTER};
use proptest::prelude::*;

const Q: i64 = GRAINS_PER_QUARTER;
const TICKS: i64 = bl_model::TICKS_PER_QUARTER;

#[derive(Debug, Clone)]
struct Made {
    points: Vec<LanePoint>,
    /// Quarters and how long, on the first track, one after another.
    from: Vec<(i64, i64)>,
    /// Which track each goes to, and where; or nowhere.
    to: Vec<Option<(usize, i64)>>,
    stays: bool,
    by_time: bool,
    tempo: Vec<(i64, f64, bool)>,
}

fn made() -> impl Strategy<Value = Made> {
    let point = (0i64..40 * 8, -70.0..12.0f64, 0usize..6, -1.0..1.0f64);
    let point = point.prop_map(|(at, value, shape, bend)| LanePoint {
        shape: LineShape::ALL[shape],
        bend,
        ..LanePoint::new(at * Q / 8, value)
    });
    let to = prop::option::weighted(0.8, (0usize..2, 0i64..60));
    let tempo = (1i64..40, 60.0..180.0f64, any::<bool>());
    (
        prop::collection::vec(point, 1..12),
        prop::collection::vec((1i64..6, 1i64..8), 1..4),
        prop::collection::vec(to, 3),
        any::<[bool; 2]>(),
        prop::collection::vec(tempo, 0..3),
    )
        .prop_map(|(mut points, gaps, to, [stays, by_time], tempo)| {
            points.sort_by_key(|p| p.at);
            points.dedup_by_key(|p| p.at);
            let mut at = 0;
            let from = gaps.iter().map(|(gap, long)| {
                let start = at + gap;
                at = start + long;
                (start, *long)
            });
            Made {
                points,
                from: from.collect(),
                to,
                stays,
                by_time,
                tempo,
            }
        })
}

proptest! {
    /// Under each stretch that went somewhere the lane plays what it played
    /// where it came from, and away from all of them nothing has changed.
    #[test]
    fn what_plays_under_a_clip_goes_where_it_goes(m in made()) {
        let mut p = Project::new(Some(1)).unwrap();
        let tracks = ["A", "B"].map(|n| p.add_node(None, NodeKind::AudioTrack, n).unwrap());
        for (at, bpm, ramp) in &m.tempo {
            p.add_tempo(*at * TICKS, *bpm, *ramp).unwrap();
        }
        let fader = LaneTarget::Fader;
        p.add_lane_points(tracks[0], &fader, &m.points).unwrap();
        p.set_fader_db(tracks[1], -7.0).unwrap();
        let before = p.snapshot();
        let map = before.tempo.clone();
        let frame = |q: i64| map.grain_sample(q * Q);
        let all: Vec<Carried> = m.from.iter().zip(&m.to).map(|((q, long), to)| {
            let (from, end) = (frame(*q), frame(q + long));
            Carried {
                track: tracks[0],
                from,
                to: end,
                // As long in time or in beats.
                goes: to.map(|(t, at)| {
                    let there = if m.by_time { frame(at) + (end - from) } else { frame(at + long) };
                    (tracks[t], frame(at), there)
                }),
                by_time: m.by_time,
                stays: m.stays && to.is_some(),
            }
        })
        // One that stayed didn't move: `moved` never says so.
        .filter(|c| c.goes != Some((c.track, c.from, c.to)))
        .collect();
        let f = follow(&p, &before, &all);
        prop_assert!(f.stayed.is_empty(), "every track has a fader");
        p.write_lanes(&f.writes).unwrap();
        let after = p.snapshot();
        let law = lanes::FADER;
        let line = |s: &ProjectSnapshot, t: NodeId| {
            let n = s.find(t).unwrap();
            let points = find_lane(&n.lanes, &fader).map_or(&[][..], |l| &l.points);
            lanes::curve(points, law, &map)
        };
        let pos = |c: &Option<bl_dsp::automation::Curve>, t: usize, at: i64| match c {
            Some(c) => c.pos(at as f64, &mut 0),
            None => law.to_pos(if t == 0 { 0.0 } else { -7.0 }),
        };
        let was = tracks.map(|t| line(&before, t));
        let now = tracks.map(|t| line(&after, t));
        // Where under a stretch this place came from.
        let source = |c: &Carried, at: i64| {
            let (_, a, b) = c.goes.unwrap();
            if m.by_time {
                return c.from + (at - a);
            }
            let (a, b, x, y) = (map.grain_at(a), map.grain_at(b), map.grain_at(c.from), map.grain_at(c.to));
            let along = (map.grain_at(at) - a) as f64 / (b - a) as f64;
            map.grain_sample(x + (along * (y - x) as f64) as i64)
        };
        let near = |x: i64, y: i64| (x - y).abs() <= 64;
        for t in 0..2 {
            for k in 0..600i64 {
                let at = frame(0) + k * frame(70) / 600;
                let edge = all.iter().any(|c| {
                    near(at, c.from) || near(at, c.to)
                        || c.goes.is_some_and(|g| near(at, g.1) || near(at, g.2))
                });
                if edge {
                    continue;
                }
                let on = |c: &&Carried| c.goes.is_some_and(|g| g.0 == tracks[t] && (g.1..g.2).contains(&at));
                let left = |c: &Carried| t == 0 && !c.stays && (c.from..c.to).contains(&at);
                let got = pos(&now[t], t, at);
                let want = if let Some(c) = all.iter().rev().find(on) {
                    if !m.by_time && !m.tempo.is_empty() {
                        continue; // between its points a line is even in time
                    }
                    pos(&was[0], 0, source(c, at))
                } else if all.iter().any(left) {
                    continue; // a straight line across
                } else {
                    pos(&was[t], t, at)
                };
                // A jump may be half a frame off where it lands.
                let c = if all.iter().rev().any(|c| on(&c)) { &was[0] } else { &was[t] };
                let from = all.iter().rev().find(on).map_or(at, |c| source(c, at));
                let around = [from - 2, from + 2].map(|x| pos(c, t, x));
                let (lo, hi) = (around[0].min(around[1]).min(want), around[0].max(around[1]).max(want));
                prop_assert!(
                    (lo - 2e-4..=hi + 2e-4).contains(&got),
                    "track {t} at {at}: {got} is not {want}"
                );
            }
        }
        // By beats too, every point is where it was in the bar.
        for c in &all {
            let Some((t, a, _)) = c.goes else { continue };
            let grain = |at| map.grain_at(at);
            for q in m.points.iter().filter(|q| (grain(c.from) + 9_999..grain(c.to) - 9_999).contains(&q.at)) {
                if m.by_time {
                    continue;
                }
                let at = map.grain_sample(grain(a) + (q.at - grain(c.from)));
                let last = all.iter().rev().find(|c| c.goes.is_some_and(|g| g.0 == t && (g.1 - 64..g.2 + 64).contains(&at)));
                if last != Some(c) {
                    continue;
                }
                let k = tracks.iter().position(|x| *x == t).unwrap();
                let exact = map.frame(bl_model::grain_quarters(grain(a) + (q.at - grain(c.from))));
                let line = now[k].as_ref().unwrap();
                let got = [-0.01, 0.0, 0.01].map(|by| line.pos(exact + by, &mut 0));
                let want = law.to_pos(q.value);
                let (lo, hi) = (got.iter().fold(1.0, |a: f64, b| a.min(*b)), got.iter().fold(0.0, |a: f64, b| a.max(*b)));
                prop_assert!((lo - 2e-4..=hi + 2e-4).contains(&want), "{q:?} at {at}: {got:?}");
            }
        }
    }
}

#[test]
fn a_clip_that_was_only_trimmed_takes_nothing_along() {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "A").unwrap();
    let clip = |start| Clip {
        asset: "tone".into(),
        start,
        length: 48_000,
        ..Clip::default()
    };
    let a = p.add_clip(t, &clip(0)).unwrap();
    let b = p.add_clip(t, &clip(96_000)).unwrap();
    let before = p.snapshot();
    p.trim_clip(&a, bl_model::Edge::End, 24_000).unwrap();
    assert!(moved(&before, &p.snapshot()).is_empty());
    p.move_clip(&b, 200_000, None).unwrap();
    p.delete_clip(&a).unwrap();
    let all = moved(&before, &p.snapshot());
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].from, all[0].to, all[0].goes), (0, 48_000, None));
    assert_eq!(all[1].goes, Some((t, 200_000, 248_000)));
}
