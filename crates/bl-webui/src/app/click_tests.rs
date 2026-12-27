//! Drawing clicks out with the Pencil, on a real song in a folder: strokes
//! in, and what the clip plays out.

use super::*;
use crate::clicks::Does;
use bl_edit::{Action, Tool};
use bl_project::ProjectBundle;
use egui::{pos2, Event, Modifiers, PointerButton, Pos2};

struct Disk(ProjectBundle, Vec<String>);

impl Song for Disk {
    fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
        self.1.push(line.into());
        let ctx = bl_commands::Context { now_ms };
        bl_commands::run(&mut self.0, line, &ctx)
            .map(|o| o.message)
            .map_err(|e| e.to_string())
    }
    fn view(&self) -> SongView {
        SongView::of(self.0.project())
    }
    fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String> {
        bl_commands::to_print(self.0.project(), line).map_err(|e| e.to_string())
    }
}

struct Hand {
    app: App,
    song: Disk,
    ctx: egui::Context,
    shapes: Vec<egui::epaint::ClippedShape>,
    _dir: tempfile::TempDir,
}

const RATE: usize = 48_000;

/// A second of a quiet tone with a click at 24,000, both channels, and the
/// window so close that every sample is 4 points wide.
fn hand() -> Hand {
    let dir = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(dir.path().join("P.backline"), "P", Some(1)).unwrap();
    let file = dir.path().join("tone.wav");
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x03\0\x02\0".to_vec();
    for n in [RATE as u32, RATE as u32 * 8, 8 | 32 << 16] {
        bytes.extend(n.to_le_bytes());
    }
    bytes.extend(b"data");
    bytes.extend((RATE as u32 * 8).to_le_bytes());
    for i in 0..RATE {
        let tone = (i as f32 * 0.05).sin() * 0.2;
        let v = if (24_000..24_004).contains(&i) {
            0.9
        } else {
            tone
        };
        bytes.extend(v.to_le_bytes());
        bytes.extend(v.to_le_bytes());
    }
    let long = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&long.to_le_bytes());
    std::fs::write(&file, bytes).unwrap();
    let ctx = bl_commands::Context { now_ms: 0 };
    let import = format!(
        "audio.import Vox {}",
        bl_commands::quote(file.to_str().unwrap())
    );
    for l in ["track.add audio Vox", &import] {
        bl_commands::run(&mut b, l, &ctx).unwrap();
    }
    let song = Disk(b, Vec::new());
    let mut app = App::new(&song);
    app.panes = Panes {
        left: false,
        right: false,
        command: true,
    };
    let mut h = Hand {
        app,
        song,
        ctx: egui::Context::default(),
        shapes: Vec::new(),
        _dir: dir,
    };
    h.step(vec![]);
    h.app.edit.row_height = 120.0;
    h.app.edit.tool = Tool::Pencil;
    h.app.edit.timeline = bl_edit::Timeline::new(23_900.0, 0.25);
    h.settle();
    h
}

