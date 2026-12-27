//! Playing from the canvas: the transport, the playhead, the time selection
//! and the bars that fold to fit the window. The engine here is pretend:
//! the tests read what the page asks of it and tell it what "happened".

use super::tests::{drag, drawn_at, edit_window, frame, key, press};
use super::*;
use crate::transport::{Aim, Request, State};
use bl_web::Session;
use egui::Key;

/// One frame in a window of any size. Returns every text and where it is.
fn frame_at(
    app: &mut App,
    song: &mut Session,
    ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> Vec<(String, Rect)> {
    fn texts(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect();
                if clip.intersects(r) {
                    out.push((t.galley.text().to_owned(), r));
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, out)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    out.textures_delta.clear();
    let mut all = Vec::new();
    for c in &out.shapes {
        texts(&c.shape, c.clip_rect, &mut all);
    }
    all
}

fn at(position: i64, playing: bool) -> Option<State> {
    Some(State {
        position,
        playing,
        ..Default::default()
    })
}

fn with_engine() -> (Session, App, egui::Context) {
    let (song, mut app, ctx) = edit_window(44.0);
    // Not what this computer can do: a busy one would show its notice.
    app.budget = 10_000.0;
    app.set_transport(at(0, false));
    (song, app, ctx)
}

/// A key pressed and let go (held, it would count as repeating).
fn tap(k: Key) -> Vec<egui::Event> {
    let mut up = key(k);
    if let egui::Event::Key { pressed, .. } = &mut up {
        *pressed = false;
    }
    vec![key(k), up]
}

fn asked(app: &mut App) -> Vec<Request> {
    app.take_transport_requests()
}

#[test]
fn space_r_and_enter_work_wherever_there_is_an_engine() {
    let (mut song, mut app, ctx) = with_engine();
    frame(&mut app, &mut song, &ctx, tap(Key::Space));
    assert_eq!(asked(&mut app), [Request::Play(Aim::default())]);
    app.set_transport(at(5_000, true));
    frame(&mut app, &mut song, &ctx, tap(Key::Space));
    assert_eq!(asked(&mut app), [Request::Stop]);
    app.set_transport(at(5_000, false));
    frame(&mut app, &mut song, &ctx, tap(Key::R));
    assert_eq!(asked(&mut app), [Request::Record(Aim::default())]);
    app.set_transport(Some(State {
        position: 9_000,
        playing: true,
        recording: true,
        by_hand: false,
    }));
    frame(&mut app, &mut song, &ctx, tap(Key::R));
    assert_eq!(asked(&mut app), [Request::Stop], "R again keeps the take");
    app.set_transport(Some(State {
        position: 9_000,
        playing: true,
        recording: true,
        by_hand: true,
    }));
    frame(&mut app, &mut song, &ctx, tap(Key::R));
    let punch = Request::Record(Aim::default());
    assert_eq!(asked(&mut app), [punch], "punched in by hand: out again");
    app.set_transport(at(9_000, false));
    for k in [Key::Enter, Key::Home] {
        frame(&mut app, &mut song, &ctx, tap(k));
        assert_eq!(asked(&mut app), [Request::Goto(0)]);
    }
    assert!(!app.dirty, "playing doesn't change the song");
}

#[test]
fn a_page_without_an_engine_keeps_its_message() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    for k in [Key::Space, Key::R] {
        app.answer = None;
        frame(&mut app, &mut song, &ctx, tap(k));
        let (said, refused) = app.answer.clone().unwrap();
        assert!(refused && said.contains("desktop app"), "{said}");
        assert!(asked(&mut app).is_empty());
    }
    let texts = frame_at(&mut app, &mut song, &ctx, vec2(1280.0, 800.0), vec![]);
    assert!(
        !texts.iter().any(|(t, _)| t == "BAR"),
        "no playhead to read"
    );
}

#[test]
fn typing_a_space_in_the_command_bar_does_not_play() {
    let (mut song, mut app, ctx) = with_engine();
    app.focus_line = true;
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![key(Key::Space), egui::Event::Text(" ".into())],
    );
    assert!(asked(&mut app).is_empty());
}

