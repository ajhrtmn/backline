use super::*;
use crate::wav::tests::Filling;
use crate::{left_behind, passes};
use std::sync::atomic::AtomicU64;

pub(crate) const INPUTS: u16 = 6;

/// Whoever takes blocks of input.
pub(crate) trait Takes {
    fn block(&self, input: &[*const f32], frames: usize, was: Heard);
}

impl Takes for Tape {
    fn block(&self, input: &[*const f32], frames: usize, was: Heard) {
        unsafe { self.rt_block(input.as_ptr(), input.len(), frames, was) }
    }
}

/// An engine that plays a song whose every sample is different, and hears
/// itself back `latency` samples later.
pub(crate) struct Engine {
    pub clock: i64,
    pub pos: i64,
    pub playing: bool,
    pub beats: f64,
    pub cycle: Option<(i64, i64)>,
    /// What it played, by its own clock.
    played: Vec<f32>,
    latency: usize,
    was: Heard,
}

/// The song at `pos`: a number a 24-bit file holds exactly.
pub(crate) fn song(pos: i64) -> f32 {
    ((pos * 7_919 + 13).rem_euclid(1 << 23)) as f32 / 8_388_608.0 - 0.5
}

/// The same sound on another input: moved up a little, so each input has its
/// own, and silence stays silent. Exact in a file, up to 16 inputs.
pub(crate) fn on(input: u16, s: f32) -> f32 {
    match s {
        0.0 => 0.0,
        s => s + f32::from(input) / 64.0,
    }
}

impl Engine {
    pub fn new(latency: usize) -> Engine {
        Engine {
            clock: 0,
            pos: 0,
            playing: false,
            beats: 0.0,
            cycle: None,
            played: Vec::new(),
            latency,
            was: Heard::default(),
        }
    }

    /// Play a block, and hear what was played `latency` ago.
    pub fn block(&mut self, to: &impl Takes, n: usize) {
        let before = self.played.len();
        for _ in 0..n {
            if !self.playing {
                self.played.push(0.0);
                continue;
            }
            if let Some((a, b)) = self.cycle.filter(|c| self.pos >= c.1) {
                self.pos = a + (self.pos - a).rem_euclid(b - a);
            }
            self.played
                .push(if self.pos < 0 { 0.0 } else { song(self.pos) });
            self.pos += 1;
        }
        let input: Vec<f32> = (0..n)
            .map(|i| {
                let at = before + i;
                let from = at.checked_sub(self.latency);
                from.and_then(|k| self.played.get(k))
                    .copied()
                    .unwrap_or(0.0)
            })
            .collect();
        let all: Vec<Vec<f32>> = (0..INPUTS)
            .map(|c| input.iter().map(|s| on(c, *s)).collect())
            .collect();
        let all: Vec<*const f32> = all.iter().map(|c| c.as_ptr()).collect();
        to.block(&all, n, self.was);
        self.clock += n as i64;
        if self.playing {
            self.beats += n as f64 / 24_000.0;
        }
        self.was = Heard {
            clock: self.clock,
            pos: self.pos,
            beats: self.beats,
            cycle: self.cycle,
        };
    }

    fn run(&mut self, tape: &Tape, frames: usize, block: usize) {
        for _ in 0..frames.div_ceil(block) {
            self.block(tape, block);
        }
    }

    /// Until the recorder has what it wants.
    fn finish(&mut self, tape: Tape, block: usize) -> Recording {
        tape.stop();
        self.playing = false;
        while !tape.is_done() {
            self.block(&tape, block);
            std::thread::sleep(Duration::from_millis(1));
        }
        tape.finish().unwrap()
    }
}

/// What a crash at this moment leaves: the files as they are, in nobody's hand.
fn killed_now(folder: &Path) -> tempfile::TempDir {
    let copy = tempfile::tempdir().unwrap();
    for f in std::fs::read_dir(folder).unwrap() {
        let f = f.unwrap();
        std::fs::copy(f.path(), copy.path().join(f.file_name())).unwrap();
    }
    copy
}

