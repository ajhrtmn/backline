//! Tests of the page as a whole: frames driven with real input events.

use super::*;
use bl_model::PrintJob;
use bl_web::Session;

pub(super) fn frame(
    app: &mut App,
    song: &mut dyn bl_web::Song,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(1280.0, 800.0),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    assert!(!out.shapes.is_empty(), "the frame drew something");
    out.textures_delta.clear();
}

#[test]
fn settings_show_the_audio_device_and_ask_the_shell_for_changes() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    // Ctrl+, and the command open it; drawn with nothing reported yet.
    app.run(&mut song, "settings", 0);
    assert!(app.settings_open);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.set_audio_setup(AudioSetup {
        drivers: vec!["ALSA".into(), "JACK".into()],
        driver: "ALSA".into(),
        inputs: vec!["Built-in".into(), "Interface 2x2".into()],
        outputs: vec!["Built-in".into(), "Interface 2x2".into()],
        input: "Built-in".into(),
        output: "Built-in".into(),
        rates: vec![96_000, 44_100, 48_000, 48_000, 0, u32::MAX],
        rate: 48_000,
        buffers: vec![128, 256, 512],
        buffer: 256,
        input_channels: vec!["In 1".into(), "In 2".into()],
        output_channels: vec!["Out 1".into(), "Out 2\u{0}".into()],
        latency_ms: f32::NAN,
        output_ms: 20.0,
        held_ms: 0.0,
        held_by: String::new(),
        error: String::new(),
    });
    assert_eq!(app.audio.rates, vec![44_100, 48_000, 96_000]);
    assert_eq!(app.audio.latency_ms, 0.0);
    assert_eq!(app.audio.output_channels[1], "Out 2");
    frame(&mut app, &mut song, &ctx, vec![]);
    // Changes are checked against what the device offers, then queued.
    app.run(
        &mut song,
        "audio --output \"interface 2x2\" --rate 96000 --buffer 128 --tone",
        0,
    );
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    assert_eq!(
        app.take_audio_requests(),
        vec![
            ("output".to_owned(), "Interface 2x2".to_owned()),
            ("rate".into(), "96000".into()),
            ("buffer".into(), "128".into()),
            ("tone".into(), String::new()),
        ]
    );
    for bad in [
        "audio --output Nowhere",
        "audio --rate 22050",
        "audio --buffer 100",
        "audio --rate 5",
        "audio --rate fast",
        "audio --driver \"\"",
        "audio --driver CoreAudio",
        "audio extra",
    ] {
        app.run(&mut song, bad, 0);
        assert!(app.answer.as_ref().unwrap().1, "{bad} should be refused");
    }
    assert!(app.take_audio_requests().is_empty());
    // A new driver's devices are the shell's to check.
    app.run(
        &mut song,
        "audio --driver jack --output \"Some JACK port\"",
        0,
    );
    assert_eq!(app.take_audio_requests().len(), 2);
    // A flood is bounded.
    for _ in 0..100 {
        app.run(&mut song, "audio --tone", 0);
    }
    assert!(app.take_audio_requests().len() <= 64);
    // A hostile report stays bounded; an error shows.
    app.set_audio_setup(AudioSetup {
        outputs: vec!["x".repeat(10_000); 5_000],
        error: "device busy".into(),
        ..Default::default()
    });
    assert!(app.audio.outputs.len() <= 256 && app.audio.outputs[0].len() <= 120);
    frame(&mut app, &mut song, &ctx, vec![]);
    // No flags: just opens the page.
    app.run(&mut song, "settings off", 0);
    app.run(&mut song, "audio", 0);
    assert!(app.settings_open);
    app.run(&mut song, "settings off", 0);
    assert!(!app.settings_open);
    assert_eq!(
        app.edit.keymap.action(bl_edit::Chord::cmd("Comma")),
        Some(bl_edit::Action::Settings)
    );
}

#[test]
fn the_machine_budget_is_measured_set_kept_and_warns_calmly() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    assert!(app.budget >= 16.0 && !app.budget_set);
    // Set it below what the song needs: the notice shows, nothing is refused.
    app.run(&mut song, "budget 16", 0);
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    assert_eq!(app.budget, 16.0);
    assert!(app.song_cost() > 14.4);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.run(&mut song, "track.add audio More", 0);
    assert!(!app.answer.as_ref().unwrap().1);
    // While it plays comfortably it says nothing; a strained engine says so.
    app.set_live_load(Some(0.2));
    assert_eq!(
        crate::budget::advice(app.song_cost(), app.budget, app.live_load),
        crate::budget::Advice::Fine
    );
    app.set_live_load(Some(f32::NAN));
    assert_eq!(app.live_load, None);
    app.set_live_load(Some(9.0));
    assert_eq!(app.live_load, Some(1.0));
    frame(&mut app, &mut song, &ctx, vec![]);
    // Kept across a restart; bad values are refused or skipped.
    let prefs = app.prefs();
    let mut again = App::new(&song);
    again.apply_prefs(&prefs);
    assert!(again.budget_set && again.budget == 16.0);
    for bad in ["budget 0", "budget -5", "budget lots", "budget 99999999999"] {
        app.run(&mut song, bad, 0);
        assert!(app.answer.as_ref().unwrap().1, "{bad} should be refused");
    }
    again.apply_prefs("budget=NaN\nbudget=1e30\nbudget=3\n");
    assert_eq!(again.budget, 16.0);
    // Measured again on request, and then not saved.
    app.run(&mut song, "budget auto", 0);
    assert!(!app.budget_set && !app.prefs().contains("budget="));
}

