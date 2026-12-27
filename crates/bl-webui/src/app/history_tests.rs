//! The History lane, driven with a pointer.

use super::super::alternates::tests::Folder;
use super::super::tests::{all_drawn_at, click, frame, press, words_at};
use super::*;
use bl_project::ProjectBundle;

struct Hand {
    song: Folder,
    app: App,
    ctx: egui::Context,
    _dir: tempfile::TempDir,
}

impl Hand {
    /// "first" with Vox alone, "second" with Bass too, and Keys since; and
    /// an Alternate with a Version of its own.
    fn new() -> Hand {
        let d = tempfile::tempdir().unwrap();
        let b = ProjectBundle::create(d.path().join("S.backline"), "Demo Song", Some(1)).unwrap();
        let song = Folder(b);
        let app = App::new(&song);
        let ctx = egui::Context::default();
        let mut h = Hand {
            song,
            app,
            ctx,
            _dir: d,
        };
        for (l, at) in [
            ("track.add audio Vox", 1),
            ("clip.add Vox a.wav 0 4s", 1),
            ("version.save first", 10),
            ("clip.delete Vox#1", 11),
            ("clip.add Vox b.wav 0 4s", 11),
            ("track.add audio Bass", 12),
            ("version.save second", 20),
            ("alt.new Edit", 25),
            ("track.add audio Strings", 26),
            ("version.save theirs", 30),
            ("alt Main", 31),
            ("track.add audio Keys", 40),
        ] {
            // A folder has only files that are there.
            if let Some(file) = l.strip_prefix("clip.add Vox ") {
                let p = h.song.0.project_mut();
                let vox = p.snapshot().roots[0].id;
                let clip = bl_model::Clip {
                    asset: file.split(' ').next().unwrap().into(),
                    length: 192_000,
                    ..Default::default()
                };
                p.add_clip(vox, &clip).unwrap();
                h.app.see(&h.song);
                continue;
            }
            h.app.run(&mut h.song, l, at);
            assert!(!h.app.answer.as_ref().unwrap().1, "{l}: {:?}", h.app.answer);
        }
        h
    }
    fn say(&mut self, line: &str) -> (String, bool) {
        self.app.run(&mut self.song, line, 50);
        let said = self.app.answer.clone().unwrap_or_default();
        self.settle();
        said
    }
    fn frame(&mut self) {
        frame(&mut self.app, &mut self.song, &self.ctx, vec![]);
    }
    /// Until what's being read is there.
    fn settle(&mut self) {
        self.frame();
        for _ in 0..2_000 {
            if self.app.life.reading.is_none() && self.app.life.wanted.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            self.frame();
        }
        self.frame();
        assert!(self.app.life.reading.is_none(), "it never came");
    }
    fn tracks(&self) -> Vec<String> {
        self.app.view.nodes.iter().map(|n| n.name.clone()).collect()
    }
    fn sees(&mut self, says: &str) -> bool {
        !all_drawn_at(&mut self.app, &mut self.song, &self.ctx, says).is_empty()
    }
    fn tap(&mut self, says: &str) {
        let at = all_drawn_at(&mut self.app, &mut self.song, &self.ctx, says);
        let at = at.last().unwrap_or_else(|| panic!("no {says:?}")).center();
        click(&mut self.app, &mut self.song, &self.ctx, at);
        self.settle();
    }
}

