//! What you set up once and use again (plan §2l): the start page
//! (templates, recent songs and their Versions), the Patch and Strip menus
//! in the inspector, and the small window that names what you save.
//!
//! The lists are read from the song's side ([`Song::with_templates`]) when
//! something changed or a menu opens, never every frame.

use super::*;
use bl_commands::quote;
use bl_commands::start::RecentSong;
use bl_templates::{Entry, Kind as What};

/// While a menu is open the lists are read again this often, so a file
/// dropped into the folder shows up.
const LOOK_AGAIN: f64 = 3.0;

/// Something about songs only the shell can do, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SongRequest {
    /// Begin a new song; ask where it goes. From a template if named.
    New(Option<String>),
    /// Open a folder (`None`: ask which), then go back to a Version.
    Open {
        path: Option<String>,
        version: Option<String>,
    },
    /// Take a song off the recent list.
    Forget(String),
    /// Export the mix (`None`: ask where it goes), or give that up.
    Export {
        path: Option<String>,
        replace: bool,
    },
    StopExport,
    /// Choose a folder to look for missing sounds in ([`super::App::look_in`]).
    LookIn,
    /// Read installed plugins' settings into the song: something is about
    /// to be saved.
    KeepPlugins,
}

/// Naming a strip, patch or template before it's saved.
struct Naming {
    what: What,
    /// The track as a command names it (nothing for a song).
    from: String,
    name: String,
    fresh: bool,
}

#[derive(Default)]
pub struct Saved {
    /// The start page covers the window.
    pub open: bool,
    /// There's a shell that opens songs (the desktop app).
    pub desktop: bool,
    pub requests: Vec<SongRequest>,
    strips: Vec<Entry>,
    patches: Vec<Entry>,
    /// Song templates, yours first; `true` for Backline's own.
    templates: Vec<(Entry, bool)>,
    recent: Vec<RecentSong>,
    /// Saving works here.
    here: bool,
    trouble: Option<String>,
    read_at: Option<f64>,
    search: String,
    chosen: Option<usize>,
    /// The recent song whose Versions show.
    unfolded: Option<String>,
    naming: Option<Naming>,
    /// A save waiting for plugins' settings, run on the next frame.
    waiting: Option<String>,
}

/// One line of the start page the arrow keys can reach.
#[derive(Clone, PartialEq)]
enum Item {
    Empty,
    Template(usize),
    Recent(usize),
}

/// "3 days ago": how long since, without needing a time zone.
pub(super) fn ago(then_ms: i64, now_ms: i64) -> String {
    let minutes = now_ms.saturating_sub(then_ms).max(0) / 60_000;
    let of = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match minutes {
        0..=1 => "just now".into(),
        2..=59 => of(minutes, "minute"),
        60..=1_439 => of(minutes / 60, "hour"),
        1_440..=43_199 => of(minutes / 1_440, "day"),
        43_200..=525_599 => of(minutes / 43_200, "month"),
        _ => of(minutes / 525_600, "year"),
    }
}

/// "3:12 · 120 BPM · A minor · 12 tracks".
fn facts(s: &RecentSong) -> String {
    let secs = s.seconds.clamp(0.0, 1e7).round() as u64;
    let mut parts = vec![format!("{}:{:02}", secs / 60, secs % 60)];
    if s.tempo > 0.0 {
        parts.push(format!("{} BPM", (s.tempo * 10.0).round() / 10.0));
    }
    parts.extend(s.key.clone());
    parts.push(format!(
        "{} track{}",
        s.tracks,
        if s.tracks == 1 { "" } else { "s" }
    ));
    parts.join(" · ")
}

fn has(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    words.iter().all(|w| text.contains(w.as_str()))
}

impl Saved {
    /// The lists may have changed.
    pub fn stale(&mut self) {
        self.read_at = None;
    }

    pub fn show_start(&mut self, on: bool) {
        self.open = on;
        self.chosen = None;
        self.search.clear();
        self.stale();
    }

