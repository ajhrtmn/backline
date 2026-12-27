//! Alternates by typing (M6 piece 11).

use bl_commands::alternates::leaves_song;
use bl_commands::{run, CommandLog, Context, Workspace};
use bl_model::Project;
use bl_project::ProjectBundle;
use proptest::prelude::*;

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
    run(ws, line, &CTX).expect_err(line).to_string()
}

fn song() -> (tempfile::TempDir, ProjectBundle) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("Song.backline"), "Song", Some(1)).unwrap();
    ok(&mut b, "track.add audio Vox");
    (d, b)
}

fn tracks(b: &ProjectBundle) -> usize {
    b.project().snapshot().roots.len()
}

#[test]
fn an_alternate_is_made_switched_renamed_and_removed() {
    let (_d, mut b) = song();
    assert_eq!(ok(&mut b, "alt.list"), "* Main");
    ok(&mut b, "version.save rough");
    ok(&mut b, "track.add audio Gtr");
    assert_eq!(
        ok(&mut b, "alt.new \"Radio edit\""),
        "\"Radio edit\" is open, made from \"Main\""
    );
    ok(&mut b, "track.add audio Strings");
    assert_eq!(
        ok(&mut b, "alt.new Early --from ROUGH"),
        "\"Early\" is open, made from \"Radio edit\" at \"rough\""
    );
    assert_eq!(tracks(&b), 1);
    assert_eq!(
        ok(&mut b, "alt.switch \"radio EDIT\""),
        "\"Radio edit\" is open"
    );
    assert_eq!(tracks(&b), 3);
    assert_eq!(
        ok(&mut b, "alt \"radio edit\""),
        "\"Radio edit\" is open already"
    );
    ok(&mut b, "alt.rename Early \"Take one\"");
    assert_eq!(
        ok(&mut b, "alt.list"),
        "  Main\n* Radio edit  from Main\n  Take one  from Radio edit at \"rough\""
    );
    let gone = ok(&mut b, "alt.remove \"Radio edit\"");
    assert_eq!(
        gone,
        "\"Radio edit\" is gone from the list, and \"Main\" is open; its file is in the song's Old Copies"
    );
    assert_eq!(tracks(&b), 2);
    assert_eq!(
        ok(&mut b, "alt.list"),
        "* Main\n  Take one  from Main at \"rough\""
    );
}

#[test]
fn a_sketch_is_tried_and_kept_or_dropped() {
    let (_d, mut b) = song();
    assert!(err(&mut b, "sketch.drop").contains("isn't a sketch"));
    let said = ok(&mut b, "sketch");
    assert_eq!(
        said,
        "\"Sketch\" is open: try anything, then sketch.keep or sketch.drop"
    );
    ok(&mut b, "track.add audio Horns");
    ok(&mut b, "sketch.drop");
    assert_eq!(tracks(&b), 1);
    ok(&mut b, "sketch \"Double time\"");
    ok(&mut b, "track.add audio Horns");
    assert!(ok(&mut b, "alt.list").contains("* Double time  (sketch)  from Main"));
    assert!(err(&mut b, "sketch.keep --as main").contains("already"));
    assert!(ok(&mut b, "alt.list").contains("(sketch)"), "still one");
    let said = ok(&mut b, "sketch.keep --as \"Fast one\"");
    assert_eq!(said, "\"Fast one\" is kept as an Alternate");
    assert!(err(&mut b, "sketch.drop").contains("isn't a sketch"));
    ok(&mut b, "alt.switch Main");
    ok(&mut b, "sketch");
    ok(&mut b, "alt.switch Main");
    ok(&mut b, "sketch.drop Sketch");
    assert_eq!(b.alternates().len(), 2);
}

#[test]
fn what_cannot_be_done_says_what_can() {
    let mut p = Project::new(Some(1)).unwrap();
    for line in [
        "alt.new A",
        "alt.switch A",
        "alt.list",
        "sketch",
        "sketch.drop",
        "alt.remove A",
    ] {
        assert!(
            err(&mut p, line).contains("save the song to a folder first"),
            "{line}"
        );
    }
    let (_d, mut b) = song();
    let said = err(&mut b, "alt.switch nope");
    assert_eq!(
        said,
        "there's no Alternate called \"nope\" (there are Main)"
    );
    assert!(err(&mut b, "alt.new A --from nope").contains("no Version"));
    assert!(
        err(&mut b, "alt.new \"  \"").contains("Radio edit"),
        "an example"
    );
    assert!(err(&mut b, "alt.remove Main").contains("the song itself"));
    ok(&mut b, "alt.new A");
    assert!(err(&mut b, "alt.new a").contains("already"));
    assert!(err(&mut b, "alt.rename A MAIN").contains("already"));
}