#[test]
fn the_playhead_reads_out_as_a_bar_and_a_time() {
    let (mut song, mut app, ctx) = with_engine();
    app.run(&mut song, "song.tempo 120", 0);
    app.run(&mut song, "song.meter 4/4", 0);
    let rate = i64::from(app.view.sample_rate);
    app.set_transport(at(rate * 9 / 2, true)); // 4.5 s: bar 3, beat 2
    let texts = frame_at(&mut app, &mut song, &ctx, vec2(1280.0, 800.0), vec![]);
    for want in ["BAR", "3.2", "TIME", "0:04.500"] {
        assert!(texts.iter().any(|(t, _)| t == want), "{want}: {texts:?}");
    }
}

#[test]
fn the_view_turns_the_page_with_the_playhead_unless_told_not_to() {
    let (mut song, mut app, ctx) = with_engine();
    let width = f64::from(app.edit.lanes.width());
    let end = app.edit.timeline.sample_at(width) as i64;
    let play_past = |app: &mut App, song: &mut Session| {
        app.edit.timeline.origin = 0.0;
        app.set_transport(at(end - 1_000, true));
        frame(app, song, &ctx, vec![]);
        app.set_transport(at(end + 1_000, true));
        frame(app, song, &ctx, vec![]);
        app.edit.timeline.origin
    };
    assert!(play_past(&mut app, &mut song) > 0.0);
    app.run(&mut song, "transport.follow off", 0);
    assert_eq!(play_past(&mut app, &mut song), 0.0);
    // The choice is kept with the window's other preferences.
    let mut other = App::new(&song);
    assert!(other.transport.follow);
    other.apply_prefs(&app.prefs());
    assert!(!other.transport.follow);
}

#[test]
fn a_click_on_the_ruler_moves_the_playhead_and_one_on_a_lane_only_when_stopped() {
    let (mut song, mut app, ctx) = with_engine();
    let lanes = app.edit.lanes;
    let ruler = egui::pos2(lanes.left() + 200.0, lanes.top() + 5.0);
    let lane = egui::pos2(lanes.left() + 300.0, lanes.bottom() - 4.0);
    let click = |app: &mut App, song: &mut Session, p| {
        frame(app, song, &ctx, vec![egui::Event::PointerMoved(p)]);
        frame(app, song, &ctx, vec![press(p, true)]);
        frame(app, song, &ctx, vec![press(p, false)]);
        frame(app, song, &ctx, vec![]);
        app.take_transport_requests()
    };
    let asks = click(&mut app, &mut song, ruler);
    assert_eq!(asks, [Request::Goto(app.edit.cursor)]);
    assert!(app.edit.cursor > 0);
    // The first answer made room for itself under the lanes.
    frame(&mut app, &mut song, &ctx, vec![]);
    let lane = egui::pos2(lane.x, app.edit.lanes.bottom() - 4.0);
    let asks = click(&mut app, &mut song, lane);
    assert!(
        !asks.is_empty(),
        "{lane:?} in {:?}; {:?}",
        app.edit.lanes,
        app.answer
    );
    assert_eq!(asks, [Request::Goto(app.edit.cursor)]);
    app.set_transport(at(0, true));
    let before = app.edit.cursor;
    assert!(click(&mut app, &mut song, lane - vec2(100.0, 0.0)).is_empty());
    assert_ne!(app.edit.cursor, before, "the cursor still goes there");
    assert_eq!(click(&mut app, &mut song, ruler).len(), 1);
}

#[test]
fn goto_takes_bars_and_times_and_stays_inside_the_song_limits() {
    let (mut song, mut app, _) = with_engine();
    app.run(&mut song, "song.tempo 120", 0);
    let rate = i64::from(app.view.sample_rate);
    for (line, want) in [
        ("transport.goto 2.1", rate * 2),
        ("transport.goto 1.5s", rate * 3 / 2),
        ("transport.goto 24:00", rate * 60 * 24),
    ] {
        app.run(&mut song, line, 0);
        assert_eq!(asked(&mut app), [Request::Goto(want)], "{line}");
    }
    for bad in [
        "transport.goto -5s",
        "transport.goto 99999999999",
        "transport.goto 1.9",
    ] {
        app.run(&mut song, bad, 0);
        assert!(app.answer.as_ref().unwrap().1, "{bad} is refused");
        assert!(asked(&mut app).is_empty(), "{bad}");
    }
    // The engine can say anything; the page still draws.
    for p in [i64::MIN, -1, i64::MAX] {
        app.set_transport(at(p, true));
        assert!(app.transport.position() >= 0);
    }
}

