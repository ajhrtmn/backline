//! Two windows for when it's silent (alpha piece 4). "Why can't I hear
//! this?" has every reason a track is quiet at the playhead, each with its
//! fix. "No sound" is the whole way from the device to the song, with a test
//! tone. What they say and run is `bl_commands::why`'s; it's worked out again
//! only when something it depends on changed.

use super::mending::button;
use super::App;
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::mend::{Fix, Row};
use bl_commands::why::{self, Sheet, Speakers, Step};
use bl_commands::SoundAsk;
use bl_model::NodeId;
use bl_web::Song;
use egui::{vec2, RichText};

/// Most rows that are drawn: a stack of hundreds may have as many reasons.
const MOST: usize = 50;

#[derive(Default)]
pub struct Sounding {
    /// The track that's asked about.
    track: Option<NodeId>,
    sheet: Option<Sheet>,
    check: bool,
    steps: Vec<Step>,
    /// What the steps were worked out from.
    from: Speakers,
    heard: Option<bool>,
    /// The playhead they're about.
    at: i64,
    stale: bool,
    /// What the last fix said, if it was refused.
    refused: Option<String>,
}

impl Sounding {
    /// Something in the song or the window changed.
    pub fn changed(&mut self) {
        self.stale = true;
    }

    fn open(&self) -> bool {
        self.check || self.track.is_some()
    }

    /// The reasons that are shown.
    #[cfg(test)]
    fn shows(&self) -> usize {
        self.sheet.as_ref().map_or(0, |s| s.rows.len())
    }
}

fn fix(ui: &mut egui::Ui, t: &Theme, f: &Fix, first: bool, out: &mut Vec<String>) {
    ui.horizontal_wrapped(|ui| {
        if button(ui, t, &bl_privacy::redact(&f.label), first) {
            out.push(f.line.clone());
        }
        if !f.tells.is_empty() {
            ui.label(RichText::new(&f.tells).size(t.size(0)).color(t.muted));
        }
    });
}

fn rows(ui: &mut egui::Ui, t: &Theme, all: &[Row], out: &mut Vec<String>) {
    for r in all.iter().take(MOST) {
        ui.add_space(t.gap(0));
        ui.label(RichText::new(bl_privacy::redact(&r.says)).color(t.text));
        for (i, f) in r.fixes.iter().enumerate() {
            fix(ui, t, f, i == 0, out);
        }
        ui.separator();
    }
    if all.len() > MOST {
        let more = format!("and {} more", all.len() - MOST);
        ui.label(RichText::new(more).color(t.muted));
    }
}

fn why_body(ui: &mut egui::Ui, t: &Theme, s: &Sheet, out: &mut Vec<String>) {
    let says = RichText::new(bl_privacy::redact(&s.says())).color(t.text);
    ui.label(says.strong()).explains("mixer.silence");
    ui.separator();
    rows(ui, t, &s.rows, out);
    rows(ui, t, &s.maybe, out);
    if s.rows.is_empty() {
        ui.add_space(t.gap(0));
        let after = "Still silent? Then it's after the song: the device, LISTEN or the speakers.";
        ui.label(RichText::new(after).color(t.muted));
        if button(ui, t, "No sound?", s.maybe.is_empty()) {
            out.push("sound.check on".into());
        }
    }
}

fn check_body(ui: &mut egui::Ui, t: &Theme, all: &[Step], out: &mut Vec<String>) {
    ui.label(RichText::new(why::walked(all)).color(t.text).strong())
        .explains("song.nosound");
    ui.separator();
    // The first that isn't fine is the one to do next.
    let next = all.iter().position(|s| s.fine != Some(true));
    for (i, s) in all.iter().take(MOST).enumerate() {
        ui.add_space(t.gap(0));
        let (mark, colour) = match s.fine {
            Some(true) => ("OK", t.muted),
            Some(false) => ("!", t.text),
            None => ("?", t.text),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(mark).color(colour).strong());
            ui.label(RichText::new(bl_privacy::redact(&s.says)).color(colour));
        });
        for (k, f) in s.fixes.iter().enumerate() {
            fix(ui, t, f, k == 0 && next == Some(i), out);
        }
    }
}

impl App {
    fn speakers(&self) -> Speakers {
        let a = &self.audio;
        Speakers {
            ours: self.saved.desktop,
            output: a.output.clone(),
            rate: a.rate,
            outputs: a.outputs.clone(),
            error: a.error.clone(),
            turned_down: self.listening.turned_down(),
            heard: self.sounding.heard,
            playing: self.transport.playing(),
        }
    }

