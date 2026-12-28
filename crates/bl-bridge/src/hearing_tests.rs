//! The session of Compare by ear, with the test in place of the engine: it
//! takes the jobs, "renders" a tone for each and plays the blocks.

use super::*;
use bl_model::{NodeId, NodeKind};

/// Slow enough that seconds of sound are little work.
const RATE: u32 = 8_000;
const S: i64 = RATE as i64;

struct Desk {
    song: Box<Project>,
    deck: Box<Hearing>,
    track: NodeId,
    jobs: Vec<HearJob>,
    at: BridgeHearAt,
    _dir: tempfile::TempDir,
}

fn tone(i: i64, level: f32) -> f32 {
    (i as f32 * 0.31).sin() * level
}

impl Desk {
    fn new() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Song.backline");
        let mut song = crate::project_create_at(root.to_str().unwrap(), "Song").unwrap();
        let track = song.model_mut().add_node(None, NodeKind::AudioTrack, "Vox");
        let deck = hearing_new();
        deck.play_at(f64::from(RATE));
        Desk {
            song,
            deck,
            track: track.unwrap(),
            jobs: Vec::new(),
            at: BridgeHearAt {
                position: 0,
                song_rate: 48_000,
                cycle: -1,
                playing: false,
                recording: false,
            },
            _dir: dir,
        }
    }

    fn turned(&mut self, db: f64) -> ProjectSnapshot {
        self.song.model_mut().set_fader_db(self.track, db).unwrap();
        self.song.model().snapshot()
    }

    fn pair(&mut self, a: f64, b: f64) {
        let pair = Box::new([self.turned(a), self.turned(b)]);
        self.deck.ask(HearAsk::Pair(pair));
    }

    /// One tick of the shell's: jobs are taken, dropped ones let go.
    fn tick(&mut self) -> HearStatus {
        self.deck.follow(&self.song, &self.at);
        self.jobs.retain(|j| j.wanted());
        if self.deck.has_job() {
            self.jobs.push(*self.deck.take_job().unwrap());
        }
        self.deck.status()
    }

    /// Which songs are being rendered: A or B, whole or in part, from where.
    fn names(&self) -> Vec<String> {
        let name = |j: &HearJob| {
            let kind = if j.whole { "whole" } else { "part" };
            format!("{kind} {} {}", ["A", "B"][j.side], j.start)
        };
        self.jobs.iter().map(name).collect()
    }

    /// Render `seconds` more of a job, at the level its fader says.
    fn render(&mut self, k: usize, seconds: i64) {
        let j = &mut self.jobs[k];
        let level = 10f32.powf(j.song.core.rows()[0].fader_db as f32 / 20.0);
        let from = j.start + j.writing.frames() as i64 + j.start.signum() * 20_000;
        for b in (from..from + seconds * S).step_by(512) {
            let l: Vec<f32> = (b..b + 512).map(|i| tone(i, level)).collect();
            j.add(&l, &l).unwrap();
        }
    }

    /// All of both, `seconds` long.
    fn render_both(&mut self, seconds: i64) {
        self.tick();
        self.tick();
        for k in 0..self.jobs.len() {
            self.render(k, seconds);
            self.jobs[k].over(false).unwrap();
        }
        self.jobs.clear();
        self.tick();
    }

    fn block(&self, at: i64, n: usize) -> Vec<f32> {
        let (mut l, mut r) = (vec![9.0; n], vec![9.0; n]);
        // SAFETY: two buffers of `n` samples each.
        unsafe {
            self.deck
                .rt_hear(l.as_mut_ptr(), r.as_mut_ptr(), n as u32, at, true)
        };
        l
    }

    /// Play from `at` until what's asked for is heard. The song is 9s.
    fn heard(&self, at: i64) -> Vec<f32> {
        for _ in 0..2_000 {
            let x = self.block(at, 512);
            if self.deck.0.deck.heard() == Heard::It {
                let _ = x;
                self.block(at, 512);
                return self.block(at + 512, 512);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("never heard");
    }
}

fn close(a: &[f32], from: i64, level: f32) -> bool {
    let near = |(i, x): (usize, &f32)| (x - tone(from + i as i64, level)).abs() < 1e-4;
    a.iter().enumerate().all(near)
}

#[test]
fn both_sides_are_rendered_then_played_from_the_songs_own_place() {
    let mut d = Desk::new();
    d.pair(0.0, -6.0);
    assert!(!d.tick().ready && d.jobs.is_empty(), "nobody listens yet");
    d.deck.ask(HearAsk::Match(false));
    assert!(d.deck.ask(HearAsk::Hear(Hear::A)), "it begins");
    d.tick();
    d.tick();
    assert_eq!(d.names(), ["whole A 0", "whole B 0"]);
    assert_eq!(d.block(0, 512), [9.0; 512], "the song, until it's there");
    d.render(0, 11);
    assert!(!d.tick().ready, "one side isn't enough");
    d.render(1, 11);
    let s = d.tick();
    assert!(s.ready && !s.done);
    assert_eq!(s.louder_db, Some(-60));
    let half = 10f32.powf(-6.0 / 20.0);
    assert!(close(&d.heard(4_000), 4_512, 1.0));
    d.deck.ask(HearAsk::Hear(Hear::B));
    assert!(close(&d.heard(4_000), 4_512, half));
    d.deck.ask(HearAsk::Hear(Hear::Difference));
    assert!(close(&d.heard(4_000), 4_512, 1.0 - half));
    d.deck.ask(HearAsk::Hear(Hear::Song));
    d.block(9_000, 512);
    assert_eq!(d.block(9_512, 512), [9.0; 512]);
}

/// The exit test's: within 0.1 LU, as it's heard.
#[test]
fn matched_the_two_are_as_loud_as_each_other() {
    let mut d = Desk::new();
    d.pair(-1.0, -13.5);
    d.deck.ask(HearAsk::Hear(Hear::A));
    d.render_both(12);
    let mut loud = Vec::new();
    for side in [Hear::A, Hear::B] {
        d.deck.ask(HearAsk::Hear(side));
        d.tick();
        d.heard(0);
        let mut m = bl_meters::Loudness::new(f64::from(RATE), 2);
        // Slowly enough for the disk: the pieces come as they're played.
        for b in 0..(8 * S / 512) {
            let mut x = d.block(b * 512, 512);
            for _ in 0..500 {
                if d.deck.0.deck.heard() == Heard::It {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
                x = d.block(b * 512, 512);
            }
            m.process(&[&x, &x]);
        }
        loud.push(m.integrated());
    }
    println!("  {:.2} and {:.2} LUFS", loud[0], loud[1]);
    assert!((loud[0] - loud[1]).abs() < 0.1, "{loud:?}");
}

#[test]
fn far_into_the_song_the_part_around_the_playhead_comes_first() {
    let mut d = Desk::new();
    d.pair(0.0, -6.0);
    d.at.position = 48_000 * 100;
    d.deck.ask(HearAsk::Hear(Hear::B));
    for _ in 0..5 {
        d.tick();
    }
    // Half a second before it, and what gets the plugins going before that.
    let start = (100 * S - S / 2 - S * 5 / 2) / 512 * 512;
    let part = |side| format!("part {side} {start}");
    assert_eq!(
        d.names(),
        [part("A"), part("B"), "whole A 0".into(), "whole B 0".into()]
    );
    assert!(d.jobs[2].waits() && !d.jobs[0].waits());
    assert!(d.jobs[0].most() > 30 * S);
    d.render(0, 15);
    d.render(1, 15);
    assert!(d.tick().ready);
    d.heard(100 * S);
    assert!(
        !d.jobs[2].waits(),
        "ten seconds are there: on with the rest"
    );
    // Somewhere else, and left there.
    d.at.position = 48_000 * 300;
    assert!(!d.tick().ready);
    assert!(!d
        .names()
        .iter()
        .any(|n| n.contains("part") && !n.contains(&start.to_string())));
    std::thread::sleep(SETTLED);
    d.tick();
    d.tick();
    let parts = d.names().iter().filter(|n| n.contains("part")).count();
    assert_eq!(parts, 2, "the old ones were given up: {:?}", d.names());
    assert!(!d.names().contains(&part("A")));
}

#[test]
fn the_same_two_again_take_no_rendering() {
    let mut d = Desk::new();
    d.pair(0.0, -6.0);
    d.deck.ask(HearAsk::Hear(Hear::A));
    d.render_both(11);
    assert!(d.deck.status().done);
    d.deck.ask(HearAsk::Stop);
    d.tick();
    let nothing = HearStatus {
        matched: true,
        ..Default::default()
    };
    assert_eq!(d.deck.status(), nothing);
    d.pair(0.0, -6.0);
    d.deck.ask(HearAsk::Hear(Hear::B));
    let s = d.tick();
    assert!(s.ready && s.done && d.jobs.is_empty());
    d.heard(3 * S);
}

#[test]
fn two_that_sound_the_same_are_one_render_and_leave_nothing() {
    let mut d = Desk::new();
    d.pair(-2.0, -2.0);
    d.deck.ask(HearAsk::Hear(Hear::Difference));
    d.render_both(11);
    assert!(d.deck.status().done);
    assert!(d.heard(S).iter().all(|x| *x == 0.0));
}

#[test]
fn an_edit_begins_only_its_own_side_again_once_the_song_is_left_alone() {
    let mut d = Desk::new();
    d.pair(0.0, -6.0);
    d.deck.ask(HearAsk::Hear(Hear::A));
    d.tick();
    d.tick();
    let a = d.jobs[0].alive.clone();
    for db in [-7.0, -8.0, -9.0] {
        d.pair(0.0, db);
        assert!(d.tick().again);
        assert_eq!(d.jobs.len(), 2, "not at every step of a fader");
    }
    std::thread::sleep(LEFT_ALONE);
    assert!(!d.tick().again);
    assert_eq!(d.names(), ["whole A 0", "whole B 0"]);
    assert!(Arc::ptr_eq(&d.jobs[0].alive, &a), "A goes on");
    assert_eq!(d.jobs[1].song.core.rows()[0].fader_db, -9.0);
    // Undone: what was rendered of it then is still good.
    d.render_both(11);
    d.pair(0.0, -6.0);
    std::thread::sleep(LEFT_ALONE);
    d.tick();
    d.render_both(11);
    d.pair(0.0, -9.0);
    std::thread::sleep(LEFT_ALONE);
    assert!(d.tick().done && d.jobs.is_empty());
}

#[test]
fn what_you_listen_to_plays_on_while_the_other_side_is_rendered_again() {
    let mut d = Desk::new();
    d.pair(-6.0, 0.0);
    d.deck.ask(HearAsk::Hear(Hear::A));
    d.render_both(11);
    let was = d.heard(S);
    d.pair(-6.0, 3.0);
    std::thread::sleep(LEFT_ALONE);
    assert!(!d.tick().done);
    // As loud as before, too: the other's loudness isn't known yet.
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(1));
        d.block(S, 512);
        assert!(d.block(S + 512, 512) == was);
        assert!(d.tick().lit);
    }
    d.render_both(11);
    assert!(d.deck.status().done);
}

