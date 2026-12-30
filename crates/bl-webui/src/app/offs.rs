//! Plugins that are off on this computer (alpha piece 6): after a crash or a
//! hang, or because somebody switched them off. The slot says so and offers
//! it back, and a window lists them all. Which ones and why is the shell's to
//! say; the song isn't changed by any of it.

use super::mending::button;
use super::{quote, App};
use crate::explain::Explains;
use crate::theme::Theme;
use bl_dsp::HOSTED_PREFIX;
use egui::{vec2, RichText};

/// Most that are listed, and asks that wait for the shell.
const MOST: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Off {
    /// As songs name it: `ext:<format>:<name>`.
    kind: String,
    says: String,
}

#[derive(Default)]
pub(super) struct Offs {
    all: Vec<Off>,
    /// This run plays no plugins at all.
    safe: bool,
    open: bool,
    /// To switch off, or (true) to give back.
    turns: Vec<(String, bool)>,
}

const SAFE: &str = "This is a safe start: no plugins are on, and the sound device and the window are the standard ones.";

impl Offs {
    fn find(&self, kind: &str) -> Option<&Off> {
        self.all.iter().find(|o| o.kind.eq_ignore_ascii_case(kind))
    }

    /// Why a slot's plugin is off; `None` if it isn't.
    pub fn why(&self, kind: &str) -> Option<&str> {
        bl_dsp::hosted_id(kind)?;
        match self.find(kind) {
            Some(o) => Some(&o.says),
            None => self.safe.then_some(SAFE),
        }
    }

    /// What its slot says, and the way back.
    pub fn ask(&self, ui: &mut egui::Ui, t: &Theme, kind: &str, out: &mut Vec<String>) {
        let Some(why) = self.why(kind) else {
            return;
        };
        let words = format!("! {why} The sound passes through, and its settings are kept.");
        ui.label(RichText::new(words).size(t.size(0)).color(t.text));
        if !self.safe && button(ui, t, "Try it again", true) {
            out.push(format!("plugin.on {}", quote(kind)));
        }
    }
}

impl App {
    /// The shell's list, newest first: what each is (`VST3:Big Pad`) and why
    /// it's off. `shows` opens the window: it's news.
    pub fn set_plugins_off(
        &mut self,
        list: impl IntoIterator<Item = (String, String)>,
        safe: bool,
        shows: bool,
    ) {
        let one = |(host, says): (String, String)| Off {
            kind: format!("{HOSTED_PREFIX}{host}"),
            says: says.chars().filter(|c| !c.is_control()).take(400).collect(),
        };
        self.offs.all = list
            .into_iter()
            .take(MOST)
            .map(one)
            .filter(|o| bl_dsp::hosted_id(&o.kind).is_some())
            .collect();
        self.offs.safe = safe;
        self.offs.open |= shows;
    }

    pub fn take_plugin_turns(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.offs.turns)
    }

    pub(super) fn show_offs(&mut self, on: Option<bool>) -> (String, bool) {
        let o = &mut self.offs;
        o.open = on.unwrap_or(!o.open);
        let says = match (o.open, o.all.len(), o.safe) {
            (false, ..) => "The list of plugins that are off is closed".into(),
            (_, _, true) => SAFE.into(),
            (_, 0, _) => "No plugins are off".into(),
            (_, 1, _) => "1 plugin is off".into(),
            (_, n, _) => format!("{n} plugins are off"),
        };
        (says, false)
    }

    /// `plugin.on` and `plugin.off`: by its id in songs, or its name.
    pub(super) fn turn_plugin(&mut self, plugin: &str, on: bool) -> (String, bool) {
        if self.offs.safe {
            return (
                format!("{SAFE} Close Backline and open it as usual first."),
                true,
            );
        }
        let is = |kind: &str| {
            kind.eq_ignore_ascii_case(plugin)
                || bl_dsp::hosted_id(kind).is_some_and(|i| i.name.eq_ignore_ascii_case(plugin))
        };
        let off: Vec<&str> = self
            .offs
            .all
            .iter()
            .map(|o| &*o.kind)
            .filter(|k| is(k))
            .collect();
        let here = self.installed_plugins.iter().map(|p| &*p.kind);
        let mut found: Vec<&str> = if on {
            off
        } else {
            here.filter(|k| is(k) && self.offs.find(k).is_none())
                .collect()
        };
        found.sort_unstable();
        found.dedup();
        let word = if on { "off" } else { "on" };
        let kind = match found.as_slice() {
            [] => {
                return (
                    format!("there's no plugin \"{plugin}\" that's {word} here"),
                    true,
                )
            }
            [one] => (*one).to_owned(),
            [a, b, ..] => return (format!("which one: \"{a}\" or \"{b}\"?"), true),
        };
        let name = bl_dsp::hosted_id(&kind)
            .map_or(plugin, |i| i.name)
            .to_owned();
        if self.offs.turns.len() < MOST {
            let host = kind.strip_prefix(HOSTED_PREFIX).unwrap_or(&kind);
            self.offs.turns.push((host.to_owned(), on));
        }
        let says = match on {
            true => format!("{name} is on again. If it goes wrong, it's switched off once more"),
            false => format!("{name} is off on this computer. Its settings stay in the song"),
        };
        (says, false)
    }

    pub(super) fn offs_window(&mut self, ctx: &egui::Context, commands: &mut Vec<String>) {
        if !self.offs.open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let wide = 440.0f32.min(screen.width() - 32.0).max(120.0);
        let tall = (screen.height() - 140.0).max(120.0);
        let mut open = true;
        let offs = &self.offs;
        egui::Window::new("Plugins that are off")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(screen.center_top() + vec2(-wide / 2.0, 70.0))
            .show(ctx, |ui| {
                ui.set_width(wide);
                egui::ScrollArea::vertical().max_height(tall).show(ui, |ui| {
                    let says = match (offs.safe, offs.all.is_empty()) {
                        (true, _) => format!("{SAFE} To get them back, close Backline and open it as usual."),
                        (_, true) => "None: every plugin that's here plays.".into(),
                        _ => "Your song is whole. Where these are, the sound passes through, and their settings are kept.".into(),
                    };
                    ui.label(RichText::new(says).color(t.text)).explains("plugins.off");
                    for o in &offs.all {
                        ui.separator();
                        ui.label(RichText::new(bl_privacy::redact(&o.says)).color(t.text));
                        if !offs.safe && button(ui, &t, "Try it again", true) {
                            commands.push(format!("plugin.on {}", quote(&o.kind)));
                        }
                    }
                });
            });
        self.offs.open = open;
    }
}

#[cfg(test)]
#[path = "offs_tests.rs"]
mod tests;
