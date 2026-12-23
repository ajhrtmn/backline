//! Exporting the song as a WAV, as the window shows it. The shell renders
//! (engine/src/SongExport.h) and says how far it is.

use super::{App, SongRequest};
use crate::theme::Theme;
use egui::RichText;

impl App {
    /// Why the song can't be exported now, if it can't.
    pub(super) fn export_why_not(&self) -> Option<&'static str> {
        if !self.saved.desktop {
            return Some("Exporting renders in the desktop app");
        }
        if self.exporting.is_some() {
            return Some("The song is being exported now");
        }
        if self.view.nodes.iter().all(|n| n.clips.is_empty()) {
            return Some("There's nothing in the song yet");
        }
        None
    }

    /// `song.export`: ask the shell for it, or say why not.
    pub(super) fn export_request(&mut self, r: SongRequest) -> (String, bool) {
        let said = match &r {
            SongRequest::StopExport if self.exporting.is_none() => {
                return ("nothing is being exported".into(), true);
            }
            SongRequest::StopExport => "the export was stopped",
            _ => match self.export_why_not() {
                Some(why) => return (why.into(), true),
                None => "exporting the song",
            },
        };
        self.saved.requests.push(r);
        (said.into(), false)
    }

    /// In the bar while it's made; a click gives up.
    pub(super) fn export_progress(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let Some(percent) = self.exporting else {
            return;
        };
        // As wide at 5 as at 100, so the bar stays still.
        let text = format!("EXPORTING {:>3}%", percent.min(100));
        ui.label(RichText::new(text).monospace().color(t.accent))
            .on_hover_text("The song's mix is being made into a WAV. You can go on working: it has the song as it was when it began.");
        if ui
            .small_button("Stop")
            .on_hover_text("Give up the export (song.export --stop)")
            .clicked()
        {
            out.push("song.export --stop".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click, drawn_at, frame};
    use super::*;
    use bl_web::Session;

    fn window(mut song: Session) -> (Session, App, egui::Context) {
        let mut app = App::new(&song);
        app.saved.desktop = true;
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        (song, app, ctx)
    }

    #[test]
    fn it_asks_the_shell_once_and_shows_how_far_it_is() {
        let (mut song, mut app, ctx) = window(Session::demo().unwrap());
        app.run(&mut song, "song.export \"/tmp/My Mix.wav\" --replace", 0);
        app.run(&mut song, "export", 0);
        let asked = std::mem::take(&mut app.saved.requests);
        assert_eq!(
            asked,
            [
                SongRequest::Export {
                    path: Some("/tmp/My Mix.wav".into()),
                    replace: true
                },
                SongRequest::Export {
                    path: None,
                    replace: false
                },
            ]
        );
        app.exporting = Some(7);
        for _ in 0..3 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        assert!(drawn_at(&mut app, &mut song, &ctx, "EXPORTING   7%").is_some());
        app.run(&mut song, "song.export", 0);
        assert!(app.saved.requests.is_empty(), "one at a time");
        let stop = drawn_at(&mut app, &mut song, &ctx, "Stop").expect("beside it");
        click(&mut app, &mut song, &ctx, stop.center());
        assert_eq!(app.saved.requests, [SongRequest::StopExport]);
    }

    #[test]
    fn it_says_why_there_is_nothing_to_export() {
        let (mut song, mut app, _) = window(Session::empty().unwrap());
        assert!(app
            .export_why_not()
            .unwrap()
            .contains("nothing in the song"));
        app.run(&mut song, "song.export", 0);
        app.run(&mut song, "song.export --stop", 0);
        app.saved.desktop = false;
        app.run(&mut song, "song.export", 0);
        assert!(app.saved.requests.is_empty());
        assert!(app.answer.as_ref().unwrap().0.contains("desktop app"));
    }
}
