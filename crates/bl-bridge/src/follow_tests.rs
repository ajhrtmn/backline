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
    s.put("Other", &clicks(1), 0);
    let row = s.p.nodes().len() - 2;
    let old = s.done();
    s.p.copies_playhead(10 * 48_000);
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
            .position(|c| c.start <= 480_000 && c.start + c.length > 480_000);
        let ch = &clips.unwrap().clips[now.unwrap()];
        assert_eq!((ch.from, ch.file, ch.same), (0, true, false));
        let y = s.heard(&song, row);
        let at = s.p.model().tempo_map().frame(16.0);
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
