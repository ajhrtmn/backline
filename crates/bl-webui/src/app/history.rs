//! The History lane, above the ruler (M6 piece 14): the song's whole life, a
//! row for each Alternate and a mark for each Version, bounce and export.
//! Go along it to see and hear the song as it was, and bring parts of that
//! into the song as it is. Everything by a plain tap (BL-TCH-01).
//!
//! What's held is light: the marks, and one song as it was, which shares all
//! that's the same with the one that's open. A song is read for the mark a
//! hand stops at, never for those it passes, on a thread of its own, so the
//! screen and the sound go on; it's rendered to be heard only when the song
//! plays or somebody stays.

use super::hearing::{Hear, HearAsk};
use super::saved::ago;
use super::*;
use bl_commands::compare::version_summary;
use bl_commands::history::{Mark, MarkKind, Row};
use bl_commands::HistoryTo;
use bl_model::ProjectSnapshot;
use bl_web::{Life, SongView};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// As high as a finger needs (BL-TCH-02).
const ROW: f32 = 26.0;
/// Rows in view at once; the others are scrolled to.
const MOST_ROWS: usize = 4;
/// How far apart two marks are at least.
const APART: f32 = 28.0;
/// How wide a section to choose is at least.
const CELL: f32 = 72.0;
/// The hand has stopped, after so long on one mark (seconds).
const STOPS: f64 = 0.12;
/// Somebody stays, and may want to hear it.
const STAYS: f64 = 0.6;

/// A mark, by its row's Alternate and its Version.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Spot {
    alternate: String,
    version: String,
}

impl Spot {
    fn word(&self) -> String {
        format!("mark:{}/{}", self.alternate, self.version)
    }
}

/// The song as it was, ready to be looked at.
struct Was {
    song: ProjectSnapshot,
    view: SongView,
}

/// What comes back from reading one: the song, then what was new in it.
enum Word {
    Read(Result<Box<Was>, String>),
    New(String),
}

struct Reading {
    spot: Spot,
    from: Receiver<Word>,
}

/// The song that's shown in place of the one that's open.
struct Shown {
    spot: Spot,
    song: ProjectSnapshot,
    /// What was new in it.
    brief: String,
    since: f64,
}

type MadeFor = (usize, Vec<bl_web::AlternateView>, Arc<[bl_model::Section]>);

#[derive(Default)]
pub struct History {
    pub open: bool,
    rows: Vec<Row>,
    /// Every mark, by when it was made: its row and its number there. Its
    /// place here is its column in the lane.
    order: Vec<(usize, usize)>,
    /// What the rows were made for: how many Versions, and which Alternates.
    made_for: Option<MadeFor>,
    /// The mark under the hand, and since when.
    wanted: Option<(Spot, f64)>,
    reading: Option<Reading>,
    shown: Option<Shown>,
    /// The last Alternate read from, saved: a Version in it never changes.
    past: Option<(String, Life)>,
    /// It shows sections to choose from, and what the hand has gone over.
    pub(super) comping: bool,
    swiped: Vec<Option<usize>>,
    /// The row a drag began in.
    dragged: Option<usize>,
    /// How many songs were read.
    #[cfg(test)]
    reads: usize,
}

impl History {
    fn mark(&self, spot: &Spot) -> Option<&Mark> {
        let r = self.rows.iter().find(|r| r.id == spot.alternate)?;
        r.marks.iter().find(|m| m.id == spot.version)
    }

    fn spot(&self, (row, k): (usize, usize)) -> Option<Spot> {
        let r = self.rows.get(row)?;
        Some(Spot {
            alternate: r.id.clone(),
            version: r.marks.get(k)?.id.clone(),
        })
    }