/// As a kill leaves it: the files as they are at some moment after the
/// recorder, on its own thread, has written this many whole passes.
fn killed_after(passes: usize, folder: &Path) -> tempfile::TempDir {
    killed_once(folder, |r| {
        r.passes.iter().filter(|p| !p.cut).count() >= passes
    })
}

/// The same, once what's on the disk is enough: what the recorder says is a
/// moment ahead of what it has written.
fn killed_once(folder: &Path, enough: impl Fn(&Recording) -> bool) -> tempfile::TempDir {
    let began = Instant::now();
    loop {
        let copy = killed_now(folder);
        let left = left_behind(copy.path());
        if left.first().is_some_and(|l| enough(&l.mend())) {
            return killed_now(folder);
        }
        assert!(began.elapsed() < Duration::from_secs(20), "never written");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn plan(folder: &Path, tracks: usize, latency: i64) -> Plan {
    Plan {
        folder: folder.into(),
        rate: 48_000,
        channels: 1,
        tracks: (1..=tracks)
            .map(|i| For {
                node: format!("n{i}"),
                name: format!("Gtr {i} take 01"),
                hears: Hears::default(),
            })
            .collect(),
        latency,
        input_latency: latency / 2,
        date: "2026-12-22".into(),
        time: "14:03:00".into(),
        note: "a note".into(),
    }
}

pub(crate) fn read(p: &Path) -> Vec<f32> {
    let r = hound::WavReader::open(p).unwrap();
    r.into_samples::<i32>()
        .map(|s| s.unwrap() as f32 / 8_388_608.0)
        .collect()
}

/// Each take holds exactly what the song played there.
fn assert_lines_up(r: &Recording) {
    assert_heard(r, &vec![Hears::default(); r.files.len()]);
}

/// The same, with each file from its own inputs.
pub(crate) fn assert_heard(r: &Recording, by: &[Hears]) {
    assert_eq!(r.files.len(), by.len());
    for (f, h) in r.files.iter().zip(by) {
        let (sound, wide) = (read(&f.path), usize::from(h.channels));
        assert_eq!(sound.len() as u64, f.frames * wide as u64);
        for p in r.passes.iter().flat_map(|p| &p.pieces) {
            let part = &sound[p.offset as usize * wide..(p.offset + p.length) as usize * wide];
            let wrong = part.iter().enumerate().find(|(i, &s)| {
                let input = h.first + (i % wide) as u16;
                s != on(input, song(p.pos + (i / wide) as i64))
            });
            assert_eq!(wrong, None, "in {p:?}, hearing {h:?}");
        }
    }
}

fn hears(first: u16, channels: u16) -> Hears {
    Hears { first, channels }
}

/// A plan with a track for each of these.
fn plan_of(folder: &Path, by: &[Hears], latency: i64) -> Plan {
    let mut p = plan(folder, by.len(), latency);
    p.channels = INPUTS;
    for (t, h) in p.tracks.iter_mut().zip(by) {
        t.hears = *h;
    }
    p
}

#[test]
fn eight_times_round_a_cycle_are_eight_takes_that_line_up_to_the_sample() {
    for (block, latency) in [(64, 0), (256, 613), (480, 100), (1_024, 1_500)] {
        let d = tempfile::tempdir().unwrap();
        let mut e = Engine::new(latency);
        let (a, b) = (10_007, 21_010);
        e.cycle = Some((a, b));
        e.pos = 4_000; // counting in
        let tape = Tape::start(plan(d.path(), 2, latency as i64)).unwrap();
        tape.record(Window { from: a, to: b });
        e.run(&tape, 500, block);
        e.playing = true;
        e.run(
            &tape,
            (a - 4_000 + (b - a) * 8) as usize + latency + 200,
            block,
        );
        let r = e.finish(tape, block);
        assert_eq!((r.files.len(), r.lost, &r.problem), (2, 0, &None));
        let whole: Vec<_> = r.passes.iter().filter(|p| !p.cut).collect();
        assert_eq!(whole.len(), 8, "block {block}, latency {latency}");
        for p in whole {
            assert_eq!(p.pieces.len(), 1);
            assert_eq!((p.pieces[0].pos, p.pieces[0].length), (a, b - a));
        }
        assert_lines_up(&r);
        let hash = bl_assets::hash_file(&r.files[0].path).unwrap();
        assert_eq!(r.files[0].hash, hash);
        assert!(r.journal.exists());
        let stamp = bl_assets::bwf::read_bext(&r.files[0].path)
            .unwrap()
            .unwrap();
        assert_eq!(
            (stamp.time_reference, &*stamp.description),
            (4_000, "Gtr 1 take 01")
        );
        r.discard();
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }
}

#[test]
fn a_count_in_before_the_song_starts_isnt_in_the_file() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(300);
    e.pos = -5_000;
    let tape = Tape::start(plan(d.path(), 1, 300)).unwrap();
    tape.record(Window::ALL);
    e.run(&tape, 1_000, 128);
    e.playing = true;
    e.run(&tape, 9_000, 128);
    let r = e.finish(tape, 128);
    assert_eq!(r.passes.len(), 1);
    assert_eq!(
        (r.passes[0].pieces[0].pos, r.passes[0].pieces[0].offset),
        (0, 0)
    );
    assert_eq!(
        bl_assets::bwf::read_time_reference(&r.files[0].path).unwrap(),
        Some(0)
    );
    assert_lines_up(&r);
}

#[test]
fn a_punch_on_the_fly_misses_nothing_at_either_end() {
    let d = tempfile::tempdir().unwrap();
    let latency = 400;
    let mut e = Engine::new(latency);
    let tape = Tape::start(plan(d.path(), 1, latency as i64)).unwrap();
    e.playing = true;
    e.run(&tape, 5_000, 64);
    // What the player hears at the key: half the latency is on the way in.
    let heard = |e: &Engine| e.pos - latency as i64 / 2;
    let start = heard(&e);
    tape.punch_in(Window::ALL);
    e.run(&tape, 7_000, 64);
    let end = heard(&e);
    tape.punch_out();
    e.run(&tape, 3_000, 64);
    let r = e.finish(tape, 64);
    let p = r.passes[0].pieces[0];
    assert_eq!((r.passes.len(), p.pos, p.pos + p.length), (1, start, end));
    assert!(!r.passes[0].cut);
    assert!(
        p.offset > 0 && (r.files[0].frames as i64) > p.offset + p.length,
        "all of it is on disk"
    );
    assert_lines_up(&r);
}

#[test]
fn a_disk_that_fills_keeps_what_fitted_and_says_so() {
    let d = tempfile::tempdir().unwrap();
    let room = Arc::new(AtomicU64::new(200_000));
    let open = |p: &Path| {
        let file = File::create(p)?;
        let room = room.clone();
        Ok(Box::new(Filling { file, room }) as Box<dyn Store>)
    };
    let mut e = Engine::new(0);
    e.cycle = Some((0, 9_000));
    e.playing = true;
    let tape = Tape::start_on(plan(d.path(), 2, 0), &open).unwrap();
    tape.record(Window { from: 0, to: 9_000 });
    let started = Instant::now();
    while tape.problem().is_none() {
        e.block(&tape, 256);
        std::thread::sleep(Duration::from_micros(200));
        assert!(started.elapsed().as_secs() < 20);
    }
    assert_eq!(tape.problem().unwrap(), "The disk is full");
    let r = e.finish(tape, 256);
    assert_eq!(r.files.len(), 2);
    assert_eq!(r.problem.as_deref(), Some("The disk is full"));
    assert!(r.passes.iter().filter(|p| !p.cut).count() >= 2);
    let least = r.files.iter().map(|f| f.frames).min().unwrap();
    assert!(least > 20_000);
    for f in &r.files {
        assert_eq!(read(&f.path).len() as u64, f.frames);
        for (i, s) in read(&f.path).iter().enumerate() {
            assert_eq!(*s, song(i as i64 % 9_000));
        }
    }

    // Full before it starts: refused, and nothing is left behind.
    let d = tempfile::tempdir().unwrap();
    room.store(700, Ordering::SeqCst);
    let why = Tape::start_on(plan(d.path(), 3, 0), &open).err().unwrap();
    assert!(why.contains("full"), "{why}");
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
}

/// A drive that's pulled out after so many bytes.
struct Pulled(Filling);

impl std::io::Write for Pulled {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let out = if cfg!(windows) { 1167 } else { 5 };
        let n = self.0.write(b);
        n.map_err(|_| std::io::Error::from_raw_os_error(out))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}
impl std::io::Seek for Pulled {
    fn seek(&mut self, s: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(s)
    }
}
impl Store for Pulled {
    fn cut(&mut self, len: u64) -> std::io::Result<()> {
        self.0.cut(len)
    }
    fn settle(&mut self) -> std::io::Result<()> {
        self.0.settle()
    }
}

#[test]
fn a_drive_pulled_out_is_named_and_whats_on_it_comes_back_with_it() {
    let d = tempfile::tempdir().unwrap();
    let room = Arc::new(AtomicU64::new(200_000));
    let open = |p: &Path| {
        let file = File::create(p)?;
        let room = room.clone();
        Ok(Box::new(Pulled(Filling { file, room })) as Box<dyn Store>)
    };
    let mut e = Engine::new(0);
    e.playing = true;
    let tape = Tape::start_on(plan(d.path(), 1, 0), &open).unwrap();
    tape.record(Window {
        from: 0,
        to: i64::MAX,
    });
    let started = Instant::now();
    while tape.problem().is_none() {
        e.block(&tape, 256);
        std::thread::sleep(Duration::from_micros(200));
        assert!(started.elapsed().as_secs() < 20);
    }
    let said = tape.problem().unwrap();
    assert!(said.starts_with("The song's drive went away"), "{said}");
    // It couldn't come into the song; the drive is plugged in again.
    drop(e.finish(tape, 256));
    let left = crate::left_behind(d.path());
    assert_eq!(left.len(), 1);
    let r = left[0].mend();
    assert!(r.files[0].frames > 40_000, "{}", r.files[0].frames);
    for (i, s) in read(&r.files[0].path).iter().enumerate() {
        assert_eq!(*s, song(i as i64));
    }
}

#[test]
fn a_disk_too_slow_leaves_silence_of_the_same_length() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(0);
    e.playing = true;
    let mut p = plan(d.path(), 1, 0);
    p.rate = 1_000; // ten seconds of it are soon full
    let tape = Tape::start(p).unwrap();
    tape.record(Window::ALL);
    // Faster than any disk: the thread looks a hundred times a second.
    for _ in 0..40 {
        e.run(&tape, 16_000, 160);
        std::thread::sleep(Duration::from_millis(12));
    }
    assert!(tape.lost() > 0);
    let r = e.finish(tape, 160);
    assert!(r.lost > 0);
    let sound = read(&r.files[0].path);
    let silent = |i: usize| sound[i] == 0.0 && song(i as i64) != 0.0;
    let holes = (0..sound.len()).filter(|&i| silent(i)).count();
    assert!(holes as u64 <= r.lost && holes > 0);
    let wrong = (0..sound.len()).find(|&i| !silent(i) && sound[i] != song(i as i64));
    assert_eq!(wrong, None, "what comes after a hole still lines up");
    assert_eq!(r.passes.len(), 1);
    // Every hole is marked, and the marks are where the holes are.
    let gaps = &r.files[0].flaws;
    assert!(!gaps.is_empty() && gaps.iter().all(|g| g.what == Fault::Gap));
    let marked = |i: usize| gaps.iter().any(|g| g.is_in(i as i64, i as i64 + 1));
    let unmarked = (0..sound.len()).find(|&i| silent(i) && !marked(i));
    assert_eq!(unmarked, None);
}