#[test]
fn a_recording_is_made_to_the_song_itself() {
    let mut d = Desk::new();
    d.pair(0.0, -6.0);
    d.deck.ask(HearAsk::Hear(Hear::A));
    d.render_both(11);
    d.heard(S);
    (d.at.recording, d.at.playing) = (true, true);
    let s = d.tick();
    assert!(s.asked == Hear::Song && s.said.contains("record"), "{s:?}");
    d.block(5 * S, 512);
    assert_eq!(d.block(5 * S + 512, 512), [9.0; 512]);
}

#[test]
fn what_goes_wrong_is_said_and_the_song_is_heard() {
    // In no folder.
    let mut d = Desk::new();
    let song = std::mem::replace(&mut d.song, crate::project_new().unwrap());
    d.pair_of(song);
    d.deck.ask(HearAsk::Hear(Hear::A));
    let s = d.tick();
    assert!(s.said.contains("Save the song") && s.asked == Hear::Song);
    // No device.
    let mut d = Desk::new();
    d.deck = hearing_new();
    d.pair(0.0, -1.0);
    d.deck.ask(HearAsk::Hear(Hear::A));
    assert!(d.tick().said.contains("audio isn't running"));
    // A render that can't be made, and one with files missing.
    let mut d = Desk::new();
    d.pair(0.0, -1.0);
    d.deck.ask(HearAsk::Hear(Hear::A));
    d.tick();
    d.tick();
    let lacks = Missing {
        sounds: 2,
        plugins: 1,
    };
    d.jobs[0].lacks(2, 1);
    // Said at once, not only when it's done.
    assert_eq!(d.tick().missing, [lacks, Missing::default()]);
    d.render(0, 11);
    d.jobs[0].over(false).unwrap();
    d.jobs[1].failed("something in it can't be read");
    let s = d.tick();
    assert_eq!(
        s.said,
        "B couldn't be rendered: something in it can't be read."
    );
    assert!(s.asked == Hear::Song && !d.deck.has_job());
}

