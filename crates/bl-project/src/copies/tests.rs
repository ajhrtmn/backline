use super::next::Job;
use super::*;
use crate::ProjectBundle;
use bl_dsp::stretcher::{Failed, Job as Stretch, Read, Write};
use bl_model::{Patches, Repeat};
use proptest::prelude::*;
use std::path::Path;
use std::sync::atomic::AtomicUsize;

const RATE: u32 = 48_000;
const SEC: i64 = 48_000;
const LONG: Duration = Duration::from_secs(60);

fn write(path: &Path, frames: usize, f: impl Fn(usize) -> f32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames {
        w.write_sample(f(i)).unwrap();
    }
    w.finalize().unwrap();
}

/// A song folder with recordings of these lengths, and their asset ids.
fn song(lengths: &[usize], settings: Settings) -> (tempfile::TempDir, ProjectBundle, Vec<String>) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("S.backline"), "S", Some(1)).unwrap();
    b.stretch_with(settings);
    let ids = lengths.iter().enumerate().map(|(k, &n)| {
        let file = d.path().join(format!("{k}.wav"));
        // All different, so none is taken for another.
        write(&file, n, |i| ((i + k) as f32 * 0.03).sin() * 0.4);
        let kind = bl_assets::AssetKind::Audio;
        b.folder_mut()
            .import(&file, kind, &k.to_string())
            .unwrap()
            .id
    });
    let ids = ids.collect();
    (d, b, ids)
}

fn even(speed: f64) -> Sound {
    Sound::Even {
        speed,
        from: 0,
        to: 300 * 48_000,
    }
}

fn want(asset: &str, sound: Sound, start: i64, length: i64) -> Want {
    Want {
        id: copy_id(asset, &sound, 0, &Patches::default(), RATE),
        asset: asset.into(),
        sound,
        transpose: 0,
        patches: Patches::default(),
        uses: vec![Use {
            start,
            end: start + length,
            offset: 0,
            repeat: Repeat::default(),
        }],
    }
}

fn files(dir: &Path) -> Vec<String> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut v: Vec<String> = all
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Does what it's told: waits, fails, breaks.
struct Fake {
    /// Goes on only once this is set, or until it's told to stop.
    gate: AtomicBool,
    breaks: bool,
    started: AtomicUsize,
}

impl Fake {
    fn new(open: bool, breaks: bool) -> Arc<Fake> {
        Arc::new(Fake {
            gate: AtomicBool::new(open),
            breaks,
            started: AtomicUsize::new(0),
        })
    }
}

impl Stretcher for Fake {
    fn name(&self) -> &'static str {
        "fake1"
    }
    fn stretch(
        &self,
        job: &Stretch,
        read: &mut Read,
        write: &mut Write,
        go: &dyn Fn() -> bool,
    ) -> Result<(), Failed> {
        self.started.fetch_add(1, Ordering::SeqCst);
        // Half a file is there before it waits.
        let half = vec![vec![0.5f32; 1_000]; job.channels];
        write(&half.iter().map(|c| &c[..]).collect::<Vec<_>>())?;
        while !self.gate.load(Ordering::SeqCst) {
            if !go() {
                return Err(Failed::Stopped);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!self.breaks, "a fault in the stretcher");
        Light.stretch(job, read, &mut |_| Ok(()), go)
    }
}