impl Hand {
    fn step(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            events,
            ..Default::default()
        };
        let mut out = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, 0, &mut self.song));
        out.textures_delta.clear();
        self.shapes = out.shapes;
        for (ask, made) in self.song.0.waves().take() {
            self.app.edit.waves.put(ask, made);
        }
        let asks = self.app.edit.waves.asks().to_vec();
        self.song.0.want_waves(asks);
    }

    /// Until every wave asked for is here and drawn.
    fn settle(&mut self) {
        for _ in 0..500 {
            self.step(vec![]);
            if self.app.edit.waves.asks().is_empty() && !self.song.0.waves().busy() {
                return self.step(vec![]);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the waves never came");
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.step(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn stroke(&mut self, path: &[Pos2]) {
        self.step(vec![Event::PointerMoved(path[0])]);
        self.button(path[0], true);
        for p in path {
            self.step(vec![Event::PointerMoved(*p)]);
        }
        self.button(path[path.len() - 1], false);
        self.settle();
    }

    /// Where a sample is, `up` the clip's height from its top.
    fn at(&self, sample: i64, up: f32) -> Pos2 {
        let e = &self.app.edit;
        let r = e.hits[0].rect;
        let x = e.lanes.left() + e.timeline.x_of(sample as f64) as f32;
        pos2(x, r.top() + 3.0 + up * (r.height() - 4.0))
    }

    /// The peak of what the clip plays from `from` to `to`.
    fn peak(&self, from: i64, to: i64) -> f32 {
        let s = self.song.0.project().snapshot();
        self.song
            .0
            .peak_heard(&s.roots[0].clips[0], from, to)
            .unwrap()
    }

    fn patches(&self) -> usize {
        let s = self.song.0.project().snapshot();
        s.roots[0].clips[0].patches.all().len()
    }
}

#[test]
fn a_stroke_of_the_pencil_draws_over_the_click_in_the_channel_its_on() {
    let mut h = hand();
    assert_eq!(h.peak(23_990, 24_010), 0.9);
    // Along the middle of the upper half, which is the left channel.
    let path: Vec<Pos2> = (0..=20).map(|k| h.at(23_995 + k, 0.25)).collect();
    h.stroke(&path);
    let line = h.song.1.last().unwrap().clone();
    assert!(
        line.starts_with("clip.patch ") && line.ends_with("--channel left"),
        "{line}"
    );
    assert!(!h.app.answer.clone().unwrap().1, "{:?}", h.app.answer);
    assert_eq!(h.peak(23_990, 24_010), 0.9, "the right one still has it");
    let path: Vec<Pos2> = (0..=20).map(|k| h.at(24_015 - k, 0.75)).collect();
    h.stroke(&path);
    assert!(h.peak(23_995, 24_016) < 0.02, "{}", h.peak(23_995, 24_016));
    h.app.run(&mut h.song, "undo", 0);
    h.app.run(&mut h.song, "undo", 0);
    assert_eq!((h.patches(), h.peak(23_990, 24_010)), (0, 0.9));
}

#[test]
fn whats_drawn_is_where_the_hand_was_whatever_the_clips_gain() {
    let mut h = hand();
    h.app.run(&mut h.song, "clip.gain Vox#1 -6.0206", 0);
    h.settle();
    // A quarter of the way down the upper strip: +0.5 as it's heard, so 1.0
    // in the recording.
    let path = [h.at(24_020, 0.125), h.at(24_040, 0.125)];
    h.stroke(&path);
    assert!(
        (h.peak(24_020, 24_041) - 1.0).abs() < 0.03,
        "{}",
        h.peak(24_020, 24_041)
    );
}

#[test]
fn smoothing_and_putting_back_work_with_a_swipe_and_with_a_plain_tap() {
    let mut h = hand();
    h.app.edit.clicks.does = Does::Smooth;
    h.stroke(&[h.at(23_998, 0.5), h.at(24_005, 0.5)]);
    assert!(h.peak(23_990, 24_010) < 0.25, "{}", h.peak(23_990, 24_010));
    h.app.edit.clicks.does = Does::PutBack;
    let tap = h.at(24_001, 0.5);
    h.step(vec![Event::PointerMoved(tap)]);
    h.button(tap, true);
    h.button(tap, false);
    h.settle();
    assert_eq!((h.patches(), h.peak(23_990, 24_010)), (0, 0.9));
    h.app.edit.clicks.does = Does::Smooth;
    let tap = h.at(24_001, 0.5) + vec2(2.0, 0.0);
    h.button(tap, true);
    h.button(tap, false);
    h.settle();
    assert_eq!(h.patches(), 1);
    assert!(h.peak(24_000, 24_003) < 0.25);
}

#[test]
fn further_out_the_pencil_still_draws_the_gain_line() {
    let mut h = hand();
    h.app.edit.timeline = bl_edit::Timeline::new(0.0, 60.0);
    h.settle();
    assert!(h.app.edit.hits[0].wave.is_none());
    let p = h.app.edit.hits[0].rect.center();
    h.button(p, true);
    h.button(p, false);
    assert!(
        h.song.1.last().unwrap().starts_with("clip.line "),
        "{:?}",
        h.song.1
    );
}

#[test]
fn the_wave_never_goes_away_while_what_was_drawn_is_read() {
    let mut h = hand();
    let path: Vec<Pos2> = (0..=20).map(|k| h.at(23_995 + k, 0.25)).collect();
    h.step(vec![Event::PointerMoved(path[0])]);
    h.button(path[0], true);
    for p in &path {
        h.step(vec![Event::PointerMoved(*p)]);
    }
    h.button(path[20], false);
    // The very next frames, whether or not it's been read yet.
    for _ in 0..3 {
        assert!(h.app.edit.hits[0].wave.is_some());
        h.step(vec![]);
    }
}

#[test]
fn the_menu_smooths_whats_selected_and_puts_it_all_back() {
    let mut h = hand();
    h.app.edit.tool = Tool::Select;
    h.stroke(&[h.at(23_997, 0.5), h.at(24_007, 0.5)]);
    let r = h.app.edit.range.clone().unwrap();
    assert!(
        (r.from - 23_997).abs() <= 1 && (r.to - 24_007).abs() <= 1,
        "{r:?}"
    );
    let click = |h: &mut Hand, words: &str| {
        let at = h.at(24_001, 0.5);
        for pressed in [true, false] {
            h.step(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        h.step(vec![]);
        h.step(vec![]);
        let find = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == words => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        };
        let on = h.shapes.iter().find_map(find);
        let on = on.unwrap_or_else(|| panic!("no \"{words}\""));
        h.step(vec![Event::PointerMoved(on)]);
        h.button(on, true);
        h.button(on, false);
        h.settle();
    };
    click(&mut h, "Smooth the click in the selection");
    assert!(h.peak(23_990, 24_010) < 0.25, "{:?}", h.song.1);
    click(&mut h, "Put drawn-out clicks back");
    assert_eq!((h.patches(), h.peak(23_990, 24_010)), (0, 0.9));
    let _ = Action::SetTool(Tool::Smart);
}

/// A finger: it isn't anywhere before it lands or once it's lifted.
#[test]
fn a_finger_alone_draws_smooths_and_puts_back() {
    let finger = |h: &mut Hand, path: &[Pos2]| {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.step(vec![Event::PointerGone]);
        h.step(vec![Event::PointerMoved(path[0]), button(path[0], true)]);
        for p in path {
            h.step(vec![Event::PointerMoved(*p)]);
        }
        h.step(vec![
            button(path[path.len() - 1], false),
            Event::PointerGone,
        ]);
        h.settle();
    };
    let mut h = hand();
    let line = [23_998, 24_001, 24_005].map(|s| h.at(s, 0.25));
    finger(&mut h, &line);
    assert_eq!(h.patches(), 1, "drawn over, in the channel it's on");
    // What the Pencil does there is a menu in the toolbar, by a tap too.
    let tap = |h: &mut Hand, says: &str| {
        let at = h.shapes.iter().rev().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == says => Some(t.pos + t.galley.size() / 2.0),
            _ => None,
        });
        finger(h, &[at.unwrap_or_else(|| panic!("no {says:?}"))]);
    };
    for (does, name) in [(Does::PutBack, "Put back"), (Does::Smooth, "Smooth")] {
        let now = h.app.edit.clicks.does;
        let open = h.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("On a wave") => {
                Some(t.galley.text().to_owned())
            }
            _ => None,
        });
        tap(&mut h, &open.expect("its menu"));
        tap(&mut h, name);
        assert!(h.app.edit.clicks.does == does && now != does, "{name}");
        let spot = h.at(24_001, 0.5);
        finger(&mut h, &[spot]);
        let left = usize::from(does == Does::Smooth);
        assert_eq!(h.patches(), left, "{name}: {:?}", h.app.answer);
    }
    assert!(h.peak(24_000, 24_003) < 0.25);
}
