//! What the window looks like, and changing it: themes picked from pictures,
//! controls in their track's colour, looks kept under a name, and one that
//! came in a file, shown to keep or put back. Every change goes through a
//! command and is one step for `look.back`, the tray's Undo. The file itself
//! is [`crate::look`]'s; reading and writing it is the shell's.

use super::*;
use crate::look::{self, Look};
use crate::palette::{named, stock, Palette};
use bl_commands::{LookAsk, WindowChange};

/// The most looks kept, and steps to go back.
const MOST_KEPT: usize = 24;
const STEPS: usize = 64;
/// More than a person asks for before the shell sees it.
const MOST_ASKS: usize = 8;

/// What only the shell can do with files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookFile {
    /// Read this one (`None`: ask which), for [`App::open_look`].
    Read(Option<String>),
    /// Write this (`None`: ask where).
    Write {
        name: String,
        text: String,
        to: Option<String>,
    },
}

/// How to go back one step: only what was changed.
struct Step {
    was: Look,
    /// All that were kept, when one was added or taken away.
    own: Option<Vec<Look>>,
}

/// A look from a file, on the window until it's kept or put back.
struct Shown {
    look: Look,
    notes: Vec<String>,
    was: Look,
}

pub struct Looks {
    /// The theme's name, or that of the look its colours came with.
    pub(crate) theme: String,
    pub(crate) palette: Palette,
    pub(crate) tint: bool,
    own: Vec<Look>,
    /// Those as they're kept: asked for every frame, made when they change.
    own_lines: String,
    steps: Vec<Step>,
    shown: Option<Shown>,
    /// egui hasn't got these colours yet.
    pub(super) undressed: bool,
    /// Being typed in the tray.
    naming: String,
    files: Vec<LookFile>,
    /// A file was read, or refused, since the last frame.
    read: bool,
}

impl Default for Looks {
    fn default() -> Self {
        Looks {
            theme: stock()[0].name.clone(),
            palette: stock()[0].palette,
            tint: false,
            own: Vec::new(),
            own_lines: String::new(),
            steps: Vec::new(),
            shown: None,
            undressed: false,
            naming: String::new(),
            files: Vec::new(),
            read: false,
        }
    }
}

impl Looks {
    fn write_own(&mut self) {
        let lines = self
            .own
            .iter()
            .map(|l| format!("own_look={}\n", l.to_line()));
        self.own_lines = lines.collect();
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.trim().to_lowercase()
}

impl App {
    /// All of how the window looks now, by its theme's name.
    pub(super) fn look_now(&self) -> Look {
        Look {
            name: self.looks.theme.clone(),
            palette: Some(self.looks.palette),
            parts: Some(self.edit.heads.parts.clone()),
            width: Some(self.edit.heads.width),
            cap: Some(self.theme.look.cap),
            tint: Some(self.theme.look.tint),
            tracks: Some(self.looks.tint),
        }
    }

    fn put_on(&mut self, l: &Look) {
        if let Some(p) = l.palette {
            self.looks.theme = l.name.clone();
            self.looks.palette = p;
            self.theme.wear(&p);
            self.looks.undressed = true;
        }
        if let Some(p) = &l.parts {
            self.edit.heads.show_parts(p);
        }
        if let Some(w) = l.width {
            self.edit.heads.set_width(w);
        }
        let caps = &mut self.theme.look;
        caps.cap = l.cap.unwrap_or(caps.cap);
        caps.tint = l.tint.unwrap_or(caps.tint);
        self.looks.tint = l.tracks.unwrap_or(self.looks.tint);
    }

    /// Any command that changes how the window looks: what it says, and
    /// whether that's a refusal. What it changed is a step to go back.
    pub(super) fn change_look(&mut self, c: WindowChange) -> (String, bool) {
        // Choosing something else answers the look that's being shown.
        let answers = matches!(c, WindowChange::Look(_) | WindowChange::Theme(None));
        if !answers {
            self.put_back();
        }
        let was = self.look_now();
        let own = matches!(
            c,
            WindowChange::Look(LookAsk::Save(_) | LookAsk::Delete(_) | LookAsk::Keep)
        )
        .then(|| self.looks.own.clone());
        // What a kept look is a change from was there before it was shown.
        let was = match (&c, &self.looks.shown) {
            (WindowChange::Look(LookAsk::Keep), Some(s)) => s.was.clone(),
            _ => was,
        };
        let steps = !matches!(
            c,
            WindowChange::Look(LookAsk::Back | LookAsk::Open(_) | LookAsk::Share { .. })
        );
        let said = match c {
            WindowChange::Theme(name) => self.wear_theme(name.as_deref()),
            WindowChange::TrackColours(on) => {
                self.looks.tint = on.unwrap_or(!self.looks.tint);
                let whose = if self.looks.tint {
                    "their track's"
                } else {
                    "the theme's"
                };
                (format!("controls are in {whose} colour"), false)
            }
            WindowChange::FaderCap { cap, colour } => {
                self.fader_cap(cap.as_deref(), colour.as_deref())
            }
            WindowChange::Headers(ask) => self.headers(ask),
            WindowChange::Look(ask) => match self.look_ask(ask) {
                Ok(said) => (said, false),
                Err(why) => (why, true),
            },
            _ => (String::new(), false),
        };
        if steps && !said.1 {
            self.keep_step(was, own);
        }
        said
    }