#[test]
fn the_meter_opens_like_the_key_and_tempo() {
    let (mut song, mut app, ctx) = with_engine();
    app.run(&mut song, "song.meter 4/4", 0);
    let p = drawn_at(&mut app, &mut song, &ctx, "4/4").unwrap().center();
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![egui::Event::PointerMoved(p)],
    );
    frame(&mut app, &mut song, &ctx, vec![press(p, true)]);
    frame(&mut app, &mut song, &ctx, vec![press(p, false)]);
    frame(&mut app, &mut song, &ctx, vec![]);
    let q = drawn_at(&mut app, &mut song, &ctx, "7/8")
        .expect("7/8 is offered")
        .center();
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![egui::Event::PointerMoved(q)],
    );
    frame(&mut app, &mut song, &ctx, vec![press(q, true)]);
    frame(&mut app, &mut song, &ctx, vec![press(q, false)]);
    assert_eq!(app.view.meter, "7/8");
}

/// Drag a time selection over the first `rows` tracks.
fn select(app: &mut App, song: &mut Session, ctx: &egui::Context, rows: usize) {
    app.edit.tool = bl_edit::Tool::Select;
    let l = app.edit.lanes;
    let a = egui::pos2(l.left() + 60.0, app.edit.rows[0].1.center().y);
    let b = egui::pos2(l.left() + 260.0, app.edit.rows[rows - 1].1.center().y);
    drag(app, song, ctx, a, b);
}

#[test]
fn dragging_with_the_select_tool_selects_time_across_tracks() {
    let (mut song, mut app, ctx) = with_engine();
    let before = song.view().nodes.len();
    select(&mut app, &mut song, &ctx, 3);
    let r = app.edit.range.clone().expect("a time selection");
    let left = app.edit.timeline.sample_index_at(60.0);
    let right = app.edit.timeline.sample_index_at(260.0);
    assert!(
        (r.from - left).abs() <= 1 && (r.to - right).abs() <= 1,
        "{r:?}"
    );
    assert_eq!(r.first, app.edit.rows[0].0);
    assert_eq!(r.last, app.edit.rows[2].0);
    assert!(
        app.edit.selected_clip.is_none(),
        "one kind of selection at a time"
    );
    assert_eq!(song.view().nodes.len(), before);
    assert!(!app.dirty, "selecting doesn't change the song");
    frame(&mut app, &mut song, &ctx, tap(Key::Escape));
    assert!(app.edit.range.is_none());
}

#[test]
fn in_grid_mode_a_time_selection_lands_on_the_grid() {
    let (mut song, mut app, ctx) = with_engine();
    app.edit.mode = bl_edit::EditMode::Grid;
    app.edit.division = bl_edit::Division::Quarter;
    select(&mut app, &mut song, &ctx, 1);
    let r = app.edit.range.clone().unwrap();
    let beat = f64::from(app.view.sample_rate) * 60.0 / app.view.tempo_bpm;
    for at in [r.from, r.to] {
        let off = (at as f64 / beat - (at as f64 / beat).round()).abs() * beat;
        assert!(off <= 1.0, "{at} is on a beat");
    }
}

#[test]
fn delete_and_the_range_commands_act_on_the_time_selection() {
    let (mut song, mut app, ctx) = with_engine();
    let total = |s: &Session| -> i64 {
        s.view()
            .nodes
            .iter()
            .flat_map(|n| n.clips.iter())
            .map(|c| c.length)
            .sum()
    };
    let all = total(&song);
    // Ending inside a clip, so there's something to cut.
    let end = song
        .view()
        .nodes
        .iter()
        .flat_map(|n| n.clips.iter())
        .map(|c| c.start + c.length / 2)
        .next()
        .unwrap();
    app.run(&mut song, &format!("select.range 0 {end}"), 0);
    assert!(app.edit.range.is_some(), "{:?}", app.answer);
    frame(&mut app, &mut song, &ctx, tap(Key::Delete));
    assert!(total(&song) < all, "{:?}", app.answer);
    app.run(&mut song, "undo", 0);
    assert_eq!(total(&song), all, "one undo");
    // Typed with no --from and --to, it means the selection.
    app.run(&mut song, "range.split", 0);
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    assert_eq!(total(&song), all, "splitting keeps every sample");
    // A copy moves the selection on, so D again copies again.
    let was = app.edit.range.clone().unwrap();
    frame(&mut app, &mut song, &ctx, tap(Key::D));
    let now = app.edit.range.clone().unwrap();
    assert_eq!((now.from, now.to - now.from), (was.to, was.to - was.from));
    // Without a selection, it says how to make one.
    app.run(&mut song, "select.clear", 0);
    app.run(&mut song, "range.delete", 0);
    let (said, refused) = app.answer.clone().unwrap();
    assert!(refused && said.contains("--from"), "{said}");
}

