use super::*;
use crate::copies::Settings;
use crate::wav::Frames;
use bl_model::{Bounced, Clip, NodeKind, PrintJob as Job};
use std::path::Path;

fn song() -> (tempfile::TempDir, ProjectBundle, NodeId) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let p = b.project_mut();
    let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let c = Clip {
        asset: "a".into(),
        length: 48_000,
        ..Clip::default()
    };
    p.add_clip(t, &c).unwrap();
    (d, b, t)
}

/// A bounce's prints with `x` in each, `block` samples at a time.
fn print(b: &ProjectBundle, job: &Job, x: &[f32], block: usize) -> Result<Printing> {
    let mut p = b.start_printing(job)?;
    for _ in 0..p.songs().len() {
        for part in x.chunks(block) {
            p.add(part, part)?;
        }
        p.end_song()?;
    }
    Ok(p)
}

fn cached(b: &ProjectBundle) -> usize {
    std::fs::read_dir(b.cache_dir()).map_or(0, |d| {
        let ours = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().starts_with("print-");
        d.flatten().filter(ours).count()
    })
}

fn left(file: &Path) -> Vec<f32> {
    let mut f = Frames::open(file).unwrap();
    let mut y = vec![vec![0f32; f.info().frames as usize]; 2];
    let mut into: Vec<_> = y.iter_mut().map(Vec::as_mut_slice).collect();
    f.read(0, &mut into).unwrap();
    y.swap_remove(0)
}

/// Silence, `n` samples of sound with a hole in the middle, silence.
fn sound(before: usize, n: usize, after: usize) -> Vec<f32> {
    let mut x = vec![0.0; before];
    x.extend((0..n).map(|i| {
        if (n / 3..n / 2).contains(&i) {
            0.0
        } else {
            0.25
        }
    }));
    x.extend(vec![1e-9; after]);
    x
}

#[test]
fn a_bounce_starts_where_its_first_heard_and_ends_with_the_last_sound() {
    for block in [1, 511, 512, 4_096, 100_000] {
        let (_d, mut b, t) = song();
        let x = sound(5_000, 3_000, 2_000);
        let p = print(&b, &Job::Bounce(Bounced::Whole(t)), &x, block).unwrap();
        let new = b.finish_printing(p, 1).unwrap()[0];
        let s = b.project().snapshot();
        let c = &s.find(new).unwrap().clips[0];
        assert_eq!((c.start, c.length), (5_000, 3_000), "blocks of {block}");
        assert_eq!(left(&b.playable(&c.asset).unwrap()), x[5_000..8_000]);
        assert_eq!(cached(&b), 0);
    }
}

#[test]
fn a_freeze_starts_with_the_song_and_can_be_silent() {
    let (_d, mut b, t) = song();
    let x = sound(5_000, 3_000, 2_000);
    for (x, long) in [(&x[..], 8_000), (&[0.0; 90], 512), (&[], 512)] {
        let p = print(&b, &Job::Freeze(t), x, 512).unwrap();
        assert_eq!(b.finish_printing(p, 1).unwrap(), [t]);
        let s = b.project().snapshot();
        let n = s.find(t).unwrap();
        assert_eq!(n.frozen.as_ref().unwrap().length, long);
        assert!(bl_model::freeze::is_fresh(&s, n));
        b.project_mut().undo().unwrap();
    }
}

#[test]
fn quiet_is_counted_from_the_last_sound() {
    let (_d, b, t) = song();
    let mut p = b.start_printing(&Job::Bounce(Bounced::Whole(t))).unwrap();
    p.add(&[0.0; 10], &[0.0; 10]).unwrap();
    assert_eq!(p.quiet_for(), 10);
    p.add(&[0.0, 0.5, 0.0], &[0.0; 3]).unwrap();
    assert_eq!(p.quiet_for(), 1);
    p.add(&[f32::NAN; 7], &[f32::INFINITY; 7]).unwrap();
    assert_eq!(p.quiet_for(), 8, "what isn't a number isn't a sound");
}

#[test]
fn what_isnt_a_number_is_written_as_silence() {
    let (_d, mut b, t) = song();
    let x = [0.5, f32::NAN, f32::NEG_INFINITY, 0.5];
    let p = print(&b, &Job::Bounce(Bounced::Whole(t)), &x, 4).unwrap();
    let new = b.finish_printing(p, 1).unwrap()[0];
    let c = b.project().snapshot().find(new).unwrap().clips[0].clone();
    assert_eq!(left(&b.playable(&c.asset).unwrap()), [0.5, 0.0, 0.0, 0.5]);
}