#[test]
fn the_song_as_it_was_is_shown_and_left_again() {
    let mut h = Hand::new();
    assert_eq!(h.say("history on").0, "History is open: 3 marks");
    assert!(h.sees("Main") && h.sees("Edit"));
    h.say("history.at first");
    assert_eq!(h.app.history_mark().as_deref(), Some("first"));
    assert_eq!(h.tracks(), ["Vox"]);
    h.say("history.forward");
    assert_eq!(h.tracks(), ["Vox", "Bass"]);
    // One of an Alternate that isn't open, and stays so.
    h.say("history.forward");
    assert_eq!(h.tracks(), ["Vox", "Bass", "Strings"]);
    assert!(h.app.life.shown.as_ref().unwrap().brief.contains("Strings"));
    assert_eq!(h.song.0.open_alternate().name, "Main");
    h.tap("Now");
    assert_eq!(h.app.history_mark(), None);
    assert_eq!(h.tracks(), ["Vox", "Bass", "Keys"]);
    assert!(h.say("history.forward").1);
    assert!(h.say("history.at nope").1);
    h.say("history.at first");
    h.say("history off");
    assert_eq!(h.tracks(), ["Vox", "Bass", "Keys"]);
    assert!(
        h.app.life.past.is_none() && h.app.life.rows.is_empty(),
        "nothing is held"
    );
}

#[test]
fn nothing_can_be_changed_in_the_past_but_a_part_can_be_brought_over() {
    let mut h = Hand::new();
    h.say("history on");
    h.say("history.at first");
    let now = h.song.0.project().snapshot();
    for line in [
        "track.delete Vox",
        "fader.set Vox -6",
        "song.tempo 90",
        "track.freeze Vox",
        "section.add A 1 3",
        "track.add audio New",
    ] {
        let (said, refused) = h.say(line);
        assert!(refused && said.contains("tap Now"), "{line}: {said}");
        assert_eq!(h.song.0.project().snapshot(), now, "{line}");
        assert!(h.app.life.is_past());
    }
    // Looking around is fine.
    assert!(!h.say("select.range 0 1s").1);
    // A part of it: by the selected track.
    h.app.edit.selected_track = Some(h.app.view.nodes[0].id.clone());
    h.say("select.clear");
    h.tap("Bring \u{201c}Vox\u{201d}");
    assert!(!h.app.life.is_past());
    assert_eq!(h.tracks(), ["Vox", "Bass", "Keys"]);
    let vox = &h.song.0.project().snapshot().roots[0];
    assert_eq!(
        (&*vox.clips[0].asset, vox.takes.len()),
        ("a.wav", 1),
        "{:?}",
        h.app.answer
    );
    // By the selection.
    h.say("undo");
    h.say("history.at first");
    h.say("select.range 0 1s --tracks Vox");
    h.tap("Bring selection");
    let vox = &h.song.0.project().snapshot().roots[0];
    assert_eq!(vox.clips.len(), 2, "{:?}", h.app.answer);
    // Undo and an Alternate are about the song as it is: back to it first.
    h.say("history.at first");
    h.say("undo");
    assert!(!h.app.life.is_past());
    assert_eq!(h.song.0.project().snapshot(), now);
}

#[test]
fn a_hand_that_goes_along_reads_only_where_it_stops() {
    let mut h = Hand::new();
    for k in 0..30 {
        h.app
            .run(&mut h.song, &format!("version.save v{k}"), 100 + k);
    }
    h.say("history on");
    // The row over Edit's: the inspector says Main too.
    let edit = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, "Edit")[0];
    let y = edit.center().y - ROW;
    let (from, to) = (egui::pos2(850.0, y), egui::pos2(560.0, y));
    let go = |h: &mut Hand, e: Vec<egui::Event>| frame(&mut h.app, &mut h.song, &h.ctx, e);
    go(&mut h, vec![egui::Event::PointerMoved(from)]);
    go(&mut h, vec![press(from, true)]);
    let reads = h.app.life.reads;
    for k in 1..=40 {
        let at = from + (to - from) * (k as f32 / 40.0);
        go(&mut h, vec![egui::Event::PointerMoved(at)]);
    }
    assert!(
        h.app.life.reads - reads <= 1,
        "{} read on the way",
        h.app.life.reads - reads
    );
    let wanted = h.app.life.at().cloned().unwrap();
    go(&mut h, vec![press(to, false)]);
    h.settle();
    assert_eq!(h.app.life.shown.as_ref().unwrap().spot, wanted);
    assert!(h.app.life.reads - reads <= 2);
}