    fn set(&mut self, rows: Vec<Row>) {
        let mut order: Vec<(usize, usize)> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            order.extend((0..r.marks.len()).map(|k| (i, k)));
        }
        order.sort_by_key(|&(i, k)| (rows[i].marks[k].at_ms, i, k));
        self.rows = rows;
        self.order = order;
    }

    /// Where a hand is: the last mark of the row at or before that column,
    /// or its first.
    fn under(&self, row: usize, column: usize) -> Option<Spot> {
        let until = self
            .order
            .get(..=column.min(self.order.len().checked_sub(1)?))?;
        let own = |o: &&(usize, usize)| o.0 == row;
        let at = until.iter().rev().find(own);
        let at = at.or_else(|| self.order.iter().find(own))?;
        self.spot(*at)
    }

    /// The mark that's shown, or will be once it's read.
    fn at(&self) -> Option<&Spot> {
        let shown = self.shown.as_ref().map(|s| &s.spot);
        let read = self.reading.as_ref().map(|r| &r.spot);
        self.wanted.as_ref().map(|w| &w.0).or(read).or(shown)
    }

    pub(super) fn is_past(&self) -> bool {
        self.shown.is_some()
    }
}

/// Read a mark's song and make it ready to draw. `now` is the song that's
/// open, to share with.
fn read(past: &Life, version: &str, now: Option<&ProjectSnapshot>, say: &mut dyn FnMut(Word)) {
    let mut song = match past.read(version) {
        Ok(s) => s,
        Err(e) => return say(Word::Read(Err(e.to_string()))),
    };
    if let Some(now) = now {
        song.share_with(now);
    }
    let view = SongView::of_song(&song);
    say(Word::Read(Ok(Box::new(Was { song, view }))));
    // Nobody waits for this one.
    if let Ok((this, before)) = past.read_with_before(version) {
        let new = version_summary(before.as_ref(), &this);
        say(Word::New(bl_privacy::redact(&new)));
    }
}

/// The same on a thread of its own, where there are any.
fn read_apart(
    past: Life,
    version: String,
    now: Option<ProjectSnapshot>,
    ctx: Option<egui::Context>,
) -> Receiver<Word> {
    let (to, from) = channel();
    let work = move || {
        read(&past, &version, now.as_ref(), &mut |w| {
            // The lane was closed meanwhile: nobody listens.
            let _ = to.send(w);
            if let Some(c) = &ctx {
                c.request_repaint();
            }
        });
    };
    #[cfg(target_arch = "wasm32")]
    work();
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = std::thread::Builder::new()
        .name("history".into())
        .spawn(work)
    {
        // Its end of the channel went with it: that's said as a failure.
        let _ = e;
    }
    from
}

impl App {
    /// `history`: show the lane, or hide it and go back to the song.
    pub(super) fn show_history(&mut self, song: &mut dyn Song, on: Option<bool>) -> (String, bool) {
        let on = on.unwrap_or(!self.life.open);
        if on {
            self.life.open = true;
            self.tab = View::Tracks;
            self.history_rows(song);
            let marks = self.life.order.len();
            let s = if marks == 1 { "" } else { "s" };
            return (format!("History is open: {marks} mark{s}"), false);
        }
        self.back_to_now(song);
        // All it held goes with it.
        self.life = History::default();
        ("History is closed".into(), false)
    }

    /// `history.comp`: choose sections in the lane, or see its marks.
    pub(super) fn comp_sections(
        &mut self,
        song: &mut dyn Song,
        on: Option<bool>,
    ) -> (String, bool) {
        let on = on.unwrap_or(!(self.life.open && self.life.comping));
        if on && self.view.alternates.len() < 2 {
            let why = "make an Alternate first: there's only one song to choose from so far";
            return (why.into(), true);
        }
        if on && self.view.sections.is_empty() {
            return (
                "mark the song's sections first: they're what you choose by".into(),
                true,
            );
        }
        if on {
            self.back_to_now(song);
            self.show_history(song, Some(true));
        }
        self.life.comping = on;
        self.life.swiped.clear();
        let said = match on {
            true => "tap or swipe along the sections you want: they become a song of their own",
            false => "the lane shows the song's marks",
        };
        (said.into(), false)
    }

