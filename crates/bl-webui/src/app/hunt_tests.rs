//! The hunt: things nobody thought of, looked for by chance and by count.
//!
//! **Any hand** runs any command there is (made from its own usage line, so a
//! new one is tried the day it's added), any key and menu item, and clicks,
//! drags, scrolls and types anywhere, in a window of any size. After every
//! step nothing may have crashed, and what's shown must be the song.
//! `BL_SEED=<it> BL_HANDS=1 BL_TELL=1` plays one again and says each step.
//!
//! **Leaks** are counted to the byte: what's opened and closed, or done and
//! undone, over and over, may not leave anything behind. In release only: in
//! debug egui keeps the name of every id it saw.

use super::*;
use crate::held::held;
use bl_web::Session;
use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Vec2};

struct Any(u64);

impl Any {
    fn up_to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }
    fn of<'a, T: ?Sized>(&mut self, all: &[&'a T]) -> &'a T {
        all[self.up_to(all.len())]
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.up_to(n) == 0
    }
}

fn from_environment(name: &str, usual: u64) -> u64 {
    let v = std::env::var(name).ok();
    v.and_then(|v| v.parse().ok()).unwrap_or(usual)
}

struct Hand {
    app: App,
    song: Session,
    ctx: egui::Context,
    size: Vec2,
    at: Pos2,
    /// Seconds: egui tells a click from a drag and a double click by them.
    time: f64,
    tell: bool,
}

impl Hand {
    fn new() -> Hand {
        let song = Session::demo().unwrap();
        let mut app = App::new(&song);
        app.saved.desktop = true;
        Hand {
            app,
            song,
            ctx: egui::Context::default(),
            size: vec2(1280.0, 800.0),
            at: pos2(1.0, 1.0),
            time: 0.0,
            tell: std::env::var_os("BL_TELL").is_some(),
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (app, song) = (&mut self.app, &mut self.song);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, 0, song));
        out.textures_delta.clear();
        // The shell takes these every frame.
        app.take_audio_requests();
        app.take_transport_requests();
        app.take_hear_asks();
        app.take_print_asks();
        app.take_plugin_windows();
        app.take_lost_asks();
        app.take_look_files();
        app.take_setting_asks();
        app.browser.take_asks();
        app.browser.take_choose_folder();
        app.saved.take_requests();
        app.midi.take_requests();
    }

    fn run(&mut self, line: &str) {
        self.app.run(&mut self.song, line, 0);
    }

    fn press(&self, down: bool, button: PointerButton, modifiers: Modifiers) -> Event {
        Event::PointerButton {
            pos: self.at,
            button,
            pressed: down,
            modifiers,
        }
    }

    fn somewhere(&self, a: &mut Any) -> Pos2 {
        let (w, h) = (self.size.x as usize, self.size.y as usize);
        pos2(a.up_to(w + 1) as f32, a.up_to(h + 1) as f32)
    }

    /// Something a person could do. What it was, in words.
    fn step(&mut self, a: &mut Any) {
        let kind = a.up_to(22);
        self.app.answer = None;
        let modifiers = match a.up_to(6) {
            0 => Modifiers::COMMAND,
            1 => Modifiers::SHIFT,
            2 => Modifiers::ALT,
            _ => Modifiers::NONE,
        };
        let does = |h: &Hand, what: String| {
            if h.tell {
                println!("  {what}");
            }
        };
        match kind {
            0..=8 => {
                let line = any_line(a, &self.app);
                does(self, format!("run {line}"));
                self.run(&line);
                self.frame(vec![]);
            }
            9..=12 => {
                self.at = self.somewhere(a);
                let button = match a.one_in(4) {
                    true => PointerButton::Secondary,
                    false => PointerButton::Primary,
                };
                does(
                    self,
                    format!("{button:?} click at {:?} {modifiers:?}", self.at),
                );
                self.frame(vec![Event::PointerMoved(self.at)]);
                for _ in 0..1 + usize::from(a.one_in(4)) {
                    self.frame(vec![self.press(true, button, modifiers)]);
                    self.frame(vec![self.press(false, button, modifiers)]);
                }
            }
            13 | 14 => {
                self.at = self.somewhere(a);
                let to = self.somewhere(a);
                does(self, format!("drag {:?} to {to:?} {modifiers:?}", self.at));
                let button = PointerButton::Primary;
                self.frame(vec![Event::PointerMoved(self.at)]);
                self.frame(vec![self.press(true, button, modifiers)]);
                let from = self.at;
                for k in 1..=4 {
                    self.at = from + (to - from) * (k as f32 / 4.0);
                    self.frame(vec![Event::PointerMoved(self.at)]);
                }
                // The window loses the pointer now and then.
                match a.one_in(6) {
                    true => self.frame(vec![Event::PointerGone]),
                    false => self.frame(vec![self.press(false, button, modifiers)]),
                }
            }
            15 | 16 => {
                let k = egui::Key::ALL[a.up_to(egui::Key::ALL.len())];
                does(self, format!("key {k:?} {modifiers:?}"));
                for pressed in [true, false] {
                    self.frame(vec![Event::Key {
                        key: k,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }]);
                }
            }
            17 => {
                let text = a.of(&["7", "-", "Vox", "é😀", "\u{202e}x", "1e309", " ", "\""]);
                does(self, format!("type {text}"));
                self.frame(vec![Event::Text((*text).to_owned())]);
            }
            18 => {
                let delta = vec2(a.up_to(400) as f32 - 200.0, a.up_to(400) as f32 - 200.0);
                does(self, format!("scroll {delta:?} {modifiers:?}"));
                self.frame(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers,
                }]);
            }
            19 | 20 => {
                let items = menus::MENUS.iter().map(|(_, items)| items.len()).sum();
                let item = a.up_to(items);
                does(self, format!("menu item {item}"));
                self.app.choose_item(item);
                self.frame(vec![]);
            }
            _ => {
                let (w, h) = (
                    a.of(&[&1.0f32, &320.0, &420.0, &1280.0, &3840.0]),
                    a.up_to(1200),
                );
                self.size = vec2(*w, h as f32 + 1.0);
                does(self, format!("window {:?}", self.size));
                self.frame(vec![]);
            }
        }
        // What's typed may be unclear; a button never is.
        let said = self.app.answer.as_ref().map_or("", |a| &a.0);
        assert!(kind <= 8 || !said.contains("tracks are called"), "{said}");
    }

    /// Tracks inside and outside a stack that share a name, as in many songs.
    fn twins(&mut self) {
        let ids: Vec<String> = self.app.view.nodes.iter().map(|n| n.id.clone()).collect();
        for id in &ids {
            self.run(&format!("track.rename {id} Vox"));
        }
        assert!(self.app.view.nodes.iter().all(|n| n.name == "Vox"));
    }

    /// What's shown is the song, whatever was done.
    fn check(&self) {
        let now = self.song.view();
        let names = |v: &SongView| -> Vec<(String, usize)> {
            let nodes = v.nodes.iter();
            nodes.map(|n| (n.id.clone(), n.clips.len())).collect()
        };
        let (shown, is) = (names(&self.app.view), names(&now));
        let other: Vec<_> = shown.iter().filter(|n| !is.contains(n)).collect();
        // Looking at an earlier moment is meant to show another.
        assert!(
            shown == is || self.app.life.is_past(),
            "it shows another song, after {:?}: {other:?}",
            self.app.answer()
        );
        let e = &self.app.edit;
        assert!(e.scroll_y.is_finite() && e.row_height.is_finite());
        assert!(e.timeline.origin.is_finite() && e.timeline.samples_per_px > 0.0);
    }
}

