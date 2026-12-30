//! The browser (right pane): the sound library, searched and heard in the
//! song's key and tempo, and dragged onto tracks.
//!
//! What a sound is and how it follows the song are decided elsewhere
//! (`bl-library`, `bl-loops`), so the list, the preview and the drop always
//! agree. This file keeps one window of the list at a time, so a library of
//! any size draws as fast as a small one.

use crate::edit::EditState;
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::library::{LibraryState, Sound, SoundLibrary, SoundQuery, MAX_PAGE};
use bl_commands::quote;
use bl_loops::{fit, Follow, Key, Song};
use bl_model::Stretch;
use bl_web::SongView;
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind};

/// Rows fetched at a time.
const PAGE: usize = 200;
const ROW: f32 = 40.0;
/// How often the library is asked how it's getting on, in seconds.
const ASK_EVERY: f64 = 0.4;
pub const WIDTH_MIN: f32 = 240.0;
pub const WIDTH_MAX: f32 = 520.0;
/// The preview's own level, dB: its range and where it starts.
pub const LEVEL_MIN: f64 = -60.0;
pub const LEVEL_MAX: f64 = 6.0;
const LEVEL_START: f64 = -6.0;

/// What to play, and how it follows the song.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewRequest {
    pub path: String,
    pub stretch: Stretch,
    /// The song's tempo it's played for.
    pub bpm: f64,
    /// Once through (a one-shot) rather than round and round.
    pub once: bool,
}

/// Asked of the shell, which has the audio.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewAsk {
    Play(PreviewRequest),
    Stop,
    /// dB; [`LEVEL_MIN`] is silent.
    Level(f64),
}

/// How the preview is getting on, from the shell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewStatus {
    /// The sound last asked for; empty when stopped.
    pub path: String,
    pub loading: bool,
    /// Loaded, and starts on the next bar.
    pub waiting: bool,
    pub playing: bool,
    /// Through the sound, 0 to 1.
    pub progress: f32,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    All,
    Loops,
    OneShots,
}

/// A sound being heard.
struct Heard {
    sound: Sound,
    /// The place in the song whose tempo it follows.
    at: i64,
    sent: Option<PreviewRequest>,
    /// When it was last asked for or seen sounding (egui's clock).
    alive: f64,
}

pub struct Browser {
    text: String,
    kind: Kind,
    fits: bool,
    favourites: bool,
    folder: Option<String>,
    pub follow: Follow,
    level_db: f64,
    pub width: f32,
    /// The edit cursor, where a sound would land, and where the song is
    /// while it plays: the tempo can differ along the song.
    pub cursor: i64,
    pub playhead: Option<i64>,

    state: LibraryState,
    /// There is a library here at all.
    open: bool,
    asked_at: Option<f64>,
    /// The search the rows below answer.
    answered: Option<(SoundQuery, u64)>,
    total: usize,
    first: usize,
    rows: Vec<Sound>,
    trouble: Option<String>,
    /// The first row on screen, as last drawn.
    top: usize,
    seen: usize,

    /// The chosen row, and whether the list has the arrow keys.
    chosen: Option<usize>,
    active: bool,
    jump: bool,
    dragging: Option<(Sound, Stretch)>,

    heard: Option<Heard>,
    status: PreviewStatus,
    asks: Vec<PreviewAsk>,
    /// The shell can play sounds (the page can't yet).
    pub audible: bool,
    /// The user wants to pick a folder with the system's own window.
    choose_folder: bool,
}

impl Default for Browser {
    fn default() -> Self {
        Browser {
            text: String::new(),
            kind: Kind::All,
            fits: false,
            favourites: false,
            folder: None,
            follow: Follow::default(),
            level_db: LEVEL_START,
            width: 300.0,
            cursor: 0,
            playhead: None,
            state: LibraryState::default(),
            open: false,
            asked_at: None,
            answered: None,
            total: 0,
            first: 0,
            rows: Vec::new(),
            trouble: None,
            top: 0,
            seen: 20,
            chosen: None,
            active: false,
            jump: false,
            dragging: None,
            heard: None,
            status: PreviewStatus::default(),
            asks: vec![PreviewAsk::Level(LEVEL_START)],
            audible: false,
            choose_folder: false,
        }
    }
}