#[test]
fn overlapping_clips_draw_on_top_with_their_crossfade_and_undo() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    let find = |app: &App| {
        app.view
            .nodes
            .iter()
            .find(|n| n.name == "Kick In")
            .unwrap()
            .clone()
    };
    let kick = find(&app).clips[0].clone();
    assert!(find(&app).crossfades.is_empty() || find(&app).clips.len() > 1);
    // A copy laid over the second half of it: it goes on top, and the
    // join gets a crossfade.
    app.run(&mut song, &format!("clip.duplicate {}", kick.id), 0);
    let dup = find(&app)
        .clips
        .iter()
        .find(|c| c.id != kick.id)
        .unwrap()
        .id
        .clone();
    app.run(
        &mut song,
        &format!("clip.move {dup} {}", kick.start + kick.length / 2),
        0,
    );
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    let n = find(&app);
    let top = n.clips.iter().find(|c| c.id == dup).unwrap();
    let under = n.clips.iter().find(|c| c.id == kick.id).unwrap();
    assert!(top.layer > under.layer);
    let x = n
        .crossfades
        .iter()
        .find(|x| x.in_clip == dup)
        .expect("a crossfade at the join");
    assert_eq!(x.out_clip, kick.id);
    assert_eq!(x.start, top.start);
    assert_eq!(
        x.length,
        (f64::from(app.view.sample_rate) * bl_model::JOIN_CROSSFADE_MS / 1000.0).round() as i64
    );
    // Drawn, with the pointer over the zone and away.
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![egui::Event::PointerMoved(egui::pos2(640.0, 300.0))],
    );
    // Moving the original puts it on top: the crossfade moves to its end.
    app.run(
        &mut song,
        &format!("clip.move {} {}", kick.id, kick.start),
        0,
    );
    let n = find(&app);
    let x = n
        .crossfades
        .iter()
        .find(|x| x.out_clip == kick.id)
        .expect("a crossfade before the join");
    assert_eq!(x.start + x.length, kick.end());
    app.run(&mut song, "undo", 0);
    app.run(&mut song, "undo", 0);
    app.run(&mut song, "undo", 0);
    assert_eq!(find(&app).clips.len(), 1);
    assert!(find(&app).crossfades.is_empty());
    frame(&mut app, &mut song, &ctx, vec![]);
}

#[test]
fn a_folded_stack_shows_its_clips_and_moves_those_in_range_together() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    let find = |app: &App, name: &str| {
        app.view
            .nodes
            .iter()
            .find(|n| n.name == name)
            .unwrap()
            .clone()
    };
    let kick = find(&app, "Kick In").clips[0].id.clone();
    // A second clip, on the snare, over the kick's range.
    app.run(&mut song, &format!("clip.duplicate {kick}"), 0);
    let dup = find(&app, "Kick In").clips[1].id.clone();
    app.run(
        &mut song,
        &format!("clip.move {dup} 0 --to \"Drums/Snare Top\""),
        0,
    );
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    let drums = find(&app, "Drums").id;
    app.edit.folded.insert(drums);
    frame(&mut app, &mut song, &ctx, vec![]);
    let hit = app
        .edit
        .hits
        .iter()
        .find(|h| h.clip.id == kick)
        .expect("the kick's clip is on the folded lane");
    assert_eq!(hit.group, std::slice::from_ref(&dup));
    // A muted, coloured clip still draws there.
    app.run(&mut song, &format!("clip.mute {dup} on"), 0);
    app.run(&mut song, &format!("clip.colour {dup} green"), 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    // Moving them together: one command, both move, one undo.
    app.run(&mut song, &format!("clip.move {kick},{dup} 48000"), 0);
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    assert_eq!(find(&app, "Kick In").clips[0].start, 48_000);
    assert_eq!(find(&app, "Snare Top").clips[0].start, 48_000);
    app.run(&mut song, "undo", 0);
    assert_eq!(find(&app, "Snare Top").clips[0].start, 0);
    assert_eq!(find(&app, "Kick In").clips[0].start, 0);
}

#[test]
fn low_latency_switches_comes_on_when_armed_and_shows_what_changed() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    assert!(!app.low_latency_now());
    app.run(&mut song, "lowlatency", 0);
    assert!(app.low_latency_now());
    app.run(&mut song, "ll off", 0);
    assert!(!app.low_latency_now());
    // Auto: on by itself while a track is armed, kept in the preferences.
    app.run(&mut song, "lowlatency --auto on", 0);
    assert!(!app.low_latency_now(), "auto alone doesn't switch it on");
    app.run(&mut song, "arm \"Vox Lead\" on", 0);
    assert!(app.low_latency_now());
    let mut again = App::new(&song);
    again.apply_prefs(&app.prefs());
    assert!(again.low_latency_auto);
    app.run(&mut song, "lowlatency maybe", 0);
    assert!(app.answer.as_ref().unwrap().1, "a bad word is refused");
    // The engine's report, hostile values included, draws.
    app.set_low_latency_report(f32::NAN, 1e30, vec!["Vox: Limiter".into(); 10_000]);
    assert_eq!(app.low_latency_report.0, 0.0);
    assert!(app.low_latency_report.1 <= 10_000.0 && app.low_latency_report.2.len() <= 256);
    frame(&mut app, &mut song, &ctx, vec![]);
    // Alt+L from the keymap.
    assert_eq!(
        bl_edit::Keymap::default().action(bl_edit::Chord::alt("L")),
        Some(bl_edit::Action::LowLatency)
    );
}

#[test]
fn freezing_asks_the_shell_and_unfreezing_is_an_edit() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    app.saved.desktop = true;
    app.run(&mut song, "track.freeze \"Vox Lead\"", 0);
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    app.run(&mut song, "freeze \"Vox Lead\" on", 0);
    let vox = app
        .view
        .nodes
        .iter()
        .find(|n| n.name == "Vox Lead")
        .unwrap()
        .id
        .clone();
    let freeze = PrintAsk::Make(PrintJob::Freeze(vox.parse().unwrap()));
    assert_eq!(app.take_print_asks(), [freeze], "asked once");
    for bad in [
        "track.freeze Nobody",
        "track.freeze \"Vox Lead\" off",
        "track.unfreeze \"Vox Lead\"",
        "track.freeze \"Vox Lead\" maybe",
        "bounce.stop",
    ] {
        app.run(&mut song, bad, 0);
        assert!(app.answer.as_ref().unwrap().1, "{bad} is refused");
    }
    assert!(app.take_print_asks().is_empty());
    // As the shell would record it: frozen, then edited (out of date), then unfrozen.
    let mut p = bl_model::Project::load(&song.save().unwrap(), None).unwrap();
    p.set_frozen(vox.parse().unwrap(), Some(("frozen-a", 48_000)))
        .unwrap();
    song = Session::load(&p.save().unwrap()).unwrap();
    app = App::new(&song);
    app.run(&mut song, "fader.set \"Vox Lead\" -3", 0);
    let state = |app: &App| {
        app.view
            .nodes
            .iter()
            .find(|n| n.name == "Vox Lead")
            .unwrap()
            .frozen
    };
    assert_eq!(state(&app), 1);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.run(&mut song, "insert.add \"Vox Lead\" eq", 0);
    assert_eq!(state(&app), 2);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.run(&mut song, "track.freeze \"Vox Lead\" off", 0);
    assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
    assert_eq!(state(&app), 0);
    app.run(&mut song, "undo", 0);
    assert_eq!(state(&app), 2);
}