#[test]
fn commands_that_leave_the_open_one_are_known() {
    for line in [
        "alt.new x",
        "alternate.switch x",
        "ALT.REMOVE x",
        " sketch",
        "sketch.drop",
    ] {
        assert!(leaves_song(line), "{line}");
    }
    for line in [
        "alt.list",
        "alt.rename a b",
        "sketch.keep",
        "undo",
        "",
        "\"",
        "nope",
    ] {
        assert!(!leaves_song(line), "{line}");
    }
}

#[test]
fn versions_backline_made_can_be_left_out() {
    let (_d, mut b) = song();
    ok(&mut b, "version.save rough");
    ok(&mut b, "version.restore rough");
    assert!(ok(&mut b, "version.list").contains(", automatic)"));
    let yours = ok(&mut b, "version.list --yours");
    assert!(
        yours.starts_with("rough  (id ") && yours.lines().count() == 1,
        "{yours}"
    );
}

#[test]
fn the_log_of_a_session_makes_the_same_alternates_again() {
    let (_d, mut b) = song();
    let mut log = CommandLog::default();
    for line in [
        "alt.new A",
        "track.add audio Gtr",
        "alt.switch Main",
        "fader.set Vox -3",
        "alt.list",
        "sketch",
        "track.add audio Keys",
        "alt.switch A",
    ] {
        log.run(&mut b, line, &CTX).unwrap();
    }
    assert_eq!(log.lines().len(), 7, "a list changes nothing");
    let (_e, mut c) = song();
    CommandLog::replay(&mut c, &log.to_text(), &CTX).unwrap();
    for name in ["Main", "Sketch", "A"] {
        ok(&mut b, &format!("alt.switch {name}"));
        ok(&mut c, &format!("alt.switch {name}"));
        assert_eq!(tracks(&b), tracks(&c), "{name}");
    }
}

fn line() -> impl Strategy<Value = String> {
    let name = || {
        prop_oneof![
            6 => prop::sample::select(vec!["A", "b", "Main", "\"Radio edit\"", "Sketch", "../x", "\"\"", "CON"])
                .prop_map(String::from),
            1 => "[^\\\\\"]{0,12}".prop_map(|s| format!("\"{s}\"")),
        ]
    };
    prop_oneof![
        3 => name().prop_map(|n| format!("alt.new {n}")),
        1 => name().prop_map(|n| format!("alt.new {n} --from v")),
        6 => name().prop_map(|n| format!("alt.switch {n}")),
        1 => (name(), name()).prop_map(|(a, b)| format!("alt.rename {a} {b}")),
        2 => name().prop_map(|n| format!("alt.remove {n}")),
        2 => Just("sketch".into()),
        1 => name().prop_map(|n| format!("sketch.keep --as {n}")),
        1 => Just("sketch.keep".into()),
        2 => Just("sketch.drop".into()),
        2 => Just("version.save v".into()),
        1 => Just("version.restore v".into()),
        3 => Just("track.add audio T".into()),
        1 => Just("undo".into()),
        1 => Just("redo".into()),
        1 => Just("save".into()),
        1 => ("alt\\.[a-z]{0,6}( [^\n]{0,20})?").prop_map(|s| s),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 40, ..Default::default() })]

    /// One edits only the one that's open; a refused command changes nothing.
    #[test]
    fn any_run_of_them_leaves_the_others_alone(lines in prop::collection::vec(line(), 1..30)) {
        let (_d, mut b) = song();
        let mut last = std::collections::HashMap::new();
        for l in &lines {
            let was = b.open_alternate().id.clone();
            let before = tracks(&b);
            let said = run(&mut b, l, &CTX);
            let now = b.open_alternate().id.clone();
            if said.is_err() {
                prop_assert_eq!((&now, tracks(&b)), (&was, before), "{}", l);
            }
            if now != was {
                prop_assert!(leaves_song(l), "{}", l);
                last.insert(was, before);
                if let Some(n) = last.get(&now) {
                    prop_assert_eq!(tracks(&b), *n, "{}", l);
                }
            }
            prop_assert!(b.alternates().iter().any(|a| a.id == now));
        }
    }
}
