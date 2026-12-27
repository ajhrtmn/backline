//! Clips that follow the song, from a recording on disk to what the engine
//! is told to play (M6 piece 4's exit test, without the engine; with it:
//! tests/cpp/Following.cpp).

use super::*;
use bl_project::copies::is_quick;
use std::path::Path;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const LONG: Duration = Duration::from_secs(60);

fn write(path: &Path, x: &[f32]) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for v in x {
        w.write_sample(*v).unwrap();
    }
    w.finalize().unwrap();
}

/// A click on every second, `n` of them, the first at the start.
fn clicks(n: usize) -> Vec<f32> {
    let mut x = vec![0.0; n * 48_000];
    for (i, v) in x.iter_mut().enumerate() {
        let t = (i % 48_000) as f32 / 48_000.0;
        if t < 0.03 {
            *v = 0.8 * (-t * 200.0).exp() * (t * 1_000.0 * std::f32::consts::TAU).cos();
        }
    }
    x
}

struct Song {
    dir: tempfile::TempDir,
    p: Box<Project>,
}

impl Song {
    fn new() -> Song {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("S.backline");
        let p = project_create_at(&root.to_string_lossy(), "S").unwrap();
        Song { dir, p }
    }

    fn run(&mut self, line: &str) -> String {
        self.p
            .run_command(line, 0)
            .unwrap_or_else(|e| panic!("{line}: {e}"))
    }

    /// Put a recording on a track of its own at `start`.
    fn put(&mut self, name: &str, x: &[f32], start: i64) -> String {
        let file = self.dir.path().join(format!("{name}.wav"));
        write(&file, x);
        let Session::Disk(b) = &mut self.p.session else {
            panic!("not on disk");
        };
        let t = b
            .project_mut()
            .add_node(None, bl_model::NodeKind::AudioTrack, name)
            .unwrap();
        b.import_audio(&file, t, start).unwrap();
        t.to_string()
    }

    fn done(&self) -> Box<EngineSong> {
        let song = self.p.engine_song(&engine_song_blank());
        self.p.bundle().unwrap().copies().wait(LONG).unwrap();
        let song = self.p.engine_song(&song);
        self.p.engine_has(&song);
        song
    }

    /// What a row plays, laid out on the song's samples from its start.
    fn heard(&self, song: &EngineSong, row: usize) -> Vec<f32> {
        let clips = song.clips(row);
        let end = clips.iter().map(|c| c.start + c.length).max().unwrap_or(0);
        let mut y = vec![0.0; end as usize];
        for c in clips {
            let file = self.p.playable_path(&c.asset).unwrap();
            let (_, x) = bl_project::media::read_audio(Path::new(&file)).unwrap();
            for i in 0..c.length {
                let mut from = c.offset + i;
                if c.loop_length > 0 {
                    from = c.loop_start + from % c.loop_length;
                }
                y[(c.start + i) as usize] += x.get(from as usize).copied().unwrap_or(0.0);
            }
        }
        y
    }
}

/// Where a click's peak is, near `at`.
fn peak_near(y: &[f32], at: f64) -> f64 {
    let from = (at - 2_400.0).max(0.0) as usize;
    let to = ((at + 2_400.0) as usize).min(y.len());
    let i = (from..to).max_by(|&a, &b| y[a].abs().total_cmp(&y[b].abs()));
    i.unwrap() as f64
}

/// How far the worst of a track's clicks is from the beat it was recorded
/// on, in milliseconds.
fn worst(s: &Song, y: &[f32], n: usize) -> f64 {
    let map = s.p.model().tempo_map();
    let off = (0..n).map(|q| {
        let at = map.frame(q as f64);
        (peak_near(y, at) - at).abs() * 1_000.0 / f64::from(RATE)
    });
    off.fold(0.0, f64::max)
}

