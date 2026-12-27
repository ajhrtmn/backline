//! What's bounced, how it goes into the song, and what's refused. That it
//! sounds the same is tested in the engine (tests/cpp/Bouncing.cpp).

use super::*;
use crate::LanePoint;
use proptest::prelude::*;

const S: i64 = 48_000;

fn clip(start: i64, length: i64) -> Clip {
    Clip {
        asset: "a".into(),
        start,
        length,
        ..Clip::default()
    }
}

struct Song {
    p: Project,
    stack: NodeId,
    kick: NodeId,
    snare: NodeId,
    vox: NodeId,
    room: NodeId,
}

/// A stack of two tracks and a track beside it, all sending to a bus.
fn song() -> Song {
    let mut p = Project::new(Some(1)).unwrap();
    let stack = p.add_node(None, NodeKind::SummingStack, "Drums").unwrap();
    let kick = p
        .add_node(Some(stack), NodeKind::AudioTrack, "Kick")
        .unwrap();
    let snare = p
        .add_node(Some(stack), NodeKind::AudioTrack, "Snare")
        .unwrap();
    let vox = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let room = p.add_node(None, NodeKind::AuxTrack, "Room").unwrap();
    for t in [kick, snare, vox] {
        p.add_clip(t, &clip(S, 4 * S)).unwrap();
        p.set_send(t, room, -6.0, false).unwrap();
    }
    Song {
        p,
        stack,
        kick,
        snare,
        vox,
        room,
    }
}

fn file(start: i64) -> Option<Printed> {
    Some(Printed {
        asset: "print".into(),
        start,
        length: 5 * S,
    })
}

fn bounce(p: &mut Project, of: Bounced) -> Result<NodeId> {
    let b = p.plan_bounce(&of)?;
    let files = vec![file(S); b.songs().len()];
    p.bounce(&b, &files, 7)
}

fn why<T: std::fmt::Debug>(r: Result<T>) -> String {
    r.unwrap_err().to_string()
}

fn names(s: &ProjectSnapshot) -> Vec<String> {
    let mark = |n: &NodeSnapshot| if n.active { "" } else { " off" };
    let walk = s.walk();
    walk.iter()
        .map(|(_, n)| format!("{}{}", n.name, mark(n)))
        .collect()
}

#[test]
fn the_new_track_takes_over_what_comes_after_the_inserts() {
    let Song {
        mut p, vox, room, ..
    } = song();
    p.set_fader_db(vox, -7.5).unwrap();
    p.set_pan(vox, 0.25).unwrap();
    p.set_solo(vox, true).unwrap();
    for t in [LaneTarget::Fader, LaneTarget::Send(room)] {
        p.add_lane(vox, &t).unwrap();
        p.add_lane_points(
            vox,
            &t,
            &[LanePoint {
                at: S,
                value: -3.0,
                ..LanePoint::default()
            }],
        )
        .unwrap();
    }
    p.set_lane_off(vox, &LaneTarget::Fader, true).unwrap();
    let new = bounce(&mut p, Bounced::Whole(vox)).unwrap();
    let s = p.snapshot();
    let (was, now) = (s.find(vox).unwrap(), s.find(new).unwrap());
    assert_eq!(
        names(&s),
        ["Drums", "Kick", "Snare", "Vox off", "Vox (bounced)", "Room"]
    );
    assert_eq!((now.fader_db, now.pan, now.solo), (-7.5, 0.25, true));
    assert_eq!(now.sends, was.sends);
    assert_eq!(now.lanes.len(), 2);
    let bare = |l: &Lane| (l.target.clone(), l.off, l.points.len());
    assert!(now.lanes.iter().map(bare).eq(was.lanes.iter().map(bare)));
    assert!(was.hidden && !now.hidden);
    assert_eq!((now.clips.len(), now.clips[0].start), (1, S));
    assert_eq!(was.clips.len(), 1, "nothing is deleted");
}

#[test]
fn one_undo_takes_a_bounce_back_and_redo_does_it_again() {
    let Song { mut p, stack, .. } = song();
    let before = p.snapshot();
    bounce(&mut p, Bounced::Whole(stack)).unwrap();
    let after = p.snapshot();
    assert!(p.undo().unwrap());
    assert_eq!(p.snapshot(), before);
    assert!(p.redo().unwrap());
    assert_eq!(p.snapshot(), after);
}

