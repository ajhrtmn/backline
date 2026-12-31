//! Musical typing's button: found where an instrument is played, and off the
//! same way it went on.

use super::tests::{click, frame, key, tap_narrow, words_at};
use super::*;
use bl_web::Session;
use egui::{pos2, vec2, Key, Vec2};

const WIDE: Vec2 = vec2(1900.0, 900.0);

fn song_of(kind: &str) -> (Session, App, egui::Context) {
    let mut song = Session::empty().unwrap();
    song.run(&format!("track.add {kind} Mine"), 0).unwrap();
    let mut app = App::new(&song);
    app.edit.selected_track = Some(app.view.nodes[0].id.clone());
    (song, app, egui::Context::default())
}

fn seen(app: &mut App, song: &mut Session, ctx: &egui::Context, says: &str) -> Option<egui::Rect> {
    (0..3).for_each(|_| drop(words_at(app, song, ctx, WIDE, vec![])));
    let all = words_at(app, song, ctx, WIDE, vec![]);
    all.iter().rfind(|w| w.0 == says).map(|w| w.1)
}

fn tap(app: &mut App, song: &mut Session, ctx: &egui::Context, says: &str) {
    let at = seen(app, song, ctx, says).unwrap_or_else(|| panic!("no {says:?}"));
    for e in [
        egui::Event::PointerMoved(at.center()),
        super::tests::press(at.center(), true),
        super::tests::press(at.center(), false),
    ] {
        words_at(app, song, ctx, WIDE, vec![e]);
    }
}

#[test]
fn the_button_turns_typing_on_and_off_and_lets_go_of_what_is_held() {
    let (mut song, mut app, ctx) = song_of("instrument");
    tap(&mut app, &mut song, &ctx, "♪ Typing");
    assert!(app.live.on());

    // The very next key plays: the click left nothing that takes the keyboard.
    words_at(&mut app, &mut song, &ctx, WIDE, vec![key(egui::Key::A)]);
    let played = app.live.take();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!((played[0].pitch, played[0].velocity), (60, 100));

    // Lit, it says where the keys are, and turns it off.
    tap(&mut app, &mut song, &ctx, "♪ C4 · 100");
    assert!(!app.live.on());
    let ends = app.live.take();
    assert_eq!(ends.last().map(|n| (n.pitch, n.velocity)), Some((60, 0)));
    assert!(seen(&mut app, &mut song, &ctx, "♪ Typing").is_some());
}

#[test]
fn only_an_instrument_track_shows_the_button() {
    let (mut song, mut app, ctx) = song_of("audio");
    assert_eq!(seen(&mut app, &mut song, &ctx, "♪ Typing"), None);
    app.edit.selected_track = None;
    assert_eq!(seen(&mut app, &mut song, &ctx, "♪ Typing"), None);
    // On, it can be turned off whatever is selected.
    app.live.set(Some(true));
    tap(&mut app, &mut song, &ctx, "♪ C4 · 100");
    assert!(!app.live.on());
}

#[test]
fn it_is_under_more_in_a_window_as_narrow_as_a_phone() {
    let (mut song, mut app, ctx) = song_of("instrument");
    tap_narrow(&mut app, &mut song, &ctx, "More ▾");
    tap_narrow(&mut app, &mut song, &ctx, "♪ Typing");
    assert!(app.live.on());
}

#[test]
fn the_track_menu_has_it_and_says_when_it_is_on() {
    let (mut song, mut app, ctx) = song_of("instrument");
    let at = |app: &App| {
        let items = app.menu_items(false);
        let i = items.iter().position(|i| i.name == "Musical Typing");
        i.map(|i| (i, items[i].menu, items[i].lit))
            .expect("in a menu")
    };
    let (i, menu, lit) = at(&app);
    assert_eq!((menu, lit), ("Track", false));
    app.choose_item(i);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(app.live.on() && at(&app).2);
    app.choose_item(i);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(!app.live.on());
    // Pointing somewhere else afterwards changes nothing.
    click(&mut app, &mut song, &ctx, pos2(5.0, 5.0));
    assert!(!app.live.on());
}

