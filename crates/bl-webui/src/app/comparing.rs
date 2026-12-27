//! Compare in the window: a list in the right pane, by track, and the
//! picture over the tracks (`compared.rs`). It's a way of looking at the
//! song that's open, not a window of its own (M6-ux item 6). Every line
//! goes to its place by a plain tap (BL-TCH-01).
//!
//! A comparison is of one moment: with one side being the song as it is, it's
//! made again whenever that changes. Versions never change, and are read
//! once.

use super::*;
use crate::compared::Picture;
use bl_commands::compare::{summary, tell, version_before, version_summary, Line, Side};
use bl_model::compare::{compare, Both, Owner};
use bl_model::ProjectSnapshot;
use std::collections::HashMap;

/// As high as a finger needs (BL-TCH-02).
const ROW: f32 = 26.0;
/// Summaries kept: a song's Versions, and then some.
const MOST_KEPT: usize = 4_096;

struct End {
    side: Side,
    name: String,
    song: ProjectSnapshot,
}

impl End {
    /// With several Alternates, "now" says which one it is.
    fn call_it(&mut self, all: &[bl_web::AlternateView]) {
        let it = match &self.side {
            Side::Now if all.len() > 1 => all.iter().find(|a| a.open),
            Side::Alternate(id) => all.iter().find(|a| a.id == *id),
            _ => None,
        };
        if let Some(a) = it {
            self.name = bl_privacy::redact(&a.name);
        }
    }
}

enum Row {
    Track(String),
    Change(Owner, Line),
}

pub struct Comparing {
    ends: [End; 2],
    brief: String,
    changes: usize,
    rows: Vec<Row>,
    /// The line tapped last: said in full above the list.
    picked: Option<usize>,
}

impl Comparing {
    fn new(ends: [End; 2], open: &bl_model::TempoMap) -> (Comparing, Picture) {
        let mut c = Comparing {
            ends,
            brief: String::new(),
            changes: 0,
            rows: Vec::new(),
            picked: None,
        };
        let picture = c.look(open);
        (c, picture)
    }

    /// Make the list and the picture of the two ends as they are.
    fn look(&mut self, open: &bl_model::TempoMap) -> Picture {
        let [a, b] = [&self.ends[0].song, &self.ends[1].song];
        let found = compare(a, b);
        let safe = |s: &str| bl_privacy::redact(s);
        self.brief = safe(&summary(a, b, &found));
        self.changes = 0;
        self.rows.clear();
        for g in tell(a, b, &found) {
            self.changes += g.lines.len();
            self.rows.push(Row::Track(safe(&g.name)));
            let lines = g.lines.into_iter().map(|l| Line {
                text: safe(&l.text),
                ..l
            });
            self.rows.extend(lines.map(|l| Row::Change(g.on, l)));
        }
        self.picked = None;
        let maps = Both::new(&*a.tempo, &*b.tempo);
        Picture::of(&found.changes, &maps, open)
    }

    fn says(&self) -> String {
        let [a, b] = &self.ends;
        format!("from \"{}\" to \"{}\": {}", a.name, b.name, self.brief)
    }

    pub(super) fn names(&self) -> [String; 2] {
        [&self.ends[0], &self.ends[1]].map(|e| e.name.clone())
    }

    pub(super) fn both(&self) -> ([&Side; 2], [&ProjectSnapshot; 2]) {
        let [a, b] = &self.ends;
        ([&a.side, &b.side], [&a.song, &b.song])
    }

    /// The command that compares these two the other way round.
    fn swapped(&self) -> String {
        let [a, b] = [&self.ends[0], &self.ends[1]].map(|e| quote(&e.side.word()));
        format!("compare {b} {a}")
    }
}

/// What's new in each Version, worked out as it's looked at.
#[derive(Default)]
pub struct Summaries {
    said: HashMap<String, String>,
    wanted: Vec<String>,
    /// The Version read last: the next one is compared with it.
    last: Option<(String, ProjectSnapshot)>,
}

impl Summaries {
    /// What's new in this one, if it's known; else it will be.
    pub(super) fn of(&mut self, id: &str) -> Option<&str> {
        if !self.said.contains_key(id) && !self.wanted.iter().any(|w| w == id) {
            self.wanted.push(id.to_owned());
        }
        self.said.get(id).map(String::as_str)
    }
}

