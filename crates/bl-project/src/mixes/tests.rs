use super::*;

const RATE: u32 = 8_000;
const KEY: &str = "0123456789abcdef0123456789abcdef";

fn at(i: i64) -> f32 {
    (i as f32 * 0.05).sin() * 0.5
}

/// `frames` of a tone from song frame `from` on, in blocks as the engine
/// makes them.
fn write(w: &mut Writing, from: i64, frames: i64, level: f32) {
    let all: Vec<f32> = (from..from + frames).map(|i| at(i) * level).collect();
    for l in all.chunks(512) {
        let r: Vec<f32> = l.iter().map(|x| -x).collect();
        w.add(l, &r).unwrap();
    }
}

fn files(cache: &Path) -> Vec<String> {
    let all = std::fs::read_dir(cache.join(DIR)).into_iter().flatten();
    let mut all: Vec<String> = all
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

fn whole(m: &Mixes, key: &str, frames: i64) -> Arc<Mix> {
    let mut w = m.begin(RATE, 0, 0, Some(key)).unwrap();
    write(&mut w, 0, frames, 1.0);
    w.finish(true, true).unwrap();
    w.mix().clone()
}

#[test]
fn a_render_can_be_played_while_it_is_written() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    // From the middle of the song, after some that's only to get going.
    let from = PIECE as i64 * 2 + 700;
    let mut w = m.begin(RATE, from, 1_000, None).unwrap();
    write(&mut w, from - 1_000, 1_000 + 50_000, 1.0);
    let mix = w.mix().clone();
    let (start, until, end) = mix.rendered();
    assert_eq!((start, end), (from, None));
    assert!((from + 50_000 - TOLD as i64..=from + 50_000).contains(&until));
    assert!(mix.has(from) && !mix.has(from - 1) && !mix.has(until));
    let mut piece = Vec::new();
    for p in 2..5 {
        mix.read(p, &mut piece).unwrap();
        assert_eq!(piece.len(), PIECE * 2);
        for (i, s) in piece.chunks(2).enumerate() {
            let f = p * PIECE as i64 + i as i64;
            let want = if (from..until).contains(&f) {
                at(f)
            } else {
                0.0
            };
            assert_eq!((s[0], s[1]), (want, -want), "frame {f}");
        }
    }
    // Only a part: gone when nobody has it.
    w.finish(false, true).unwrap();
    assert_eq!(mix.rendered(), (from, from + 50_000, None));
    drop((w, mix));
    assert!(files(d.path()).is_empty());
}

#[test]
fn a_whole_one_is_kept_and_found_again_as_it_was() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    assert!(m.kept(KEY, RATE).is_none());
    let made = whole(&m, KEY, 100_000);
    let mut a = Vec::new();
    made.read(1, &mut a).unwrap(); // after it was put in its place
    let loud = made.loudness();
    drop(made);
    let again = m.kept(KEY, RATE).unwrap();
    assert_eq!(again.rendered(), (0, 100_000, Some(100_000)));
    assert!(again.is_whole() && again.has(5_000_000));
    assert_eq!(again.loudness(), loud);
    let mut b = Vec::new();
    again.read(1, &mut b).unwrap();
    assert_eq!(a, b);
    // Not at another rate: that's another render.
    assert!(m.kept(KEY, RATE * 2).is_none());
}

/// It's finished on the render's own thread, and "it's done" is all the
/// window goes by: asked for again that very moment, it has to be there.
#[test]
fn one_that_says_it_is_whole_is_already_kept() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    for i in 0..20 {
        let key = format!("{i:032x}");
        let mut w = m.begin(RATE, 0, 0, Some(&key)).unwrap();
        write(&mut w, 0, 5_000, 1.0);
        let mix = w.mix().clone();
        let render = std::thread::spawn(move || w.finish(true, true).unwrap());
        while !mix.is_whole() {
            std::hint::spin_loop();
        }
        let there = m.kept(&key, RATE).is_some();
        render.join().unwrap();
        assert!(there, "render {i} was done before it was kept");
    }
}