    pub fn take_requests(&mut self) -> Vec<SongRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Read the lists when they're due. `menu`: one is open.
    fn look(&mut self, song: &mut dyn Song, now: f64, menu: bool) {
        let due = match self.read_at {
            None => true,
            Some(at) => menu && now - at > LOOK_AGAIN,
        };
        if !due {
            return;
        }
        self.read_at = Some(now);
        self.trouble = None;
        let (mut strips, mut patches) = (Vec::new(), Vec::new());
        let mut templates = Err(String::new());
        self.here = song.with_templates(&mut |s| {
            for (what, to) in [(What::Strip, &mut strips), (What::Patch, &mut patches)] {
                match s.list(what) {
                    Ok(l) => *to = l,
                    Err(e) => self.trouble = Some(e),
                }
            }
            templates = bl_commands::templates::song_templates(Some(&*s));
        });
        self.strips = strips;
        self.patches = patches;
        self.templates = match templates {
            Ok(l) => l,
            Err(e) => {
                if !e.is_empty() {
                    self.trouble = Some(e);
                }
                bl_commands::templates::song_templates(None).unwrap_or_default()
            }
        };
        self.recent = song.recent_songs();
    }

    fn words(&self) -> Vec<String> {
        self.search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect()
    }

    /// What the search leaves, templates first.
    fn items(&self) -> Vec<Item> {
        let words = self.words();
        let mut v = Vec::new();
        if has("empty song", &words) {
            v.push(Item::Empty);
        }
        v.extend(
            self.templates
                .iter()
                .enumerate()
                .filter(|(_, (e, _))| has(&format!("{} {}", e.name, e.summary), &words))
                .map(|(i, _)| Item::Template(i)),
        );
        v.extend(
            self.recent
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    let versions: Vec<&str> = s.versions.iter().map(|v| v.name.as_str()).collect();
                    let key = s.key.as_deref().unwrap_or("");
                    has(
                        &format!("{} {} {key} {}", s.title, s.place, versions.join(" ")),
                        &words,
                    )
                })
                .map(|(i, _)| Item::Recent(i)),
        );
        v
    }

    fn line_of(&self, item: &Item) -> Option<String> {
        match item {
            Item::Empty => Some("song.new".into()),
            Item::Template(i) => {
                let (e, _) = self.templates.get(*i)?;
                e.problem
                    .is_none()
                    .then(|| format!("song.new --template {}", quote(&e.name)))
            }
            Item::Recent(i) => {
                let s = self.recent.get(*i)?;
                (!s.missing).then(|| format!("song.open {}", quote(&s.folder)))
            }
        }
    }

    /// Arrow keys choose, Enter opens, Escape closes the page.
    pub(super) fn key(&mut self, key: egui::Key, out: &mut Vec<String>) {
        let items = self.items();
        match key {
            egui::Key::ArrowDown if !items.is_empty() => {
                let next = self.chosen.map_or(0, |i| i + 1);
                self.chosen = Some(next.min(items.len() - 1));
            }
            egui::Key::ArrowUp => self.chosen = self.chosen.map(|i| i.saturating_sub(1)),
            egui::Key::Enter => {
                let line = self
                    .chosen
                    .and_then(|i| items.get(i))
                    .and_then(|i| self.line_of(i));
                out.extend(line);
            }
            egui::Key::Escape => out.push("start off".into()),
            _ => {}
        }
    }
}

impl App {
    /// Another song was opened: show it, not the start page.
    pub fn song_opened(&mut self) {
        self.saved.show_start(false);
    }

    /// Before anything draws: read the lists, and finish a save that waited
    /// for the shell to read the plugins' settings.
    pub(super) fn saved_frame(&mut self, ctx: &egui::Context, song: &mut dyn Song, now_ms: i64) {
        if let Some(line) = self.saved.waiting.take() {
            self.run_now(song, &line, now_ms);
        }
        let menu = self.saved.open || egui::Popup::is_any_open(ctx);
        self.saved.look(song, ctx.input(|i| i.time), menu);
    }

    /// Whether `line` must wait a frame, so the shell can read installed
    /// plugins' settings into the song first.
    pub(super) fn wait_for_plugins(&mut self, line: &str) -> bool {
        let installed = |i: &bl_web::InsertView| i.kind.starts_with("ext:");
        let any = self.view.master.inserts.iter().any(installed)
            || self
                .view
                .nodes
                .iter()
                .any(|n| n.inserts.iter().chain(&n.instrument).any(installed));
        if !(self.saved.desktop && any && bl_commands::templates::needs_plugins(line)) {
            return false;
        }
        self.saved.requests.push(SongRequest::KeepPlugins);
        self.saved.waiting = Some(line.to_owned());
        true
    }