    fn keep_step(&mut self, was: Look, own: Option<Vec<Look>>) {
        let now = self.look_now();
        let colours = (was.palette, &was.name) != (now.palette, &now.name);
        let was = Look {
            palette: was.palette.filter(|_| colours),
            parts: was.parts.filter(|p| Some(p) != now.parts.as_ref()),
            width: was.width.filter(|w| Some(*w) != now.width),
            cap: was.cap.filter(|c| Some(*c) != now.cap),
            tint: was.tint.filter(|t| Some(*t) != now.tint),
            tracks: was.tracks.filter(|t| Some(*t) != now.tracks),
            name: was.name,
        };
        let own = own.filter(|o| *o != self.looks.own);
        let nothing = Look {
            name: was.name.clone(),
            ..Default::default()
        };
        if was == nothing && own.is_none() {
            return;
        }
        let steps = &mut self.looks.steps;
        if steps.len() >= STEPS {
            steps.remove(0);
        }
        steps.push(Step { was, own });
    }

    pub(super) fn can_look_back(&self) -> bool {
        self.looks.shown.is_some() || !self.looks.steps.is_empty()
    }

    fn wear_theme(&mut self, name: Option<&str>) -> (String, bool) {
        let Some(name) = name else {
            self.arranging.show_looks();
            return (
                "tap a theme to wear it; Done when you're happy".into(),
                false,
            );
        };
        if let Some(s) = named(name) {
            self.put_on(&Look {
                name: s.name.clone(),
                palette: Some(s.palette),
                ..Default::default()
            });
            return (format!("the theme is {}", s.name), false);
        }
        let own = self.looks.own.iter().find(|l| same(&l.name, name));
        let Some(own) = own.cloned() else {
            let all = stock().iter().map(|s| s.name.to_lowercase());
            let all: Vec<_> = all
                .chain(self.looks.own.iter().map(|l| l.name.clone()))
                .collect();
            let said = format!("there's no theme \"{name}\": there are {}", all.join(", "));
            return (said, true);
        };
        self.put_on(&own);
        (format!("the look is {}", own.name), false)
    }

    fn look_ask(&mut self, ask: LookAsk) -> Result<String, String> {
        match ask {
            LookAsk::Save(name) => {
                let name = look::clean_name(&name).ok_or("give the look a name")?;
                if named(&name).is_some() {
                    return Err(format!(
                        "{name} is one of Backline's own; give yours another name"
                    ));
                }
                let l = Look {
                    name: name.clone(),
                    ..self.look_now()
                };
                self.keep_own(l)?;
                Ok(format!("{name} is kept; look.share passes it on"))
            }
            LookAsk::Delete(name) => {
                let at = self.looks.own.iter().position(|l| same(&l.name, &name));
                let at = at.ok_or_else(|| format!("you have no look called \"{name}\""))?;
                let gone = self.looks.own.remove(at);
                self.looks.write_own();
                Ok(format!("{} is deleted; look.back undoes it", gone.name))
            }
            LookAsk::Share { name, to } => {
                let l = match &name {
                    None => self.look_now(),
                    Some(n) => {
                        let own = self.looks.own.iter().find(|l| same(&l.name, n)).cloned();
                        let ours = || {
                            named(n).map(|s| Look {
                                name: s.name.clone(),
                                palette: Some(s.palette),
                                ..Default::default()
                            })
                        };
                        own.or_else(ours)
                            .ok_or_else(|| format!("there's no look called \"{n}\""))?
                    }
                };
                self.ask_file(LookFile::Write {
                    text: l.to_file(),
                    name: l.name,
                    to,
                })?;
                Ok("a small file to pass on: colours, headers and caps, nothing else".into())
            }
            LookAsk::Open(path) => {
                self.ask_file(LookFile::Read(path))?;
                Ok("choose a look's file".into())
            }
            LookAsk::Keep => {
                let s = self.looks.shown.take();
                let s = s.ok_or("no look is being shown; look.open shows one")?;
                let mut l = s.look.clone();
                l.name = self.free_name(&l.name);
                let name = l.name.clone();
                if let Err(why) = self.keep_own(l) {
                    self.looks.shown = Some(s);
                    return Err(why);
                }
                Ok(format!("{name} is kept, with your other looks"))
            }
            LookAsk::Back => {
                if self.put_back() {
                    return Ok("it looks as it did before".into());
                }
                let step = self.looks.steps.pop();
                let step = step.ok_or("nothing about the look to go back to")?;
                self.put_on(&step.was);
                if let Some(own) = step.own {
                    self.looks.own = own;
                    self.looks.write_own();
                }
                Ok("it looks as it did a step ago".into())
            }
        }
    }

