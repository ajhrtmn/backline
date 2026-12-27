//! View > Show Actions on Screen (plan §2i): each thing done is written in
//! the corner for a few seconds, with the key that did it, so whoever watches
//! a stream or a lesson can follow. It reads as the command that does the
//! same, never takes a click, and asks for no frames while nothing changes.

use super::App;
use crate::theme::Theme;
use bl_commands::{brief, quote, tokenize};
use bl_web::SongView;
use egui::text::{LayoutJob, TextWrapping};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

/// The most lines at once, and the most letters of one.
const MOST: usize = 5;
const LETTERS: usize = 160;
/// Seconds a line stays, and how long it takes to go.
const STAYS: f64 = 6.0;
const FADES: f64 = 1.5;

struct Item {
    what: String,
    key: String,
    times: u32,
    /// When it was first drawn: what's done has no clock, the frame has.
    at: Option<f64>,
}

#[derive(Default)]
pub(crate) struct Shown {
    pub on: bool,
    items: VecDeque<Item>,
    /// Commands of this frame that came from a key, and which.
    keys: Vec<(String, String)>,
    added: usize,
    /// The words of the last frame and their places, for tests.
    pub drawn: Vec<(String, egui::Rect)>,
}

impl Shown {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn switch(&mut self, on: Option<bool>) -> (String, bool) {
        self.on = on.unwrap_or(!self.on);
        self.items.clear();
        let said = if self.on {
            "what you do is shown in the corner of the window"
        } else {
            "what you do isn't shown any more"
        };
        (said.into(), false)
    }

    pub fn add(&mut self, what: &str, key: &str) {
        if !self.on {
            return;
        }
        let (what, key) = (one_line(what), one_line(key));
        if what.is_empty() {
            return;
        }
        self.added += 1;
        if let Some(last) = self.items.back_mut() {
            if last.what == what && last.key == key {
                last.times = last.times.saturating_add(1);
                last.at = None;
                return;
            }
        }
        self.items.push_back(Item {
            what,
            key,
            times: 1,
            at: None,
        });
        while self.items.len() > MOST {
            self.items.pop_front();
        }
    }

    /// These commands of this frame came from this key.
    pub fn pressed(&mut self, lines: &[String], key: String) {
        if self.on {
            self.keys
                .extend(lines.iter().map(|l| (l.clone(), key.clone())));
        }
    }

    /// Draw what's there, from the bottom up, in the lower left of `area`.
    pub fn show(&mut self, ctx: &egui::Context, t: &Theme, area: egui::Rect) {
        self.keys.clear();
        self.drawn.clear();
        if self.items.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.items
            .retain(|i| i.at.is_none_or(|at| now - at < STAYS + FADES));
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("actions shown"));
        let area = area.intersect(ctx.content_rect());
        let mut painter = ctx.layer_painter(layer).with_clip_rect(area);
        let (gap, pad) = (t.gap(1), t.gap(2));
        let mut bottom = area.bottom() - pad;
        let mut again: Option<f64> = None;
        for item in self.items.iter_mut().rev() {
            let age = (now - *item.at.get_or_insert(now)).max(0.0);
            let next = if age < STAYS { STAYS - age } else { 0.033 };
            again = Some(again.map_or(next, |a| a.min(next)));
            let seen = (1.0 - (age - STAYS) / FADES).clamp(0.0, 1.0) as f32;
            let times = (item.times > 1).then(|| format!("× {}", item.times));
            let mut room = area.width() - pad * 4.0;
            let mut row = Vec::new();
            // The key and the count first: a long command gives way to them.
            for (text, colour) in [
                (times.as_deref().unwrap_or_default(), t.muted),
                (item.key.as_str(), t.accent_bright),
                (item.what.as_str(), t.text),
            ] {
                if text.is_empty() || room < t.size(2) {
                    continue;
                }
                let font = egui::FontId::monospace(t.size(2));
                let mut job = LayoutJob::simple_singleline(text.to_owned(), font, colour);
                job.wrap = TextWrapping::truncate_at_width(room);
                let galley = painter.layout_job(job);
                room -= galley.size().x + pad;
                row.push((text.to_owned(), galley));
            }
            let height = row.iter().map(|g| g.1.size().y).fold(0.0, f32::max);
            let width: f32 = row.iter().map(|g| g.1.size().x + pad).sum();
            let place = egui::Rect::from_min_max(
                egui::pos2(area.left() + pad, bottom - height - gap * 2.0),
                egui::pos2(area.left() + pad * 2.0 + width, bottom),
            );
            if row.is_empty() || place.top() < area.top() {
                break;
            }
            let edge = egui::Stroke::new(1.0, t.line);
            painter.set_opacity(seen);
            painter.rect(place, t.radius, t.panel, edge, egui::StrokeKind::Inside);
            let mut x = place.left() + pad;
            let mut words = Vec::new();
            // As they're read: the command, its key, how often.
            for (text, galley) in row.into_iter().rev() {
                let at = egui::pos2(x, place.top() + gap);
                x += galley.size().x + pad;
                words.push((text, egui::Rect::from_min_size(at, galley.size())));
                painter.galley(at, galley, t.text);
            }
            self.drawn.splice(0..0, words);
            bottom = place.top() - gap;
        }
        if let Some(s) = again {
            ctx.request_repaint_after(Duration::from_secs_f64(s.max(0.001)));
        }
    }
}

