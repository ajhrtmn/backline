//! Two windows about the song's files (alpha piece 3). One says what's wrong
//! with them, each thing with its fixes beside it, for the song that's open
//! or one that can't be opened. The other has the sounds nothing uses, and
//! the bin. Every button is a command line (`bl_commands::mend`); what reads
//! many files does it on a thread, and the window says so meanwhile.

use super::{App, SongRequest};
use crate::theme::Theme;
use bl_commands::mend::{self, size, Fix, Row, Sheet};
use bl_commands::mend::{clean, Binned, Planned, Search, Spare, Spares};
use bl_commands::quote;

use bl_web::Song;
use egui::{vec2, RichText};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

/// Most lines of one list that are drawn: beyond that nobody reads them.
const MOST: usize = 200;
/// A button for a finger.
const TALL: f32 = 32.0;

/// What came back from a thread.
enum Word {
    /// What's wrong, or `None` if the look was given up.
    Sheet(Result<Option<Sheet>, String>),
    Spares(Result<Option<Spares>, String>),
    /// Where missing sounds are, for this line to put them back.
    Found(String, Result<Box<Planned>, String>),
    /// A song that isn't open was mended; whether it's to be opened now.
    Mended(Result<String, String>, bool),
}

/// Something on its way. Gives up when it's let go of.
struct Job {
    from: Receiver<Word>,
    go_on: Arc<AtomicBool>,
    says: &'static str,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.go_on.store(false, Ordering::Relaxed);
    }
}

impl Job {
    fn start(
        ctx: &egui::Context,
        says: &'static str,
        work: impl FnOnce(&dyn Fn() -> bool) -> Word + Send + 'static,
    ) -> Job {
        let (to, from) = channel();
        let go_on = Arc::new(AtomicBool::new(true));
        let (go, ctx) = (go_on.clone(), ctx.clone());
        let work = move || {
            // The window was closed meanwhile: nobody listens.
            let _ = to.send(work(&|| go.load(Ordering::Relaxed)));
            ctx.request_repaint();
        };
        #[cfg(target_arch = "wasm32")]
        work();
        #[cfg(not(target_arch = "wasm32"))]
        // If there's no thread, its end of the channel goes: that's said.
        drop(
            std::thread::Builder::new()
                .name("mending".into())
                .spawn(work),
        );
        Job { from, go_on, says }
    }
}

#[derive(Default)]
pub(super) struct Mending {
    pub open: bool,
    pub cleaning: bool,
    /// The song that couldn't be opened, and what was said about it.
    closed: Option<(PathBuf, String)>,
    sheet: Option<Sheet>,
    /// The sheet is of before something changed.
    stale: bool,
    spares: Option<Result<Spares, String>>,
    job: Option<Job>,
    /// What came of the last thing done here; whether it went wrong.
    said: Option<(String, bool)>,
    /// A line that can't be taken back, asked about once more.
    sure: Option<String>,
    /// A line that waits for the folder it's to look in.
    asking: Option<String>,
    /// The same line once it's chosen, to be run.
    chosen: Option<String>,
    /// Of the song that's open: where its files are.
    root: PathBuf,
}

/// What a frame's buttons asked for.
enum Do {
    Line(String),
    /// Choose a folder for this line.
    Look(String),
    Sure(Option<String>),
    /// Read every sound to its end.
    Read,
    /// Do what's best, and open it.
    Open,
}

pub(super) fn button(ui: &mut egui::Ui, t: &Theme, label: &str, first: bool) -> bool {
    let mut b = egui::Button::new(label).min_size(vec2(0.0, TALL));
    if first {
        b = b.fill(t.accent_dim);
    }
    ui.add(b).clicked()
}

