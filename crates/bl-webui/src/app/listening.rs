//! The listening level (alpha piece 2): how loud you hear everything. It's
//! this computer's, not the song's: the mix, the meters and every export are
//! the same whatever it says. In the bar: what it is, with a fader behind it,
//! and four levels of your own; a tap goes to one, a hold keeps the level you
//! hear on it. A sound output that's new here starts 20 dB down.

use super::App;
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::{ListenAsk, ListeningLevel, LISTENING_BUTTONS};
use egui::containers::menu;
use egui::{vec2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind};

/// A new output starts here, in tenths of a dB.
const NEW_OUTPUT: i32 = -200;
/// A button held this long keeps the level, in seconds.
const HOLD: f64 = 0.6;
/// Outputs it remembers having played on.
const MOST_KNOWN: usize = 64;

pub struct Listening {
    level: ListeningLevel,
    before: ListeningLevel,
    buttons: [ListeningLevel; LISTENING_BUTTONS],
    /// The outputs that have been used, by a number made of their names.
    known: Vec<u64>,
    /// The same as it's kept: `prefs` is asked for twice a frame.
    known_line: String,
    /// Since when a button is held; NaN once it has done what a hold does.
    held: Option<(usize, f64)>,
    /// There's no room for them in the bar: they're with the fader.
    pub(super) buttons_inside: bool,
    /// Hear yourself through the computer's own speakers.
    pub on_speakers: bool,
}

impl Default for Listening {
    fn default() -> Self {
        Listening {
            level: Some(0),
            before: Some(NEW_OUTPUT),
            buttons: [Some(0), Some(-100), Some(-200), None],
            known: Vec::new(),
            known_line: String::new(),
            held: None,
            buttons_inside: false,
            on_speakers: false,
        }
    }
}

fn words(level: ListeningLevel) -> String {
    match level {
        None => "Off".into(),
        Some(t) if t % 10 == 0 => format!("{}", t / 10),
        Some(t) => format!("{:.1}", f64::from(t) / 10.0),
    }
}

fn with_unit(level: ListeningLevel) -> String {
    match level {
        None => "Off".into(),
        some => format!("{} dB", words(some)),
    }
}

fn parse(s: &str) -> Option<ListeningLevel> {
    let s = s.trim();
    if s == "off" {
        return Some(None);
    }
    let t = s.parse::<i32>().ok()?;
    (-600..=0).contains(&t).then_some(Some(t))
}

fn kept(level: ListeningLevel) -> String {
    level.map_or("off".into(), |t| t.to_string())
}

