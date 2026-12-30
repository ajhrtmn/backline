//! Compare by ear in the window (ADR-0015, point 7): A, B or what's
//! different between them, in place of the song and from the same spot. The
//! shell renders the two sides and plays them (engine/src/SongHearing.h);
//! here is what's asked of it, and what it says.

use super::App;
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::{compare, quote};
pub use bl_dsp::deck::Hear;
use bl_model::ProjectSnapshot;
use bl_web::{NodeView, Song};
use egui::{vec2, CornerRadius, RichText, Stroke};

/// As high as a finger needs (BL-TCH-02).
const TALL: f32 = 30.0;

/// What the shell is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum HearAsk {
    /// The two songs to render: A and B.
    Pair(Box<[ProjectSnapshot; 2]>),
    Hear(Hear),
    /// As loud as each other, or as they are.
    Match(bool),
    /// Nothing is compared any more.
    Stop,
}

/// What a side is played without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Missing {
    /// Sounds whose files weren't found: silent.
    pub sounds: u32,
    /// Plugins that aren't on this computer: the sound goes past them.
    pub plugins: u32,
}

/// How it's going.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HearStatus {
    pub asked: Hear,
    /// What's asked for is what's heard right now.
    pub lit: bool,
    pub playing: bool,
    /// Both sides are rendered where the playhead is.
    pub ready: bool,
    /// Both are rendered from start to end.
    pub done: bool,
    /// The song has changed since: it's about to be rendered again.
    pub again: bool,
    pub matched: bool,
    /// How much louder B is than A, in tenths of a dB.
    pub louder_db: Option<i32>,
    /// What wasn't found, in A and in B.
    pub missing: [Missing; 2],
    /// What went wrong, or something to know: a sentence.
    pub said: String,
}

impl HearStatus {
    /// What there is to say about it, the most important first.
    fn words(&self) -> String {
        if !self.said.is_empty() {
            return self.said.clone();
        }
        if self.asked == Hear::Song {
            return "Tap A, B or Difference to hear it in place of the song.".into();
        }
        // One side can be there while the other is rendered again.
        if !self.ready && !self.lit {
            return "Getting this part ready. Until then you hear the song.".into();
        }
        if self.again {
            return "The song has changed, so it's being rendered again.".into();
        }
        for (m, side) in self.missing.iter().zip(["A", "B"]) {
            match (m.sounds, m.plugins) {
                (0, 0) => {}
                (1, _) => {
                    return format!("A sound's file is missing in {side}, so it's silent there.")
                }
                (0, 1) => {
                    return format!("A plugin in {side} isn't on this computer: played without it.")
                }
                (0, n) => {
                    return format!(
                        "{n} plugins in {side} aren't on this computer: played without."
                    )
                }
                (n, _) => return format!("{n} sounds' files are missing in {side}: silent there."),
            }
        }
        if !self.playing {
            return "Ready: press Play.".into();
        }
        if self.asked == Hear::Difference {
            return "Only what's different. Silence means nothing changed.".into();
        }
        let Some(db) = self.louder_db else {
            return String::new();
        };
        let by = f64::from(db.abs()) / 10.0;
        let (louder, other) = if db > 0 { ("B", "A") } else { ("A", "B") };
        match (db, self.matched) {
            (0, _) => "Both are as loud as each other.".into(),
            (_, true) => format!("{louder} is {by:.1} dB louder, so it's turned down to match."),
            (_, false) => format!("{louder} is {by:.1} dB louder than {other}."),
        }
    }
}

impl App {
    fn listen_to(&mut self, what: Hear) -> (String, bool) {
        if !self.saved.desktop {
            let why = "Backline in the browser has no sound yet: hear it in the desktop app";
            return (why.into(), true);
        }
        let Some(pair) = self.heard_pair() else {
            let why = "nothing is being compared: say what first (compare \"Mix 1\")";
            return (why.into(), true);
        };
        if what != Hear::Song && !self.hears {
            self.hears = true;
            self.hear_asks.push(HearAsk::Pair(pair));
        }
        self.hear_asks.push(HearAsk::Hear(what));
        self.hearing.asked = what;
        self.hearing.lit = false;
        self.hearing.said.clear();
        let said = match what {
            Hear::Song => "you hear the song".into(),
            Hear::Difference => "you hear what's different between the two".into(),
            side => {
                let names = self.comparing.as_ref().map(|c| c.names());
                let [a, b] = names.unwrap_or_default();
                let (side, name) = if side == Hear::A { ("A", a) } else { ("B", b) };
                format!("you hear {side}: {name}")
            }
        };
        (said, false)
    }

    /// `compare.listen`: `None` flips between the two.
    pub(super) fn compare_listen(&mut self, what: Option<Hear>) -> (String, bool) {
        let flipped = match self.hearing.asked {
            Hear::A => Hear::B,
            _ => Hear::A,
        };
        self.listen_to(what.unwrap_or(flipped))
    }

    pub(super) fn compare_match(&mut self, on: Option<bool>) -> (String, bool) {
        let on = on.unwrap_or(!self.hearing.matched);
        self.hearing.matched = on;
        self.hear_asks.push(HearAsk::Match(on));
        let said = match on {
            true => "A and B play as loud as each other",
            false => "A and B play as loud as they are",
        };
        (said.into(), false)
    }

    /// Hear the difference one plugin or setting makes: it's compared, and
    /// the song as it is comes first.
    pub(super) fn compare_without(&mut self, song: &mut dyn Song, what: &str) -> (String, bool) {
        let opened = self.compare(song, [what, "now"]);
        if opened.1 {
            return opened;
        }
        match self.listen_to(Hear::B) {
            // The list is still of use where there's no sound.
            (why, true) => (why, true),
            _ => (
                "B is the track as it is, and A without it: flip between them".into(),
                false,
            ),
        }
    }