/// A button for what can't be taken back: it asks once more, in its place.
fn sure(
    ui: &mut egui::Ui,
    t: &Theme,
    asked: Option<&str>,
    (label, line, ask): (&str, &str, &str),
    out: &mut Vec<Do>,
) {
    if asked != Some(line) {
        if button(ui, t, label, false) {
            out.push(Do::Sure(Some(line.into())));
        }
        return;
    }
    ui.label(RichText::new(ask).color(t.text));
    if button(ui, t, "Yes, for good", false) {
        out.push(Do::Line(line.into()));
    }
    if button(ui, t, "Keep it", true) {
        out.push(Do::Sure(None));
    }
}

fn fix(ui: &mut egui::Ui, t: &Theme, f: &Fix, first: bool, out: &mut Vec<Do>) {
    ui.horizontal_wrapped(|ui| {
        if button(ui, t, &f.label, first) {
            out.push(Do::Line(f.line.clone()));
        }
        if f.looks && button(ui, t, "Look in a folder...", false) {
            out.push(Do::Look(f.line.clone()));
        }
        if !f.tells.is_empty() {
            let tells = RichText::new(bl_privacy::redact(&f.tells));
            ui.label(tells.size(t.size(0)).color(t.muted));
        }
    });
}

fn row(ui: &mut egui::Ui, t: &Theme, r: &Row, out: &mut Vec<Do>) {
    ui.add_space(t.gap(0));
    ui.label(RichText::new(bl_privacy::redact(&r.says)).color(t.text));
    for (i, f) in r.fixes.iter().enumerate() {
        fix(ui, t, f, i == 0 && r.stops, out);
    }
    ui.separator();
}

fn and_more(ui: &mut egui::Ui, t: &Theme, all: usize) {
    if all > MOST {
        let more = format!("and {} more", all - MOST);
        ui.label(RichText::new(more).color(t.muted));
    }
}

fn plural(n: usize, one: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    }
}

fn sounds(ui: &mut egui::Ui, t: &Theme, all: &[Spare]) {
    for s in all.iter().take(MOST) {
        let name = s.path.rsplit('/').next().unwrap_or(&s.path);
        let mut says = format!("{}  {}", bl_privacy::redact(name), size(s.bytes));
        if !s.versions.is_empty() {
            let first: Vec<_> = s.versions.iter().take(3).map(String::as_str).collect();
            says += &format!("  in {}", bl_privacy::redact(&first.join(", ")));
            if s.versions.len() > 3 {
                says += &format!(" and {} more", s.versions.len() - 3);
            }
        }
        ui.label(RichText::new(says).size(t.size(0)).color(t.muted));
    }
    and_more(ui, t, all.len());
}

impl Mending {
    /// Something in the song or its folder changed.
    pub fn changed(&mut self) {
        self.stale = true;
    }

