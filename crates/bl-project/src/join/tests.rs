use super::*;
use crate::copies::Settings;
use crate::wav::Frames;
use bl_model::{ClipId, Edge, FadeShape, NodeId, NodeKind};

/// A second of noise at `rate`, `channels` wide, imported at `at`.
fn noise(b: &mut ProjectBundle, d: &Path, t: NodeId, rate: u32, channels: u16, at: i64) -> ClipId {
    let file = d.join(format!("n{rate}-{channels}-{at}.wav"));
    let mut w = Floats::create(&file, channels, rate, None).unwrap();
    let mut seed = 7 + at as u32 + rate;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_216.0 - 0.5
    };
    let y: Vec<Vec<f32>> = (0..channels)
        .map(|_| (0..rate).map(|_| next()).collect())
        .collect();
    w.write(&y.iter().map(Vec::as_slice).collect::<Vec<_>>())
        .unwrap();
    w.finish().unwrap();
    b.import_audio(&file, t, at).unwrap();
    last(b)
}

fn clips(b: &ProjectBundle) -> Vec<Clip> {
    b.project().snapshot().roots[0].clips.to_vec()
}

fn last(b: &ProjectBundle) -> ClipId {
    let c = clips(b);
    c.iter().max_by_key(|c| c.layer).unwrap().id.clone()
}

fn song() -> (tempfile::TempDir, ProjectBundle, NodeId) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Vox")
        .unwrap();
    (d, b, t)
}

fn samples(file: &Path) -> Vec<Vec<f32>> {
    let mut f = Frames::open(file).unwrap();
    let mut y = vec![vec![0f32; f.info().frames as usize]; usize::from(f.info().channels)];
    f.read(
        0,
        &mut y.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>(),
    )
    .unwrap();
    y
}

fn join(b: &mut ProjectBundle, ids: &[ClipId]) -> (Clip, Vec<Vec<f32>>) {
    let id = b.join_clips(ids).unwrap();
    let c = b.project().clip(&id).unwrap().1;
    let y = samples(&b.playable(&c.asset).unwrap());
    assert_eq!(y[0].len() as i64, c.length);
    (c, y)
}

fn files(b: &ProjectBundle) -> usize {
    b.folder().manifest().assets.len()
}

#[test]
fn a_joined_clip_holds_what_was_heard_and_the_old_files_stay() {
    let (d, mut b, t) = song();
    let one = noise(&mut b, d.path(), t, 48_000, 1, 0);
    let two = noise(&mut b, d.path(), t, 48_000, 2, 60_000);
    let was: Vec<_> = clips(&b)
        .iter()
        .map(|c| samples(&b.playable(&c.asset).unwrap()))
        .collect();
    b.project_mut().set_clip_gain(&two, -6.0).unwrap();
    let before = b.project().snapshot();
    let (c, y) = join(&mut b, &[two, one]);
    assert_eq!((c.start, c.length), (0, 108_000));
    assert_eq!(clips(&b).len(), 1);
    assert_eq!(y.len(), 2, "as wide as the widest");
    let g = db_to_gain(-6.0) as f32;
    for k in 0..2 {
        assert_eq!(y[k][..48_000], was[0][0][..]);
        assert!(
            y[k][48_000..60_000].iter().all(|&s| s == 0.0),
            "the gap is silent"
        );
        for i in 0..48_000 {
            assert!((y[k][60_000 + i] - was[1][k][i] * g).abs() < 1e-7);
        }
    }
    assert_eq!(files(&b), 3);
    b.project_mut().undo().unwrap();
    assert_eq!(b.project().snapshot(), before, "one step back");
    b.project_mut().redo().unwrap();
    assert_eq!(clips(&b).len(), 1);
}

#[test]
fn clips_cut_from_one_join_into_what_it_was_to_the_bit() {
    let (d, mut b, t) = song();
    let whole = noise(&mut b, d.path(), t, 48_000, 2, 1_000);
    let was = samples(&b.playable(&clips(&b)[0].asset).unwrap());
    let right = b.project_mut().split_clip(&whole, 9_999).unwrap();
    let last = b.project_mut().split_clip(&right, 30_001).unwrap();
    let (c, y) = join(&mut b, &[whole, right, last]);
    assert_eq!((c.start, c.length), (1_000, 48_000));
    assert_eq!(y, was);
}

