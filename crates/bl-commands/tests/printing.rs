//! Bouncing and freezing as commands: what a line would render, and tracks
//! that are hidden.

use bl_commands::{run, to_print, window_command, Context, ToPrint, WindowChange};
use bl_model::{Bounced, NodeId, PrintJob, Project};

const CTX: Context = Context { now_ms: 0 };

fn band() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for l in [
        "track.add stack Drums",
        "track.add audio Kick --in Drums",
        "track.add audio Snare --in Drums",
        "track.add audio Bass",
        "track.add aux Room",
        "clip.add Kick a.wav 0 4s",
        "clip.add Kick a.wav 5s 1s",
        "clip.add Snare b.wav 1s 1s",
        "clip.add Bass c.wav 2s 4s",
    ] {
        run(&mut p, l, &CTX).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
    p
}

fn id(p: &Project, name: &str) -> NodeId {
    let s = p.snapshot();
    let walk = s.walk();
    walk.iter().find(|(_, n)| n.name == name).unwrap().1.id
}

fn job(p: &Project, line: &str) -> PrintJob {
    assert_eq!(window_command(line).unwrap().unwrap(), WindowChange::Print);
    match to_print(p, line) {
        Ok(ToPrint::Job(j, _)) => j,
        other => panic!("{line}: {other:?}"),
    }
}

fn why(p: &Project, line: &str) -> String {
    match to_print(p, line) {
        Err(e) => e.to_string(),
        Ok(other) => panic!("{line}: {other:?}"),
    }
}

#[test]
fn a_line_says_what_is_to_be_bounced() {
    let p = band();
    let whole = |n| PrintJob::Bounce(Bounced::Whole(id(&p, n)));
    assert_eq!(job(&p, "track.bounce Bass"), whole("Bass"));
    assert_eq!(job(&p, "bounce Drums"), whole("Drums"));
    let PrintJob::Bounce(Bounced::Clips(two)) = job(&p, "clip.bounce Kick#1,Kick#2") else {
        panic!();
    };
    assert_eq!(two.len(), 2);
    let range = |n, from: i64, to: i64| {
        PrintJob::Bounce(Bounced::Range(id(&p, n), from * 48_000, to * 48_000))
    };
    let bass = "range.bounce --from 2s --to 3s --tracks Bass";
    assert_eq!(job(&p, bass), range("Bass", 2, 3));
    // A stack brings its tracks, also as the window's selection says it.
    let drums = "range.bounce --from 0s --to 3s --tracks Drums..Snare";
    assert_eq!(job(&p, drums), range("Drums", 0, 3));
}

#[test]
fn what_cant_be_bounced_is_refused_with_the_reason() {
    let p = band();
    for (line, says) in [
        ("track.bounce Nobody", "no track"),
        ("track.bounce Room", ""),
        ("track.bounce", "track.bounce"),
        ("clip.bounce Kick#1,Snare#1", "one track"),
        ("clip.bounce Kick#9", "no #9"),
        ("clip.bounce ,", "no clip"),
        ("range.bounce --tracks Bass", "--from"),
        ("range.bounce --from 3s --to 2s --tracks Bass", "after"),
        (
            "range.bounce --from 0s --to 1s --tracks Kick..Bass",
            "single",
        ),
        ("range.bounce --from 0s --to 1s", "single"),
        ("range.bounce --from 0s --to 1s --tracks Bass", ""),
        ("undo", "isn't a bounce"),
        ("", "isn't a bounce"),
    ] {
        let said = why(&p, line);
        assert!(said.contains(says), "{line}: {said}");
    }
}

#[test]
fn a_stack_freezes_and_unfreezes_with_what_is_in_it() {
    let mut p = band();
    let (drums, kick, snare) = (id(&p, "Drums"), id(&p, "Kick"), id(&p, "Snare"));
    assert_eq!(job(&p, "track.freeze Drums"), PrintJob::Freeze(drums));
    assert_eq!(job(&p, "freeze Kick on"), PrintJob::Freeze(kick));
    assert!(why(&p, "freeze Kick off").contains("isn't frozen"));
    assert!(why(&p, "freeze Room").contains("nothing in"));
    assert!(why(&p, "freeze Kick maybe").contains("maybe"));
    // One of its tracks goes elsewhere too, so they're frozen one by one.
    run(&mut p, "send.set Kick Room -6", &CTX).unwrap();
    for n in [kick, snare] {
        p.set_frozen(n, Some(("f", 48_000))).unwrap();
    }
    let on = to_print(&p, "freeze Drums on").unwrap();
    assert!(matches!(on, ToPrint::Said(s) if s.contains("already")));
    let Ok(ToPrint::Line(off)) = to_print(&p, "freeze Drums") else {
        panic!("it flips");
    };
    run(&mut p, &off, &CTX).unwrap();
    let frozen = |p: &Project| p.snapshot().walk().iter().any(|(_, n)| n.frozen.is_some());
    assert!(!frozen(&p));
    run(&mut p, "undo", &CTX).unwrap();
    let s = p.snapshot();
    assert!([kick, snare]
        .iter()
        .all(|n| s.find(*n).unwrap().frozen.is_some()));
}

#[test]
fn a_hidden_track_is_left_alone_unless_its_named() {
    let mut p = band();
    let clips = |p: &Project, n: &str| p.snapshot().find(id(p, n)).unwrap().clips.len();
    run(&mut p, "track.hide Snare", &CTX).unwrap();
    assert!(p.snapshot().find(id(&p, "Snare")).unwrap().hidden);
    run(&mut p, "range.split --from 1.2s --to 1.5s", &CTX).unwrap();
    assert_eq!((clips(&p, "Kick"), clips(&p, "Snare")), (4, 1));
    let across = "range.delete --from 1.2s --to 1.5s --tracks Drums..Bass";
    run(&mut p, across, &CTX).unwrap();
    assert_eq!((clips(&p, "Kick"), clips(&p, "Snare")), (3, 1));
    let named = "range.split --from 1.2s --to 1.5s --tracks Snare";
    run(&mut p, named, &CTX).unwrap();
    assert_eq!(clips(&p, "Snare"), 3);
    run(&mut p, "track.hide Snare off", &CTX).unwrap();
    assert!(!p.snapshot().find(id(&p, "Snare")).unwrap().hidden);
    assert!(run(&mut p, "track.hide Snare perhaps", &CTX).is_err());
}

#[test]
fn without_the_app_it_says_where_it_works() {
    let mut p = band();
    for l in ["track.bounce Bass", "freeze Bass", "bounce.stop"] {
        let e = run(&mut p, l, &CTX).unwrap_err().to_string();
        assert!(e.contains("Backline app"), "{l}: {e}");
    }
    assert!(run(&mut p, "tracks.hidden", &CTX).is_err());
    let hidden = |l| window_command(l).unwrap().unwrap();
    assert_eq!(
        hidden("tracks.hidden on"),
        WindowChange::HiddenTracks(Some(true))
    );
    assert_eq!(hidden("bounce.stop"), WindowChange::StopPrinting);
}