#[test]
fn one_with_something_missing_is_heard_and_not_kept() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    let mut w = m.begin(RATE, 0, 0, Some(KEY)).unwrap();
    write(&mut w, 0, 20_000, 1.0);
    w.finish(true, false).unwrap();
    let mix = w.mix().clone();
    drop(w);
    assert!(mix.is_whole() && m.kept(KEY, RATE).is_none());
    drop(mix);
    assert!(files(d.path()).is_empty());
}

#[test]
fn the_two_are_measured_over_the_same_part_and_come_out_alike() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    let mut w = [1.0, 0.25].map(|level| {
        let mut w = m.begin(RATE, 0, 0, None).unwrap();
        write(&mut w, 0, i64::from(RATE) * 9, level);
        w
    });
    let pair = [w[0].mix().clone(), w[1].mix().clone()];
    assert!(
        Mix::loudness_of([&pair[0], &pair[1]]).is_none(),
        "too short yet"
    );
    write(&mut w[0], 0, i64::from(RATE) * 40, 1.0);
    write(&mut w[1], 0, i64::from(RATE) * 2, 0.25);
    let [a, b] = Mix::loudness_of([&pair[0], &pair[1]]).unwrap();
    assert!((a - b - 12.04).abs() < 0.02, "{a} {b}");
    let [x, y] = matched(a, b);
    assert!((x - 0.25).abs() < 0.001 && y == 1.0);
    w[0].finish(true, true).unwrap();
    // One is whole: both are still compared by what they both have.
    assert!(Mix::loudness_of([&pair[0], &pair[1]]).is_some());
}

#[test]
fn silence_and_nonsense_are_never_matched_and_nothing_is_turned_up() {
    for (a, b) in [
        (-14.0, -150.0),
        (f64::NAN, -14.0),
        (-14.0, f64::NEG_INFINITY),
        (-14.0, -14.0),
    ] {
        assert_eq!(matched(a, b), [1.0, 1.0], "{a} {b}");
    }
    let [a, b] = matched(-60.0, -10.0);
    assert!(a == 1.0 && (b - 0.063_1).abs() < 1e-3, "24 dB at most: {b}");
}

#[test]
fn damaged_files_are_cleared_away_and_other_peoples_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    let (wav, note) = names(&d.path().join(DIR), KEY);
    let good = {
        whole(&m, KEY, 10_000);
        std::fs::read(&note).unwrap()
    };
    let sound = std::fs::read(&wav).unwrap();
    let text = String::from_utf8(good.clone()).unwrap();
    let notes: Vec<Vec<u8>> = vec![
        vec![],
        b"{}".to_vec(),
        b"[1,2".to_vec(),
        text.replace("10000", "10001").into_bytes(),
        text.replace("10000", "18446744073709551615").into_bytes(),
        text.replace("\"all\":", "\"all\":1e99,\"x\":").into_bytes(),
    ];
    for n in notes {
        std::fs::write(&wav, &sound).unwrap();
        std::fs::write(&note, &n).unwrap();
        assert!(
            m.kept(KEY, RATE).is_none(),
            "{}",
            String::from_utf8_lossy(&n)
        );
        assert!(files(d.path()).is_empty());
    }
    for cut in [0, 10, 60, sound.len() - 1] {
        std::fs::write(&wav, &sound[..cut]).unwrap();
        std::fs::write(&note, &good).unwrap();
        assert!(m.kept(KEY, RATE).is_none(), "cut at {cut}");
    }
    // What a crash left, and files that aren't ours.
    let dir = d.path().join(DIR);
    for f in [
        "part-1-0.wav",
        &format!("{KEY}.wav"),
        "mine.wav",
        "note.txt",
    ] {
        std::fs::write(dir.join(f), b"x").unwrap();
    }
    let being_made = m.begin(RATE, 0, 0, None).unwrap();
    assert_eq!(m.tidy(u64::MAX, &[]), 2);
    let left = files(d.path());
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left.contains(&"mine.wav".into()) && left.contains(&"note.txt".into()));
    drop(being_made);
}