#[test]
fn draws_both_views_and_runs_commands() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    frame(&mut app, &mut song, &ctx, vec![]);
    app.tab = View::Mixer;
    frame(&mut app, &mut song, &ctx, vec![]);
    let i = app
        .view
        .nodes
        .iter()
        .position(|n| !is_stack(n))
        .expect("the demo has a track");
    let path = app.view.nodes[i].path.clone();
    app.run(&mut song, &format!("arm {} on", quote(&path)), 0);
    assert!(app.view.nodes[i].armed, "{:?}", app.answer);
    let stack = app
        .view
        .nodes
        .iter()
        .position(is_stack)
        .expect("the demo has a stack");
    app.run(
        &mut song,
        &format!("arm {} on", quote(&app.view.nodes[stack].path.clone())),
        0,
    );
    assert!(app.answer.as_ref().unwrap().1, "stacks cannot be armed");
    app.run(&mut song, "click always", 0);
    assert_eq!(app.view.click, "always");
    app.run(&mut song, "not a command", 0);
    assert!(
        app.answer.as_ref().unwrap().1,
        "refused commands are shown as refused"
    );
    frame(&mut app, &mut song, &ctx, vec![]);
}

#[test]
fn piano_roll_in_place_on_tall_tracks_and_in_its_window() {
    let mut song = Session::empty().unwrap();
    song.run("track.add instrument Keys", 0).unwrap();
    song.run("clip.new Keys 0 4s", 0).unwrap();
    for l in ["note.add Keys#1 C4 0 1", "note.add Keys#1 G4 1 1/2"] {
        song.run(l, 0).unwrap();
    }
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    let keys = app.view.nodes[0].id.clone();
    let clip = app.view.nodes[0].clips[0].id.clone();
    app.edit.heights.insert(keys.clone(), 240.0);
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(&mut app, &mut song, &ctx, vec![]);
    // The roll window needs a selected MIDI clip; without one it says so.
    app.run(&mut song, "roll", 0);
    assert!(app.roll_open);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.edit.selected_clip = Some(clip);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.run(&mut song, "roll off", 0);
    assert!(!app.roll_open);
    app.run(&mut song, "step.input", 0);
    assert!(app.live.stepping(), "{:?}", app.answer);
    app.run(&mut song, "step.input --length 1/8", 0);
    assert_eq!(app.answer.as_ref().unwrap().0, "Step length 1/32");
    app.run(&mut song, "step.input off", 0);
    assert!(!app.live.stepping());
}

#[test]
fn hostile_track_names_quote_safely() {
    assert_eq!(quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    let mut song = Session::empty().unwrap();
    let mut app = App::new(&song);
    app.run(&mut song, r#"track.add audio "we\"ird \\ name""#, 0);
    let p = app.view.nodes[0].path.clone();
    app.run(&mut song, &format!("mute {} on", quote(&p)), 0);
    assert!(app.view.nodes[0].mute, "{:?}", app.answer);
}

#[test]
fn the_theme_reads_every_token() {
    let t = Theme::from_tokens();
    assert_eq!(t.accent, Color32::from_rgb(0xE8, 0x79, 0xF9));
    assert_eq!(t.cap, [36.0, 22.0]);
    assert_eq!(t.sizes.len(), 7);
    assert!(t.tracks.len() >= 6);
}

/// A frame of any size, and every word in it with its place, the topmost last.
pub(super) fn words_at(
    app: &mut App,
    song: &mut dyn bl_web::Song,
    ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().into(), t.visual_bounding_rect())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    out.textures_delta.clear();
    let mut all = Vec::new();
    out.shapes.iter().for_each(|c| texts(&c.shape, &mut all));
    all
}

/// Tap the topmost `says` in a window as narrow as a phone, where the rest of
/// the bar is under "More", and let what it opens settle.
pub(super) fn tap_narrow(
    app: &mut App,
    song: &mut dyn bl_web::Song,
    ctx: &egui::Context,
    says: &str,
) {
    let size = vec2(420.0, 800.0);
    (0..3).for_each(|_| drop(words_at(app, song, ctx, size, vec![])));
    let all = words_at(app, song, ctx, size, vec![]);
    let at = all.iter().rfind(|t| t.0 == says).map(|t| t.1);
    let at = at.unwrap_or_else(|| {
        let names: Vec<&String> = all.iter().map(|t| &t.0).collect();
        panic!("no {says:?}: {names:?}")
    });
    assert!(
        at.left() >= 0.0 && at.right() <= size.x && at.bottom() <= size.y,
        "{says:?} is out of the window, at {at:?}"
    );
    let at = at.center();
    for e in [
        egui::Event::PointerMoved(at),
        press(at, true),
        press(at, false),
    ] {
        words_at(app, song, ctx, size, vec![e]);
    }
    (0..3).for_each(|_| drop(words_at(app, song, ctx, size, vec![])));
}

pub(super) fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

pub(super) fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

pub(super) fn clip_now(app: &App, id: &str) -> Option<bl_web::ClipView> {
    app.view
        .nodes
        .iter()
        .flat_map(|n| n.clips.iter())
        .find(|c| c.id == id)
        .cloned()
}

/// Drag from `from` to `to` over several frames, as a hand would.
pub(super) fn drag(
    app: &mut App,
    song: &mut Session,
    ctx: &egui::Context,
    from: egui::Pos2,
    to: egui::Pos2,
) {
    frame(app, song, ctx, vec![egui::Event::PointerMoved(from)]);
    frame(app, song, ctx, vec![press(from, true)]);
    for k in 1..=4 {
        let p = from + (to - from) * (k as f32 / 4.0);
        frame(app, song, ctx, vec![egui::Event::PointerMoved(p)]);
    }
    frame(app, song, ctx, vec![press(to, false)]);
    frame(app, song, ctx, vec![]);
}

/// Where `text` was drawn in the last frame, if anywhere.
pub(super) fn drawn_at(
    app: &mut App,
    song: &mut dyn bl_web::Song,
    ctx: &egui::Context,
    text: &str,
) -> Option<egui::Rect> {
    all_drawn_at(app, song, ctx, text).first().copied()
}

/// Everywhere it was.
pub(super) fn all_drawn_at(
    app: &mut App,
    song: &mut dyn bl_web::Song,
    ctx: &egui::Context,
    text: &str,
) -> Vec<egui::Rect> {
    fn find(shape: &egui::Shape, text: &str, out: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                out.push(t.visual_bounding_rect());
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, text, out)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    out.textures_delta.clear();
    let mut at = Vec::new();
    out.shapes
        .iter()
        .for_each(|c| find(&c.shape, text, &mut at));
    at
}

#[test]
fn clicking_a_track_name_selects_the_track() {
    // UX fix 8: the name label used to take the click.
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    app.low_tracks(crate::heights::ROW);
    let ctx = egui::Context::default();
    for name in ["Gtr L", "Bass Synth", "Snare Top"] {
        let at = drawn_at(&mut app, &mut song, &ctx, name)
            .expect(name)
            .center();
        frame(
            &mut app,
            &mut song,
            &ctx,
            vec![egui::Event::PointerMoved(at)],
        );
        frame(&mut app, &mut song, &ctx, vec![press(at, true)]);
        frame(&mut app, &mut song, &ctx, vec![press(at, false)]);
        frame(&mut app, &mut song, &ctx, vec![]);
        let sel = app.edit.selected_track.clone();
        let picked = app
            .view
            .nodes
            .iter()
            .find(|n| Some(&n.id) == sel.as_ref())
            .map(|n| n.name.clone());
        assert_eq!(picked.as_deref(), Some(name));
    }
}

#[test]
fn the_selected_tracks_fader_moves_in_the_mixer_and_the_inspector() {
    // Both faders show the selected track; dragging one must not be
    // undone each frame by the other (they share the live level).
    for inspector in [false, true] {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.tab = View::Mixer;
        let n = app
            .view
            .nodes
            .iter()
            .find(|n| !is_stack(n))
            .unwrap()
            .clone();
        app.edit.selected_track = Some(n.id.clone());
        frame(&mut app, &mut song, &ctx, vec![]);
        frame(&mut app, &mut song, &ctx, vec![]);
        let rects: Vec<egui::Rect> = app
            .fader_hits
            .iter()
            .filter(|h| h.0 == n.id)
            .map(|h| h.1)
            .collect();
        assert_eq!(
            rects.len(),
            2,
            "mixer and inspector both show it: {:?}",
            app.fader_hits
        );
        // The inspector is drawn first (it's on the left).
        let r = if inspector { rects[0] } else { rects[1] };
        let cap = egui::pos2(
            r.right() - 8.0,
            r.bottom() - 8.0 - (r.height() - 16.0) * crate::taper::db_to_pos(n.fader_db) as f32,
        );
        drag(&mut app, &mut song, &ctx, cap, cap - vec2(0.0, 80.0));
        let after = app
            .view
            .nodes
            .iter()
            .find(|x| x.id == n.id)
            .unwrap()
            .fader_db;
        assert!(
            after > n.fader_db + 3.0,
            "dragging the {} fader up 80 px raised it ({} -> {after} dB)",
            if inspector { "inspector" } else { "mixer" },
            n.fader_db
        );
    }
}

#[test]
fn the_master_strip_sets_the_master_fader() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    app.tab = View::Mixer;
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(&mut app, &mut song, &ctx, vec![]);
    let r = app
        .fader_hits
        .iter()
        .find(|h| h.0 == MASTER)
        .expect("the master strip has a fader")
        .1;
    let cap = egui::pos2(
        r.right() - 8.0,
        r.bottom() - 8.0 - (r.height() - 16.0) * crate::taper::db_to_pos(0.0) as f32,
    );
    drag(&mut app, &mut song, &ctx, cap, cap + vec2(0.0, 60.0));
    assert!(
        app.view.master_fader_db < -3.0,
        "dragged down: {}",
        app.view.master_fader_db
    );
}

