use super::*;
use crate::copies::heard;
use crate::wav::Floats;
use bl_model::{courses, Edge, NodeId, NodeKind};
use proptest::prelude::*;
use std::path::PathBuf;

/// A song with one track, and a second of a quiet tone on it at `rate`, two
/// channels, the right one half as loud; a click at 10,000.
fn song(rate: u32) -> (tempfile::TempDir, ProjectBundle, ClipId, NodeId) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("P.backline"), "P", Some(1)).unwrap();
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Vox")
        .unwrap();
    let mut x: Vec<f32> = (0..rate)
        .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.25)
        .collect();
    for (k, v) in [0.9, -0.8, 0.7, -0.4].into_iter().enumerate() {
        x[10_000 + k] = v;
    }
    let y: Vec<f32> = x.iter().map(|v| v / 2.0).collect();
    let file = d.path().join("tone.wav");
    let mut w = Floats::create(&file, 2, rate, None).unwrap();
    w.write(&[&x, &y]).unwrap();
    w.finish().unwrap();
    b.import_audio(&file, t, 0).unwrap();
    let id = b.project().snapshot().roots[0].clips[0].id.clone();
    (d, b, id, t)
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

/// What a clip plays, at every sample of it: joined to the last half sample
/// of itself, which writes it down.
fn plays(b: &mut ProjectBundle, id: &ClipId) -> Vec<Vec<f32>> {
    let c = b.project().clip(id).unwrap().1;
    let right = b.project_mut().split_clip(id, c.end() - 1).unwrap();
    let made = b.join_clips(&[id.clone(), right]).unwrap();
    let asset = b.project().clip(&made).unwrap().1.asset;
    let y = samples(&b.playable(&asset).unwrap());
    b.project_mut().undo().unwrap();
    b.project_mut().undo().unwrap();
    y
}

fn differ(a: &[f32], b: &[f32]) -> Vec<usize> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

fn original(b: &ProjectBundle) -> PathBuf {
    let s = b.project().snapshot();
    let asset = &s.roots[0].clips[0].asset;
    b.folder().abs_path(b.folder().get(asset).unwrap())
}

#[test]
fn a_drawn_out_click_is_gone_every_other_sample_is_the_same_and_undo_brings_it_back() {
    let (_d, mut b, id, _) = song(48_000);
    let (before, bytes) = (plays(&mut b, &id), std::fs::read(original(&b)).unwrap());
    let long = b.draw_patch(&id, &[(9_999, 0.1), (10_004, 0.2)], None);
    assert_eq!(long.unwrap(), 6);
    let now = plays(&mut b, &id);
    for k in 0..2 {
        assert_eq!(
            differ(&before[k], &now[k]),
            [9_999, 10_000, 10_001, 10_002, 10_003, 10_004]
        );
        assert_eq!((now[k][9_999], now[k][10_004]), (0.1, 0.2));
        assert!((now[k][10_002] - 0.16).abs() < 1e-6);
    }
    assert_eq!(std::fs::read(original(&b)).unwrap(), bytes);
    b.project_mut().undo().unwrap();
    assert_eq!(plays(&mut b, &id), before);
}

#[test]
fn smoothing_puts_the_tone_back_where_the_click_was() {
    let (_d, mut b, id, _) = song(48_000);
    b.smooth(&id, 10_000, 10_004).unwrap();
    let now = plays(&mut b, &id);
    for i in 9_990..10_010 {
        let tone = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.25;
        assert!((now[0][i] - tone).abs() < 1e-3 && (now[1][i] - tone / 2.0).abs() < 1e-3);
    }
}

#[test]
fn one_channel_can_be_drawn_on_alone() {
    let (_d, mut b, id, _) = song(48_000);
    let before = plays(&mut b, &id);
    b.draw_patch(&id, &[(10_000, 0.0), (10_003, 0.0)], Some(1))
        .unwrap();
    let now = plays(&mut b, &id);
    assert_eq!(now[0], before[0]);
    assert_eq!(differ(&before[1], &now[1]).len(), 4);
    assert!(b.draw_patch(&id, &[(10_000, 0.0)], Some(2)).is_err());
}

#[test]
fn a_second_patch_is_drawn_on_what_is_heard_not_on_the_recording() {
    let (_d, mut b, id, _) = song(48_000);
    b.draw_patch(&id, &[(10_000, 0.0), (10_003, 0.0)], None)
        .unwrap();
    b.draw_patch(&id, &[(9_998, 0.3), (10_001, 0.3)], Some(0))
        .unwrap();
    let now = plays(&mut b, &id);
    assert_eq!(now[0][9_998..10_004], [0.3, 0.3, 0.3, 0.3, 0.0, 0.0]);
    assert_eq!(now[1][10_000..10_004], [0.0; 4]);
}