#[test]
fn outer_fades_stay_fades_and_inner_ones_are_written_down() {
    let (d, mut b, t) = song();
    let one = noise(&mut b, d.path(), t, 48_000, 1, 0);
    let two = noise(&mut b, d.path(), t, 48_000, 1, 48_000);
    let p = b.project_mut();
    p.set_fade(&one, Edge::Start, 4_800, FadeShape::SCurve)
        .unwrap();
    p.set_fade(&one, Edge::End, 4_800, FadeShape::Linear)
        .unwrap();
    p.set_fade(&two, Edge::End, 9_600, FadeShape::Convex)
        .unwrap();
    let (a, z) = (clips(&b)[0].clone(), clips(&b)[1].clone());
    let x = samples(&b.playable(&a.asset).unwrap());
    let (c, y) = join(&mut b, &[one, two]);
    assert_eq!((c.fade_in, c.fade_out), (a.fade_in, z.fade_out));
    assert_eq!(y[0][..43_000], x[0][..43_000]);
    assert!(
        (y[0][45_600] - x[0][45_600] / 2.0).abs() < 1e-6,
        "halfway down"
    );
}

#[test]
fn muted_clips_are_silent_and_all_muted_ones_are_refused() {
    let (d, mut b, t) = song();
    let one = noise(&mut b, d.path(), t, 48_000, 1, 0);
    let two = noise(&mut b, d.path(), t, 48_000, 1, 48_000);
    b.project_mut()
        .set_clips_muted(std::slice::from_ref(&one), true)
        .unwrap();
    let mut both = [one.clone(), two.clone()];
    let (c, y) = join(&mut b, &both);
    assert_eq!((c.start, c.length, c.muted), (0, 96_000, false));
    assert!(y[0][..48_000].iter().all(|&s| s == 0.0));
    assert!(y[0][48_000..].iter().any(|&s| s != 0.0));
    b.project_mut().undo().unwrap();
    b.project_mut().set_clips_muted(&both, true).unwrap();
    let n = files(&b);
    assert!(b
        .join_clips(&both)
        .unwrap_err()
        .to_string()
        .contains("muted"));
    both[1] = both[0].clone();
    assert!(b
        .join_clips(&both)
        .unwrap_err()
        .to_string()
        .contains("two clips"));
    assert_eq!((files(&b), clips(&b).len()), (n, 2));
}

#[test]
fn two_sample_rates_a_loop_and_a_stretched_clip_join() {
    let (d, mut b, t) = song();
    let one = noise(&mut b, d.path(), t, 44_100, 1, 0);
    let two = noise(&mut b, d.path(), t, 48_000, 1, 48_000);
    let three = noise(&mut b, d.path(), t, 48_000, 1, 200_000);
    let p = b.project_mut();
    p.loop_clip(&two, 48_000 + 120_000).unwrap();
    p.stretch_clip(&three, Edge::End, 200_000 + 72_000).unwrap();
    let c = clips(&b);
    let (x, z) = (
        samples(&b.playable(&c[0].asset).unwrap()),
        samples(&b.playable(&c[1].asset).unwrap()),
    );
    let (c, y) = join(&mut b, &[one, two, three]);
    assert_eq!(c.length, 272_000);
    assert_eq!(y[0][..47_000], x[0][..47_000]);
    assert_eq!(y[0][96_500..143_000], z[0][500..47_000], "round again");
    let loud = |r: std::ops::Range<usize>| y[0][r].iter().map(|s| f64::from(s * s)).sum::<f64>();
    assert!(loud(266_000..271_000) > 100.0, "all of it plays, longer");
}

