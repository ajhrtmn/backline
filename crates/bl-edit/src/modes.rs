//! Edit modes: how a drag, trim, delete or nudge lands.
//!
//! - **Slip**: exactly where you put it.
//! - **Grid**: onto the nearest grid line.
//! - **Shuffle**: clips on the track stay butted. Taking a clip out closes its
//!   gap; putting one in pushes later clips along (ripple). Trims move the clips
//!   after them.
//! - **Spot**: you type the time (the command line or a dialog); no snapping.
//!
//! Every edit is first worked out as a [`Plan`] against a snapshot, checked
//! step by step on a copy, and only then applied, as one undo step.

use crate::grid::Grid;
use bl_model::{Clip, ClipId, Edge, ModelError, NodeId, Project, ProjectSnapshot, TempoMap};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EditMode {
    #[default]
    Slip,
    Grid,
    Shuffle,
    Spot,
}

impl EditMode {
    pub const ALL: [EditMode; 4] = [
        EditMode::Slip,
        EditMode::Grid,
        EditMode::Shuffle,
        EditMode::Spot,
    ];

    /// The next mode (the E key).
    pub fn next(self) -> EditMode {
        let i = EditMode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        EditMode::ALL[(i + 1) % EditMode::ALL.len()]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            EditMode::Slip => "slip",
            EditMode::Grid => "grid",
            EditMode::Shuffle => "shuffle",
            EditMode::Spot => "spot",
        }
    }

    pub fn parse(s: &str) -> Option<EditMode> {
        let s = s.trim().to_ascii_lowercase();
        EditMode::ALL
            .into_iter()
            .find(|m| m.as_str() == s)
            .or(match s.as_str() {
                "ripple" => Some(EditMode::Shuffle),
                "free" => Some(EditMode::Slip),
                _ => None,
            })
    }
}

/// One change to one clip.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Move {
        clip: ClipId,
        start: i64,
        to: Option<NodeId>,
    },
    Trim {
        clip: ClipId,
        edge: Edge,
        at: i64,
    },
    /// Pull an edge there and stretch the sound to fit (ADR-0012).
    Stretch {
        clip: ClipId,
        edge: Edge,
        at: i64,
    },
    /// Repeat a clip up to `end` (§2m).
    Loop {
        clip: ClipId,
        end: i64,
    },
    Split {
        clip: ClipId,
        at: i64,
    },
    Delete {
        clip: ClipId,
    },
}

/// An edit worked out in full before anything changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
}

