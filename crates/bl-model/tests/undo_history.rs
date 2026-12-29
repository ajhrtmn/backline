//! Undo goes back through a song's whole history, stage by stage, and Redo
//! forward again: whatever was deleted or restored on the way.

use bl_model::{
    Block, Bounced, Clip, ClipId, LanePoint, LaneTarget, LineShape, NodeId, NodeKind, NodeSnapshot,
    Printed, Project, Strip, Written, WrittenSpan,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Do {
    Add(usize),
    Clip(usize, i64),
    Unclip(usize),
    Split(usize),
    Gain(usize, i8),
    Carry(usize, usize),
    Delete(usize),
    Fader(usize, i8),
    Insert(usize),
    Send(usize, usize),
    Move(usize, usize),
    Keep(usize),
    Swap(usize, usize),
    Tempo(u8),
    /// Points at this place and the next in the track's lane for this.
    Points(usize, u8, i64),
    MovePoint(usize, u8, i64),
    Unlane(usize, u8),
    LaneOff(usize, u8),
    /// Moves written into two tracks' lanes at once, this many points each.
    Write(usize, usize, u8, i64, usize),
    /// A clip moved with a stretch of its track's lane, as one.
    Follow(usize, i64, usize),
    /// Bounced, all of it or from here on.
    Bounce(usize, Option<i64>),
    Hide(usize),
    Mark(i64, i64),
    /// A stretch of the song taken elsewhere, copied or left out, with all
    /// that's in it.
    Arrange(u8, i64, i64, i64),
    Save,
    Restore(usize),
    Undo,
    Redo,
}

fn any_do() -> impl Strategy<Value = Do> {
    let (n, m) = (0usize..9, 0usize..9);
    let two = (n.clone(), m);
    prop_oneof![
        3 => n.clone().prop_map(Do::Add),
        6 => (n.clone(), 0i64..9).prop_map(|(n, s)| Do::Clip(n, s)),
        2 => (0usize..99).prop_map(Do::Unclip),
        1 => (0usize..99).prop_map(Do::Split),
        1 => (0usize..99, -9i8..9).prop_map(|(c, d)| Do::Gain(c, d)),
        1 => (0usize..99, n.clone()).prop_map(|(c, n)| Do::Carry(c, n)),
        5 => n.clone().prop_map(Do::Delete),
        1 => (n.clone(), -20i8..6).prop_map(|(n, d)| Do::Fader(n, d)),
        1 => n.clone().prop_map(Do::Insert),
        1 => two.clone().prop_map(|(a, b)| Do::Send(a, b)),
        3 => two.clone().prop_map(|(a, b)| Do::Move(a, b)),
        1 => n.clone().prop_map(Do::Keep),
        1 => two.prop_map(|(a, b)| Do::Swap(a, b)),
        1 => (60u8..200).prop_map(Do::Tempo),
        3 => (n.clone(), 0u8..3, 0i64..9).prop_map(|(n, l, q)| Do::Points(n, l, q)),
        2 => (n.clone(), 0u8..3, 0i64..9).prop_map(|(n, l, q)| Do::MovePoint(n, l, q)),
        1 => (n.clone(), 0u8..3).prop_map(|(n, l)| Do::Unlane(n, l)),
        1 => (n.clone(), 0u8..3).prop_map(|(n, l)| Do::LaneOff(n, l)),
        2 => (n.clone(), n.clone(), 0u8..3, 0i64..9, 0usize..150)
            .prop_map(|(a, b, l, q, many)| Do::Write(a, b, l, q, many)),
        2 => (0usize..99, 0i64..9, 0usize..90).prop_map(|(c, q, many)| Do::Follow(c, q, many)),
        2 => (n.clone(), proptest::option::of(0i64..9)).prop_map(|(n, q)| Do::Bounce(n, q)),
        1 => n.clone().prop_map(Do::Hide),
        1 => (0i64..9, 1i64..4).prop_map(|(a, n)| Do::Mark(a, n)),
        4 => (0u8..4, 0i64..9, 1i64..4, 0i64..5)
            .prop_map(|(what, a, n, d)| Do::Arrange(what, a, n, d)),
        4 => Just(Do::Save),
        5 => n.prop_map(Do::Restore),
        2 => Just(Do::Undo),
        1 => Just(Do::Redo),
    ]
}

fn setting(l: u8) -> LaneTarget {
    match l {
        0 => LaneTarget::Fader,
        1 => LaneTarget::Mute,
        _ => LaneTarget::plugin("1@1", "gain"),
    }
}

/// A stretch from this quarter on with so many points, parts of shapes and
/// all: more than a few are kept packed.
fn written(strip: NodeId, l: u8, q: i64, many: usize) -> Written {
    let from = q * bl_model::GRAINS_PER_QUARTER;
    let point = |i: usize| LanePoint {
        shape: LineShape::ALL[i % 6],
        part: i.is_multiple_of(3).then_some([0.25, 0.5]),
        ..LanePoint::new(from + i as i64 * 1_000_003, (i % 7) as f64)
    };
    Written {
        strip: Strip::Node(strip),
        target: setting(l),
        spans: vec![WrittenSpan {
            from,
            to: from + 4 * bl_model::GRAINS_PER_QUARTER,
            points: (0..many).map(point).collect(),
        }],
    }
}

/// Somebody at a song.
struct Person {
    p: Project,
    now: i64,
    alone: bool,
}

impl Person {
    fn new(peer: u64) -> Person {
        let p = Project::new(Some(peer)).unwrap();
        Person {
            p,
            now: 1_000,
            alone: true,
        }
    }

    fn song(&self) -> Vec<NodeSnapshot> {
        self.p.snapshot().roots.clone()
    }

    fn node(&self, i: usize, kind: Option<NodeKind>) -> Option<NodeId> {
        let s = self.p.snapshot();
        let all = s.walk();
        let all: Vec<_> = all.iter().map(|n| n.1).collect();
        let of_kind = |n: &&&NodeSnapshot| kind.is_none_or(|k| n.kind == k);
        let all: Vec<_> = all.iter().filter(of_kind).collect();
        (!all.is_empty()).then(|| all[i % all.len()].id)
    }

    fn track(&self, i: usize) -> Option<NodeId> {
        self.node(i, Some(NodeKind::AudioTrack))
    }

    fn clip(&self, i: usize) -> Option<Clip> {
        let s = self.p.snapshot();
        let all = s.walk();
        let all: Vec<&Clip> = all.iter().flat_map(|n| n.1.clips.iter()).collect();
        (!all.is_empty()).then(|| all[i % all.len()].clone())
    }

    fn id(&self, i: usize) -> Option<ClipId> {
        self.clip(i).map(|c| c.id)
    }

    fn arrange(&mut self, blocks: &[Block]) -> bl_model::Result<()> {
        let a = self.p.arrangement(blocks)?;
        self.p.arrange(&a, |p| {
            p.arrange_clips(&a)?;
            p.arrange_takes(&a)?;
            let mut all = Vec::new();
            for (_, n) in a.song().walk() {
                for l in n.lanes.iter() {
                    // The points only: how a line is cut is bl-edit's.
                    let grain = |t: i64| t.saturating_mul(bl_model::GRAINS_PER_TICK);
                    let mut now = Vec::new();
                    for (x, y, at, copy) in a
                        .landings()
                        .iter()
                        .filter_map(|l| Some((l.of?.0, l.of?.1, l.at, l.copy)))
                    {
                        let here = l.points.iter();
                        let here = here.filter(|p| (grain(x)..grain(y)).contains(&p.at));
                        now.extend(here.map(|p| LanePoint {
                            id: if copy {
                                Default::default()
                            } else {
                                p.id.clone()
                            },
                            at: p.at + grain(at) - grain(x),
                            ..p.clone()
                        }));
                    }
                    all.push((Strip::Node(n.id), l.target.clone(), now));
                }
            }
            p.rewrite_lanes(&all)?;
            p.arrange_tempo(&a)?;
            p.arrange_meters(&a)?;
            p.arrange_sections(&a)
        })
    }

    /// Some of these are refused, as they should be.
    fn carry_out(&mut self, d: &Do) -> Option<()> {
        self.now += 1_000;
        match *d {
            Do::Add(i) => {
                let kind = [NodeKind::FolderStack, NodeKind::AudioTrack][(i % 3).min(1)];
                self.p.add_node(None, kind, &format!("N{i}")).ok()?;
            }
            Do::Clip(n, s) => {
                let c = Clip {
                    asset: "a".into(),
                    start: s * 48_000,
                    length: 24_000,
                    ..Clip::default()
                };
                let n = self.track(n)?;
                self.p.add_clip(n, &c).ok()?;
            }
            Do::Unclip(c) => self.p.delete_clip(&self.id(c)?).ok()?,
            Do::Split(c) => {
                let c = self.clip(c)?;
                self.p.split_clip(&c.id, c.start + c.length / 2).ok()?;
            }
            Do::Gain(c, db) => {
                let c = self.id(c)?;
                self.p.set_clip_gain(&c, f64::from(db)).ok()?;
            }
            Do::Carry(c, n) => {
                let (c, n) = (self.clip(c)?, self.track(n)?);
                self.p.move_clip(&c.id, c.start + 7, Some(n)).ok()?;
            }
            Do::Delete(n) => {
                let n = self.node(n, None)?;
                self.p.delete_node(n).unwrap();
            }
            Do::Fader(n, db) => {
                let n = self.node(n, None)?;
                self.p.set_fader_db(n, f64::from(db)).unwrap();
            }
            Do::Insert(n) => {
                let n = self.node(n, None)?;
                let set = [("gain_db".to_string(), 1.0)];
                self.p.add_insert(n, None, "utility", &set).ok()?;
            }
            Do::Send(a, b) => {
                let (a, b) = (self.track(a)?, self.node(b, None)?);
                self.p.set_send(a, b, -6.0, false).ok()?;
            }
            Do::Move(a, b) => {
                let (a, b) = (
                    self.node(a, None)?,
                    self.node(b, Some(NodeKind::FolderStack)),
                );
                self.p.move_node(a, b, None).ok()?;
            }
            Do::Keep(n) => {
                let n = self.track(n)?;
                self.p.keep_playlist(n, None).ok()?;
            }
            Do::Swap(n, t) => {
                let n = self.track(n)?;
                let s = self.p.snapshot();
                let takes = &s.find(n)?.takes;
                let t = (!takes.is_empty()).then(|| takes[t % takes.len()].id.clone());
                self.p.swap_playlist(n, t.as_ref()).ok()?;
            }
            Do::Tempo(bpm) => self.p.set_tempo(f64::from(bpm)).ok()?,
            Do::Points(n, l, q) => {
                let n = self.track(n)?;
                let at = |q: i64| LanePoint::new(q * bl_model::GRAINS_PER_QUARTER, q as f64);
                let points = [at(q), at(q + 1)];
                self.p.add_lane_points(n, &setting(l), &points).ok()?;
            }
            Do::MovePoint(n, l, q) => {
                let n = self.track(n)?;
                let lanes = self.p.lanes_of(n).unwrap();
                let points = &bl_model::find_lane(&lanes, &setting(l))?.points;
                let moved = LanePoint {
                    at: q * bl_model::GRAINS_PER_QUARTER + 5,
                    shape: LineShape::Stairs,
                    ..points.get(q as usize % points.len().max(1))?.clone()
                };
                self.p.edit_lane_points(n, &setting(l), &[moved]).ok()?;
            }
            Do::Write(a, b, l, q, many) => {
                let (a, b) = (self.track(a)?, self.track(b)?);
                let all = [written(a, l, q, many), written(b, 0, q + 1, many / 2)];
                self.p.write_lanes(&all).ok()?;
            }
            Do::Follow(c, q, many) => {
                let id = self.id(c)?;
                let s = self.p.snapshot();
                let has = |n: &NodeSnapshot| n.clips.iter().any(|c| c.id == id);
                let n = s.walk().into_iter().find(|(_, n)| has(n))?.1.id;
                self.p
                    .together(|p| {
                        p.move_clip(&id, q * 48_000, None)?;
                        p.write_lanes(&[written(n, 0, q, many)])
                    })
                    .ok()?;
            }
            Do::Unlane(n, l) => {
                let n = self.track(n)?;
                self.p.remove_lane(n, &setting(l)).ok()?;
            }
            Do::LaneOff(n, l) => {
                let n = self.track(n)?;
                let lanes = self.p.lanes_of(n).unwrap();
                let off = bl_model::find_lane(&lanes, &setting(l))?.off;
                self.p.set_lane_off(n, &setting(l), !off).ok()?;
            }
            Do::Bounce(n, from) => {
                let n = self.node(n, None)?;
                let of = match from {
                    Some(q) => Bounced::Range(n, q * 12_000, i64::MAX),
                    None => Bounced::Whole(n),
                };
                let b = self.p.plan_bounce(&of).ok()?;
                let file = Printed {
                    asset: "b".into(),
                    start: 0,
                    length: 48_000,
                };
                let files = vec![Some(file); b.songs().len()];
                self.p.bounce(&b, &files, self.now).ok()?;
            }
            Do::Hide(n) => {
                let n = self.node(n, None)?;
                let hidden = self.p.snapshot().find(n)?.hidden;
                self.p.set_hidden(n, !hidden).ok()?;
            }
            Do::Mark(a, n) => {
                self.p.add_section(a * 960, (a + n) * 960, "S", 1).ok()?;
            }
            Do::Arrange(what, a, n, d) => {
                let (a, b, c) = (a * 960, (a + n) * 960, (a + n + d) * 960);
                let old = |from, to| Block::Old { from, to };
                let blocks = match what {
                    0 => vec![old(0, b), old(a, b), old(b, Block::END)],
                    1 => vec![old(0, a), old(b, Block::END)],
                    2 => vec![
                        old(0, a),
                        Block::Empty { length: b - a },
                        old(a, Block::END),
                    ],
                    _ => vec![old(0, a), old(b, c), old(a, b), old(c, Block::END)],
                };
                self.arrange(&blocks).ok()?;
            }
            Do::Save => {
                self.p.save_version("v", self.now).unwrap();
            }
            Do::Restore(i) => {
                let all = self.p.versions();
                if all.is_empty() {
                    return None;
                }
                let id = all[i % all.len()].id.clone();
                let mut was = self.p.snapshot_at(&id).unwrap().roots;
                self.p.restore_version(&id, self.now).unwrap();
                let mut now = self.song();
                if !self.alone {
                    in_order(&mut was);
                    in_order(&mut now);
                }
                assert_eq!(now, was, "not as it was at the Version");
            }
            Do::Undo => {
                self.p.undo().ok()?;
            }
            Do::Redo => {
                self.p.redo().ok()?;
            }
        }
        Some(())
    }
}

/// Tracks two people added to one place at the same time have no order of
/// their own, and a restore may turn them round (docs/testing.md, Known gaps).
fn in_order(nodes: &mut [NodeSnapshot]) {
    nodes.sort_by_key(|n| format!("{:?}", n.id));
    for n in nodes {
        in_order(&mut n.children);
    }
}

/// What a song has looked like, and where in that it is now.
struct Stages {
    all: Vec<Vec<NodeSnapshot>>,
    at: usize,
}

impl Stages {
    /// Undo (or Redo) until the song looks different, and see that it's the
    /// stage it should be. `false` when there's nothing left to undo.
    fn go(&mut self, me: &mut Person, back: bool) -> Result<bool, String> {
        let what = format!("{} from {}", if back { "undo" } else { "redo" }, self.at);
        loop {
            let did = if back { me.p.undo() } else { me.p.redo() };
            let did = did.map_err(|e| format!("{what}: {e}"))?;
            let now = me.song();
            if now == self.all[self.at] {
                if did {
                    continue;
                }
                let end = if back { 0 } else { self.all.len() - 1 };
                return if self.at == end {
                    Ok(false)
                } else {
                    Err(format!("{what}: nothing left to do"))
                };
            }
            let to = if back {
                self.at.checked_sub(1)
            } else {
                Some(self.at + 1)
            };
            let should = to.and_then(|i| self.all.get(i));
            if should != Some(&now) {
                return Err(format!("{what}:\n{now:?}\nnot\n{should:?}"));
            }
            self.at = to.unwrap();
            return Ok(true);
        }
    }
}

fn back_and_forth(steps: &[Do]) -> Result<(), String> {
    let mut me = Person::new(1);
    let mut s = Stages {
        all: vec![me.song()],
        at: 0,
    };
    for d in steps {
        match d {
            Do::Undo => {
                s.go(&mut me, true)?;
            }
            Do::Redo => {
                s.go(&mut me, false)?;
            }
            d => {
                let before = me.p.export_updates().unwrap();
                me.carry_out(d);
                if me.p.export_updates().unwrap() == before {
                    continue;
                }
                // Something new: what was undone can't be redone any more.
                s.all.truncate(s.at + 1);
                let now = me.song();
                if s.all[s.at] != now {
                    s.all.push(now);
                    s.at += 1;
                }
            }
        }
    }
    for _ in 0..2 {
        while s.go(&mut me, true)? {}
        while s.go(&mut me, false)? {}
    }
    // Somebody who opens it now has the same song.
    let again = Project::load(&me.p.save().unwrap(), Some(9)).unwrap();
    if again.snapshot().roots != me.song() {
        return Err("another song when it's opened again".into());
    }
    // Going through its Versions shows each as going to it does, once.
    let mut walk = again.walk_versions().unwrap();
    let mut seen = Default::default();
    while let Some(next) = walk.next(&mut seen) {
        let (v, there) = next.unwrap();
        if there != me.p.snapshot_at(&v.id).unwrap() {
            return Err(format!("{} is another song on the way through", v.name));
        }
    }
    Ok(())
}

/// Loro can't undo an edit inside a track somebody else has deleted since
/// (docs/testing.md, Known gaps). It says so, and the song stays as it is.
fn all_the_way(me: &mut Person, back: bool) -> Result<(), TestCaseError> {
    loop {
        let before = me.song();
        match if back { me.p.undo() } else { me.p.redo() } {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(_) => {
                prop_assert_eq!(me.song(), before);
                return Ok(());
            }
        }
    }
}

/// The one the nightly found: the track came back without the clip, and every
/// Undo after that failed.
#[test]
fn a_track_deleted_before_a_restore_comes_back_with_its_clips() {
    let steps = [
        Do::Add(1),
        Do::Clip(0, 0),
        Do::Save,
        Do::Clip(0, 3),
        Do::Fader(0, -6),
        Do::Delete(0),
        Do::Restore(0),
    ];
    back_and_forth(&steps).unwrap();
}

#[test]
fn a_restore_is_one_undo_and_one_redo() {
    let mut me = Person::new(1);
    for d in [
        Do::Add(1),
        Do::Add(2),
        Do::Save,
        Do::Clip(0, 0),
        Do::Clip(1, 0),
        Do::Delete(0),
        Do::Delete(0),
    ] {
        me.carry_out(&d).unwrap();
    }
    let (then, id) = (me.song(), me.p.versions()[0].id.clone());
    me.p.restore_version(&id, 99_000).unwrap();
    let restored = me.song();
    assert_eq!(restored.len(), 2);
    for _ in 0..3 {
        assert!(me.p.undo().unwrap());
        assert_eq!(me.song(), then);
        assert!(me.p.redo().unwrap());
        assert_eq!(me.song(), restored);
    }
}

/// Somebody else's edit can leave nothing to undo of half a restore: the
/// Undo mustn't take back what was done before it too.
#[test]
fn undoing_a_restore_somebody_else_has_edited_stops_there() {
    let mut me = Person::new(1);
    for d in [
        Do::Add(1),
        Do::Add(2),
        Do::Save,
        Do::Fader(1, -9),
        Do::Clip(0, 0),
        Do::Delete(0),
    ] {
        me.carry_out(&d).unwrap();
    }
    let id = me.p.versions()[0].id.clone();
    me.p.restore_version(&id, 99_000).unwrap();
    let mut you = Project::load(&me.p.save().unwrap(), Some(2)).unwrap();
    let first = me.song()[0].id;
    you.delete_node(first).unwrap();
    me.p.import(&you.export_updates().unwrap()).unwrap();
    assert!(me.p.undo().unwrap());
    let song = me.song();
    assert_eq!(song.len(), 1, "{song:?}");
    assert_eq!(
        song[0].fader_db, -9.0,
        "as before the restore, not before that"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn undo_and_redo_go_through_the_same_stages(steps in prop::collection::vec(any_do(), 1..24)) {
        back_and_forth(&steps).map_err(TestCaseError::fail)?;
    }

    /// Two people at one song, restoring and undoing: once each has heard
    /// from the other they have the same one.
    #[test]
    fn two_people_can_restore_and_undo_at_one_song(
        steps in prop::collection::vec((any::<bool>(), any_do(), 0u8..4), 1..24),
    ) {
        let mut a = Person::new(1);
        a.carry_out(&Do::Add(1));
        let b = Project::load(&a.p.save().unwrap(), Some(2)).unwrap();
        let mut b = Person { p: b, now: 500_000, alone: false };
        a.alone = false;
        let tell = |from: &Person, to: &mut Person| {
            to.p.import(&from.p.export_updates().unwrap()).unwrap();
        };
        for (mine, d, talk) in &steps {
            if *mine { a.carry_out(d); } else { b.carry_out(d); }
            if *talk == 0 { tell(&a, &mut b); }
            if *talk == 1 { tell(&b, &mut a); }
        }
        for _ in 0..2 {
            tell(&a, &mut b);
            tell(&b, &mut a);
            prop_assert_eq!(a.song(), b.song());
            all_the_way(&mut a, true)?;
            all_the_way(&mut b, true)?;
            all_the_way(&mut a, false)?;
        }
    }
}