#[test]
fn a_time_selection_goes_when_its_tracks_do() {
    let (mut song, mut app, ctx) = with_engine();
    app.run(&mut song, "track.add audio Extra", 0);
    app.run(&mut song, "select.range 0 1s --tracks Extra", 0);
    assert!(app.edit.range.is_some(), "{:?}", app.answer);
    app.run(&mut song, "track.delete Extra", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(app.edit.range.is_none());
    app.run(&mut song, "select.range 0 1s --tracks Nobody", 0);
    assert!(app.answer.as_ref().unwrap().1 && app.edit.range.is_none());
}

#[test]
fn the_top_bar_is_one_line_with_the_transport_at_any_width() {
    for width in [1211.0, 2560.0, 1920.0, 1440.0, 1024.0, 768.0, 600.0, 430.0] {
        let (mut song, mut app, ctx) = with_engine();
        app.run(
            &mut song,
            "song.title \"A Rather Long Name For A Song Called Alternate 3\"",
            0,
        );
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = frame_at(&mut app, &mut song, &ctx, vec2(width, 800.0), vec![]);
        }
        let bar: Vec<_> = texts.iter().filter(|(_, r)| r.top() < 44.0).collect();
        for (t, r) in &bar {
            assert!(
                r.right() <= width + 0.5,
                "{width}: \"{t}\" runs off the edge at {r:?}"
            );
        }
        let has = |w: &str| bar.iter().any(|(t, _)| t.as_str() == w);
        assert!(
            has("BAR") && has("Tracks") && has("Mixer"),
            "{width}: {bar:?}"
        );
        if width >= 1211.0 {
            assert!(
                has("TEMPO") && has("METER") && has("KEY") && has("TIME"),
                "{width}"
            );
            assert!(
                bar.iter().any(|(t, _)| t.starts_with("A Rather")),
                "{width}: the name"
            );
        }
        // What doesn't fit is in More, and nothing is in both.
        assert_eq!(
            has("Click: off") || has("Click: rec only"),
            width >= 1900.0,
            "{width}"
        );
        assert_eq!(
            bar.iter().any(|(t, _)| t.starts_with("More")),
            width < 1900.0,
            "{width}"
        );
    }
}

#[test]
fn the_toolbar_stays_on_one_line_with_both_panes_open_at_1211() {
    let (mut song, mut app, ctx) = with_engine();
    app.panes = Panes::default();
    for _ in 0..3 {
        frame_at(&mut app, &mut song, &ctx, vec2(1211.0, 800.0), vec![]);
    }
    let texts = frame_at(&mut app, &mut song, &ctx, vec2(1211.0, 800.0), vec![]);
    let y = |w: &str| {
        texts
            .iter()
            .find(|(t, _)| t == w)
            .unwrap_or_else(|| panic!("no {w}"))
            .1
            .center()
            .y
    };
    assert!((y("Smart") - y("Spot")).abs() < 4.0);
    assert!((y("Smart") - y("Keys ▾")).abs() < 4.0);
}

#[test]
fn every_window_size_and_shape_draws_with_room_to_work() {
    for (w, h) in [
        (1280.0, 800.0),
        (3440.0, 1440.0),
        (1080.0, 1920.0),
        (768.0, 1024.0),
        (420.0, 900.0),
        (900.0, 400.0),
        (320.0, 240.0),
        (5120.0, 600.0),
        (60.0, 40.0),
    ] {
        for tab in [View::Tracks, View::Mixer] {
            let (mut song, mut app, ctx) = with_engine();
            app.panes = Panes::default();
            app.tab = tab;
            for _ in 0..3 {
                frame_at(&mut app, &mut song, &ctx, vec2(w, h), vec![]);
            }
            if tab == View::Tracks && w >= 420.0 && h >= 400.0 {
                let l = app.edit.lanes;
                assert!(l.width() >= 150.0, "{w}x{h}: lanes are {l:?}");
                assert!(l.height() >= 120.0, "{w}x{h}: lanes are {l:?}");
                assert!(l.right() <= w && l.bottom() <= h, "{w}x{h}: {l:?}");
            }
        }
    }
}