/// A line for any command, from its usage: mostly what it asks for, now and
/// then nonsense.
fn any_line(a: &mut Any, app: &App) -> String {
    let all: Vec<_> = bl_commands::all_commands().collect();
    let c = all[a.up_to(all.len())];
    let mut line = c.name.to_owned();
    for word in words_of(c.usage).into_iter().skip(1) {
        let optional = word.starts_with('[');
        if optional && a.one_in(2) {
            continue;
        }
        for part in word.trim_matches(['[', ']']).split_whitespace() {
            line.push(' ');
            line += &match part.starts_with("--") {
                true => part.to_owned(),
                false => any_word(a, part, app),
            };
        }
    }
    line
}

/// A usage line's words; `[...]` and `<...>` count as one.
fn words_of(usage: &str) -> Vec<String> {
    let (mut out, mut word, mut deep) = (Vec::new(), String::new(), 0);
    for c in usage.chars() {
        deep += i32::from(matches!(c, '[' | '<')) - i32::from(matches!(c, ']' | '>'));
        if c == ' ' && deep == 0 {
            out.push(std::mem::take(&mut word));
        } else if c == ' ' && word.starts_with('<') {
            word.push('_');
        } else {
            word.push(c);
        }
    }
    out.push(word);
    out.retain(|w| !w.is_empty());
    out
}

