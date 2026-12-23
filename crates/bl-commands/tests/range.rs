//! The time selection's commands: a stretch of time across tracks, split,
//! deleted or copied as one undo step.

use bl_commands::{run, window_command, Context, TransportAsk, WindowChange};
use bl_model::Project;

const CTX: Context = Context { now_ms: 0 };

fn band() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for l in [
        "track.add stack Drums",
        "track.add audio Kick --in Drums",
        "track.add audio Snare --in Drums",
        "track.add audio Bass",
        "track.add instrument Keys",
        "clip.add Kick a.wav 0 4s",
        "clip.add Snare b.wav 1s 1s",
        "clip.add Bass c.wav 2s 4s",
        "clip.new Keys 0 4s",
    ] {
        run(&mut p, l, &CTX).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
    p
}

/// A track's clips as (start, end) in tenths of a second, in order.
fn spans(p: &Project, track: &str) -> Vec<(i64, i64)> {
    let s = p.snapshot();
    let walk = s.walk();
    let n = &walk.iter().find(|(_, n)| n.name == track).unwrap().1;
    let mut v: Vec<_> = n
        .clips
        .iter()
        .map(|c| (c.start * 10 / 48_000, c.end() * 10 / 48_000))
        .collect();
    v.sort();
    v
}

fn ok(p: &mut Project, line: &str) -> String {
    run(p, line, &CTX)
        .unwrap_or_else(|e| panic!("{line}: {e}"))
        .message
}

fn refused(p: &mut Project, line: &str) -> String {
    let before = p.snapshot();
    let e = run(p, line, &CTX).expect_err(line).to_string();
    assert_eq!(
        p.snapshot(),
        before,
        "{line} was refused but changed the song"
    );
    e
}

#[test]
fn deleting_a_range_cuts_it_out_of_every_track_named_as_one_undo_step() {
    let mut p = band();
    let before = p.snapshot();
    ok(&mut p, "range.delete --from 1s --to 3s --tracks Kick..Bass");
    assert_eq!(spans(&p, "Kick"), [(0, 10), (30, 40)]);
    assert_eq!(spans(&p, "Snare"), []);
    assert_eq!(spans(&p, "Bass"), [(30, 60)], "nothing after it moves");
    assert_eq!(spans(&p, "Keys"), [(0, 40)], "not one of the tracks");
    ok(&mut p, "undo");
    assert_eq!(p.snapshot(), before, "one undo puts it all back");
}

#[test]
fn a_range_splits_at_both_its_ends() {
    let mut p = band();
    ok(&mut p, "range.split --from 1s --to 3s");
    assert_eq!(spans(&p, "Kick"), [(0, 10), (10, 30), (30, 40)]);
    assert_eq!(
        spans(&p, "Snare"),
        [(10, 20)],
        "its edges are already there"
    );
    assert_eq!(spans(&p, "Bass"), [(20, 30), (30, 60)]);
    assert_eq!(spans(&p, "Keys"), [(0, 10), (10, 30), (30, 40)]);
    let e = refused(&mut p, "range.split --from 1s --to 3s");
    assert!(e.contains("nothing"), "{e}");
}

#[test]
fn a_copied_range_lands_right_after_itself() {
    let mut p = band();
    ok(
        &mut p,
        "range.duplicate --from 1s --to 3s --tracks Snare,Bass",
    );
    assert_eq!(spans(&p, "Snare"), [(10, 20), (30, 40)]);
    assert_eq!(spans(&p, "Bass"), [(20, 60), (40, 50)]);
    assert_eq!(spans(&p, "Kick"), [(0, 40)]);
}

#[test]
fn a_stack_brings_its_tracks_and_a_range_reads_either_way_round() {
    for tracks in [
        "Drums",
        "Snare..Kick",
        "Kick..Snare",
        "\"Drums/Kick,Snare\"",
    ] {
        let mut p = band();
        ok(
            &mut p,
            &format!("range.delete --from 0 --to 24s --tracks {tracks}"),
        );
        assert_eq!(spans(&p, "Kick"), [], "{tracks}");
        assert_eq!(spans(&p, "Snare"), [], "{tracks}");
        assert_eq!(spans(&p, "Bass").len(), 1, "{tracks}");
    }
    // A stack at the end of the run brings its tracks too.
    let mut p = band();
    ok(&mut p, "track.add stack Late");
    ok(&mut p, "track.move Snare --in Late");
    ok(&mut p, "range.delete --from 0 --to 24s --tracks Bass..Late");
    assert_eq!(spans(&p, "Snare"), []);
}