#[test]
fn a_click_recorded_at_60_lands_on_the_grid_at_130_and_along_a_ramp() {
    let mut s = Song::new();
    s.run("song.tempo 60");
    s.put("Click", &clicks(24), 0);
    let row = s.p.nodes().len() - 1;
    let song = s.done();
    assert_eq!(song.clips(row)[0].asset, s.p.clips()[0].asset);
    assert!(
        !song.clips(row)[0].asset.contains('@'),
        "as recorded, itself"
    );
    s.run("song.tempo 130");
    let song = s.done();
    let y = s.heard(&song, row);
    let off = worst(&s, &y, 24);
    assert!(off < 1.0, "{off} ms off at 130");
    println!("130 BPM: {off:.3} ms");
    s.run("song.tempo 60");
    s.run("tempo.add 5.1 130 --ramp");
    s.run("tempo.add 2.1 60 --ramp");
    let song = s.done();
    let off = worst(&s, &s.heard(&song, row), 24);
    assert!(off < 1.0, "{off} ms off along the ramp");
    println!("ramp: {off:.3} ms");
}

#[test]
fn a_tone_keeps_its_pitch_at_another_tempo() {
    let mut s = Song::new();
    s.run("song.tempo 60");
    let tone: Vec<f32> = (0..10 * 48_000)
        .map(|i| 0.5 * (std::f64::consts::TAU * 440.0 * f64::from(i) / 48_000.0).sin() as f32)
        .collect();
    s.put("Tone", &tone, 0);
    let row = s.p.nodes().len() - 1;
    s.run("song.tempo 130");
    let song = s.done();
    let y = s.heard(&song, row);
    // Rising zero crossings over two seconds in the middle.
    let ups: Vec<f64> = (48_000..144_000)
        .filter(|&i| y[i - 1] <= 0.0 && y[i] > 0.0)
        .map(|i| i as f64 - f64::from(y[i] / (y[i] - y[i - 1])))
        .collect();
    let each = (ups[ups.len() - 1] - ups[0]) / (ups.len() - 1) as f64;
    let cents = 1_200.0 * (48_000.0 / each / 440.0).log2();
    assert!(cents.abs() < 3.0, "{cents} cents off");
    println!("tone: {cents:.3} cents");
}

#[test]
fn quick_copies_play_until_the_good_one_and_only_changed_rows_are_told() {
    let mut s = Song::new();
    s.run("song.tempo 60");
    s.put("Click", &clicks(120), 0);
    // Keeps its own time, so no copy of it is ever made.
    s.put("Other", &clicks(1), 0);
    s.run("clip.follow Other#1 off");
    let row = s.p.nodes().len() - 2;
    let old = s.done();
    s.p.copies_playhead(10 * 48_000, false);
    s.run("song.tempo 90");
    let mut song = s.p.engine_song(&old);
    assert!(song.rough(row));
    let end = Instant::now() + LONG;
    while song.clips(row).is_empty() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
        song = s.p.engine_song(&old);
    }
    // The clip being heard goes on, in another file.
    if song.rough(row) {
        assert!(song.clips(row).iter().all(|c| is_quick(&c.asset)));
        let plan = engine_plan(&old, &song);
        let clips = plan
            .steps
            .iter()
            .find(|x| x.row == row as i32 && !x.clips.is_empty());
        let now = song
            .clips(row)
            .iter()
            .position(|c| c.start <= 320_000 && c.start + c.length > 320_000);
        let ch = &clips.unwrap().clips[now.unwrap()];
        assert_eq!((ch.from, ch.file, ch.same), (0, true, false));
        let y = s.heard(&song, row);
        let at = s.p.model().tempo_map().frame(11.0);
        assert!((peak_near(&y, at) - at).abs() < 480.0);
    }
    s.p.engine_has(&song);
    s.p.bundle().unwrap().copies().wait(LONG).unwrap();
    let good = s.p.engine_song(&song);
    assert!(!good.rough(row));
    let plan = engine_plan(&song, &good);
    assert!(plan.steps.iter().all(|x| x.row == row as i32), "{plan:?}");
    // Looked at again with nothing new: nothing to do.
    let again = s.p.engine_song(&good);
    assert!(engine_plan(&good, &again).steps.is_empty());
}