/// The song, as loops follow it at a place in it (a sample).
pub fn song_of(view: &SongView, at: i64) -> Song {
    Song {
        tempo: view.tempo.bpm_at(view.tempo.quarter(at as f64)),
        key: view.key.parse::<Key>().ok(),
    }
}

/// "100 BPM · A minor · drums".
fn facts_text(s: &Sound) -> String {
    let f = &s.facts;
    let mut parts = Vec::new();
    if let Some(t) = f.tempo.filter(|_| f.is_loop()) {
        parts.push(format!("{} BPM", (t * 10.0).round() / 10.0));
    }
    if let Some(k) = f.key {
        parts.push(k.to_string());
    }
    if f.drums {
        parts.push("drums".into());
    }
    if f.one_shot == Some(true) {
        parts.push("one-shot".into());
    }
    parts.join(" · ")
}

/// `audio.import` or `track.import` for a drop: the same numbers as the
/// preview.
fn import_line(sound: &Sound, how: Stretch, track: Option<&str>, at: i64) -> String {
    let mut line = match track {
        Some(t) => format!("audio.import {} {}", quote(t), quote(&sound.path)),
        None => format!("track.import {}", quote(&sound.path)),
    };
    line += &format!(" --at {}", at.max(0));
    if how.speed != 1.0 {
        line += &format!(" --speed {}", how.speed * 100.0);
    }
    if how.transpose != 0 {
        line += &format!(" --transpose {}", how.transpose);
    }
    line
}

impl Browser {
    pub fn take_asks(&mut self) -> Vec<PreviewAsk> {
        std::mem::take(&mut self.asks)
    }

    pub fn take_choose_folder(&mut self) -> bool {
        std::mem::take(&mut self.choose_folder)
    }

    pub fn set_status(&mut self, s: PreviewStatus) {
        self.status = s;
    }

    /// Something the library answers may have changed: ask again now.
    pub fn stale(&mut self) {
        self.asked_at = None;
    }

    pub fn level_db(&self) -> f64 {
        self.level_db
    }

    pub fn set_level(&mut self, db: f64) {
        if db.is_finite() {
            self.level_db = db.clamp(LEVEL_MIN, LEVEL_MAX);
            self.asks.push(PreviewAsk::Level(self.level_db));
        }
    }

    pub fn previewing(&self) -> Option<&str> {
        self.heard.as_ref().map(|h| h.sound.path.as_str())
    }

    /// Hear a sound (from a row, or `loop.play`).
    pub fn play(&mut self, sound: Sound) -> Result<String, String> {
        if !self.audible {
            return Err("previews play in the desktop app; this page has no audio yet".into());
        }
        let name = sound.name.clone();
        self.heard = Some(Heard {
            sound,
            at: self.playhead.unwrap_or(self.cursor),
            sent: None,
            alive: f64::INFINITY,
        });
        Ok(format!("previewing {name}"))
    }

    pub fn stop(&mut self) {
        if self.heard.take().is_some() {
            self.asks.push(PreviewAsk::Stop);
        }
    }

    fn query(&self, view: &SongView) -> SoundQuery {
        SoundQuery {
            text: self.text.trim().to_owned(),
            loops: match self.kind {
                Kind::All => None,
                Kind::Loops => Some(true),
                Kind::OneShots => Some(false),
            },
            fits: self.fits.then(|| song_of(view, self.cursor)),
            favourites: self.favourites,
            folder: self.folder.clone(),
            tempo: None,
            key: None,
            offset: 0,
            limit: PAGE.min(MAX_PAGE),
        }
    }

    /// Before drawing: is there anything new to ask the library?
    pub fn wants_library(&self, view: &SongView, now: f64) -> bool {
        self.asked_at.is_none_or(|t| now - t >= ASK_EVERY)
            || self.answered.as_ref().map(|a| &a.0) != Some(&self.query(view))
            || !self.covers()
    }

    /// The rows on screen are among the ones fetched.
    fn covers(&self) -> bool {
        let last = (self.top + self.seen).min(self.total);
        self.top.min(last) >= self.first && last <= self.first + self.rows.len()
    }