#[test]
fn a_name_with_dots_or_commas_is_still_one_track() {
    let mut p = band();
    ok(&mut p, "track.add audio \"Oohs, aahs..la\"");
    ok(&mut p, "clip.add \"Oohs, aahs..la\" d.wav 0 2s");
    ok(
        &mut p,
        "range.delete --from 0 --to 1s --tracks \"Oohs, aahs..la\"",
    );
    assert_eq!(spans(&p, "Oohs, aahs..la"), [(10, 20)]);
}

#[test]
fn positions_can_be_bars_and_beats() {
    let mut p = band();
    // 120 bpm in 4/4: bar 2 is at 2 s.
    ok(&mut p, "range.delete --from 1.1 --to 2.1 --tracks Kick");
    assert_eq!(spans(&p, "Kick"), [(20, 40)]);
}

#[test]
fn a_bad_range_is_refused_in_words_and_changes_nothing() {
    let mut p = band();
    for (line, says) in [
        ("range.delete", "--from"),
        ("range.delete --from 1s", "--to"),
        ("range.delete --from 2s --to 1s", "after"),
        ("range.delete --from 1s --to 1s", "after"),
        ("range.delete --from -1s --to 1s", "--from"),
        ("range.delete --from 0 --to 99999999999999", "--to"),
        ("range.delete --from 0 --to 1s --tracks Nope", "Nope"),
        ("range.delete --from 0 --to 1s --tracks Kick..Nope", "Nope"),
        ("range.delete --from 0 --to 1s --tracks \"\"", "track"),
        ("range.delete --from 20s --to 21s", "nothing"),
        ("range.duplicate --from 20s --to 21s", "nothing"),
        ("range.duplicate --from 0 --to 23:59:59", "--to"),
    ] {
        let e = refused(&mut p, line);
        assert!(e.contains(says), "{line}: {e}");
    }
}

#[test]
fn transport_commands_ask_the_window_and_refuse_without_one() {
    let ask = |l: &str| match window_command(l) {
        Some(Ok(WindowChange::Transport(t))) => t,
        other => panic!("{l}: {other:?}"),
    };
    assert_eq!(ask("transport.play"), TransportAsk::Play);
    assert_eq!(ask("play"), TransportAsk::Play);
    assert_eq!(ask("transport.stop"), TransportAsk::Stop);
    assert_eq!(ask("transport.toggle"), TransportAsk::Toggle);
    assert_eq!(ask("transport.record"), TransportAsk::Record(None));
    assert_eq!(
        ask("record Drums"),
        TransportAsk::Record(Some("Drums".into()))
    );
    assert_eq!(ask("transport.start"), TransportAsk::Start);
    assert_eq!(ask("transport.goto 5.1"), TransportAsk::Goto("5.1".into()));
    assert_eq!(
        ask("transport.follow off"),
        TransportAsk::Follow(Some(false))
    );
    assert_eq!(ask("transport.follow"), TransportAsk::Follow(None));
    for bad in [
        "transport.goto",
        "transport.goto \"\"",
        "transport.goto soon",
        "transport.goto -1s",
        "transport.goto nan",
        "transport.play now",
        "transport.follow maybe",
    ] {
        assert!(window_command(bad).unwrap().is_err(), "{bad}");
    }
    let mut p = band();
    for l in ["transport.play", "transport.record", "transport.goto 0"] {
        let e = refused(&mut p, l);
        assert!(e.contains("Backline app"), "{l}: {e}");
    }
}

#[test]
fn a_time_selection_is_asked_of_the_window() {
    assert_eq!(
        window_command("select.range 1s 3.1 --tracks Kick..Bass")
            .unwrap()
            .unwrap(),
        WindowChange::SelectTime {
            from: "1s".into(),
            to: "3.1".into(),
            tracks: Some("Kick..Bass".into())
        }
    );
    assert_eq!(
        window_command("select.clear").unwrap().unwrap(),
        WindowChange::SelectNone
    );
    assert!(window_command("select.range 1s").unwrap().is_err());
    assert!(window_command("select.range x y").unwrap().is_err());
}