/// Which output it is, without keeping its name (FNV-1a).
fn number_of(driver: &str, output: &str) -> u64 {
    let bytes = driver.bytes().chain([0]).chain(output.bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl Listening {
    /// As a linear gain, 0 to 1.
    pub fn gain(&self) -> f32 {
        self.level
            .map_or(0.0, |t| 10f64.powf(f64::from(t) / 200.0) as f32)
    }

    /// In words, unless you hear it as it is.
    pub(super) fn turned_down(&self) -> Option<String> {
        (self.level != Some(0)).then(|| with_unit(self.level))
    }

    /// What its buttons say, for how wide the group is: they're all as wide.
    pub(super) fn bar_words(&self) -> bool {
        self.level == Some(0)
    }

    fn go(&mut self, to: ListeningLevel) {
        if to != self.level {
            self.before = std::mem::replace(&mut self.level, to);
        }
    }

    pub(super) fn ask(&mut self, ask: ListenAsk) -> (String, bool) {
        match ask {
            ListenAsk::Where => {}
            ListenAsk::To(level) => self.go(level),
            ListenAsk::Back => self.go(self.before),
            ListenAsk::Button(n) => match self.buttons.get(n) {
                Some(&level) => self.go(level),
                None => return ("there's no such button".into(), true),
            },
            ListenAsk::Save(n, level) => {
                let level = level.unwrap_or(self.level);
                let Some(b) = self.buttons.get_mut(n) else {
                    return ("there's no such button".into(), true);
                };
                let was = std::mem::replace(b, level);
                let said = format!(
                    "listening level {} is {} now; it was {}",
                    n + 1,
                    with_unit(level),
                    with_unit(was)
                );
                return (said, false);
            }
            ListenAsk::OnSpeakers(on) => {
                self.on_speakers = on.unwrap_or(!self.on_speakers);
                let said = if self.on_speakers {
                    "you hear yourself through the computer's speakers too: turn them down if it howls"
                } else {
                    "you don't hear yourself through the computer's speakers while you record"
                };
                return (said.into(), false);
            }
        }
        let said = match self.level {
            Some(0) => "you hear the mix as it is".to_owned(),
            None => "you hear nothing now; the mix, its meters and exports stay as they are".into(),
            level => format!(
                "you hear everything at {}; the mix, its meters and exports stay as they are",
                with_unit(level)
            ),
        };
        (said, false)
    }

    /// The sound goes out here now. What to say if that's for the first time.
    pub(super) fn plays_on(&mut self, driver: &str, output: &str) -> Option<String> {
        if output.is_empty() {
            return None;
        }
        let number = number_of(driver, output);
        if self.known.contains(&number) {
            return None;
        }
        self.known.push(number);
        if self.known.len() > MOST_KNOWN {
            self.known.remove(0);
        }
        self.write_known();
        if self.level.is_none_or(|t| t <= NEW_OUTPUT) {
            return None;
        }
        self.go(Some(NEW_OUTPUT));
        Some(
            "This sound output is new here, so you hear it 20 dB down, to be safe. Turn it up \
             with LISTEN in the bar: 0 is the mix as it is."
                .into(),
        )
    }

    fn write_known(&mut self) {
        let known: Vec<String> = self.known.iter().map(|k| format!("{k:x}")).collect();
        self.known_line = known.join(",");
    }

    pub(super) fn prefs(&self) -> String {
        let buttons = self.buttons.map(kept).join(",");
        format!(
            "listen={}\nlisten_before={}\nlisten_buttons={buttons}\nlisten_known={}\nlisten_speakers={}\n",
            kept(self.level),
            kept(self.before),
            self.known_line,
            self.on_speakers
        )
    }

    /// One line of [`Listening::prefs`]; what's damaged is skipped.
    pub(super) fn apply(&mut self, key: &str, value: &str) {
        match key {
            "listen" => self.level = parse(value).unwrap_or(self.level),
            "listen_before" => self.before = parse(value).unwrap_or(self.before),
            "listen_buttons" => {
                for (b, v) in self.buttons.iter_mut().zip(value.split(',')) {
                    *b = parse(v).unwrap_or(*b);
                }
            }
            "listen_known" => {
                self.known = value
                    .split(',')
                    .filter_map(|v| u64::from_str_radix(v.trim(), 16).ok())
                    .take(MOST_KNOWN)
                    .collect();
                self.write_known();
            }
            "listen_speakers" => {
                self.on_speakers = value.trim().parse().unwrap_or(self.on_speakers);
            }
            _ => {}
        }
    }
}

impl App {
    /// LISTEN in the bar: the level, with a fader behind it.
    pub(super) fn listening_group(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        if self.transport.state().is_none() {
            return;
        }
        let down = self.listening.level != Some(0);
        super::bar::readout_box(ui, t, "LISTEN", |ui| {
            ui.spacing_mut().button_padding = vec2(2.0, 0.0);
            ui.spacing_mut().interact_size.y = 0.0;
            // As wide as the widest, so the bar stays where it is.
            ui.set_min_width(38.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let colour = if down { t.solo } else { t.accent };
            let text = RichText::new(words(self.listening.level)).monospace();
            let config = menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let button = menu::MenuButton::new(text.color(colour)).config(config);
            button.ui(ui, |ui| self.listening_fader(ui, t, out)).0
        })
        .on_hover_text("How loud you hear it. The mix, its meters and exports stay as they are")
        .explains("song.listening");
    }

    /// Four levels of your own, beside it.
    pub(super) fn listening_buttons(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        out: &mut Vec<String>,
    ) {
        if self.transport.state().is_none() {
            return;
        }
        ui.spacing_mut().item_spacing.x = 0.0;
        for n in 0..LISTENING_BUTTONS {
            self.listening_button(ui, t, n, out);
        }
    }

    fn listening_fader(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let was = self.listening.level;
        let mut db = was.map_or(f64::NEG_INFINITY, |t| f64::from(t) / 10.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(with_unit(was)).monospace());
            let id = ui.scope_id().with("listening-level");
            let f = crate::fader::fader(ui, t, id, &mut db, 200.0);
            let l = &mut self.listening;
            if f.response.drag_started() {
                // The whole move is one: back goes to where it was.
                l.before = was;
            }
            let level = (db >= -60.0).then(|| (db.min(0.0) * 10.0).round() as i32);
            if f.response.dragged() {
                l.level = level;
            } else if level != was {
                l.go(level);
            }
        });
        if self.listening.buttons_inside {
            ui.horizontal(|ui| self.listening_buttons(ui, t, out));
        }
    }

    fn listening_button(&mut self, ui: &mut egui::Ui, t: &Theme, n: usize, out: &mut Vec<String>) {
        let l = &mut self.listening;
        let level = l.buttons[n];
        let on = level == l.level;
        let (rect, r) = ui.allocate_exact_size(vec2(28.0, 30.0), Sense::click());
        r.widget_info(|| {
            let name = format!("Listen at {}", with_unit(level));
            egui::WidgetInfo::selected(egui::Role::Button, true, on, name)
        });
        let now = ui.input(|i| i.time);
        let mut held_for = 0.0;
        if r.is_pointer_button_down_on() {
            let since = match l.held {
                Some((which, since)) if which == n => since,
                _ => now,
            };
            l.held = Some((n, since));
            // Nothing to keep where it already is.
            if !on && !since.is_nan() {
                held_for = ((now - since) / HOLD).clamp(0.0, 1.0);
                if held_for >= 1.0 {
                    l.held = Some((n, f64::NAN));
                    out.push(format!("listening.save {}", n + 1));
                }
                ui.ctx().request_repaint();
            }
        } else if let Some((_, since)) = l.held.take_if(|h| h.0 == n) {
            if r.clicked() && !since.is_nan() {
                out.push(format!("listening.button {}", n + 1));
            }
        } else if r.clicked() {
            // By the keyboard, or by a screen reader.
            out.push(format!("listening.button {}", n + 1));
        }
        let g = ui.painter();
        let round = CornerRadius::same(4);
        let fill = if on {
            t.accent_deep
        } else if r.hovered() {
            t.bg
        } else {
            Color32::TRANSPARENT
        };
        g.rect_filled(rect, round, fill);
        if !on {
            g.rect_stroke(rect, round, Stroke::new(1.0, t.line), StrokeKind::Inside);
        }
        if held_for > 0.15 {
            // It fills while it's held: full is kept.
            let to = rect.left() + rect.width() * held_for as f32;
            let bar = Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 4.0),
                egui::pos2(to, rect.bottom()),
            );
            g.rect_filled(bar, CornerRadius::ZERO, t.accent_bright);
        }
        let ink = if on || r.hovered() { t.text } else { t.muted };
        let font = FontId::monospace(t.size(0));
        g.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            words(level),
            font,
            ink,
        );
        if r.has_focus() {
            let ring = Stroke::new(2.0, t.accent_bright);
            g.rect_stroke(rect, round, ring, StrokeKind::Outside);
        }
        r.on_hover_text(format!(
            "Listen at {} (Alt+{}). Hold it to keep the level you hear now on it",
            with_unit(level),
            n + 1
        ))
        .explains("song.listening");
    }
}

#[cfg(test)]
#[path = "listening_tests.rs"]
mod tests;