#[test]
fn a_version_of_the_song_before_it_is_marked_with_the_bounce() {
    let Song { mut p, vox, .. } = song();
    let before = p.snapshot();
    bounce(&mut p, Bounced::Whole(vox)).unwrap();
    let [v] = &p.versions()[..] else { panic!() };
    assert_eq!(v.name, "Before bouncing \u{201c}Vox\u{201d}");
    assert_eq!(v.bounced.as_deref(), Some("print"));
    let id = v.id.clone();
    assert_eq!(p.snapshot_at(&id).unwrap().roots, before.roots);
    p.restore_version(&id, 8).unwrap();
    assert_eq!(p.snapshot().roots, before.roots);
    assert_eq!(p.versions().len(), 2, "and the mark is still there");
    assert!(p.versions().iter().any(|v| v.bounced.is_some()));
}

#[test]
fn what_a_stacks_tracks_send_elsewhere_gets_a_track_of_its_own() {
    let Song {
        mut p, stack, room, ..
    } = song();
    let b = p.plan_bounce(&Bounced::Whole(stack)).unwrap();
    assert_eq!(b.names(&p.snapshot()), ["Drums (bounced)", "Drums to Room"]);
    bounce(&mut p, Bounced::Whole(stack)).unwrap();
    let s = p.snapshot();
    let all = [
        "Drums off",
        "Kick",
        "Snare",
        "Drums (bounced)",
        "Drums to Room",
        "Vox",
        "Room",
    ];
    assert_eq!(names(&s), all);
    assert_eq!(s.roots[2].output, Output::Bus(room));
}

#[test]
fn a_track_that_keys_a_plugin_elsewhere_goes_on_keying_it() {
    let Song {
        mut p,
        stack,
        kick,
        snare,
        vox,
        room,
    } = song();
    p.add_insert(room, None, "comp", &[]).unwrap();
    p.set_insert_sidechain(room, 0, Some(kick)).unwrap();
    let key = |p: &Project| {
        p.snapshot().find(room).unwrap().inserts[0]
            .sidechain
            .unwrap()
    };

    let new = bounce(&mut p, Bounced::Whole(kick)).unwrap();
    assert_eq!(key(&p), new, "a track's own bounce has its fader");
    p.undo().unwrap();

    bounce(&mut p, Bounced::Whole(stack)).unwrap();
    let s = p.snapshot();
    let k = s.find(key(&p)).unwrap();
    assert_eq!((k.name.as_str(), k.mute), ("Kick (key)", true));
    p.undo().unwrap();

    let some = why(p.plan_bounce(&Bounced::Range(kick, 0, 2 * S)));
    assert!(some.contains("listens to \"Kick\""), "{some}");
    assert!(p.plan_bounce(&Bounced::Range(snare, 0, 2 * S)).is_ok());
    assert!(p.plan_bounce(&Bounced::Whole(vox)).is_ok());
}

#[test]
fn a_range_is_cut_out_and_muted_and_the_rest_plays_on() {
    let Song { mut p, vox, .. } = song();
    let new = bounce(&mut p, Bounced::Range(vox, 2 * S, 3 * S)).unwrap();
    let s = p.snapshot();
    let old = s.find(vox).unwrap();
    let mut cut: Vec<_> = old
        .clips
        .iter()
        .map(|c| (c.start / S, c.end() / S, c.muted))
        .collect();
    cut.sort_unstable();
    assert_eq!(cut, [(1, 2, false), (2, 3, true), (3, 5, false)]);
    assert!(old.active && !old.hidden);
    assert_eq!(s.find(new).unwrap().sends, old.sends);
}

#[test]
fn clips_are_muted_and_one_track_at_a_time() {
    let Song {
        mut p, vox, kick, ..
    } = song();
    let id = |p: &Project, n| p.snapshot().find(n).unwrap().clips[0].id.clone();
    let (a, b) = (id(&p, vox), id(&p, kick));
    let two = why(p.plan_bounce(&Bounced::Clips(vec![a.clone(), b])));
    assert!(two.contains("one track at a time"), "{two}");
    bounce(&mut p, Bounced::Clips(vec![a])).unwrap();
    assert!(p.snapshot().find(vox).unwrap().clips[0].muted);
}