    pub fn ask(&mut self, lib: &mut dyn SoundLibrary, view: &SongView, now: f64) {
        self.open = true;
        if self.asked_at.is_none_or(|t| now - t >= ASK_EVERY) {
            self.state = lib.state();
            self.asked_at = Some(now);
            if let Some(f) = &self.folder {
                if !self.state.folders.iter().any(|x| x.path == *f) {
                    self.folder = None;
                }
            }
        }
        let q = self.query(view);
        let new = self.answered.as_ref().map(|a| &a.0) != Some(&q);
        let revised = self
            .answered
            .as_ref()
            .is_some_and(|a| a.1 != self.state.revision);
        if new {
            self.top = 0;
            self.chosen = None;
            self.jump = true;
        }
        if !(new || revised || !self.covers()) {
            return;
        }
        // The row chosen stays chosen while a scan fills the list around it.
        let chosen = self
            .chosen
            .and_then(|i| self.row(i))
            .map(|s| s.path.clone());
        let offset = self.top.saturating_sub(PAGE / 4);
        let page = lib.search(&SoundQuery {
            offset,
            ..q.clone()
        });
        self.answered = Some((q, self.state.revision));
        match page {
            Ok(p) => {
                self.trouble = None;
                self.total = p.total;
                self.first = offset;
                self.rows = p.sounds;
                if self.top >= p.total && offset > 0 {
                    // The list got shorter than where it was scrolled to.
                    self.top = 0;
                    self.first = 0;
                    self.rows.clear();
                    self.answered = None;
                }
                if let Some(path) = chosen {
                    if let Some(i) = self.rows.iter().position(|s| s.path == path) {
                        self.chosen = Some(self.first + i);
                    }
                }
            }
            Err(e) => {
                self.trouble = Some(e);
                self.total = 0;
                self.first = 0;
                self.rows.clear();
            }
        }
    }

    fn row(&self, i: usize) -> Option<&Sound> {
        self.rows.get(i.checked_sub(self.first)?)
    }

    /// Keep what is heard in the song's key and tempo, and notice when it
    /// has finished. Every frame.
    pub fn follow_song(&mut self, view: &SongView, now: f64) {
        let Some(h) = &mut self.heard else { return };
        let song = song_of(view, h.at);
        let want = PreviewRequest {
            path: h.sound.path.clone(),
            stretch: fit(&h.sound.facts, &song, self.follow),
            bpm: song.tempo,
            once: !h.sound.facts.is_loop(),
        };
        if h.sent.as_ref() != Some(&want) {
            h.alive = now;
            h.sent = Some(want.clone());
            self.asks.push(PreviewAsk::Play(want));
            return;
        }
        let s = &self.status;
        if s.path == want.path && (s.loading || s.waiting || s.playing) {
            h.alive = now;
        } else if want.once && s.error.is_none() && now - h.alive > 0.5 {
            self.heard = None;
        }
    }

    /// Arrow keys walk the list and play each sound; Enter puts it on the
    /// selected track at the cursor; Escape stops. Other keys aren't ours.
    pub fn key(
        &mut self,
        key: egui::Key,
        view: &SongView,
        edit: &EditState,
        out: &mut Vec<String>,
    ) -> bool {
        if !self.active || self.total == 0 {
            return false;
        }
        match key {
            egui::Key::ArrowDown | egui::Key::ArrowUp => {
                let i = match (self.chosen, key) {
                    (None, _) => 0,
                    (Some(i), egui::Key::ArrowDown) => (i + 1).min(self.total - 1),
                    (Some(i), _) => i.saturating_sub(1),
                };
                self.chosen = Some(i);
                self.jump = true;
                if let Some(s) = self.row(i).cloned() {
                    if self.audible {
                        out.push(format!("loop.play {}", quote(&s.path)));
                    }
                }
                true
            }
            egui::Key::Enter => {
                if let Some(s) = self.chosen.and_then(|i| self.row(i)) {
                    out.push(self.add_line(s, view, edit));
                }
                true
            }
            egui::Key::Escape if self.heard.is_some() => {
                out.push("loop.stop".into());
                true
            }
            _ => false,
        }
    }