fn any_word(a: &mut Any, asks: &str, app: &App) -> String {
    if a.one_in(25) {
        return a
            .of(&[
                "",
                "nan",
                "-1",
                "\"\"",
                "😀",
                "99999999999999999999",
                "#0",
                "all",
            ])
            .into();
    }
    let asks = asks.trim_matches(['<', '>', '.', '…', ',']).to_lowercase();
    let has = |w: &str| asks.contains(w);
    let nodes = &app.view.nodes;
    let node = |a: &mut Any| match nodes.is_empty() {
        true => "nobody".to_owned(),
        false => nodes[a.up_to(nodes.len())].id.clone(),
    };
    if has("clip") {
        let clips: Vec<_> = nodes.iter().flat_map(|n| &n.clips).collect();
        return match clips.is_empty() {
            true => "nothing#1".into(),
            false => clips[a.up_to(clips.len())].id.clone(),
        };
    }
    if has("track") || has("bus") || has("stack") {
        return if has("master") && a.one_in(4) {
            "master".into()
        } else {
            node(a)
        };
    }
    if has("|") && !has("<") {
        let ways: Vec<&str> = asks.split('|').map(str::trim).collect();
        return a.of(&ways).into();
    }
    if has("position") || has("place") || has("from") || has("to") {
        return a.of(&["0", "1s", "2.5s", "3.1", "96000", "1:02"]).into();
    }
    if has("length") || has("beat") || has("bars") {
        return a.of(&["1", "0.5", "2s", "4", "1/16"]).into();
    }
    if has("slot") || has("n") && asks.len() < 4 || has("number") {
        return a.of(&["1", "2", "3"]).into();
    }
    if has("plugin") || has("kind") || has("instrument") {
        return a
            .of(&["compressor", "gate", "eq", "synth", "reverb", "audio"])
            .into();
    }
    if has("db") || has("percent") || has("hz") || has("value") {
        return a.of(&["-6", "0", "12", "-144", "50", "440"]).into();
    }
    a.of(&["Vox", "1", "on", "Take 1", "C4", "120", "4/4", "x"])
        .into()
}

/// Says how to play it again when it falls.
struct Replay(u64);

impl Drop for Replay {
    fn drop(&mut self) {
        if std::thread::panicking() {
            println!("replay: BL_SEED={} BL_HANDS=1 BL_TELL=1", self.0);
        }
    }
}