#[test]
fn a_bounce_of_a_bounce_counts_on() {
    let Song { mut p, vox, .. } = song();
    let one = bounce(&mut p, Bounced::Whole(vox)).unwrap();
    let two = bounce(&mut p, Bounced::Whole(one)).unwrap();
    let three = bounce(&mut p, Bounced::Whole(two)).unwrap();
    let s = p.snapshot();
    assert_eq!(s.find(three).unwrap().name, "Vox (bounced 3)");
    assert_eq!(again("a (b", "bounced"), "a (b (bounced)");
    assert_eq!(again("(bounced)", "bounced"), "(bounced) (bounced)");
    let many = format!("x (bounced {})", u32::MAX);
    assert_eq!(again(&many, "bounced"), many);
}

#[test]
fn what_cant_be_bounced_says_why_and_changes_nothing() {
    let Song {
        mut p, stack, vox, ..
    } = song();
    let empty = p.add_node(None, NodeKind::SummingStack, "Empty").unwrap();
    let vca = p.add_node(None, NodeKind::VcaTrack, "VCA").unwrap();
    let bare = p.add_node(None, NodeKind::AudioTrack, "Bare").unwrap();
    let gone = NodeId {
        peer: 9,
        counter: 9,
    };
    let before = p.snapshot();
    for (of, says) in [
        (Bounced::Whole(empty), "no tracks in it"),
        (Bounced::Whole(vca), "no sound of its own"),
        (Bounced::Whole(bare), "nothing to hear"),
        (Bounced::Whole(gone), "9"),
        (Bounced::Clips(vec![]), "which clips"),
        (Bounced::Range(vox, 5, 5), "select a stretch"),
        (Bounced::Range(vox, 9, 5), "select a stretch"),
        (Bounced::Range(vox, i64::MIN, 0), "select a stretch"),
        (
            Bounced::Range(vox, 40 * S, i64::MAX),
            "nothing to hear there",
        ),
    ] {
        let said = why(p.plan_bounce(&of));
        assert!(said.contains(says), "{of:?}: {said}");
    }
    let b = p.plan_bounce(&Bounced::Whole(stack)).unwrap();
    assert!(why(p.bounce(&b, &[None, None], 1)).contains("silent"));
    assert!(p.bounce(&b, &[file(0)], 1).is_err());
    assert_eq!(p.snapshot(), before);
    p.set_active(vox, false).unwrap();
    assert!(why(p.plan_bounce(&Bounced::Whole(vox))).contains("switched off"));
}

#[test]
fn a_song_that_changed_meanwhile_is_left_as_it_is() {
    let Song {
        mut p, vox, kick, ..
    } = song();
    let b = p.plan_bounce(&Bounced::Whole(vox)).unwrap();
    p.set_clips_muted(&[p.snapshot().find(vox).unwrap().clips[0].id.clone()], true)
        .unwrap();
    let changed = p.snapshot();
    assert!(why(p.bounce(&b, &[file(0)], 1)).contains("changed while"));
    assert_eq!(p.snapshot(), changed);
    p.undo().unwrap();
    // What it isn't made of can change: its fader, its name, other tracks.
    p.set_fader_db(vox, -20.0).unwrap();
    p.rename(vox, "Voice").unwrap();
    p.set_mute(kick, true).unwrap();
    let new = p.bounce(&b, &[file(0)], 1).unwrap();
    let s = p.snapshot();
    let new = s.find(new).unwrap();
    assert_eq!(
        (new.name.as_str(), new.fader_db),
        ("Voice (bounced)", -20.0)
    );
}