/// The first line, short, safe to show, with nothing in it that isn't text.
fn one_line(s: &str) -> String {
    let line = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let short: String = line.chars().take(LETTERS + 1).collect();
    let mut safe: String = bl_privacy::redact(&short)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LETTERS)
        .collect();
    if short.chars().count() > LETTERS {
        safe.push('…');
    }
    safe.trim().to_owned()
}

/// A command line as somebody would type it: tracks, clips, takes and
/// Versions by name where the window used their ids.
pub(super) fn in_words(line: &str, view: &SongView) -> String {
    // Written automation is megabytes of numbers.
    let line = brief(line);
    let Ok(words) = tokenize(&line) else {
        return line.into_owned();
    };
    let asked: HashSet<&str> = words.iter().flat_map(|w| w.split(',')).collect();
    let mut names: HashMap<&str, String> = HashMap::new();
    for n in &view.nodes {
        if asked.contains(n.id.as_str()) {
            names.insert(&n.id, n.path.clone());
        }
        for t in n.takes.iter().filter(|t| asked.contains(t.id.0.as_str())) {
            names.insert(&t.id.0, t.name.clone());
        }
        if !n.clips.iter().any(|c| asked.contains(c.id.as_str())) {
            continue;
        }
        // Counted as `<track>#<n>` is read.
        let mut clips: Vec<_> = n.clips.iter().map(|c| (c.start, c.id.as_str())).collect();
        clips.sort_unstable();
        for (i, (_, id)) in clips.iter().enumerate().filter(|c| asked.contains(c.1 .1)) {
            names.insert(id, format!("{}#{}", n.path, i + 1));
        }
    }
    let versions = view.versions.iter().map(|v| (v.id.as_str(), &v.name));
    names.extend(
        versions
            .filter(|(id, _)| asked.contains(id))
            .map(|(id, name)| (id, name.clone())),
    );
    if names.is_empty() {
        return line.into_owned();
    }
    let named = |w: &String| {
        let parts: Vec<&str> = w
            .split(',')
            .map(|p| names.get(p).map_or(p, String::as_str))
            .collect();
        quote(&parts.join(","))
    };
    words.iter().map(named).collect::<Vec<_>>().join(" ")
}

impl App {
    /// Something the shell did (saving, say), for whoever is watching.
    pub fn show_action(&mut self, what: &str, key: &str) {
        if let Some(what) = self.to_show(what) {
            self.shown.add(&what, key);
        }
    }

    /// What a command will be shown as, before it changes the song.
    pub(super) fn to_show(&self, line: &str) -> Option<String> {
        self.shown.on.then(|| in_words(line, &self.view))
    }

    /// The command that `to_show` named has run.
    pub(super) fn has_run(&mut self, line: &str, said: Option<String>, added: usize) {
        // One that ran another in its place has shown that one.
        let refused = self.answer.as_ref().is_some_and(|a| a.1);
        let Some(said) = said.filter(|_| !refused && self.shown.added == added) else {
            return;
        };
        let from = self.shown.keys.iter().position(|(l, _)| l == line);
        let key = from.map(|i| self.shown.keys.remove(i).1);
        self.shown.add(&said, &key.unwrap_or_default());
    }

    pub(super) fn shown_so_far(&self) -> usize {
        self.shown.added
    }
}