    /// `song.new`, `song.open`, `song.forget`: the shell's work.
    pub(super) fn song_request(&mut self, r: SongRequest) -> (String, bool) {
        if !self.saved.desktop {
            return (
                match r {
                    SongRequest::Export { .. } | SongRequest::StopExport => {
                        "exporting renders in the desktop app"
                    }
                    _ => "songs open in the desktop app",
                }
                .into(),
                true,
            );
        }
        let said = match &r {
            SongRequest::Export { .. } | SongRequest::StopExport => return self.export_request(r),
            SongRequest::New(None) => "a new song: choose where it goes".into(),
            SongRequest::New(Some(t)) => format!("a new song from \"{t}\": choose where it goes"),
            SongRequest::Open { path: None, .. } => "choose a song's folder".into(),
            SongRequest::Open { .. } => "opening the song".into(),
            SongRequest::Forget(_) => "taken off the list; the song is still there".into(),
            SongRequest::KeepPlugins | SongRequest::LookIn => String::new(),
        };
        self.saved.requests.push(r);
        self.saved.stale();
        (said, false)
    }

    /// The Patch menu under a track's name.
    pub(super) fn patch_menu(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        if !self.saved.here {
            return;
        }
        let stack = bl_model::NodeKind::parse(n.kind).is_some_and(bl_model::NodeKind::is_scope);
        ui.menu_button("Patch ▾", |ui| {
            ui.set_min_width(180.0);
            let mut line = None;
            if !stack {
                line = pick(ui, &self.saved.patches, "Use on this track");
            }
            if let Some(name) = line {
                out.push(format!("patch.apply {} {}", quote(&n.path), quote(&name)));
            }
            if let Some(name) = pick(ui, &self.saved.patches, "Add as a new track") {
                out.push(format!("patch.add {}", quote(&name)));
            }
            ui.separator();
            let label = if stack {
                "Save this stack…"
            } else {
                "Save this track…"
            };
            if ui.button(label).clicked() {
                self.name_it(What::Patch, &n.path, &n.name);
                ui.close();
            }
        })
        .response
        .on_hover_text("A track's instrument, plugins and sends, saved to use in any song")
        .explains("song.patch");
    }

