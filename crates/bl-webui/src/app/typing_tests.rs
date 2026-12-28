//! Musical typing's button: found where an instrument is played, and off the
//! same way it went on.

use super::tests::{click, frame, key, tap_narrow, words_at};
use super::*;
use bl_web::Session;
use egui::{pos2, vec2, Vec2};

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