    pub(super) fn ask_file(&mut self, f: LookFile) -> Result<(), String> {
        if self.looks.files.len() >= MOST_ASKS {
            return Err("still busy with the last look's file".into());
        }
        self.looks.files.push(f);
        Ok(())
    }

    /// The same name with a number, if ours or yours has it.
    fn free_name(&self, name: &str) -> String {
        let taken = |n: &str| named(n).is_some() || self.looks.own.iter().any(|l| same(&l.name, n));
        if !taken(name) {
            return name.to_owned();
        }
        let short: String = name.chars().take(look::MOST_NAME - 4).collect();
        let with = |i: usize| format!("{} {i}", short.trim_end());
        // One more than can be kept: one of them is free.
        let free = (2..=MOST_KEPT + 2).map(with).find(|n| !taken(n));
        free.unwrap_or_else(|| name.to_owned())
    }

    /// Among yours from here on, in place of one with its name; and what the
    /// window has on, if those are its colours.
    fn keep_own(&mut self, l: Look) -> Result<(), String> {
        let at = self.looks.own.iter().position(|o| same(&o.name, &l.name));
        if at.is_none() && self.looks.own.len() >= MOST_KEPT {
            return Err(format!(
                "you have {MOST_KEPT} looks, and that's the most; delete one first"
            ));
        }
        if l.palette == Some(self.looks.palette) {
            self.looks.theme = l.name.clone();
        }
        match at {
            Some(i) => self.looks.own[i] = l,
            None => self.looks.own.push(l),
        }
        self.looks.write_own();
        Ok(())
    }

    /// Take off the look that's being shown. False if there's none.
    fn put_back(&mut self) -> bool {
        let Some(s) = self.looks.shown.take() else {
            return false;
        };
        self.put_on(&s.was);
        true
    }

    /// A look's file, read by the shell: shown at once, with "Keep" and "Put
    /// it back". A damaged one is refused in words and changes nothing.
    pub fn open_look(&mut self, bytes: &[u8]) {
        self.looks.read = true;
        let o = match look::open(bytes) {
            Ok(o) => o,
            Err(why) => return self.say(&why, true),
        };
        // One after another, it's the first's "before" that counts.
        self.put_back();
        let was = self.look_now();
        self.put_on(&o.look);
        self.say(&format!("showing {}: keep it?", o.look.name), false);
        self.looks.shown = Some(Shown {
            look: o.look,
            notes: o.notes,
            was,
        });
    }

    /// Files to read and write since the last time.
    pub fn take_look_files(&mut self) -> Vec<LookFile> {
        std::mem::take(&mut self.looks.files)
    }

    /// The next frame looks different from the last.
    pub fn look_waits(&self) -> bool {
        self.looks.undressed || self.looks.read
    }

    /// As kept between sessions: what's only being shown isn't.
    pub(super) fn look_prefs(&self) -> String {
        let now;
        let l = match &self.looks.shown {
            Some(s) => &s.was,
            None => {
                now = self.look_now();
                &now
            }
        };
        let parts = l.parts.iter().flatten().map(|p| p.as_str());
        let parts: Vec<_> = parts.collect();
        let mut s = format!(
            "header_parts={}\nheader_width={}\nfader_cap={}\nfader_colour={}\ntheme_tracks={}\n",
            parts.join(","),
            l.width.unwrap_or(heads::WIDTH),
            l.cap.unwrap_or_default().name(),
            l.tint.unwrap_or_default().name(),
            l.tracks.unwrap_or(false),
        );
        let ours = named(&l.name).filter(|s| Some(s.palette) == l.palette);
        if let Some(ours) = ours {
            s += &format!("theme={}\n", ours.name);
        } else {
            // One of yours, whole: it may be deleted while it's on.
            let on = Look {
                name: l.name.clone(),
                palette: l.palette,
                ..Default::default()
            };
            s += &format!("theme_colours={}\n", on.to_line());
        }
        s + &self.looks.own_lines
    }