/// Blocks of one level, straight into the tape while the song plays.
fn feed(tape: &Tape, at: &mut i64, blocks: usize, level: &[f32]) {
    for _ in 0..blocks {
        let sound: Vec<Vec<f32>> = level.iter().map(|l| vec![*l; 480]).collect();
        let all: Vec<*const f32> = sound.iter().map(|c| c.as_ptr()).collect();
        let was = Heard {
            clock: *at,
            pos: *at,
            beats: *at as f64 / 24_000.0,
            cycle: None,
        };
        unsafe { tape.rt_block(all.as_ptr(), all.len(), 480, was) };
        *at += 480;
    }
}

fn soon(what: &str, f: impl Fn() -> bool) {
    let began = Instant::now();
    while !f() {
        assert!(began.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_take_that_was_too_loud_is_marked_where_it_was_also_after_a_crash() {
    let d = tempfile::tempdir().unwrap();
    let mut p = plan(d.path(), 2, 0);
    p.channels = 2;
    p.tracks[1].hears = hears(1, 1);
    let tape = Tape::start(p).unwrap();
    tape.record(Window::ALL);
    let mut at = 0;
    feed(&tape, &mut at, 100, &[0.25, 0.25]); // a second
    feed(&tape, &mut at, 1, &[1.5, 0.25]);
    feed(&tape, &mut at, 100, &[0.25, 0.25]);
    tape.dropout();
    feed(&tape, &mut at, 100, &[0.25, 0.25]);
    soon("all heard", || {
        let l = tape.live();
        l.heard == at && l.dropouts == 1 && l.tracks[0].clipped == 1
    });
    let l = tape.live();
    assert_eq!(
        (l.tracks[0].name.as_str(), l.tracks[0].loudest),
        ("Gtr 1", 1.5)
    );
    assert_eq!((l.tracks[1].clipped, l.tracks[1].loudest), (0, 0.25));
    assert_eq!(l.bytes_per_second, 288_000);
    let crash = killed_once(d.path(), |r| {
        let all = r.files[1].flaws.iter();
        all.filter(|f| f.what == Fault::Dropout).count() == 1
            && r.files[0].flaws.iter().any(|f| f.what == Fault::Clipped)
    });
    let whole = tape.finish().unwrap();
    let after = left_behind(crash.path())[0].mend();
    for r in [&whole, &after] {
        let loud = |k: usize| {
            let all = r.files[k].flaws.iter();
            all.filter(|f| f.what == Fault::Clipped)
                .copied()
                .collect::<Vec<_>>()
        };
        let [one] = loud(0)[..] else {
            panic!("{:?}", loud(0))
        };
        assert_eq!((one.from, one.frames), (48_000, 480));
        assert!(loud(1).is_empty());
        let out = r.files[1].flaws.iter().find(|f| f.what == Fault::Dropout);
        let out = out.expect("the dropout is on every track");
        assert!(out.is_in(96_000, 96_480), "{out:?}");
    }
}

#[test]
fn an_input_that_is_dead_shows_as_nothing_and_a_quiet_one_doesnt() {
    let d = tempfile::tempdir().unwrap();
    let mut p = plan(d.path(), 2, 0);
    p.channels = 2;
    p.tracks[1].hears = hears(1, 1);
    let tape = Tape::start(p).unwrap();
    tape.record(Window::ALL);
    let mut at = 0;
    feed(&tape, &mut at, 201, &[0.0, 0.001]);
    soon("all heard", || tape.live().heard == at);
    let said = crate::watch::words(&tape.live(), &crate::watch::Around::default());
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].says, "Nothing is coming in on \"Gtr 1\"");
}

#[test]
fn a_recording_cut_short_by_a_crash_is_found_and_made_whole() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(128);
    e.cycle = Some((2_000, 12_000));
    e.pos = 2_000;
    e.playing = true;
    let tape = Tape::start(plan(d.path(), 2, 128)).unwrap();
    tape.record(Window {
        from: 2_000,
        to: 12_000,
    });
    e.run(&tape, 35_000, 256);
    let after = killed_after(3, d.path());
    e.finish(tape, 256).discard();

    let left = left_behind(after.path());
    assert_eq!(left.len(), 1);
    assert!(left[0].wanted);
    assert_eq!(left[0].names(), ["Gtr 1 take 01", "Gtr 2 take 01"]);
    assert_eq!(left[0].began(), "14:03");
    let r = left[0].mend();
    assert_eq!((r.files.len(), &r.problem), (2, &None));
    assert!(r.passes.iter().filter(|p| !p.cut).count() >= 3);
    assert_lines_up(&r);
    // Not wanted after all.
    drop(r);
    left_behind(after.path()).remove(0).discard();
    assert_eq!(std::fs::read_dir(after.path()).unwrap().count(), 0);
}

