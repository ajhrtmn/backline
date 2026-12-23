//! Following the song: every beat of a recording is heard on its beat.

use super::*;
use crate::tempo::tests::any_map;
use crate::{
    ClipId, Edge, GainPoint, NodeId, NodeKind, Project, TempoChange, TempoId, TICKS_PER_QUARTER,
};
use proptest::prelude::*;

const Q: i64 = TICKS_PER_QUARTER;

fn audio(start: i64, length: i64) -> Clip {
    Clip {
        asset: "a".into(),
        start,
        length,
        ..Default::default()
    }
}

fn song(bpm: f64) -> (Project, NodeId) {
    let mut p = Project::new(Some(1)).unwrap();
    let a = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    p.set_tempo(bpm).unwrap();
    p.forget_undo();
    (p, a)
}

fn clip(p: &Project, id: &ClipId) -> Clip {
    p.clip(id).unwrap().1
}

fn course(p: &Project, id: &ClipId) -> Course {
    courses(&[clip(p, id)], &p.tempo_map()).remove(0)
}

/// The recording's frame the engine plays `at` samples into the clip.
fn heard(c: &Course, at: i64) -> f64 {
    let mut s = c.offset + at;
    if c.repeat.length > 0 {
        s = c.repeat.from + (s - c.repeat.from) % c.repeat.length;
    }
    match &c.sound {
        Sound::Recording => s as f64,
        Sound::Even { speed, from, .. } => *from as f64 + s as f64 * speed,
        Sound::Along(a) => {
            let i = a.points.partition_point(|p| p.1 as i64 <= s).max(1) - 1;
            let i = i.min(a.points.len() - 2);
            let (p, q) = (a.points[i], a.points[i + 1]);
            let part = (s as f64 - p.1 as f64) / (q.1 - p.1) as f64;
            let v = p.0 as f64 + part * (q.0 - p.0) as f64;
            a.frame(v.floor() as u64) as f64 + v.fract()
        }
    }
}

/// Where in the song beat `k` of a clip starting at `at` is, and which
/// frame of its recording plays there.
fn on_beat(p: &Project, id: &ClipId, k: i64) -> f64 {
    let (c, map) = (clip(p, id), p.tempo_map());
    let at = map.grain_sample(c.place.unwrap().at + k * GRAINS_PER_QUARTER);
    heard(&course(p, id), at - c.start)
}

/// The first minutes of a recording at one speed.
fn even(speed: f64) -> Sound {
    Sound::Even {
        speed,
        from: 0,
        to: 300 * 48_000,
    }
}

#[test]
fn a_click_recorded_at_60_is_on_the_grid_at_130_and_along_a_ramp() {
    let (mut p, a) = song(60.0);
    let id = p.add_clip(a, &audio(48_000, 16 * 48_000)).unwrap();
    assert_eq!(course(&p, &id).sound, Sound::Recording);
    p.set_tempo(130.0).unwrap();
    assert_eq!(course(&p, &id).sound, even(130.0 / 60.0));
    for k in 0..16 {
        let off = on_beat(&p, &id, k) - (k * 48_000) as f64;
        assert!(off.abs() < 3.0, "beat {k} is {off} frames off");
    }
    p.add_tempo(4 * Q, 130.0, true).unwrap();
    p.add_tempo(12 * Q, 70.0, false).unwrap();
    assert!(matches!(course(&p, &id).sound, Sound::Along(_)));
    for k in 0..16 {
        let off = on_beat(&p, &id, k) - (k * 48_000) as f64;
        assert!(off.abs() < 3.0, "beat {k} is {off} frames off");
    }
}