#[test]
fn a_split_a_loop_and_another_rate_keep_the_patch() {
    for rate in [48_000, 44_100] {
        let (_d, mut b, id, _) = song(rate);
        let at = 10_000 * 48_000 / i64::from(rate);
        b.draw_patch(&id, &[(at, 0.5), (at + 99, 0.5)], None)
            .unwrap();
        let whole = plays(&mut b, &id);
        assert!(whole[0][at as usize..][..100].iter().all(|v| *v == 0.5));
        let p = b.project_mut();
        let right = p.split_clip(&id, at + 50).unwrap();
        let made = b.join_clips(&[id.clone(), right]).unwrap();
        let asset = b.project().clip(&made).unwrap().1.asset;
        assert_eq!(samples(&b.playable(&asset).unwrap()), whole);
        b.project_mut().undo().unwrap();
        b.project_mut().undo().unwrap();
        // 1,000 samples round and round, the patch in every pass.
        let p = b.project_mut();
        p.trim_clip(&id, Edge::Start, at - 200).unwrap();
        p.trim_clip(&id, Edge::End, at + 800).unwrap();
        p.loop_clip(&id, at + 5_000).unwrap();
        let round = plays(&mut b, &id);
        for (i, v) in round[0].iter().enumerate() {
            assert_eq!(*v, whole[0][at as usize - 200 + i % 1_000], "{i}");
        }
    }
}

/// The engine reads a loop from a copy: that has the patch in it, and every
/// other sample as it was recorded.
#[test]
fn a_patched_loop_is_copied_to_the_last_bit() {
    let (_d, mut b, id, _) = song(48_000);
    b.project_mut().trim_clip(&id, Edge::Start, 9_000).unwrap();
    b.project_mut().trim_clip(&id, Edge::End, 12_000).unwrap();
    b.project_mut().loop_clip(&id, 48_000).unwrap();
    b.draw_patch(&id, &[(10_000, 0.5), (10_003, 0.5)], None)
        .unwrap();
    let c = b.project().clip(&id).unwrap().1;
    let map = b.project().tempo_map();
    let (course, patches) = heard(&c, &courses(std::slice::from_ref(&c), &map)[0]);
    assert_eq!(
        (course.offset, course.repeat.from, course.repeat.length),
        (0, 0, 3_000)
    );
    let want = crate::copies::Want {
        id: crate::copies::copy_id(&c.asset, &course.sound, 0, &patches, 48_000),
        asset: c.asset.clone(),
        sound: course.sound,
        transpose: 0,
        patches,
        uses: Vec::new(),
    };
    let source = b.source(&c.asset).unwrap();
    let made = samples(&b.copies().made(&want, 48_000, &source).unwrap());
    let was = samples(&original(&b));
    for k in 0..2 {
        assert_eq!(
            differ(&made[k], &was[k][9_000..12_000]),
            [1_000, 1_001, 1_002, 1_003]
        );
        assert_eq!(made[k][1_000..1_004], [0.5; 4]);
    }
}

#[test]
fn a_stretched_clip_is_made_of_the_patched_sound() {
    let (_d, mut b, id, _) = song(48_000);
    b.project_mut()
        .stretch_clip(&id, Edge::End, 72_000)
        .unwrap();
    let before = plays(&mut b, &id);
    b.smooth(&id, 10_000, 10_004).unwrap();
    let now = plays(&mut b, &id);
    let loud = |x: &[f32]| x[14_000..16_000].iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(
        loud(&before[0]) > 0.4 && loud(&now[0]) < 0.3,
        "{} {}",
        loud(&before[0]),
        loud(&now[0])
    );
}

#[test]
fn normalizing_doesnt_count_a_click_thats_drawn_out() {
    let (_d, mut b, id, _) = song(48_000);
    let peak = |b: &ProjectBundle| {
        let c = b.project().clip(&id).unwrap().1;
        b.peak_heard(&c, 0, c.length).unwrap()
    };
    assert_eq!(peak(&b), 0.9);
    b.smooth(&id, 10_000, 10_004).unwrap();
    assert!((peak(&b) - 0.25).abs() < 1e-3);
    b.draw_patch(&id, &[(5, -0.6)], None).unwrap();
    assert_eq!(peak(&b), 0.6);
}