    /// Onto the selected track at the cursor, or a new track.
    fn add_line(&self, s: &Sound, view: &SongView, edit: &EditState) -> String {
        let how = fit(&s.facts, &song_of(view, edit.cursor), self.follow);
        let track = edit
            .selected_track
            .as_ref()
            .and_then(|id| view.nodes.iter().find(|n| n.id == *id))
            .filter(|n| n.kind == "audio_track")
            .map(|n| n.called.as_str());
        import_line(s, how, track, edit.cursor)
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        view: &SongView,
        edit: &EditState,
        out: &mut Vec<String>,
    ) {
        if !self.open {
            ui.label(
                RichText::new("There's no sound library here.")
                    .size(t.size(0))
                    .color(t.muted),
            );
            return;
        }
        // A press anywhere else gives the arrow keys back to the song.
        let pane = ui.available_rect_before_wrap();
        if ui.input(|i| i.pointer.any_pressed())
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !pane.contains(p))
        {
            self.active = false;
        }
        self.filters(ui, view, out);
        ui.add_space(t.gap(0));
        self.summary(ui, t);
        egui::Panel::bottom("preview")
            .frame(egui::Frame::new().inner_margin(vec2(0.0, t.gap(1))))
            .show(ui, |ui| self.preview_bar(ui, t, view, out));
        self.list(ui, t, view, edit, out);
        if self.state.scanning || self.state.to_hear > 0 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(ASK_EVERY));
        }
        if self.heard.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    fn filters(&mut self, ui: &mut egui::Ui, view: &SongView, out: &mut Vec<String>) {
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut self.text)
                    .hint_text("Search sounds")
                    .char_limit(200)
                    .desired_width(f32::INFINITY),
            )
            .explains("browser.search");
        if r.changed() || r.has_focus() {
            self.active = false;
        }
        // Down from the search box goes into the list.
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            || r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowDown))
        {
            r.surrender_focus();
            self.active = true;
            if self.chosen.is_none() && self.total > 0 {
                self.chosen = Some(0);
            }
        }
        ui.horizontal_wrapped(|ui| {
            for (k, name) in [
                (Kind::All, "All"),
                (Kind::Loops, "Loops"),
                (Kind::OneShots, "One-shots"),
            ] {
                if ui
                    .selectable_label(self.kind == k, name)
                    .explains("browser.kind")
                    .clicked()
                {
                    self.kind = k;
                }
            }
            let to = if view.key.is_empty() {
                format!("{:.0} BPM", view.tempo_bpm)
            } else {
                format!("{:.0} BPM, {}", view.tempo_bpm, view.key)
            };
            if ui
                .selectable_label(self.fits, "Fits")
                .on_hover_text(format!("Only sounds near this song ({to})"))
                .explains("browser.fits")
                .clicked()
            {
                self.fits = !self.fits;
            }
            if ui
                .selectable_label(self.favourites, "★ Favourites")
                .clicked()
            {
                self.favourites = !self.favourites;
            }
        });
        ui.horizontal(|ui| {
            let short = |p: &str| -> String {
                let name = p.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(p);
                name.chars().take(28).collect()
            };
            let shown = self.folder.as_deref().map_or("Every folder".into(), short);
            ui.menu_button(format!("{shown} ▾"), |ui| {
                if ui
                    .selectable_label(self.folder.is_none(), "Every folder")
                    .clicked()
                {
                    self.folder = None;
                    ui.close();
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for f in &self.state.folders {
                            let mut label = format!("{} · {}", short(&f.path), f.sounds);
                            if f.missing {
                                label += " · not there now";
                            }
                            let on = self.folder.as_deref() == Some(f.path.as_str());
                            let r = ui.selectable_label(on, label).on_hover_text(&f.path);
                            if r.clicked() {
                                self.folder = Some(f.path.clone());
                                ui.close();
                            }
                            r.context_menu(|ui| {
                                if ui
                                    .button("Take out of the library")
                                    .on_hover_text("The files stay where they are")
                                    .clicked()
                                {
                                    out.push(format!("library.remove {}", quote(&f.path)));
                                    ui.close();
                                }
                            });
                        }
                    });
                ui.separator();
                if ui.button("Look through them again").clicked() {
                    out.push("library.scan".into());
                    ui.close();
                }
            })
            .response
            .explains("browser.folders");
            if ui
                .button("+ Folder")
                .on_hover_text("Add a folder of loops and samples. The files stay where they are.")
                .clicked()
            {
                self.choose_folder = true;
            }
        });
    }

    fn summary(&self, ui: &mut egui::Ui, t: &Theme) {
        let s = &self.state;
        let mut parts = vec![match self.total {
            1 => "1 sound".to_owned(),
            n => format!("{} sounds", thousands(n)),
        }];
        if s.scanning {
            parts.push("looking through folders".into());
        } else if s.to_hear > 0 {
            parts.push(format!("listening to {} more", thousands(s.to_hear)));
        }
        ui.add(
            egui::Label::new(
                RichText::new(parts.join(" · "))
                    .size(t.size(0))
                    .color(t.muted),
            )
            .truncate(),
        );
        for n in s.notice.iter().chain(&self.trouble) {
            ui.label(RichText::new(n).size(t.size(0)).color(t.accent));
        }
    }

    fn list(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        view: &SongView,
        edit: &EditState,
        out: &mut Vec<String>,
    ) {
        if self.total == 0 {
            let msg = if self.state.folders.is_empty() {
                "Add a folder of loops and samples to search and hear them here, in this song's key and tempo."
            } else if self.state.scanning {
                "Looking through your folders…"
            } else {
                "Nothing matches."
            };
            ui.label(RichText::new(msg).color(t.muted));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("sounds")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.jump) {
            // Bring the chosen row into view, moving no further than needed.
            let i = self.chosen.unwrap_or(0);
            let seen = self.seen.saturating_sub(2).max(1);
            if self.chosen.is_none() {
                area = area.vertical_scroll_offset(0.0);
            } else if i < self.top {
                area = area.vertical_scroll_offset(i as f32 * ROW);
            } else if i >= self.top + seen {
                area = area.vertical_scroll_offset((i + 1 - seen) as f32 * ROW);
            }
        }
        let song = song_of(view, edit.cursor);
        let total = self.total;
        let mut range = 0..0;
        area.show_rows(ui, ROW, total, |ui, r| {
            range = r.clone();
            for i in r {
                let (rect, resp) = ui
                    .allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click_and_drag());
                // Not fetched yet: next frame has it.
                let Some(s) = self.row(i).cloned() else {
                    continue;
                };
                self.draw_row(ui, t, rect, &resp, i, &s, &song, view, edit, out);
            }
        });
        if (range.start, range.len()) != (self.top, self.seen) {
            self.top = range.start;
            self.seen = range.len();
            if !self.covers() {
                ui.ctx().request_repaint();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        rect: Rect,
        resp: &egui::Response,
        i: usize,
        s: &Sound,
        song: &Song,
        view: &SongView,
        edit: &EditState,
        out: &mut Vec<String>,
    ) {
        let how = fit(&s.facts, song, self.follow);
        let heard = self.previewing() == Some(s.path.as_str());
        let p = ui.painter_at(rect);
        let inner = rect.shrink2(vec2(2.0, 1.0));
        if self.chosen == Some(i) {
            p.rect_filled(inner, CornerRadius::same(4), t.accent_deep);
        } else if resp.hovered() {
            p.rect_filled(inner, CornerRadius::same(4), t.raise);
        }
        let star = Rect::from_min_size(
            pos2(rect.right() - 26.0, rect.top()),
            vec2(24.0, rect.height()),
        );
        let text = |at: egui::Pos2, words: &str, size: f32, colour, width: f32| {
            let mut job = egui::text::LayoutJob::simple_singleline(
                words.into(),
                FontId::proportional(size),
                colour,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
            let g = ui.fonts_mut(|f| f.layout_job(job));
            p.galley(at, g, colour);
        };
        let left = inner.left() + 6.0;
        let room = star.left() - left - 4.0;
        let mark = if heard { "▸ " } else { "" };
        text(
            pos2(left, inner.top() + 3.0),
            &format!("{mark}{}", s.name),
            t.size(2),
            if heard { t.accent_bright } else { t.text },
            room,
        );
        // How far it moves, on the right where the eye can run down it.
        let mut facts_room = room;
        if !how.is_none() {
            let g = p.layout_no_wrap(how.to_string(), FontId::monospace(t.size(0)), t.accent);
            facts_room -= g.size().x + 8.0;
            p.galley(
                pos2(star.left() - 4.0 - g.size().x, inner.bottom() - 16.0),
                g,
                t.accent,
            );
        }
        let facts = facts_text(s);
        let facts = if facts.is_empty() { &s.place } else { &facts };
        text(
            pos2(left, inner.bottom() - 16.0),
            facts,
            t.size(0),
            t.muted,
            facts_room,
        );
        let sr = ui.interact(star, resp.id.with("star"), Sense::click());
        if s.favourite || resp.hovered() || sr.hovered() {
            p.text(
                star.center(),
                Align2::CENTER_CENTER,
                if s.favourite { "★" } else { "☆" },
                FontId::proportional(t.size(2)),
                if s.favourite { t.accent } else { t.muted },
            );
        }
        let sr = sr.on_hover_text(if s.favourite {
            "Take it out of your favourites"
        } else {
            "Make it a favourite"
        });
        sr.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, s.favourite, "Favourite")
        });
        if sr.clicked() {
            out.push(format!("library.favourite {}", quote(&s.path)));
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                self.chosen == Some(i),
                format!("{}, {}", s.name, facts_text(s)),
            )
        });
        if resp.clicked() {
            self.chosen = Some(i);
            self.active = true;
            out.push(if heard {
                "loop.stop".into()
            } else {
                format!("loop.play {}", quote(&s.path))
            });
        }
        if resp.drag_started() {
            self.chosen = Some(i);
            self.dragging = Some((s.clone(), how));
        }
        resp.context_menu(|ui| {
            if ui.button("Add at the cursor").clicked() {
                out.push(self.add_line(s, view, edit));
                ui.close();
            }
            let label = if s.favourite {
                "Take out of favourites"
            } else {
                "Make it a favourite"
            };
            if ui.button(label).clicked() {
                out.push(format!("library.favourite {}", quote(&s.path)));
                ui.close();
            }
        });
        if !resp.dragged() && !resp.context_menu_opened() {
            resp.clone().on_hover_text(if s.place.is_empty() {
                s.path.clone()
            } else {
                format!("{}\n{}", s.place, s.path)
            });
        }
    }

    fn preview_bar(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        view: &SongView,
        out: &mut Vec<String>,
    ) {
        let heard = self
            .heard
            .as_ref()
            .map(|h| (h.sound.name.clone(), h.sent.as_ref().map(|r| r.stretch)));
        ui.horizontal(|ui| {
            let (label, tip) = if heard.is_some() {
                ("■", "Stop the preview")
            } else {
                ("▸", "Hear the chosen sound")
            };
            let chosen = self
                .chosen
                .and_then(|i| self.row(i))
                .map(|s| s.path.clone());
            if ui
                .add_enabled(
                    heard.is_some() || chosen.is_some(),
                    egui::Button::new(label),
                )
                .on_hover_text(tip)
                .explains("browser.preview")
                .clicked()
            {
                match chosen {
                    _ if heard.is_some() => out.push("loop.stop".into()),
                    Some(path) => out.push(format!("loop.play {}", quote(&path))),
                    None => {}
                }
            }
            let s = &self.status;
            let words = match &heard {
                None => "Click a sound to hear it".to_owned(),
                Some((name, how)) => {
                    let doing = if let Some(e) = &s.error {
                        e.clone()
                    } else if s.loading {
                        "getting it ready".into()
                    } else if s.waiting {
                        "starts on the next bar".into()
                    } else {
                        how.filter(|h| !h.is_none())
                            .map_or("as recorded".into(), |h| h.to_string())
                    };
                    format!("{name} · {doing}")
                }
            };
            let colour = if s.error.is_some() && heard.is_some() {
                t.clip
            } else {
                t.muted
            };
            ui.add(
                egui::Label::new(RichText::new(&words).size(t.size(0)).color(colour)).truncate(),
            )
            .on_hover_text(words);
        });
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
        ui.painter().rect_filled(bar, CornerRadius::same(1), t.line);
        if self.status.playing && heard.is_some() {
            let mut done = bar;
            done.set_width(bar.width() * self.status.progress.clamp(0.0, 1.0));
            ui.painter()
                .rect_filled(done, CornerRadius::same(1), t.accent);
        }
        ui.horizontal(|ui| {
            for (on, name, tip) in [
                (
                    self.follow.key,
                    "Key",
                    if view.key.is_empty() {
                        "Play sounds in the song's key (set one with KEY at the top)".to_owned()
                    } else {
                        format!("Play sounds in the song's key, {}", view.key)
                    },
                ),
                (
                    self.follow.tempo,
                    "Tempo",
                    format!("Play loops at the song's tempo, {:.1}", view.tempo_bpm),
                ),
            ] {
                let label = format!("{} {name}", if on { "●" } else { "○" });
                if ui
                    .selectable_label(on, label)
                    .on_hover_text(tip)
                    .explains("browser.follow")
                    .clicked()
                {
                    out.push(format!(
                        "loop.follow {} {}",
                        name.to_lowercase(),
                        if on { "off" } else { "on" }
                    ));
                }
            }
            let mut db = self.level_db;
            ui.spacing_mut().slider_width = (ui.available_width() - 60.0).clamp(30.0, 140.0);
            let r = ui
                .add(
                    egui::Slider::new(&mut db, LEVEL_MIN..=LEVEL_MAX).custom_formatter(|v, _| {
                        if v <= LEVEL_MIN {
                            "off".into()
                        } else {
                            format!("{v:.0} dB")
                        }
                    }),
                )
                .on_hover_text("The preview's own level. It never changes the mix.")
                .explains("browser.level");
            if r.changed() && db != self.level_db {
                self.set_level(db);
            }
        });
    }

    /// A sound being dragged: where it would land, and the drop. After the
    /// tracks are drawn.
    pub fn drag(
        &mut self,
        ctx: &egui::Context,
        t: &Theme,
        view: &SongView,
        edit: &EditState,
        rows: &[(String, Rect)],
        out: &mut Vec<String>,
    ) {
        let Some((s, how)) = self.dragging.clone() else {
            return;
        };
        let (pos, down, free, escape) = ctx.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.modifiers.command,
                i.key_pressed(egui::Key::Escape),
            )
        });
        let Some(pos) = pos.filter(|_| !escape) else {
            self.dragging = None;
            return;
        };
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("sound drag"),
        ));
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let lanes = edit.lanes;
        let mut line = None;
        let mut label = s.name.clone();
        if lanes.contains(pos) && pos.y > lanes.top() + edit.ruler {
            let at = edit.drop_at(view, pos.x, free);
            let len = s
                .seconds
                .map(|sec| sec / how.speed * f64::from(view.sample_rate));
            let x0 = lanes.left() + edit.timeline.x_of(at as f64) as f32;
            let x1 = len.map_or(x0 + 80.0, |l| {
                lanes.left() + edit.timeline.x_of(at as f64 + l) as f32
            });
            let over = rows.iter().find(|(_, r)| r.y_range().contains(pos.y));
            let track = over.and_then(|(id, _)| view.nodes.iter().find(|n| n.id == *id));
            let bottom = rows
                .last()
                .map_or(lanes.top() + edit.ruler, |r| r.1.bottom());
            match (track, over) {
                (Some(n), Some((_, r))) if n.kind == "audio_track" => {
                    let ghost = Rect::from_min_max(
                        pos2(x0, r.top() + 2.0),
                        pos2(x1.max(x0 + 2.0), r.bottom() - 2.0),
                    );
                    let ghost = ghost.intersect(lanes);
                    p.rect(
                        ghost,
                        CornerRadius::same(4),
                        t.accent_deep.gamma_multiply(0.7),
                        Stroke::new(1.0, t.accent),
                        StrokeKind::Inside,
                    );
                    label = format!("{} → {}", s.name, n.name);
                    line = Some(import_line(&s, how, Some(&n.called), at));
                }
                (Some(_), _) => label = "Audio goes on audio tracks".into(),
                _ => {
                    p.line_segment(
                        [pos2(lanes.left(), bottom), pos2(lanes.right(), bottom)],
                        Stroke::new(2.0, t.accent),
                    );
                    label = format!("{} → new track", s.name);
                    line = Some(import_line(&s, how, None, at));
                }
            }
        }
        let g = p.layout_no_wrap(label, FontId::proportional(t.size(1)), t.text);
        let tag = Rect::from_min_size(pos + vec2(14.0, 10.0), g.size() + vec2(12.0, 6.0));
        p.rect(
            tag,
            CornerRadius::same(4),
            t.raise,
            Stroke::new(1.0, t.line),
            StrokeKind::Inside,
        );
        p.galley(tag.min + vec2(6.0, 3.0), g, t.text);
        if !down {
            self.dragging = None;
            out.extend(line);
        }
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).rem_euclid(3) == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_easily() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(20_000), "20,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn a_drop_is_the_preview_as_a_command() {
        let s = Sound {
            path: "/a/He said \"hi\"_100.wav".into(),
            name: "x".into(),
            ..Default::default()
        };
        assert_eq!(
            import_line(&s, Stretch::new(1.25, -3), Some("Drums/Kick"), 96),
            "audio.import Drums/Kick \"/a/He said \\\"hi\\\"_100.wav\" --at 96 --speed 125 --transpose -3"
        );
        assert_eq!(
            import_line(&s, Stretch::NONE, None, -5),
            "track.import \"/a/He said \\\"hi\\\"_100.wav\" --at 0"
        );
    }
}