#[test]
fn the_longest_unused_go_first_and_those_in_use_never() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    let keys: Vec<String> = (0..4).map(|k| format!("{k:032x}")).collect();
    let old = SystemTime::now() - std::time::Duration::from_secs(1_000);
    for (k, key) in keys.iter().enumerate() {
        whole(&m, key, 10_000);
        let note = names(&d.path().join(DIR), key).1;
        let note = File::options().append(true).open(note).unwrap();
        let later = std::time::Duration::from_secs(k as u64);
        note.set_modified(old + later).unwrap();
    }
    // The oldest was just used, and the next is being compared.
    m.kept(&keys[0], RATE).unwrap();
    assert_eq!(m.tidy(100_000, &[&keys[1]]), 2);
    let there = |k: &str| m.kept(k, RATE).is_some();
    assert!(there(&keys[0]) && there(&keys[1]) && !there(&keys[2]) && !there(&keys[3]));
}

#[test]
fn a_full_disk_says_so_and_leaves_nothing() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), Some(50_000));
    let mut w = m.begin(RATE, 0, 0, Some(KEY)).unwrap();
    let block = [0.5f32; 512];
    let e = (0..100).find_map(|_| w.add(&block, &block).err()).unwrap();
    assert_eq!(e, "the disk is full");
    drop(w);
    assert!(files(d.path()).is_empty());
}

#[test]
fn what_is_not_a_number_is_silent_and_silence_is_counted() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    let mut w = m.begin(RATE, 0, 0, None).unwrap();
    w.add(
        &[f32::NAN, 0.5, f32::INFINITY],
        &[0.0, 0.0, f32::NEG_INFINITY, 9.0],
    )
    .unwrap();
    assert_eq!((w.quiet_for(), w.frames()), (1, 3));
    w.add(&[0.0; 40], &[0.0; 40]).unwrap();
    assert_eq!(w.quiet_for(), 41);
    w.finish(true, true).unwrap();
    assert!(w.add(&[0.0], &[0.0]).is_err());
    let mut x = Vec::new();
    w.mix().read(0, &mut x).unwrap();
    assert_eq!(&x[..6], &[0.0, 0.0, 0.5, 0.0, 0.0, 0.0]);
}

#[test]
fn a_song_of_no_length_and_places_far_out_are_survived() {
    let d = tempfile::tempdir().unwrap();
    let m = Mixes::new(d.path(), None);
    let mut w = m.begin(RATE, 0, 0, Some(KEY)).unwrap();
    w.finish(true, true).unwrap();
    let mix = m.kept(KEY, RATE).unwrap();
    assert_eq!(mix.rendered(), (0, 0, Some(0)));
    let mut x = Vec::new();
    for p in [i64::MIN, -1, 0, 7, i64::MAX] {
        mix.read(p, &mut x).unwrap();
        assert!(x.iter().all(|x| *x == 0.0));
    }
}

#[test]
fn the_fingerprint_is_of_the_sound_the_rate_and_the_program() {
    let mut p = bl_model::Project::new(Some(1)).unwrap();
    let t = p
        .add_node(None, bl_model::NodeKind::AudioTrack, "Vox")
        .unwrap();
    let of = |p: &bl_model::Project, rate, by| fingerprint(&p.snapshot(), rate, by);
    let was = of(&p, 48_000, "1");
    assert_eq!(was.len(), 32);
    p.rename(t, "Lead").unwrap();
    assert_eq!(of(&p, 48_000, "1"), was);
    assert_ne!(of(&p, 44_100, "1"), was);
    assert_ne!(of(&p, 48_000, "2"), was);
    p.set_mute(t, true).unwrap();
    assert_ne!(of(&p, 48_000, "1"), was);
}