#[test]
fn a_song_without_marks_and_a_phone_have_room_for_it() {
    let mut song = bl_web::Session::empty().unwrap();
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    app.run(&mut song, "history on", 0);
    app.run(&mut song, "track.add audio Vox", 0);
    app.run(&mut song, "history.back", 0);
    assert!(app.answer.as_ref().unwrap().1);
    frame(&mut app, &mut song, &ctx, vec![]);
    for k in 0..300 {
        app.run(
            &mut song,
            &format!("version.save \"a long name for number {k}\""),
            k,
        );
    }
    for size in [
        vec2(320.0, 480.0),
        vec2(390.0, 844.0),
        vec2(844.0, 390.0),
        vec2(2_560.0, 1_440.0),
    ] {
        words_at(&mut app, &mut song, &ctx, size, vec![]);
        let all = words_at(&mut app, &mut song, &ctx, size, vec![]);
        let main = all.iter().find(|w| w.0 == "Main").expect("the row's name");
        assert!(main.1.right() <= size.x, "{size}");
    }
}

/// Two Alternates of a song with three sections; "Edit" has another chorus.
fn sectioned() -> Hand {
    let mut h = Hand::new();
    for l in [
        "section.add Verse 1 3",
        "section.add Chorus 3 5",
        "section.add Outro 5 7",
        "alt.new Other",
        "track.add audio Horns",
        "section.remove Outro",
        "alt Main",
    ] {
        assert!(!h.say(l).1, "{l}");
    }
    h
}

fn row_of(h: &mut Hand, name: &str) -> f32 {
    // The lane's names are the ones furthest left in the middle pane.
    let at = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, name);
    let lane = at
        .iter()
        .filter(|r| (245.0..270.0).contains(&r.left()) && r.top() < 260.0);
    lane.map(|r| r.center().y)
        .next()
        .unwrap_or_else(|| panic!("no row {name}"))
}

fn sources(h: &Hand) -> Vec<Option<String>> {
    let all = h.song.0.alternates().to_vec();
    let name = |id: &str| all.iter().find(|a| a.id == id).map(|a| a.name.clone());
    let s = h.song.0.project().snapshot();
    s.sections
        .iter()
        .map(|x| name(&x.source.as_ref()?.alternate))
        .collect()
}

#[test]
fn a_swipe_makes_a_song_of_its_own_from_what_it_goes_over() {
    let mut h = sectioned();
    h.say("history on");
    h.tap("Comp sections");
    assert!(h.app.life.comping);
    let y = row_of(&mut h, "Other");
    let cells = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, "Chorus");
    let chorus = cells
        .iter()
        .find(|r| (r.center().y - y).abs() < 6.0)
        .expect("its cell")
        .center();
    // A tap chooses one; the song it was is left alone.
    let main = h.song.0.project().snapshot();
    click(&mut h.app, &mut h.song, &h.ctx, chorus);
    h.settle();
    assert_eq!(h.song.0.open_alternate().name, "Comp");
    let is = |s: &str| Some(s.to_owned());
    assert_eq!(
        sources(&h),
        [is("Main"), is("Other"), is("Main")],
        "{:?}",
        h.app.answer
    );
    // Back along Main's row, in one go: one step.
    let y = row_of(&mut h, "Main");
    let go = |h: &mut Hand, e: Vec<egui::Event>| frame(&mut h.app, &mut h.song, &h.ctx, e);
    let (from, to) = (egui::pos2(480.0, y), egui::pos2(930.0, y));
    go(&mut h, vec![egui::Event::PointerMoved(from)]);
    go(&mut h, vec![press(from, true)]);
    go(&mut h, vec![egui::Event::PointerMoved(to)]);
    go(&mut h, vec![press(to, false)]);
    h.settle();
    assert_eq!(sources(&h), [is("Main"), is("Main"), is("Main")]);
    assert_eq!(h.song.0.open_alternate().name, "Comp");
    h.say("undo");
    assert_eq!(sources(&h), [is("Main"), is("Other"), is("Main")]);
    // One that a song hasn't got can't be chosen.
    let y = row_of(&mut h, "Other");
    click(&mut h.app, &mut h.song, &h.ctx, egui::pos2(900.0, y));
    h.settle();
    assert_eq!(sources(&h)[2], is("Main"));
    h.tap("Done");
    assert!(!h.app.life.comping);
    h.say("alt Main");
    assert_eq!(h.song.0.project().snapshot(), main);
}

