//! Finished recordings on their way into the song.

use super::*;
use bl_record::Piece;
use std::path::Path;

fn bundle(d: &Path) -> (ProjectBundle, NodeId) {
    let mut b = ProjectBundle::create(d.join("Song.backline"), "Song", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Lead: Vox")
        .unwrap();
    (b, t)
}

/// As the recorder leaves it: files in `Recording`, and a journal.
fn recorded(b: &ProjectBundle, tracks: &[NodeId], rate: u32, passes: Vec<Pass>) -> Recording {
    let folder = b.recording_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let files = b.name_takes(tracks).unwrap().into_iter().map(|f| {
        let path = folder.join(safe_file_name(&f.name)).with_extension("wav");
        std::fs::write(&path, format!("{} {}", f.name, f.node)).unwrap();
        Taken {
            hash: bl_assets::hash_file(&path).unwrap(),
            path,
            node: f.node,
            name: f.name,
            frames: 1,
            flaws: Default::default(),
        }
    });
    let journal = folder.join("x.recording");
    std::fs::write(&journal, "x").unwrap();
    Recording {
        rate,
        date: String::new(),
        time: String::new(),
        note: String::new(),
        files: files.collect(),
        passes,
        lost: 0,
        problem: None,
        journal,
        held: None,
    }
}

fn pass(number: u32, pos: i64, offset: i64, length: i64, cut: bool) -> Pass {
    Pass {
        number,
        pieces: vec![Piece {
            pos,
            offset,
            length,
            since: 0,
        }],
        cut,
    }
}

fn empty(d: &Path) -> bool {
    std::fs::read_dir(d).unwrap().count() == 0
}

#[test]
fn each_pass_is_a_take_the_newest_whole_one_plays_and_undo_takes_one_step() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let passes = vec![
        pass(1, 1_000, 0, 9_000, false),
        pass(2, 1_000, 9_000, 9_000, false),
        pass(3, 1_000, 18_000, 6_000, true),
    ];
    let rec = recorded(&b, &[t], 48_000, passes.clone());
    let got = b.add_recording(rec).unwrap();
    assert_eq!(
        got.says(),
        "Recorded 3 takes on \"Lead: Vox take 01\": \"Take 1, pass 2\" plays"
    );
    assert!(empty(&b.recording_folder()));
    assert!(b.folder().verify().is_empty());
    let s = b.project().snapshot();
    let n = &s.roots[0];
    assert_eq!((n.clips.len(), n.takes.len()), (1, 3));
    assert_eq!((n.clips[0].start, n.clips[0].offset), (1_000, 9_000));
    assert!(b.project_mut().undo().unwrap());
    let s = b.project().snapshot();
    assert!(s.roots[0].clips.is_empty() && s.roots[0].takes.is_empty());

    // The next is number 2, and a last pass of a few samples is dropped.
    let mut scrap = passes;
    scrap[2].pieces[0].length = 40;
    let rec = recorded(&b, &[t], 48_000, scrap);
    assert_eq!(rec.files[0].name, "Lead: Vox take 02");
    assert_eq!(b.add_recording(rec).unwrap().takes, 2);
    // On its own it's all there is, so it's kept.
    let rec = recorded(&b, &[t], 48_000, vec![pass(1, 5, 0, 40, true)]);
    let got = b.add_recording(rec).unwrap();
    assert_eq!(got.says(), "Recorded \"Lead: Vox take 03\"");
}

#[test]
fn a_recording_at_another_rate_lands_on_the_songs_samples() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let passes = vec![
        pass(1, 44_100, 0, 44_100, false),
        pass(2, 44_100, 44_100, 44_100, false),
    ];
    let rec = recorded(&b, &[t], 44_100, passes);
    b.add_recording(rec).unwrap();
    for (i, take) in b.project().snapshot().roots[0].takes.iter().enumerate() {
        let c = &take.clips[0];
        let at = (c.start, c.length, c.offset);
        assert_eq!(at, (48_000, 48_000, i as i64 * 48_000));
    }
}

#[test]
fn a_track_that_is_gone_gets_a_new_one_and_nothing_recorded_leaves_nothing() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let rec = recorded(&b, &[t], 48_000, vec![pass(1, 0, 0, 9_000, true)]);
    b.project_mut().delete_node(t).unwrap();
    let got = b.add_recording(rec).unwrap();
    assert!(
        got.says().ends_with("so it has a new one"),
        "{}",
        got.says()
    );
    let t = b.project().snapshot().roots[0].clone();
    assert_eq!((&*t.name, t.clips.len()), ("Lead: Vox", 1));

    let rec = recorded(&b, &[t.id], 48_000, Vec::new());
    assert_eq!(b.add_recording(rec).unwrap().says(), "Nothing was recorded");
    assert!(empty(&b.recording_folder()));
}

