//! `clip.patch` and `clip.smooth` (M6 piece 16) in a song's folder: what's
//! said, what's refused, and any run of them.

use bl_commands::{run, Context};
use bl_project::ProjectBundle;
use proptest::prelude::*;

const CTX: Context = Context { now_ms: 0 };

fn ok(b: &mut ProjectBundle, line: &str) -> String {
    match run(b, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn no(b: &mut ProjectBundle, line: &str) -> String {
    let before = b.project().snapshot();
    let e = run(b, line, &CTX).expect_err(line).to_string();
    assert_eq!(b.project().snapshot(), before, "{line}");
    e
}

/// A second of level 0.25 with a click at 24,000, at `rate`.
fn song(rate: u32) -> (tempfile::TempDir, ProjectBundle) {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&src, spec).unwrap();
    for i in 0..rate {
        w.write_sample(if i == rate / 2 { 0.9f32 } else { 0.25 })
            .unwrap();
    }
    w.finalize().unwrap();
    let mut b = ProjectBundle::create(d.path().join("N.backline"), "N", Some(1)).unwrap();
    ok(&mut b, "track.add audio Vox");
    let src = bl_commands::quote(src.to_str().unwrap());
    ok(&mut b, &format!("audio.import Vox {src} --at 1s"));
    (d, b)
}

fn peak(b: &ProjectBundle) -> f32 {
    let c = b.project().snapshot().roots[0].clips[0].clone();
    let (from, to) = c.recording_window(&b.project().tempo_map());
    b.peak_heard(&c, from, to).unwrap()
}

#[test]
fn a_click_is_smoothed_drawn_over_and_put_back_by_command() {
    let (_d, mut b) = song(48_000);
    assert_eq!(peak(&b), 0.9);
    // Where it is in the song, which starts a second before the clip.
    assert_eq!(
        ok(&mut b, "clip.smooth Vox#1 71999 72002")
            .split(" of ")
            .next(),
        Some("smoothed 3 samples")
    );
    assert!((peak(&b) - 0.25).abs() < 1e-3);
    ok(&mut b, "undo");
    assert_eq!(peak(&b), 0.9);
    assert!(ok(&mut b, "clip.patch Vox#1 71999=0.25,72001=0.25").starts_with("drew over 3 samples"));
    assert_eq!(peak(&b), 0.25);
    assert!(ok(&mut b, "clip.patch Vox#1 off 1s 1.2s").contains("nothing is drawn"));
    assert!(ok(&mut b, "clip.patch Vox#1 off").contains("1 patch taken off"));
    assert_eq!(peak(&b), 0.9);
}

#[test]
fn a_clip_at_another_speed_or_in_another_pass_is_drawn_on_where_its_heard() {
    let (_d, mut b) = song(48_000);
    ok(&mut b, "clip.stretch Vox#1 0.5x");
    let c = b.project().snapshot().roots[0].clips[0].clone();
    let at = c.start + c.length / 2;
    ok(&mut b, &format!("clip.smooth Vox#1 {} {}", at - 6, at + 6));
    assert!((peak(&b) - 0.25).abs() < 1e-3);
    ok(&mut b, "undo");
    ok(&mut b, "undo");
    ok(&mut b, "clip.loop Vox#1 4");
    // The click as it comes round the third time.
    ok(&mut b, "clip.smooth Vox#1 167998 168003");
    assert!((peak(&b) - 0.25).abs() < 1e-3);
}

#[test]
fn whats_wrong_is_said_and_changes_nothing() {
    let (_d, mut b) = song(48_000);
    for (line, says) in [
        ("clip.patch Vox#1 0=0.1", "inside"),
        ("clip.patch Vox#1 48000=0.1,96000=0.1", "inside"),
        ("clip.patch Vox#1 60000", "looks like"),
        ("clip.patch Vox#1 60000=nan", "level"),
        ("clip.patch Vox#1 60000=5", "level"),
        ("clip.patch Vox#1 60000=1e999", "level"),
        ("clip.patch Vox#1 ,", "inside"),
        ("clip.patch Vox#1 60000=0 --channel middle", "left or right"),
        (
            "clip.patch Vox#1 60000=0 --channel right",
            "no such channel",
        ),
        ("clip.patch Vox#1 off 60000", "both"),
        ("clip.smooth Vox#1 60000 60000", "after"),
        ("clip.smooth Vox#1 0 100", "isn't there"),
        ("clip.smooth Vox#9 0 100", ""),
    ] {
        let said = no(&mut b, line);
        assert!(said.contains(says), "{line}: {said}");
    }
    ok(&mut b, "track.add instrument Keys");
    ok(&mut b, "clip.new Keys 0 2s");
    assert!(no(&mut b, "clip.smooth Keys#1 100 200").contains("only audio clips"));
    // Nowhere to keep what's drawn.
    let mut p = bl_model::demo_project(Some(1)).unwrap();
    let id = p
        .snapshot()
        .walk()
        .into_iter()
        .flat_map(|(_, n)| n.clips.to_vec())
        .find(|c| !c.asset.is_empty());
    let c = id.unwrap();
    let e = run(
        &mut p,
        &format!("clip.smooth {} {} {}", c.id, c.start, c.start + 9),
        &CTX,
    );
    assert!(e.unwrap_err().to_string().contains("save the song"));
}

#[test]
fn compare_says_a_clip_was_patched() {
    let (_d, mut b) = song(48_000);
    ok(&mut b, "version.save Before");
    ok(&mut b, "clip.smooth Vox#1 71999 72002");
    let said = ok(&mut b, "compare Before now");
    assert!(said.contains("patched"), "{said}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    /// Drawing among cuts, loops, stretches and trims: never a panic, what's
    /// refused changes nothing, and undo goes back to the start.
    #[test]
    fn any_run_of_them_is_taken_or_refused_whole_and_undone(
        lines in prop::collection::vec((0usize..9, 40_000i64..200_000, 1i64..3_000, 1usize..4, -1.2f64..1.2), 1..14),
        rate in prop::sample::select(vec![48_000u32, 44_100, 8_000]),
    ) {
        let (_d, mut b) = song(rate);
        let first = b.project().snapshot();
        let mut steps = 0;
        for (what, at, long, n, v) in lines {
            let to = at + long;
            let line = match what {
                0 | 1 => format!("clip.patch Vox#{n} {at}={v:.3},{to}={:.3}", -v),
                2 | 3 => format!("clip.smooth Vox#{n} {at} {to}"),
                4 => format!("clip.patch Vox#{n} off {at} {to}"),
                5 => format!("clip.split Vox#{n} {at}"),
                6 => format!("clip.loop Vox#{n} --to {to}"),
                7 => format!("clip.stretch Vox#{n} 1.{n}x"),
                _ => format!("clip.trim Vox#{n} start {at}"),
            };
            let before = b.project().snapshot();
            match run(&mut b, &line, &CTX) {
                Ok(_) => steps += usize::from(b.project().snapshot() != before),
                Err(_) => prop_assert_eq!(b.project().snapshot(), before),
            }
        }
        b.save().unwrap();
        for _ in 0..steps {
            run(&mut b, "undo", &CTX).unwrap();
        }
        prop_assert_eq!(b.project().snapshot(), first);
    }
}
