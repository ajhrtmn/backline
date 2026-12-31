//! Capture: what was just played is kept though nobody pressed Record.
//! Notes are the window's own ([`crate::live`]); sound is in the shell's
//! hands, which says how much of it there is.

use super::App;
use crate::theme::Theme;
use bl_model::Input;
use egui::RichText;

/// Minutes, until somebody chooses.
const USUAL: u32 = 5;
/// What an input takes of memory, in MB a minute at 48 kHz: played, and at most.
const MB: (f64, f64) = (5.1, 8.7);

pub(super) struct Keeping {
    /// How far back it goes, in minutes; 0: it doesn't listen.
    pub minutes: u32,
    /// What the shell holds now: seconds, and bytes.
    held: (f64, u64),
}

impl Default for Keeping {
    fn default() -> Self {
        Keeping {
            minutes: USUAL,
            held: (0.0, 0),
        }
    }
}

/// "4:05"
fn long(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl App {
    /// The shell: how much sound of the armed tracks it holds (seconds, bytes).
    pub fn set_kept(&mut self, seconds: f64, bytes: u64) {
        self.keeping.held = (seconds, bytes);
    }

    /// For the shell: how many minutes to keep, 0 for none.
    pub fn kept_minutes(&self) -> u32 {
        self.keeping.minutes
    }

    fn hears_sound(&self) -> bool {
        let none = Input::None.to_string();
        let armed = |n: &bl_web::NodeView| n.armed && n.kind == "audio_track" && n.input != none;
        self.view.nodes.iter().any(armed)
    }

    /// `capture`: the command that makes a clip of the notes that were
    /// played, and the shell is asked for the sound.
    pub(super) fn capture(&mut self) -> Result<Option<String>, String> {
        let notes = self.live.capture_line(&self.view.tempo, self.edit.cursor);
        let sound = self.keeping.minutes > 0 && self.hears_sound();
        if sound {
            self.transport.capture(self.edit.cursor.max(0));
        }
        match notes {
            Ok(line) => Ok(Some(line)),
            Err(_) if sound => Ok(None),
            Err(why) if self.live.on() => Err(why),
            Err(_) if self.hears_sound() => Err(
                "Backline isn't listening unless it records: capture.keep 5 changes that".into(),
            ),
            Err(_) => Err(
                "Arm an audio track, or select an instrument track, and play something first"
                    .into(),
            ),
        }
    }

    pub(super) fn keep_minutes(&mut self, minutes: Option<u32>) -> String {
        self.keeping.minutes = minutes.unwrap_or(self.keeping.minutes);
        self.keeping_words()
    }

    fn keeping_words(&self) -> String {
        match self.keeping.minutes {
            0 => "What you play is only kept when you record it".into(),
            m => {
                let mb = |each: f64| (f64::from(m) * each).ceil();
                format!(
                    "The last {m} minute{} you play into an armed track can be kept with Capture. \
                     In memory only: about {} MB an input, {} at most, and gone when it's disarmed",
                    if m == 1 { "" } else { "s" },
                    mb(MB.0),
                    mb(MB.1),
                )
            }
        }
    }

    /// The button, wherever there's something it could keep.
    pub(super) fn capture_button(&self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let sound = self.keeping.minutes > 0 && self.hears_sound();
        if !sound && !self.live.on() && !self.live.has_played() {
            return;
        }
        let mut says =
            "Keep what you just played though you didn't record (capture). Again: the one before"
                .to_owned();
        let (seconds, bytes) = self.keeping.held;
        if sound && seconds >= 1.0 {
            says += &format!(
                "\n{} of sound in memory, {:.0} MB",
                long(seconds),
                bytes as f64 / 1e6
            );
        }
        if ui.button("Capture").on_hover_text(says).clicked() {
            out.push("capture".into());
        }
    }

    pub(super) fn keeping_setting(&self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let name = |m: u32| match m {
            0 => "Off".to_owned(),
            1 => "1 minute".to_owned(),
            m => format!("{m} minutes"),
        };
        egui::ComboBox::from_label("Remember what I play into armed tracks")
            .selected_text(name(self.keeping.minutes))
            .show_ui(ui, |ui| {
                for m in [0, 1, 2, 5, 10, 20, 30, 60] {
                    let on = m == self.keeping.minutes;
                    if ui.selectable_label(on, name(m)).clicked() && !on {
                        out.push(match m {
                            0 => "capture.keep off".into(),
                            m => format!("capture.keep {m}"),
                        });
                    }
                }
            });
        ui.label(
            RichText::new(self.keeping_words())
                .size(t.size(1))
                .color(t.muted),
        );
    }
}