#[test]
fn too_long_too_far_too_many_and_nonsense_are_refused_in_words() {
    let (_d, mut b, id, t) = song(48_000);
    let before = b.project().snapshot();
    let mut no = |points: &[Point]| b.draw_patch(&id, points, None).unwrap_err().to_string();
    assert!(no(&[]).contains("nothing was drawn"));
    assert!(no(&[(0, 0.0), (48_000, 0.0)]).contains("a second"));
    assert!(no(&[(47_999, 0.0), (48_000, 0.0)]).contains("ends before"));
    assert!(no(&[(-1, 0.0)]).contains("places"));
    assert!(no(&[(5, f32::NAN)]).contains("levels"));
    assert!(b.smooth(&id, 5, 5).is_err());
    assert!(b.smooth(&id, i64::MIN, i64::MAX).is_err());
    assert!(b.smooth(&ClipId("nobody".into()), 0, 5).is_err());
    assert_eq!(b.project().snapshot(), before);
    // Louder than anything: held to what can be mended.
    b.draw_patch(&id, &[(5, 1e30)], None).unwrap();
    assert_eq!(plays(&mut b, &id)[0][5], LOUDEST);
    // 26 seconds of two channels at 48 kHz are the 10 MB.
    let mut said = String::new();
    for k in 0..40 {
        let level = k as f32 / 100.0;
        let id = match k {
            0 => id.clone(),
            _ => {
                let c = b.project().clip(&id).unwrap().1;
                b.project_mut().add_clip(t, &c).unwrap()
            }
        };
        if let Err(e) = b.draw_patch(&id, &[(0, level), (47_999, level)], None) {
            said = e.to_string();
            assert!((25..=28).contains(&k), "{k}");
            break;
        }
    }
    assert!(said.contains("10 MB"), "{said}");
    assert!(b.patch_bytes() <= MOST_BYTES);
}

#[test]
fn a_patch_thats_gone_or_damaged_leaves_the_recording_as_it_was() {
    let (_d, mut b, id, _) = song(48_000);
    let before = plays(&mut b, &id);
    b.smooth(&id, 10_000, 10_004).unwrap();
    let now = plays(&mut b, &id);
    let file = b.project().clip(&id).unwrap().1.patches.all()[0]
        .file
        .clone();
    let path = PATCHES.path(b.root(), &file).unwrap();
    let good = std::fs::read(&path).unwrap();
    for bad in [&good[..good.len() - 1], b"RIFF", b""] {
        std::fs::write(&path, bad).unwrap();
        assert_eq!(plays(&mut b, &id), before);
    }
    std::fs::remove_file(&path).unwrap();
    assert_eq!(plays(&mut b, &id), before);
    // Drawn the same again, it's written again.
    b.project_mut().undo().unwrap();
    b.smooth(&id, 10_000, 10_004).unwrap();
    assert_eq!(plays(&mut b, &id), now);
    // One of another recording, with one channel, doesn't fit this one.
    let one = PATCHES
        .write(b.root(), &wav::floats(&[vec![0.5; 4]], 48_000))
        .unwrap();
    b.project_mut().unpatch_clip(&id, 0, 48_000).unwrap();
    b.project_mut().patch_clip(&id, 10, 4, &one).unwrap();
    assert_eq!(plays(&mut b, &id), before);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    /// Any drawings, over each other, on any channel: what's played is the
    /// recording with each drawn over it in turn.
    #[test]
    fn any_drawings_play_as_drawn_and_undo_to_the_recording(
        all in prop::collection::vec((9_950i64..10_050, 1i64..40, -1.0f32..1.0, prop::option::of(0usize..2)), 1..8),
        cut in 9_960i64..10_040,
    ) {
        let (_d, mut b, id, _) = song(48_000);
        let before = plays(&mut b, &id);
        let mut want = before.clone();
        for &(at, long, level, channel) in &all {
            b.draw_patch(&id, &[(at, level), (at + long, level)], channel).unwrap();
            for (k, w) in want.iter_mut().enumerate() {
                if channel.is_none_or(|c| c == k) {
                    w[at as usize..=(at + long) as usize].fill(level);
                }
            }
        }
        prop_assert_eq!(&plays(&mut b, &id), &want);
        let right = b.project_mut().split_clip(&id, cut).unwrap();
        let made = b.join_clips(&[id.clone(), right]).unwrap();
        let asset = b.project().clip(&made).unwrap().1.asset;
        prop_assert_eq!(&samples(&b.playable(&asset).unwrap()), &want);
        for _ in 0..all.len() + 2 {
            b.project_mut().undo().unwrap();
        }
        prop_assert_eq!(&plays(&mut b, &id), &before);
    }
}