    /// One of those lines; a damaged one is skipped.
    pub(super) fn apply_look_pref(&mut self, key: &str, value: &str) {
        match key {
            "theme" => {
                if let Some(s) = named(value) {
                    self.put_on(&Look {
                        name: s.name.clone(),
                        palette: Some(s.palette),
                        ..Default::default()
                    });
                }
            }
            "theme_colours" => {
                if let Ok(o) = look::open(value.as_bytes()) {
                    self.put_on(&o.look);
                }
            }
            "theme_tracks" => self.looks.tint = value.trim() == "true",
            "own_look" => {
                let mine = |l: &Look| self.looks.own.iter().any(|o| same(&o.name, &l.name));
                if let Ok(o) = look::open(value.as_bytes()) {
                    let fits = self.looks.own.len() < MOST_KEPT && named(&o.look.name).is_none();
                    if fits && !mine(&o.look) {
                        self.looks.own.push(o.look);
                        self.looks.write_own();
                    }
                }
            }
            _ => {}
        }
    }

    /// egui's own colours, when they changed.
    pub(super) fn dress(&mut self, ctx: &egui::Context) {
        self.looks.read = false;
        if std::mem::take(&mut self.looks.undressed) {
            self.theme.dress(ctx);
            ctx.request_repaint();
        }
    }

    /// The tray's pictures: Backline's themes and yours, the faders' caps,
    /// and keeping and passing on what you made.
    pub(super) fn tray_look(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let head = |ui: &mut egui::Ui, s: &str| {
            ui.add_space(4.0);
            ui.label(RichText::new(s).size(t.size(0)).color(t.muted));
        };
        let wide = (ui.available_width() - 8.0) / 2.0;
        let size = vec2(wide.clamp(60.0, 220.0), 84.0);
        let mut picked = None;
        head(ui, "THEMES");
        ui.horizontal_wrapped(|ui| {
            for s in stock() {
                let on = s.name == self.looks.theme;
                let r = portrait(ui, t, size, &s.palette, &s.name, on);
                if r.on_hover_text(&s.about).clicked() && !on {
                    picked = Some(s.name.clone());
                }
            }
        });
        if !self.looks.own.is_empty() {
            head(ui, "YOURS");
            ui.horizontal_wrapped(|ui| {
                for l in &self.looks.own {
                    let on = l.name == self.looks.theme;
                    let p = l.palette.unwrap_or(self.looks.palette);
                    if portrait(ui, t, size, &p, &l.name, on).clicked() {
                        picked = Some(l.name.clone());
                    }
                }
            });
        }
        if let Some(name) = picked {
            out.push(format!("theme {}", quote(&name)));
        }
        ui.add_space(4.0);
        let on = self.looks.tint;
        let e = arranging::chip(ui, t, "Controls in the track's colour", on);
        if e.explains("look.tracks").clicked() {
            out.push(format!("theme.tracks {}", if on { "off" } else { "on" }));
        }
        self.tray_caps(ui, t, out);
        head(ui, "KEEP IT, OR PASS IT ON");
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut self.looks.naming)
                .char_limit(look::MOST_NAME)
                .hint_text("Name this look")
                .margin(egui::Margin::symmetric(8, 9))
                .desired_width((ui.available_width() - 92.0).max(40.0));
            let r = ui.add(edit);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let e = arranging::chip(ui, t, "Save", false).explains("look.save");
            let named = look::clean_name(&self.looks.naming);
            if let Some(name) = named.filter(|_| enter || e.clicked()) {
                out.push(format!("look.save {}", quote(&name)));
                self.looks.naming.clear();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (name, line) in [("Share…", "look.share"), ("Open…", "look.open")] {
                if arranging::chip(ui, t, name, false).explains(line).clicked() {
                    out.push(line.into());
                }
            }
            let mine = self.looks.own.iter().find(|l| l.name == self.looks.theme);
            if let Some(l) = mine {
                if arranging::chip(ui, t, "Delete", false).clicked() {
                    out.push(format!("look.delete {}", quote(&l.name)));
                }
            }
        });
    }

    /// "Keep" and "Put it back", over everything, while a look that came
    /// from somewhere is shown. In Orchid whatever that look's colours are.
    pub(super) fn shown_look(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        let Some(s) = &self.looks.shown else { return };
        let mut t = self.theme.clone();
        t.wear(&stock()[0].palette);
        let wide = 420.0_f32.min(ctx.content_rect().width() - 24.0).max(80.0);
        egui::Area::new(egui::Id::unique("shown look"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .show(ctx, |ui| {
                ui.style_mut().visuals = t.visuals();
                let frame = egui::Frame::new()
                    .fill(t.raise)
                    .stroke(Stroke::new(2.0, t.accent))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(14));
                frame.show(ui, |ui| {
                    ui.set_width(wide - 28.0);
                    ui.label(RichText::new("Keep this look?").size(t.size(4)).strong());
                    ui.label(&s.look.name);
                    for n in &s.notes {
                        ui.label(RichText::new(n).color(t.muted));
                    }
                    ui.horizontal(|ui| {
                        if arranging::chip(ui, &t, "Keep", true).clicked() {
                            out.push("look.keep".into());
                        }
                        if arranging::chip(ui, &t, "Put it back", false).clicked() {
                            out.push("look.back".into());
                        }
                    });
                });
            });
    }
}