#[test]
fn a_mute_inside_a_stack_is_in_its_print_and_its_own_isnt() {
    let Song {
        mut p, stack, kick, ..
    } = song();
    p.set_mute(kick, true).unwrap();
    p.set_mute(stack, true).unwrap();
    let b = p.plan_bounce(&Bounced::Whole(stack)).unwrap();
    let print = b.songs().next().unwrap();
    assert!(print.find(kick).unwrap().mute);
    assert!(!print.find(stack).unwrap().mute);
    let new = bounce(&mut p, Bounced::Whole(stack)).unwrap();
    assert!(p.snapshot().find(new).unwrap().mute);
}

#[test]
fn a_solo_inside_a_stack_is_kept_by_the_new_track() {
    let Song {
        mut p, stack, kick, ..
    } = song();
    p.set_solo(kick, true).unwrap();
    let new = bounce(&mut p, Bounced::Whole(stack)).unwrap();
    assert!(p.snapshot().find(new).unwrap().solo);
}

#[test]
fn a_stack_freezes_as_one_or_track_by_track() {
    let Song {
        mut p,
        stack,
        kick,
        snare,
        room,
        ..
    } = song();
    let s = p.snapshot();
    assert_eq!(freezes_as(&s, stack), [kick, snare], "they send to Room");
    assert_eq!(freezes_as(&s, room), []);
    for t in [kick, snare] {
        p.remove_send(t, room).unwrap();
    }
    assert_eq!(freezes_as(&p.snapshot(), stack), [stack]);
    p.plan_freeze(stack).unwrap();
    let folder = p.add_node(None, NodeKind::FolderStack, "F").unwrap();
    p.move_node(stack, Some(folder), None).unwrap();
    assert_eq!(freezes_as(&p.snapshot(), folder), [stack]);
}

#[test]
fn a_stacks_freeze_is_out_of_date_once_anything_in_it_is_changed() {
    let Song {
        mut p,
        stack,
        kick,
        snare,
        room,
        vox,
    } = song();
    for t in [kick, snare] {
        p.remove_send(t, room).unwrap();
    }
    p.set_frozen(stack, Some(("f", 6 * S))).unwrap();
    let fresh = |p: &Project| {
        let s = p.snapshot();
        crate::freeze::is_fresh(&s, s.find(stack).unwrap())
    };
    assert!(fresh(&p));
    p.set_fader_db(stack, -9.0).unwrap();
    p.set_mute(stack, true).unwrap();
    p.set_fader_db(vox, -9.0).unwrap();
    p.rename(kick, "BD").unwrap();
    assert!(fresh(&p), "none of that is in it");
    type Edit = fn(&mut Project, NodeId, NodeId);
    let edits: [Edit; 5] = [
        |p, kick, _| p.set_fader_db(kick, -3.0).unwrap(),
        |p, kick, _| p.set_mute(kick, true).unwrap(),
        |p, kick, _| p.set_solo(kick, true).unwrap(),
        |p, kick, room| p.set_send(kick, room, 0.0, false).unwrap(),
        |p, kick, _| p.delete_node(kick).unwrap(),
    ];
    for (i, edit) in edits.iter().enumerate() {
        edit(&mut p, kick, room);
        assert!(!fresh(&p), "edit {i}");
        p.undo().unwrap();
        assert!(fresh(&p), "edit {i} taken back");
    }
}

#[test]
fn a_track_that_plays_elsewhere_isnt_heard_in_its_stacks_print() {
    let Song {
        mut p,
        stack,
        kick,
        snare,
        room,
        ..
    } = song();
    p.set_output(kick, Output::Bus(room)).unwrap();
    // It's needed: the snare's plugin listens to it.
    p.add_insert(snare, None, "comp", &[]).unwrap();
    p.set_insert_sidechain(snare, 0, Some(kick)).unwrap();
    let b = p.plan_bounce(&Bounced::Whole(stack)).unwrap();
    let print = b.songs().next().unwrap();
    let Output::Bus(there) = print.find(kick).unwrap().output else {
        panic!("it would be heard in the stack");
    };
    assert_eq!(print.find(there).unwrap().fader_db, f64::NEG_INFINITY);
}

#[test]
fn a_route_to_a_bus_thats_gone_isnt_in_the_way() {
    let Song {
        mut p, vox, room, ..
    } = song();
    p.set_output(vox, Output::Bus(room)).unwrap();
    p.add_lane(vox, &LaneTarget::Send(room)).unwrap();
    p.delete_node(room).unwrap();
    let new = bounce(&mut p, Bounced::Whole(vox)).unwrap();
    let s = p.snapshot();
    let n = s.find(new).unwrap();
    assert!(n.sends.is_empty() && n.lanes.is_empty());
}

