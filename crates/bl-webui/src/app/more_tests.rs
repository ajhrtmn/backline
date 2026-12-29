//! What is under "More" in a narrow window works there as it does in the bar:
//! a menu in it opens, and a value in it can be typed.

use super::tests::{key, tap_narrow, words_at};
use super::*;
use bl_web::Session;

fn narrow(taps: &[&str]) -> (Session, App, egui::Context) {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    for says in taps {
        tap_narrow(&mut app, &mut song, &ctx, says);
    }
    (song, app, ctx)
}

/// Its list shows, below the bar.
fn is_open(all: &[(String, egui::Rect)]) -> bool {
    all.iter().any(|w| w.0 == "KEY" && w.1.top() > 44.0)
}

#[test]
fn the_key_is_chosen_from_more() {
    let (mut song, mut app, ctx) = narrow(&["More ▾"]);
    let all = words_at(&mut app, &mut song, &ctx, vec2(420.0, 800.0), vec![]);
    assert!(is_open(&all));
    let now = Session::demo().unwrap().view().key;
    let now = if now.is_empty() { "—" } else { &now };
    let (mut song, mut app, ctx) = narrow(&["More ▾", now, "F minor"]);
    assert_eq!(song.view().key, "F minor");
    let all = words_at(&mut app, &mut song, &ctx, vec2(420.0, 800.0), vec![]);
    assert!(!is_open(&all), "More is still open");
}

#[test]
fn the_meter_is_chosen_from_more() {
    let now = Session::demo().unwrap().view().meter;
    let (song, ..) = narrow(&["More ▾", &now, "6/8"]);
    assert_eq!(song.view().meter, "6/8");
}

#[test]
fn the_tempo_is_typed_in_more() {
    let now = Session::demo().unwrap().view().tempo_bpm;
    let (mut song, mut app, ctx) = narrow(&["More ▾", &format!("{now:.1}")]);
    let size = vec2(420.0, 800.0);
    for e in [egui::Event::Text("133".into()), key(egui::Key::Enter)] {
        words_at(&mut app, &mut song, &ctx, size, vec![e]);
    }
    for _ in 0..3 {
        words_at(&mut app, &mut song, &ctx, size, vec![]);
    }
    assert_eq!(song.view().tempo_bpm, 133.0);
}

#[test]
fn choosing_a_view_in_more_puts_it_away() {
    let (mut song, mut app, ctx) = narrow(&["More ▾", "Mixer"]);
    assert!(app.tab == View::Mixer);
    let all = words_at(&mut app, &mut song, &ctx, vec2(420.0, 800.0), vec![]);
    assert!(!is_open(&all), "More is still open");
}

/// How late the sound is: shown when it's felt, with who holds it, and never
/// when it isn't or can't be known.
#[test]
fn a_delay_that_is_felt_is_shown_and_leads_to_the_settings() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    let wide = vec2(2400.0, 900.0);
    let mut seen = |app: &mut App, output_ms: f32| {
        app.set_audio_setup(AudioSetup {
            output_ms,
            held_ms: 200.0,
            held_by: "a \"server\"\n".into(),
            ..Default::default()
        });
        (0..3).for_each(|_| drop(words_at(app, &mut song, &ctx, wide, vec![])));
        let all = words_at(app, &mut song, &ctx, wide, vec![]);
        all.iter().any(|w| w.0 == "DELAY")
    };
    for quick in [0.0, 12.0, 59.0, -5.0, f32::NAN, f32::NEG_INFINITY] {
        assert!(!seen(&mut app, quick), "{quick}");
    }
    assert!(seen(&mut app, 235.4));
    let says = app.audio.delay_words().unwrap();
    assert!(
        says.contains("~235 ms after") && says.contains("200 ms of that is held by a \"server\","),
        "{says}"
    );
    app.audio.held_by.clear();
    assert!(app.audio.delay_words().unwrap().contains("smaller buffer"));

    app.audio.held_by = "it".into();
    let (mut song, ctx) = (Session::demo().unwrap(), egui::Context::default());
    tap_narrow(&mut app, &mut song, &ctx, "More ▾");
    tap_narrow(&mut app, &mut song, &ctx, "~235 ms");
    assert!(app.settings_open);
}