/// M6 UX 11: power, S, M and R in one row were wider than a strip.
#[test]
fn every_strips_switches_fit_inside_it() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    app.tab = View::Mixer;
    let ctx = egui::Context::default();
    let mut at: Vec<(String, Rect)> = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600.0, 900.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
        out.textures_delta.clear();
        at.clear();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = Rect::from_min_size(t.pos, t.galley.size());
                at.push((t.galley.text().to_owned(), r));
            }
        }
    }
    let of = |letter: &str| -> Vec<Rect> {
        let found = at.iter().filter(|(s, _)| s == letter);
        found.map(|(_, r)| *r).collect()
    };
    let (solo, arm) = (of("S"), of("R"));
    assert!(
        solo.len() > 3 && arm.len() > 3,
        "{} {}",
        solo.len(),
        arm.len()
    );
    // The strips' own width, inside the frame.
    let inside = 86.0;
    for r in arm {
        let s = solo
            .iter()
            .filter(|s| (s.center().y - r.center().y).abs() < 1.0)
            .filter(|s| s.center().x < r.center().x)
            .map(|s| s.center().x)
            .fold(f32::MIN, f32::max);
        // Each switch is 22 across.
        assert!(r.center().x - s + 22.0 <= inside, "S at {s}, R at {r:?}");
    }
}

#[test]
fn the_mixer_survives_many_strips_and_any_window() {
    let mut song = Session::empty().unwrap();
    let mut app = App::new(&song);
    for i in 0..300 {
        app.run(&mut song, &format!("track.add audio T{i}"), 0);
    }
    app.tab = View::Mixer;
    let ctx = egui::Context::default();
    for (w, h) in [
        (1280.0, 800.0),
        (320.0, 200.0),
        (4000.0, 2400.0),
        (1.0, 1.0),
    ] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
        out.textures_delta.clear();
    }
    // Folding every section and resetting meters is just state.
    app.mix_sections = MixSections {
        io: false,
        inserts: false,
        sends: false,
        slots: 5,
        instrument: false,
        sends_tall: 0.0,
    };
    frame(&mut app, &mut song, &ctx, vec![]);
}

#[test]
fn dragging_clips_moves_and_trims_them() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    // The whole width for the edit window, and short rows, so clips are big enough to grab.
    app.panes = Panes {
        left: false,
        right: false,
        command: true,
    };
    app.low_tracks(44.0);
    frame(&mut app, &mut song, &ctx, vec![]);
    frame(&mut app, &mut song, &ctx, vec![]);
    let hit = app
        .edit
        .hits
        .iter()
        .find(|h| {
            h.rect.width() > 80.0 && h.rect.height() > 30.0 && app.edit.lanes.contains_rect(h.rect)
        })
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no grabbable clip; lanes {:?}, hits {:?}",
                app.edit.lanes,
                app.edit.hits.iter().map(|h| h.rect).collect::<Vec<_>>()
            )
        });
    let spp = app.edit.timeline.samples_per_px;
    // Bottom half, away from the edges: move.
    let from = egui::pos2(hit.rect.center().x, hit.rect.bottom() - 6.0);
    drag(&mut app, &mut song, &ctx, from, from + vec2(40.0, 0.0));
    let moved = clip_now(&app, &hit.clip.id).expect("still there");
    let expected = hit.clip.start as f64 + 40.0 * spp;
    assert!(
        (moved.start as f64 - expected).abs() <= 2.0 * spp,
        "moved to {} not about {expected} ({:?})",
        moved.start,
        app.answer
    );
    assert_eq!(moved.length, hit.clip.length, "a move keeps the length");

    // Right edge, lower part: trim the end back.
    frame(&mut app, &mut song, &ctx, vec![]);
    let hit = app
        .edit
        .hits
        .iter()
        .find(|h| h.clip.id == moved.id)
        .cloned()
        .unwrap();
    let edge = egui::pos2(hit.rect.right() - 2.0, hit.rect.bottom() - 6.0);
    drag(&mut app, &mut song, &ctx, edge, edge - vec2(30.0, 0.0));
    let trimmed = clip_now(&app, &hit.clip.id).unwrap();
    assert_eq!(
        trimmed.start, moved.start,
        "trimming the end keeps the start"
    );
    assert!(trimmed.length < moved.length, "{:?}", app.answer);
    // One undo per gesture.
    app.run(&mut song, "undo", 0);
    assert_eq!(clip_now(&app, &hit.clip.id).unwrap().length, moved.length);
}