    /// The Strip menu over the inserts: Backline's strips, yours, and save.
    pub(super) fn strip_menu(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        ui.menu_button("Strip ▾", |ui| {
            ui.set_min_width(180.0);
            for (name, summary) in bl_commands::stock_strips() {
                if ui.button(name).on_hover_text(summary).clicked() {
                    out.push(format!("strip.apply {} {}", quote(&n.path), quote(name)));
                    ui.close();
                }
            }
            if !self.saved.here {
                return;
            }
            if !self.saved.strips.is_empty() {
                ui.separator();
            }
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    if let Some(name) = entries(ui, &self.saved.strips) {
                        out.push(format!("strip.apply {} {}", quote(&n.path), quote(&name)));
                    }
                });
            ui.separator();
            if ui
                .add_enabled(
                    !n.inserts.is_empty(),
                    egui::Button::new("Save these inserts…"),
                )
                .clicked()
            {
                self.name_it(What::Strip, &n.path, &n.name);
                ui.close();
            }
        })
        .response
        .on_hover_text("Replace the inserts with a saved strip, or save these")
        .explains("song.strip");
    }

    fn name_it(&mut self, what: What, from: &str, name: &str) {
        self.saved.naming = Some(Naming {
            what,
            from: from.to_owned(),
            name: name
                .chars()
                .take(bl_commands::templates::MAX_NAME)
                .collect(),
            fresh: true,
        });
    }

    /// Ask for a name; say so when it's taken, before anything is replaced.
    pub(super) fn naming_window(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let Some(mut n) = self.saved.naming.take() else {
            return;
        };
        let word = n.what.word();
        let taken = match n.what {
            What::Strip => self.saved.strips.iter().any(|e| same(&e.name, &n.name)),
            What::Patch => self.saved.patches.iter().any(|e| same(&e.name, &n.name)),
            What::Song => {
                let own = |(e, stock): &&(Entry, bool)| !*stock && same(&e.name, &n.name);
                self.saved.templates.iter().any(|e| own(&e))
            }
        };
        let (mut open, mut done, mut save) = (true, false, false);
        egui::Window::new(format!("Save {word}"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut n.name)
                        .char_limit(bl_commands::templates::MAX_NAME)
                        .hint_text("Name")
                        .desired_width(280.0),
                );
                if std::mem::take(&mut n.fresh) {
                    r.request_focus();
                }
                save = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !taken;
                ui.label(
                    RichText::new(if taken {
                        format!("There's a {word} with this name. Its old copy is kept.")
                    } else {
                        "Saved without clips or audio.".into()
                    })
                    .size(t.size(0))
                    .color(if taken { t.solo } else { t.muted }),
                );
                ui.horizontal(|ui| {
                    let ok = !n.name.trim().is_empty();
                    let label = if taken { "Replace" } else { "Save" };
                    save |= ui.add_enabled(ok, egui::Button::new(label)).clicked();
                    done = ui.button("Cancel").clicked();
                });
                done |= ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        if save && !n.name.trim().is_empty() {
            let from = if n.what == What::Song {
                String::new()
            } else {
                format!("{} ", quote(&n.from))
            };
            out.push(format!(
                "{word}.save {from}{}{}",
                quote(n.name.trim()),
                if taken { " --replace" } else { "" }
            ));
            done = true;
        }
        if open && !done {
            self.saved.naming = Some(n);
        }
    }

    /// The start page, in place of the edit window and its side panes.
    pub(super) fn start_page(&mut self, ui: &mut egui::Ui, now_ms: i64, out: &mut Vec<String>) {
        let t = self.theme.clone();
        ui.add_space(t.gap(2));
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.saved.search)
                    .hint_text("Search templates, songs and Versions")
                    .char_limit(200)
                    .desired_width(360.0),
            );
            if r.changed() {
                self.saved.chosen = None;
            }
            // The arrow keys and Enter work from the search box too.
            if r.has_focus() || r.lost_focus() {
                for k in [
                    egui::Key::ArrowDown,
                    egui::Key::ArrowUp,
                    egui::Key::Enter,
                    egui::Key::Escape,
                ] {
                    if ui.input(|i| i.key_pressed(k)) {
                        if k == egui::Key::Enter && self.saved.chosen.is_none() {
                            self.saved.chosen = Some(0);
                        }
                        self.saved.key(k, out);
                    }
                }
            }
            if ui
                .button("Open another song…")
                .on_hover_text("Choose a song's folder")
                .clicked()
            {
                out.push("song.open".into());
            }
            if ui.button("Close").on_hover_text("Escape").clicked() {
                out.push("start off".into());
            }
        });
        if !self.saved.desktop {
            ui.label(
                RichText::new("This is the web demo. Songs open and save in the desktop app.")
                    .size(t.size(0))
                    .color(t.muted),
            );
        }
        if let Some(e) = &self.saved.trouble {
            ui.label(RichText::new(e).size(t.size(0)).color(t.clip));
        }
        ui.add_space(t.gap(2));
        let items = self.saved.items();
        let split = items
            .iter()
            .position(|i| matches!(i, Item::Recent(_)))
            .unwrap_or(items.len());
        let wide = ui.available_width() >= 760.0;
        let page = |app: &mut App, ui: &mut egui::Ui, left: bool, out: &mut Vec<String>| {
            let (from, list) = if left {
                (0, &items[..split])
            } else {
                (split, &items[split..])
            };
            heading(ui, &t, if left { "NEW SONG" } else { "RECENT SONGS" });
            for (k, item) in list.iter().enumerate() {
                app.start_row(ui, &t, item, from + k, now_ms, out);
            }
            if left && app.saved.here {
                ui.add_space(t.gap(1));
                let save = ui.horizontal(|ui| {
                    ui.button("Save this song as a template…")
                        .on_hover_text("Its tracks, routing, plugins, tempo and key, without clips")
                });
                if save.inner.clicked() {
                    let title = app.view.title.clone();
                    app.name_it(What::Song, "", &title);
                }
            }
            if !left && list.is_empty() {
                let none = if app.saved.recent.is_empty() {
                    "Songs you open are listed here."
                } else {
                    "No song matches."
                };
                ui.label(RichText::new(none).color(t.muted));
            }
        };
        if wide {
            ui.columns(2, |cols| {
                for (ui, left) in cols.iter_mut().zip([true, false]) {
                    egui::ScrollArea::vertical()
                        .id_salt(left)
                        .auto_shrink(false)
                        .show(ui, |ui| page(self, ui, left, out));
                }
            });
        } else {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    page(self, ui, false, out);
                    ui.add_space(t.gap(2));
                    page(self, ui, true, out);
                });
        }
    }

    fn start_row(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        item: &Item,
        at: usize,
        now_ms: i64,
        out: &mut Vec<String>,
    ) {
        let s = &self.saved;
        let (title, under, usable) = match item {
            Item::Empty => (
                "Empty".to_owned(),
                "No tracks, a limiter waiting on the master".to_owned(),
                true,
            ),
            Item::Template(i) => {
                let Some((e, stock)) = s.templates.get(*i) else {
                    return;
                };
                let under = match (&e.problem, stock) {
                    (Some(p), _) => format!("Can't be used: {p}"),
                    (None, true) => e.summary.clone(),
                    (None, false) => format!(
                        "Yours · {} track{} · {}",
                        e.tracks,
                        if e.tracks == 1 { "" } else { "s" },
                        ago(e.saved_ms, now_ms)
                    ),
                };
                (e.name.clone(), under, e.problem.is_none())
            }
            Item::Recent(i) => {
                let Some(r) = s.recent.get(*i) else { return };
                let when = if r.missing {
                    "not there now".to_owned()
                } else {
                    ago(r.opened_ms, now_ms)
                };
                (
                    r.title.clone(),
                    format!("{} · {} · {when}", facts(r), r.place),
                    !r.missing,
                )
            }
        };
        let chosen = s.chosen == Some(at);
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, usable, title.as_str()));
        if ui.is_rect_visible(rect) {
            let fill = if chosen || (usable && resp.hovered()) {
                t.raise
            } else {
                t.panel
            };
            let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            p.rect_filled(rect, CornerRadius::same(t.radius), fill);
            if chosen {
                p.rect_stroke(
                    rect,
                    CornerRadius::same(t.radius),
                    Stroke::new(1.0, t.accent),
                    egui::StrokeKind::Inside,
                );
            }
            let x = rect.left() + t.gap(1);
            for (text, y, size, colour) in [
                (
                    &title,
                    rect.top() + 6.0,
                    t.size(2),
                    if usable { t.text } else { t.muted },
                ),
                (&under, rect.top() + 26.0, t.size(0), t.muted),
            ] {
                p.text(
                    egui::pos2(x, y),
                    Align2::LEFT_TOP,
                    text,
                    FontId::proportional(size),
                    colour,
                );
            }
        }
        if chosen {
            resp.scroll_to_me(None);
        }
        let line = self.saved.line_of(item);
        if resp.clicked() {
            out.extend(line);
        }
        match item {
            Item::Template(i) if self.saved.templates.get(*i).is_some_and(|x| !x.1) => {
                resp.context_menu(|ui| {
                    if ui
                        .button("Remove")
                        .on_hover_text("Its file is kept in Old Copies")
                        .clicked()
                    {
                        out.push(format!("template.remove {}", quote(&title)));
                        ui.close();
                    }
                });
            }
            Item::Recent(i) => self.recent_extras(ui, t, *i, &resp, now_ms, out),
            _ => {}
        }
    }

    /// A recent song's menu and its Versions.
    fn recent_extras(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        i: usize,
        resp: &egui::Response,
        now_ms: i64,
        out: &mut Vec<String>,
    ) {
        let Some(r) = self.saved.recent.get(i).cloned() else {
            return;
        };
        resp.context_menu(|ui| {
            if ui
                .button("Take off this list")
                .on_hover_text("The song stays where it is")
                .clicked()
            {
                out.push(format!("song.forget {}", quote(&r.folder)));
                ui.close();
            }
        });
        if r.versions.is_empty() || r.missing {
            return;
        }
        let words = self.saved.words();
        let found = !words.is_empty() && !has(&r.title, &words);
        let open = found || self.saved.unfolded.as_deref() == Some(r.folder.as_str());
        let n = r.versions.len();
        let label = format!(
            "{} {n} Version{}",
            if open { "▾" } else { "▸" },
            if n == 1 { "" } else { "s" }
        );
        ui.horizontal(|ui| {
            ui.add_space(t.gap(2));
            if ui
                .selectable_label(false, RichText::new(label).size(t.size(0)))
                .clicked()
            {
                self.saved.unfolded = (!open).then(|| r.folder.clone());
            }
        });
        if !open {
            return;
        }
        for v in &r.versions {
            ui.horizontal(|ui| {
                ui.add_space(t.gap(3));
                if ui
                    .button(&v.name)
                    .on_hover_text(
                        "Open the song at this Version. The song as it is now is kept as another Version.",
                    )
                    .clicked()
                {
                    out.push(format!(
                        "song.open {} --version {}",
                        quote(&r.folder),
                        quote(&v.id)
                    ));
                }
                ui.label(
                    RichText::new(ago(v.saved_ms, now_ms))
                        .size(t.size(0))
                        .color(t.muted),
                );
            });
        }
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn heading(ui: &mut egui::Ui, t: &Theme, text: &str) {
    ui.label(RichText::new(text).size(t.size(0)).color(t.accent_bright));
    ui.add_space(t.gap(0));
}

/// A submenu of saved ones; the one clicked.
fn pick(ui: &mut egui::Ui, list: &[Entry], label: &str) -> Option<String> {
    let mut got = None;
    ui.add_enabled_ui(!list.is_empty(), |ui| {
        ui.menu_button(label, |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| got = entries(ui, list));
        });
    });
    got
}

