//! `clip.stretch`: a clip pulled longer or shorter, all of it still playing.

use bl_commands::{run, Context};
use bl_model::{Clip, Project};

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn song() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for l in [
        "track.add audio Vox",
        "track.add instrument Keys",
        "clip.add Vox take 2s 4s",
        "clip.add Vox take 10s 2s",
        "clip.new Keys 0s 2s",
    ] {
        ok(&mut p, l);
    }
    p
}

fn ok(p: &mut Project, line: &str) -> String {
    match run(p, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn refused(p: &mut Project, line: &str) -> String {
    let before = p.snapshot();
    let e = run(p, line, &CTX).expect_err(line).to_string();
    assert_eq!(p.snapshot(), before, "{line}: refused, so nothing changed");
    e
}

fn vox(p: &Project) -> Vec<Clip> {
    p.snapshot().roots[0].clips.to_vec()
}

#[test]
fn a_clip_is_pulled_by_either_edge_or_by_a_number_and_put_back() {
    let mut p = song();
    ok(&mut p, "clip.fade Vox#1 in 1s");
    let was = vox(&p)[0].clone();
    let said = ok(&mut p, "clip.stretch Vox#1 end 8s");
    assert!(said.contains("1.50× as long"), "{said}");
    let c = vox(&p)[0].clone();
    assert_eq!((c.start, c.length), (was.start, was.length * 3 / 2));
    assert!((c.stretch.speed - 1.0 / 1.5).abs() < 1e-6);
    // What's in it goes along, and all of it still plays.
    assert_eq!(c.fade_in.length, was.fade_in.length * 3 / 2);

    ok(&mut p, "clip.stretch Vox#1 start 5s");
    let c = vox(&p)[0].clone();
    assert_eq!((c.start, c.end()), (5 * 48_000, 8 * 48_000));
    assert!((c.stretch.speed - 4.0 / 3.0).abs() < 1e-6);

    let said = ok(&mut p, "stretch Vox#1 off");
    assert!(said.contains("1.33× as long"), "{said}");
    let c = vox(&p)[0].clone();
    assert_eq!((c.length, c.stretch.speed), (was.length, 1.0));
    let said = ok(&mut p, "clip.stretch Vox#1 off");
    assert!(said.contains("already"), "{said}");

    ok(&mut p, "clip.stretch Vox#1 0.5x --mode grid");
    let c = vox(&p)[0].clone();
    assert_eq!((c.length, c.stretch.speed), (was.length / 2, 2.0));
    ok(&mut p, "undo");
    assert_eq!(vox(&p)[0].length, was.length, "one undo a stretch");
}

#[test]
fn it_goes_to_the_grid_and_shuffle_carries_what_comes_after() {
    let mut p = song();
    ok(&mut p, "clip.stretch Vox#1 end 7.1s --mode grid --grid 1/4");
    assert_eq!(vox(&p)[0].end(), 7 * 48_000);
    let said = ok(&mut p, "clip.stretch Vox#1 end 8s --mode shuffle");
    assert!(said.contains("1 other clip moved"), "{said}");
    assert_eq!(vox(&p)[1].start, 11 * 48_000);
}

#[test]
fn it_still_follows_the_tempo() {
    let mut p = song();
    ok(&mut p, "clip.stretch Vox#1 2x");
    let was = vox(&p)[0].clone();
    ok(&mut p, "song.tempo 240");
    let c = vox(&p)[0].clone();
    assert_eq!((c.start, c.length), (was.start / 2, was.length / 2));
    ok(&mut p, "clip.stretch Vox#1 2x");
    assert_eq!(vox(&p)[0].length, was.length);
}

#[test]
fn what_cannot_be_is_refused_with_a_reason_and_changes_nothing() {
    let mut p = song();
    for (line, why) in [
        ("clip.stretch Vox#1 end 2s", "nothing"),
        ("clip.stretch Vox#1 end 0s", "nothing"),
        ("clip.stretch Vox#1 start 6s", "nothing"),
        ("clip.stretch Vox#1 5x", "times as fast"),
        ("clip.stretch Vox#1 0.1x", "times as fast"),
        ("clip.stretch Vox#1 end 5000s", "times as fast"),
        ("clip.stretch Vox#1 middle 3s", ""),
        ("clip.stretch Vox#1 nanx", "1.5x"),
        ("clip.stretch Vox#1 -2x", "1.5x"),
        ("clip.stretch Vox#1 0x", "1.5x"),
        ("clip.stretch Vox#1 infx", "1.5x"),
        ("clip.stretch Vox#1 x", "1.5x"),
        ("clip.stretch Vox#1", ""),
        ("clip.stretch Vox#9 2x", ""),
        ("clip.stretch Keys#1 2x", "piano roll"),
    ] {
        let e = refused(&mut p, line);
        assert!(e.contains(why), "{line}: {e}");
    }
}