    /// Make the rows again, if there can be other ones.
    fn history_rows(&mut self, song: &mut dyn Song) {
        let made_for = (
            self.view.versions.len(),
            self.view.alternates.clone(),
            self.view.sections.clone(),
        );
        if self.life.made_for.as_ref() == Some(&made_for) {
            return;
        }
        let mut rows = song.history();
        for r in &mut rows {
            r.name = bl_privacy::redact(&r.name);
            for m in &mut r.marks {
                m.name = bl_privacy::redact(&m.name);
            }
        }
        self.life.set(rows);
        self.life.made_for = Some(made_for);
        self.life.past = None;
    }

    /// `history.at`, `history.back` and `history.forward`.
    pub(super) fn history_at(&mut self, song: &mut dyn Song, to: &HistoryTo) -> (String, bool) {
        if *to == HistoryTo::Now {
            let was = self.life.at().is_some();
            self.back_to_now(song);
            let said = match was {
                true => "the song as it is",
                false => "this is the song as it is",
            };
            return (said.into(), false);
        }
        if !self.life.open {
            self.show_history(song, Some(true));
        }
        let h = &self.life;
        let column = h.at().and_then(|at| {
            let here = |o: &(usize, usize)| h.spot(*o).as_ref() == Some(at);
            h.order.iter().position(here)
        });
        let spot = match to {
            HistoryTo::Now => None,
            HistoryTo::Back => {
                let k = column.unwrap_or(h.order.len()).checked_sub(1);
                match k.and_then(|k| h.order.get(k)) {
                    Some(o) => h.spot(*o),
                    None => return ("that's the first one".into(), true),
                }
            }
            HistoryTo::Forward => match column.map(|k| h.order.get(k + 1)) {
                None => return ("this is the song as it is".into(), true),
                Some(None) => return self.history_at(song, &HistoryTo::Now),
                Some(Some(o)) => h.spot(*o),
            },
            HistoryTo::Mark(what) => match self.mark_called(what) {
                Some(s) => Some(s),
                None => return (format!("there's no Version called \"{what}\""), true),
            },
        };
        let Some(spot) = spot else {
            return ("there's no such mark".into(), true);
        };
        let name = self.life.mark(&spot).map_or("", |m| &m.name);
        let said = format!("the song as it was at \"{name}\"");
        // Long ago: it's read in this frame.
        self.life.wanted = Some((spot, f64::NEG_INFINITY));
        (said, false)
    }

    /// A mark by its own word, or the newest with that name.
    fn mark_called(&self, what: &str) -> Option<Spot> {
        let h = &self.life;
        let all = || h.order.iter().rev().filter_map(|o| h.spot(*o));
        let by_word = all().find(|s| s.word() == what || s.version == what);
        by_word.or_else(|| {
            all().find(|s| {
                h.mark(s)
                    .is_some_and(|m| m.name.eq_ignore_ascii_case(what.trim()))
            })
        })
    }

    /// The song as it is, in view and in the ear.
    pub(super) fn back_to_now(&mut self, song: &mut dyn Song) {
        let h = &mut self.life;
        (h.wanted, h.reading, h.dragged) = (None, None, None);
        if h.shown.take().is_some() {
            self.stop_hearing();
            self.see(song);
            self.edit.waves.song_changed();
        }
    }

    /// The song has changed, and the view with it: whatever was shown isn't.
    pub(super) fn history_changed(&mut self) {
        if self.life.shown.take().is_some() {
            self.stop_hearing();
        }
        // What it was read from may lack what's been made since.
        self.life.past = None;
    }

    /// Whether a line may be run while the song is seen as it was; those that
    /// are about the song as it is go back to it first. `Err` says why not.
    pub(super) fn may_run(&mut self, song: &mut dyn Song, line: &str) -> Result<(), String> {
        if !self.life.is_past() {
            return Ok(());
        }
        let words = bl_commands::tokenize(line).unwrap_or_default();
        let name = words.first().and_then(|w| bl_commands::find_command(w));
        let name = name.map_or("", |c| c.name);
        let looks = matches!(
            name,
            "help" | "info" | "tracks" | "section.list" | "tempo.list" | "takes" | "history.list"
        );
        let goes_back = matches!(
            name,
            "bring" | "undo" | "redo" | "compare" | "sketch" | "transport.record"
        ) || ["alt.", "sketch.", "version."]
            .iter()
            .any(|p| name.starts_with(p));
        let window = bl_commands::window_command(line).is_some();
        let writes = matches!(
            name,
            "track.freeze"
                | "track.bounce"
                | "clip.bounce"
                | "range.bounce"
                | "auto.mode"
                | "auto.snapshot"
                | "plugin.open"
                | "step.input"
                | "song.export"
        );
        if goes_back {
            self.back_to_now(song);
            return Ok(());
        }
        if looks || (window && !writes) {
            return Ok(());
        }
        Err("this is the song as it was: tap Now to go on with it as it is, or bring a part of this over".into())
    }