#[test]
fn a_side_pane_opens_even_in_a_narrow_window() {
    let (mut song, mut app, ctx) = with_engine();
    let size = vec2(430.0, 900.0);
    frame_at(&mut app, &mut song, &ctx, size, vec![]);
    app.choose(super::menus::Do::Show("right"));
    frame_at(&mut app, &mut song, &ctx, size, vec![]);
    let texts = frame_at(&mut app, &mut song, &ctx, size, vec![]);
    assert!(texts.iter().any(|(t, _)| t == "Loops"), "{texts:?}");
    app.choose(super::menus::Do::Show("right"));
    frame_at(&mut app, &mut song, &ctx, size, vec![]);
    let texts = frame_at(&mut app, &mut song, &ctx, size, vec![]);
    assert!(!texts.iter().any(|(t, _)| t == "Loops"));
}

mod fuzz {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Step {
        Line(String),
        Key(Key),
        Engine(Option<(i64, bool, bool)>),
        Size(f32, f32),
        Drag(f32, f32, f32, f32),
        /// A different song takes this one's place.
        Another,
    }

    fn step() -> impl Strategy<Value = Step> {
        let lines = prop::sample::select(vec![
            "transport.play",
            "transport.stop",
            "transport.toggle",
            "transport.record",
            "transport.start",
            "transport.goto 5.1",
            "transport.goto 0",
            "transport.goto 1439:59",
            "transport.goto x",
            "transport.follow",
            "select.range 0 4s",
            "select.range 1.1 9.1",
            "select.range 5s 1s",
            "select.clear",
            "range.split",
            "range.delete",
            "range.duplicate",
            "undo",
            "undo",
            "redo",
            "track.delete Kick",
            "track.add audio New",
            "song.tempo 20",
            "song.meter 7/8",
            "start on",
            "start off",
        ]);
        prop_oneof![
            6 => lines.prop_map(|l| Step::Line(l.into())),
            3 => prop::sample::select(vec![Key::Space, Key::R, Key::Enter, Key::Home, Key::Escape,
                Key::Delete, Key::D, Key::X, Key::Z, Key::S]).prop_map(Step::Key),
            3 => prop_oneof![
                Just(None),
                (prop_oneof![Just(i64::MIN), Just(-1i64), Just(i64::MAX), 0i64..100_000_000], any::<bool>(), any::<bool>()).prop_map(Some),
            ].prop_map(Step::Engine),
            1 => (40.0f32..3000.0, 40.0f32..2000.0).prop_map(|(w, h)| Step::Size(w, h)),
            3 => (0.0f32..1.0, 0.0f32..1.0, 0.0f32..1.0, 0.0f32..1.0).prop_map(|(a, b, c, d)| Step::Drag(a, b, c, d)),
            1 => Just(Step::Another),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(
            std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(24)
        ))]

        #[test]
        fn random_transport_mixed_with_edits_undo_and_other_songs(
            steps in proptest::collection::vec(step(), 1..40)
        ) {
            let (mut song, mut app, ctx) = with_engine();
            let mut size = vec2(1280.0, 800.0);
            for s in steps {
                match s {
                    Step::Line(l) => app.run(&mut song, &l, 0),
                    Step::Key(k) => { frame_at(&mut app, &mut song, &ctx, size, tap(k)); }
                    Step::Engine(e) => app.set_transport(e.map(|(position, playing, recording)| State { position, playing, recording, by_hand: false })),
                    Step::Size(w, h) => size = vec2(w, h),
                    Step::Drag(a, b, c, d) => {
                        let (from, to) = (egui::pos2(a * size.x, b * size.y), egui::pos2(c * size.x, d * size.y));
                        for ev in [egui::Event::PointerMoved(from), press(from, true), egui::Event::PointerMoved(to), press(to, false)] {
                            frame_at(&mut app, &mut song, &ctx, size, vec![ev]);
                        }
                    }
                    Step::Another => { song = Session::demo().unwrap(); app.refresh(&song); }
                }
                frame_at(&mut app, &mut song, &ctx, size, vec![]);
                for r in app.take_transport_requests() {
                    if let Request::Goto(p) = r {
                        prop_assert!((0..=24 * 3600 * i64::from(app.view.sample_rate)).contains(&p));
                    }
                }
                let tl = app.edit.timeline;
                prop_assert!(tl.origin.is_finite() && tl.origin >= 0.0 && tl.samples_per_px > 0.0);
                if let Some(r) = &app.edit.range {
                    prop_assert!(0 <= r.from && r.from < r.to);
                }
            }
        }
    }
}
