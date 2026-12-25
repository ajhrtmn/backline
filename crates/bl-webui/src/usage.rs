//! How busy the processor and the memory are, as two small bars in the
//! transport bar (plan §2q): the audio load with its peak held and a mark
//! for dropouts that stays until it's clicked, and Backline's memory against
//! the computer's.
//!
//! The shell reads the numbers off the drawing thread and hands them over
//! with [`Usage::set_load`] and [`Usage::set_memory`], which say whether
//! anything on screen would look different. Only then is a frame drawn, so
//! an idle window stays idle.

use crate::theme::Theme;
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Sense, Stroke};
use std::collections::VecDeque;

/// How long a peak is held, in readings: ten seconds of ten a second.
const HELD: usize = 100;
/// How long the bars are.
const BAR: f32 = 48.0;
/// Room for the words before them, and for the marks after.
const NAME: f32 = 26.0;
const MARK: f32 = 30.0;
pub(crate) const WIDE: f32 = NAME + BAR + MARK;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Memory {
    used: u64,
    total: u64,
    short: bool,
}

/// Everything the drawing depends on, in whole points.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Look {
    load: u16,
    peak: u16,
    memory: u16,
    short: bool,
    dropouts: u64,
    /// While the pointer is on it.
    words: Option<String>,
}

#[derive(Debug, Default)]
pub struct Usage {
    load: f32,
    /// The hardest block of each reading, the newest last.
    worst: VecDeque<f32>,
    playing: bool,
    /// Dropouts since Backline started, and how many had been seen when the
    /// mark was last clicked.
    dropouts: u64,
    seen: u64,
    memory: Option<Memory>,
    pub(crate) hidden: bool,
    hovered: bool,
    look: Look,
}

fn share(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, 9.99)
    } else {
        0.0
    }
}

fn points(share: f32) -> u16 {
    (share.clamp(0.0, 1.0) * BAR).round() as u16
}

/// "3.1", "0.4", "128": gigabytes as people say them.
fn gigabytes(bytes: u64) -> String {
    let g = bytes as f64 / (1u64 << 30) as f64;
    if g < 100.0 {
        let s = format!("{g:.1}");
        s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
    } else {
        format!("{g:.0}")
    }
}

impl Usage {
    /// The audio load now and in its hardest block since the last reading
    /// (1 is all the time there is), the dropouts so far, and whether the
    /// song plays. True when the bars would look different.
    pub fn set_load(&mut self, load: f32, worst: f32, dropouts: u64, playing: bool) -> bool {
        if playing && !self.playing {
            self.worst.clear();
        }
        self.playing = playing;
        self.load = if playing { share(load) } else { 0.0 };
        if playing {
            if self.worst.len() >= HELD {
                self.worst.pop_front();
            }
            self.worst.push_back(share(worst).max(self.load));
        }
        if dropouts < self.dropouts {
            // Counted from nothing again: those seen are no longer in it.
            self.seen = 0;
        }
        self.dropouts = dropouts;
        self.changed()
    }

    /// Backline's memory and the computer's, in bytes, and whether the
    /// computer is running short. True when the bars would look different.
    pub fn set_memory(&mut self, used: u64, total: u64, short: bool) -> bool {
        self.memory = (total > 0).then_some(Memory { used, total, short });
        self.changed()
    }

    fn changed(&mut self) -> bool {
        let now = self.now();
        // Hidden, only a dropout can show, in the bar's More.
        let differs = now != self.look && !self.hidden;
        self.look = now;
        differs
    }

    fn now(&self) -> Look {
        let of = |m: Memory| (m.used as f64 / m.total as f64) as f32;
        Look {
            load: points(self.load),
            peak: points(self.peak()),
            // Never nothing: Backline is there.
            memory: self.memory.map_or(0, |m| points(of(m)).max(1)),
            short: self.short(),
            dropouts: self.missed(),
            words: self.hovered.then(|| self.words()),
        }
    }