#[test]
fn takes_are_numbered_past_those_still_being_written() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let twin = b.project_mut();
    let twin = twin
        .add_node(None, NodeKind::AudioTrack, "LEAD: vox")
        .unwrap();
    let names = |b: &ProjectBundle| -> Vec<String> {
        let all = b.name_takes(&[t, twin]).unwrap();
        all.into_iter().map(|f| f.name).collect()
    };
    assert_eq!(names(&b), ["Lead: Vox take 01", "LEAD: vox take 02"]);
    recorded(&b, &[t, twin], 48_000, Vec::new());
    assert_eq!(names(&b), ["Lead: Vox take 03", "LEAD: vox take 04"]);
    let stack = b.project_mut();
    let stack = stack.add_node(None, NodeKind::SummingStack, "S").unwrap();
    assert!(b.name_takes(&[stack]).is_err());
}

#[test]
fn a_file_that_went_missing_loses_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let other = b.project_mut();
    let other = other.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
    let rec = recorded(&b, &[t, other], 48_000, vec![pass(1, 0, 0, 9_000, true)]);
    std::fs::remove_file(&rec.files[1].path).unwrap();
    assert!(b.add_recording(rec.clone()).is_err());
    let s = b.project().snapshot();
    assert!(s.walk().iter().all(|(_, n)| n.clips.is_empty()));
    assert!(rec.journal.exists(), "it can be offered again");
    assert_eq!(
        b.folder().manifest().assets.len(),
        1,
        "what was moved is known"
    );
}

/// Cut short by a crash, and put right after another Alternate was opened.
#[test]
fn a_recording_comes_into_the_alternate_it_was_made_in() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let id = b.new_alternate("Radio edit", None, false, 1).unwrap();
    let how = Listening {
        rate: 48_000,
        channels: 1,
        hears: vec![Hears {
            first: 0,
            channels: 1,
        }],
        ..Listening::default()
    };
    let note = b.plan_recording(&[t], how).unwrap().note;
    assert!(read_note(&note).0.is_some());
    let again = |b: &mut ProjectBundle| {
        let mut rec = recorded(b, &[t], 48_000, vec![pass(1, 0, 0, 9_000, true)]);
        rec.note.clone_from(&note);
        b.add_recording(rec).unwrap()
    };
    let takes = |b: &ProjectBundle| b.project().snapshot().roots[0].clips.len();
    b.close().unwrap();
    // Not opened yet this time.
    let mut b = ProjectBundle::open(d.path().join("Song.backline"), None)
        .unwrap()
        .0;
    b.switch_alternate("song").unwrap();
    b.close().unwrap();
    let mut b = ProjectBundle::open(d.path().join("Song.backline"), None)
        .unwrap()
        .0;
    let says = again(&mut b).says();
    assert_eq!(says, "Recorded \"Lead: Vox take 01\" in \"Radio edit\"");
    assert_eq!(takes(&b), 0);
    b.switch_alternate(&id).unwrap();
    assert_eq!(takes(&b), 1);
    // It was removed: into the one that's open rather than nowhere.
    b.remove_alternate(&id).unwrap();
    assert_eq!(again(&mut b).says(), "Recorded \"Lead: Vox take 02\"");
    assert_eq!(takes(&b), 1);
}

#[test]
fn a_note_from_before_alternates_is_the_songs_time() {
    let map = TempoMap::steady(90.0, Default::default(), 48_000);
    let old = serde_json::to_string(&map).unwrap();
    assert_eq!(read_note(&old), (Some(map), None));
    assert_eq!(read_note("{\"alternate\":3}"), (None, None));
}

#[test]
fn what_was_too_loud_is_said_and_kept_with_the_recording_but_not_what_nobody_took() {
    let d = tempfile::tempdir().unwrap();
    let (mut b, t) = bundle(d.path());
    let mut rec = recorded(&b, &[t], 44_100, vec![pass(1, 0, 10_000, 50_000, false)]);
    let flaw = |what, from| bl_record::Flaw {
        what,
        from,
        frames: 100,
    };
    rec.files[0].flaws = vec![
        flaw(Fault::Clipped, 500), // before the punch
        flaw(Fault::Clipped, 20_000),
        flaw(Fault::Dropout, 30_000),
    ];
    let said = b.add_recording(rec).unwrap().says();
    assert!(said.contains("too loud in one place"), "{said}");
    assert!(said.contains("dropped out in one place"), "{said}");
    let root = b.root().to_owned();
    b.save().unwrap();
    b.close().unwrap();
    let (b, _) = ProjectBundle::open(root, Some(2)).unwrap();
    let a = b.folder().manifest().assets.values().next().unwrap();
    assert_eq!((a.flaws.rate, a.flaws.places.len()), (44_100, 3));
}
