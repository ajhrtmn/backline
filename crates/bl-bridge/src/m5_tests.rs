//! Songs saved by M5's code (7e4c1d2, `tests/golden/m5`) open here and give
//! the engine what they gave it there. `commands.txt` is what made them; the
//! `.txt` beside each song is M5's own answer from `as_heard`.

use super::*;

/// The song as the engine is given it: every clip, then its notes in samples
/// from the clip's start.
fn as_heard(p: &Project) -> String {
    use std::fmt::Write;
    let song = p.engine_song(&engine_song_blank());
    let per_beat = 60.0 / p.tempo_bpm() * f64::from(p.sample_rate());
    let mut out = String::new();
    for c in (0..p.nodes().len()).flat_map(|row| song.clips(row)) {
        let line = (c.gain_line_step, c.gain_line_origin, c.gain_line.len());
        writeln!(
            out,
            "clip {} {} {} {} {} {} {:.4} {} {} {} {} {line:?}",
            c.node,
            c.start,
            c.length,
            c.offset,
            c.loop_start,
            c.loop_length,
            c.gain_db,
            c.fade_in,
            c.fade_in_shape,
            c.fade_out,
            c.fade_out_shape,
        )
        .unwrap();
        for n in &c.notes {
            let (at, long) = (n.start_beats * per_beat, n.length_beats * per_beat);
            writeln!(out, "note {} {} {at:.4} {long:.4}", n.pitch, n.velocity).unwrap();
        }
    }
    out
}

/// The same words, and numbers within a thousandth of a sample.
fn same(ours: &str, m5: &str) -> bool {
    let near = |(a, b): (&str, &str)| match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() < 1e-3,
        _ => a == b,
    };
    ours.split_whitespace().count() == m5.split_whitespace().count()
        && ours.split_whitespace().zip(m5.split_whitespace()).all(near)
}

fn opens_the_same(song: &[u8], m5: &str) {
    let p = project_load(song).unwrap();
    let ours = as_heard(&p);
    assert!(same(&ours, m5), "now:\n{ours}\nin M5:\n{m5}");
    // Opening writes nothing new, and what we save reads back the same.
    let again = project_load(&p.save().unwrap()).unwrap();
    assert_eq!(as_heard(&again), ours);
}

#[test]
fn songs_from_m5_give_the_engine_what_they_did() {
    opens_the_same(
        include_bytes!("../../../tests/golden/m5/120.song"),
        include_str!("../../../tests/golden/m5/120.txt"),
    );
    opens_the_same(
        include_bytes!("../../../tests/golden/m5/97.3.song"),
        include_str!("../../../tests/golden/m5/97.3.txt"),
    );
}

#[test]
fn a_song_from_m5_comes_back_after_a_tempo_change_and_undo() {
    let song = include_bytes!("../../../tests/golden/m5/97.3.song");
    let mut p = project_load(song).unwrap();
    let was = as_heard(&p);
    p.run_command("song.tempo 140", 0).unwrap();
    assert_ne!(as_heard(&p), was);
    p.run_command("undo", 0).unwrap();
    assert_eq!(as_heard(&p), was);
}