impl Desk {
    /// Two songs that are in no folder.
    fn pair_of(&mut self, was: Box<Project>) {
        let s = was.model().snapshot();
        self.deck.ask(HearAsk::Pair(Box::new([s.clone(), s])));
    }
}

#[test]
fn the_filler_ends_with_the_last_handle() {
    let d = hearing_new();
    let weak = Arc::downgrade(&d.0);
    let other = d.share();
    drop(d);
    assert!(weak.upgrade().is_some());
    drop(other);
    let begun = Instant::now();
    while weak.strong_count() > 0 && begun.elapsed().as_secs() < 5 {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(weak.strong_count(), 0);
}

/// Anything in any order: nothing hangs, panics or plays what's not a sound.
#[test]
fn whatever_is_asked_in_any_order_it_stays_sound() {
    let mut d = Desk::new();
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..600 {
        match next(12) {
            0 => {
                let (a, b) = (next(3) as f64, next(3) as f64);
                d.pair(-a, -b);
            }
            1..=3 => {
                let what = [Hear::A, Hear::B, Hear::Difference, Hear::Song];
                d.deck.ask(HearAsk::Hear(what[next(4) as usize]));
            }
            4 => {
                d.deck.ask(HearAsk::Match(next(2) == 0));
            }
            5 if next(8) == 0 => {
                d.deck.ask(HearAsk::Stop);
            }
            6 => d.at.position = next(48_000 * 200) as i64,
            7 => d.at.cycle = next(48_000 * 100) as i64 - 1,
            8 => d.at.recording = next(6) == 0,
            9 if !d.jobs.is_empty() => {
                let k = next(d.jobs.len() as u64) as usize;
                d.render(k, 1 + next(3) as i64);
                if next(4) == 0 {
                    let j = d.jobs.remove(k);
                    let mut j = j;
                    match next(5) {
                        0 => j.failed("it can't"),
                        n => {
                            let cut = j.most() > 0;
                            j.lacks(u32::from(n == 1), 0);
                            j.over(cut).unwrap();
                        }
                    }
                }
            }
            10 if next(20) == 0 => d.deck.play_at([8_000.0, 9_000.0][next(2) as usize]),
            _ => {}
        }
        d.tick();
        let at = d.at.position * S / 48_000;
        let x = d.block(at + next(700) as i64, 1 + next(600) as usize);
        assert!(x.iter().all(|x| x.is_finite() && x.abs() <= 20.0));
    }
    d.deck.ask(HearAsk::Stop);
    d.tick();
    assert!(d.jobs.is_empty());
    d.block(0, 600);
    assert_eq!(d.block(600, 512), [9.0; 512]);
}
