//! Property tests for the project model.
//!
//! - Any edits by several collaborators, exchanged in any order, converge to
//!   the same project, and the scope tree stays well formed.
//! - The loader never panics, whatever bytes it is given.

use bl_model::{Clip, LanePoint, LaneTarget, NodeId, NodeKind, Project, ProjectSnapshot};
use proptest::prelude::*;
use std::collections::HashSet;

const PEERS: usize = 3;

#[derive(Debug, Clone)]
enum Op {
    Add { parent: Option<usize>, kind: u8 },
    Move { node: usize, parent: Option<usize> },
    Delete { node: usize },
    Rename { node: usize, name: String },
    Fader { node: usize, db: f64 },
    Mute { node: usize, on: bool },
    Clip { node: usize, start: i64 },
    Points { node: usize, at: i64, value: f64 },
    Unlane { node: usize },
    Undo,
    Redo,
}

#[derive(Debug, Clone)]
enum Step {
    /// A peer makes an edit.
    Edit { peer: usize, op: Op },
    /// One peer's updates reach another.
    Sync { from: usize, to: usize },
}

fn op() -> impl Strategy<Value = Op> {
    let idx = 0usize..12;
    prop_oneof![
        3 => (proptest::option::of(idx.clone()), 0u8..6).prop_map(|(parent, kind)| Op::Add { parent, kind }),
        2 => (idx.clone(), proptest::option::of(idx.clone())).prop_map(|(node, parent)| Op::Move { node, parent }),
        1 => idx.clone().prop_map(|node| Op::Delete { node }),
        1 => (idx.clone(), "[a-zA-Z ]{0,8}").prop_map(|(node, name)| Op::Rename { node, name }),
        1 => (idx.clone(), -60.0f64..12.0).prop_map(|(node, db)| Op::Fader { node, db }),
        1 => (idx.clone(), any::<bool>()).prop_map(|(node, on)| Op::Mute { node, on }),
        1 => (idx.clone(), 0i64..1_000_000).prop_map(|(node, start)| Op::Clip { node, start }),
        1 => (idx.clone(), 0i64..1_000_000, -99.0f64..12.0).prop_map(|(node, at, value)| Op::Points { node, at, value }),
        1 => idx.clone().prop_map(|node| Op::Unlane { node }),
        1 => Just(Op::Undo),
        1 => Just(Op::Redo),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => (0..PEERS, op()).prop_map(|(peer, op)| Step::Edit { peer, op }),
        1 => (0..PEERS, 0..PEERS).prop_map(|(from, to)| Step::Sync { from, to }),
    ]
}

const KINDS: [NodeKind; 6] = [
    NodeKind::SummingStack,
    NodeKind::FolderStack,
    NodeKind::AudioTrack,
    NodeKind::InstrumentTrack,
    NodeKind::AuxTrack,
    NodeKind::VcaTrack,
];

/// Node ids as this peer currently sees them, depth first.
fn ids(p: &Project) -> Vec<NodeId> {
    p.snapshot().walk().into_iter().map(|(_, n)| n.id).collect()
}

fn pick(ids: &[NodeId], i: usize) -> Option<NodeId> {
    (!ids.is_empty()).then(|| ids[i % ids.len()])
}

/// Apply an edit. Edits the model rejects (a track as a parent, a deleted
/// node) are fine: they must simply leave the project unchanged.
fn apply(p: &mut Project, op: &Op) {
    let ids = ids(p);
    let _ = match op {
        Op::Add { parent, kind } => {
            let parent = parent.and_then(|i| pick(&ids, i));
            p.add_node(parent, KINDS[*kind as usize % KINDS.len()], "n")
                .map(|_| ())
        }
        Op::Move { node, parent } => match pick(&ids, *node) {
            Some(n) => p.move_node(n, parent.and_then(|i| pick(&ids, i)), None),
            None => Ok(()),
        },
        Op::Delete { node } => pick(&ids, *node).map_or(Ok(()), |n| p.delete_node(n)),
        Op::Rename { node, name } => pick(&ids, *node).map_or(Ok(()), |n| p.rename(n, name)),
        Op::Fader { node, db } => pick(&ids, *node).map_or(Ok(()), |n| p.set_fader_db(n, *db)),
        Op::Mute { node, on } => pick(&ids, *node).map_or(Ok(()), |n| p.set_mute(n, *on)),
        Op::Clip { node, start } => pick(&ids, *node).map_or(Ok(()), |n| {
            p.add_clip(
                n,
                &Clip {
                    asset: "a-test".into(),
                    start: *start,
                    length: 4800,
                    offset: 0,
                    gain_db: 0.0,
                    ..Default::default()
                },
            )
            .map(|_| ())
        }),
        Op::Points { node, at, value } => pick(&ids, *node).map_or(Ok(()), |n| {
            let points = [LanePoint::new(*at, *value)];
            p.add_lane_points(n, &LaneTarget::Fader, &points)
                .map(|_| ())
        }),
        Op::Unlane { node } => {
            pick(&ids, *node).map_or(Ok(()), |n| p.remove_lane(n, &LaneTarget::Fader))
        }
        Op::Undo => p.undo().map(|_| ()),
        Op::Redo => p.redo().map(|_| ()),
    };
}