#[test]
fn a_take_recorded_across_a_ramp_plays_untouched_until_the_tempo_changes() {
    let (mut p, a) = song(90.0);
    p.add_tempo(2 * Q, 90.0, true).unwrap();
    p.add_tempo(10 * Q, 140.0, false).unwrap();
    let id = p.add_clip(a, &audio(31_234, 400_000)).unwrap();
    let c = course(&p, &id);
    assert_eq!((c.sound, c.offset), (Sound::Recording, 0));
    // Moved, it goes along the ramp another way; and back as it was.
    p.move_clip(&id, 100_000, None).unwrap();
    assert!(matches!(course(&p, &id).sound, Sound::Along(_)));
    p.undo().unwrap();
    assert_eq!(course(&p, &id).sound, Sound::Recording);
    // Its beats stay on the song's when the ramp is taken away.
    let last = p.tempo_map().tempos()[2].id.clone();
    p.remove_tempo(&last).unwrap();
    let first = p.tempo_map().tempos()[1].id.clone();
    p.remove_tempo(&first).unwrap();
    assert!(matches!(course(&p, &id).sound, Sound::Along(_)));
    let (ramp, map) = (clip(&p, &id).recorded.unwrap(), p.tempo_map());
    let place = clip(&p, &id).place.unwrap();
    for k in 1..12 {
        let at = map.grain_sample(k * GRAINS_PER_QUARTER);
        let want = ramp.frames((k * GRAINS_PER_QUARTER - place.at) as f64);
        let off = heard(&course(&p, &id), at - clip(&p, &id).start) - want;
        assert!(off.abs() < 3.0, "beat {k} is {off} frames off");
    }
}

#[test]
fn a_cut_changes_nothing_that_is_heard_and_a_trim_needs_no_new_file() {
    let (mut p, a) = song(100.0);
    let id = p.add_clip(a, &audio(10_000, 900_000)).unwrap();
    p.add_tempo(8 * Q, 140.0, true).unwrap();
    p.add_tempo(16 * Q, 80.0, false).unwrap();
    let whole = course(&p, &id);
    let start = clip(&p, &id).start;
    let cut = start + 200_003;
    let right = p.split_clip(&id, cut).unwrap();
    let s = p.snapshot();
    let parts = courses(&s.find(a).unwrap().clips, &s.tempo);
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|c| c.sound == whole.sound));
    assert_eq!(parts[0].offset, whole.offset);
    assert_eq!(parts[1].offset, whole.offset + 200_003);
    p.trim_clip(&right, Edge::Start, cut + 777).unwrap();
    p.trim_clip(&id, Edge::End, cut - 500).unwrap();
    p.delete_clip(&id).unwrap();
    let Sound::Along(alone) = course(&p, &right).sound else {
        panic!("the ramp's gone")
    };
    p.trim_clip(&right, Edge::Start, cut + 1_777).unwrap();
    let Sound::Along(after) = course(&p, &right).sound else {
        panic!("the ramp's gone")
    };
    assert_eq!(alone, after);
}

#[test]
fn a_loop_keeps_its_bars_through_a_ramp_in_one_file() {
    let (mut p, a) = song(120.0);
    let id = p.add_clip(a, &audio(0, 96_000)).unwrap();
    p.loop_clip(&id, 8 * 96_000).unwrap();
    // Even: the engine goes round.
    p.set_tempo(100.0).unwrap();
    let c = course(&p, &id);
    assert_eq!(c.sound, even(100.0 / 120.0));
    assert_eq!((c.repeat.from, c.repeat.length), (0, 115_200));
    // 130 has no whole number of samples to a bar: too long a loop would
    // drift, so it's written out.
    p.set_tempo(130.0).unwrap();
    assert!(matches!(course(&p, &id).sound, Sound::Even { .. }));
    p.loop_clip(&id, 400 * 88_615).unwrap();
    assert!(matches!(course(&p, &id).sound, Sound::Along(_)));
    p.undo().unwrap();
    p.add_tempo(4 * Q, 130.0, true).unwrap();
    p.add_tempo(20 * Q, 70.0, false).unwrap();
    assert!(matches!(course(&p, &id).sound, Sound::Along(_)));
    for k in 0..32 {
        let off = on_beat(&p, &id, k) - (k % 4 * 24_000) as f64;
        // The very end of a pass is as good as the start of the next.
        let off = if off > 90_000.0 { off - 96_000.0 } else { off };
        assert!(off.abs() < 3.0, "beat {k} is {off} frames off");
    }
}