/// Whoever asks for leftovers may throw them away: a take that's still being
/// recorded, or that nobody has picked up yet, isn't one.
#[test]
fn a_take_that_is_being_recorded_is_not_a_leftover() {
    let d = tempfile::tempdir().unwrap();
    let files = || std::fs::read_dir(d.path()).unwrap().count();
    let mut e = Engine::new(128);
    e.playing = true;
    let tape = Tape::start(plan(d.path(), 1, 128)).unwrap();
    // Only listening so far, then punched in.
    e.run(&tape, 4_000, 256);
    assert_eq!(left_behind(d.path()), []);
    tape.record(Window {
        from: 0,
        to: i64::MAX,
    });
    e.run(&tape, 30_000, 256);
    for _ in 0..50 {
        assert_eq!(left_behind(d.path()), [], "it's being recorded");
        std::thread::sleep(Duration::from_millis(1));
    }
    let r = e.finish(tape, 256);
    assert_eq!(left_behind(d.path()), [], "somebody has it in hand");
    assert_eq!((r.files.len(), files()), (1, 2));
    // It couldn't be taken into the song: then it is one.
    drop(r);
    let left = left_behind(d.path());
    assert_eq!(left.len(), 1);
    let mended = left[0].mend();
    assert_eq!(left_behind(d.path()), [], "it's being put right");
    drop(mended);
    assert_eq!(left_behind(d.path()).len(), 1);
}

