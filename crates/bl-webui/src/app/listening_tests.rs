use super::super::tests::{edit_window, key, press};
use super::*;
use crate::app::AudioSetup;
use crate::transport::State;
use bl_web::Session;

const WIDE: f32 = 2400.0;

/// One frame at a time of its own, in a window this wide.
fn frame(
    app: &mut App,
    song: &mut Session,
    ctx: &egui::Context,
    at: (f64, f32),
    events: Vec<egui::Event>,
) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(at.1, 800.0))),
        time: Some(at.0),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    out.textures_delta.clear();
}

fn window() -> (Session, App, egui::Context) {
    let (song, mut app, ctx) = edit_window(44.0);
    app.budget = 10_000.0;
    app.set_transport(Some(State::default()));
    (song, app, ctx)
}

/// Where button `n` is: the readouts and buttons of the bar as a screen
/// reader finds them would do, but its words are enough.
fn button(app: &mut App, song: &mut Session, ctx: &egui::Context, words: &str) -> egui::Pos2 {
    at(app, song, ctx, words, 0.0..44.0)
}

/// The same, anywhere this far down the window.
fn at(
    app: &mut App,
    song: &mut Session,
    ctx: &egui::Context,
    words: &str,
    down: std::ops::Range<f32>,
) -> egui::Pos2 {
    let mut found = None;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDE, 800.0))),
        time: Some(ctx.input(|i| i.time) + 0.01),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    out.textures_delta.clear();
    fn find(s: &egui::Shape, words: &str, down: &std::ops::Range<f32>, found: &mut Option<Rect>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == words => {
                let r = t.visual_bounding_rect();
                if down.contains(&r.top()) {
                    *found = Some(r);
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, words, down, found)),
            _ => {}
        }
    }
    for c in &out.shapes {
        find(&c.shape, words, &down, &mut found);
    }
    found.unwrap_or_else(|| panic!("{words} is there")).center()
}

fn setup(output: &str) -> AudioSetup {
    AudioSetup {
        driver: "ALSA".into(),
        output: output.into(),
        ..Default::default()
    }
}

#[test]
fn a_tap_goes_there_and_a_hold_keeps_the_level_on_it() {
    let (mut song, mut app, ctx) = window();
    for t in 0..2 {
        frame(
            &mut app,
            &mut song,
            &ctx,
            (f64::from(t) * 0.1, WIDE),
            vec![],
        );
    }
    let p = button(&mut app, &mut song, &ctx, "-20");
    frame(
        &mut app,
        &mut song,
        &ctx,
        (2.0, WIDE),
        vec![egui::Event::PointerMoved(p)],
    );
    frame(&mut app, &mut song, &ctx, (2.1, WIDE), vec![press(p, true)]);
    frame(
        &mut app,
        &mut song,
        &ctx,
        (2.2, WIDE),
        vec![press(p, false)],
    );
    frame(&mut app, &mut song, &ctx, (2.3, WIDE), vec![]);
    assert_eq!(app.listening.level, Some(-200));
    assert!((app.listening.gain() - 0.1).abs() < 1e-6);
    // Another level, held on the same button: it's that one from now on, and
    // letting go doesn't go anywhere.
    app.run(&mut song, "listening -14.5", 0);
    frame(&mut app, &mut song, &ctx, (3.0, WIDE), vec![press(p, true)]);
    frame(&mut app, &mut song, &ctx, (3.3, WIDE), vec![]);
    assert_eq!(app.listening.buttons[2], Some(-200), "not yet");
    frame(&mut app, &mut song, &ctx, (3.7, WIDE), vec![]);
    frame(&mut app, &mut song, &ctx, (3.8, WIDE), vec![]);
    assert_eq!(app.listening.buttons[2], Some(-145));
    frame(
        &mut app,
        &mut song,
        &ctx,
        (9.0, WIDE),
        vec![press(p, false)],
    );
    frame(&mut app, &mut song, &ctx, (9.1, WIDE), vec![]);
    assert_eq!(app.listening.level, Some(-145));
    assert!(!app.dirty, "the song doesn't change");
}

