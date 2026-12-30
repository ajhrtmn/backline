//! The song's name in the top bar, with the Alternate that's open beside it,
//! and the menu it opens: the song's Alternates, sketches and Versions
//! (M6-ux item 6). All of it by a plain tap (BL-TCH-01).

use super::*;
use bl_commands::quote;
use bl_web::AlternateView;
use egui::containers::menu;

/// A long name takes at most this much of the bar: the song's alone, or with
/// its Alternate's.
const TITLE: f32 = 150.0;
const BOTH: f32 = 240.0;
/// As high as a finger needs (BL-TCH-02).
const ROW: f32 = 26.0;

/// What the window remembers of the menu.
pub struct Alternates {
    /// Versions Backline made by itself are in the list.
    pub automatic: bool,
}

impl Default for Alternates {
    fn default() -> Self {
        Alternates { automatic: true }
    }
}

fn row(ui: &mut egui::Ui, on: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let b = egui::Button::selectable(on, text)
        .truncate()
        .min_size(vec2(0.0, ROW));
    let across = egui::Layout::top_down_justified(egui::Align::Min);
    ui.with_layout(across, |ui| ui.add(b)).inner
}

/// A row with Compare at its end: the name, and whether that was tapped.
fn beside(
    ui: &mut egui::Ui,
    t: &Theme,
    on: bool,
    text: impl Into<egui::WidgetText>,
    compare: bool,
) -> (egui::Response, bool) {
    let size = vec2(ui.available_width(), ROW);
    let ends = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(size, ends, |ui| {
        let words = RichText::new("Compare").size(t.size(0));
        let b = egui::Button::new(words).min_size(vec2(0.0, ROW));
        let tapped = compare
            && ui
                .add(b)
                .on_hover_text("See what's different between this and the song as it is")
                .explains("song.compare")
                .clicked();
        (row(ui, on, text), tapped)
    })
    .inner
}

impl App {
    /// The open one, if the song has others.
    fn open_alternate(&self) -> Option<&AlternateView> {
        let all = &self.view.alternates;
        all.iter().find(|a| a.open).filter(|_| all.len() > 1)
    }

    /// What the bar's width depends on.
    pub(super) fn title_words(&self) -> Option<(&str, bool)> {
        self.open_alternate().map(|a| (&*a.name, a.sketch))
    }

    /// Another Alternate is open: what the window kept of the last one's
    /// edits isn't about this one. What it knows by tracks and clips is:
    /// those are the same in both.
    pub(super) fn alternate_opened(&mut self) {
        self.edit.auto.moved.clear();
        self.note = None;
    }

    pub(super) fn song_name(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let title = &self.view.title;
        let mut words = egui::text::LayoutJob::default();
        let font = egui::TextStyle::Button.resolve(ui.style());
        let mut add = |s: &str, colour| {
            words.append(s, 0.0, egui::TextFormat::simple(font.clone(), colour));
        };
        add(title, t.text);
        let mut hover = title.clone();
        let mut most = TITLE;
        if let Some(a) = self.open_alternate() {
            add(" · ", t.muted);
            add(&a.name, t.accent_bright);
            hover = format!("{title} · {}", a.name);
            most = BOTH;
        }
        let name = egui::Button::new(words)
            .frame_when_inactive(false)
            .truncate();
        // The switch for automatic ones leaves it open.
        let config =
            menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let menu = ui.scope(|ui| {
            ui.set_max_width(most);
            // In a narrow window the name is under "More", itself a menu.
            let under_more = menu::is_in_menu(ui);
            let show = |ui: &mut egui::Ui| {
                ui.set_width(270.0);
                // A menu stops at 400 points unless it's told not to.
                let room = (ui.ctx().content_rect().height() - 80.0).max(80.0);
                ui.set_max_height(room);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .show(ui, |ui| self.song_menu(ui, t, out));
            };
            if under_more {
                let arrow = menu::SubMenuButton::arrow_atom(None);
                let name = menu::SubMenuButton::from_button(name.right_text(arrow));
                name.config(config).ui(ui, show).0
            } else {
                let name = name.right_text(RichText::new("▾").color(t.muted));
                let name = menu::MenuButton::from_button(name);
                name.config(config).ui(ui, show).0
            }
        });
        menu.inner
            .on_hover_text(format!("{hover}\nIts Alternates, sketches and Versions"))
            .explains("song.alternates");
    }