    /// Switched off in the View menu.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    pub fn peak(&self) -> f32 {
        self.worst.iter().copied().fold(0.0, f32::max)
    }

    /// Dropouts since the mark was last clicked.
    pub fn missed(&self) -> u64 {
        self.dropouts.saturating_sub(self.seen)
    }

    pub fn short(&self) -> bool {
        self.memory.is_some_and(|m| m.short)
    }

    pub fn clear(&mut self) {
        self.seen = self.dropouts;
        self.worst.clear();
    }

    /// The numbers in words.
    pub fn words(&self) -> String {
        let percent = |x: f32| match (x * 100.0).round() {
            p if p > 100.0 => "over 100%".to_owned(),
            p => format!("{p:.0}%"),
        };
        let mut s = match (self.playing, self.worst.is_empty()) {
            (true, _) => format!(
                "Audio {}, peak {}.",
                percent(self.load),
                percent(self.peak())
            ),
            (false, false) => format!("Audio stopped, peak {}.", percent(self.peak())),
            (false, true) => "Audio stopped.".to_owned(),
        };
        if let Some(m) = self.memory {
            s += &format!(
                " Memory {} of {} GB.",
                gigabytes(m.used),
                gigabytes(m.total)
            );
            if m.short {
                s += " This computer is running short of memory: close other programs.";
            }
        }
        match self.missed() {
            0 => {}
            1 => s += "\n1 dropout: the sound had a gap. Click to clear.",
            n => s += &format!("\n{n} dropouts: the sound had gaps. Click to clear."),
        }
        s
    }

    /// Draw the bars. A click clears the dropouts and the held peak.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, t: &Theme) -> egui::Response {
        let height = ui.available_height().clamp(20.0, 28.0);
        let (rect, r) = ui.allocate_exact_size(vec2(WIDE, height), Sense::click());
        if r.clicked() {
            self.clear();
        }
        self.hovered = r.hovered();
        self.look = self.now();
        let words = self.words();
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &words));
        let look = &self.look;
        let g = ui.painter();
        let font = FontId::monospace(t.size(0) - 1.0);
        let row = height / 2.0;
        let bars = [
            ("CPU", look.load, look.peak, look.dropouts > 0),
            ("MEM", look.memory, 0, look.short),
        ];
        for (k, (name, now, held, warn)) in bars.into_iter().enumerate() {
            let y = rect.top() + row * (k as f32 + 0.5);
            g.text(
                pos2(rect.left(), y),
                Align2::LEFT_CENTER,
                name,
                font.clone(),
                t.muted,
            );
            let left = rect.left() + NAME;
            let bar = Rect::from_min_size(pos2(left, y - 3.0), vec2(BAR, 6.0));
            let corner = CornerRadius::same(2);
            g.rect_filled(bar, corner, t.accent_deep);
            // The computer short of memory is a warning; a dropout is
            // sound that was lost, red like a clip (BL-MON-02).
            let alarm = if k == 0 { t.clip } else { t.solo };
            let lit = if warn && k == 1 { alarm } else { t.accent };
            if now > 0 {
                let part = vec2(f32::from(now), bar.height());
                g.rect_filled(Rect::from_min_size(bar.min, part), corner, lit);
            }
            if held > 0 {
                let x = left + f32::from(held).min(BAR - 1.0);
                g.vline(x, bar.y_range(), Stroke::new(1.5, t.accent_bright));
            }
            if warn && k == 0 {
                let end = Rect::from_min_max(pos2(bar.right() - 5.0, bar.top()), bar.max);
                g.rect_filled(end, corner, alarm);
            }
            // The mark says it without its colour too.
            let mark = match (k, warn) {
                (_, false) => continue,
                (0, _) if look.dropouts > 99 => "!99+".to_owned(),
                (0, _) => format!("!{}", look.dropouts),
                _ => "LOW".to_owned(),
            };
            let at = pos2(bar.right() + 4.0, y);
            g.text(at, Align2::LEFT_CENTER, mark, font.clone(), alarm);
        }
        r.on_hover_text(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn the_words_say_the_numbers() {
        let mut u = Usage::default();
        assert_eq!(u.words(), "Audio stopped.");
        u.set_load(0.7, 0.81, 0, true);
        u.set_load(0.62, 0.64, 0, true);
        u.set_memory(3 * GB + GB / 10, 16 * GB, false);
        assert_eq!(u.words(), "Audio 62%, peak 81%. Memory 3.1 of 16 GB.");
        u.set_load(0.62, 1.7, 2, true);
        assert!(u.words().contains("peak over 100%"), "{}", u.words());
        assert!(u.words().contains("2 dropouts"));
        u.set_load(0.0, 0.0, 2, false);
        assert!(u.words().starts_with("Audio stopped, peak over 100%."));
        u.clear();
        assert_eq!(u.words(), "Audio stopped. Memory 3.1 of 16 GB.");
        u.set_memory(GB, 16 * GB, true);
        assert!(u.words().contains("running short"));
    }

    #[test]
    fn a_peak_is_held_ten_seconds_and_starts_anew_with_play() {
        let mut u = Usage::default();
        u.set_load(0.2, 0.9, 0, true);
        for _ in 0..HELD - 1 {
            u.set_load(0.2, 0.3, 0, true);
        }
        assert_eq!(u.peak(), 0.9);
        u.set_load(0.2, 0.3, 0, true);
        assert_eq!(u.peak(), 0.3);
        u.set_load(0.0, 0.0, 0, false);
        assert_eq!(u.peak(), 0.3, "it stays when the song stops");
        u.set_load(0.1, 0.1, 0, true);
        assert_eq!(u.peak(), 0.1);
    }

    #[test]
    fn a_dropout_stays_until_it_is_clicked_even_when_counting_starts_again() {
        let mut u = Usage::default();
        assert!(u.set_load(0.0, 0.0, 1, true));
        assert_eq!(u.missed(), 1);
        u.set_load(0.0, 0.0, 1, false);
        assert_eq!(u.missed(), 1);
        u.clear();
        assert_eq!(u.missed(), 0);
        u.set_load(0.0, 0.0, 3, true);
        assert_eq!(u.missed(), 2);
        u.clear();
        u.set_load(0.0, 0.0, 1, true);
        assert_eq!(u.missed(), 1);
    }

    #[test]
    fn it_draws_again_only_when_a_bar_moves_by_a_point() {
        let mut u = Usage::default();
        assert!(u.set_load(0.5, 0.5, 0, true));
        assert!(!u.set_load(0.501, 0.501, 0, true));
        assert!(u.set_load(0.56, 0.56, 0, true));
        assert!(u.set_memory(GB, 16 * GB, false));
        assert!(!u.set_memory(GB + 1_000_000, 16 * GB, false));
        assert!(u.set_memory(GB, 16 * GB, true));
        u.set_load(0.0, 0.0, 0, false);
        for _ in 0..50 {
            assert!(!u.set_load(0.3, 0.3, 0, false), "stopped, nothing moves");
        }
        // Under the pointer the words count too.
        u.hovered = true;
        u.set_memory(GB, 16 * GB, true);
        assert!(u.set_memory(GB + GB / 5, 16 * GB, true));
        u.hidden = true;
        assert!(!u.set_load(0.9, 0.9, 4, true));
    }

    #[test]
    fn hostile_numbers_draw() {
        let t = Theme::from_tokens();
        let ctx = egui::Context::default();
        let mut u = Usage::default();
        for x in [f32::NAN, f32::INFINITY, -1e30, 1e30, 0.4] {
            for n in [0, 1, u64::MAX] {
                u.set_load(x, x, n, true);
                u.set_memory(n, n / 2, n == 1);
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    u.show(ui, &t);
                });
                out.textures_delta.clear();
                assert!(u.peak() >= 0.0 && u.peak() < 10.0);
                assert!(!u.words().contains("NaN") && !u.words().contains("inf"));
            }
        }
    }
}
