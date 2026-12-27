use super::*;
use crate::{NodeId, NodeKind};
use proptest::prelude::*;

fn name(n: u64) -> String {
    format!("{n:064x}")
}

fn patch(from: i64, length: i64, layer: i64) -> Patch {
    Patch {
        from,
        length,
        file: name(layer as u64),
        layer,
    }
}

fn song() -> (Project, NodeId, ClipId) {
    let mut p = Project::new(Some(1)).unwrap();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let c = Clip {
        asset: "a".into(),
        length: 10_000,
        offset: 500,
        ..Default::default()
    };
    let id = p.add_clip(t, &c).unwrap();
    (p, t, id)
}

fn of(p: &Project, id: &ClipId) -> Patches {
    p.clip(id).unwrap().1.patches
}

#[test]
fn a_patch_is_one_undo_step_and_nothing_else_about_the_clip_changes() {
    let (mut p, _, id) = song();
    let before = p.clip(&id).unwrap().1;
    p.patch_clip(&id, 700, 20, &name(1)).unwrap();
    let now = p.clip(&id).unwrap().1;
    assert_eq!(
        now.patches.all(),
        [patch(700, 20, 0)].map(|q| Patch { file: name(1), ..q })
    );
    let bare = Clip {
        patches: Patches::default(),
        ..now
    };
    assert_eq!(bare, before);
    assert!(p.undo().unwrap());
    assert_eq!(p.clip(&id).unwrap().1, before);
    assert!(p.redo().unwrap());
    assert_eq!(of(&p, &id).all().len(), 1);
}

#[test]
fn a_cut_a_loop_a_trim_and_a_copy_keep_the_patches() {
    let (mut p, t, id) = song();
    p.patch_clip(&id, 700, 20, &name(1)).unwrap();
    let was = of(&p, &id);
    let right = p.split_clip(&id, 4_000).unwrap();
    assert_eq!((of(&p, &id), of(&p, &right)), (was.clone(), was.clone()));
    p.loop_clip(&right, 40_000).unwrap();
    p.trim_clip(&id, crate::Edge::Start, 100).unwrap();
    assert_eq!((of(&p, &id), of(&p, &right)), (was.clone(), was.clone()));
    let c = p.clip(&id).unwrap().1;
    let copy = p.add_clip(t, &c).unwrap();
    assert_eq!(of(&p, &copy), was);
}

#[test]
fn the_newest_is_heard_and_one_it_hides_altogether_goes() {
    let (mut p, _, id) = song();
    p.patch_clip(&id, 100, 50, &name(1)).unwrap();
    p.patch_clip(&id, 120, 10, &name(2)).unwrap();
    let now = of(&p, &id);
    let heard: Vec<_> = now
        .heard_in(0, 1_000)
        .map(|(h, q)| (h.from, h.to, q.file.clone()))
        .collect();
    let (one, two) = (name(1), name(2));
    assert_eq!(
        heard,
        [(100, 120, one.clone()), (120, 130, two), (130, 150, one)]
    );
    p.patch_clip(&id, 90, 100, &name(3)).unwrap();
    assert_eq!(of(&p, &id).all().len(), 1);
}

#[test]
fn taking_patches_out_leaves_the_others_and_says_how_many_went() {
    let (mut p, _, id) = song();
    for k in 0..5 {
        p.patch_clip(&id, k * 100, 10, &name(k as u64)).unwrap();
    }
    assert_eq!(p.unpatch_clip(&id, 109, 201).unwrap(), 2);
    assert_eq!(p.unpatch_clip(&id, 110, 300).unwrap(), 0);
    let left: Vec<_> = of(&p, &id).all().iter().map(|q| q.from).collect();
    assert_eq!(left, [0, 300, 400]);
    assert!(p.undo().unwrap());
    assert_eq!(of(&p, &id).all().len(), 5);
}

#[test]
fn two_peoples_patches_are_both_kept() {
    let (mut p, _, id) = song();
    let bytes = p.save().unwrap();
    let mut q = Project::load(&bytes, Some(2)).unwrap();
    p.patch_clip(&id, 100, 10, &name(1)).unwrap();
    q.patch_clip(&id, 900, 10, &name(2)).unwrap();
    p.import(&q.save().unwrap()).unwrap();
    assert_eq!(of(&p, &id).all().len(), 2);
}