/// A small picture of the window in these colours, to tap: the bar, two
/// tracks with their clips, and a fader.
fn portrait(
    ui: &mut egui::Ui,
    t: &Theme,
    size: egui::Vec2,
    p: &Palette,
    name: &str,
    on: bool,
) -> egui::Response {
    let (r, e) = ui.allocate_exact_size(size, Sense::click());
    let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
    e.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    if !ui.is_rect_visible(r) {
        return e;
    }
    let c = |k: &str| p.get(k);
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let round = CornerRadius::same(8);
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(r.min + vec2(x0, y0), r.min + vec2(x1, y1))
    };
    let (w, h) = (r.width(), r.height());
    g.rect_filled(r, round, c("bg"));
    let top = CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    g.rect_filled(part(0.0, 0.0, w, 22.0), top, c("raise"));
    let font = FontId::proportional(t.size(1));
    let at = r.min + vec2(8.0, 11.0);
    g.text(at, Align2::LEFT_CENTER, name, font, c("text"));
    for (i, k) in ["clip", "solo", "signal"].into_iter().enumerate() {
        let x = w - 10.0 - 9.0 * i as f32;
        g.circle_filled(r.min + vec2(x, 11.0), 3.0, c(k));
    }
    // Two tracks: the header, and clips in their colours.
    let row = (h - 28.0) / 2.0;
    for i in 0..2 {
        let y = 25.0 + row * i as f32;
        g.rect_filled(part(4.0, y, w * 0.42, y + row - 3.0), 2, c("panel"));
        let rail = y + row / 2.0 - 1.5;
        let to = w * [0.27, 0.2][i];
        g.rect_filled(part(10.0, rail, w * 0.38, rail + 3.0), 1, c("accentDeep"));
        g.rect_filled(part(10.0, rail, to, rail + 3.0), 1, c("accentDim"));
        let cap = Rect::from_center_size(r.min + vec2(to, rail + 1.5), vec2(6.0, 12.0));
        g.rect_filled(cap, 2, c("accentBright"));
        for k in 0..3 {
            let x = w * (0.45 + 0.18 * k as f32);
            let clip = part(x, y, x + w * 0.17, y + row - 3.0);
            let colour = p.tracks[(i * 3 + k) % p.tracks.len()];
            g.rect_filled(clip, 2, colour.lerp_to_gamma(c("raise"), 0.6));
            let line = Rect::from_min_size(clip.min, vec2(clip.width(), 2.0));
            g.rect_filled(line, 1, colour);
        }
    }
    // Which one's on is said by its edge, and its thickness.
    let (thick, edge) = match (on, e.hovered() || e.has_focus()) {
        (true, _) => (3.0, t.accent),
        (false, true) => (2.0, t.accent_bright),
        (false, false) => (1.0, t.line),
    };
    let edge = Stroke::new(thick, edge);
    g.rect_stroke(r, round, edge, egui::StrokeKind::Inside);
    e
}

#[cfg(test)]
#[path = "looks_tests.rs"]
mod looks_tests;