/// One input on two tracks, a pair that starts on an even one, a pair and one
/// of its halves.
#[test]
fn each_track_has_its_own_inputs_also_after_a_crash() {
    let by = [
        hears(2, 1),
        hears(0, 2),
        hears(5, 1),
        hears(2, 1),
        hears(1, 2),
        hears(0, INPUTS),
    ];
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(300);
    (e.cycle, e.pos, e.playing) = (Some((2_000, 12_000)), 2_000, true);
    let tape = Tape::start(plan_of(d.path(), &by, 300)).unwrap();
    tape.record(Window {
        from: 2_000,
        to: 12_000,
    });
    e.run(&tape, 35_000, 256);
    let after = killed_after(3, d.path());
    let r = e.finish(tape, 256);
    assert_eq!((r.lost, &r.problem), (0, &None));
    assert_heard(&r, &by);
    let r = left_behind(after.path())[0].mend();
    assert_eq!(r.problem, None);
    assert!(r.passes.iter().filter(|p| !p.cut).count() >= 3);
    assert_heard(&r, &by);
}

/// Before tracks had inputs of their own, the journal said it for all.
#[test]
fn a_recording_left_by_an_earlier_version_is_still_made_whole() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(64);
    e.playing = true;
    let by = [hears(0, INPUTS); 2];
    let tape = Tape::start(plan_of(d.path(), &by, 64)).unwrap();
    tape.record(Window::ALL);
    e.run(&tape, 9_000, 128);
    let r = e.finish(tape, 128);
    let now = std::fs::read_to_string(&r.journal).unwrap();
    let then = now.replace("\"version\":2", "\"version\":1");
    let then = then.replace(".wav\",\"channels\":6}", ".wav\"}");
    assert!(then.len() < now.len() - 20, "{then}");
    std::fs::write(&r.journal, then).unwrap();
    // That version is long gone, and nobody has its recording in hand.
    drop(r);
    let r = left_behind(d.path())[0].mend();
    assert_eq!(r.problem, None);
    assert_heard(&r, &by);
}