/// A clip wide enough to grab, in full view, on a track of `kind`.
fn grabbable(app: &App, kind: &str) -> crate::edit::ClipHit {
    app.edit
        .hits
        .iter()
        .find(|h| {
            h.rect.width() > 100.0
                && h.rect.right() + 200.0 < app.edit.lanes.right()
                && app.edit.lanes.contains_rect(h.rect)
                && app
                    .view
                    .nodes
                    .iter()
                    .any(|n| n.id == h.track && n.kind == kind)
        })
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no {kind} clip to grab; lanes {:?}, scroll {}, clips {:?}",
                app.edit.lanes,
                app.edit.scroll_y,
                app.edit.hits.iter().map(|h| h.rect).collect::<Vec<_>>()
            )
        })
}

/// The edit window at `row` high, zoomed out so there's room to drag.
pub(super) fn edit_window(row: f32) -> (Session, App, egui::Context) {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    app.panes = Panes {
        left: false,
        right: false,
        command: true,
    };
    app.low_tracks(row);
    for _ in 0..2 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    app.edit.timeline.samples_per_px *= 1.6;
    frame(&mut app, &mut song, &ctx, vec![]);
    (song, app, ctx)
}

#[test]
fn dragging_the_top_right_corner_loops_a_clip_even_on_the_shortest_track() {
    for row in [crate::edit::ROW_MIN, 44.0] {
        let (mut song, mut app, ctx) = edit_window(row);
        let hit = grabbable(&app, "audio_track");
        let spp = app.edit.timeline.samples_per_px;
        // The very corner, where a fade used to be. Nearly one more
        // time round: it lands on the whole repeat.
        let corner = hit.rect.right_top() + vec2(-2.0, 2.0);
        let by = hit.clip.length as f64 / spp - 5.0;
        drag(
            &mut app,
            &mut song,
            &ctx,
            corner,
            corner + vec2(by as f32, 0.0),
        );
        let now = clip_now(&app, &hit.clip.id).unwrap();
        assert_eq!(
            (now.length, now.repeat_length),
            (hit.clip.length * 2, hit.clip.length),
            "row {row}: {:?}",
            app.answer
        );
        assert_eq!(
            (now.fade_out, now.start),
            (hit.clip.fade_out, hit.clip.start)
        );
        // Its times and notches are drawn, and back again plays it once.
        frame(&mut app, &mut song, &ctx, vec![]);
        let r = app
            .edit
            .hits
            .iter()
            .find(|h| h.clip.id == now.id)
            .unwrap()
            .rect;
        let corner = r.right_top() + vec2(-2.0, 2.0);
        drag(
            &mut app,
            &mut song,
            &ctx,
            corner,
            corner - vec2(by as f32 + 60.0, 0.0),
        );
        let back = clip_now(&app, &hit.clip.id).unwrap();
        assert_eq!((back.length, back.repeat_length), (hit.clip.length, 0));
        // One undo per drag.
        app.run(&mut song, "undo", 0);
        assert_eq!(clip_now(&app, &hit.clip.id).unwrap().length, now.length);
    }
}

#[test]
fn every_tool_on_a_clips_edge_can_be_grabbed_and_names_itself() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    let hit = grabbable(&app, "audio_track");
    let r = hit.rect;
    let fades = bl_edit::zones::ClipBox {
        x: r.left(),
        y: r.top(),
        w: r.width(),
        h: r.height(),
    };
    let spp = app.edit.timeline.samples_per_px;
    let px = |s: i64| (s as f64 / spp) as f32;
    let [_, out] = fades
        .fade_handles((px(hit.clip.fade_in), px(hit.clip.fade_out)))
        .unwrap();
    let fade = egui::pos2(out.x + out.w / 2.0, out.y + out.h / 2.0);
    for (at, name) in [
        (r.right_top() + vec2(-3.0, 3.0), "Loop"),
        (r.right_bottom() + vec2(-3.0, -3.0), "Trim"),
        (r.left_top() + vec2(3.0, 3.0), "Trim"),
        (fade, "Fade out"),
    ] {
        frame(
            &mut app,
            &mut song,
            &ctx,
            vec![egui::Event::PointerMoved(at)],
        );
        assert!(
            drawn_at_pointer(&mut app, &mut song, &ctx, name),
            "{name} at {at:?}"
        );
    }
    // Dragging the fade handle in 40 px makes the fade 40 px longer.
    drag(&mut app, &mut song, &ctx, fade, fade - vec2(40.0, 0.0));
    let now = clip_now(&app, &hit.clip.id).unwrap();
    assert_eq!((now.length, now.repeat_length), (hit.clip.length, 0));
    let grew = (now.fade_out - hit.clip.fade_out) as f64 / spp;
    assert!((grew - 40.0).abs() < 2.0, "{grew} px: {:?}", app.answer);
}

/// A frame with Alt/Option held; whether `text` was drawn in it.
fn with_alt(
    app: &mut App,
    song: &mut Session,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    text: &str,
) -> bool {
    fn says(shape: &egui::Shape, text: &str) -> bool {
        match shape {
            egui::Shape::Text(t) => t.galley.text() == text,
            egui::Shape::Vec(v) => v.iter().any(|s| says(s, text)),
            _ => false,
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(1280.0, 800.0),
        )),
        events: [
            vec![egui::Event::ModifiersChanged(egui::Modifiers::ALT)],
            events,
        ]
        .concat(),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
    out.textures_delta.clear();
    out.shapes.iter().any(|c| says(&c.shape, text))
}