    fn body(&self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<Do>) {
        let muted = |s: &str| RichText::new(s.to_owned()).color(t.muted);
        if let Some((root, _)) = &self.closed {
            let name = root.file_stem().unwrap_or_default().to_string_lossy();
            let name = bl_privacy::redact(&name);
            ui.label(RichText::new(format!("\"{name}\" couldn't be opened.")).color(t.text));
            ui.label(muted(
                "Its folder is as it was. Nothing in it changes until you choose, \
                 and every repair can be taken back.",
            ));
        }
        self.word(ui, t);
        let Some(s) = &self.sheet else {
            // It couldn't even be looked at.
            if let (Some((_, why)), None) = (&self.closed, &self.job) {
                ui.label(RichText::new(bl_privacy::redact(why)).color(t.solo));
            }
            return;
        };
        let busy = self.job.is_some();
        let stops = s.rows.iter().any(|r| r.stops);
        ui.add_enabled_ui(!busy, |ui| {
            if let Some((_, why)) = &self.closed {
                ui.add_space(t.gap(0));
                if stops {
                    if button(ui, t, "Mend it and open it", true) {
                        out.push(Do::Open);
                    }
                    ui.label(muted(
                        "Does the first thing below for each, or choose yourself:",
                    ));
                } else {
                    if !why.is_empty() {
                        ui.label(RichText::new(bl_privacy::redact(why)).color(t.solo));
                    }
                    if button(ui, t, "Open the song", true) {
                        out.push(Do::Open);
                    }
                }
                ui.separator();
            }
            if s.rows.is_empty() && self.closed.is_none() {
                ui.label(RichText::new("Nothing's wrong with the song's files.").color(t.text));
            }
            // Above the list, however long it is.
            for (last, label, line) in [
                (&s.undo, "Take it back", "mend.undo"),
                (&s.redo, "Do it again", "mend.redo"),
            ] {
                let Some(says) = last else { continue };
                ui.horizontal_wrapped(|ui| {
                    if button(ui, t, label, false) {
                        out.push(Do::Line(line.into()));
                    }
                    ui.label(muted(&bl_privacy::redact(says)));
                });
            }
            // One search finds all of them.
            let gone = |r: &&Row| r.fixes.first().is_some_and(|f| f.line == "mend.find");
            let gone = s.rows.iter().filter(gone).count();
            if gone > 1 {
                ui.horizontal_wrapped(|ui| {
                    if button(ui, t, &format!("Find all {gone} sounds"), true) {
                        out.push(Do::Line("mend.find".into()));
                    }
                    if button(ui, t, "Look in a folder...", false) {
                        out.push(Do::Look("mend.find".into()));
                    }
                });
                ui.separator();
            }
            for r in s.rows.iter().take(MOST) {
                row(ui, t, r, out);
            }
            and_more(ui, t, s.rows.len());
            ui.horizontal_wrapped(|ui| {
                if button(ui, t, "Read every sound", false) {
                    out.push(Do::Read);
                }
                let tells = "To its end, for damage nobody has heard yet.";
                ui.label(muted(tells).size(t.size(0)));
            });
            if s.originals > 0 && self.closed.is_none() {
                ui.horizontal_wrapped(|ui| {
                    let says = format!("Files from before the repairs: {}", size(s.originals));
                    ui.label(muted(&says));
                    let ask = (
                        "Let go of them...",
                        "mend.forget",
                        "The repairs can't be taken back after that.",
                    );
                    sure(ui, t, self.sure.as_deref(), ask, out);
                });
            }
        });
    }

    /// What's under way, or what came of the last thing.
    fn word(&self, ui: &mut egui::Ui, t: &Theme) {
        if let Some(j) = &self.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(j.says).color(t.text));
            });
        } else if let Some((says, wrong)) = &self.said {
            let c = if *wrong { t.solo } else { t.accent_bright };
            ui.label(RichText::new(bl_privacy::redact(says)).color(c));
        }
    }

    fn clean_body(&self, ui: &mut egui::Ui, t: &Theme, now_ms: i64, out: &mut Vec<Do>) {
        let muted = |s: String| RichText::new(s).color(t.muted);
        self.word(ui, t);
        match &self.spares {
            None => {}
            Some(Err(why)) => {
                ui.label(RichText::new(bl_privacy::redact(why)).color(t.solo));
            }
            Some(Ok(s)) => {
                let n = s.unused.len();
                let says = match n {
                    0 => "Every sound is used.".into(),
                    1 => format!("1 sound nothing uses, {}", size(Spares::bytes(&s.unused))),
                    n => format!(
                        "{n} sounds nothing uses, {}",
                        size(Spares::bytes(&s.unused))
                    ),
                };
                ui.label(RichText::new(says).color(t.text));
                if n > 0 {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(self.job.is_none(), |ui| {
                            if button(ui, t, "Move to the bin", true) {
                                out.push(Do::Line("clean.up".into()));
                            }
                        });
                        let days = clean::KEPT_DAYS;
                        let says = format!("Kept there for {days} days, to put back.");
                        ui.label(muted(says).size(t.size(0)));
                    });
                    sounds(ui, t, &s.unused);
                }
                if !s.only_versions.is_empty() {
                    ui.separator();
                    let n = plural(s.only_versions.len(), "sound");
                    let room = size(Spares::bytes(&s.only_versions));
                    let says = format!("{n} only older Versions use, {room}");
                    ui.label(RichText::new(says).color(t.text));
                    ui.label(muted("They stay, so those Versions still play.".into()));
                    sounds(ui, t, &s.only_versions);
                }
            }
        }
        let bin: &[Binned] = self.sheet.as_ref().map_or(&[], |s| &s.bin);
        if bin.is_empty() {
            return;
        }
        ui.separator();
        ui.label(RichText::new("THE BIN").size(t.size(0)).color(t.muted));
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            for b in bin.iter().take(MOST) {
                ui.horizontal_wrapped(|ui| {
                    if button(ui, t, "Put back", false) {
                        out.push(Do::Line(format!("bin.back {}", b.number)));
                    }
                    let days = (b.until_ms.saturating_sub(now_ms) / 86_400_000).max(0);
                    let what = plural(b.paths.len(), "sound");
                    let days = plural(days as usize, "more day");
                    let says = format!("{what}, {}, for {days}", size(b.bytes));
                    ui.label(RichText::new(says).color(t.text));
                });
            }
            and_more(ui, t, bin.len());
            ui.horizontal_wrapped(|ui| {
                let ask = (
                    "Empty the bin...",
                    "bin.empty",
                    "These sounds are gone for good then.",
                );
                sure(ui, t, self.sure.as_deref(), ask, out);
            });
        });
    }
}