#[test]
fn a_bus_is_bounced_unless_what_feeds_it_goes_elsewhere_too() {
    let Song {
        mut p, vox, room, ..
    } = song();
    let hall = p.add_node(None, NodeKind::AuxTrack, "Hall").unwrap();
    p.set_output(vox, Output::Bus(hall)).unwrap();
    let elsewhere = !p.snapshot().find(vox).unwrap().sends.is_empty();
    if !elsewhere {
        p.set_send(vox, room, -6.0, false).unwrap();
    }
    let said = why(p.plan_bounce(&Bounced::Whole(hall)));
    assert!(said.contains("elsewhere"), "{said}");
    p.remove_send(vox, room).unwrap();
    p.set_solo(vox, true).unwrap();
    let new = bounce(&mut p, Bounced::Whole(hall)).unwrap();
    let s = p.snapshot();
    assert!(s.find(new).unwrap().solo, "heard as the bus was");
    assert!(!s.find(hall).unwrap().active);
}

#[test]
fn what_a_soloed_stack_plays_elsewhere_is_soloed_too() {
    let mut p = Project::new(Some(1)).unwrap();
    let band = p.add_node(None, NodeKind::SummingStack, "Band").unwrap();
    let bus = p.add_node(None, NodeKind::AuxTrack, "Bus").unwrap();
    let verb = p.add_node(None, NodeKind::AuxTrack, "Verb").unwrap();
    for (name, routed) in [("Kick", true), ("Snare", false)] {
        let t = p.add_node(Some(band), NodeKind::AudioTrack, name).unwrap();
        let clip = Clip {
            asset: "a".into(),
            length: S,
            ..Clip::default()
        };
        p.add_clip(t, &clip).unwrap();
        match routed {
            true => p.set_output(t, Output::Bus(bus)).unwrap(),
            false => p.set_send(t, verb, 0.0, false).unwrap(),
        }
    }
    p.set_solo(band, true).unwrap();
    bounce(&mut p, Bounced::Whole(band)).unwrap();
    let s = p.snapshot();
    let to = |bus| {
        s.roots
            .iter()
            .find(|n| n.output == Output::Bus(bus))
            .unwrap()
    };
    assert!(to(bus).solo, "the bus was heard");
    assert!(!to(verb).solo, "what's only sent to isn't, in a solo");
}

#[test]
fn whats_sent_from_a_solo_to_a_bus_thats_heard_is_heard() {
    let mut p = Project::new(Some(1)).unwrap();
    let band = p.add_node(None, NodeKind::SummingStack, "Band").unwrap();
    let guitars = p
        .add_node(Some(band), NodeKind::FolderStack, "Guitars")
        .unwrap();
    let lead = p
        .add_node(Some(guitars), NodeKind::AudioTrack, "Lead")
        .unwrap();
    let clip = Clip {
        asset: "a".into(),
        length: S,
        ..Clip::default()
    };
    p.add_clip(lead, &clip).unwrap();
    // It plays through the band, and is sent there too.
    p.set_send(lead, band, -7.0, false).unwrap();
    p.set_solo(lead, true).unwrap();
    bounce(&mut p, Bounced::Whole(guitars)).unwrap();
    let s = p.snapshot();
    let quiet = crate::silenced(&s);
    let off = |n: &NodeSnapshot| n.id == guitars || n.id == lead;
    for (i, (_, n)) in s
        .walk()
        .into_iter()
        .enumerate()
        .filter(|(_, (_, n))| !off(n))
    {
        assert!(!quiet[i], "{} is silent", n.name);
    }
}

