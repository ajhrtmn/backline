//! Tempo and meter changes by typing (M6, ADR-0011).

use bl_commands::{run, CommandError, Context, Workspace};
use bl_model::{NodeSnapshot, Project};

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn ok(ws: &mut dyn Workspace, line: &str) -> String {
    match run(ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn err(ws: &mut dyn Workspace, line: &str) -> CommandError {
    run(ws, line, &CTX).expect_err(line)
}

fn starts(n: &NodeSnapshot) -> Vec<i64> {
    n.clips.iter().map(|c| c.start).collect()
}

#[test]
fn a_song_with_changes_reads_back_in_the_list() {
    let mut p = Project::new(Some(1)).unwrap();
    assert_eq!(ok(&mut p, "tempo.list"), "start 1.1 120 BPM\nbar 1 4/4");
    assert_eq!(ok(&mut p, "tempo.add 5.1 90"), "90 BPM from 5.1");
    ok(&mut p, "tempo.add 9.3 140.5 --ramp");
    ok(&mut p, "tempo.add 12.1 72");
    ok(&mut p, "meter.add 9 7/8");
    let list = ok(&mut p, "tempo.list");
    // The 7/8 from bar 9 leaves the changes on their beats, not their bars.
    assert_eq!(
        list,
        "start 1.1 120 BPM\n#1 5.1 90 BPM\n#2 9.5 140.5 BPM, ramps to the next\n\
         #3 12.4 72 BPM\nbar 1 4/4\nbar 9 7/8"
    );
    assert!(ok(&mut p, "info").contains("120 BPM and 3 changes · 4/4 and 1 change"));
    ok(&mut p, "tempo.ramp #2 off");
    ok(&mut p, "tempo.move #1 6.1");
    ok(&mut p, "tempo.remove 12.4");
    ok(&mut p, "meter.remove 9");
    assert_eq!(
        ok(&mut p, "tempo.list"),
        "start 1.1 120 BPM\n#1 6.1 90 BPM\n#2 9.3 140.5 BPM\nbar 1 4/4"
    );
}

#[test]
fn clips_keep_their_bars_unless_they_keep_their_own_time() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Gtr");
    // Bar 3 (96,000 samples a bar at 120).
    ok(&mut p, "clip.add Gtr take 192000 48000");
    ok(&mut p, "clip.add Gtr take 288000 48000");
    assert!(ok(&mut p, "clip.follow Gtr#2").contains("keeps its own time"));
    ok(&mut p, "tempo.add 2.1 60");
    let s = p.snapshot();
    assert_eq!(
        starts(&s.roots[0]),
        [288_000, 288_000],
        "one bar at 60 more"
    );
    ok(&mut p, "undo");
    assert_eq!(starts(&p.snapshot().roots[0]), [192_000, 288_000]);
    assert!(ok(&mut p, "clip.follow Gtr#1,Gtr#2 on").contains("2 clips now follow"));
}

#[test]
fn a_range_copied_across_a_tempo_change_lands_on_the_bars_after_it() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Gtr");
    ok(&mut p, "clip.add Gtr take 0 24000");
    ok(&mut p, "clip.add Gtr take 48000 24000");
    ok(&mut p, "tempo.add 2.1 60");
    ok(&mut p, "range.duplicate --from 1.1 --to 2.1");
    // Beats 1 and 3 of bar 2, at 60: 48,000 samples a beat.
    assert_eq!(starts(&p.snapshot().roots[0]), [0, 48_000, 96_000, 192_000]);
}

#[test]
fn wrong_changes_say_what_is_wrong_and_change_nothing() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Gtr");
    ok(&mut p, "clip.add Gtr take 0 24000");
    ok(&mut p, "tempo.add 5.1 90");
    let before = p.snapshot();
    for line in [
        "tempo.add 5.1 nan",
        "tempo.add x 100",
        "tempo.add -1.1 100",
        "tempo.move start 3.1",
        "tempo.remove start",
        "tempo.remove #2",
        "tempo.remove #0",
        "tempo.move #1 0.0",
        "tempo.ramp 7.1",
        "tempo.ramp #1 maybe",
        "meter.add 0 3/4",
        "meter.add 3 3/5",
        "meter.add 99999999999 3/4",
        "meter.remove 3",
        "clip.follow",
        "clip.follow ,",
        "clip.follow Gtr#9",
    ] {
        assert!(!err(&mut p, line).to_string().is_empty(), "{line}");
        assert_eq!(p.snapshot(), before, "{line}");
    }
}