fn with(stretcher: Arc<dyn Stretcher>) -> Settings {
    Settings {
        stretcher,
        workers: (2, 1),
        ..Settings::default()
    }
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !f() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether any sound at the playhead has nothing to play yet.
fn waits(c: &Copies) -> bool {
    let ids: Vec<String> = c.0.lock().entries.keys().cloned().collect();
    c.waits(ids.iter().map(String::as_str))
}

#[test]
fn a_sound_gets_quick_copies_from_the_playhead_on_and_then_its_good_one() {
    let fake = Fake::new(false, false);
    let (_d, b, ids) = song(&[60 * 48_000], with(fake.clone()));
    let c = b.copies().clone();
    c.playhead(30 * SEC);
    let w = want(&ids[0], even(1.25), 0, 48 * SEC);
    let id = w.id.clone();
    b.want_copies(vec![w.clone()]);
    assert_eq!(c.have(&id), Have::Pieces(vec![]));
    assert!(waits(&c));
    assert_eq!(c.left(), (1, 1));
    // From just before the playhead to the end, without a gap.
    let whole = |h: Have| match h {
        Have::Pieces(p) => {
            p.windows(2).all(|w| w[0].1 == w[1].0)
                && p.first().is_some_and(|p| p.0 > 29 * SEC && p.0 <= 30 * SEC)
                && p.last().unwrap().1 == 48 * SEC
        }
        Have::Whole => panic!("the good copy can't be done"),
    };
    until("quick copies to the end", || whole(c.have(&id)));
    assert!(!waits(&c));
    let Have::Pieces(p) = c.have(&id) else {
        panic!("no pieces");
    };
    let quick = c.path(&piece_id(&id, p[0].0)).unwrap();
    let margin = 2 * quick_margin(RATE);
    let n = crate::media::probe(&quick).unwrap().frames as i64;
    assert_eq!(n, p[0].1 - p[0].0 + margin);
    assert!(c.path(&id).is_err(), "never the good one before it's done");
    fake.gate.store(true, Ordering::SeqCst);
    c.wait(LONG).unwrap();
    assert_eq!(c.have(&id), Have::Whole);
    assert_eq!(c.left(), (0, 0));
    assert!(c.path(&id).is_ok());
    // The engine may still read the quick ones; two looks later it doesn't.
    assert!(quick.exists());
    c.tidy();
    assert!(quick.exists());
    c.tidy();
    assert!(!quick.exists());
}

#[test]
fn a_good_copy_is_as_long_as_its_map_says_and_is_found_again() {
    let (_d, b, ids) = song(&[96_000, 1, 0], Settings::default());
    let along = |points: Vec<(u64, u64)>| {
        Sound::Along(Arc::new(Along {
            starts: 0,
            from: 0,
            repeat: Repeat::default(),
            points,
        }))
    };
    let ramp = along(vec![(0, 0), (48_000, 40_000), (96_000, 100_000)]);
    // A bar more than was recorded: only what there is of it.
    let past = along(vec![(0, 0), (48_000, 24_000), (192_000, 96_000)]);
    let wants = vec![
        want(&ids[0], even(0.7), 0, SEC),
        want(&ids[0], ramp, 0, SEC),
        want(&ids[0], past, 0, SEC),
        want(&ids[1], even(3.0), 0, SEC),
        want(&ids[2], even(3.0), 0, SEC),
    ];
    b.want_copies(wants.clone());
    let c = b.copies();
    c.wait(LONG).unwrap();
    let frames = |c: &Copies, w: &Want| {
        let p = c.path(&w.id).unwrap();
        crate::media::probe(p).unwrap().frames
    };
    let got: Vec<u64> = wants.iter().map(|w| frames(c, w)).collect();
    assert_eq!(got, [137_143, 100_000, 48_000, 1, 1]);
    // Changed away and back: nothing is made again.
    b.want_copies(vec![]);
    assert!(c.path(&wants[0].id).is_err());
    b.want_copies(wants.clone());
    assert_eq!(c.left(), (0, 0));
    assert_eq!(c.have(&wants[1].id), Have::Whole);
}

#[test]
fn a_loop_goes_round_in_its_file_as_in_its_recording() {
    let (_d, b, ids) = song(&[96_000], Settings::default());
    let a = Along {
        starts: 0,
        from: 10_000,
        repeat: Repeat {
            from: 5_000,
            length: 30_000,
        },
        points: vec![(0, 0), (100_000, 100_000)],
    };
    let w = want(&ids[0], Sound::Along(Arc::new(a)), 0, 100_000);
    b.want_copies(vec![w.clone()]);
    b.copies().wait(LONG).unwrap();
    let (_, y) = crate::media::read_audio(&b.playable_path(&w.id).unwrap()).unwrap();
    // One frame for one: the light stretcher leaves it as it is.
    for (i, v) in y.iter().enumerate().step_by(997) {
        let from = 5_000 + (10_000 + i) % 30_000;
        let x = (from as f32 * 0.03).sin() * 0.4;
        assert!((v - x).abs() < 1e-3, "{i}: {v}, not {x}");
    }
}

#[test]
fn what_nobody_wants_any_more_stops_where_it_is_and_leaves_nothing() {
    let fake = Fake::new(false, false);
    let (_d, b, ids) = song(&[960_000; 4], with(fake.clone()));
    let c = b.copies();
    let wants: Vec<Want> = ids
        .iter()
        .map(|a| want(a, even(1.1), 0, 18 * SEC))
        .collect();
    b.want_copies(wants);
    until("work", || fake.started.load(Ordering::SeqCst) >= 2);
    b.want_copies(vec![]);
    let cache = b.cache_dir();
    until("the half-made files are gone", || {
        files(&cache.join(STRETCHED_DIR)).is_empty()
    });
    assert_eq!(c.left(), (0, 0));
    c.tidy();
    c.tidy();
    until("the quick ones too", || {
        c.tidy();
        files(&cache.join(QUICK_DIR)).is_empty()
    });
    // Closing in the middle of it is quick, and leaves nothing either.
    b.want_copies(vec![want(&ids[0], even(1.2), 0, SEC)]);
    until("more work", || fake.started.load(Ordering::SeqCst) >= 3);
    let t = Instant::now();
    b.close().unwrap();
    assert!(t.elapsed() < Duration::from_secs(2));
    assert!(files(&cache.join(STRETCHED_DIR)).is_empty());
    assert!(!cache.join(QUICK_DIR).exists());
}

#[test]
fn a_full_disk_is_said_once_and_can_be_tried_again() {
    let settings = Settings {
        room: Some(100_000),
        ..Settings::default()
    };
    let (_d, b, ids) = song(&[960_000], settings);
    let c = b.copies();
    let w = want(&ids[0], even(1.1), 0, 18 * SEC);
    b.want_copies(vec![w.clone()]);
    assert!(c.wait(LONG).is_err());
    let said = c.problems();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("couldn't stretch"), "{said:?}");
    assert!(c.problems().is_empty());
    assert!(files(&b.cache_dir().join(STRETCHED_DIR)).is_empty());
    assert!(!waits(c), "it won't come, so nothing waits for it");
    // Asked for once more, it's tried once more; then the reason is given.
    assert_eq!(c.hurry(&[&w.id]), Ok(1));
    assert!(c.wait(LONG).is_err());
    assert!(c.hurry(&[&w.id]).is_err());
}

