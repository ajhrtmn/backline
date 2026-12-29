//! Audio files let go over the window from the system's file browser: the
//! same commands as a sound dragged from the browser, one file after another
//! along the track they landed on, or a new track each below the tracks.

use super::App;
use bl_commands::quote;
use bl_web::Song;

/// More than anyone drops on purpose; past this the rest are left.
const MOST: usize = 256;

/// Files waiting for the next frame, where they go.
pub(super) struct Drop {
    files: Vec<String>,
    /// The track's id, or `None` for new tracks.
    track: Option<String>,
    at: i64,
}

impl App {
    /// Files let go at a point of the window (in points). Refusals are said
    /// in the window.
    pub fn drop_files(&mut self, files: Vec<String>, x: f32, y: f32) {
        let audio = |f: &String| {
            let f = f.to_ascii_lowercase();
            [".wav", ".wave", ".bwf"].iter().any(|e| f.ends_with(e))
        };
        // One look at a time: it changes the whole window.
        if let Some(l) = files.iter().find(|f| crate::look::is_look(f)) {
            let read = super::LookFile::Read(Some(l.clone()));
            if let Err(why) = self.ask_file(read) {
                self.say(&why, true);
            }
            if !files.iter().any(audio) {
                return;
            }
        }
        let mut files: Vec<String> = files.into_iter().filter(audio).collect();
        files.truncate(MOST);
        if files.is_empty() {
            return self.say("Backline takes WAV files and looks here", true);
        }
        let lanes = self.edit.lanes;
        let on_song = !self.saved.open && self.tab == super::View::Tracks;
        let over = self
            .edit
            .rows
            .iter()
            .find(|(_, r)| on_song && r.y_range().contains(y));
        let node = over.and_then(|(id, _)| self.view.nodes.iter().find(|n| n.id == *id));
        if node.is_some_and(|n| n.kind != "audio_track") {
            return self.say("Audio goes on audio tracks", true);
        }
        let at = if on_song && lanes.x_range().contains(x) {
            self.edit.drop_at(&self.view, x, false)
        } else {
            0
        };
        self.dropped.push(Drop {
            files,
            track: node.map(|n| n.id.clone()),
            at,
        });
    }

    /// Bring in what was dropped, stopping at the first refusal.
    pub(super) fn bring_in(&mut self, song: &mut dyn Song, now_ms: i64) {
        for d in std::mem::take(&mut self.dropped) {
            let mut at = d.at;
            for f in &d.files {
                let line = match &d.track {
                    Some(id) => format!("audio.import {id} {} --at {at}", quote(f)),
                    None => format!("track.import {} --at {at}", quote(f)),
                };
                let clips = self.view.nodes.iter().flat_map(|n| &n.clips);
                let had: std::collections::HashSet<String> = clips.map(|c| c.id.clone()).collect();
                self.run(song, &line, now_ms);
                if self.answer().is_some_and(|(_, refused)| *refused) {
                    let why = self.answer().map(|a| a.0.clone()).unwrap_or_default();
                    self.say(&why, true);
                    return;
                }
                // The next one follows it on the same track.
                if let Some(id) = &d.track {
                    let n = self.view.nodes.iter().find(|n| n.id == *id);
                    let placed = n.into_iter().flat_map(|n| &n.clips);
                    at = placed
                        .filter(|c| c.start == at && !had.contains(&c.id))
                        .map(|c| c.start + c.length)
                        .max()
                        .unwrap_or(at);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::frame;
    use super::*;
    use bl_web::{Session, SongView};

    /// A song that keeps the lines it's given, and places imports a second long.
    struct Lines(Session, Vec<String>);
    impl Song for Lines {
        fn run(&mut self, line: &str, now_ms: i64) -> Result<String, String> {
            self.1.push(line.into());
            let words: Vec<&str> = line.split(' ').collect();
            if words[0] == "audio.import" {
                let at = words.last().unwrap();
                let line = format!("clip.add {} a.wav {at} 48000", words[1]);
                return Song::run(&mut self.0, &line, now_ms);
            }
            Ok(String::new())
        }
        fn view(&self) -> SongView {
            Song::view(&self.0)
        }
        fn to_print(&self, line: &str) -> Result<bl_commands::ToPrint, String> {
            Song::to_print(&self.0, line)
        }
    }

    fn at_rest() -> (App, Lines, egui::Context) {
        let mut song = Lines(Session::demo().unwrap(), vec![]);
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        (app, song, ctx)
    }

    #[test]
    fn dropped_files_follow_one_another_on_the_track_under_them() {
        let (mut app, mut song, ctx) = at_rest();
        let audio = |id: &String| {
            let mut nodes = app.view.nodes.iter();
            nodes.any(|n| n.id == *id && n.kind == "audio_track")
        };
        let (id, row) = app.edit.rows.iter().find(|r| audio(&r.0)).unwrap().clone();
        let clips = |app: &App| {
            let n = app.view.nodes.iter().find(|n| n.id == id).unwrap();
            let mut c: Vec<_> = n.clips.iter().map(|c| (c.start, c.length)).collect();
            c.sort_unstable();
            c
        };
        let before = clips(&app);
        let files = ["/a b.wav", "/notes.txt", "/c.WAV"].map(String::from);
        app.drop_files(files.to_vec(), app.edit.lanes.left(), row.center().y);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(song.1.len(), 2, "{:?}", song.1);
        assert!(song.1[0].contains("\"/a b.wav\""), "{}", song.1[0]);
        let after = clips(&app);
        let new: Vec<_> = after.iter().filter(|c| !before.contains(c)).collect();
        assert_eq!(new.len(), 2, "{after:?}");
        assert_eq!(new[0].0 + new[0].1, new[1].0);
    }

    #[test]
    fn dropping_elsewhere_makes_tracks_and_hostile_drops_are_refused() {
        let (mut app, mut song, ctx) = at_rest();
        app.drop_files(vec!["/x.wav".into()], 600.0, 1e9);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert!(song.1[0].starts_with("track.import"), "{:?}", song.1);
        for (x, y) in [(f32::NAN, f32::NAN), (-1e30, 5.0), (f32::INFINITY, -1.0)] {
            app.drop_files(vec!["/x.wav".into()], x, y);
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        let before = song.1.len();
        app.drop_files(vec!["/x.exe".into()], 600.0, 200.0);
        app.drop_files(vec![], 600.0, 200.0);
        frame(&mut app, &mut song, &ctx, vec![]);
        assert_eq!(song.1.len(), before, "nothing but audio is brought in");
    }
}