#[test]
fn alt_on_a_clips_edge_stretches_it_and_shows_by_how_much() {
    for start in [false, true] {
        let (mut song, mut app, ctx) = edit_window(44.0);
        app.edit.mode = bl_edit::EditMode::Slip;
        let hit = grabbable(&app, "audio_track");
        let r = hit.rect;
        let (edge, way) = if start {
            (r.left_bottom() + vec2(3.0, -3.0), 1.0)
        } else {
            (r.right_bottom() + vec2(-3.0, -3.0), -1.0)
        };
        // A quarter shorter.
        let to = edge + vec2(way * r.width() / 4.0, 0.0);
        let moved = |p| vec![egui::Event::PointerMoved(p)];
        with_alt(&mut app, &mut song, &ctx, moved(edge), "");
        assert!(with_alt(&mut app, &mut song, &ctx, vec![], "Stretch"));
        with_alt(&mut app, &mut song, &ctx, vec![press(edge, true)], "");
        with_alt(
            &mut app,
            &mut song,
            &ctx,
            moved(edge + (to - edge) / 2.0),
            "",
        );
        with_alt(&mut app, &mut song, &ctx, moved(to), "");
        assert!(
            with_alt(&mut app, &mut song, &ctx, vec![], "0.75× as long"),
            "the ratio is shown while it's pulled"
        );
        with_alt(&mut app, &mut song, &ctx, vec![press(to, false)], "");
        let now = clip_now(&app, &hit.clip.id).unwrap();
        let k = now.length as f64 / hit.clip.length as f64;
        assert!((k - 0.75).abs() < 0.01, "{k}: {:?}", app.answer);
        assert!((now.speed * k - hit.clip.speed).abs() < 0.01);
        if start {
            assert!((now.end() - hit.clip.end()).abs() <= 1);
        } else {
            assert_eq!(now.start, hit.clip.start);
        }
        // Past what a clip can do, it stops there and says nothing's wrong.
        app.run(&mut song, &format!("clip.stretch {} off", now.id), 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        let r = grabbable(&app, "audio_track").rect;
        let edge = if start {
            r.left_bottom() + vec2(3.0, -3.0)
        } else {
            r.right_bottom() + vec2(-3.0, -3.0)
        };
        let far = edge + vec2(way * (r.width() - 8.0), 0.0);
        with_alt(&mut app, &mut song, &ctx, moved(edge), "");
        with_alt(&mut app, &mut song, &ctx, vec![press(edge, true)], "");
        with_alt(&mut app, &mut song, &ctx, moved(far), "");
        with_alt(&mut app, &mut song, &ctx, vec![press(far, false)], "");
        let now = clip_now(&app, &hit.clip.id).unwrap();
        assert!(!app.answer.as_ref().unwrap().1, "{:?}", app.answer);
        assert!(
            now.speed > 3.9 && now.speed <= 4.0,
            "{start}: {} {:?}",
            now.speed,
            app.answer
        );
        // One undo per drag.
        app.run(&mut song, "undo", 0);
        assert_eq!(clip_now(&app, &hit.clip.id).unwrap().speed, 1.0);
    }
}

#[test]
fn alt_on_a_midi_clips_edge_trims_it() {
    let (mut song, mut app, ctx) = edit_window(44.0);
    app.run(&mut song, "track.add instrument Keys", 0);
    app.run(&mut song, "clip.new Keys 1s 8s", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    app.edit.scroll_y = 1e9;
    let over = vec![egui::Event::PointerMoved(app.edit.lanes.center())];
    frame(&mut app, &mut song, &ctx, over);
    frame(&mut app, &mut song, &ctx, vec![]);
    let hit = grabbable(&app, "instrument_track");
    let at = hit.rect.right_bottom() + vec2(-3.0, -3.0);
    with_alt(
        &mut app,
        &mut song,
        &ctx,
        vec![egui::Event::PointerMoved(at)],
        "",
    );
    assert!(with_alt(&mut app, &mut song, &ctx, vec![], "Trim"));
}

/// `text` is drawn with the pointer left where it is.
fn drawn_at_pointer(app: &mut App, song: &mut Session, ctx: &egui::Context, text: &str) -> bool {
    drawn_at(app, song, ctx, text).is_some()
}

#[test]
fn a_midi_clip_with_an_open_roll_loops_from_its_corner_and_moves_by_its_top() {
    let (mut song, mut app, ctx) = edit_window(150.0);
    for line in [
        "track.add instrument Keys",
        "clip.new Keys 1s 8s",
        "note.add Keys#1 A4 1 1",
    ] {
        app.run(&mut song, line, 0);
    }
    // Bring it into view: the last track. The view settles its scroll
    // with the pointer over it.
    frame(&mut app, &mut song, &ctx, vec![]);
    let over = vec![egui::Event::PointerMoved(app.edit.lanes.center())];
    app.edit.scroll_y = 1e9;
    frame(&mut app, &mut song, &ctx, over);
    for _ in 0..2 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    let hit = grabbable(&app, "instrument_track");
    assert!(hit.rolled);
    let corner = hit.rect.right_top() + vec2(-3.0, 30.0);
    drag(&mut app, &mut song, &ctx, corner, corner + vec2(90.0, 0.0));
    let now = clip_now(&app, &hit.clip.id).unwrap();
    assert!(now.repeat_length > 0, "{:?}", app.answer);
    assert_eq!(now.notes, hit.clip.notes, "the notes are untouched");
    let top = egui::pos2(hit.rect.center().x, hit.rect.top() + 6.0);
    drag(&mut app, &mut song, &ctx, top, top + vec2(30.0, 0.0));
    let moved = clip_now(&app, &hit.clip.id).unwrap();
    assert!(moved.start > now.start, "{:?}", app.answer);
    assert_eq!(moved.length, now.length);
}

#[test]
fn keys_edit_the_selected_clip() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    frame(&mut app, &mut song, &ctx, vec![]);
    let c = app
        .view
        .nodes
        .iter()
        .flat_map(|n| n.clips.iter())
        .next()
        .cloned()
        .unwrap();
    let count = |app: &App| app.view.nodes.iter().map(|n| n.clips.len()).sum::<usize>();
    let before = count(&app);
    app.edit.selected_clip = Some(c.id.clone());
    app.edit.cursor = c.start + c.length / 2;
    frame(&mut app, &mut song, &ctx, vec![key(egui::Key::X)]);
    assert_eq!(
        count(&app),
        before + 1,
        "X splits at the cursor: {:?}",
        app.answer
    );
    // Single-key mode off: letters do nothing.
    app.edit.keymap.single_key = false;
    frame(&mut app, &mut song, &ctx, vec![key(egui::Key::X)]);
    assert_eq!(count(&app), before + 1);
    app.edit.keymap.single_key = true;
    // T cycles the tool, E the mode; ? opens the keys.
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![
            key(egui::Key::T),
            key(egui::Key::E),
            key(egui::Key::Questionmark),
        ],
    );
    assert_eq!(app.edit.tool, bl_edit::Tool::Trim);
    assert_eq!(app.edit.mode, bl_edit::EditMode::Grid);
    assert!(app.edit.cheat_sheet);
    frame(&mut app, &mut song, &ctx, vec![]);
    // Q nudges right by the grid.
    app.edit.selected_clip = Some(c.id.clone());
    let was = clip_now(&app, &c.id).unwrap().start;
    frame(&mut app, &mut song, &ctx, vec![key(egui::Key::Q)]);
    assert!(
        clip_now(&app, &c.id).unwrap().start > was,
        "{:?}",
        app.answer
    );
    // Space: playback lives in the desktop app; says so, changes nothing.
    let snap = app.view.nodes.clone();
    frame(&mut app, &mut song, &ctx, vec![key(egui::Key::Space)]);
    assert_eq!(app.view.nodes.len(), snap.len());
}