#[derive(Debug)]
pub enum PlanError {
    NoSuchClip(ClipId),
    Refused(String),
    Model(ModelError),
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::NoSuchClip(id) => write!(f, "there's no clip {id}"),
            PlanError::Refused(why) => f.write_str(why),
            PlanError::Model(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PlanError {}

impl From<ModelError> for PlanError {
    fn from(e: ModelError) -> Self {
        PlanError::Model(e)
    }
}

pub type Result<T> = std::result::Result<T, PlanError>;

/// Every clip in a snapshot with its track.
fn index(snap: &ProjectSnapshot) -> HashMap<ClipId, (NodeId, Clip)> {
    snap.walk()
        .into_iter()
        .flat_map(|(_, n)| {
            n.clips
                .iter()
                .map(move |c| (c.id.clone(), (n.id, c.clone())))
        })
        .collect()
}

fn track_clips(snap: &ProjectSnapshot, track: NodeId) -> Vec<Clip> {
    let mut v: Vec<Clip> = snap
        .walk()
        .into_iter()
        .find(|(_, n)| n.id == track)
        .map(|(_, n)| n.clips.to_vec())
        .unwrap_or_default();
    v.sort_by_key(|c| (c.start, c.id.clone()));
    v
}

fn find(snap: &ProjectSnapshot, id: &ClipId) -> Result<(NodeId, Clip)> {
    index(snap)
        .remove(id)
        .ok_or_else(|| PlanError::NoSuchClip(id.clone()))
}

fn refuse<T>(why: impl Into<String>) -> Result<T> {
    Err(PlanError::Refused(why.into()))
}

impl Plan {
    fn push(&mut self, s: Step) {
        self.steps.push(s);
    }

    /// Check every step on a copy of the song's clips. Nothing changes.
    pub fn check(&self, snap: &ProjectSnapshot) -> Result<()> {
        let mut clips = index(snap);
        let holds_clips: HashMap<NodeId, bool> = snap
            .walk()
            .into_iter()
            .map(|(_, n)| (n.id, n.kind.holds_clips()))
            .collect();
        for step in &self.steps {
            match step {
                Step::Move { clip, start, to } => {
                    let (track, c) = clips
                        .get_mut(clip)
                        .ok_or_else(|| PlanError::NoSuchClip(clip.clone()))?;
                    if *start < 0 || start.checked_add(c.length).is_none() {
                        return refuse("a clip can't start before the song does");
                    }
                    if let Some(t) = to {
                        if !holds_clips.get(t).copied().unwrap_or(false) {
                            return refuse("that track can't hold clips");
                        }
                        *track = *t;
                    }
                    c.move_to(*start, &snap.tempo);
                }
                Step::Trim { clip, edge, at } => {
                    let (_, c) = clips
                        .get_mut(clip)
                        .ok_or_else(|| PlanError::NoSuchClip(clip.clone()))?;
                    c.trim_at(*edge, *at, &snap.tempo).or_else(refuse)?;
                }
                Step::Stretch { clip, edge, at } => {
                    let (_, c) = clips
                        .get_mut(clip)
                        .ok_or_else(|| PlanError::NoSuchClip(clip.clone()))?;
                    c.stretch_at(*edge, *at, &snap.tempo)
                        .map_err(PlanError::Refused)?;
                }
                Step::Loop { clip, end } => {
                    let (_, c) = clips
                        .get_mut(clip)
                        .ok_or_else(|| PlanError::NoSuchClip(clip.clone()))?;
                    c.loop_at(*end, &snap.tempo).or_else(refuse)?;
                }
                Step::Split { clip, at } => {
                    let (_, c) = clips
                        .get(clip)
                        .ok_or_else(|| PlanError::NoSuchClip(clip.clone()))?;
                    if *at <= c.start || *at >= c.end() {
                        return refuse("split inside the clip");
                    }
                    // The right part's id isn't known until it exists; later
                    // steps in the same plan can't name it.
                }
                Step::Delete { clip } => {
                    clips
                        .remove(clip)
                        .ok_or_else(|| PlanError::NoSuchClip(clip.clone()))?;
                }
            }
        }
        Ok(())
    }

    /// Check, then apply as one undo step.
    pub fn apply(&self, p: &mut Project) -> Result<()> {
        if self.steps.is_empty() {
            return Ok(());
        }
        self.check(&p.snapshot())?;
        p.together(|p| {
            for step in &self.steps {
                match step {
                    Step::Move { clip, start, to } => p.move_clip(clip, *start, *to)?,
                    Step::Trim { clip, edge, at } => p.trim_clip(clip, *edge, *at)?,
                    Step::Stretch { clip, edge, at } => {
                        p.stretch_clip(clip, *edge, *at)?;
                    }
                    Step::Loop { clip, end } => p.loop_clip(clip, *end)?,
                    Step::Split { clip, at } => {
                        p.split_clip(clip, *at)?;
                    }
                    Step::Delete { clip } => p.delete_clip(clip)?,
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// How far clips slide along when one before them goes, comes or changes
/// length: in samples while the song has one tempo, else in musical time,
/// so what follows keeps its beats and clips that touched still touch.
enum Shift<'a> {
    Samples(i64),
    Musical(&'a TempoMap, i64),
}

impl<'a> Shift<'a> {
    fn between(map: &'a TempoMap, from: i64, to: i64) -> Shift<'a> {
        if map.one_tempo() {
            Shift::Samples(to - from)
        } else {
            Shift::Musical(map, map.grain_at(to) - map.grain_at(from))
        }
    }

    /// By the length of a clip.
    fn across(map: &'a TempoMap, c: &Clip) -> Shift<'a> {
        if map.one_tempo() {
            Shift::Samples(c.length)
        } else {
            let (from, to) = c.grains(map);
            Shift::Musical(map, to - from)
        }
    }

    /// Where a clip starts once it has slid, later (1) or earlier (-1).
    fn of(&self, c: &Clip, way: i64) -> i64 {
        match self {
            Shift::Samples(by) => c.start + by * way,
            Shift::Musical(map, by) => map.grain_sample(c.grains(map).0 + by * way),
        }
        .max(0)
    }
}

/// Clips that start at or after `from` on a track, except `skip`.
fn after<'a>(
    clips: &'a [Clip],
    from: i64,
    skip: &'a ClipId,
) -> impl Iterator<Item = &'a Clip> + 'a {
    clips
        .iter()
        .filter(move |c| c.start >= from && c.id != *skip)
}

/// Repeat a clip up to `end` (§2m). Grid mode snaps the end to the grid,
/// except where it is already a whole number of repeats: a loop that isn't
/// a round number of beats can still be repeated exactly. Shuffle moves
/// what follows along.
pub fn plan_loop(
    snap: &ProjectSnapshot,
    id: &ClipId,
    end: i64,
    mode: EditMode,
    grid: &Grid,
) -> Result<Plan> {
    let (track, c) = find(snap, id)?;
    let times = c.times_to(end, &snap.tempo).round();
    let whole = times >= 1.0 && c.end_after(times as i64, &snap.tempo) == Some(end);
    let end = if mode == EditMode::Grid && !whole {
        grid.snap(end)
    } else {
        end.max(0)
    };
    let mut now = c.clone();
    now.loop_at(end, &snap.tempo).or_else(refuse)?;
    let mut plan = Plan::default();
    if now.end() == c.end() {
        return Ok(plan);
    }
    plan.push(Step::Loop {
        clip: id.clone(),
        end,
    });
    if mode == EditMode::Shuffle {
        let by = Shift::between(&snap.tempo, c.end(), now.end());
        for o in after(&track_clips(snap, track), c.end(), id) {
            plan.push(Step::Move {
                clip: o.id.clone(),
                start: by.of(o, 1),
                to: None,
            });
        }
    }
    Ok(plan)
}

/// Move a clip to `start` (and onto `to`), as `mode` says.
pub fn plan_move(
    snap: &ProjectSnapshot,
    id: &ClipId,
    start: i64,
    to: Option<NodeId>,
    mode: EditMode,
    grid: &Grid,
) -> Result<Plan> {
    let (from, c) = find(snap, id)?;
    let dest = to.unwrap_or(from);
    let to = (dest != from).then_some(dest);
    let mut plan = Plan::default();
    match mode {
        EditMode::Slip | EditMode::Spot => plan.push(Step::Move {
            clip: id.clone(),
            start: start.max(0),
            to,
        }),
        EditMode::Grid => plan.push(Step::Move {
            clip: id.clone(),
            start: grid.snap(start),
            to,
        }),
        EditMode::Shuffle => {
            // Take it out: close the gap on its own track.
            let source = track_clips(snap, from);
            let gap = Shift::across(&snap.tempo, &c);
            let mut starts: HashMap<ClipId, i64> = HashMap::new();
            for o in after(&source, c.end(), id) {
                starts.insert(o.id.clone(), gap.of(o, -1));
            }
            // Put it in at the nearest clip boundary on the destination,
            // pushing what follows along.
            let dest_clips: Vec<Clip> = track_clips(snap, dest)
                .into_iter()
                .filter(|o| o.id != *id)
                .map(|mut o| {
                    if let Some(s) = starts.get(&o.id) {
                        o.move_to(*s, &snap.tempo);
                    }
                    o
                })
                .collect();
            let mut points: Vec<i64> = dest_clips.iter().map(|o| o.start).collect();
            if let Some(last) = dest_clips.iter().map(Clip::end).max() {
                points.push(last);
            }
            let at = points
                .into_iter()
                .min_by_key(|p| (p - start).abs())
                .unwrap_or(start.max(0));
            for o in dest_clips.iter().filter(|o| o.start >= at) {
                starts.insert(o.id.clone(), gap.of(o, 1));
            }
            plan.push(Step::Move {
                clip: id.clone(),
                start: at,
                to,
            });
            let was: HashMap<ClipId, i64> = index(snap)
                .into_iter()
                .map(|(id, (_, c))| (id, c.start))
                .collect();
            // Only clips that really move.
            let mut rest: Vec<(ClipId, i64)> = starts
                .into_iter()
                .filter(|(id, s)| was.get(id) != Some(s))
                .collect();
            rest.sort();
            for (clip, start) in rest {
                plan.push(Step::Move {
                    clip,
                    start,
                    to: None,
                });
            }
        }
    }
    Ok(plan)
}

/// Trim one edge to `at`.
pub fn plan_trim(
    snap: &ProjectSnapshot,
    id: &ClipId,
    edge: Edge,
    at: i64,
    mode: EditMode,
    grid: &Grid,
) -> Result<Plan> {
    pull(snap, id, edge, at, mode, grid, |clip, at| Step::Trim {
        clip,
        edge,
        at,
    })
}

/// Pull one edge to `at` and stretch the sound to fit. The grid and what
/// comes after it go as for a trim.
pub fn plan_stretch(
    snap: &ProjectSnapshot,
    id: &ClipId,
    edge: Edge,
    at: i64,
    mode: EditMode,
    grid: &Grid,
) -> Result<Plan> {
    pull(snap, id, edge, at, mode, grid, |clip, at| Step::Stretch {
        clip,
        edge,
        at,
    })
}

/// One edge of a clip goes to `at`, by the step `by` makes.
fn pull(
    snap: &ProjectSnapshot,
    id: &ClipId,
    edge: Edge,
    at: i64,
    mode: EditMode,
    grid: &Grid,
    by: impl Fn(ClipId, i64) -> Step,
) -> Result<Plan> {
    let (track, c) = find(snap, id)?;
    let at = if mode == EditMode::Grid {
        grid.snap(at)
    } else {
        at.max(0)
    };
    let mut plan = Plan::default();
    plan.push(by(id.clone(), at));
    // A pull to where the edge already is changes nothing, and moves nothing.
    let unchanged = match edge {
        Edge::Start => at == c.start,
        Edge::End => at == c.end(),
    };
    if mode == EditMode::Shuffle && !unchanged {
        let clips = track_clips(snap, track);
        let later: Vec<&Clip> = after(&clips, c.end(), id).collect();
        match edge {
            Edge::End => {
                let by = Shift::between(&snap.tempo, c.end(), at);
                for o in later {
                    plan.push(Step::Move {
                        clip: o.id.clone(),
                        start: by.of(o, 1),
                        to: None,
                    });
                }
            }
            Edge::Start => {
                // The clip keeps its place; it and what follows move by the trim.
                let by = Shift::between(&snap.tempo, c.start, at);
                plan.push(Step::Move {
                    clip: id.clone(),
                    start: c.start,
                    to: None,
                });
                for o in later {
                    plan.push(Step::Move {
                        clip: o.id.clone(),
                        start: by.of(o, -1),
                        to: None,
                    });
                }
            }
        }
    }
    Ok(plan)
}

/// Remove a clip; in shuffle mode later clips close the gap.
pub fn plan_delete(snap: &ProjectSnapshot, id: &ClipId, mode: EditMode) -> Result<Plan> {
    let (track, c) = find(snap, id)?;
    let mut plan = Plan::default();
    plan.push(Step::Delete { clip: id.clone() });
    if mode == EditMode::Shuffle {
        let gap = Shift::across(&snap.tempo, &c);
        for o in after(&track_clips(snap, track), c.end(), id) {
            plan.push(Step::Move {
                clip: o.id.clone(),
                start: gap.of(o, -1),
                to: None,
            });
        }
    }
    Ok(plan)
}

/// Split at `at` (snapped in grid mode).
pub fn plan_split(
    snap: &ProjectSnapshot,
    id: &ClipId,
    at: i64,
    mode: EditMode,
    grid: &Grid,
) -> Result<Plan> {
    find(snap, id)?;
    let at = if mode == EditMode::Grid {
        grid.snap(at)
    } else {
        at
    };
    Ok(Plan {
        steps: vec![Step::Split {
            clip: id.clone(),
            at,
        }],
    })
}

/// Nudge clips by `steps` grid steps (A / Q). They move together: if one
/// would go before the song's start, all move only as far as it can.
pub fn plan_nudge(
    snap: &ProjectSnapshot,
    ids: &[ClipId],
    steps: i64,
    mode: EditMode,
    grid: &Grid,
) -> Result<Plan> {
    let all = index(snap);
    let mut chosen = Vec::new();
    for id in ids {
        let (_, c) = all
            .get(id)
            .ok_or_else(|| PlanError::NoSuchClip(id.clone()))?;
        chosen.push(c.clone());
    }
    let Some(first) = chosen.iter().min_by_key(|c| c.start) else {
        return Ok(Plan::default());
    };
    // Where the earliest clip lands decides how far all of them go.
    let target = if mode == EditMode::Grid {
        grid.nudge(first.start, steps)
    } else {
        grid.slide(first.start, steps).0
    };
    let by = Shift::between(&snap.tempo, first.start, target);
    Ok(Plan {
        steps: chosen
            .iter()
            .map(|c| Step::Move {
                clip: c.id.clone(),
                start: by.of(c, 1),
                to: None,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{Meter, NodeKind};

    struct Song {
        p: Project,
        t: NodeId,
        ids: Vec<ClipId>,
        grid: Grid,
    }

    /// Three 1,000-sample clips at 0, 1,000 and 5,000 on one track.
    fn song() -> Song {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let ids = [0, 1_000, 5_000]
            .iter()
            .map(|&s| {
                p.add_clip(
                    t,
                    &Clip {
                        asset: "a".into(),
                        start: s,
                        length: 1_000,
                        offset: 2_000,
                        ..Default::default()
                    },
                )
                .unwrap()
            })
            .collect();
        let grid = Grid::steady(
            crate::Division::Quarter,
            120.0,
            Meter { beats: 4, unit: 4 },
            48_000,
        );
        Song { p, t, ids, grid }
    }

    fn starts(s: &Song) -> Vec<i64> {
        s.ids
            .iter()
            .map(|id| s.p.clip(id).map(|(_, c)| c.start).unwrap_or(-1))
            .collect()
    }

    #[test]
    fn slip_and_grid_moves() {
        let mut s = song();
        plan_move(
            &s.p.snapshot(),
            &s.ids[2],
            30_123,
            None,
            EditMode::Slip,
            &s.grid,
        )
        .unwrap()
        .apply(&mut s.p)
        .unwrap();
        assert_eq!(starts(&s)[2], 30_123);
        plan_move(
            &s.p.snapshot(),
            &s.ids[2],
            30_123,
            None,
            EditMode::Grid,
            &s.grid,
        )
        .unwrap()
        .apply(&mut s.p)
        .unwrap();
        assert_eq!(starts(&s)[2], 24_000);
    }

    #[test]
    fn shuffle_delete_closes_the_gap() {
        let mut s = song();
        plan_delete(&s.p.snapshot(), &s.ids[0], EditMode::Shuffle)
            .unwrap()
            .apply(&mut s.p)
            .unwrap();
        assert_eq!(starts(&s), vec![-1, 0, 4_000]);
        s.p.undo().unwrap();
        assert_eq!(
            starts(&s),
            vec![0, 1_000, 5_000],
            "one undo puts it all back"
        );
    }

    #[test]
    fn shuffle_move_takes_out_and_puts_in() {
        let mut s = song();
        // Drag the first clip to just past the third: the gap closes, and it
        // lands at the end of the last clip.
        plan_move(
            &s.p.snapshot(),
            &s.ids[0],
            5_900,
            None,
            EditMode::Shuffle,
            &s.grid,
        )
        .unwrap()
        .apply(&mut s.p)
        .unwrap();
        assert_eq!(starts(&s), vec![5_000, 0, 4_000]);
    }

    #[test]
    fn shuffle_trims_carry_later_clips() {
        let mut s = song();
        plan_trim(
            &s.p.snapshot(),
            &s.ids[0],
            Edge::End,
            600,
            EditMode::Shuffle,
            &s.grid,
        )
        .unwrap()
        .apply(&mut s.p)
        .unwrap();
        assert_eq!(starts(&s), vec![0, 600, 4_600]);
        plan_trim(
            &s.p.snapshot(),
            &s.ids[1],
            Edge::Start,
            700,
            EditMode::Shuffle,
            &s.grid,
        )
        .unwrap()
        .apply(&mut s.p)
        .unwrap();
        let (_, c) = s.p.clip(&s.ids[1]).unwrap();
        assert_eq!(
            (c.start, c.length, c.offset),
            (600, 900, 2_100),
            "keeps its place, loses its head"
        );
        assert_eq!(starts(&s)[2], 4_500);
    }

    #[test]
    fn edits_that_change_nothing_move_nothing() {
        let s = song();
        let snap = s.p.snapshot();
        let p = plan_trim(&snap, &s.ids[0], Edge::Start, 0, EditMode::Shuffle, &s.grid).unwrap();
        assert_eq!(p.steps.len(), 1, "{p:?}");
        let p = plan_move(&snap, &s.ids[2], 5_000, None, EditMode::Shuffle, &s.grid).unwrap();
        assert!(p.steps.len() <= 2, "{p:?}");
    }

    #[test]
    fn nudges_move_together_and_stop_at_zero() {
        let mut s = song();
        let ids = s.ids.clone();
        plan_nudge(&s.p.snapshot(), &ids[1..], 1, EditMode::Slip, &s.grid)
            .unwrap()
            .apply(&mut s.p)
            .unwrap();
        assert_eq!(starts(&s), vec![0, 25_000, 29_000]);
        plan_nudge(&s.p.snapshot(), &ids, -3, EditMode::Slip, &s.grid)
            .unwrap()
            .apply(&mut s.p)
            .unwrap();
        assert_eq!(
            starts(&s),
            vec![0, 25_000, 29_000],
            "the first clip is already at 0, so none move"
        );
        plan_nudge(&s.p.snapshot(), &ids[1..], -1, EditMode::Grid, &s.grid)
            .unwrap()
            .apply(&mut s.p)
            .unwrap();
        assert_eq!(starts(&s), vec![0, 0, 4_000]);
    }

    #[test]
    fn bad_plans_change_nothing() {
        let mut s = song();
        let before = s.p.snapshot();
        let ghost = ClipId("ghost".into());
        assert!(plan_move(&before, &ghost, 0, None, EditMode::Slip, &s.grid).is_err());
        let bad = Plan {
            steps: vec![
                Step::Move {
                    clip: s.ids[0].clone(),
                    start: 9_000,
                    to: None,
                },
                Step::Trim {
                    clip: s.ids[1].clone(),
                    edge: Edge::Start,
                    at: -5_000,
                },
            ],
        };
        assert!(bad.apply(&mut s.p).is_err());
        assert_eq!(s.p.snapshot(), before, "checked before anything changed");
        let stack = s.p.add_node(None, NodeKind::SummingStack, "Bus").unwrap();
        let before = s.p.snapshot();
        let to_stack = Plan {
            steps: vec![Step::Move {
                clip: s.ids[0].clone(),
                start: 0,
                to: Some(stack),
            }],
        };
        assert!(to_stack.apply(&mut s.p).is_err());
        assert_eq!(s.p.snapshot(), before);
        let _ = s.t;
    }

    #[test]
    fn modes_cycle_and_parse() {
        let mut m = EditMode::Slip;
        for _ in 0..4 {
            assert_eq!(EditMode::parse(m.as_str()), Some(m));
            m = m.next();
        }
        assert_eq!(m, EditMode::Slip);
        assert_eq!(EditMode::parse("ripple"), Some(EditMode::Shuffle));
    }
}