#[test]
fn comping_says_what_it_needs_and_fits_a_phone() {
    let mut h = Hand::new();
    assert!(h
        .say("history.comp on")
        .0
        .contains("mark the song's sections"));
    let mut song = bl_web::Session::empty().unwrap();
    let mut app = App::new(&song);
    app.run(&mut song, "history.comp on", 0);
    assert!(app.answer.as_ref().unwrap().1);
    let mut h = sectioned();
    h.say("history.comp on");
    for size in [
        vec2(320.0, 480.0),
        vec2(844.0, 390.0),
        vec2(2_560.0, 1_440.0),
    ] {
        for _ in 0..2 {
            words_at(&mut h.app, &mut h.song, &h.ctx, size, vec![]);
        }
    }
    // The sections go while they're shown: it's the marks again.
    for s in ["Verse", "Chorus", "Outro"] {
        h.say(&format!("section.remove {s}"));
    }
    assert!(!h.app.life.comping);
}

/// A finger: it isn't anywhere before it lands or once it's lifted.
#[test]
fn a_finger_alone_goes_along_the_marks_and_comps_sections() {
    let finger = |h: &mut Hand, path: &[egui::Pos2]| {
        let go = |h: &mut Hand, e: Vec<egui::Event>| frame(&mut h.app, &mut h.song, &h.ctx, e);
        go(h, vec![egui::Event::PointerGone]);
        go(
            h,
            vec![egui::Event::PointerMoved(path[0]), press(path[0], true)],
        );
        for p in path {
            go(h, vec![egui::Event::PointerMoved(*p)]);
        }
        let last = path[path.len() - 1];
        go(h, vec![press(last, false), egui::Event::PointerGone]);
        h.settle();
    };
    let mut h = Hand::new();
    h.say("history on");
    let edit = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, "Edit")[0];
    let y = edit.center().y - ROW;
    finger(&mut h, &[egui::pos2(900.0, y), egui::pos2(500.0, y)]);
    assert!(h.app.life.is_past(), "dragged into the past");
    assert_eq!(h.app.history_mark().as_deref(), Some("first"));
    finger(&mut h, &[egui::pos2(900.0, y)]);
    assert_ne!(h.app.history_mark().as_deref(), Some("first"));
    let now = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, "Now");
    if let Some(at) = now.last() {
        finger(&mut h, &[at.center()]);
    }
    assert!(!h.app.life.is_past(), "Now takes it back");

    let mut h = sectioned();
    h.say("history.comp on");
    let y = row_of(&mut h, "Other");
    let cells = all_drawn_at(&mut h.app, &mut h.song, &h.ctx, "Chorus");
    let cell = cells.iter().find(|r| (r.center().y - y).abs() < 6.0);
    finger(&mut h, &[cell.expect("its cell").center()]);
    let is = |s: &str| Some(s.to_owned());
    assert_eq!(sources(&h), [is("Main"), is("Other"), is("Main")]);
    let y = row_of(&mut h, "Main");
    finger(&mut h, &[egui::pos2(480.0, y), egui::pos2(930.0, y)]);
    assert_eq!(sources(&h), [is("Main"), is("Main"), is("Main")]);
}