#[test]
fn panes_fold_and_preferences_survive_damage() {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    app.panes = Panes {
        left: false,
        right: false,
        command: false,
    };
    app.low_tracks(120.0);
    app.edit.keymap.preset = bl_edit::Preset::ArrangerFirst;
    frame(&mut app, &mut song, &ctx, vec![]);
    let saved = app.prefs();
    let mut other = App::new(&Session::demo().unwrap());
    other.apply_prefs(&saved);
    assert_eq!(other.panes, app.panes);
    assert_eq!(other.edit.row_height, 120.0);
    assert_eq!(other.edit.keymap.preset, bl_edit::Preset::ArrangerFirst);
    // Folded stacks: Drums folded hides its five tracks' clips from the edit window.
    let drums = app.view.nodes[0].id.clone();
    app.panes = Panes::default();
    frame(&mut app, &mut song, &ctx, vec![]);
    let open = app.edit.hits.len();
    app.edit.folded.insert(drums.clone());
    frame(&mut app, &mut song, &ctx, vec![]);
    // Their clips show on the stack's own lane (§2p), each once.
    let mut ids: Vec<&str> = app.edit.hits.iter().map(|h| h.clip.id.as_str()).collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "a folded stack's clip is hit once");
    assert!(open > 0 && n > 0);
    let all: usize = app.view.nodes.iter().map(|n| n.clips.len()).sum();
    assert!(n <= all, "{n} of {all}");
    let mut again = App::new(&Session::demo().unwrap());
    again.apply_prefs(&app.prefs());
    assert!(again.edit.folded.contains(&drums));
    again.apply_prefs("folded=,,\u{0},");
    assert!(again.edit.folded.iter().all(|id| !id.is_empty()));
    other.apply_prefs("row_height=NaN\nrow_height=1e30\nleft=maybe\nkeys=nope\n=\n\u{0}\ngrid=1/7");
    assert_eq!(other.edit.height_of("any"), crate::edit::ROW_MAX);
    assert!(!other.panes.left);
    frame(&mut other, &mut song, &ctx, vec![]);
}

/// An app with a shell that can play sounds, after its first frames.
fn browsing() -> (Session, App, egui::Context) {
    let mut song = Session::demo().unwrap();
    let mut app = App::new(&song);
    app.browser.audible = true;
    let ctx = egui::Context::default();
    app.run(&mut song, "song.key C minor", 0);
    app.run(&mut song, "song.tempo 120", 0);
    for _ in 0..3 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    app.browser.take_asks();
    app.dirty = false;
    (song, app, ctx)
}

pub(super) fn click(
    app: &mut App,
    song: &mut dyn bl_web::Song,
    ctx: &egui::Context,
    at: egui::Pos2,
) {
    frame(app, song, ctx, vec![egui::Event::PointerMoved(at)]);
    frame(app, song, ctx, vec![press(at, true)]);
    frame(app, song, ctx, vec![press(at, false)]);
    frame(app, song, ctx, vec![]);
}

use crate::browser::{PreviewAsk, PreviewRequest, PreviewStatus};