    /// The two sides were chosen anew, or changed: so is what's rendered.
    pub(super) fn hear_again(&mut self) {
        if !self.hears {
            return;
        }
        if let Some(pair) = self.heard_pair() {
            self.hear_asks.push(HearAsk::Pair(pair));
        }
    }

    pub(super) fn stop_hearing(&mut self) {
        if std::mem::take(&mut self.hears) {
            self.hear_asks = vec![HearAsk::Stop];
        }
        self.hearing = HearStatus {
            matched: self.hearing.matched,
            ..HearStatus::default()
        };
    }

    fn heard_pair(&self) -> Option<Box<[ProjectSnapshot; 2]>> {
        let c = self.comparing.as_ref()?;
        let (sides, songs) = c.both();
        Some(Box::new(compare::heard(sides, songs)))
    }

    pub fn take_hear_asks(&mut self) -> Vec<HearAsk> {
        std::mem::take(&mut self.hear_asks)
    }

    /// The deck's word on it, before a frame.
    pub fn set_hearing(&mut self, s: HearStatus) {
        // Nothing asked of it yet, or something it hasn't heard of.
        if self.hears && self.hear_asks.is_empty() {
            self.hearing = s;
        }
    }

    /// What an explainer's topic is about here, if that's something to hear
    /// the difference of: the open plugin, or one on the selected track.
    pub(super) fn hear_line(&self, topic: &str) -> Option<String> {
        let (kind, setting) = match topic.split_once('.') {
            Some((k, s)) => (k, Some(s)),
            None => (topic, None),
        };
        let on = |n: &NodeView, only: Option<usize>| {
            let mut all = n.inserts.iter().enumerate();
            let is = |i: usize, k: &str, bypass: bool| {
                k == kind && !bypass && only.is_none_or(|o| o == i)
            };
            all.find(|(i, x)| is(*i, &x.kind, x.bypass)).map(|(i, _)| i)
        };
        let strip = |id: &str| self.view.strips().find(|n| n.id == id);
        let open = self.open_insert.as_ref();
        let open = open.and_then(|(id, slot)| {
            let n = strip(id)?;
            Some((n, on(n, Some(*slot))?))
        });
        let selected = || {
            let n = strip(self.edit.selected_track.as_deref()?)?;
            Some((n, on(n, None)?))
        };
        let (n, slot) = open.or_else(selected)?;
        // A section can be of several settings, or of none of the plugin's.
        let known = |s: &&str| {
            let spec = bl_dsp::spec(kind);
            spec.is_some_and(|x| x.params.iter().any(|p| p.id == *s))
        };
        let setting = setting.filter(known).map(quote).unwrap_or_default();
        let path = if n.kind == "master" {
            "master".into()
        } else {
            quote(&n.called)
        };
        let line = format!("compare.without {path} {} {setting}", slot + 1);
        Some(line.trim_end().to_owned())
    }

    /// The top of Compare: A, B and the difference, as wide as fingers need.
    pub(super) fn hear_controls(&self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let s = &self.hearing;
        let gap = t.gap(0);
        let wide = ui.available_width() - 2.0 * gap;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (what, name, word, part, tip) in [
                (
                    Hear::A,
                    "A",
                    "a",
                    0.27,
                    "Hear A in place of the song, from the same spot. Again for the song",
                ),
                (
                    Hear::B,
                    "B",
                    "b",
                    0.27,
                    "Hear B in place of the song, from the same spot. Again for the song",
                ),
                (
                    Hear::Difference,
                    "Difference",
                    "difference",
                    0.46,
                    "Hear only what's different: silence means nothing changed",
                ),
            ] {
                let on = s.asked == what;
                let lit = on && (s.lit || (s.ready && !s.playing));
                // Heard: filled. On its way: only outlined.
                let words = RichText::new(name).size(t.size(1));
                let b = egui::Button::new(match lit {
                    true => words.color(t.bg).strong(),
                    false => words.color(t.text),
                })
                .fill(if lit { t.accent } else { t.raise })
                .stroke(Stroke::new(
                    if on { 2.0 } else { 1.0 },
                    if on { t.accent } else { t.line },
                ))
                .corner_radius(CornerRadius::same(t.radius))
                .min_size(vec2(wide * part, TALL));
                let r = ui.add_enabled(self.saved.desktop, b);
                r.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Hear {name}"))
                });
                let r = r.on_hover_text(tip).on_disabled_hover_text(
                    "Backline in the browser has no sound yet: hear it in the desktop app",
                );
                if r.explains("song.hear").clicked() {
                    out.push(format!("compare.listen {}", if on { "off" } else { word }));
                }
            }
        });
        let small = |s: String| RichText::new(s).size(t.size(0)).color(t.muted);
        if !self.saved.desktop {
            ui.add(
                egui::Label::new(small(
                    "Hear them in the desktop app: there's no sound in the browser yet.".into(),
                ))
                .wrap(),
            );
            return;
        }
        let r = ui
            .add(
                egui::Button::selectable(s.matched, RichText::new("Same loudness").size(t.size(0)))
                    .min_size(vec2(0.0, TALL - 4.0)),
            )
            .on_hover_text("Turn the louder one down, so it doesn't win by being louder. The difference is never matched");
        if r.explains("song.hear").clicked() {
            let to = if s.matched { "off" } else { "on" };
            out.push(format!("compare.match {to}"));
        }
        ui.add(egui::Label::new(small(s.words())).wrap());
    }
}

#[cfg(test)]
#[path = "hearing_tests.rs"]
mod tests;
