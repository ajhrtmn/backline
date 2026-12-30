//! Bouncing and freezing, as the window shows them: what's asked of the
//! shell, how far it is, and hidden tracks. The shell renders
//! (engine/src/SongPrint.h) while you go on working.

use super::App;
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::{quote, ToPrint};
use bl_model::PrintJob;
use bl_web::{NodeView, Song};
use egui::RichText;

/// Most that wait at once: more is a slip of the hand.
const MOST: usize = 64;

/// The bounce or freeze being made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Printing {
    pub freeze: bool,
    /// `None` while it waits: for stretched sounds, or for a take to end.
    pub percent: Option<u8>,
    /// How many more come after it.
    pub waiting: u32,
}

/// What the shell is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum PrintAsk {
    Make(PrintJob),
    /// Give up all of them.
    Stop,
}

/// What a line comes to here.
pub(super) enum Answer {
    Run(String),
    Say(String, bool),
}

impl App {
    /// A bounce or freeze line: ask the shell for it, or say why not.
    pub(super) fn print_request(&mut self, song: &dyn Song, line: &str) -> Answer {
        let said = |m: &str| Answer::Say(m.into(), true);
        let (job, words) = match song.to_print(line) {
            Err(why) => return Answer::Say(why, true),
            Ok(ToPrint::Line(line)) => return Answer::Run(line),
            Ok(ToPrint::Said(m)) => return Answer::Say(m, false),
            Ok(ToPrint::Job(job, words)) => (PrintAsk::Make(job), words),
        };
        if !self.saved.desktop {
            return said("bouncing and freezing render in the desktop app");
        }
        if self.print_asks.contains(&job) {
            return Answer::Say(words, false);
        }
        let waiting = self.printing.map_or(0, |p| p.waiting as usize);
        if self.print_asks.len() + waiting >= MOST {
            return said("too many bounces and freezes are waiting already");
        }
        self.print_asks.push(job);
        Answer::Say(words, false)
    }

    pub(super) fn stop_printing(&mut self) -> (String, bool) {
        if self.printing.is_none() && self.print_asks.is_empty() {
            return ("nothing is being bounced or frozen".into(), true);
        }
        self.print_asks = vec![PrintAsk::Stop];
        ("stopped: the song is as it was".into(), false)
    }

    pub fn take_print_asks(&mut self) -> Vec<PrintAsk> {
        std::mem::take(&mut self.print_asks)
    }

    /// In the bar while it's made; a click gives up.
    pub(super) fn print_progress(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let Some(p) = self.printing else {
            return;
        };
        let what = if p.freeze { "FREEZING" } else { "BOUNCING" };
        // As wide at 5 as at 100, so the bar stays still.
        let far = match p.percent {
            Some(n) => format!("{:>3}%", n.min(100)),
            None => "WAITS".into(),
        };
        let more = match p.waiting {
            0 => String::new(),
            n => format!(" +{}", n.min(99)),
        };
        ui.label(
            RichText::new(format!("{what} {far}{more}"))
                .monospace()
                .color(t.accent),
        )
        .on_hover_text("It's made while you go on working, from the song as it was when it began. It waits for a take to end, and for sounds that are still being stretched.")
        .explains(if p.freeze { "mixer.freeze" } else { "mixer.bounce" });
        if ui
            .button("Stop")
            .on_hover_text("Give it up, and those waiting (bounce.stop). The song stays as it is.")
            .clicked()
        {
            out.push("bounce.stop".into());
        }
    }

    /// `tracks.hidden`.
    pub(super) fn show_hidden(&mut self, on: Option<bool>) -> (String, bool) {
        let on = on.unwrap_or(!self.edit.show_hidden);
        self.edit.show_hidden = on;
        let n = self.view.nodes.iter().filter(|n| n.away).count();
        let said = match (on, n) {
            (_, 0) => "no tracks are hidden".into(),
            (true, n) => format!("showing the hidden tracks too ({n})"),
            (false, n) => format!("hidden tracks are left out ({n})"),
        };
        (said, false)
    }

    /// What isn't shown any more isn't selected: a key would change it
    /// unseen.
    pub(super) fn let_go_of_hidden(&mut self) {
        if self.edit.show_hidden {
            return;
        }
        let away = |id: &str| self.view.nodes.iter().find(|n| n.away && n.id == id);
        let track = self.edit.selected_track.as_deref().and_then(away);
        let clip = self.edit.selected_clip.as_deref();
        let on_it = |n: &NodeView| n.away && n.clips.iter().any(|c| Some(c.id.as_str()) == clip);
        let clip = clip.is_some() && self.view.nodes.iter().any(on_it);
        if track.is_some() {
            self.edit.selected_track = None;
        }
        if clip {
            self.edit.selected_clip = None;
        }
    }