#[test]
fn an_input_that_isnt_there_is_refused_and_leaves_no_files() {
    let d = tempfile::tempdir().unwrap();
    for h in [hears(6, 1), hears(5, 2), hears(0, 0), hears(u16::MAX, 2)] {
        let why = Tape::start(plan_of(d.path(), &[h], 0)).err().unwrap();
        assert!(why.contains("Gtr 1 take 01"), "{why}");
    }
    for channels in [0, MOST_CHANNELS + 1, u16::MAX] {
        let p = Plan {
            channels,
            ..plan(d.path(), 1, 0)
        };
        assert!(Tape::start(p).is_err());
    }
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn playing_along_without_a_punch_leaves_nothing_to_offer() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(0);
    e.playing = true;
    let tape = Tape::start(plan(d.path(), 1, 0)).unwrap();
    e.run(&tape, 9_000, 256);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!tape.is_wanted());
    assert!(!left_behind(killed_now(d.path()).path())[0].wanted);
    let r = e.finish(tape, 256);
    assert!(r.passes.is_empty());
}

#[test]
fn with_the_device_gone_it_still_ends() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(512);
    e.playing = true;
    let tape = Tape::start(plan(d.path(), 1, 512)).unwrap();
    tape.record(Window::ALL);
    e.run(&tape, 5_000, 500);
    let t = Instant::now();
    let r = tape.finish().unwrap();
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(r.passes.len(), 1);
    assert_lines_up(&r);
}