/// The keys on screen: a finger plays them, slides to the next, and nothing
/// goes on sounding once it's lifted.
#[test]
fn a_finger_plays_the_keys_on_screen_and_none_sticks() {
    let (mut song, mut app, ctx) = song_of("instrument");
    assert_eq!(seen(&mut app, &mut song, &ctx, "D"), None);
    app.live.set(Some(true));
    let [d, f] = ["D", "F"].map(|k| seen(&mut app, &mut song, &ctx, k).unwrap().center());
    let mut step = |e: Vec<egui::Event>| {
        words_at(&mut app, &mut song, &ctx, WIDE, e);
        let played = app.live.take();
        played
            .iter()
            .map(|n| (n.pitch, n.velocity))
            .collect::<Vec<_>>()
    };
    step(vec![egui::Event::PointerMoved(d)]);
    assert_eq!(step(vec![super::tests::press(d, true)]), [(64, 100)]);
    assert_eq!(step(vec![]), [], "held, it isn't played again");
    assert_eq!(
        step(vec![egui::Event::PointerMoved(f)]),
        [(64, 0), (65, 100)]
    );
    let lifted = vec![super::tests::press(f, false), egui::Event::PointerGone];
    assert_eq!(step(lifted), [(65, 0)]);

    // Closed while a key is down: it ends too.
    step(vec![egui::Event::PointerMoved(d)]);
    assert_eq!(step(vec![super::tests::press(d, true)]), [(64, 100)]);
    app.live.set(Some(false));
    let ends = app.live.take();
    assert_eq!(ends.last().map(|n| (n.pitch, n.velocity)), Some((64, 0)));
}

/// Without a keyboard at all: the octave and how hard, by finger.
#[test]
fn octave_and_velocity_have_buttons() {
    let (mut song, mut app, ctx) = song_of("instrument");
    app.live.set(Some(true));
    // Velocity's is the last + drawn, the octave's the first −.
    tap(&mut app, &mut song, &ctx, "+");
    assert_eq!(app.live.status().unwrap(), "♪ C4 · 120");
    let all = words_at(&mut app, &mut song, &ctx, WIDE, vec![]);
    let minus = all.iter().find(|w| w.0 == "−").unwrap().1.center();
    for e in [
        egui::Event::PointerMoved(minus),
        super::tests::press(minus, true),
        super::tests::press(minus, false),
    ] {
        words_at(&mut app, &mut song, &ctx, WIDE, vec![e]);
    }
    assert_eq!(app.live.status().unwrap(), "♪ C3 · 120");
}

#[test]
fn record_then_the_computers_keys_make_a_clip_and_typing_goes_off_again() {
    let (mut song, mut app, ctx) = song_of("instrument");
    let node = app.view.nodes[0].id.clone();
    let at = |app: &mut App, song: &mut Session, position: Option<i64>, k: Option<Key>| {
        app.set_transport(position.map(|position| crate::transport::State {
            position,
            playing: true,
            recording: true,
            ..Default::default()
        }));
        app.set_recorded((0, i64::MAX), false);
        let all = words_at(app, song, &ctx, WIDE, k.map(key).into_iter().collect());
        all.iter().any(|w| w.0 == "REC")
    };
    at(&mut app, &mut song, None, None);
    app.will_record_notes(vec![node.clone()]);
    at(&mut app, &mut song, Some(0), None);
    assert!(app.is_recording_notes() && app.live.on());
    assert!(
        at(&mut app, &mut song, Some(96_000), None),
        "a clip before a note"
    );
    at(&mut app, &mut song, Some(96_000), Some(Key::A));
    at(&mut app, &mut song, Some(144_000), Some(Key::D));
    assert!(at(&mut app, &mut song, Some(192_000), None));
    // Stop: the clip is in the song, and the keys are the window's again.
    for _ in 0..3 {
        assert!(!at(&mut app, &mut song, None, None));
    }
    assert!(!app.live.on() && !app.is_recording_notes());
    let clips = &app.view.nodes[0].clips;
    assert_eq!(clips.len(), 1, "{:?}", app.answer);
    assert_eq!(app.edit.taking.notes.len(), 0);
    // One step to undo.
    song.run("undo", 0).unwrap();
}

#[test]
fn typing_that_was_on_stays_on_and_another_track_is_not_recorded() {
    let (mut song, mut app, ctx) = song_of("instrument");
    app.live.set(Some(true));
    app.will_record_notes(vec!["another".into()]);
    for (recording, k) in [(true, None), (true, Some(Key::A)), (false, None)] {
        app.set_transport(Some(crate::transport::State {
            position: 9_600,
            playing: recording,
            recording,
            ..Default::default()
        }));
        app.set_recorded((0, i64::MAX), false);
        words_at(
            &mut app,
            &mut song,
            &ctx,
            WIDE,
            k.map(key).into_iter().collect(),
        );
    }
    assert!(app.live.on());
    assert!(app.view.nodes[0].clips.is_empty());
}