#[test]
fn keys_and_commands_go_to_and_fro() {
    let (mut song, mut app, ctx) = window();
    let alt = |app: &mut App, song: &mut Session, k: egui::Key| {
        let mut e = key(k);
        if let egui::Event::Key { modifiers, .. } = &mut e {
            *modifiers = egui::Modifiers::ALT;
        }
        let mut up = e.clone();
        if let egui::Event::Key { pressed, .. } = &mut up {
            *pressed = false;
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDE, 800.0))),
            events: vec![e, up],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
        out.textures_delta.clear();
    };
    alt(&mut app, &mut song, egui::Key::Num2);
    assert_eq!(app.listening.level, Some(-100));
    alt(&mut app, &mut song, egui::Key::Num4);
    assert_eq!((app.listening.level, app.listening.gain()), (None, 0.0));
    alt(&mut app, &mut song, egui::Key::D);
    assert_eq!(app.listening.level, Some(-100));
    alt(&mut app, &mut song, egui::Key::D);
    assert_eq!(app.listening.level, None);
    for (line, want) in [
        ("listening 0", Some(0)),
        ("listening.button 3", Some(-200)),
        ("listening back", Some(0)),
        ("listening off", None),
    ] {
        app.run(&mut song, line, 0);
        assert!(!app.answer.as_ref().unwrap().1, "{line}: {:?}", app.answer);
        assert_eq!(app.listening.level, want, "{line}");
    }
    for bad in [
        "listening 3",
        "listening NaN",
        "listening.button 5",
        "listening.button 0",
        "listening.save 9",
        "listening -900",
    ] {
        app.run(&mut song, bad, 0);
        assert!(app.answer.as_ref().unwrap().1, "{bad} is refused");
        assert_eq!(app.listening.level, None, "{bad}");
    }
    assert!(!app.dirty);
}