/// Random keys, jumps, cycles and block sizes: every take holds what the
/// song played there, and nothing is out of place.
#[test]
fn random_punch_keys_never_put_a_sample_in_the_wrong_place() {
    let mut seed = 0x2545_F491u32;
    let mut next = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 4) % n
    };
    let cases = std::env::var("BL_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30usize);
    for case in 0..cases {
        let d = tempfile::tempdir().unwrap();
        let latency = [0, 77, 256, 900][next(4) as usize];
        let block = [32, 64, 100, 441][next(4) as usize];
        let mut e = Engine::new(latency);
        let by: Vec<Hears> = (0..1 + next(4))
            .map(|_| {
                let first = next(u32::from(INPUTS)) as u16;
                hears(first, 1 + next(u32::from(INPUTS - first)) as u16)
            })
            .collect();
        let tape = Tape::start(plan_of(d.path(), &by, latency as i64)).unwrap();
        for _ in 0..next(40) {
            match next(8) {
                0 => tape.punch_in(Window::ALL),
                1 => tape.punch_out(),
                2 => {
                    let from = next(3_000) as i64;
                    tape.punch_in(Window {
                        from,
                        to: from + next(3_000) as i64,
                    });
                }
                3 => e.playing = !e.playing,
                4 => e.pos = next(6_000) as i64,
                5 => {
                    let a = next(3_000) as i64;
                    e.cycle = (next(2) == 0).then(|| (a, a + 450 + next(2_000) as i64));
                    if let Some((_, b)) = e.cycle {
                        e.pos = e.pos.min(b);
                    }
                }
                _ => {}
            }
            // Not to a place less than a block before the cycle's end: which
            // part of such a block is which, the engine doesn't say.
            if let Some((a, b)) = e.cycle {
                if e.pos + block as i64 > b {
                    e.pos = a;
                }
            }
            e.run(&tape, next(3_000) as usize, block);
        }
        let r = e.finish(tape, block);
        assert_eq!(r.lost, 0, "case {case}");
        assert_heard(&r, &by);
    }
}