#[test]
fn a_full_disk_or_a_missing_file_changes_nothing() {
    let (d, mut b, t) = song();
    let one = noise(&mut b, d.path(), t, 48_000, 1, 0);
    let two = noise(&mut b, d.path(), t, 48_000, 1, 48_000);
    b.stretch_with(Settings {
        room: Some(100_000),
        ..Settings::default()
    });
    let before = b.project().snapshot();
    let ids = [one, two];
    assert!(b.join_clips(&ids).is_err());
    b.stretch_with(Settings::default());
    let gone = b
        .folder()
        .abs_path(b.folder().get(&clips(&b)[1].asset).unwrap());
    std::fs::remove_file(gone).unwrap();
    assert!(b.join_clips(&ids).is_err());
    assert_eq!((b.project().snapshot(), files(&b)), (before, 2));
    let left = std::fs::read_dir(b.cache_dir()).unwrap().flatten();
    assert_eq!(
        left.filter(|f| f.file_name().to_string_lossy().starts_with("join"))
            .count(),
        0
    );
}

#[test]
fn a_fade_that_another_clip_plays_under_is_written_down() {
    let (d, mut b, t) = song();
    // The top one fades out into the one below, which fades out itself and
    // ends a little later. Both are cut before that.
    let below = noise(&mut b, d.path(), t, 48_000, 1, 0);
    let top = noise(&mut b, d.path(), t, 48_000, 1, 10_000);
    let p = b.project_mut();
    let rest = p.split_clip(&top, 47_000).unwrap();
    p.delete_clip(&rest).unwrap();
    p.set_fade(&below, Edge::End, 20_000, FadeShape::Linear)
        .unwrap();
    p.set_fade(&top, Edge::End, 30_000, FadeShape::Linear)
        .unwrap();
    p.split_clips(&[(below, 20_000), (top, 20_000)]).unwrap();
    let was = heard(&b, 60_000);
    let all: Vec<_> = clips(&b).iter().map(|c| c.id.clone()).collect();
    b.join_clips(&all).unwrap();
    let now = heard(&b, 60_000);
    let off = was.iter().zip(&now).map(|(x, y)| (x - y).abs());
    assert!(off.fold(0.0, f64::max) < 1e-6);
}

/// What the track plays, worked out one sample at a time.
fn heard(b: &ProjectBundle, length: i64) -> Vec<f64> {
    let clips = clips(b);
    let mut y = vec![0.0; length as usize];
    for part in bl_model::parts(&clips, 48_000) {
        let c = &clips[part.clip];
        let (x, line) = (samples(&b.playable(&c.asset).unwrap()), c.gain_table());
        for at in part.start..part.end {
            if let Some(v) = x[0].get(c.source_at(at - c.start) as usize) {
                let gain = part.fades_at(at) * line.at(at) * db_to_gain(c.gain_db);
                y[at as usize] += f64::from(*v) * gain;
            }
        }
    }
    y
}

proptest::proptest! {
    #[test]
    fn any_pile_of_clips_joined_plays_as_it_did(
        pile in proptest::collection::vec((0i64..9_000, 300i64..6_000, 0i64..40_000, 0i64..900, 0i64..900, -20f64..6.0), 2..6),
        cuts in proptest::collection::vec(1i64..15_000, 0..5),
    ) {
        let (d, mut b, t) = song();
        let first = noise(&mut b, d.path(), t, 48_000, 1, 0);
        let like = b.project().clip(&first).unwrap().1;
        b.project_mut().delete_clip(&first).unwrap();
        for (start, length, offset, i, o, gain_db) in pile {
            let c = Clip {
                start,
                length,
                offset,
                gain_db,
                fade_in: bl_model::Fade::new(i.min(length), FadeShape::Convex),
                fade_out: bl_model::Fade::new(o.min(length - i.min(length)), FadeShape::SCurve),
                ..like.clone()
            };
            b.project_mut().add_clip(t, &c).unwrap();
        }
        for at in cuts {
            let over: Vec<_> = clips(&b).iter().filter(|c| c.start < at && at < c.end()).map(|c| (c.id.clone(), at)).collect();
            if !over.is_empty() {
                b.project_mut().split_clips(&over).unwrap();
            }
        }
        let was = heard(&b, 16_000);
        let all: Vec<_> = clips(&b).iter().map(|c| c.id.clone()).collect();
        b.join_clips(&all).unwrap();
        proptest::prop_assert_eq!(clips(&b).len(), 1);
        for (at, (x, y)) in was.iter().zip(heard(&b, 16_000)).enumerate() {
            proptest::prop_assert!((x - y).abs() < 1e-6, "{} was {}, now {}", at, x, y);
        }
    }
}