    /// Once a frame: read what the hand stopped at, show what was read, and
    /// have it rendered if it's to be heard.
    pub(super) fn follow_history(&mut self, ctx: &egui::Context, song: &mut dyn Song) {
        if !self.life.open {
            return;
        }
        self.history_rows(song);
        let now = ctx.input(|i| i.time);
        self.take_read(song, now);
        let h = &mut self.life;
        if let Some((spot, since)) = &h.wanted {
            let there = h.shown.as_ref().is_some_and(|s| s.spot == *spot);
            let left = STOPS - (now - since);
            if there {
                h.wanted = None;
            } else if left > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            } else if h.reading.as_ref().is_none_or(|r| r.spot != *spot) {
                let spot = spot.clone();
                h.wanted = None;
                self.read_mark(ctx, song, spot);
                self.take_read(song, now); // without threads it's there
            } else {
                h.wanted = None;
            }
        }
        let Some(s) = &self.life.shown else { return };
        if self.saved.desktop && !self.hears {
            let left = STAYS - (now - s.since);
            if self.transport.playing() || left <= 0.0 {
                self.hears = true;
                // One song: both sides are the same render.
                let pair = Box::new([s.song.clone(), s.song.clone()]);
                self.hear_asks.push(HearAsk::Pair(pair));
                self.hear_asks.push(HearAsk::Hear(Hear::A));
                self.hearing.asked = Hear::A;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }
    }

    fn read_mark(&mut self, ctx: &egui::Context, song: &mut dyn Song, spot: Spot) {
        let known = self.life.past.as_ref();
        let past = match known.filter(|p| p.0 == spot.alternate) {
            Some(p) => Ok(p.1.clone()),
            None => song.past(&spot.alternate),
        };
        match past {
            Ok(past) => {
                self.life.past = Some((spot.alternate.clone(), past.clone()));
                #[cfg(test)]
                {
                    self.life.reads += 1;
                }
                let version = spot.version.clone();
                let from = read_apart(past, version, song.now(), Some(ctx.clone()));
                self.life.reading = Some(Reading { spot, from });
            }
            Err(e) => self.answer = Some((bl_privacy::redact(&e), true)),
        }
    }

    fn take_read(&mut self, song: &mut dyn Song, now: f64) {
        loop {
            let Some(r) = &self.life.reading else {
                return;
            };
            let spot = r.spot.clone();
            match r.from.try_recv() {
                Ok(Word::Read(Ok(was))) => self.show_past(spot, *was, now),
                Ok(Word::Read(Err(e))) => {
                    self.life.reading = None;
                    self.answer = Some((bl_privacy::redact(&e), true));
                }
                Ok(Word::New(new)) => {
                    let shown = self.life.shown.as_mut();
                    if let Some(s) = shown.filter(|s| s.spot == spot) {
                        s.brief = new;
                    }
                    self.life.reading = None;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.life.reading = None;
                    if self.life.shown.as_ref().is_none_or(|s| s.spot != spot) {
                        self.answer = Some(("that Version couldn't be read".into(), true));
                        self.back_to_now(song);
                    }
                }
            }
        }
    }

    fn show_past(&mut self, spot: Spot, was: Was, now: f64) {
        self.stop_comparing_quietly();
        self.stop_hearing();
        let Was { song, mut view } = was;
        view.versions = self.view.versions.clone();
        view.alternates = self.view.alternates.clone();
        view.stream_safe = self.view.stream_safe;
        self.view = Arc::new(view);
        self.edit.waves.song_changed();
        self.life.shown = Some(Shown {
            spot,
            song,
            brief: String::new(),
            since: now,
        });
        self.dirty = false;
    }