#[test]
fn the_instrument_is_changed_from_its_slot() {
    let (mut song, mut app, ctx) = song_of("instrument");
    song.run("instrument.set Mine synth", 0).unwrap();
    app = {
        let picked = app.edit.selected_track.clone();
        let mut a = App::new(&song);
        a.edit.selected_track = picked;
        a
    };
    let now = app.view.nodes[0]
        .instrument
        .as_ref()
        .map(|i| i.name.clone());
    tap(
        &mut app,
        &mut song,
        &ctx,
        &format!("Change {} \u{25BE}", now.unwrap()),
    );
    let other = bl_dsp::INSTRUMENTS
        .iter()
        .find(|i| i.kind != "synth")
        .unwrap();
    tap(&mut app, &mut song, &ctx, other.name);
    for _ in 0..2 {
        words_at(&mut app, &mut song, &ctx, WIDE, vec![]);
    }
    let now = app.view.nodes[0]
        .instrument
        .as_ref()
        .map(|i| i.kind.clone());
    assert_eq!(now.as_deref(), Some(other.kind), "{:?}", app.answer);
}

#[test]
fn capture_asks_for_the_sound_of_armed_tracks_and_says_what_it_costs() {
    use crate::transport::Request;
    let (mut song, mut app, ctx) = song_of("audio");
    app.run(&mut song, "capture", 0);
    let said = app.answer.clone().unwrap();
    assert!(said.1 && said.0.contains("Arm an audio track"), "{said:?}");
    app.run(&mut song, "track.input Mine 1", 0);
    app.run(&mut song, "arm Mine", 0);
    app.edit.cursor = 48_000;
    app.take_transport_requests();
    app.set_kept(125.0, 21_400_000);
    // The button is there with something armed, not only while typing.
    tap(&mut app, &mut song, &ctx, "Capture");
    assert_eq!(app.take_transport_requests(), [Request::Capture(48_000)]);
    // How far back is a setting, and it says what it takes.
    app.run(&mut song, "capture.keep 10", 0);
    let said = app.answer.clone().unwrap();
    assert!(
        said.0.contains("10 minutes") && said.0.contains("51 MB"),
        "{said:?}"
    );
    assert_eq!(app.kept_minutes(), 10);
    let mut another = App::new(&song);
    another.apply_prefs(&app.prefs());
    assert_eq!(another.kept_minutes(), 10);
    for bad in ["capture.keep 0", "capture.keep 61", "capture.keep lots"] {
        app.run(&mut song, bad, 0);
        assert!(app.answer.as_ref().unwrap().1, "{bad}");
        assert_eq!(app.kept_minutes(), 10);
    }
    app.run(&mut song, "capture.keep off", 0);
    assert_eq!(seen(&mut app, &mut song, &ctx, "Capture"), None);
    app.run(&mut song, "capture", 0);
    assert!(app.answer.as_ref().unwrap().1);
    assert!(app.take_transport_requests().is_empty());
}

#[test]
fn a_midi_keyboard_is_recorded_and_captured_without_typing_on() {
    let (mut song, mut app, ctx) = song_of("instrument");
    let node = app.view.nodes[0].id.clone();
    let at = |app: &mut App, position: i64, recording: bool| {
        app.set_transport(Some(crate::transport::State {
            position,
            playing: recording,
            recording,
            ..Default::default()
        }));
        app.set_recorded((0, i64::MAX), false);
    };
    app.will_record_notes(vec![node.clone()]);
    at(&mut app, 0, true);
    at(&mut app, 25_200, true);
    app.heard_key(&node, (64, 90), 0.0, 0.025);
    at(&mut app, 49_200, true);
    // Its clock may be a little off; a key that's let go of is let go of.
    app.heard_key(&node, (64, 0), 0.0, 0.025);
    at(&mut app, 60_000, false);
    for _ in 0..3 {
        words_at(&mut app, &mut song, &ctx, WIDE, vec![]);
    }
    let clip = &app.view.nodes[0].clips[0];
    let notes: Vec<_> = (clip.notes.iter())
        .map(|n| (n.pitch, n.start, n.length))
        .collect();
    let beat = bl_model::TICKS_PER_QUARTER;
    assert_eq!(notes, [(64, beat, beat)]);
    // The song standing still: Capture has it, and only until it's kept.
    // (By the window's own clock, which runs on as frames are drawn.)
    let clock = |ctx: &egui::Context| ctx.input(|i| i.time);
    app.heard_key(&node, (60, 90), clock(&ctx), 0.0);
    for _ in 0..10 {
        words_at(&mut app, &mut song, &ctx, WIDE, vec![]);
    }
    app.heard_key(&node, (60, 0), clock(&ctx), 0.0);
    tap(&mut app, &mut song, &ctx, "Capture");
    words_at(&mut app, &mut song, &ctx, WIDE, vec![]);
    assert_eq!(app.view.nodes[0].clips.len(), 2, "{:?}", app.answer);
}