#[test]
fn a_patch_that_makes_no_sense_is_refused_and_one_in_a_damaged_song_is_left_out() {
    let (mut p, t, id) = song();
    for (from, length, file) in [
        (-1, 10, name(1)),
        (0, 0, name(1)),
        (0, MAX_PATCH_FRAMES + 1, name(1)),
        (i64::MAX, 1, name(1)),
        (0, 10, "../../etc/passwd".into()),
        (0, 10, "A".repeat(64)),
    ] {
        assert!(p.patch_clip(&id, from, length, &file).is_err());
    }
    assert!(of(&p, &id).is_empty());
    let keys = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
    let notes = p
        .add_clip(
            keys,
            &Clip {
                length: 100,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(p.patch_clip(&notes, 0, 10, &name(1)).is_err());
    let _ = t;
    let good = patch(5, 6, 7);
    let mut v = loro::LoroMapValue::default();
    let m = v.make_mut();
    m.insert(good.key(), LoroValue::I64(7));
    m.insert(format!("patch/+5/6/{}", name(7)), LoroValue::I64(1));
    m.insert(format!("patch/05/6/{}", name(7)), LoroValue::I64(1));
    m.insert(format!("patch/5/6/{}", name(8)), LoroValue::Bool(true));
    m.insert("patch/5/6/../x".into(), LoroValue::I64(1));
    m.insert("patch/".into(), LoroValue::Null);
    assert_eq!(Patches::read(&v).all(), [good]);
}

#[test]
fn a_kept_render_a_freeze_and_compare_know_a_patch_from_none() {
    let (mut p, t, id) = song();
    let sound = |p: &Project| {
        let mut s = String::new();
        crate::write_sound(&p.snapshot(), &mut s).unwrap();
        s
    };
    let was = p.snapshot();
    let (before, frozen) = (
        sound(&p),
        crate::freeze::fingerprint(&was, was.find(t).unwrap()),
    );
    p.patch_clip(&id, 700, 20, &name(1)).unwrap();
    let now = p.snapshot();
    assert_ne!(sound(&p), before);
    assert_ne!(
        crate::freeze::fingerprint(&now, now.find(t).unwrap()),
        frozen
    );
    assert!(!crate::compare(&was, &now).is_empty());
    p.undo().unwrap();
    assert_eq!(sound(&p), before);
}

#[test]
fn drawing_one_more_costs_as_much_in_the_song_with_a_thousand_there() {
    let (mut p, _, id) = song();
    let long = |p: &Project| p.save().unwrap().len();
    for k in 0..1_000 {
        p.patch_clip(&id, k * 8, 4, &name(k as u64)).unwrap();
    }
    let before = long(&p);
    for k in 0..50 {
        p.patch_clip(&id, 20_000 + k * 8, 4, &name(k as u64))
            .unwrap();
    }
    let each = (long(&p) - before) / 50;
    assert!(each < 400, "{each} bytes a patch");
}

proptest! {
    /// Against the plain way: for every frame, the highest patch there is.
    #[test]
    fn whats_heard_is_the_highest_patch_at_every_frame(
        all in prop::collection::vec((0i64..60, 1i64..30), 0..14),
        (a, b) in (0i64..90, 0i64..90),
    ) {
        let all: Vec<Patch> = all.iter().enumerate().map(|(k, &(f, l))| patch(f, l, k as i64)).collect();
        let set = Patches::new(all.clone());
        let mut got = vec![None; 100];
        let mut last = a;
        for (h, p) in set.heard_in(a, b) {
            prop_assert!(h.from >= last && h.from < h.to && h.to <= b);
            last = h.to;
            got[h.from as usize..h.to as usize].fill(Some(p.layer));
        }
        for at in 0..100 {
            let top = all.iter().filter(|p| (p.from..p.end()).contains(&at)).map(|p| p.layer).max();
            prop_assert_eq!(got[at as usize], top.filter(|_| (a..b).contains(&at)));
        }
    }
}