fn sync(peers: &mut [Project], from: usize, to: usize) {
    if from == to {
        return;
    }
    let bytes = peers[from].export_updates().unwrap();
    peers[to].import(&bytes).unwrap();
}

/// The scope tree is well formed: every node appears once, and only stacks
/// have children.
fn assert_well_formed(s: &ProjectSnapshot) {
    let mut seen = HashSet::new();
    for (_, n) in s.walk() {
        assert!(seen.insert(n.id), "node {} appears twice", n.id);
        if !n.kind.is_scope() {
            assert!(n.children.is_empty(), "{:?} {} has children", n.kind, n.id);
        }
        if !n.kind.holds_clips() {
            assert!(n.clips.is_empty(), "{:?} {} has clips", n.kind, n.id);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn collaborators_always_converge(steps in proptest::collection::vec(step(), 1..60)) {
        let base = Project::new(Some(100)).unwrap().save().unwrap();
        let mut peers: Vec<Project> = (0..PEERS)
            .map(|i| Project::load(&base, Some(i as u64 + 1)).unwrap())
            .collect();

        for s in &steps {
            match s {
                Step::Edit { peer, op } => apply(&mut peers[*peer], op),
                Step::Sync { from, to } => sync(&mut peers, *from, *to),
            }
            for p in &peers {
                assert_well_formed(&p.snapshot());
            }
        }

        // Everyone hears from everyone.
        for from in 0..PEERS {
            for to in 0..PEERS {
                sync(&mut peers, from, to);
            }
        }

        let first = peers[0].snapshot();
        assert_well_formed(&first);
        for p in &peers[1..] {
            prop_assert_eq!(&p.snapshot(), &first);
        }

        // And the converged project survives a save/load round trip.
        let reloaded = Project::load(&peers[0].save().unwrap(), Some(9)).unwrap();
        prop_assert_eq!(reloaded.snapshot(), first);
    }

    #[test]
    fn loader_never_panics_on_random_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let _ = Project::load(&bytes, Some(1));
    }

    #[test]
    fn loader_never_panics_on_damaged_projects(flips in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..16),
                                                cut in any::<usize>()) {
        let mut bytes = bl_model::demo_project(Some(1)).unwrap().save().unwrap();
        for (at, v) in flips {
            let i = at % bytes.len();
            bytes[i] ^= v | 1;
        }
        bytes.truncate(cut % (bytes.len() + 1));
        let _ = Project::load(&bytes, Some(2));
    }
}

/// Every value the app can see from a snapshot is within the model's limits,
/// whatever the document holds.
fn assert_sane(s: &ProjectSnapshot) -> Result<(), TestCaseError> {
    use bl_model::limits::*;
    prop_assert!((SAMPLE_RATE_MIN..=SAMPLE_RATE_MAX).contains(&s.sample_rate));
    prop_assert!((TEMPO_MIN..=TEMPO_MAX).contains(&s.tempo.start_bpm()));
    for (depth, n) in s.walk() {
        prop_assert!(depth < MAX_DEPTH);
        prop_assert!((FADER_MIN_DB..=FADER_MAX_DB).contains(&n.fader_db));
        prop_assert!((-1.0..=1.0).contains(&n.pan));
        prop_assert!(n.name.chars().count() <= NAME_MAX_CHARS);
        for c in n.clips.iter() {
            prop_assert!(c.length > 0 && c.start >= 0 && c.offset >= 0);
            prop_assert!(c.gain_db.abs() <= CLIP_GAIN_MAX_DB);
        }
    }
    Ok(())
}

proptest! {
    /// A real saved song with bytes damaged at random either fails to load or
    /// loads into something sane that saves again.
    #[test]
    fn damaged_songs_load_sanely_or_not_at_all(
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        cut in proptest::option::of(any::<prop::sample::Index>()),
    ) {
        let mut bytes = bl_model::demo_project(Some(1)).unwrap().save().unwrap();
        for (i, b) in &flips {
            let i = i.index(bytes.len());
            bytes[i] ^= b | 1;
        }
        if let Some(c) = cut {
            bytes.truncate(c.index(bytes.len()));
        }
        if let Ok(p) = Project::load(&bytes, Some(9)) {
            assert_sane(&p.snapshot())?;
            let _ = p.save();
        }
    }

    /// Updates from a "collaborator" that are garbage never crash the merge.
    #[test]
    fn garbage_updates_never_crash_import(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let mut p = bl_model::demo_project(Some(1)).unwrap();
        let _ = p.import(&bytes);
        assert_sane(&p.snapshot())?;
    }
}