impl App {
    /// Another song is open: look it over, and say so if something's wrong.
    /// A healthy one costs a glance, and nothing is shown.
    pub fn look_over(&mut self, song: &dyn Song, now_ms: i64) {
        self.mending = Mending::default();
        let Some(sheet) = song.mending(now_ms) else {
            return;
        };
        // Newer work in an autosave is asked about by itself, after a crash.
        let asked = |r: &Row| {
            let line = r.fixes.first().map_or("", |f| f.line.as_str());
            line.starts_with("mend.together") && line.contains("/Autosave/")
        };
        if !sheet.rows.iter().all(asked) {
            self.mending.open = true;
            self.mending.root = sheet.root.clone();
            self.mending.sheet = Some(sheet);
        }
    }

    /// A song couldn't be opened, and why: say what's wrong with it.
    pub fn cant_open(&mut self, root: &Path, why: &str) {
        self.mending = Mending {
            open: true,
            closed: Some((root.to_owned(), why.to_owned())),
            stale: true,
            ..Default::default()
        };
    }

    /// How many things the window says are wrong; none while it's closed.
    pub fn mending_shows(&self) -> usize {
        let m = &self.mending;
        let rows = m.sheet.as_ref().map_or(0, |s| s.rows.len());
        if m.open {
            rows
        } else {
            0
        }
    }

    /// The folder that was asked for.
    pub fn look_in(&mut self, folder: &Path) {
        if let Some(line) = self.mending.asking.take() {
            let folder = quote(&folder.to_string_lossy());
            self.mending.chosen = Some(format!("{line} {folder}"));
            self.mending.stale = true;
        }
    }

    pub(super) fn show_mending(&mut self, song: &dyn Song, on: Option<bool>) -> (String, bool) {
        let on = on.unwrap_or(!self.mending.open);
        if on && song.mending(self.now_ms).is_none() {
            return ("save the song to a folder first".into(), true);
        }
        self.mending.open = on;
        // One at a time: the other would lie behind it.
        self.mending.cleaning &= !on;
        self.mending.stale = true;
        self.mending.said = None;
        let word = if on { "open" } else { "closed" };
        (format!("The song's files are {word}"), false)
    }

    pub(super) fn show_cleaning(&mut self, song: &dyn Song, on: Option<bool>) -> (String, bool) {
        let on = on.unwrap_or(!self.mending.cleaning);
        if on && song.mending(self.now_ms).is_none() {
            return ("save the song to a folder first".into(), true);
        }
        self.mending.cleaning = on;
        self.mending.open &= !on;
        self.mending.stale = true;
        self.mending.spares = None;
        self.mending.said = None;
        let word = if on { "open" } else { "closed" };
        (format!("Clean Up is {word}"), false)
    }

