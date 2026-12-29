//! How long the canvas takes to lay out a frame while the song plays
//! (M6 piece 1's budget: under 4 ms with 1,000 clips in view), and that it
//! asks for no frames at all when nothing moves. Run by the budget step:
//! `cargo test --release -p bl-canvas --test perf -- --ignored --test-threads=1`.

use bl_canvas::{Canvas, Input, Mods, TransportState};
use bl_edit::overview::{Ask, Made, Outliner};
use bl_web::Session;
use std::time::Instant;

/// CI machines are slower than a person's: `BL_PERF_SLACK` widens the limit.
fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|s: &f64| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

/// 20 tracks of 50 clips, all in view.
fn big_song() -> Session {
    big_song_of("0.9s")
}

/// The same with clips so long; over a second and each meets the next.
fn big_song_of(long: &str) -> Session {
    let mut s = Session::demo().unwrap();
    let names: Vec<String> = s.view().nodes.iter().map(|n| n.name.clone()).collect();
    for n in names {
        let _ = s.run(&format!("track.delete \"{n}\""), 0);
    }
    for t in 0..20 {
        s.run(&format!("track.add audio T{t}"), 0).unwrap();
        for c in 0..50 {
            s.run(&format!("clip.add T{t} take.wav {c}s {long}"), 0)
                .unwrap();
        }
    }
    s
}

fn state(position: i64, playing: bool) -> Option<TransportState> {
    Some(TransportState {
        position,
        playing,
        recording: false,
        by_hand: false,
    })
}

fn canvas(song: &mut Session) -> Canvas {
    let mut c = Canvas::new(song);
    // As much on the lanes as there can be: the headers have their own.
    c.app_mut()
        .apply_prefs("header_fit=false\nheader_width=232");
    c.app_mut().edit.row_height = 32.0;
    c.app_mut().panes = bl_webui_panes();
    c.app_mut().set_transport(state(0, false));
    for _ in 0..5 {
        c.run(song, 1920, 1080, 1.0, 0);
        // Their waveforms: a minute of stereo behind every clip.
        let asks: Vec<Ask> = c.app().edit.waves.asks().to_vec();
        for ask in asks {
            let mut o = Outliner::new(2);
            (0..48_000 * 120).for_each(|i| o.add((i as f32 * 0.37).sin()));
            let made = Made::Outline(o.finish().unwrap());
            c.app_mut().edit.waves.put(ask, made);
        }
    }
    c
}

fn bl_webui_panes() -> bl_webui::app::Panes {
    bl_webui::app::Panes {
        left: false,
        right: false,
        command: false,
    }
}