impl App {
    /// Open Compare, or say why not. The answer is the summary.
    pub(super) fn compare(&mut self, song: &mut dyn Song, sides: [&str; 2]) -> (String, bool) {
        let mut end = |what: &str| -> Result<End, String> {
            let (side, name) = song.compare_side(what)?;
            let read = song.compare_read(&side)?;
            let name = bl_privacy::redact(&name);
            Ok(End {
                side,
                name,
                song: read,
            })
        };
        let mut ends = match (end(sides[0]), end(sides[1])) {
            (Ok(a), Ok(b)) => [a, b],
            (Err(e), _) | (_, Err(e)) => return (bl_privacy::redact(&e), true),
        };
        ends.iter_mut()
            .for_each(|e| e.call_it(&self.view.alternates));
        let (c, picture) = Comparing::new(ends, &self.view.tempo);
        let said = c.says();
        self.comparing = Some(c);
        self.edit.compared = Some(picture);
        self.hear_again();
        self.right = Right::Compare;
        self.tab = View::Tracks;
        if !self.panes_seen().1 {
            self.toggle_pane(true);
        }
        (said, false)
    }

    pub(super) fn stop_comparing(&mut self) -> (String, bool) {
        let was = self.comparing.take().is_some();
        self.stop_hearing();
        self.edit.compared = None;
        if self.right == Right::Compare {
            self.right = Right::Loops;
            // It covered the song to be read; now there's nothing in it.
            self.pane_over = self.pane_over.filter(|right| !right);
        }
        match was {
            true => ("Compare is closed".into(), false),
            false => ("nothing is being compared".into(), false),
        }
    }

    /// The song changed: so has a comparison with it. `was` is the id of the
    /// Alternate that was open, if another is now: the comparison goes on
    /// being of that one.
    pub(super) fn compare_again(&mut self, song: &dyn Song, was: Option<String>) {
        let Some(c) = &mut self.comparing else { return };
        let all = &self.view.alternates;
        let open = all.iter().find(|a| a.open).map(|a| a.id.as_str());
        let mut gone = None;
        for e in &mut c.ends {
            if let Some(was) = &was {
                match &e.side {
                    Side::Now => e.side = Side::Alternate(was.clone()),
                    Side::Alternate(id) if Some(&**id) == open => e.side = Side::Now,
                    _ => {}
                }
            }
            let there = match &e.side {
                Side::Now => {
                    if let Some(now) = song.now() {
                        e.song = now;
                    }
                    true
                }
                Side::Without(w) => match song.now().and_then(|now| w.of(&now)) {
                    Some(without) => {
                        e.song = without;
                        true
                    }
                    None => false,
                },
                Side::Alternate(id) => all.iter().any(|a| a.id == *id),
                Side::Version(id) => self.view.versions.iter().any(|v| v.id == *id),
                Side::Mark { alternate, .. } => {
                    all.is_empty() || all.iter().any(|a| a.id == *alternate)
                }
            };
            e.call_it(all);
            if !there {
                gone = Some(e.name.clone());
            }
        }
        if let Some(name) = gone {
            self.stop_comparing();
            self.note = Some(format!("\"{name}\" is gone, so Compare is closed"));
            return;
        }
        self.edit.compared = Some(c.look(&self.view.tempo));
        self.hear_again();
    }

    #[cfg(test)]
    pub(super) fn comparing_names(&self) -> Option<[String; 2]> {
        let c = self.comparing.as_ref()?;
        Some([c.ends[0].name.clone(), c.ends[1].name.clone()])
    }

    #[cfg(test)]
    pub(super) fn compare_lines(&self) -> Vec<String> {
        let rows = self.comparing.as_ref().map_or(&[][..], |c| &c.rows);
        let line = |r: &Row| match r {
            Row::Track(n) => format!("[{n}]"),
            Row::Change(_, l) => l.text.clone(),
        };
        rows.iter().map(line).collect()
    }

    /// Work out one Version's summary, if any is looked for: one a frame.
    pub(super) fn say_what_is_new(&mut self, ctx: &egui::Context, song: &mut dyn Song) {
        let s = &mut self.summaries;
        let Some(id) = s.wanted.pop() else { return };
        if s.said.len() >= MOST_KEPT {
            s.said.clear();
        }
        let all = song.versions();
        let before = version_before(&all, &id);
        let mut read = |id: &str| song.compare_read(&Side::Version(id.to_owned())).ok();
        let was = match (before, s.last.take()) {
            (Some(b), Some((k, song))) if k == b.id => Some(song),
            (Some(b), _) => read(&b.id),
            (None, _) => None,
        };
        let this = read(&id);
        let said = match (&this, before.is_some() && was.is_none()) {
            (Some(this), false) => bl_privacy::redact(&version_summary(was.as_ref(), this)),
            _ => String::new(),
        };
        s.said.insert(id, said);
        // A list is looked at from the newest: the one before is next.
        s.last = before.map(|b| b.id.clone()).zip(was);
        if let Some((k, _)) = &s.last {
            // As this Version's own song it saves reading it again.
            s.wanted.sort_by_key(|w| w == k);
        }
        ctx.request_repaint();
    }