    /// What came back, and what's to be looked at again. Before the frame is
    /// drawn, with the song at hand.
    pub(super) fn mending_frame(&mut self, ctx: &egui::Context, song: &mut dyn Song, now_ms: i64) {
        let came = match self.mending.job.as_ref().map(|j| j.from.try_recv()) {
            Some(Ok(w)) => Some(w),
            Some(Err(TryRecvError::Disconnected)) => {
                self.mending.said = Some(("that couldn't be looked at: try again".into(), true));
                self.mending.job = None;
                None
            }
            _ => None,
        };
        if let Some(w) = came {
            self.mending.job = None;
            self.word_came(song, w, now_ms);
        }
        let m = &mut self.mending;
        if !(m.open || m.cleaning) {
            // All it held goes with it, and what was under way.
            if m.sheet.is_some() || m.job.is_some() {
                *m = Mending::default();
            }
            return;
        }
        if !m.stale || m.job.is_some() {
            return;
        }
        m.stale = false;

        if let Some(line) = m.chosen.take() {
            return self.mend_line(ctx, song, line, now_ms);
        }
        if let Some((root, _)) = &m.closed {
            let root = root.clone();
            m.job = Some(Job::start(ctx, "Looking at the song...", move |go_on| {
                Word::Sheet(mend::sheet_at(&root, false, now_ms, go_on))
            }));
            return;
        }
        m.sheet = song.mending(now_ms);
        m.root = m.sheet.as_ref().map_or(PathBuf::new(), |s| s.root.clone());
        if m.cleaning && m.sheet.is_some() {
            match song.to_clean() {
                Ok(search) => m.job = Some(look_for_spares(ctx, search)),
                Err(e) => m.spares = Some(Err(e)),
            }
        }
    }

    fn word_came(&mut self, song: &mut dyn Song, w: Word, now_ms: i64) {
        let m = &mut self.mending;
        match w {
            Word::Sheet(Ok(Some(s))) => {
                if m.closed.is_none() && s.rows.is_empty() {
                    m.said = Some(("Every sound was read, and is whole.".into(), false));
                }
                m.sheet = Some(s);
            }
            Word::Sheet(Err(e)) => m.said = Some((e, true)),
            Word::Spares(Ok(Some(s))) => m.spares = Some(Ok(s)),
            Word::Spares(Err(e)) => m.spares = Some(Err(e)),
            Word::Sheet(Ok(None)) | Word::Spares(Ok(None)) => {}
            Word::Found(_, Err(e)) => m.said = Some((e, true)),
            Word::Found(line, Ok(planned)) => {
                song.expect_mend(*planned);
                self.run_mend(song, &line, now_ms);
            }
            Word::Mended(Ok(says), true) => {
                if !says.is_empty() {
                    m.said = Some((says, false));
                }
                let Some((root, _)) = &m.closed else { return };
                self.saved.requests.push(SongRequest::Open {
                    path: Some(root.to_string_lossy().into_owned()),
                    version: None,
                });
            }
            Word::Mended(done, _) => {
                let wrong = done.is_err();
                m.said = Some((done.unwrap_or_else(|e| e), wrong));
                m.stale = true;
                if let Some((_, why)) = &mut m.closed {
                    why.clear(); // that was before
                }
            }
        }
    }

    /// Run a line that a button here has, and say what came of it here.
    fn run_mend(&mut self, song: &mut dyn Song, line: &str, now_ms: i64) {
        self.run(song, line, now_ms);
        self.mending.said = self.answer.clone();
        self.mending.stale = true;
        self.see(song);
    }