#[test]
fn clicking_a_sound_plays_it_in_the_songs_key_and_tempo_and_follows_changes() {
    let (mut song, mut app, ctx) = browsing();
    // 128 BPM, F# minor.
    let row = drawn_at(&mut app, &mut song, &ctx, "Glass Bells_128_F#m").expect("it's listed");
    click(&mut app, &mut song, &ctx, row.center());
    let playing = |app: &mut App| match app.browser.take_asks().pop() {
        Some(PreviewAsk::Play(PreviewRequest { stretch, once, .. })) => {
            assert!(!once);
            Some((stretch.speed, stretch.transpose))
        }
        _ => None,
    };
    assert_eq!(playing(&mut app), Some((0.9375, 6)));
    assert!(!app.dirty, "hearing a sound doesn't change the song");
    frame(&mut app, &mut song, &ctx, vec![]);
    assert_eq!(playing(&mut app), None, "asked once");
    app.run(&mut song, "song.tempo 110", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert_eq!(playing(&mut app), Some((0.859375, 6)));
    app.run(&mut song, "song.key D minor", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert_eq!(playing(&mut app), Some((0.859375, -4)));
    app.run(&mut song, "loop.follow tempo off", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert_eq!(playing(&mut app), Some((1.0, -4)));
    // The next one down with the arrow keys; Escape stops.
    frame(&mut app, &mut song, &ctx, vec![key(egui::Key::ArrowUp)]);
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(app.browser.previewing().unwrap().contains("Fuzz Bass"));
    app.browser.take_asks();
    frame(&mut app, &mut song, &ctx, vec![key(egui::Key::Escape)]);
    assert_eq!(app.browser.take_asks(), vec![PreviewAsk::Stop]);
    assert_eq!(app.browser.previewing(), None);
}

#[test]
fn a_one_shot_plays_once_and_the_bar_forgets_it() {
    let (mut song, mut app, ctx) = browsing();
    let path = "Demo sounds (names only)/Drums/Hits/Clap Room.wav";
    app.run(&mut song, &format!("loop.play {}", quote(path)), 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let asks = app.browser.take_asks();
    assert!(matches!(&asks[..], [PreviewAsk::Play(r)] if r.once && r.stretch.is_none()));
    app.browser.set_status(PreviewStatus {
        path: path.into(),
        ..Default::default()
    });
    for t in 1..80 {
        let input = egui::RawInput {
            time: Some(10.0 + f64::from(t) * 0.02),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
        out.textures_delta.clear();
    }
    assert_eq!(app.browser.previewing(), None);
    assert!(app.browser.take_asks().is_empty(), "nothing to stop");
    // A file the library doesn't have goes by its name.
    app.run(&mut song, "loop.play \"/x/Groove_60_Gm.wav\"", 0);
    frame(&mut app, &mut song, &ctx, vec![]);
    let asks = app.browser.take_asks();
    assert!(
        matches!(&asks[..], [PreviewAsk::Play(r)] if r.stretch.transpose == 5),
        "{asks:?}"
    );
    // No audio here: it says so rather than doing nothing.
    app.browser.audible = false;
    app.run(&mut song, "loop.play x.wav", 0);
    assert!(app.answer.as_ref().unwrap().1);
}

#[test]
fn dragging_a_sound_to_a_track_imports_what_was_heard_on_the_grid() {
    let (mut song, mut app, ctx) = browsing();
    let row = drawn_at(&mut app, &mut song, &ctx, "Glass Bells_128_F#m").unwrap();
    let audio = |app: &App, kind: &str| {
        app.edit.rows.iter().find_map(|(id, r)| {
            let n = app.view.nodes.iter().find(|n| n.id == *id)?;
            (n.kind == kind).then(|| (n.path.clone(), r.center().y))
        })
    };
    let (_, y) = audio(&app, "audio_track").unwrap();
    let x = app.edit.lanes.left() + 203.0;
    // The page can't keep audio, so the import is refused, by name, and
    // the song stays as it was.
    let before = song.view();
    drag(&mut app, &mut song, &ctx, row.center(), egui::pos2(x, y));
    let (said, bad) = app.answer.clone().unwrap();
    assert!(bad && said.contains("project folder"), "{said}");
    assert_eq!(song.view().nodes.len(), before.nodes.len());
    let snapped = app.edit.drop_at(&app.view, x, false);
    let beat = i64::from(app.view.sample_rate) / 2;
    assert_eq!(snapped % beat, 0);
    assert_ne!(app.edit.drop_at(&app.view, x, true) % beat, 0);
    // Dropped somewhere that isn't a track: nothing happens.
    app.answer = None;
    drag(
        &mut app,
        &mut song,
        &ctx,
        row.center(),
        egui::pos2(60.0, 300.0),
    );
    assert_eq!(app.answer, None);
}

#[test]
fn a_narrow_window_shows_the_side_pane_opened_last() {
    let song = Session::demo().unwrap();
    let mut app = App::new(&song);
    assert_eq!(app.sides(1280.0), (true, true));
    assert_eq!(app.sides(1000.0), (true, false));
    app.right_last = true;
    assert_eq!(app.sides(1000.0), (false, true));
    app.panes.right = false;
    assert_eq!(app.sides(1000.0), (true, false));
    assert_eq!(app.sides(600.0), (false, false));
}

#[test]
fn searching_filters_and_stars_narrow_the_list() {
    let (mut song, mut app, ctx) = browsing();
    let at = drawn_at(&mut app, &mut song, &ctx, "Search sounds").unwrap();
    click(&mut app, &mut song, &ctx, at.center());
    frame(
        &mut app,
        &mut song,
        &ctx,
        vec![egui::Event::Text("kick".into())],
    );
    for _ in 0..2 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    assert!(drawn_at(&mut app, &mut song, &ctx, "2 sounds").is_some());
    assert!(drawn_at(&mut app, &mut song, &ctx, "Kick Deep").is_some());
    assert!(drawn_at(&mut app, &mut song, &ctx, "Glass Bells_128_F#m").is_none());
    // Starring isn't a change to the song.
    app.run(
        &mut song,
        "library.favourite \"Demo sounds (names only)/Drums/Hits/Kick Deep.wav\"",
        0,
    );
    assert!(!app.dirty);
    let at = drawn_at(&mut app, &mut song, &ctx, "★ Favourites").unwrap();
    click(&mut app, &mut song, &ctx, at.center());
    frame(&mut app, &mut song, &ctx, vec![]);
    assert!(drawn_at(&mut app, &mut song, &ctx, "1 sound").is_some());
}

/// In the inspector always, and in a track's header once it's armed or off.
#[test]
fn a_track_has_its_monitor_switch_where_there_is_room_for_it() {
    let mut song = Session::empty().unwrap();
    let mut app = App::new(&song);
    app.run(&mut song, "track.add audio Vox", 0);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&mut app, &mut song, &ctx, vec![]);
    }
    let in_header = |app: &mut App, song: &mut Session, s: &str| {
        let all = all_drawn_at(app, song, &ctx, s);
        let first = all.into_iter().find(|r| r.left() > LEFT);
        first.expect(s).center()
    };
    let label = drawn_at(&mut app, &mut song, &ctx, "MONITOR").expect("named");
    assert!(label.right() < LEFT, "inside the pane");
    let beside = label.left_center() - vec2(16.0, 0.0);
    click(&mut app, &mut song, &ctx, beside);
    assert!(!app.view.nodes[0].monitor, "beside its name");
    app.run(&mut song, "monitor Vox on", 0);
    // At the end of the name's line, whatever the track's height.
    let place = |app: &mut App, song: &mut Session| {
        let name = in_header(app, song, "Vox");
        let row = app.edit.rows[0].1;
        let l = app.edit.heads.layout(row.height());
        let folded = if l.folded.is_empty() { 0.0 } else { 32.0 };
        let end = row.left() + crate::header::LEFT + l.columns[0].width - folded;
        egui::pos2(end - 11.0, name.y)
    };
    for height in [40.0, 56.0, 100.0] {
        app.low_tracks(height);
        app.run(&mut song, "monitor Vox on", 0);
        app.run(&mut song, "arm Vox on", 0);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert!(app.view.nodes[0].armed);
        let at = place(&mut app, &mut song);
        click(&mut app, &mut song, &ctx, at);
        assert!(!app.view.nodes[0].monitor, "{height}");
    }
    let place = place(&mut app, &mut song);
    // Off, it stays in sight whether it's armed or not.
    app.run(&mut song, "arm Vox off", 0);
    click(&mut app, &mut song, &ctx, place);
    assert!(app.view.nodes[0].monitor);
    click(&mut app, &mut song, &ctx, place);
    assert!(
        app.view.nodes[0].monitor,
        "gone while there's nothing to say"
    );
}