#[test]
fn a_clip_that_cannot_be_stretched_says_why_when_it_is_waited_for() {
    let mut s = Song::new();
    s.run("song.tempo 60");
    s.put("Click", &clicks(4), 0);
    let row = s.p.nodes().len() - 1;
    s.done();
    let file = s.p.playable_path(&s.p.clips()[0].asset).unwrap();
    s.run("song.tempo 90");
    std::fs::write(&file, b"RIFF gone wrong").unwrap();
    let song = s.p.engine_song(&engine_song_blank());
    let _ = s.p.bundle().unwrap().copies().wait(LONG);
    assert!(song.rough(row));
    // Tried once more, then the reason.
    let _ = song.hurry(row);
    let _ = s.p.bundle().unwrap().copies().wait(LONG);
    assert!(song.hurry(row).is_err());
    assert_eq!(s.p.copies_problems().len(), 1);
}

/// A new tempo puts the beat being played at another sample. That's where
/// its sound is needed, before the engine has the tempo and after.
#[test]
fn a_new_tempo_makes_the_sound_where_the_beat_will_be() {
    let mut s = Song::new();
    s.put("Hum", &clicks(40), 0);
    let was = s.done();
    let at = 20 * 48_000; // beat 40 at 120 BPM
    s.p.copies_playhead(at, false);
    s.run("song.tempo 90");
    let song = s.p.engine_song(&was);
    assert_eq!(song.playhead(), at * 4 / 3);
    s.p.copies_playhead(at + 24_000, false);
    assert_eq!(song.playhead(), (at + 24_000) * 4 / 3);
    s.p.engine_has(&song);
    let now = at * 4 / 3 + 100;
    s.p.copies_playhead(now, false);
    assert_eq!(
        song.playhead(),
        now,
        "the engine has it, so it's as it says"
    );
}

/// Playing, the good copy takes over a little ahead of the playhead, and
/// once that's past, the quick ones are cleared away.
#[test]
fn while_playing_a_good_copy_fades_in_ahead_of_the_playhead() {
    let mut s = Song::new();
    s.put("Hum", &clicks(60), 0);
    let row = s.p.nodes().len() - 1;
    let was = s.done();
    s.p.copies_playhead(0, true);
    s.run("song.tempo 100");
    let mut song = s.p.engine_song(&was);
    let end = Instant::now() + LONG;
    while song.clips(row).is_empty() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
        song = s.p.engine_song(&was);
    }
    s.p.engine_has(&song);
    if !song.rough(row) {
        return; // the good one was quicker
    }
    s.p.copies_playhead(48_000, true);
    s.p.bundle().unwrap().copies().wait(LONG).unwrap();
    let now = s.p.engine_song(&song);
    let over = now.hands_over();
    assert_eq!(over, 48_000 + 12_000 + 240);
    assert!(now.rough(row));
    s.p.engine_has(&now);
    // Every step tells the engine only what is new.
    let plan = engine_plan(&song, &now);
    let clips = &plan.steps.iter().find(|x| x.row == row as i32).unwrap();
    assert!(clips.clips.iter().any(|c| c.from >= 0 && !c.file));
    s.p.copies_playhead(over + 1, true);
    let clear = s.p.engine_song(&now);
    assert_eq!((clear.hands_over(), clear.rough(row)), (-1, false));
    let plan = engine_plan(&now, &clear);
    let c = &plan.steps[0].clips;
    assert_eq!((c.len(), c[0].file), (1, false), "the good clip goes on");
    // Stopped, there's nothing to blend.
    s.p.copies_playhead(48_000, false);
    assert!(!s.p.engine_song(&song).rough(row));
}

#[test]
fn muting_a_piece_of_a_cut_clip_leaves_the_rests_sound_as_it_was() {
    let mut s = Song::new();
    s.put("Loop", &clicks(8), 0);
    s.run("tempo.add 2.1 90 --ramp");
    let sounds = |s: &Song| -> std::collections::HashSet<String> {
        let song = s.done();
        song.clips(0).iter().map(|c| c.asset.clone()).collect()
    };
    let whole = sounds(&s);
    assert!(whole.len() == 1 && whole.iter().all(|a| a.contains('@')));
    s.run("clip.split Loop#1 2s");
    s.run("clip.split Loop#2 4s");
    assert_eq!(sounds(&s), whole);
    s.run("clip.mute Loop#2");
    assert_eq!(s.done().clips(0).len(), 2, "it doesn't play");
    assert_eq!(sounds(&s), whole);
}
