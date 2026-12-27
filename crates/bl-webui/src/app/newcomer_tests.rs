//! What somebody who opens Backline for the first time looks for, and has to
//! find on screen without being told (the closing pass of M6).

use super::around_tests::Hand;
use super::menus::MENUS;
use super::tests::{tap_narrow, words_at};
use super::*;
use bl_web::Session;

/// Tap the topmost `says`.
fn tap(h: &mut Hand, says: &str) {
    let all = h.words();
    let at = all.iter().rfind(|w| w.0 == says).map(|w| w.1.center());
    let at = at.unwrap_or_else(|| panic!("no {says:?}: {all:?}"));
    h.click(at);
    h.step(vec![]);
}

#[test]
fn the_songs_name_looks_like_the_menu_it_is() {
    let mut h = Hand::new(&[]);
    let title = h.app.view.title.clone();
    let words = h.words();
    let name = words.iter().find(|w| w.0.starts_with(&title)).unwrap();
    let beside = |r: Rect| (0.0..12.0).contains(&(r.left() - name.1.right()));
    assert!(words.iter().any(|w| w.0 == "▾" && beside(w.1)), "{words:?}");
    let says = name.0.clone();
    tap(&mut h, &says);
    assert!(h.words().iter().any(|w| w.0 == "Save a Version…"));
}

#[test]
fn a_track_is_added_from_the_window_and_you_see_it() {
    for (kind, name) in [
        ("Audio", "Audio 1"),
        ("Instrument", "Instrument 1"),
        ("Aux (for sends)", "Aux 1"),
        ("Stack", "Stack 1"),
    ] {
        let mut h = Hand::new(&[]);
        // More tracks than there's room for, seen from the top.
        for i in 0..30 {
            h.app
                .run(&mut h.song, &format!("track.add audio More{i}"), 0);
        }
        h.app.edit.scroll_y = 0.0;
        let was = h.app.view.nodes.len();
        tap(&mut h, "+ Track");
        tap(&mut h, kind);
        for _ in 0..5 {
            h.step(vec![]);
        }
        assert_eq!(h.app.view.nodes.len(), was + 1, "{kind}");
        let new = h.app.view.nodes.iter().find(|n| n.name == name);
        let id = new.unwrap_or_else(|| panic!("no {name}")).id.clone();
        assert_eq!(h.app.edit.selected_track.as_deref(), Some(id.as_str()));
        assert!(h.app.edit.rows.iter().any(|r| r.0 == id), "{name} in view");
        h.app.run(&mut h.song, "undo", 0);
        assert_eq!(h.app.view.nodes.len(), was, "one step back");
    }
}

#[test]
fn an_empty_song_and_a_phone_have_it_too() {
    let mut song = Session::empty().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    tap_narrow(&mut app, &mut song, &ctx, "+ Track");
    tap_narrow(&mut app, &mut song, &ctx, "Audio");
    let size = vec2(420.0, 800.0);
    for _ in 0..3 {
        words_at(&mut app, &mut song, &ctx, size, vec![]);
    }
    assert_eq!(app.view.nodes.len(), 1);
    // With hidden tracks, whose button stands in the same corner.
    app.run(&mut song, "track.hide \"Audio 1\"", 0);
    let words = words_at(&mut app, &mut song, &ctx, size, vec![]);
    let at = |says: &str| words.iter().find(|w| w.0 == says).map(|w| w.1);
    let (add, hidden) = (at("+").or(at("+ Track")).unwrap(), at("1 hidden").unwrap());
    assert!(add.right() <= hidden.left(), "{add:?} {hidden:?}");
}

#[test]
fn the_ruler_says_where_you_are_however_close() {
    let mut h = Hand::new(&[]);
    for (zoom, says) in [(300.0, "1.2"), (0.25, "0:01.001")] {
        let origin = if zoom < 1.0 { 48_000.0 } else { 0.0 };
        h.app.edit.timeline = bl_edit::Timeline::new(origin, zoom);
        h.app.edit.keep_view();
        let words = h.words();
        let (top, left) = (h.app.edit.lanes.top(), h.app.edit.lanes.left());
        let ruler = |w: &&(String, Rect)| w.1.top() < top + 30.0 && w.1.left() > left;
        let there: Vec<&String> = words.iter().filter(ruler).map(|w| &w.0).collect();
        assert!(
            there.iter().any(|w| *w == says),
            "{says} at {zoom}: {there:?}"
        );
    }
}

#[test]
fn history_and_comping_sections_are_in_the_menus() {
    let mut h = Hand::new(&[]);
    let items = h.app.menu_items(false);
    let at = |name: &str| items.iter().position(|i| i.name == name).unwrap();
    let (life, comp) = (at("History"), at("Comp Sections"));
    assert_eq!((items[life].menu, items[comp].menu), ("View", "View"));
    assert!(!items[comp].why_not.is_empty(), "it needs sections first");
    h.app.choose_item(life);
    h.step(vec![]);
    assert!(h.app.menu_items(false)[life].lit);
    assert!(MENUS.iter().any(|m| m.0 == "View"));
}