#[test]
fn one_thats_dropped_or_silent_or_out_of_date_leaves_nothing() {
    let (_d, mut b, t) = song();
    let job = Job::Bounce(Bounced::Whole(t));
    let before = b.project().snapshot();
    let mut p = b.start_printing(&job).unwrap();
    p.add(&[0.5; 100], &[0.5; 100]).unwrap();
    assert_eq!(cached(&b), 1);
    drop(p);
    // Not finished, and silent.
    let mut p = b.start_printing(&job).unwrap();
    p.add(&[0.5; 100], &[0.5; 100]).unwrap();
    assert!(b.finish_printing(p, 1).is_err());
    let p = print(&b, &job, &[0.0; 100], 10).unwrap();
    let said = b.finish_printing(p, 1).unwrap_err().to_string();
    assert!(said.contains("silent"), "{said}");
    // Changed meanwhile.
    for job in [job, Job::Freeze(t)] {
        let p = print(&b, &job, &[0.5; 100], 10).unwrap();
        b.project_mut().set_mono(t, true).unwrap();
        let said = b.finish_printing(p, 1).unwrap_err().to_string();
        assert!(said.contains("changed meanwhile"), "{said}");
        b.project_mut().undo().unwrap();
    }
    assert_eq!(b.project().snapshot(), before);
    assert_eq!(cached(&b), 0);
    assert!(b.folder().manifest().assets.is_empty());
}

#[test]
fn one_thats_stopped_while_its_file_is_gone_through_leaves_nothing() {
    let (_d, b, t) = song();
    let mut p = b.start_printing(&Job::Freeze(t)).unwrap();
    p.add(&[0.5; 9_000], &[0.5; 9_000]).unwrap();
    p.stopped().store(true, Ordering::Relaxed);
    assert!(p.end_song().is_err());
    assert_eq!(cached(&b), 0);
}

#[test]
fn what_a_crash_left_goes_when_the_song_is_opened_and_nothing_else_does() {
    let (d, b, _) = song();
    let root = b.root().to_path_buf();
    let cache = b.cache_dir();
    b.close().unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    let kept = [
        "print-.wav",
        "print-1.wav",
        "print-a-1.wav",
        "my-print-1-2.wav",
        "print-1-2.txt",
    ];
    for f in kept.iter().chain(&["print-12-0.wav", "print-3-45.wav"]) {
        std::fs::write(cache.join(f), "x").unwrap();
    }
    let (b, _) = ProjectBundle::open(&root, Some(3)).unwrap();
    assert!(kept.iter().all(|f| cache.join(f).exists()));
    assert_eq!(cached(&b), 4, "only its own went");
    drop(d);
}

#[test]
fn a_full_disk_leaves_nothing_behind() {
    let (_d, mut b, t) = song();
    b.stretch_with(Settings {
        room: Some(10_000),
        ..Settings::default()
    });
    let job = Job::Bounce(Bounced::Whole(t));
    let full = print(&b, &job, &[0.5; 100_000], 512);
    assert!(full.err().unwrap().to_string().contains("space"));
    assert_eq!(cached(&b), 0);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, b, t) = song();
    std::fs::create_dir_all(b.cache_dir()).unwrap();
    let may = |m| std::fs::set_permissions(b.cache_dir(), PermissionsExt::from_mode(m)).unwrap();
    may(0o555);
    // Nobody is kept out as root.
    let kept_out = std::fs::write(b.cache_dir().join("x"), "").is_err();
    let p = print(&b, &Job::Bounce(Bounced::Whole(t)), &[0.5; 10], 10);
    may(0o755);
    assert_eq!(p.is_err(), kept_out);
}

#[test]
fn what_cant_be_frozen_is_refused_in_words() {
    let (_d, mut b, _) = song();
    let p = b.project_mut();
    let bus = p.add_node(None, NodeKind::AuxTrack, "Bus").unwrap();
    let empty = p.add_node(None, NodeKind::SummingStack, "S").unwrap();
    for id in [bus, empty] {
        let said = b
            .start_printing(&Job::Freeze(id))
            .err()
            .unwrap()
            .to_string();
        assert!(said.contains("nothing in it to freeze"), "{said}");
    }
}