    /// What reads through folders does so on a thread first.
    fn mend_line(&mut self, ctx: &egui::Context, song: &mut dyn Song, line: String, now_ms: i64) {
        let m = &mut self.mending;
        m.sure = None;
        if let Some((root, _)) = &m.closed {
            let root = root.clone();
            m.job = Some(Job::start(ctx, "Mending...", move |_| {
                let done = mend::mend_closed(&root, &line, now_ms);
                Word::Mended(done.map_err(|e| e.to_string()), false)
            }));
        } else if mend::searches(&line) {
            let root = m.root.clone();
            m.job = Some(Job::start(ctx, "Looking for it...", move |_| {
                let found = mend::work_out(&root, &line, now_ms);
                Word::Found(line, found.map(Box::new))
            }));
        } else {
            if let (true, Some(Ok(s))) = (line == "clean.up", &m.spares) {
                song.expect_clean(s.clone());
            }
            self.run_mend(song, &line, now_ms);
        }
    }

    pub(super) fn mending_windows(
        &mut self,
        ctx: &egui::Context,
        song: &mut dyn Song,
        now_ms: i64,
    ) {
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let wide = 520.0f32.min(screen.width() - 32.0).max(120.0);
        let tall = (screen.height() - 140.0).max(120.0);
        let mut out = Vec::new();
        let shown =
            |title: &str, id: &str, open: &mut bool, draw: &mut dyn FnMut(&mut egui::Ui)| {
                egui::Window::new(title)
                    .id(egui::Id::unique(id))
                    .open(open)
                    .collapsible(false)
                    .resizable(false)
                    .default_pos(screen.center_top() + vec2(-wide / 2.0, 70.0))
                    .show(ctx, |ui| {
                        ui.set_width(wide);
                        egui::ScrollArea::vertical().max_height(tall).show(ui, draw);
                    });
            };
        if self.mending.open {
            let title = match self.mending.closed {
                Some(_) => "This song needs mending",
                None => "The song's files",
            };
            let mut open = true;
            shown(title, "mending", &mut open, &mut |ui| {
                self.mending.body(ui, &t, &mut out)
            });
            self.mending.open = open;
        }
        if self.mending.cleaning {
            let mut open = true;
            shown("Clean Up", "cleaning", &mut open, &mut |ui| {
                self.mending.clean_body(ui, &t, now_ms, &mut out)
            });
            self.mending.cleaning = open;
        }
        for d in out {
            match d {
                Do::Line(line) => self.mend_line(ctx, song, line, now_ms),
                Do::Sure(line) => self.mending.sure = line,
                Do::Look(line) => {
                    self.mending.asking = Some(line);
                    self.saved.requests.push(SongRequest::LookIn);
                }
                Do::Read => self.read_every_sound(ctx, song, now_ms),
                Do::Open => {
                    let Some((root, _)) = &self.mending.closed else {
                        continue;
                    };
                    let root = root.clone();
                    let work = move |_: &dyn Fn() -> bool| {
                        let done = mend::mend_to_open(&root, now_ms);
                        // What was done stays, whether or not it opens now.
                        Word::Mended(done.map(|d| d.join(". ")), true)
                    };
                    self.mending.job = Some(Job::start(ctx, "Mending...", work));
                }
            }
        }
    }

    fn read_every_sound(&mut self, ctx: &egui::Context, song: &dyn Song, now_ms: i64) {
        let m = &mut self.mending;
        let root = match &m.closed {
            Some((root, _)) => root.clone(),
            None => m.root.clone(),
        };
        let now = match m.closed {
            Some(_) => None,
            None => song.now(),
        };
        m.said = None;
        m.job = Some(Job::start(ctx, "Reading every sound...", move |go_on| {
            Word::Sheet(mend::sheet_read(&root, now.as_ref(), now_ms, go_on))
        }));
    }
}

fn look_for_spares(ctx: &egui::Context, search: Search) -> Job {
    Job::start(ctx, "Looking through the song and its Versions...", |go| {
        Word::Spares(search.look(go).map_err(|e| e.to_string()))
    })
}

#[cfg(test)]
#[path = "mending_tests.rs"]
mod tests;