#[test]
fn there_and_back_the_song_is_the_same_to_the_last_sample() {
    let (mut p, a) = song(121.3);
    let mut c = audio(12_345, 500_000);
    c.offset = 3_333;
    c.fade_in.length = 1_001;
    c.fade_out.length = 7_777;
    c.gain_points = [(0, 0.0), (999, -3.0), (100_001, 4.0)]
        .map(|(at, db)| GainPoint { at, db })
        .to_vec();
    let id = p.add_clip(a, &c).unwrap();
    let (was, played) = (clip(&p, &id), course(&p, &id));
    assert_eq!((was.offset, was.fade_in.length), (3_333, 1_001));
    assert_eq!(was.gain_points, c.gain_points);
    for bpm in [60.0, 217.9, 88.8, 121.3] {
        p.set_tempo(bpm).unwrap();
        let now = clip(&p, &id);
        let k = now.length as f64 / was.length as f64;
        assert!((now.fade_out.length as f64 - 7_777.0 * k).abs() < 1.01);
        assert!((now.gain_points[2].at as f64 - 100_001.0 * k).abs() < 1.01);
    }
    assert_eq!(clip(&p, &id), was);
    assert_eq!(course(&p, &id), played);
    assert_eq!(played.sound, Sound::Recording);
}

#[test]
fn a_gain_point_moved_at_another_tempo_leaves_the_others_where_they_were() {
    let (mut p, a) = song(120.0);
    let mut c = audio(0, 500_000);
    c.gain_points = [(1_001, -3.0), (2_003, 4.0), (300_001, 1.0)]
        .map(|(at, db)| GainPoint { at, db })
        .to_vec();
    let id = p.add_clip(a, &c).unwrap();
    p.set_tempo(200.0).unwrap();
    let mut pts = clip(&p, &id).gain_points;
    pts[1].at = 60_000;
    p.set_gain_points(&id, &pts).unwrap();
    p.set_fade(&id, Edge::Start, 6_000, Default::default())
        .unwrap();
    p.set_tempo(120.0).unwrap();
    let now = clip(&p, &id);
    let at: Vec<i64> = now.gain_points.iter().map(|p| p.at).collect();
    assert_eq!(at, [1_001, 100_000, 300_001]);
    assert_eq!(now.fade_in.length, 10_000);
}

#[test]
fn keeping_its_own_time_it_plays_as_recorded_and_follows_again_after() {
    let (mut p, a) = song(60.0);
    let id = p.add_clip(a, &audio(96_000, 480_000)).unwrap();
    p.set_tempo(120.0).unwrap();
    assert_eq!(course(&p, &id).sound, even(2.0));
    let ids = std::slice::from_ref(&id);
    p.set_clips_follow(ids, false).unwrap();
    let own = clip(&p, &id);
    assert_eq!((own.start, own.length), (48_000, 480_000));
    assert_eq!(course(&p, &id).sound, Sound::Recording);
    p.set_tempo(77.0).unwrap();
    assert_eq!(clip(&p, &id).length, 480_000);
    p.set_tempo(120.0).unwrap();
    p.set_clips_follow(ids, true).unwrap();
    let back = clip(&p, &id);
    assert_eq!((back.start, back.length), (48_000, 240_000));
    assert_eq!(course(&p, &id).sound, even(2.0));
}

#[test]
fn stretching_by_an_edge_plays_all_of_it_in_the_new_length() {
    for tempo_changed in [false, true] {
        let (mut p, a) = song(120.0);
        if !tempo_changed {
            p = Project::new(Some(1)).unwrap();
        }
        let a = if tempo_changed {
            a
        } else {
            p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap()
        };
        let mut c = audio(96_000, 96_000);
        c.offset = 24_000;
        c.fade_in.length = 1_000;
        c.gain_points = vec![GainPoint {
            at: 48_000,
            db: 1.0,
        }];
        let id = p.add_clip(a, &c).unwrap();
        assert_eq!(p.stretch_clip(&id, Edge::End, 288_000).unwrap(), 2.0);
        let now = clip(&p, &id);
        assert_eq!(
            (now.start, now.length, now.offset),
            (96_000, 192_000, 48_000)
        );
        assert_eq!((now.fade_in.length, now.gain_points[0].at), (2_000, 96_000));
        assert_eq!(course(&p, &id).sound, even(0.5));
        p.stretch_clip(&id, Edge::Start, 192_000).unwrap();
        let now = clip(&p, &id);
        assert_eq!(
            (now.start, now.length, now.offset),
            (192_000, 96_000, 24_000)
        );
        assert_eq!(now.stretch.speed, 1.0);
        let before = p.snapshot();
        assert!(p.stretch_clip(&id, Edge::End, 192_100).is_err(), "too fast");
        assert!(p.stretch_clip(&id, Edge::End, 192_000).is_err(), "nothing");
        assert_eq!(p.snapshot(), before);
    }
}