    /// The list: what's compared, what changed in a few words, and a row for
    /// each change. Only the rows in view are laid out.
    pub(super) fn compare_pane(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        if self.comparing.is_none() {
            return;
        }
        let small = |s: String| RichText::new(s).size(t.size(0)).color(t.muted);
        // What A and B are, right above the buttons that play them.
        if let Some([a, b]) = self.comparing.as_ref().map(|c| &c.ends) {
            ui.add(egui::Label::new(small(format!("A: {}", a.name))).truncate());
            ui.add(
                egui::Label::new(RichText::new(format!("B: {}", b.name)).color(t.text)).truncate(),
            );
            ui.add_space(t.gap(0));
        }
        self.hear_controls(ui, t, out);
        ui.separator();
        let Some(c) = &mut self.comparing else { return };
        ui.horizontal(|ui| {
            let close = ui.add(egui::Button::new("Close").min_size(vec2(0.0, ROW)));
            if close
                .on_hover_text("Stop comparing")
                .explains("song.compare")
                .clicked()
            {
                out.push("compare.close".into());
            }
            let swap = ui.add(egui::Button::new("Swap").min_size(vec2(0.0, ROW)));
            let swap =
                swap.on_hover_text("Look at it the other way round: what's new is what's gone");
            if swap.explains("song.compare").clicked() {
                out.push(c.swapped());
            }
        });
        ui.add_space(t.gap(0));
        let full = c.picked.and_then(|k| match c.rows.get(k) {
            Some(Row::Change(_, l)) => Some(l.text.as_str()),
            _ => None,
        });
        ui.add(
            egui::Label::new(
                RichText::new(full.unwrap_or(&c.brief))
                    .size(t.size(0))
                    .color(t.accent_bright),
            )
            .wrap(),
        );
        let many = match c.changes {
            0 => "Nothing is different.".into(),
            1 => "1 change".into(),
            n => format!("{n} changes"),
        };
        ui.label(small(many)).explains("song.compare");
        ui.separator();
        let mut go = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let rows = c.rows.len();
        egui::ScrollArea::vertical()
            .id_salt("compare")
            .auto_shrink([false, false])
            .show_rows(ui, ROW, rows, |ui, seen| {
                for k in seen {
                    let size = vec2(ui.available_width(), ROW);
                    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                    let p = ui.painter_at(rect);
                    let (words, indent, colour) = match &c.rows[k] {
                        Row::Track(name) => (name, 2.0, t.muted),
                        Row::Change(_, l) => (&l.text, 12.0, t.text),
                    };
                    let line = matches!(c.rows[k], Row::Change(..));
                    if c.picked == Some(k) || (line && r.hovered()) {
                        p.rect_filled(rect, CornerRadius::same(3), t.raise);
                    }
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        words.clone(),
                        FontId::proportional(t.size(0)),
                        colour,
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - indent);
                    let g = ui.painter().layout_job(job);
                    let y = rect.center().y - g.size().y / 2.0;
                    p.galley(egui::pos2(rect.left() + indent, y), g, colour);
                    if line && r.on_hover_text(words).clicked() {
                        go = Some(k);
                    }
                }
            });
        if let Some(k) = go {
            c.picked = Some(k);
            if let Row::Change(on, l) = &c.rows[k] {
                let (on, at) = (*on, l.at);
                self.go_to_change(on, at);
            }
        }
    }

    /// Bring a change's place into view: its track, out of a folded stack if
    /// it's in one, and its time.
    fn go_to_change(&mut self, on: Owner, at: Option<i64>) {
        self.tab = View::Tracks;
        self.pane_over = None;
        if let Some(at) = at {
            let sample = self.view.tempo.grain_sample(at);
            let width = f64::from(self.edit.lanes.width());
            self.edit.timeline.reveal(sample, width);
        }
        let Owner::Node(id) = on else { return };
        let id = id.to_string();
        let nodes = &self.view.nodes;
        // One that's gone has no row.
        let Some(k) = nodes.iter().position(|n| n.id == id) else {
            return;
        };
        self.edit.show_hidden |= nodes[k].away;
        let mut depth = nodes[k].depth;
        for n in nodes[..k].iter().rev() {
            if n.depth < depth {
                self.edit.folded.remove(&n.id);
                depth = n.depth;
            }
        }
        self.edit.selected_track = Some(id.clone());
        self.edit.reveal_now = Some(id);
    }
}

#[cfg(test)]
#[path = "comparing_tests.rs"]
mod tests;