    fn song_menu(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let view = self.view.clone();
        let mut typed = None;
        let small = |s: &str| RichText::new(s.to_owned()).size(t.size(0)).color(t.muted);
        if view.alternates.is_empty() {
            ui.label(small("Save the song to a folder to give it Alternates."));
        } else {
            ui.label(small("Alternates"));
            for a in &view.alternates {
                let name = match a.sketch {
                    true => format!("{} (sketch)", a.name),
                    false => a.name.clone(),
                };
                let (r, compare) = beside(ui, t, a.open, name, !a.open);
                if r.clicked() && !a.open {
                    out.push(format!("alt.switch {}", quote(&a.name)));
                    ui.close();
                }
                if compare {
                    out.push(format!("compare {}", quote(&format!("alt:{}", a.id))));
                    ui.close();
                }
            }
            ui.separator();
            if row(ui, false, "New Alternate…").clicked() {
                typed = Some("alt.new ".to_owned());
            }
            let sketch = row(ui, false, "Sketch").on_hover_text(
                "Try something in an Alternate to keep or throw away. This one stays as it is.",
            );
            if sketch.clicked() {
                out.push("sketch".into());
                ui.close();
            }
            let open = view.alternates.iter().find(|a| a.open);
            if let Some(a) = open.filter(|_| view.alternates.len() > 1) {
                if row(ui, false, format!("Rename \"{}\"…", a.name)).clicked() {
                    typed = Some(format!("alt.rename {} ", quote(&a.name)));
                }
                let end: &[(&str, &str)] = match (a.sketch, a.main) {
                    (true, _) => &[
                        ("Keep This Sketch", "sketch.keep"),
                        ("Drop This Sketch", "sketch.drop"),
                    ],
                    (false, true) => &[],
                    (false, false) => &[("Remove This Alternate", "alt.remove")],
                };
                for (says, line) in end {
                    if row(ui, false, *says).clicked() {
                        out.push(format!("{line} {}", quote(&a.name)));
                        ui.close();
                    }
                }
            }
        }
        ui.separator();
        ui.label(small("Versions"));
        let lane = row(ui, self.life.open, "History")
            .on_hover_text("The song's whole life above the ruler: see and hear it as it was")
            .explains("song.history");
        if lane.clicked() {
            out.push("history".into());
            ui.close();
        }
        if row(ui, false, "Save a Version…").clicked() {
            typed = Some("version.save ".into());
        }
        let shown = self.alternates.automatic;
        let any = view.versions.iter().any(|v| v.automatic);
        if any && row(ui, shown, "Show Automatic Ones").clicked() {
            self.alternates.automatic = !shown;
        }
        let shown = self.alternates.automatic;
        let list = view.versions.iter().filter(|v| shown || !v.automatic);
        // Newest first; the window for them has all, however many.
        for v in list.rev().take(40) {
            let colour = if v.automatic { t.muted } else { t.text };
            let mut name = RichText::new(&v.name).color(colour);
            if v.automatic {
                name = name.italics();
            }
            let (r, compare) = beside(ui, t, false, name, true);
            if compare {
                out.push(format!("compare {}", quote(&format!("version:{}", v.id))));
                ui.close();
            }
            // What's new in it; one that's scrolled away isn't worked out.
            let seen = ui.is_rect_visible(r.rect);
            let new = seen.then(|| self.summaries.of(&v.id)).flatten();
            let new = small(new.unwrap_or(" "));
            ui.add(egui::Label::new(new).truncate().selectable(false));
            let r = r.on_hover_text(match v.automatic {
                true => "Kept by Backline. Go back to it; the song as it is now is kept too",
                false => "Go back to it; the song as it is now is kept as a Version too",
            });
            if r.clicked() {
                out.push(format!("version.restore {}", quote(&v.id)));
                ui.close();
            }
        }
        if let Some(line) = typed {
            self.type_command(&line);
            ui.close();
        }
    }
}

#[cfg(test)]
#[path = "alternate_tests.rs"]
pub(super) mod tests;
