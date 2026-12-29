//! Themes, tints and looks as a person changes them: by picture, by command,
//! by file, and back again.

use super::super::around_tests::Hand;
use super::*;
use crate::look::Look;

fn hand() -> Hand {
    let mut h = Hand::new(&["track.add audio Vox", "track.add instrument Keys"]);
    h.size = vec2(1_400.0, 1_500.0);
    h.rest();
    h
}

fn run(h: &mut Hand, line: &str) -> String {
    h.app.run(&mut h.song, line, 0);
    h.rest();
    h.app.answer().map(|a| a.0.clone()).unwrap_or_default()
}

fn tap(h: &mut Hand, s: &str) {
    let all = h.words();
    let at = all.iter().rev().find(|w| w.0 == s);
    let at = at.unwrap_or_else(|| panic!("no {s}: {all:?}")).1.center();
    h.click(at);
    h.rest();
}

fn file(name: &str, theme: &str) -> Look {
    Look {
        name: name.into(),
        palette: Some(named(theme).unwrap().palette),
        parts: Some(vec![Part::Name, Part::Level]),
        width: Some(500.0),
        cap: Some(crate::cap::Cap::Grip),
        ..Default::default()
    }
}

use crate::header::Part;

#[test]
fn a_tap_on_a_picture_changes_the_whole_window_and_undo_takes_it_back() {
    let mut h = hand();
    let was = h.app.look_now();
    run(&mut h, "theme");
    for s in stock().iter().rev() {
        tap(&mut h, &s.name);
        assert_eq!(h.app.theme.bg, s.palette.get("bg"), "{}", s.name);
        let egui_has = h.pane_colour();
        assert_eq!(egui_has, s.palette.get("panel"), "egui's own too");
        let now = h.app.look_now();
        assert_eq!(
            (now.parts, now.width, now.cap),
            (was.parts.clone(), was.width, was.cap)
        );
    }
    for s in stock().iter().take(7).skip(1) {
        tap(&mut h, "Undo");
        assert_eq!(h.app.looks.theme, s.name);
    }
    tap(&mut h, "Done");
    assert!(!h.app.arranging.on);
}

#[test]
fn the_tray_is_there_over_every_view_and_in_a_narrow_window() {
    let mut h = hand();
    for size in [
        vec2(1_400.0, 900.0),
        vec2(700.0, 500.0),
        vec2(360.0, 640.0),
        vec2(90.0, 90.0),
    ] {
        h.size = size;
        for tab in [View::Tracks, View::Mixer] {
            for start in [false, true] {
                h.app.tab = tab;
                h.app.saved.open = start;
                run(&mut h, "theme");
                assert!(h.app.arranging.on && h.app.arranging.look);
                if size.x > 300.0 {
                    let all = h.words();
                    let sees = |s: &str| all.iter().any(|w| w.0 == s);
                    assert!(sees("Orchid") && sees("Done"), "{size:?} {all:?}");
                }
                h.key(egui::Key::Escape, egui::Modifiers::NONE);
                h.rest();
                assert!(!h.app.arranging.on, "{size:?}");
            }
        }
    }
}

#[test]
fn its_other_side_arranges_the_headers() {
    let mut h = hand();
    h.app.tab = View::Mixer;
    run(&mut h, "theme");
    tap(&mut h, "Headers");
    assert!(h.app.tab == View::Tracks && h.app.arranging.on && !h.app.arranging.look);
    assert!(!h.app.arranging.places.is_empty(), "the parts lift");
    tap(&mut h, "Look");
    assert!(h.app.arranging.look && h.app.arranging.places.is_empty());
}

#[test]
fn controls_take_their_tracks_colour_only_when_switched_on() {
    let mut h = hand();
    for tab in [View::Tracks, View::Mixer] {
        h.app.tab = tab;
        h.app.looks.tint = false;
        h.rest();
        let own = h.app.theme.track_tints(1);
        assert!(!h.paints(own.bright), "off to begin with");
        run(&mut h, "theme.tracks on");
        assert!(h.paints(own.bright) && h.paints(own.deep));
        // Only while the track is drawn.
        assert_eq!(h.app.theme.accent, h.app.looks.palette.get("accent"));
    }
    run(&mut h, "look.back");
    assert!(!h.app.looks.tint);
}