#[test]
fn the_fader_is_behind_the_number() {
    let (mut song, mut app, ctx) = window();
    app.run(&mut song, "listening -6", 0);
    for t in 0..2 {
        frame(
            &mut app,
            &mut song,
            &ctx,
            (f64::from(t) * 0.1, WIDE),
            vec![],
        );
    }
    let p = button(&mut app, &mut song, &ctx, "-6");
    frame(
        &mut app,
        &mut song,
        &ctx,
        (2.0, WIDE),
        vec![egui::Event::PointerMoved(p)],
    );
    frame(&mut app, &mut song, &ctx, (2.1, WIDE), vec![press(p, true)]);
    frame(
        &mut app,
        &mut song,
        &ctx,
        (2.2, WIDE),
        vec![press(p, false)],
    );
    frame(&mut app, &mut song, &ctx, (2.3, WIDE), vec![]);
    let label = at(&mut app, &mut song, &ctx, "-6 dB", 0.0..800.0);
    assert_eq!(app.listening.level, Some(-60), "looking changes nothing");
    // The cap is right of the scale; pulled down, and let go.
    let mut p = label + vec2(17.0, 70.0);
    frame(
        &mut app,
        &mut song,
        &ctx,
        (3.0, WIDE),
        vec![egui::Event::PointerMoved(p)],
    );
    frame(&mut app, &mut song, &ctx, (3.1, WIDE), vec![press(p, true)]);
    let mut seen = Vec::new();
    for k in 0..8 {
        p.y += 8.0;
        let moved = vec![egui::Event::PointerMoved(p)];
        frame(
            &mut app,
            &mut song,
            &ctx,
            (3.2 + f64::from(k) * 0.05, WIDE),
            moved,
        );
        seen.push(app.listening.level);
    }
    frame(
        &mut app,
        &mut song,
        &ctx,
        (4.0, WIDE),
        vec![press(p, false)],
    );
    frame(&mut app, &mut song, &ctx, (4.1, WIDE), vec![]);
    assert!(app.listening.level < Some(-60), "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0] >= w[1]), "{seen:?}");
    // The whole pull is one move: back is where it was.
    app.run(&mut song, "listening back", 0);
    assert_eq!(app.listening.level, Some(-60));
}

#[test]
fn it_belongs_to_the_computer_and_comes_back_after_a_restart() {
    let mut l = Listening::default();
    l.ask(ListenAsk::To(Some(-125)));
    l.ask(ListenAsk::Save(1, None));
    l.ask(ListenAsk::To(None));
    l.ask(ListenAsk::OnSpeakers(Some(true)));
    l.plays_on("ALSA", "Phones");
    let read = |text: &str| {
        let mut l = Listening::default();
        for (k, v) in text.lines().filter_map(|x| x.split_once('=')) {
            l.apply(k, v);
        }
        l
    };
    let mut again = read(&l.prefs());
    assert_eq!(again.prefs(), l.prefs());
    assert_eq!((again.level, again.before), (None, Some(-125)));
    assert_eq!(again.buttons[1], Some(-125));
    assert!(again.on_speakers && again.plays_on("ALSA", "Phones").is_none());
    // Damaged: what can't be read is as it was, and never louder than 0 dB.
    for bad in [
        "listen=999\nlisten_before=x\nlisten_buttons=5,,off,-100,-3,-4\nlisten_known=zz,,1\nlisten_speakers=7",
        "listen=NaN\nlisten_buttons=\nlisten_known=\nlisten=-99999999999999",
        "listen",
    ] {
        let l = read(bad);
        assert_eq!(l.level, Some(0), "{bad}");
        assert!(l.buttons.iter().flatten().all(|t| (-600..=0).contains(t)));
        assert!((0.0..=1.0).contains(&l.gain()));
    }
}

#[test]
fn a_new_output_starts_quiet_once_and_says_so() {
    let (_, mut app, _) = window();
    app.prefs_dirty = false;
    app.set_audio_setup(setup(""));
    assert_eq!(app.listening.level, Some(0), "no output, nothing to hear");
    app.set_audio_setup(setup("Speakers"));
    assert_eq!(app.listening.level, Some(-200));
    assert!(app.prefs_dirty && app.note.as_ref().unwrap().contains("20 dB"));
    // Turned up by hand, it stays up, there and when it's back.
    app.listening.ask(ListenAsk::To(Some(0)));
    app.set_audio_setup(setup("Speakers"));
    assert_eq!(app.listening.level, Some(0));
    app.set_audio_setup(setup("Phones"));
    assert_eq!(app.listening.level, Some(-200));
    app.listening.ask(ListenAsk::To(Some(0)));
    app.set_audio_setup(setup("Speakers"));
    assert_eq!(app.listening.level, Some(0));
    // Already quieter: nothing to say.
    app.listening.ask(ListenAsk::To(None));
    app.note = None;
    app.set_audio_setup(setup("Headset"));
    assert!(app.listening.level.is_none() && app.note.is_none());
    // Only so many are remembered, and none by its name.
    for i in 0..200 {
        app.set_audio_setup(setup(&format!("Out {i}")));
    }
    assert_eq!(app.listening.known.len(), MOST_KNOWN);
    assert!(!app.prefs().contains("Out 1") && !app.prefs().contains("Speakers"));
}

#[test]
fn another_song_opens_at_its_own_place_with_this_computers_level() {
    let (mut song, mut app, _) = window();
    app.run(&mut song, "listening -10", 0);
    let mut other = App::new(&song);
    let tab = other.tab;
    let text = app.prefs().replace("tab=", "tab=mixer\ntab=");
    other.apply_prefs_elsewhere(&text);
    assert_eq!(other.listening.level, Some(-100));
    assert!(other.tab == tab);
}

#[test]
fn in_a_narrow_window_more_says_how_far_down_it_is() {
    let (mut song, mut app, ctx) = window();
    app.run(&mut song, "listening -20", 0);
    let mut out = false;
    for t in 0..3 {
        frame(
            &mut app,
            &mut song,
            &ctx,
            (f64::from(t) * 0.1, 700.0),
            vec![],
        );
    }
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 800.0))),
        ..Default::default()
    };
    let shapes = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song)).shapes;
    for c in &shapes {
        if let egui::Shape::Text(t) = &c.shape {
            out |= t.galley.text() == "-20 dB ▾";
        }
    }
    assert!(out);
}

#[test]
fn without_room_the_buttons_are_behind_the_number() {
    let (mut song, mut app, ctx) = window();
    // Wider than anything folds for, and a little less than all of it.
    for (width, inside) in [(WIDE, false), (1_500.0, false), (1_100.0, true)] {
        for t in 0..3 {
            frame(
                &mut app,
                &mut song,
                &ctx,
                (f64::from(t) * 0.1, width),
                vec![],
            );
        }
        if width == WIDE || inside {
            assert_eq!(app.listening.buttons_inside, inside, "{width}");
        }
    }
}
