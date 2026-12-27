//! What counts as a change and what doesn't. That a list is whole and right
//! for any two songs is `bl-commands/tests/sequences.rs`' business.

use super::*;
use crate::{Project, TempoId};

fn song() -> (Project, NodeId, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.add_node(None, NodeKind::AudioTrack, "A").unwrap();
    let b = p.add_node(None, NodeKind::AudioTrack, "B").unwrap();
    for k in 0..4 {
        p.add_clip(a, &audio(k * 96_000, 48_000)).unwrap();
    }
    (p, a, b)
}

fn audio(start: i64, length: i64) -> Clip {
    Clip {
        asset: "x".into(),
        start,
        length,
        offset: 1_000,
        ..Clip::default()
    }
}

fn changes(p: &Project, was: &ProjectSnapshot) -> Vec<What> {
    let found = compare(was, &p.snapshot());
    found.changes.into_iter().map(|c| c.what).collect()
}

fn how(w: &What) -> &[ClipPart] {
    match w {
        What::Clip(c) => &c.how,
        other => panic!("{other:?}"),
    }
}

#[test]
fn another_tempo_is_one_change_and_no_clip_moved() {
    let (mut p, ..) = song();
    let was = p.snapshot();
    p.set_tempo(93.0).unwrap();
    let now = p.snapshot();
    assert_ne!(was.roots[0].clips[1].start, now.roots[0].clips[1].start);
    assert!(matches!(changes(&p, &was)[..], [What::Tempo(_)]));
    // And a change further on.
    p.add_tempo(3_840, 140.0, true).unwrap();
    assert_eq!(changes(&p, &now).len(), 1);
    // A clip moved in the meantime is that and no more.
    let id = now.roots[0].clips[0].id.clone();
    p.move_clip(&id, 24_000, None).unwrap();
    let all = changes(&p, &now);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(how(&all[1]), [ClipPart::Place]);
}

#[test]
fn a_clip_on_another_track_went_there() {
    let (p, a, b) = song();
    let was = p.snapshot();
    let mut now = was.clone();
    let mut clips = was.roots[0].clips.to_vec();
    let mut c = clips.remove(1);
    c.start += 10;
    now.roots[0].clips = clips.into();
    now.roots[1].clips = vec![c].into();
    let there = compare(&was, &now);
    let [one] = &there.changes[..] else {
        panic!("{there:?}");
    };
    assert_eq!(one.on, Owner::Node(b));
    assert_eq!(how(&one.what), [ClipPart::Track, ClipPart::Place]);
    let back = compare(&now, &was);
    assert_eq!(back.changes[0].on, Owner::Node(a));
    // Also to a track that's new, out of one that's gone.
    now.roots.remove(0);
    let gone = compare(&was, &now);
    let moved = gone
        .changes
        .iter()
        .filter(|c| matches!(c.what, What::Clip(_)));
    assert_eq!(moved.count(), 1);
    let Some(What::Node(Both { a: Some(x), .. })) = gone
        .changes
        .iter()
        .map(|c| &c.what)
        .find(|w| matches!(w, What::Node(_)))
    else {
        panic!("{gone:?}");
    };
    assert_eq!(x.node.clips.len(), 3);
}

#[test]
fn which_clip_is_on_top_counts_only_where_they_overlap() {
    let (p, ..) = song();
    let mut was = p.snapshot();
    let mut on = |layers: [i64; 4], apart: i64| {
        let mut clips = was.roots[0].clips.to_vec();
        for (k, c) in clips.iter_mut().enumerate() {
            (c.layer, c.start) = (layers[k], k as i64 * apart);
        }
        was.roots[0].clips = clips.into();
        was.clone()
    };
    let (a, b) = (on([1, 2, 3, 4], 96_000), on([9, 2, 3, 4], 96_000));
    let far = compare(&a, &b);
    assert!(far.is_empty() && far.quiet.len() == 1, "{far:?}");
    let (a, b) = (on([1, 2, 3, 4], 24_000), on([9, 2, 3, 4], 24_000));
    let near = compare(&a, &b);
    assert_eq!(near.changes.len(), 1);
    assert_eq!(how(&near.changes[0].what), [ClipPart::Pile]);
}

/// Whatever a file says, there's a list and it mirrors.
#[test]
fn damaged_songs_are_compared_too() {
    let (p, ..) = song();
    let was = p.snapshot();
    // Two clips with one id, no ids at all, a track that's there twice.
    let mut twice = was.clone();
    let mut clips = was.roots[0].clips.to_vec();
    clips[1].id = clips[0].id.clone();
    clips[2].id = Default::default();
    clips[3].id = Default::default();
    clips[3].start = i64::MAX - 5;
    clips[2].length = i64::MAX;
    twice.roots[0].clips = clips.into();
    twice.roots.push(was.roots[0].clone());
    assert!(compare(&twice, &twice).is_empty());
    let (there, back) = (compare(&was, &twice), compare(&twice, &was));
    assert!(!there.is_empty());
    assert_eq!(there.changes.len(), back.changes.len());
}

#[test]
fn plugins_without_an_id_are_found_by_their_kind() {
    let plugin = |kind: &str, ratio: f64| Insert {
        uid: String::new(),
        ..Insert::new(kind, vec![("ratio".into(), ratio)])
    };
    let (p, ..) = song();
    let (mut was, mut now) = (p.snapshot(), p.snapshot());
    was.roots[0].inserts = vec![plugin("eq", 1.0), plugin("compressor", 2.0)];
    now.roots[0].inserts = vec![
        plugin("compressor", 4.0),
        plugin("eq", 1.0),
        plugin("gate", 1.0),
    ];
    let found = compare(&was, &now);
    let how = found.changes.iter().map(|c| match &c.what {
        What::Plugin(p) => (p.both.added(), p.how.clone()),
        other => panic!("{other:?}"),
    });
    let how: Vec<_> = how.collect();
    assert_eq!(how.len(), 3, "{how:?}");
    let ratio = PluginPart::Param("ratio".into());
    assert_eq!(how.iter().filter(|h| h.1.contains(&ratio)).count(), 1);
    assert_eq!(how.iter().filter(|h| h.0).count(), 1);
}

#[test]
fn a_song_from_before_the_master_had_plugins_reads() {
    let (p, ..) = song();
    let mut j = serde_json::to_value(p.snapshot()).unwrap();
    let o = j.as_object_mut().unwrap();
    o.remove("master_inserts").unwrap();
    let old: ProjectSnapshot = serde_json::from_value(j).unwrap();
    assert!(compare(&old, &p.snapshot()).is_empty());
}

/// The start of the song has one id in every song.
#[test]
fn the_first_tempo_is_changed_never_replaced() {
    let (mut p, ..) = song();
    let was = p.snapshot();
    p.set_tempo(80.0).unwrap();
    let [What::Tempo(t)] = &changes(&p, &was)[..] else {
        panic!();
    };
    let id = |t: &Option<TempoChange>| t.as_ref().map(|t| t.id.clone());
    assert_eq!(id(&t.a), Some(TempoId::start()));
    assert_eq!(id(&t.a), id(&t.b));
}