    /// How many are hidden, over the headers; a tap shows them, or not.
    pub(super) fn hidden_count(&self, ui: &mut egui::Ui, t: &Theme, at: egui::Rect) -> bool {
        let n = self.view.nodes.iter().filter(|n| n.away).count();
        if n == 0 {
            return false;
        }
        let on = self.edit.show_hidden;
        let words = RichText::new(format!("{n} hidden")).size(t.size(0));
        let b = egui::Button::selectable(on, words).min_size(at.size());
        ui.put(at, b)
            .on_hover_text(if on {
                "Leave hidden tracks out again"
            } else {
                "Show hidden tracks too"
            })
            .explains("mixer.hide")
            .clicked()
    }
}

/// A track's or stack's bounce, freeze and hide, in its menu.
pub(super) fn menu(
    ui: &mut egui::Ui,
    view: &bl_web::SongView,
    n: &NodeView,
    out: &mut Vec<String>,
) {
    let id = quote(&n.id);
    let mut item = |ui: &mut egui::Ui, name: &str, topic: &'static str, line: String| {
        if ui.button(name).explains(topic).clicked() {
            out.push(line);
            ui.close();
        }
    };
    item(
        ui,
        "Duplicate, without clips",
        "edit.order",
        format!("track.duplicate {id}"),
    );
    item(
        ui,
        "Why can't I hear this?",
        "mixer.silence",
        format!("track.why {id}"),
    );
    let holds = matches!(n.kind, "audio_track" | "instrument_track");
    if holds || n.kind.ends_with("_stack") {
        item(
            ui,
            "Bounce in place",
            "mixer.bounce",
            format!("track.bounce {id}"),
        );
        let inside = view.nodes.iter().skip_while(|x| x.id != n.id).skip(1);
        let frozen_inside = inside
            .take_while(|x| x.depth > n.depth)
            .any(|x| x.frozen != 0);
        let freeze = match n.frozen {
            1 => None,
            2 => Some("Freeze again (edited since)"),
            _ => Some("Freeze"),
        };
        if let Some(name) = freeze {
            item(ui, name, "mixer.freeze", format!("track.freeze {id} on"));
        }
        if n.frozen != 0 || frozen_inside {
            item(
                ui,
                "Unfreeze",
                "mixer.freeze",
                format!("track.freeze {id} off"),
            );
        }
    }
    let (name, line) = match n.hidden {
        true => ("Stop hiding", format!("track.hide {id} off")),
        false => ("Hide", format!("track.hide {id}")),
    };
    item(ui, name, "mixer.hide", line);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click, drawn_at, frame, key};
    use super::*;
    use bl_model::Bounced;
    use bl_web::Session;

    struct Window {
        app: App,
        song: Session,
        ctx: egui::Context,
    }

    impl Window {
        fn new() -> Window {
            let song = Session::demo().unwrap();
            let mut app = App::new(&song);
            app.saved.desktop = true;
            let ctx = egui::Context::default();
            let mut w = Window { app, song, ctx };
            w.frames();
            w
        }

        fn frames(&mut self) {
            for _ in 0..3 {
                frame(&mut self.app, &mut self.song, &self.ctx, vec![]);
            }
        }

        fn run(&mut self, line: &str) -> (String, bool) {
            self.app.run(&mut self.song, line, 0);
            self.frames();
            self.app.answer.clone().unwrap_or_default()
        }

        fn node(&self, name: &str) -> &NodeView {
            let mut all = self.app.view.nodes.iter();
            all.find(|n| n.name == name).unwrap()
        }

        fn sees(&mut self, text: &str) -> bool {
            drawn_at(&mut self.app, &mut self.song, &self.ctx, text).is_some()
        }

        fn tap(&mut self, text: &str) {
            let at = drawn_at(&mut self.app, &mut self.song, &self.ctx, text);
            let at = at.unwrap_or_else(|| panic!("{text} is on screen"));
            click(&mut self.app, &mut self.song, &self.ctx, at.center());
            self.frames();
        }

        fn asked(&mut self) -> Vec<Bounced> {
            let asks = self.app.take_print_asks();
            let bounce = |a| match a {
                PrintAsk::Make(PrintJob::Bounce(b)) => b,
                other => panic!("{other:?}"),
            };
            asks.into_iter().map(bounce).collect()
        }
    }

    #[test]
    fn the_key_bounces_the_stretch_the_clip_or_the_track() {
        let mut w = Window::new();
        let vox = w.node("Vox Lead").id.clone();
        let clip = w.node("Vox Lead").clips[0].clone();
        let press = |w: &mut Window| {
            let mut e = key(egui::Key::B);
            if let egui::Event::Key { modifiers, .. } = &mut e {
                *modifiers = egui::Modifiers::COMMAND;
            }
            let mut up = e.clone();
            if let egui::Event::Key { pressed, .. } = &mut up {
                *pressed = false;
            }
            frame(&mut w.app, &mut w.song, &w.ctx, vec![e, up]);
            w.frames();
            w.asked()
        };
        w.app.edit.selected_clip = None;
        w.app.edit.selected_track = None;
        assert!(press(&mut w).is_empty());
        let id = vox.parse().unwrap();
        w.app.edit.selected_track = Some(vox);
        assert_eq!(press(&mut w), [Bounced::Whole(id)]);
        w.app.edit.selected_clip = Some(clip.id.clone());
        let clips = Bounced::Clips(vec![bl_model::ClipId(clip.id.clone())]);
        assert_eq!(press(&mut w), [clips]);
        let (from, to) = (clip.start, clip.start + clip.length / 2);
        w.run(&format!("select.range {from} {to} --tracks \"Vox Lead\""));
        assert_eq!(press(&mut w), [Bounced::Range(id, from, to)]);
    }

    #[test]
    fn it_shows_how_far_it_is_and_a_tap_gives_up() {
        let mut w = Window::new();
        let bounce = |freeze, percent, waiting| {
            Some(Printing {
                freeze,
                percent,
                waiting,
            })
        };
        w.app.printing = bounce(false, Some(7), 0);
        w.frames();
        assert!(w.sees("BOUNCING   7%"));
        w.app.printing = bounce(true, None, 2);
        w.frames();
        assert!(w.sees("FREEZING WAITS +2"));
        w.run("track.bounce \"Vox Lead\"");
        w.tap("Stop");
        assert_eq!(w.app.take_print_asks(), [PrintAsk::Stop], "that one too");
        // What's asked for after it is made.
        w.app.printing = None;
        w.run("track.bounce \"Vox Lead\"");
        assert_eq!(w.asked().len(), 1);
    }

    #[test]
    fn no_more_wait_than_a_person_means() {
        let mut w = Window::new();
        w.app.printing = Some(Printing {
            freeze: false,
            percent: Some(1),
            waiting: MOST as u32 - 1,
        });
        assert!(!w.run("track.bounce \"Vox Lead\"").1);
        assert!(w.run("track.freeze \"Vox Lead\"").1);
        assert_eq!(w.app.take_print_asks().len(), 1);
    }

    #[test]
    fn a_web_page_says_it_needs_the_app() {
        let mut w = Window::new();
        w.app.saved.desktop = false;
        let (said, refused) = w.run("track.bounce \"Vox Lead\"");
        assert!(refused && said.contains("desktop app"), "{said}");
        assert!(w.app.take_print_asks().is_empty());
    }

    #[test]
    fn a_hidden_track_leaves_the_window_until_the_count_is_tapped() {
        let mut w = Window::new();
        let vox = w.node("Vox Lead").id.clone();
        let rows = |w: &Window| w.app.edit.shown_rows(&w.app.view).len();
        let all = rows(&w);
        w.app.edit.selected_track = Some(vox.clone());
        w.run("track.hide \"Vox Lead\"");
        assert_eq!(rows(&w), all - 1);
        assert_eq!(w.app.edit.selected_track, None, "no key reaches it");
        for tab in [super::super::View::Tracks, super::super::View::Mixer] {
            w.app.tab = tab;
            w.frames();
            w.tap("1 hidden");
            assert_eq!(rows(&w), all);
            w.tap("1 hidden");
            assert_eq!(rows(&w), all - 1);
        }
        w.run("tracks.hidden on");
        w.app.tab = super::super::View::Tracks;
        w.run("track.hide \"Vox Lead\" off");
        assert_eq!(rows(&w), all);
        assert!(!w.sees("1 hidden"));
    }

    #[test]
    fn a_hidden_stack_takes_what_is_in_it_along() {
        let mut w = Window::new();
        w.run("track.hide Drums");
        let drums = w.app.view.nodes.iter().position(|n| n.name == "Drums");
        let inside = &w.app.view.nodes[drums.unwrap() + 1];
        assert!(inside.away && !inside.hidden && inside.depth > 0);
        let shown = w.app.edit.shown_rows(&w.app.view);
        assert!(shown.iter().all(|&i| !w.app.view.nodes[i].away));
    }

    #[test]
    fn a_selection_takes_hidden_tracks_only_while_they_show() {
        let mut w = Window::new();
        w.run("track.hide \"Vox Lead\"");
        let clip = w.node("Vox Lead").clips[0].clone();
        let clips = |w: &Window| w.node("Vox Lead").clips.len();
        let was = clips(&w);
        let (from, to) = (clip.start + clip.length / 3, clip.start + clip.length / 2);
        w.run(&format!("select.range {from} {to}"));
        w.run("range.split");
        assert_eq!(clips(&w), was);
        w.run("tracks.hidden on");
        w.run(&format!("select.range {from} {to}"));
        w.run("range.split");
        assert_eq!(clips(&w), was + 2, "{:?}", w.app.answer);
    }
}