#[test]
fn stretched_across_a_ramp_it_was_recorded_along_every_beat_moves_as_far() {
    let (mut p, a) = song(90.0);
    p.add_tempo(4 * Q, 90.0, true).unwrap();
    p.add_tempo(12 * Q, 150.0, false).unwrap();
    let id = p.add_clip(a, &audio(0, 8 * 32_000)).unwrap();
    let was = clip(&p, &id);
    let end = p.tempo_map().grain_sample(was.place.unwrap().length * 2);
    p.stretch_clip(&id, Edge::End, end).unwrap();
    let (now, map) = (clip(&p, &id), p.tempo_map());
    for k in 0..6 {
        let q = k * GRAINS_PER_QUARTER;
        let want = was.recording_frame(map.frame(grain_quarters(q)), &map);
        let got = now.recording_frame(map.frame(grain_quarters(2 * q)), &map);
        assert!((want - got).abs() < 40.0, "beat {k}: {want} {got}");
    }
}

/// What the song held before clips could be stretched: no recording says
/// its tempo, and nothing says that they all have one.
fn from_before(p: &Project) -> Project {
    let mut old = Project::load(&p.save().unwrap(), Some(7)).unwrap();
    let ids: Vec<ClipId> = {
        let s = old.snapshot();
        let all = s.walk().into_iter().flat_map(|(_, n)| n.clips.iter());
        all.map(|c| c.id.clone()).collect()
    };
    for id in ids {
        let (_, m) = old.clip_map(&id).unwrap();
        m.delete("recorded").unwrap();
    }
    let song = old.doc().get_map("song");
    song.delete("clips_recorded").unwrap();
    old.doc().commit();
    old.forget_undo();
    old
}

#[test]
fn a_song_from_before_clips_stretched_plays_as_it_did_until_its_tempo_changes() {
    let (mut p, a) = song(120.0);
    p.set_tempo(90.0).unwrap();
    let id = p.add_clip(a, &audio(64_000, 128_000)).unwrap();
    let mut old = from_before(&p);
    let was = clip(&old, &id);
    assert_eq!((was.start, was.length), (64_000, 128_000));
    assert_eq!(course(&old, &id).sound, Sound::Recording);
    old.set_tempo(180.0).unwrap();
    let now = clip(&old, &id);
    assert_eq!((now.start, now.length), (32_000, 64_000));
    assert_eq!(course(&old, &id).sound, even(2.0));
    // The next change doesn't look again.
    old.set_tempo(90.0).unwrap();
    assert_eq!(course(&old, &id).sound, Sound::Recording);
    let fresh = Project::load(&old.save().unwrap(), Some(9)).unwrap();
    assert_eq!(fresh.snapshot(), old.snapshot());
    for _ in 0..2 {
        old.undo().unwrap();
    }
    assert_eq!(clip(&old, &id), was);
}

#[test]
fn a_clip_added_by_somebody_who_hadnt_heard_of_the_tempo_change_follows_too() {
    let mut a = Project::new(Some(1)).unwrap();
    let t = a.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
    let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
    a.set_tempo(60.0).unwrap();
    let id = b.add_clip(t, &audio(96_000, 96_000)).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    assert_eq!(clip(&a, &id).length, 192_000);
    assert_eq!(course(&a, &id).sound, even(0.5));
}

