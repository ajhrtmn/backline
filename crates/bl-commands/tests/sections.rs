//! Sections by typing (M6 piece 10).

use bl_commands::{run, CommandError, Context, Workspace};
use bl_model::Project;

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn ok(ws: &mut dyn Workspace, line: &str) -> String {
    match run(ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn err(ws: &mut dyn Workspace, line: &str) -> String {
    let e: CommandError = run(ws, line, &CTX).expect_err(line);
    e.to_string()
}

fn song() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for line in [
        "track.add audio Gtr",
        "clip.add Gtr riff 0 1536000",
        "section.add Intro 1 5",
        "section.add Verse 5 13",
        "section.add Chorus 13 17",
    ] {
        ok(&mut p, line);
    }
    p
}

const LIST: &str = "#1 \"Intro\" bars 1 to 4, amber\n#2 \"Verse\" bars 5 to 12, blue\n\
                    #3 \"Chorus\" bars 13 to 16, yellow";

#[test]
fn a_song_is_put_in_order_by_its_sections() {
    let mut p = song();
    assert_eq!(ok(&mut p, "section.list"), LIST);
    assert_eq!(
        ok(&mut p, "section.move chorus --before Verse"),
        "moved \"Chorus\" to bars 5 to 8"
    );
    assert_eq!(p.snapshot().roots[0].clips.len(), 3);
    ok(&mut p, "section.move #2 17");
    assert_eq!(ok(&mut p, "section.list"), LIST);
    assert_eq!(
        p.snapshot().roots[0].clips.len(),
        1,
        "the clip is whole again"
    );
    assert_eq!(
        ok(&mut p, "section.duplicate Chorus"),
        "\"Chorus\" again: bars 17 to 20"
    );
    let why = err(&mut p, "section.move Chorus 1");
    assert!(why.contains("say which, #3, #4"), "{why}");
    ok(&mut p, "section.move #4 --after Intro");
    assert!(ok(&mut p, "section.insert Break 5 1").contains("bar 5"));
    ok(&mut p, "section.delete Break");
    ok(&mut p, "undo");
    ok(&mut p, "undo");
    ok(&mut p, "undo");
    ok(&mut p, "undo");
    assert_eq!(ok(&mut p, "section.list"), LIST);
}

#[test]
fn a_section_is_renamed_coloured_resized_and_unmarked() {
    let mut p = song();
    ok(&mut p, "section.rename Verse \"Verse 1\"");
    ok(&mut p, "section.colour \"verse 1\" red");
    ok(&mut p, "section.resize \"Verse 1\" 5 11.3");
    ok(&mut p, "section.colour Intro none");
    ok(&mut p, "section.remove Chorus");
    assert_eq!(
        ok(&mut p, "sections"),
        "#1 \"Intro\" bars 1 to 4\n#2 \"Verse 1\" 5 to 11.3, red"
    );
    assert_eq!(p.snapshot().roots[0].clips.len(), 1, "nothing's cut by it");
    // One more verse is the colour of the other.
    ok(&mut p, "section.add \"verse 1\" 65280t 69120t");
    assert!(ok(&mut p, "sections").ends_with("#3 \"verse 1\" bar 18, red"));
}

#[test]
fn what_cant_be_done_says_what_can() {
    let mut p = song();
    let was = p.snapshot();
    for (line, says) in [
        ("section.add X 3 6", "\"Intro\" is there already"),
        ("section.add X 20 20", "has to end after it starts"),
        ("section.add X 20 19", "has to end after it starts"),
        ("section.add X zero 5", "a place looks like 17"),
        ("section.add X 0 5", "a place looks like 17"),
        ("section.move Verse 15", "in the middle of \"Chorus\""),
        ("section.move Verse", "say one place"),
        ("section.move Verse 1 --after Intro", "say one place"),
        ("section.move Bridge 1", "there's no section \"Bridge\""),
        ("section.move #9 1", "there's no section \"#9\""),
        ("section.move #0 1", "there's no section"),
        ("section.insert X 5 0", "a whole number from 1"),
        ("section.insert X 5 99999999", "a whole number from 1"),
        ("section.insert X 5 90000", "24 hours"),
        ("section.colour Verse pink", "a colour"),
        ("section.row", "window"),
    ] {
        let why = err(&mut p, line);
        assert!(why.contains(says), "{line}: {why}");
    }
    assert_eq!(p.snapshot(), was);
    let mut empty = Project::new(Some(1)).unwrap();
    assert!(ok(&mut empty, "section.list").contains("section.add"));
    assert!(err(&mut empty, "section.delete x").contains("section.add"));
}

#[test]
fn a_move_that_leaves_a_freeze_behind_says_so_and_moving_back_makes_it_fit() {
    let mut p = song();
    let t = p.snapshot().roots[0].id;
    p.set_frozen(t, Some(("f", 1_536_000))).unwrap();
    let said = ok(&mut p, "section.move Chorus 1");
    assert!(said.contains("\"Gtr\" was frozen"), "{said}");
    let said = ok(&mut p, "section.move Chorus 17");
    assert_eq!(said, "moved \"Chorus\" to bars 13 to 16");
    let s = p.snapshot();
    assert!(bl_model::freeze::is_fresh(&s, &s.roots[0]));
}

#[test]
fn bars_of_another_meter_keep_theirs() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "meter.add 5 3/4");
    ok(&mut p, "section.add A 1 5");
    ok(&mut p, "section.add B 5 9");
    ok(&mut p, "section.move B 1");
    assert_eq!(
        ok(&mut p, "tempo.list"),
        "start 1.1 120 BPM\nbar 1 3/4\nbar 5 4/4\nbar 9 3/4"
    );
    // Empty bars are as long as the ones before them.
    ok(&mut p, "section.insert C 5 1");
    let s = p.snapshot();
    assert_eq!(s.sections[1].length(), 3 * 960);
    ok(&mut p, "undo");
    ok(&mut p, "section.resize A 5 8.2");
    assert!(err(&mut p, "section.move A 1").contains("where a bar starts"));
}