#[test]
fn a_full_disk_is_given_room_from_copies_the_song_no_longer_plays() {
    let (_d, mut b, ids) = song(&[96_000], Settings::default());
    b.want_copies(vec![want(&ids[0], even(1.5), 0, SEC)]);
    b.copies().wait(LONG).unwrap();
    let old = files(&b.cache_dir().join(STRETCHED_DIR));
    // A bounce being written isn't an old file.
    let [unused, printing] = ["old.wav", "print-1-2.wav"].map(|f| b.cache_dir().join(f));
    for f in [&unused, &printing] {
        std::fs::write(f, [0; 99]).unwrap();
    }
    b.stretch_with(Settings {
        room: Some(1_000),
        ..Settings::default()
    });
    b.want_copies(vec![want(&ids[0], even(1.1), 0, SEC)]);
    assert!(b.copies().wait(LONG).is_err());
    let now = files(&b.cache_dir().join(STRETCHED_DIR));
    assert!(!old.is_empty() && now.is_empty(), "{now:?}");
    assert!(!unused.exists() && printing.exists());
}

/// Each time it's begun it waits for its turn.
struct Turns {
    begun: AtomicUsize,
    may: AtomicUsize,
}

impl Stretcher for Turns {
    fn name(&self) -> &'static str {
        "turns1"
    }
    fn stretch(
        &self,
        job: &Stretch,
        read: &mut Read,
        write: &mut Write,
        go: &dyn Fn() -> bool,
    ) -> Result<(), Failed> {
        let turn = self.begun.fetch_add(1, Ordering::SeqCst) + 1;
        while self.may.load(Ordering::SeqCst) < turn {
            if !go() {
                return Err(Failed::Stopped);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Light.stretch(job, read, write, go)
    }
}

#[test]
fn a_copy_whose_cache_is_cleared_again_and_again_is_still_made() {
    let turns = Arc::new(Turns {
        begun: AtomicUsize::new(0),
        may: AtomicUsize::new(0),
    });
    let (_d, b, ids) = song(&[9_600], with(turns.clone()));
    let w = want(&ids[0], even(1.5), 0, 6_400);
    b.want_copies(vec![w.clone()]);
    for k in 1..=TRIES_AND_MORE {
        until("another try", || turns.begun.load(Ordering::SeqCst) >= k);
        b.clear_cache().unwrap();
        turns.may.store(k, Ordering::SeqCst);
    }
    turns.may.store(usize::MAX, Ordering::SeqCst);
    b.copies().wait(LONG).unwrap();
    assert!(b.copies().path(&w.id).is_ok());
    assert!(b.copies().problems().is_empty());
}

/// More often than a copy is begun again after what the disk did.
const TRIES_AND_MORE: usize = 6;

#[test]
fn a_cleared_cache_is_made_again() {
    let (_d, b, ids) = song(&[96_000], Settings::default());
    let c = b.copies();
    let w = want(&ids[0], even(1.1), 0, SEC);
    b.want_copies(vec![w.clone()]);
    c.wait(LONG).unwrap();
    let before = c.version();
    b.clear_cache().unwrap();
    assert!(c.path(&w.id).is_err());
    assert_ne!(c.version(), before);
    c.wait(LONG).unwrap();
    assert!(c.path(&w.id).is_ok());
    // And when a freeze is the first to notice.
    b.clear_cache().unwrap();
    assert_eq!(c.hurry(&[&w.id]), Ok(1));
    c.wait(LONG).unwrap();
    assert_eq!(c.hurry(&[&w.id]), Ok(0));
}

#[test]
fn the_cache_keeps_to_its_limit_and_loses_the_longest_unused_first() {
    // Each copy is about 0.36 MB; two unused ones fit.
    let settings = Settings {
        limit: 800_000,
        workers: (1, 0),
        ..Settings::default()
    };
    let (_d, b, ids) = song(&[96_000], settings);
    let c = b.copies();
    let w = |s: f64| want(&ids[0], even(s), 0, SEC);
    let speeds = [1.01, 1.02, 1.03, 1.04];
    let mut path = Vec::new();
    for s in speeds {
        b.want_copies(vec![w(s)]);
        c.wait(LONG).unwrap();
        path.push(c.path(&w(s).id).unwrap());
        std::thread::sleep(Duration::from_millis(20));
    }
    let there: Vec<bool> = path.iter().map(|p| p.exists()).collect();
    assert_eq!(there, [false, true, true, true]);
    // Going back to one makes it the newest.
    b.want_copies(vec![w(1.02)]);
    std::thread::sleep(Duration::from_millis(20));
    b.want_copies(vec![w(1.05)]);
    c.wait(LONG).unwrap();
    let there: Vec<bool> = path.iter().map(|p| p.exists()).collect();
    assert_eq!(there, [false, true, false, true]);
    // What the song plays stays, however much it is.
    b.want_copies(speeds.iter().map(|s| w(*s)).collect());
    c.wait(LONG).unwrap();
    assert!(speeds.iter().all(|s| c.path(&w(*s).id).is_ok()));
}

#[test]
fn the_cache_keeps_what_the_other_alternates_play() {
    let settings = Settings {
        limit: 800_000,
        workers: (1, 0),
        ..Settings::default()
    };
    let (_d, b, ids) = song(&[96_000], settings);
    let c = b.copies();
    let w = |s: f64| want(&ids[0], even(s), 0, SEC);
    let play = |s: &[f64]| {
        for s in s {
            b.want_copies(vec![w(*s)]);
            c.wait(LONG).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        c.path(&w(s[s.len() - 1]).id).unwrap()
    };
    // Main plays one speed; in another Alternate, more than the cache holds.
    let mains = play(&[1.01]);
    c.leave("main");
    play(&[1.02, 1.03, 1.04, 1.05, 1.06]);
    assert!(mains.exists());
    // Gone, or opened again and playing something else, it has no claim.
    c.come_to("main");
    play(&[1.07, 1.08]);
    assert!(!mains.exists());
}

#[test]
fn a_fault_in_the_stretcher_costs_one_copy_not_the_rest() {
    let (_d, b, ids) = song(&[96_000, 96_000], with(Fake::new(true, true)));
    let c = b.copies();
    let wants: Vec<Want> = ids.iter().map(|a| want(a, even(1.1), 0, SEC)).collect();
    b.want_copies(wants.clone());
    until("both give up", || c.left().0 == 0);
    assert_eq!(c.problems().len(), 2);
    // Quick copies still play.
    for w in &wants {
        until("a quick copy", || c.have(&w.id) != Have::Pieces(vec![]));
    }
    assert!(files(&b.cache_dir().join(STRETCHED_DIR)).is_empty());
}

#[test]
fn a_recording_that_is_missing_or_broken_is_a_reason_not_a_crash() {
    let (_d, b, ids) = song(&[96_000], Settings::default());
    let c = b.copies();
    b.want_copies(vec![want("a-none", even(1.1), 0, SEC)]);
    assert!(c.wait(LONG).unwrap_err().contains("no asset"));
    let id = copy_id("a-none", &even(1.1), 0, &Patches::default(), RATE);
    assert!(c.hurry(&[&id]).is_err());
    let file = b.playable(&ids[0]).unwrap();
    std::fs::write(&file, b"RIFF not really").unwrap();
    b.want_copies(vec![want(&ids[0], even(1.1), 0, SEC)]);
    assert!(c.wait(LONG).is_err());
}

/// Eight hours of silence with a little sound late in it, on a file that
/// takes no room: the first quick copy there comes as fast as any.
#[test]
fn deep_in_a_very_long_recording_is_as_near_as_its_start() {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("S.backline"), "S", Some(1)).unwrap();
    b.stretch_with(with(Fake::new(false, false)));
    let hour = 3_600 * SEC;
    let file = d.path().join("day.wav");
    let bytes = 8 * hour as u64 * 4;
    crate::rf64::tests::write_rf64(&file, RATE, 2, &[100, -100], bytes);
    // Moved in, not copied: a copy wouldn't be sparse.
    let kind = bl_assets::AssetKind::Audio;
    let asset = b.folder_mut().adopt(&file, kind, "day").unwrap().id;
    let sound = Sound::Even {
        speed: 1.5,
        from: 0,
        to: 8 * hour as u64,
    };
    let w = want(&asset, sound, 0, 5 * hour);
    let c = b.copies();
    c.playhead(4 * hour);
    let t = Instant::now();
    b.want_copies(vec![w.clone()]);
    until("something to play", || !waits(c));
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

/// Nothing made yet of these sounds: name, first second, seconds long.
fn state(uses: &[(&str, i64, i64)]) -> State {
    let mut st = State {
        rate: RATE,
        ..State::default()
    };
    for (id, start, length) in uses {
        let mut w = want("a", even(1.1), start * SEC, length * SEC);
        w.id = id.to_string();
        let e = Entry {
            want: w,
            source: Err(String::new()),
            file: PathBuf::new(),
            good: Good::Missing,
            pieces: Default::default(),
            quick: false,
            quick_failed: false,
            urgent: false,
            ready: None,
            go: Arc::default(),
        };
        st.entries.insert(id.to_string(), e);
    }
    st
}

/// A computer that makes copies hardly faster than they're played.
#[test]
fn once_it_plays_the_next_quick_copy_is_there_in_time_on_a_slow_computer_too() {
    for speed in [1.6, 2.2, 4.0, 30.0] {
        let mut st = state(&[("a", 0, 120)]);
        let mut at = 10 * SEC;
        let mut there = 0;
        while let Some(Job::Quick(id, from, to)) = st.next(at, true) {
            // Making it, and a moment until the engine has it.
            at += ((to - from) as f64 / speed) as i64 + SEC / 25;
            assert!(there == 0 || at < there, "{speed}: late at {at}");
            there = to;
            let p = Piece {
                to,
                file: PathBuf::new(),
            };
            st.entries.get_mut(&id).unwrap().pieces.insert(from, p);
        }
        assert!(there >= at + 10 * SEC, "{speed}: {there} at {at}");
    }
}

#[test]
fn what_is_heard_soonest_comes_first() {
    let piece = |st: &mut State, id: &str, from: i64, to: i64| {
        let p = Piece {
            to,
            file: PathBuf::new(),
        };
        st.entries.get_mut(id).unwrap().pieces.insert(from, p);
    };
    let quick = |id: &str, a: f64, b: f64| {
        let s = |x: f64| (x * SEC as f64).round() as i64;
        Some(Job::Quick(id.into(), s(a), s(b)))
    };
    let mut st = state(&[
        ("past", 0, 8),
        ("now", 5, 60),
        ("soon", 12, 9),
        ("far", 90, 9),
    ]);
    let at = 10 * SEC;
    // Two seconds under the playhead, a touch early.
    assert_eq!(st.next(at, true), quick("now", 4.9, 6.9));
    piece(&mut st, "now", 49 * SEC / 10, 8 * SEC);
    // Then what comes in two seconds, before this one runs out in three.
    assert_eq!(st.next(at, true), quick("soon", 0.0, 2.0));
    piece(&mut st, "soon", 0, 9 * SEC);
    // The further ahead, the longer, up to ten seconds.
    assert_eq!(st.next(at, true), quick("now", 8.0, 11.0));
    piece(&mut st, "now", 8 * SEC, 20 * SEC);
    assert_eq!(st.next(at, true), quick("now", 20.0, 30.0));
    piece(&mut st, "now", 20 * SEC, 30 * SEC);
    // Enough ahead: now good copies, nearest first, what's past last.
    assert_eq!(st.next(at, true), None);
    let mut order = Vec::new();
    while let Some(Job::Good(id)) = st.next(at, false) {
        st.entries.get_mut(&id).unwrap().good = Good::Making;
        order.push(id);
    }
    assert_eq!(order, ["now", "soon", "far", "past"]);
    // What someone waits for goes before them all.
    let mut st = state(&[("now", 5, 60), ("far", 900, 9)]);
    piece(&mut st, "now", 0, 60 * SEC);
    st.entries.get_mut("far").unwrap().urgent = true;
    assert_eq!(st.next(at, false), Some(Job::Good("far".into())));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// Sounds come and go, the playhead jumps, the cache is cleared: in the
    /// end every sound wanted is there, whole, and as long as it should be.
    #[test]
    fn whatever_happens_the_song_ends_up_with_its_good_copies(
        steps in prop::collection::vec((0u8..8, 0usize..3, 0u32..5, 0i64..40), 1..25),
        lengths in prop::array::uniform3(0usize..200_000),
    ) {
        let (_d, b, ids) = song(&lengths, Settings { workers: (3, 1), limit: 1_000_000, ..Settings::default() });
        let c = b.copies();
        let mut wants: Vec<Want> = Vec::new();
        for (what, asset, speed, at) in steps {
            match what {
                0..=3 => {
                    let s = 0.5 + f64::from(speed) * 0.37;
                    let length = (lengths[asset] as f64 / s) as i64;
                    wants.push(want(&ids[asset], even(s), at * SEC / 4, length.max(1)));
                    b.want_copies(wants.clone());
                }
                4 if !wants.is_empty() => {
                    wants.remove(at as usize % wants.len());
                    b.want_copies(wants.clone());
                }
                5 => c.playhead(at * SEC / 4),
                6 => b.clear_cache().unwrap(),
                _ => std::thread::sleep(Duration::from_millis(at as u64)),
            }
            for w in &wants {
                if let Have::Pieces(p) = c.have(&w.id) {
                    prop_assert!(p.windows(2).all(|w| w[0].1 <= w[1].0), "{p:?}");
                }
            }
            c.tidy();
        }
        // A cache cleared while a file was being moved into it.
        for _ in 0..3 {
            let all: Vec<&str> = wants.iter().map(|w| w.id.as_str()).collect();
            let _ = c.hurry(&all);
            let _ = c.wait(LONG);
        }
        for w in &wants {
            let Sound::Even { speed, .. } = w.sound else { unreachable!() };
            let n = lengths[ids.iter().position(|a| *a == w.asset).unwrap()];
            let path = c.path(&w.id).map_err(TestCaseError::fail)?;
            let info = crate::media::probe(path).unwrap();
            prop_assert_eq!(info.frames, ((n as f64 / speed).round() as u64).max(1));
        }
    }
}
