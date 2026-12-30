use super::*;
use bl_web::Session;

fn pad() -> (String, String) {
    (
        "VST3:Big \"Pad\"".into(),
        "Backline closed while it was playing: Big Pad.".into(),
    )
}

fn song() -> (Session, App) {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let installed = [
        ("Big \"Pad\"", "VST3", true),
        ("Room", "VST3", false),
        ("Room", "AudioUnit", false),
    ];
    app.set_installed_plugins(installed.map(|(n, f, i)| (n.into(), f.into(), i)));
    app.run(&mut song, "track.add instrument Keys", 0);
    (song, app)
}

fn run(song: &mut Session, app: &mut App, line: &str) -> (String, bool) {
    app.run(song, line, 0);
    app.answer.clone().unwrap()
}

#[test]
fn a_plugin_thats_off_is_offered_back_by_name_or_id() {
    let (mut s, mut app) = song();
    app.set_plugins_off([pad()], false, true);
    assert!(app.offs.open);
    let kind = "ext:VST3:Big \"Pad\"";
    assert!(app.offs.why(kind).unwrap().contains("while it was playing"));
    assert_eq!(app.offs.why("ext:VST3:Room"), None);
    for line in [
        format!("plugin.on {}", quote(kind)),
        "plugin.on 'big \"pad\"'".into(),
    ] {
        let (says, refused) = run(&mut s, &mut app, &line);
        if !refused {
            assert!(says.contains("on again"), "{says}");
            assert_eq!(
                app.take_plugin_turns(),
                [("VST3:Big \"Pad\"".to_owned(), true)]
            );
        }
    }
    let line = format!("plugin.on {}", quote(kind));
    assert!(!run(&mut s, &mut app, &line).1, "its id always works");
}

#[test]
fn one_thats_on_can_be_switched_off_and_a_name_two_have_is_asked_about() {
    let (mut s, mut app) = song();
    assert!(run(&mut s, &mut app, "plugin.off Room")
        .0
        .contains("which one"));
    assert!(run(&mut s, &mut app, "plugin.off Nobody").1);
    assert!(run(&mut s, &mut app, "plugin.on Room").1, "it isn't off");
    assert!(app.take_plugin_turns().is_empty());
    assert!(!run(&mut s, &mut app, "plugin.off ext:VST3:Room").1);
    assert_eq!(app.take_plugin_turns(), [("VST3:Room".to_owned(), false)]);
}

#[test]
fn in_a_safe_start_every_installed_plugin_is_off_and_ours_arent() {
    let (mut s, mut app) = song();
    app.set_plugins_off([], true, true);
    assert_eq!(app.offs.why("ext:VST3:Room"), Some(SAFE));
    assert_eq!(app.offs.why("reverb"), None);
    assert!(run(&mut s, &mut app, "plugin.on Room").1);
}

#[test]
fn a_hostile_list_is_cut_down_and_the_window_draws_it() {
    let (mut s, mut app) = song();
    let bad = [
        ("".into(), "x".into()),
        ("no".into(), "x".into()),
        ("VST3:a\nb".into(), "x".into()),
    ];
    let long = (0..2_000).map(|i| (format!("VST3:P{i}"), "why\u{0}\n ".repeat(500)));
    app.set_plugins_off(bad.into_iter().chain(long), false, false);
    assert!(app.offs.all.len() <= MOST && app.offs.all.iter().all(|o| o.says.len() <= 400));
    assert!(run(&mut s, &mut app, "plugins.check on")
        .0
        .contains("plugins are off"));
    let ctx = egui::Context::default();
    let mut out = Vec::new();
    for _ in 0..3 {
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.offs_window(ui.ctx(), &mut out)
        });
        frame.textures_delta.clear(); // nothing is painted here
    }
    assert!(out.is_empty() && app.offs.open);
}