    fn stop_comparing_quietly(&mut self) {
        if self.comparing.is_some() {
            self.stop_comparing();
        }
    }

    /// The lane, and over it what's shown and what can be done with it.
    pub(super) fn history_lane(&mut self, ui: &mut egui::Ui, now_ms: i64, out: &mut Vec<String>) {
        if !self.life.open {
            return;
        }
        let t = self.theme.clone();
        self.history_bar(ui, &t, now_ms, out);
        let rows = self.life.rows.len();
        if rows == 0 {
            return;
        }
        let names = (ui.available_width() * 0.25).min(edit::HEADER);
        let high = ROW * rows.min(MOST_ROWS) as f32;
        let time = ui.input(|i| i.time);
        let sections = self.view.sections.clone();
        let h = &mut self.life;
        h.comping &= !sections.is_empty() && rows > 1;
        egui::ScrollArea::vertical()
            .id_salt("history rows")
            .max_height(high)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let size = vec2(names, ROW * rows as f32);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    names_in(ui, &t, &h.rows, rect);
                    egui::ScrollArea::horizontal()
                        .id_salt("history marks")
                        .auto_shrink([false, true])
                        .stick_to_right(!h.comping)
                        // A drag goes along the song's life; the wheel or
                        // the bar moves the lane.
                        .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
                        .show(ui, |ui| match h.comping {
                            true => cells_in(ui, &t, h, &sections, out),
                            false => marks_in(ui, &t, h, time),
                        });
                });
            });
        ui.add_space(t.gap(0));
    }

    fn history_bar(&mut self, ui: &mut egui::Ui, t: &Theme, now_ms: i64, out: &mut Vec<String>) {
        let button = |ui: &mut egui::Ui, says: &str, hint: &str| {
            let b = egui::Button::new(says).min_size(vec2(ROW, ROW));
            let r = ui.add(b).on_hover_text(hint);
            r.explains("song.history").clicked()
        };
        let h = &self.life;
        if h.comping {
            ui.horizontal_wrapped(|ui| {
                let says =
                    "Tap or swipe along the sections you want. They become a song of their own.";
                ui.label(RichText::new(says).size(t.size(0)).color(t.muted));
                if button(ui, "Done", "Back to the marks") {
                    out.push("history.comp off".into());
                }
            });
            return;
        }
        let at = h.at().and_then(|s| Some((s.clone(), h.mark(s)?.clone())));
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Earlier", "The mark before") {
                out.push("history.back".into());
            }
            if button(ui, "Later", "The mark after") {
                out.push("history.forward".into());
            }
            let Some((spot, mark)) = &at else {
                let says = match h.order.is_empty() {
                    true => "History: save a Version, bounce or export, and it's marked here.",
                    false => {
                        "History: tap or drag along the marks to see and hear the song as it was."
                    }
                };
                ui.label(RichText::new(says).size(t.size(0)).color(t.muted));
                let some = self.view.alternates.len() > 1 && !self.view.sections.is_empty();
                let hint = "Put a song together from the best sections of each Alternate";
                if some && button(ui, "Comp sections", hint) {
                    out.push("history.comp on".into());
                }
                if button(ui, "Close", "Hide the History lane") {
                    out.push("history off".into());
                }
                return;
            };
            if button(ui, "Now", "Back to the song as it is") {
                out.push("history.at now".into());
            }
            ui.label(RichText::new(&mark.name).color(t.accent_bright));
            let when = format!("{} \u{b7} {}", mark.kind.word(), ago(mark.at_ms, now_ms));
            ui.label(RichText::new(when).size(t.size(0)).color(t.muted));
            let word = quote(&spot.word());
            if h.is_past() {
                if button(
                    ui,
                    "Compare",
                    "What's different between this and the song as it is",
                ) {
                    out.push(format!("compare {word}"));
                }
                self.bring_buttons(ui, &word, out);
            }
            if let Some(s) = h.shown.as_ref().filter(|s| !s.brief.is_empty()) {
                let new = RichText::new(format!("New: {}", s.brief)).size(t.size(0));
                ui.add(egui::Label::new(new.color(t.muted)).truncate());
            }
        });
    }

    /// Bring the selection, the selected track or a section over.
    fn bring_buttons(&self, ui: &mut egui::Ui, word: &str, out: &mut Vec<String>) {
        let button = |says: &str| egui::Button::new(says).min_size(vec2(ROW, ROW));
        let hint = "Into the song as it is. What's there becomes a take";
        let selected = self.edit.range.as_ref().filter(|r| r.first != MASTER);
        if selected.is_some() {
            let r = ui.add(button("Bring selection")).on_hover_text(hint);
            if r.explains("song.bring").clicked() {
                out.push(format!("bring {word}"));
            }
        }
        // The one the inspector shows, chosen or not.
        if let Some(n) = self.inspected().filter(|n| n.id != MASTER) {
            let short: String = n.name.chars().take(18).collect();
            let r = ui
                .add(button(&format!("Bring \u{201c}{short}\u{201d}")))
                .on_hover_text(hint);
            if r.explains("song.bring").clicked() {
                out.push(format!("bring {word} --track {}", quote(&n.id)));
            }
        }
        if !self.view.sections.is_empty() {
            let r = ui
                .add(button("Bring a section \u{25be}"))
                .on_hover_text(hint);
            let r = r.explains("song.bring");
            egui::Popup::menu(&r).show(|ui| {
                for (i, s) in self.view.sections.iter().enumerate() {
                    let name = bl_privacy::redact(&s.name);
                    if ui.add(button(&name)).clicked() {
                        out.push(format!("bring {word} --section \"#{}\"", i + 1));
                        ui.close();
                    }
                }
            });
        }
    }

    #[cfg(test)]
    pub(super) fn history_mark(&self) -> Option<String> {
        let h = &self.life;
        h.shown
            .as_ref()
            .and_then(|s| Some(h.mark(&s.spot)?.name.clone()))
    }
}

