//! What's said while recording, as it's drawn.

use super::super::tests::words_at;
use super::*;
use bl_web::Session;
use egui::vec2;

fn word(k: usize) -> Word {
    Word {
        says: format!("Trouble {k}"),
        tells: "Do this".into(),
        ..Word::default()
    }
}

/// The words in the window, and where.
fn drawn(app: &mut App, size: egui::Vec2) -> Vec<(String, egui::Rect)> {
    let mut song = Session::demo().unwrap();
    let ctx = egui::Context::default();
    let mut last = Vec::new();
    for _ in 0..3 {
        last = words_at(app, &mut song, &ctx, size, vec![]);
    }
    last.into_iter().map(|w| (w.0, w.1)).collect()
}

#[test]
fn a_warning_stands_there_while_its_true_and_is_nowhere_near_record() {
    let mut app = App::new(&Session::demo().unwrap());
    assert!(app.set_recording_words((0..5).map(word).collect()));
    assert!(
        !app.set_recording_words((0..5).map(word).collect()),
        "nothing new"
    );
    for size in [vec2(1400.0, 900.0), vec2(390.0, 700.0), vec2(300.0, 260.0)] {
        let all = drawn(&mut app, size);
        let at = |w: &str| all.iter().find(|x| x.0.contains(w)).map(|x| x.1);
        assert!(
            at("Trouble 0").is_some_and(|r| r.top() > size.y / 2.0),
            "{size:?}"
        );
        assert!(at("Trouble 1").is_some() && at("Trouble 2").is_none());
        assert!(at("and 3 more").is_some());
    }
    assert!(app.set_recording_words(vec![]));
    let all = drawn(&mut app, vec2(1400.0, 900.0));
    assert!(!all.iter().any(|w| w.0.contains("Trouble")));
}

#[test]
fn what_the_shell_says_is_kept_short_and_the_record_button_says_what_fits() {
    let mut app = App::new(&Session::demo().unwrap());
    assert_eq!(app.record_hint(), "Record (R)");
    app.set_recording_room("Room for 3 h of recording".into());
    assert_eq!(app.record_hint(), "Record (R)\nRoom for 3 h of recording");
    let long = Word {
        says: "\u{7}x".repeat(100_000),
        ..Word::default()
    };
    app.set_recording_words(vec![long; 1_000]);
    assert_eq!(app.recording.words.len(), MOST);
    assert_eq!(app.recording.words[0].says.chars().count(), LONGEST);
}