fn entries(ui: &mut egui::Ui, list: &[Entry]) -> Option<String> {
    let mut got = None;
    for e in list {
        let r = ui.add_enabled(e.problem.is_none(), egui::Button::new(&e.name));
        let r = match &e.problem {
            Some(p) => r.on_disabled_hover_text(format!("Can't be used: {p}")),
            None => r,
        };
        if r.clicked() {
            got = Some(e.name.clone());
            ui.close();
        }
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_commands::start::RecentVersion;
    use bl_web::Session;

    fn draw(app: &mut App, song: &mut dyn Song, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1300.0, 860.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 1_000_000, song));
        out.textures_delta.clear();
    }

    fn press(key: egui::Key) -> Vec<egui::Event> {
        let ev = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        vec![ev(true), ev(false)]
    }

    fn recent(title: &str) -> RecentSong {
        RecentSong {
            folder: format!("/songs/{title}.backline"),
            title: title.into(),
            place: "songs".into(),
            opened_ms: 1,
            tempo: 92.5,
            key: Some("A minor".into()),
            seconds: 192.0,
            tracks: 1,
            missing: false,
            versions: vec![RecentVersion {
                id: "v1".into(),
                name: "Before the bridge".into(),
                saved_ms: 5,
            }],
        }
    }

    fn at_start(desktop: bool) -> (App, Session, egui::Context) {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        app.saved.desktop = desktop;
        app.run(&mut song, "start on", 0);
        let ctx = egui::Context::default();
        draw(&mut app, &mut song, &ctx, vec![]);
        (app, song, ctx)
    }

    #[test]
    fn arrows_and_enter_start_a_song_and_escape_goes_back() {
        let (mut app, mut song, ctx) = at_start(true);
        assert!(app.saved.open && !app.dirty);
        draw(&mut app, &mut song, &ctx, press(egui::Key::ArrowDown));
        draw(&mut app, &mut song, &ctx, press(egui::Key::ArrowDown));
        draw(&mut app, &mut song, &ctx, press(egui::Key::Enter));
        let first = app.saved.templates[0].0.name.clone();
        assert_eq!(
            app.saved.take_requests(),
            [SongRequest::New(Some(first))],
            "Empty comes first, then the templates"
        );
        draw(&mut app, &mut song, &ctx, press(egui::Key::Escape));
        assert!(!app.saved.open);
        assert!(!app.dirty, "the song itself never changed");
    }

    #[test]
    fn the_songs_own_keys_rest_while_the_start_page_covers_it() {
        let (mut app, mut song, ctx) = at_start(true);
        let before = song.view().nodes.len();
        for key in [egui::Key::Delete, egui::Key::Backspace, egui::Key::X] {
            draw(&mut app, &mut song, &ctx, press(key));
        }
        assert_eq!(song.view().nodes.len(), before);
        assert!(!app.dirty);
    }

    #[test]
    fn the_search_finds_templates_songs_and_versions() {
        let (mut app, _, _) = at_start(true);
        app.saved.recent = vec![recent("Tide"), recent("Ember")];
        app.saved.recent[1].versions.clear();
        app.saved.search = "BRIDGE".into();
        assert!(app.saved.items() == [Item::Recent(0)], "by its Version");
        app.saved.search = "a minor em".into();
        assert!(app.saved.items() == [Item::Recent(1)]);
        app.saved.search = "voices".into();
        assert!(matches!(app.saved.items()[..], [Item::Template(_)]));
        app.saved.search = "\u{0} nothing like this".into();
        assert!(app.saved.items().is_empty());
        // A song whose folder is gone can't be opened.
        app.saved.recent[0].missing = true;
        assert_eq!(app.saved.line_of(&Item::Recent(0)), None);
    }

    #[test]
    fn a_track_is_saved_as_a_patch_and_a_taken_name_says_replace() {
        let (mut app, mut song, ctx) = at_start(true);
        app.run(&mut song, "start off", 0);
        let track = app
            .view
            .nodes
            .iter()
            .find(|n| !is_stack(n))
            .unwrap()
            .clone();
        app.dirty = false;
        for lines in [1, 2] {
            app.name_it(What::Patch, &track.path, "My \"loud\" one");
            draw(&mut app, &mut song, &ctx, vec![]);
            draw(&mut app, &mut song, &ctx, press(egui::Key::Enter));
            if app.saved.naming.is_some() {
                // Enter never replaces by itself.
                assert_eq!(lines, 2);
                app.saved.naming = None;
            }
            draw(&mut app, &mut song, &ctx, vec![]);
            assert_eq!(app.saved.patches.len(), 1, "{:?}", app.answer);
        }
        assert_eq!(app.saved.patches[0].name, "My \"loud\" one");
        assert!(!app.dirty, "saving a patch isn't a change to the song");
    }

    #[test]
    fn a_save_waits_a_frame_for_installed_plugins_settings() {
        let (mut app, mut song, ctx) = at_start(true);
        let track = app
            .view
            .nodes
            .iter()
            .find(|n| !is_stack(n))
            .unwrap()
            .clone();
        let path = quote(&track.path);
        let inserts = |n: &NodeView| n.inserts.first().cloned();
        app.run(&mut song, &format!("insert.add {path} compressor"), 0);
        let any = app.view.nodes.iter().find_map(inserts).unwrap();
        std::sync::Arc::make_mut(&mut app.view)
            .nodes
            .iter_mut()
            .find(|n| n.id == track.id)
            .unwrap()
            .inserts
            .push(bl_web::InsertView {
                kind: "ext:VST3-Any-1".into(),
                ..any
            });
        app.run(&mut song, &format!("patch.save {path} Lead"), 0);
        assert_eq!(app.saved.take_requests(), [SongRequest::KeepPlugins]);
        assert!(app.saved.waiting.is_some());
        draw(&mut app, &mut song, &ctx, vec![]);
        draw(&mut app, &mut song, &ctx, vec![]);
        assert!(app.saved.waiting.is_none());
        assert_eq!(app.saved.patches.len(), 1, "{:?}", app.answer);
    }

    #[test]
    fn without_the_desktop_app_songs_say_where_they_open() {
        let (mut app, mut song, _) = at_start(false);
        app.run(&mut song, "song.new", 0);
        assert!(app.answer.as_ref().unwrap().1);
        assert!(app.saved.take_requests().is_empty());
    }

    #[test]
    fn hostile_recent_songs_still_draw() {
        let (mut app, mut song, ctx) = at_start(true);
        let mut odd = recent(&"\u{202e}x".repeat(4000));
        odd.seconds = f64::NAN;
        odd.tempo = f64::INFINITY;
        odd.opened_ms = i64::MIN;
        odd.versions[0].saved_ms = i64::MAX;
        app.saved.recent = vec![odd.clone(), odd];
        app.saved.unfolded = Some(app.saved.recent[0].folder.clone());
        draw(&mut app, &mut song, &ctx, vec![]);
        draw(&mut app, &mut song, &ctx, press(egui::Key::ArrowDown));
        assert_eq!(ago(i64::MIN, i64::MAX), "292471208 years ago");
        assert_eq!(ago(0, 0), "just now");
        assert_eq!(ago(0, 86_400_000), "1 day ago");
        assert_eq!(facts(&recent("x")), "3:12 · 92.5 BPM · A minor · 1 track");
    }
}