#[test]
fn whats_sent_to_a_stack_in_a_frozen_one_is_in_its_bounce() {
    let mut p = Project::new(Some(1)).unwrap();
    let band = p.add_node(None, NodeKind::SummingStack, "Band").unwrap();
    let drums = p
        .add_node(Some(band), NodeKind::SummingStack, "Drums")
        .unwrap();
    let kick = p
        .add_node(Some(drums), NodeKind::AudioTrack, "Kick")
        .unwrap();
    let bass = p
        .add_node(Some(band), NodeKind::AudioTrack, "Bass")
        .unwrap();
    for t in [kick, bass] {
        let clip = Clip {
            asset: "a".into(),
            length: S,
            ..Clip::default()
        };
        p.add_clip(t, &clip).unwrap();
    }
    p.set_send(bass, drums, -8.0, true).unwrap();
    p.set_frozen(band, Some(("f", S))).unwrap();
    let b = p.plan_bounce(&Bounced::Whole(drums)).unwrap();
    let print = b.songs().next().unwrap();
    assert!(print.find(bass).is_some(), "its send is part of the drums");
}

#[test]
fn a_solo_counts_in_the_print_also_on_what_plays_elsewhere() {
    let mut p = Project::new(Some(1)).unwrap();
    let band = p.add_node(None, NodeKind::FolderStack, "Band").unwrap();
    let bus = p.add_node(None, NodeKind::AuxTrack, "Bus").unwrap();
    let kick = p
        .add_node(Some(band), NodeKind::AudioTrack, "Kick")
        .unwrap();
    let snare = p
        .add_node(Some(band), NodeKind::AudioTrack, "Snare")
        .unwrap();
    for t in [kick, snare] {
        let clip = Clip {
            asset: "a".into(),
            length: S,
            ..Clip::default()
        };
        p.add_clip(t, &clip).unwrap();
    }
    p.set_output(snare, Output::Bus(bus)).unwrap();
    p.set_solo(snare, true).unwrap();
    let b = p.plan_bounce(&Bounced::Whole(band)).unwrap();
    let print = b.songs().next().unwrap();
    let quiet = crate::silenced(print);
    let at = print.walk().iter().position(|(_, n)| n.id == kick).unwrap();
    assert!(
        quiet.get(at) == Some(&true),
        "silent in the song, so in the print"
    );
}

/// Found by the nightly's random songs (seed 25085): the engine doesn't play
/// what goes to a bus that's muted or off, nor what that sends elsewhere.
#[test]
fn whats_sent_by_a_track_whose_own_bus_is_silent_isnt_in_a_print() {
    let quiet = |change: &dyn Fn(&mut Project, NodeId, NodeId)| {
        let mut s = song();
        let bus = s.p.add_node(None, NodeKind::AuxTrack, "Bus").unwrap();
        let last = s.p.add_node(None, NodeKind::AuxTrack, "Last").unwrap();
        s.p.set_output(s.vox, Output::Bus(bus)).unwrap();
        s.p.set_output(bus, Output::Bus(last)).unwrap();
        change(&mut s.p, bus, last);
        let b = s.p.plan_bounce(&Bounced::Whole(s.room)).unwrap();
        let print = b.songs().next().unwrap().clone();
        let find = |id| print.walk().iter().any(|(_, n)| n.id == id && n.mute);
        assert!(!find(s.kick), "it plays elsewhere");
        find(s.vox)
    };
    assert!(!quiet(&|_, _, _| {}));
    assert!(quiet(&|p, bus, _| p.set_mute(bus, true).unwrap()));
    assert!(quiet(&|p, bus, _| p.set_active(bus, false).unwrap()));
    assert!(quiet(&|p, _, last| p.set_mute(last, true).unwrap()));
}

#[test]
fn a_folder_isnt_sent_to_a_bus() {
    let Song {
        mut p, stack, room, ..
    } = song();
    let folder = p.add_node(None, NodeKind::FolderStack, "F").unwrap();
    assert!(why(p.set_output(folder, Output::Bus(room))).contains("folder"));
    p.set_output(folder, Output::Bus(stack)).unwrap();
}

#[test]
fn hiding_is_one_undo_step_and_changes_nothing_else() {
    let Song { mut p, vox, .. } = song();
    let before = p.snapshot();
    p.set_hidden(vox, true).unwrap();
    assert!(p.snapshot().find(vox).unwrap().hidden);
    p.undo().unwrap();
    assert_eq!(p.snapshot(), before);
    p.redo().unwrap();
    p.set_hidden(vox, false).unwrap();
    assert_eq!(p.snapshot(), before);
}

