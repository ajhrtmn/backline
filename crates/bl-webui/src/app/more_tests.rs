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

#[test]
fn the_key_is_chosen_from_more() {
    let now = Session::demo().unwrap().view().key;
    let now = if now.is_empty() { "—" } else { &now };
    let (mut song, mut app, ctx) = narrow(&["More ▾", now, "F minor"]);
    assert_eq!(song.view().key, "F minor");
    let all = words_at(&mut app, &mut song, &ctx, vec2(420.0, 800.0), vec![]);
    assert!(!all.iter().any(|w| w.0 == "TEMPO"), "More is still open");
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
    assert!(!all.iter().any(|w| w.0 == "TEMPO"), "More is still open");
}