/// Headers with everything on them, on every one of 1,024 tracks: while the
/// song plays, and while their edge is dragged, which lays them all out anew
/// at every frame; and with every control in its track's colour, and all the
/// looks a person can keep.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_with_full_headers_on_1024_tracks_is_under_4_ms_also_while_they_are_widened() {
    let mut s = Session::empty().unwrap();
    s.run("track.add aux Verb", 0).unwrap();
    s.run("track.add aux Echo", 0).unwrap();
    for t in 0..1_022 {
        s.run(&format!("track.add audio T{t}"), 0).unwrap();
        if t < 64 {
            for plugin in ["compressor", "gate", "utility", "limiter"] {
                let line = format!("insert.add T{t} {plugin}");
                s.run(&line, 0).unwrap();
            }
            s.run(&format!("send.set T{t} Verb -9"), 0).unwrap();
            s.run(&format!("send.set T{t} Echo -12"), 0).unwrap();
        }
    }
    let mut c = Canvas::new(&s);
    c.app_mut().panes = bl_webui_panes();
    c.app_mut()
        .apply_prefs("header_parts=name,switches,level,pan,inserts,sends,io");
    let mut timed = |each: &dyn Fn(&mut Canvas, &mut Session, i64)| {
        (0..3).for_each(|_| drop(c.run(&mut s, 1920, 1080, 1.0, 0)));
        let mut ms: Vec<f64> = (0..200)
            .map(|k| {
                each(&mut c, &mut s, k);
                let t = Instant::now();
                c.run(&mut s, 1920, 1080, 1.0, 0);
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        assert!(c.app().edit.rows.len() >= 4, "headers in view");
        ms.sort_by(f64::total_cmp);
        (ms[100], ms[180])
    };
    let plays = timed(&|c, _, k| c.app_mut().set_transport(state(k * 800, true)));
    let widened = timed(&|c, s, k| {
        c.app_mut()
            .run(s, &format!("header.width {}", 200 + 3 * k), 0);
    });
    let looks = timed(&|c, s, k| {
        if k < 24 {
            c.app_mut().run(s, &format!("look.save Look{k}"), 0);
        }
        c.app_mut().run(s, "theme.tracks on", 0);
        c.app_mut().set_transport(state(k * 800, true));
    });
    println!("full headers on 1,024 tracks: {:.2} ms typical while playing ({:.2} at the 90th percentile), {:.2} while they're widened ({:.2}), {:.2} in the tracks' colours ({:.2})", plays.0, plays.1, widened.0, widened.1, looks.0, looks.1);
    assert!(plays.0 < 4.0 * slack() && widened.0 < 4.0 * slack());
    assert!(looks.0 < 4.0 * slack());
}

/// 10 tracks of 50 MIDI clips with 8 notes each, all in view.
fn big_midi_song() -> Session {
    let mut s = Session::empty().unwrap();
    for t in 0..10 {
        s.run(&format!("track.add instrument M{t}"), 0).unwrap();
        for c in 0..50 {
            s.run(&format!("clip.new M{t} {c}s 0.9s"), 0).unwrap();
            for n in 0..8 {
                let (pitch, at) = (["C4", "E4", "G4", "B4"][n % 4], n as f64 * 0.2);
                s.run(&format!("note.add M{t}#{} {pitch} {at} 0.2", c + 1), 0)
                    .unwrap();
            }
        }
    }
    s
}

/// 64 tracks with eight lanes of 1,000 points each, of every shape.
fn lanes_song() -> Session {
    let mut s = Session::empty().unwrap();
    s.run("track.add aux Room", 0).unwrap();
    let shapes = ["linear", "fast", "slow", "s-curve", "hold", "stairs"];
    for t in 0..64 {
        s.run(&format!("track.add audio T{t}"), 0).unwrap();
        s.run(&format!("send.set T{t} Room -12"), 0).unwrap();
        s.run(&format!("insert.add T{t} compressor"), 0).unwrap();
        for (k, setting) in [
            "fader",
            "pan",
            "mute",
            "send:Room",
            "1.threshold",
            "1.ratio",
            "1.attack",
            "1.release",
        ]
        .into_iter()
        .enumerate()
        {
            for part in 0..5 {
                let point = |i: usize| {
                    let i = part * 200 + i;
                    let v = match setting {
                        "fader" | "send:Room" => format!("-{}", i * 7 % 40),
                        "pan" => format!("L{}", i * 13 % 100),
                        "mute" => ["on", "off"][i % 2].into(),
                        "1.threshold" => format!("-{}", i * 11 % 50),
                        "1.ratio" => format!("{}", 1 + i * 3 % 9),
                        _ => format!("{}", 5 + i * 17 % 90),
                    };
                    let shape = shapes[(i + k) % 6];
                    format!("{}g={v}:{shape}", i * 40_000)
                };
                let points: Vec<String> = (0..200).map(point).collect();
                let line = format!("auto.draw T{t} {setting} {}", points.join(","));
                s.run(&line, 0).unwrap_or_else(|e| panic!("{setting}: {e}"));
            }
        }
    }
    s
}

/// All its lanes open, 16 of them in view.
fn lanes_open(s: &mut Session) -> Canvas {
    let view = s.view();
    assert_eq!(view.nodes[1].lanes.len(), 8);
    assert_eq!(view.nodes[1].lanes[0].points.len(), 1_000);
    let mut c = canvas(s);
    for t in 0..64 {
        c.app_mut().run(s, &format!("auto.lanes T{t} on"), 0);
    }
    // All their points across the window, which is the most there is to draw.
    let end = view.tempo.grain_sample(40_000_000) as f64;
    c.app_mut().edit.timeline = bl_edit::Timeline::new(0.0, end / 1_600.0);
    c.run(s, 1920, 1080, 1.0, 0);
    let shown = c.app().edit.auto.shown.len();
    assert!(shown >= 15, "{shown} lanes in view");
    c
}

/// Lay out 200 frames as the song plays: the typical one, so one stall on a
/// busy machine isn't a failure, and a slow one for the log.
fn while_playing(song: &mut Session, clips: usize) -> (f64, f64) {
    while_playing_in(song, clips, |_, _| {})
}

/// The same in a window `with` something on.
fn while_playing_in(
    song: &mut Session,
    clips: usize,
    with: impl Fn(&mut Canvas, &mut Session),
) -> (f64, f64) {
    let mut c = canvas(song);
    with(&mut c, song);
    c.run(song, 1920, 1080, 1.0, 0);
    let seen = c.app().edit.hits.len();
    assert!(seen >= clips, "{seen} clips in view");
    let mut ms: Vec<f64> = (0..200)
        .map(|k| {
            c.app_mut().set_transport(state(k * 800, true));
            let t = Instant::now();
            c.run(song, 1920, 1080, 1.0, 0);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    (ms[ms.len() / 2], ms[ms.len() * 9 / 10])
}

#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_playing_with_1000_clips_in_view_is_under_4_ms() {
    let (typical, slow) = while_playing(&mut big_song(), 1000);
    println!("frame while playing, 1,000 clips: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
}

/// Show Actions on Screen: five lines there, and a line that names clips by
/// their ids put in words among 10,240 of them.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_with_actions_shown_is_under_4_ms_and_naming_one_under_5() {
    let mut song = big_song();
    let watched = |c: &mut Canvas, song: &mut Session| {
        c.app_mut().run(song, "actions.show on", 0);
        for i in 0..5 {
            c.app_mut()
                .run(song, &format!("tempo.row {}", ["on", "off"][i % 2]), 0);
        }
    };
    let (typical, slow) = while_playing_in(&mut song, 1000, watched);
    println!("frame while playing, actions shown: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
    // It's no command, so it's refused and only the naming is timed.
    let mut c = canvas(&mut song);
    c.run(&mut song, 1920, 1080, 1.0, 0);
    let ids: Vec<String> = song
        .view()
        .nodes
        .iter()
        .filter_map(|n| Some(n.clips.last()?.id.clone()))
        .collect();
    let line = format!("select.none {}", ids.join(","));
    let mut time = |on: &str| {
        c.app_mut().run(&mut song, &format!("actions.show {on}"), 0);
        let mut ms: Vec<f64> = (0..50)
            .map(|_| {
                let t = Instant::now();
                c.app_mut().run(&mut song, &line, 0);
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        ms[25]
    };
    let more = time("on") - time("off");
    println!(
        "a command on {} clips put in words: {more:.2} ms more",
        ids.len()
    );
    assert!(more < 5.0 * slack(), "{more:.2} ms");
}

/// Comped from end to end: every clip meets the next in a crossfade.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_playing_with_1000_joined_clips_in_view_is_under_4_ms() {
    let mut song = big_song_of("1.1s");
    let joins: usize = song.view().nodes.iter().map(|n| n.crossfades.len()).sum();
    assert!(joins >= 20 * 49, "{joins} joins");
    let (typical, slow) = while_playing(&mut song, 1000);
    println!("frame while playing, 1,000 clips and their joins: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
}

/// Every waveform in view is worked out again in every one of these.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_zooming_with_1000_waveforms_in_view_is_under_16_ms() {
    let mut song = big_song();
    let mut c = canvas(&mut song);
    let before = c.app().edit.waves.made;
    let mut ms: Vec<f64> = (0..100)
        .map(|k| {
            let zoom = 1260.0 + f64::from(k);
            c.app_mut().edit.timeline = bl_edit::Timeline::new(0.0, zoom);
            let t = Instant::now();
            c.run(&mut song, 1920, 1080, 1.0, 0);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    let made = c.app().edit.waves.made - before;
    assert!(made >= 100 * 900, "{made} waveforms worked out");
    ms.sort_by(f64::total_cmp);
    let (typical, slow) = (ms[50], ms[90]);
    println!("frame while zooming, 1,000 waveforms: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 16.0 * slack(), "{typical:.2} ms");
}

#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_playing_with_4000_notes_in_view_is_under_4_ms() {
    let (typical, slow) = while_playing(&mut big_midi_song(), 500);
    println!("frame while playing, 500 MIDI clips of 8 notes: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
}

#[test]
fn a_stopped_idle_canvas_asks_for_no_frames() {
    let mut song = Session::demo().unwrap();
    let mut c = canvas(&mut song);
    let f = c.run(&mut song, 1920, 1080, 1.0, 0);
    assert_eq!(
        f.repaint_after_ms, None,
        "nothing moves, so nothing is drawn"
    );
}

/// The other half of a promoted stretch: the command, the song read again
/// and the window drawn with the lanes of three tracks open. The engine's
/// half is in tests/cpp/Comping.cpp; together they have 16 ms.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_promoted_stretch_is_on_screen_in_under_8_ms_with_20_takes_on_64_tracks() {
    let mut s = Session::empty().unwrap();
    for t in 0..64 {
        s.run(&format!("track.add audio T{t}"), 0).unwrap();
        s.run(&format!("clip.add T{t} take.wav 0s 40s"), 0).unwrap();
        // Each its own level, or two of them side by side would be one clip.
        for k in 0..20 {
            s.run(&format!("clip.gain T{t}#1 -{k}"), 0).unwrap();
            s.run(&format!("comp.keep T{t}"), 0).unwrap();
        }
    }
    let mut c = canvas(&mut s);
    c.app_mut().edit.row_height = 44.0;
    for t in 0..3 {
        c.app_mut().run(&mut s, &format!("take.lanes T{t} on"), 0);
    }
    for _ in 0..5 {
        c.run(&mut s, 1920, 1080, 1.0, 0);
    }
    let lanes = c.app().edit.take_lanes.shown.len();
    assert!(lanes >= 20, "{lanes} lanes in view");
    let mut ms: Vec<f64> = (0..40)
        .map(|i| {
            let (track, take, from) = (i % 3, 1 + i % 20, i * 24_000);
            let to = from + 20_000;
            let line = format!("comp.promote T{track} #{take} --from {from} --to {to}");
            let t = Instant::now();
            c.app_mut().run(&mut s, &line, 0);
            c.run(&mut s, 1920, 1080, 1.0, 0);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    let parts = s.view().nodes[0].comp.len();
    assert!(parts > 10, "{parts} stretches play");
    ms.sort_by(f64::total_cmp);
    let (typical, worst) = (ms[20], ms[39]);
    println!("a promoted stretch on screen: {typical:.2} ms typical, {worst:.2} at worst");
    assert!(typical < 8.0 * slack(), "{typical:.2} ms");
}

/// 64 tracks with 8 lanes of 1,000 points each, open: as many as fit are
/// drawn, every shape among them, 1,000 points of each in view.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_playing_with_automation_lanes_open_is_under_4_ms() {
    let mut s = lanes_song();
    let mut c = lanes_open(&mut s);
    let shown = c.app().edit.auto.shown.len();
    let end = s.view().tempo.grain_sample(40_000_000) as f64;
    let time = |c: &mut Canvas, s: &mut Session, zoom: bool| {
        let mut ms: Vec<f64> = (0..200)
            .map(|k| {
                c.app_mut().set_transport(state(k * 800, true));
                if zoom {
                    let per_px = end / (1_600.0 + k as f64);
                    c.app_mut().edit.timeline = bl_edit::Timeline::new(0.0, per_px);
                }
                let t = Instant::now();
                c.run(s, 1920, 1080, 1.0, 0);
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        (ms[100], ms[180])
    };
    let (typical, slow) = time(&mut c, &mut s, false);
    println!("frame while playing, {shown} lanes of 1,000 points: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    let (zooming, slow) = time(&mut c, &mut s, true);
    println!(
        "the same while zooming: {zooming:.2} ms typical, {slow:.2} ms at the 90th percentile"
    );
    c.app_mut().edit.auto.open.clear();
    let (folded, slow) = time(&mut c, &mut s, false);
    println!("the same, folded: {folded:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 4.0 * slack() && zooming < 4.0 * slack());
}

/// Heights, by Alt and the wheel with no track selected: 16 lanes of 1,000
/// points with 7 more tracks' behind them, and 1,000 waveforms.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_zooming_heights_is_under_4_ms_with_lanes_and_16_with_waveforms() {
    let taller = |c: &mut Canvas, s: &mut Session| {
        c.app_mut().edit.selected_track = None;
        c.push(&Input::Move { x: 900.0, y: 500.0 }, Mods::default());
        c.run(s, 1920, 1080, 1.0, 0);
        let mut heights = Vec::new();
        let mut ms: Vec<f64> = (0..200)
            .map(|k| {
                let alt = Mods {
                    alt: true,
                    ..Mods::default()
                };
                let dy = if k / 10 % 2 == 0 { 6.0 } else { -6.0 };
                c.push(&Input::Wheel { dx: 0.0, dy }, alt);
                let t = Instant::now();
                c.run(s, 1920, 1080, 1.0, 0);
                let took = t.elapsed().as_secs_f64() * 1000.0;
                heights.push(c.app().edit.height_of("any"));
                took
            })
            .collect();
        heights.dedup();
        assert!(heights.len() > 150, "{} heights", heights.len());
        ms.sort_by(f64::total_cmp);
        (ms[100], ms[180])
    };
    let mut s = lanes_song();
    let mut c = lanes_open(&mut s);
    let (lanes, slow) = taller(&mut c, &mut s);
    let shown = c.app().edit.auto.shown.len();
    println!("frame while zooming heights, {shown} lanes: {lanes:.2} ms typical, {slow:.2} ms at the 90th percentile");
    let mut s = big_song();
    let mut c = canvas(&mut s);
    let (waves, slow) = taller(&mut c, &mut s);
    println!(
        "the same with 1,000 waveforms: {waves:.2} ms typical, {slow:.2} ms at the 90th percentile"
    );
    assert!(shown >= 12, "{shown} lanes in view");
    assert!(lanes < 4.0 * slack() && waves < 16.0 * slack());
}

/// A track held by its header over a song of 1,024, scrolling at the edge;
/// then let go.
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_dragging_a_track_among_1024_is_under_4_ms_and_the_drop_under_100() {
    let mut s = Session::empty().unwrap();
    for t in 0..1_024 {
        let line = match t % 16 {
            0 => format!("track.add stack S{t}"),
            _ => format!("track.add audio T{t} --in S{}", t / 16 * 16),
        };
        s.run(&line, 0).unwrap();
        if t % 16 != 0 {
            s.run(&format!("clip.add T{t} take.wav {}s 4s", t % 7), 0)
                .unwrap();
        }
    }
    let mut c = canvas(&mut s);
    assert_eq!(c.app().view.nodes.len(), 1_024);
    let one = Mods::default();
    let run = |c: &mut Canvas, s: &mut Session| {
        let t = Instant::now();
        c.run(s, 1920, 1080, 1.0, 0);
        t.elapsed().as_secs_f64() * 1000.0
    };
    let held = c.app().edit.rows[5].clone();
    let (x, y) = (held.1.left() + 100.0, held.1.center().y);
    let at = |y: f32| Input::Move { x, y };
    let button = |y: f32, down: bool| Input::Button {
        x,
        y,
        button: 0,
        down,
    };
    c.push(&at(y), one);
    run(&mut c, &mut s);
    c.push(&button(y, true), one);
    run(&mut c, &mut s);
    let bottom = c.app().edit.lanes.bottom();
    let mut ms: Vec<f64> = (0..300)
        .map(|k| {
            // Up and down the window, and a while at its edge.
            let to = if k < 150 {
                y + (k as f32 * 7.0) % (bottom - y - 60.0)
            } else {
                bottom - 4.0 - (k % 2) as f32
            };
            c.push(&at(to), one);
            run(&mut c, &mut s)
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let (typical, slow) = (ms[150], ms[270]);
    println!("frame while dragging a track among 1,024: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    let place = |c: &Canvas| {
        let nodes = &c.app().view.nodes;
        nodes.iter().position(|n| n.id == held.0).unwrap()
    };
    let before = place(&c);
    let to = bottom - 200.0;
    c.push(&at(to), one);
    run(&mut c, &mut s);
    c.push(&button(to, false), one);
    let drop = run(&mut c, &mut s) + run(&mut c, &mut s);
    println!("the drop, on screen: {drop:.1} ms");
    assert!(place(&c) > before + 16, "it moved");
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
    assert!(drop < 100.0 * slack(), "{drop:.1} ms");
}

/// Compare on, and a mark on every clip in view: a third of them moved, with
/// an arrow, a third trimmed, a third new with a ghost under it (M6 piece 12).
#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_with_compare_on_is_under_4_ms_and_1000_marks_under_2_5() {
    let mut song = big_song();
    song.run("version.save before", 0).unwrap();
    for t in 0..20 {
        let clips = song.view().nodes[t].clips.clone();
        for (k, c) in clips.iter().enumerate() {
            let line = match k % 3 {
                0 => format!("clip.move {} {}", c.id, c.start + 4_000),
                1 => format!("clip.trim {} end {}", c.id, c.end() - 9_000),
                _ => continue,
            };
            song.run(&line, 0).unwrap_or_else(|e| panic!("{line}: {e}"));
        }
        for (k, c) in clips.iter().enumerate().skip(2).step_by(3) {
            song.run(&format!("clip.delete {}", c.id), 0).unwrap();
            song.run(&format!("clip.add T{t} new.wav {k}s 0.9s"), 0)
                .unwrap();
        }
    }
    let compare = |c: &mut Canvas, song: &mut Session| {
        c.app_mut().run(song, "compare before", 0);
        c.app_mut().panes = bl_webui_panes();
        assert!(c.app().edit.compared.is_some());
    };
    // As it opens: what changed gets a taller row, so fewer are in view.
    let (typical, slow) = while_playing_in(&mut song, 600, compare);
    println!("frame while playing, Compare on in a full window: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    // What the marks themselves take, with all twenty tracks fitted in.
    let fitted = |c: &mut Canvas, _: &mut Session| c.app_mut().edit.keep_fitting = true;
    let without = while_playing_in(&mut song, 1000, fitted).0;
    let with = while_playing_in(&mut song, 1000, |c, song| {
        compare(c, song);
        fitted(c, song);
    });
    let marks = with.0 - without;
    println!(
        "1,000 clips' marks: {marks:.2} ms of a frame of {:.2} ms",
        with.0
    );
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
    assert!(marks < 2.5 * slack(), "{marks:.2} ms");
}

/// Comparing a frame with the last one has to cost far less than what it
/// saves: 1,000 clips in view, the playhead moving.
#[test]
#[ignore = "speed: run by the budget step"]
fn finding_what_changed_is_quick() {
    let mut song = big_song();
    let mut c = canvas(&mut song);
    let mut painter = c.painter();
    let (mut ms, mut shares) = (Vec::new(), Vec::new());
    for i in 0..120i64 {
        c.app_mut().set_transport(state(48_000 + i * 1600, true));
        c.run(&mut song, 1920, 1080, 1.0, 0);
        let t = Instant::now();
        let painted = painter.skip();
        if i >= 20 {
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
            shares.push(painted);
        }
    }
    ms.sort_by(f64::total_cmp);
    shares.sort_by(f64::total_cmp);
    let (middle, share) = (ms[ms.len() / 2], shares[shares.len() / 2]);
    // The view turning a page, or a letter not drawn before.
    let whole = shares.iter().filter(|s| **s == 1.0).count();
    println!(
        "what changed, 1,000 clips: {middle:.2} ms (budget 1), {:.1}% of the window, {whole} of 100 frames whole",
        share * 100.0
    );
    assert!(
        share < 0.2 && whole <= 5,
        "{share} of the window, {whole} frames whole"
    );
    assert!(middle < slack(), "{middle} ms");
}