fn names_in(ui: &egui::Ui, t: &Theme, rows: &[Row], rect: Rect) {
    let p = ui.painter_at(rect.intersect(ui.clip_rect()));
    for (i, r) in rows.iter().enumerate() {
        let y = rect.top() + ROW * i as f32;
        let row = Rect::from_min_size(egui::pos2(rect.left(), y), vec2(rect.width(), ROW));
        if !ui.is_rect_visible(row) {
            continue;
        }
        let colour = match (&r.problem, r.open) {
            (Some(_), _) => t.signal,
            (None, true) => t.accent_bright,
            (None, false) => t.muted,
        };
        let name = match (&r.problem, r.sketch) {
            (Some(_), _) => format!("{} (can't be read)", r.name),
            (None, true) => format!("{} (sketch)", r.name),
            (None, false) => r.name.clone(),
        };
        let font = FontId::proportional(t.size(0));
        let mut job = egui::text::LayoutJob::simple_singleline(name, font, colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 2.0 * t.gap(1));
        let text = p.layout_job(job);
        let at = egui::pos2(row.left() + t.gap(1), row.center().y - text.size().y / 2.0);
        p.galley(at, text, colour);
    }
}

/// Each Alternate's sections, to choose from: a column for each section of the
/// song that's open. What's chosen is filled; what an Alternate doesn't have
/// is only a line. A tap chooses one, a swipe all it goes over, and a swipe
/// is one undo step.
fn cells_in(
    ui: &mut egui::Ui,
    t: &Theme,
    h: &mut History,
    sections: &[bl_model::Section],
    out: &mut Vec<String>,
) {
    let columns = sections.len();
    let apart = (ui.available_width() / columns.max(1) as f32).max(CELL);
    let wide = (apart * columns as f32).max(ui.available_width());
    let size = vec2(wide, ROW * h.rows.len() as f32);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let r = r.explains("song.comping");
    let seen = rect.intersect(ui.clip_rect());
    let p = ui.painter_at(seen);
    let column = |x: f32| (((x - rect.left()) / apart).floor().max(0.0) as usize).min(columns - 1);
    let row = |y: f32| ((y - rect.top()) / ROW).floor().max(0.0) as usize;
    let comp = sections.iter().any(|s| s.source.is_some());
    let has = |i: usize, k: usize| {
        let row = &h.rows[i];
        let own = comp && row.open; // it's what's being put together
        !own && bl_edit::bring::same_section(&row.sections, &sections[k]).is_some()
    };
    let chosen = |i: usize, k: usize| match &sections[k].source {
        Some(s) => s.alternate == h.rows[i].id,
        None => h.rows[i].open,
    };

    let mut swiped = std::mem::take(&mut h.swiped);
    swiped.resize(columns, None);
    if let Some(at) = r.interact_pointer_pos().filter(|_| columns > 0) {
        let (k, i) = (column(at.x), row(at.y).min(h.rows.len() - 1));
        // A quick hand skips some: from where it was a frame ago, or where it
        // came down, as it's only a drag once it has moved.
        let (was, down) = ui.input(|i| (at - i.pointer.delta(), i.pointer.press_origin()));
        let from = match (r.clicked(), r.drag_started()) {
            (true, _) => k,
            (_, true) => column(down.unwrap_or(at).x),
            _ => column(was.x),
        };
        let over = swiped.iter_mut().enumerate();
        for (k, choice) in over.take(from.max(k) + 1).skip(from.min(k)) {
            if has(i, k) {
                *choice = Some(i);
            }
        }
    }
    if r.clicked() || r.drag_stopped() {
        let one = |(k, i): (usize, &Option<usize>)| {
            let i = (*i)?;
            // Choosing what's chosen takes it as it is now, by a tap.
            let new = !chosen(i, k) || (comp && r.clicked());
            new.then(|| quote(&format!("#{}=alt:{}", k + 1, h.rows[i].id)))
        };
        let words: Vec<String> = swiped.iter().enumerate().filter_map(one).collect();
        if !words.is_empty() {
            if !comp {
                out.push("song.comp".into());
            }
            out.push(format!("section.choose {}", words.join(" ")));
        }
        swiped.clear();
    } else if !r.is_pointer_button_down_on() && !r.dragged() {
        swiped.clear();
    }

    let (first, last) = (row(seen.top()), row(seen.bottom()) + 1);
    let shown = column(seen.left())..(column(seen.right()) + 1).min(columns);
    for i in first..last.min(h.rows.len()) {
        for k in shown.clone() {
            let at = egui::pos2(rect.left() + apart * k as f32, rect.top() + ROW * i as f32);
            let cell = Rect::from_min_size(at, vec2(apart, ROW)).shrink2(vec2(1.5, 2.0));
            let own = comp && h.rows[i].open;
            if !own && !has(i, k) {
                p.hline(
                    cell.x_range(),
                    cell.center().y,
                    egui::Stroke::new(1.0, t.line),
                );
                continue;
            }
            let on = match swiped.get(k).copied().flatten() {
                Some(new) => new == i,
                None => !own && chosen(i, k),
            };
            let from = sections[k].source.as_ref().filter(|_| own);
            let from = from.and_then(|s| h.rows.iter().find(|r| r.id == s.alternate));
            let says = from.map_or(sections[k].name.as_str(), |r| r.name.as_str());
            let (fill, line, text) = match (on, own) {
                (true, _) => (t.accent_deep, t.accent, t.accent_bright),
                (false, false) => (t.raise, t.line, t.text),
                (false, true) => (egui::Color32::TRANSPARENT, t.line, t.muted),
            };
            let round = egui::CornerRadius::same(t.radius);
            p.rect(
                cell,
                round,
                fill,
                egui::Stroke::new(1.0, line),
                egui::StrokeKind::Inside,
            );
            let font = FontId::proportional(t.size(0));
            let mut job =
                egui::text::LayoutJob::simple_singleline(bl_privacy::redact(says), font, text);
            job.wrap = egui::text::TextWrapping::truncate_at_width(cell.width() - 2.0 * t.gap(1));
            let g = p.layout_job(job);
            let at = egui::pos2(cell.left() + t.gap(1), cell.center().y - g.size().y / 2.0);
            p.galley(at, g, text);
        }
    }
    h.swiped = swiped;
}