#[test]
fn a_journal_full_of_nonsense_is_survived() {
    let d = tempfile::tempdir().unwrap();
    let mut e = Engine::new(64);
    e.playing = true;
    let tape = Tape::start(plan(d.path(), 1, 64)).unwrap();
    tape.record(Window::ALL);
    e.run(&tape, 4_000, 128);
    let r = e.finish(tape, 128);
    let good = std::fs::read(&r.journal).unwrap();
    for cut in (0..good.len()).step_by(3) {
        std::fs::write(&r.journal, &good[..cut]).unwrap();
        for l in left_behind(d.path()) {
            l.mend();
        }
    }
    let mut seed = 77u32;
    for _ in 0..500 {
        let mut b = good.clone();
        for _ in 0..3 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let i = seed as usize % b.len();
            b[i] = b"0123456789-,{}[]\"x"[(seed >> 9) as usize % 18];
        }
        std::fs::write(&r.journal, &b).unwrap();
        for l in left_behind(d.path()) {
            let _ = (l.names(), l.began());
            assert!(l
                .mend()
                .passes
                .iter()
                .flat_map(|p| &p.pieces)
                .all(|p| p.length > 0));
        }
    }
    // A name that leaves the folder is refused, not followed.
    let sly = String::from_utf8(good)
        .unwrap()
        .replace(" 01.wav", "/../../x.wav");
    std::fs::write(&r.journal, sly).unwrap();
    assert!(left_behind(d.path()).is_empty());
    assert_eq!(passes::to_play(&[]), None);
}

#[test]
fn a_recording_can_be_drawn_while_it_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let plan = Plan {
        folder: dir.path().to_owned(),
        rate: 48_000,
        channels: INPUTS,
        tracks: vec![For {
            node: "vox".into(),
            name: "Vox take 01".into(),
            hears: Hears::default(),
        }],
        latency: 300,
        input_latency: 0,
        date: String::new(),
        time: String::new(),
        note: String::new(),
    };
    let tape = Tape::start(plan).unwrap();
    tape.record(Window::ALL);
    let mut e = Engine::new(300);
    (e.playing, e.pos, e.cycle) = (true, 96_000, Some((96_000, 144_000)));
    let mut d = Drawing::default();
    // Once round, and half of the next.
    for halves in 1..=3 {
        e.run(&tape, 24_000, 256);
        // Its shape is there a moment after it's heard.
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            tape.draw(&mut d);
            let drawn: i64 = d.passes.iter().flatten().map(|p| p.length).sum();
            if drawn >= halves * 24_000 - 1_000 || Instant::now() > until {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert_eq!((d.grain, d.passes.len(), &*d.tracks[0].0), (480, 2, "vox"));
    let (before, now) = (d.passes[0][0], d.passes[1][0]);
    assert_eq!((before.pos, before.length), (96_000, 48_000));
    assert!(
        now.pos == 96_000 && (23_000..=24_300).contains(&now.length),
        "{now:?}"
    );
    let shape = &d.tracks[0].1;
    let sung = shape.get(2..100).unwrap();
    assert!(sung.iter().all(|v| *v > 0.2), "{sung:?}");
    let mut whole = Drawing::default();
    tape.draw(&mut whole);
    assert_eq!(whole.tracks, d.tracks, "bit by bit is the same as at once");
    e.finish(tape, 256);
}
