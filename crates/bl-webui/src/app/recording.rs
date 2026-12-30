//! What Backline says while you record, before it's too late (alpha piece 5):
//! nothing is coming in, the disk is nearly full, it's too loud. The words
//! come from the shell, by the rule in `bl_record::watch`; here they stand at
//! the window's foot for as long as they're true. They take no click from
//! what's under them but on their own button, never stop anything, and are
//! nowhere near Record.

use super::App;
use crate::theme::Theme;
use egui::{Align2, RichText};

/// As many as are shown at once: the most urgent come first.
const SHOWN: usize = 2;
const MOST: usize = 16;
const LONGEST: usize = 300;

/// One thing to say, what to do about it, and the command that does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Word {
    pub says: String,
    pub tells: String,
    pub label: String,
    pub line: String,
}

#[derive(Debug, Default)]
pub struct Recording {
    words: Vec<Word>,
    /// How much fits on the disk, for the Record button.
    room: String,
}

fn short(s: String) -> String {
    let kept = s.chars().filter(|c| !c.is_control()).take(LONGEST);
    kept.collect()
}

impl App {
    /// True when something else is to be drawn.
    pub fn set_recording_words(&mut self, words: Vec<Word>) -> bool {
        let words: Vec<Word> = words
            .into_iter()
            .take(MOST)
            .map(|w| Word {
                says: short(w.says),
                tells: short(w.tells),
                label: short(w.label),
                line: w.line,
            })
            .collect();
        let new = words != self.recording.words;
        self.recording.words = words;
        new
    }

    pub fn set_recording_room(&mut self, room: String) {
        self.recording.room = short(room);
    }

    /// For the Record button: "Record (R)", and how much fits.
    pub(super) fn record_hint(&self) -> String {
        match self.recording.room.as_str() {
            "" => "Record (R)".into(),
            room => format!("Record (R)\n{room}"),
        }
    }

    pub(super) fn recording_words(&self, ctx: &egui::Context, out: &mut Vec<String>) {
        let words = &self.recording.words;
        if words.is_empty() {
            return;
        }
        let t: &Theme = &self.theme;
        let screen = ctx.content_rect();
        let wide = 520.0f32.min(screen.width() - 16.0).max(120.0);
        // Over the command bar, where Backline's other words are.
        let up = if self.panes.command { -44.0 } else { -8.0 };
        egui::Area::new(egui::Id::unique("recording words"))
            .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, up))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(wide);
                    for w in words.iter().take(SHOWN) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("!").color(t.clip).strong());
                            ui.label(
                                RichText::new(bl_privacy::redact(&w.says))
                                    .color(t.text)
                                    .strong(),
                            );
                            ui.label(RichText::new(bl_privacy::redact(&w.tells)).color(t.muted));
                            if !w.line.is_empty() && super::mending::button(ui, t, &w.label, true) {
                                out.push(w.line.clone());
                            }
                        });
                    }
                    if words.len() > SHOWN {
                        let more = format!("and {} more", words.len() - SHOWN);
                        ui.label(RichText::new(more).size(t.size(0)).color(t.muted));
                    }
                });
            });
    }
}

#[cfg(test)]
#[path = "recording_tests.rs"]
mod tests;