/// The marks, each in its own column, by when they were made. Only those in
/// view are drawn.
fn marks_in(ui: &mut egui::Ui, t: &Theme, h: &mut History, time: f64) {
    let columns = h.order.len();
    let apart = (ui.available_width() / columns.max(1) as f32).clamp(APART, 4.0 * APART);
    let wide = (apart * columns as f32).max(ui.available_width());
    let size = vec2(wide, ROW * h.rows.len() as f32);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let r = r.explains("song.history");
    let seen = rect.intersect(ui.clip_rect());
    let p = ui.painter_at(seen);
    let column = |x: f32| ((x - rect.left()) / apart).floor().max(0.0) as usize;
    let row = |y: f32| ((y - rect.top()) / ROW).floor().max(0.0) as usize;
    let centre = |(k, i): (usize, usize)| {
        let x = rect.left() + apart * (k as f32 + 0.5);
        egui::pos2(x, rect.top() + ROW * (i as f32 + 0.5))
    };

    if let Some(at) = r.interact_pointer_pos() {
        if r.drag_started() || h.dragged.is_none() {
            h.dragged = Some(row(at.y).min(h.rows.len().saturating_sub(1)));
        }
        let under = h.dragged.and_then(|i| h.under(i, column(at.x)));
        if let Some(spot) = under.filter(|s| h.at() != Some(s)) {
            h.wanted = Some((spot, time));
        }
        if r.clicked() || r.drag_stopped() {
            if let Some(w) = &mut h.wanted {
                w.1 = f64::NEG_INFINITY; // let go: that's the one
            }
        }
    }
    if !r.is_pointer_button_down_on() && !r.dragged() {
        h.dragged = None;
    }

    let (first, last) = (row(seen.top()), row(seen.bottom()) + 1);
    for (i, r) in h.rows.iter().enumerate().take(last).skip(first) {
        let y = rect.top() + ROW * (i as f32 + 0.5);
        let colour = if r.open { t.accent_dim } else { t.line };
        p.hline(seen.x_range(), y, egui::Stroke::new(1.0, colour));
    }
    let at = h.at().cloned();
    let last = (column(seen.right()) + 1).min(columns);
    for k in column(seen.left()).min(last)..last {
        let (i, m) = h.order[k];
        let (row, mark) = (&h.rows[i], &h.rows[i].marks[m]);
        let c = centre((k, i));
        let here = at
            .as_ref()
            .is_some_and(|s| s.version == mark.id && s.alternate == row.id);
        let colour = match (here, row.open) {
            (true, _) => t.accent_bright,
            (false, true) => t.accent,
            (false, false) => t.muted,
        };
        // Told apart by shape, not by colour alone.
        match mark.kind {
            MarkKind::Version => drop(p.circle_filled(c, 5.0, colour)),
            MarkKind::Automatic => drop(p.circle_filled(c, 2.5, colour)),
            MarkKind::Bounce => {
                p.rect_filled(Rect::from_center_size(c, vec2(9.0, 9.0)), 1.0, colour);
            }
            MarkKind::Export => {
                let up = [vec2(0.0, -6.0), vec2(6.0, 5.0), vec2(-6.0, 5.0)];
                let points = up.map(|v| c + v).to_vec();
                p.add(egui::Shape::convex_polygon(
                    points,
                    colour,
                    egui::Stroke::NONE,
                ));
            }
        }
        if here {
            p.circle_stroke(c, 9.0, egui::Stroke::new(1.5, t.accent_bright));
        }
    }
    if let Some(at) = r.hover_pos().filter(|_| !r.dragged()) {
        if let Some(m) = h.under(row(at.y), column(at.x)).and_then(|s| h.mark(&s)) {
            let says = format!("{} ({})", m.name, m.kind.word());
            r.on_hover_text_at_pointer(says);
        }
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod history_tests;