#[test]
fn a_look_from_a_file_is_shown_and_kept_or_put_back() {
    let mut h = hand();
    let was = h.app.look_now();
    let kept = h.app.prefs();
    h.app
        .open_look(file("Late nights", "Ember").to_file().as_bytes());
    h.rest();
    assert_eq!(h.app.theme.bg, named("Ember").unwrap().palette.get("bg"));
    assert_eq!(h.app.edit.heads.width, 500.0);
    assert_eq!(h.app.prefs(), kept, "not kept until it's kept");
    // Another one on top: it's still the first "before" that comes back.
    h.app.open_look(file("Later", "Paper").to_file().as_bytes());
    h.rest();
    tap(&mut h, "Put it back");
    assert_eq!(h.app.look_now(), was);
    assert_eq!(h.app.prefs(), kept);

    h.app.open_look(file("Tide", "Ember").to_file().as_bytes());
    h.rest();
    tap(&mut h, "Keep");
    assert_eq!(h.app.looks.theme, "Tide 2", "Tide is one of ours");
    let kept = h.app.prefs();
    let mut next = App::new(&h.song);
    next.apply_prefs(&kept);
    assert_eq!(next.prefs(), kept);
    assert_eq!(next.look_now(), h.app.look_now());
    // Even that is a step to go back.
    run(&mut h, "look.back");
    assert_eq!(h.app.look_now(), was);
    assert!(h.app.looks.own.is_empty());
}

#[test]
fn a_damaged_file_changes_nothing() {
    let mut h = hand();
    run(&mut h, "theme velvet");
    let (was, kept) = (h.app.look_now(), h.app.prefs());
    let good = file("x", "Paper").to_file();
    let unreadable = good.replace("#1C1D1E", "#FFFFFF");
    assert_ne!(good, unreadable);
    for bad in [
        &b"RIFF"[..],
        b"",
        &good.as_bytes()[..good.len() / 2],
        unreadable.as_bytes(),
    ] {
        h.app.open_look(bad);
        h.rest();
        assert!(h.app.answer().unwrap().1, "refused in words");
        assert!(h.app.looks.shown.is_none());
        assert_eq!(
            (h.app.look_now(), h.app.prefs()),
            (was.clone(), kept.clone())
        );
    }
}

#[test]
fn looks_are_saved_worn_shared_and_deleted_by_name() {
    let mut h = hand();
    run(&mut h, "theme tide");
    run(&mut h, "fader.cap needle --colour silver");
    run(&mut h, "header.width 480");
    let made = h.app.look_now();
    run(&mut h, "look.save \"My \\\"best\\\" one\"");
    let name = h.app.looks.own[0].name.clone();
    run(&mut h, "theme paper");
    run(&mut h, "fader.cap pointer --colour theme");
    run(&mut h, &format!("theme {}", quote(&name)));
    let back = Look {
        name: made.name.clone(),
        ..h.app.look_now()
    };
    assert_eq!(back, made);
    run(&mut h, &format!("look.share {} --to /tmp/x", quote(&name)));
    run(&mut h, "look.share");
    run(&mut h, "look.open");
    let files = h.app.take_look_files();
    let [LookFile::Write { text, to, .. }, LookFile::Write { to: None, .. }, LookFile::Read(None)] =
        &files[..]
    else {
        panic!("{files:?}");
    };
    assert_eq!(to.as_deref(), Some("/tmp/x"));
    assert_eq!(
        crate::look::open(text.as_bytes()).unwrap().look,
        h.app.looks.own[0]
    );
    run(&mut h, &format!("look.delete {}", quote(&name)));
    assert!(h.app.looks.own.is_empty());
    // Its colours stay on, also after a restart.
    let mut next = App::new(&h.song);
    next.apply_prefs(&h.app.prefs());
    assert_eq!(next.theme.bg, named("tide").unwrap().palette.get("bg"));
    run(&mut h, "look.back");
    assert_eq!(h.app.looks.own.len(), 1);
    for refused in [
        "theme kazoo",
        "look.save Tide",
        "look.save \"  \"",
        "look.delete x",
        "look.share x",
        "look.keep",
    ] {
        run(&mut h, refused);
        assert!(h.app.answer().unwrap().1, "{refused}");
    }
}