    /// `track.why`: every reason, in a window that stays while you mend.
    pub(super) fn show_why(&mut self, song: &dyn Song, track: &str) -> (String, bool) {
        let id = match self.track_called(track) {
            Ok(n) => n.id.clone(),
            Err(e) => return (e, true),
        };
        let Some(s) = song.now() else {
            return ("there's no song here to look at".into(), true);
        };
        let walk = s.walk();
        let node = walk.iter().find(|(_, n)| n.id.to_string() == id);
        let Some(node) = node.map(|(_, n)| n.id) else {
            return (format!("there's no track \"{track}\""), true);
        };
        self.sounding.track = Some(node);
        // One at a time: the other would lie behind it.
        self.sounding.check = false;
        self.sounding.refused = None;
        self.look_for_silence(song);
        let sheet = self.sounding.sheet.as_ref();
        (sheet.map_or(String::new(), Sheet::says), false)
    }

    pub(super) fn sound_check(&mut self, ask: SoundAsk) -> (String, bool) {
        let s = &mut self.sounding;
        s.stale = true;
        s.refused = None;
        match ask {
            SoundAsk::Heard(yes) => {
                s.heard = Some(yes);
                let word = if yes { "heard" } else { "not heard" };
                (format!("the test tone was {word}"), false)
            }
            SoundAsk::Show(on) => {
                s.check = on.unwrap_or(!s.check);
                s.track = None;
                s.heard = None;
                let word = if s.check { "open" } else { "closed" };
                (format!("\"No sound\" is {word}"), false)
            }
        }
    }

    fn look_for_silence(&mut self, song: &dyn Song) {
        let from = self.speakers();
        let at = self.transport.position();
        let lost = |sound: &str| song.is_lost(sound);
        let now = song.now();
        let s = &mut self.sounding;
        s.stale = false;
        s.at = at;
        s.sheet = match (&now, s.track) {
            (Some(now), Some(id)) => why::sheet(now, id, at, &lost),
            _ => None,
        };
        // The track was deleted, or another song is open.
        if s.sheet.is_none() {
            s.track = None;
        }
        s.steps = match &now {
            Some(now) if s.check => why::walk(&from, now, at, &lost),
            _ => Vec::new(),
        };
        s.from = from;
    }

    /// Whether what's shown may not be so any more. The playhead counts once
    /// it stands still: while it plays, asking again is a fix or a tap away.
    fn silence_is_old(&mut self) -> bool {
        let playing = self.transport.playing();
        let now = self.speakers();
        let s = &mut self.sounding;
        if s.from.output != now.output {
            // Nobody heard a tone on this one.
            s.heard = None;
        }
        s.stale || s.from != now || !playing && s.at != self.transport.position()
    }

    pub(super) fn sounding_windows(
        &mut self,
        ctx: &egui::Context,
        song: &dyn Song,
        commands: &mut Vec<String>,
    ) {
        if !self.sounding.open() {
            // All it held goes with it.
            if self.sounding.sheet.is_some() || !self.sounding.steps.is_empty() {
                self.sounding = Sounding::default();
            }
            return;
        }
        if self.silence_is_old() {
            self.look_for_silence(song);
        }
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let wide = 440.0f32.min(screen.width() - 32.0).max(120.0);
        let tall = (screen.height() - 140.0).max(120.0);
        let mut open = true;
        let mut out = Vec::new();
        let title = match self.sounding.check {
            true => "No sound?",
            false => "Why can't I hear this?",
        };
        let s = &self.sounding;
        egui::Window::new(title)
            .id(egui::Id::unique("sounding"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(screen.center_top() + vec2(-wide / 2.0, 70.0))
            .show(ctx, |ui| {
                ui.set_width(wide);
                egui::ScrollArea::vertical()
                    .max_height(tall)
                    .show(ui, |ui| {
                        match &s.sheet {
                            Some(sheet) => why_body(ui, &t, sheet, &mut out),
                            None => check_body(ui, &t, &s.steps, &mut out),
                        }
                        if let Some(why) = &s.refused {
                            ui.label(RichText::new(bl_privacy::redact(why)).color(t.text));
                        }
                    });
            });
        if !open {
            self.sounding = Sounding::default();
        }
        commands.extend(out);
    }
}

#[cfg(test)]
#[path = "sounding_tests.rs"]
mod tests;