#[test]
fn damaged_tempos_of_recordings_never_reach_the_engine() {
    use loro::LoroValue as V;
    let (mut p, a) = song(120.0);
    let id = p.add_clip(a, &audio(1_000, 300_000)).unwrap();
    p.add_tempo(2 * Q, 70.0, true).unwrap();
    let change = |at: V, bpm: V| V::List(vec![at, bpm, V::Bool(true)].into());
    let bad = [
        V::Null,
        V::Double(f64::NAN),
        V::Double(-3.0),
        V::Double(1e300),
        V::I64(i64::MIN),
        V::String("120".into()),
        V::List(vec![].into()),
        V::List(vec![V::Double(1e8)].into()),
        V::List(vec![V::Double(-1e8), change(V::I64(0), V::Double(0.0))].into()),
        V::List(
            vec![
                V::Double(f64::INFINITY),
                change(V::I64(i64::MAX), V::Double(1.0)),
            ]
            .into(),
        ),
        V::List(
            vec![
                V::Double(3.0),
                change(V::I64(0), V::Double(1e-9)),
                change(V::I64(1), V::Double(1e9)),
                change(V::Double(2.0), V::Null),
            ]
            .into(),
        ),
    ];
    for v in bad {
        let (_, m) = p.clip_map(&id).unwrap();
        m.insert("recorded", v).unwrap();
        let c = course(&p, &id);
        assert!(c.offset >= 0);
        match c.sound {
            Sound::Recording => {}
            Sound::Even { speed, from, to } => {
                assert!(speed.is_finite() && speed > 0.0 && from < to)
            }
            Sound::Along(a) => assert!(grows(&a.points)),
        }
    }
}

fn grows(points: &[(u64, u64)]) -> bool {
    points[0] == (0, 0)
        && points
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1)
}