fn hands(part: u64) {
    let many = from_environment("BL_HANDS", 12).div_ceil(3);
    let first = from_environment("BL_SEED", 1) + part * many;
    for seed in first..first + many {
        let _replay = Replay(seed);
        let mut a = Any(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut h = Hand::new();
        h.frame(vec![]);
        if a.one_in(2) {
            h.twins();
        }
        for _ in 0..150 {
            h.step(&mut a);
            h.check();
        }
    }
}

#[test]
fn any_hand_finds_a_window_that_holds() {
    hands(0);
}

#[test]
fn another_hand_finds_a_window_that_holds() {
    hands(1);
}

#[test]
fn a_third_hand_finds_a_window_that_holds() {
    hands(2);
}

/// What's left over after doing it over and over, in bytes for each time.
/// Warmed up first: caches may fill once.
fn left_over(warm: usize, times: usize, mut f: impl FnMut()) -> i64 {
    (0..warm).for_each(|_| f());
    let before = held();
    (0..times).for_each(|_| f());
    (held() - before) / times as i64
}

#[test]
#[cfg_attr(debug_assertions, ignore = "counts bytes: run in release")]
fn a_window_nobody_touches_takes_no_more_memory() {
    let mut h = Hand::new();
    let left = left_over(300, 2_000, || h.frame(vec![]));
    assert!(left < 4, "{left} bytes a frame");
}

/// The mute key, the fader and the rest say which track they mean, though
/// every one is called the same.
#[test]
fn tracks_with_one_name_are_each_their_own() {
    let mut h = Hand::new();
    h.twins();
    let nodes = h.app.view.nodes.clone();
    for (i, n) in nodes.iter().enumerate() {
        h.app.edit.selected_track = Some(n.id.clone());
        let mut lines = Vec::new();
        let view = h.app.view.clone();
        h.app.edit.act(bl_edit::Action::Mute, &view, &mut lines);
        assert_eq!(lines.len(), 1);
        h.run(&lines[0]);
        assert_eq!(h.app.answer().map(|a| a.1), Some(false), "{lines:?}");
        let muted: Vec<bool> = h.app.view.nodes.iter().map(|n| n.mute).collect();
        assert_eq!(muted.iter().filter(|m| **m).count(), i + 1);
        assert!(muted[i], "that one");
    }
    // Typed, it's refused, with words that would do.
    h.run("track.why Vox");
    let (said, bad) = h.app.answer().cloned().unwrap();
    assert!(bad && said.contains(&nodes[0].called), "{said}");
}

#[test]
fn the_songs_menu_opens_in_a_window_too_low_for_it() {
    for (width, height) in [(1280.0, 28.0), (420.0, 36.0)] {
        let mut h = Hand::new();
        h.size = vec2(width, height);
        h.frame(vec![]);
        // Wide has the name on the bar, narrow has it under "More".
        for (x, y) in (0..420)
            .step_by(24)
            .flat_map(|x| [(x, 0.5), (x, 11.0), (x, 19.0)])
        {
            h.at = pos2(x as f32, y);
            let (button, none) = (PointerButton::Primary, Modifiers::NONE);
            h.frame(vec![Event::PointerMoved(h.at)]);
            h.frame(vec![h.press(true, button, none)]);
            h.frame(vec![h.press(false, button, none)]);
            h.frame(vec![]);
        }
    }
}

/// What's ours alone: egui keeps a kilobyte or so for the ids of each song.
#[test]
#[cfg_attr(debug_assertions, ignore = "counts bytes: run in release")]
fn a_song_that_was_closed_leaves_nothing_in_the_window() {
    let mut h = Hand::new();
    let mut songs = |many: usize| {
        for _ in 0..many {
            // Another song, with ids of its own.
            h.song = Session::demo().unwrap();
            h.app.refresh(&h.song);
            h.frame(vec![]);
            let id = h.app.view.nodes[1].id.clone();
            for l in ["auto.lanes {} on", "track.why {}"] {
                h.run(&l.replace("{}", &id));
                assert_eq!(h.app.answer().map(|a| a.1), Some(false), "{l}");
                h.frame(vec![]);
            }
            h.app.edit.selected_track = Some(id);
            h.frame(vec![]);
        }
        h.ctx = egui::Context::default();
        h.app.installed = false;
        (0..3).for_each(|_| h.frame(vec![]));
        held()
    };
    let before = songs(40);
    let left = (songs(100) - before) / 100;
    // Which lanes are open is remembered, by an id.
    assert!(left < 200, "{left} bytes a song");
}

/// Heights, folds and open lanes are remembered for every song there was.
/// That may not be at the cost of the one that's open.
#[test]
fn a_window_that_remembers_thousands_of_songs_still_remembers_this_one() {
    let mut h = Hand::new();
    let full = crate::edit::MAX_HEIGHTS;
    for k in 0..full + 10 {
        let id = format!("{k}@7");
        h.app.edit.keep_height(&id, 120.0);
        h.app.edit.folded.insert(id.clone());
        h.app.edit.take_lanes.open.insert(id.clone());
        h.app.edit.auto.open.insert(id);
    }
    h.app.refresh(&h.song);
    let id = h.app.view.nodes[1].id.clone();
    h.app.edit.set_height(&id, 150.0);
    h.app.edit.folded.insert(id.clone());
    h.app.edit.take_lanes.open.insert(id.clone());
    h.app.edit.auto.open.insert(id.clone());
    let mut next = App::new(&h.song);
    next.apply_prefs(&h.app.prefs());
    let e = &next.edit;
    assert!(e.heights.contains_key(&id), "its height");
    assert!(e.folded.contains(&id), "its fold");
    assert!(e.take_lanes.open.contains(&id), "its takes");
    assert!(e.auto.open.contains(&id), "its automation");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "counts bytes: run in release")]
fn every_window_that_opens_gives_its_memory_back() {
    let mut h = Hand::new();
    let toggles: Vec<&str> = (bl_commands::all_commands())
        .filter(|c| c.positional.0 == 0 && c.usage.contains("[on|off"))
        .filter(|c| bl_commands::window_command(c.name).is_some())
        .map(|c| c.name)
        .collect();
    assert!(toggles.len() > 10, "{toggles:?}");
    for t in toggles {
        let left = left_over(20, 60, || {
            for on in ["on", "off"] {
                h.run(&format!("{t} {on}"));
                h.frame(vec![]);
                h.frame(vec![]);
            }
        });
        assert!(left < 200, "{t}: {left} bytes each time");
    }
}

/// The song keeps its history, which grows with every edit: that's what Undo
/// is made of. The window may not add to it.
#[test]
#[cfg_attr(debug_assertions, ignore = "counts bytes: run in release")]
fn edits_leave_nothing_in_the_window_but_their_history() {
    const LINES: &[&str] = &[
        "track.add audio More",
        "clip.add More a1 0s 4s",
        "insert.add More compressor",
        "fader.set More -6",
        "track.delete More",
        "undo",
        "redo",
    ];
    let mut song = Session::demo().unwrap();
    let alone = left_over(20, 60, || {
        for l in LINES {
            song.run(l, 0).unwrap();
        }
    });
    let mut h = Hand::new();
    let shown = left_over(20, 60, || {
        for l in LINES {
            h.run(l);
            h.frame(vec![]);
        }
    });
    println!("{alone} bytes a round in the song, {shown} with the window");
    assert!(alone < 60_000, "{alone} bytes of history for 7 edits");
    assert!(shown - alone < 4_000, "the window adds {}", shown - alone);
}