#[test]
fn there_is_an_end_to_how_many_are_kept_and_asked() {
    let mut h = hand();
    for i in 0..40 {
        run(&mut h, &format!("look.save Look{i}"));
        run(&mut h, "look.open");
        run(&mut h, &format!("theme {}", stock()[i % 8].name));
        run(&mut h, &format!("header.width {}", 200 + i));
    }
    assert_eq!(h.app.looks.own.len(), MOST_KEPT);
    assert_eq!(h.app.take_look_files().len(), MOST_ASKS);
    assert_eq!(h.app.looks.steps.len(), STEPS);
    let kept = h.app.prefs();
    let mut next = App::new(&h.song);
    next.apply_prefs(&kept);
    assert_eq!(next.looks.own, h.app.looks.own);
    for _ in 0..STEPS + 3 {
        run(&mut h, "look.back");
    }
    assert!(!h.app.can_look_back());
}

#[test]
fn damaged_settings_are_the_usual() {
    let mut h = hand();
    let was = h.app.look_now();
    h.app.apply_prefs("theme=\ntheme=nope\ntheme_colours={\ntheme_colours=[]\ntheme_tracks=7\nown_look=\nown_look={\"backline_look\":1}");
    assert_eq!(h.app.look_now(), was);
    // As it was kept before there were themes.
    h.app.apply_prefs("fader_colour=Orchid\nfader_cap=Round");
    assert_eq!(h.app.look_now().tint, Some(crate::cap::Tint::Theme));
}

/// The page saves settings when they're said to have changed.
#[test]
fn what_a_tap_or_a_command_changes_is_kept_at_once() {
    let mut h = hand();
    run(&mut h, "theme");
    h.app.prefs_dirty = false;
    h.rest();
    assert!(!h.app.prefs_dirty, "nothing changed");
    tap(&mut h, "Paper");
    assert!(std::mem::take(&mut h.app.prefs_dirty));
    h.app.open_look(file("Later", "Tide").to_file().as_bytes());
    h.rest();
    assert!(!h.app.prefs_dirty, "it's only shown");
    tap(&mut h, "Keep");
    assert!(std::mem::take(&mut h.app.prefs_dirty));
}

#[test]
fn awkward_names_go_through_every_command_and_a_restart() {
    let mut h = hand();
    let names = [
        "--to",
        "it's",
        "\"q\" 'r'",
        "$HOME `x`",
        "a\\b\\",
        "= on",
        "#1",
        "ひかり",
        "-",
    ];
    for (i, n) in names.iter().enumerate() {
        run(&mut h, &format!("theme {}", stock()[i % 8].name));
        run(&mut h, &format!("look.save {}", quote(n)));
        assert_eq!(h.app.looks.own.last().unwrap().name, *n);
    }
    let mut next = App::new(&h.song);
    next.apply_prefs(&h.app.prefs());
    assert_eq!(next.looks.own, h.app.looks.own);
    for n in names {
        run(&mut h, &format!("theme {}", quote(n)));
        assert_eq!(h.app.looks.theme, n);
        run(&mut h, &format!("look.share {}", quote(n)));
        run(&mut h, &format!("look.delete {}", quote(n)));
        assert!(!h.app.answer().unwrap().1, "{n}: {:?}", h.app.answer());
    }
    assert!(h.app.looks.own.is_empty());
    h.app.take_look_files();
}