/// Found by the test below: the end of a loop with one step of a ramp in
/// it, whose grain is just before the step. It played at the speed from
/// before the step all through.
#[test]
fn a_piece_with_one_step_of_a_ramp_in_it_changes_speed_there() {
    let tempo = |at, bpm, ramp| crate::TempoChange {
        id: crate::TempoId(format!("{at}")),
        at,
        bpm,
        ramp,
    };
    let changes = vec![
        tempo(141_580, 181.0203399389307, true),
        tempo(158_096, 25.581879204290566, false),
    ];
    let song = Arc::new(TempoMap::new(48_000, changes, vec![]));
    let at = song.changes_between(0, i64::MAX / 4);
    let early = at.filter(|&g| song.bpm_at(grain_quarters(g)) != song.bpm_from(g));
    let mut some = 0;
    for step in early.take(20) {
        let sample = song.frame(grain_quarters(step)) as i64;
        let mut c = audio(0, 5_000);
        c.settle_in(&Arc::new(TempoMap::new(48_000, vec![], vec![])), true);
        c.move_to(sample - 1_000, &song);
        let (slow, fast) = c.speeds(&song);
        assert!(slow < fast);
        let course = &courses(std::slice::from_ref(&c), &song)[0];
        for k in 0..20 {
            let at = c.length * k / 20;
            let want = c.recording_frame((c.start + at) as f64, &song);
            assert!((heard(course, at) - want).abs() <= 3.0, "{step} at {at}");
        }
        some += 1;
    }
    assert!(some > 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Whatever the song's map and the recording's, cut, looped, stretched
    /// or moved: the engine plays, at every sample, the recording's frame
    /// that belongs there.
    #[test]
    fn the_engine_plays_the_frame_that_belongs_at_each_sample(
        song in any_map(), made in any_map(), at in 0i64..3_000_000,
        length in 200i64..900_000, offset in 0i64..300_000, speed in 0.25f64..4.0,
        times in proptest::option::of(1.0f64..9.0), to in 0i64..3_000_000,
        steady in any::<bool>(), cut in 0.01f64..0.99,
    ) {
        let made = TempoMap::new(song.rate(), made.tempos().to_vec(), made.meters().to_vec());
        let (song, made) = (Arc::new(song), Arc::new(made));
        let mut c = audio(at, length);
        c.offset = offset;
        c.stretch.speed = speed;
        c.recorded = steady.then(|| Recorded::steady(91.0, song.rate()));
        c.settle_in(&made, true);
        if let Some(n) = times {
            let _ = c.loop_at(c.start + (c.length as f64 * n) as i64, &made);
        }
        c.move_to(to, &song);
        prop_assume!(c.length > 200);
        let at = c.start + ((c.length as f64 * cut) as i64).clamp(1, c.length - 1);
        let (l, r) = c.split_at(at, &song);
        prop_assert_eq!(l.end(), r.start);
        let parts = [l, r];
        for (c, course) in parts.iter().zip(courses(&parts, &song)) {
            prop_assert!(course.offset >= 0 && course.repeat.length >= 0);
            if let Sound::Along(a) = &course.sound {
                prop_assert!(grows(&a.points));
            }
            let (_, fastest) = c.speeds(&song);
            let round = c.recording_window(&song);
            let round = (round.1 - round.0) as f64;
            let drift = DRIFT * f64::from(song.rate());
            for k in 0..20 {
                let at = c.length * k / 20;
                let want = c.recording_frame((c.start + at) as f64, &song);
                let got = heard(&course, at);
                let mut off = (got - want).abs();
                if c.is_looped() {
                    off = off.rem_euclid(round.max(1.0));
                    off = off.min(round.max(1.0) - off);
                }
                // A sample or so of the song, and the drift a loop may have.
                let most = fastest * (3.0 + if c.is_looped() { drift + 2.0 } else { 0.0 }) + 3.0;
                prop_assert!(off <= most, "{at}: {got} for {want}, at most {most}");
            }
        }
    }

    /// The tempo of a recording comes back from the song as it was.
    #[test]
    fn a_recordings_tempo_reads_back_as_it_was_written(
        made in any_map(), from in -1_000_000i64..100_000_000, long in 1i64..10_000_000_000,
    ) {
        let made = Arc::new(made);
        let r = Recorded::along(&made, from, from + long);
        let back = Recorded::from_stored(&r.stored(), &made).unwrap();
        prop_assert_eq!(&back, &r);
        // And says what the song says there.
        let start = made.frame(grain_quarters(from));
        for k in 0..=10 {
            let g = long / 10 * k;
            let want = made.frame(grain_quarters(from + g)) - start;
            prop_assert!((r.frames(g as f64) - want).abs() < 0.2, "{} {want}", r.frames(g as f64));
        }
    }
}

/// The reference song: steps, a ramp and more, all the way through.
#[test]
fn a_long_take_is_laid_along_the_map_in_no_more_points_than_it_has_steps() {
    let tempo = |i: i64, at: i64, bpm: f64, ramp: bool| TempoChange {
        id: TempoId(i.to_string()),
        at,
        bpm,
        ramp,
    };
    let tempos = (0..200)
        .map(|k| tempo(k, k * 8 * Q, 80.0 + (k * 37 % 90) as f64, k % 3 == 0))
        .collect();
    let map = Arc::new(TempoMap::new(48_000, tempos, Vec::new()));
    let mut c = audio(0, 48_000 * 60 * 9);
    c.recorded = Some(Recorded::steady(120.0, 48_000));
    c.settle_in(&map, true);
    let Sound::Along(a) = courses(&[c], &map).remove(0).sound else {
        panic!("it can't be even")
    };
    assert!(grows(&a.points) && a.points.len() <= map.steps().len() + 2);
}

#[test]
fn of_a_long_recording_only_the_minutes_around_its_clips_are_made() {
    let (mut p, a) = song(60.0);
    let minute = 60 * 48_000;
    let mut c = audio(0, minute);
    c.offset = 13 * minute;
    let id = p.add_clip(a, &c).unwrap();
    p.set_tempo(120.0).unwrap();
    let c = course(&p, &id);
    let part = Sound::Even {
        speed: 2.0,
        from: 10 * minute as u64,
        to: 15 * minute as u64,
    };
    assert_eq!((c.sound, c.offset), (part, 3 * minute / 2));
    // Across a border it takes both.
    p.trim_clip(&id, Edge::End, 2 * minute).unwrap();
    let Sound::Even { from, to, .. } = course(&p, &id).sound else {
        panic!("not even");
    };
    assert_eq!((from, to), (10 * minute as u64, 20 * minute as u64));
}