/// Any stacks, routes, mutes and solos.
type Numbers = (Vec<(u8, usize, u8)>, Vec<(usize, usize, u8)>);

fn any_song() -> impl Strategy<Value = Numbers> {
    let nodes = prop::collection::vec((0u8..5, 0usize..9, any::<u8>()), 1..10);
    let wires = prop::collection::vec((0usize..10, 0usize..10, 0u8..4), 0..14);
    (nodes, wires)
}

fn built(nodes: &[(u8, usize, u8)], wires: &[(usize, usize, u8)]) -> (Project, Vec<NodeId>) {
    let mut p = Project::new(Some(1)).unwrap();
    let mut ids: Vec<NodeId> = Vec::new();
    for (kind, inside, flags) in nodes {
        let kind = match kind {
            0 => NodeKind::SummingStack,
            1 => NodeKind::FolderStack,
            2 => NodeKind::AuxTrack,
            _ => NodeKind::AudioTrack,
        };
        let parent = ids.get(*inside).copied().filter(|_| flags & 1 == 0);
        let made = p
            .add_node(parent, kind, "n")
            .or_else(|_| p.add_node(None, kind, "n"));
        let id = made.unwrap();
        if kind.holds_clips() {
            p.add_clip(id, &clip(i64::from(*flags) * 100, S)).unwrap();
        }
        // Refused for some kinds: then it's as it was.
        let _ = p.set_mute(id, flags & 6 == 6);
        let _ = p.set_solo(id, flags & 24 == 24);
        let _ = p.set_active(id, flags & 224 != 224);
        ids.push(id);
    }
    for (a, b, how) in wires {
        let (Some(&a), Some(&b)) = (ids.get(*a), ids.get(*b)) else {
            continue;
        };
        let _ = match how {
            0 => p.set_output(a, Output::Bus(b)),
            1 | 2 => p.set_send(a, b, -3.0, *how == 1),
            _ => p
                .add_insert(a, None, "c", &[])
                .and_then(|_| p.set_insert_sidechain(a, 0, Some(b))),
        };
    }
    (p, ids)
}

/// Every id once, and every wire has an end.
fn is_whole(s: &ProjectSnapshot) {
    let walk = s.walk();
    let ids: std::collections::HashSet<NodeId> = walk.iter().map(|(_, n)| n.id).collect();
    assert_eq!(ids.len(), walk.len(), "a node twice");
    for (_, n) in &walk {
        if let Output::Bus(b) = n.output {
            assert!(ids.contains(&b), "an output to nowhere");
        }
        assert!(
            n.sends.iter().all(|x| ids.contains(&x.to)),
            "a send to nowhere"
        );
        for t in n.lanes.iter().map(|l| &l.target) {
            assert!(!matches!(t, LaneTarget::Send(to) if !ids.contains(to)));
        }
        let ids: std::collections::HashSet<_> = n.clips.iter().map(|c| &c.id).collect();
        assert_eq!(ids.len(), n.clips.len(), "a clip twice");
    }
}

proptest! {
    #[test]
    fn any_bounce_of_any_song_goes_in_and_comes_out_whole(
        (nodes, wires) in any_song(),
        which in 0usize..10,
        range in proptest::option::of((0i64..60_000, 0i64..60_000)),
    ) {
        let (mut p, ids) = built(&nodes, &wires);
        let id = ids[which % ids.len()];
        let of = match range {
            Some((a, b)) => Bounced::Range(id, a, b),
            None => Bounced::Whole(id),
        };
        let before = p.snapshot();
        if let Ok(song) = p.plan_freeze(id) {
            is_whole(&song);
        }
        if let Ok(b) = p.plan_bounce(&of) {
            b.songs().for_each(is_whole);
            let files = vec![file(0); b.songs().len()];
            let new = p.bounce(&b, &files, 1).unwrap();
            prop_assert!(p.plan_bounce(&Bounced::Whole(new)).is_ok());
            prop_assert!(p.undo().unwrap());
        }
        prop_assert_eq!(p.snapshot(), before);
    }
}
