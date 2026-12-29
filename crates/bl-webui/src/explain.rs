//! "What is this doing?" in the window (plan §2b): a control says which
//! explainer is about it, its tooltip leads with the short version, and `?`
//! over it opens the card. The words come from bl-explain
//! (`content/explainers`); this file only finds and draws them.

use crate::theme::Theme;
use bl_explain::{Card, Figure};
use bl_web::InsertView;
use egui::{pos2, vec2, CornerRadius, RichText, Sense, Stroke};

/// What the card shows for `explain` with no topic: the list of pages.
pub(crate) const CONTENTS: &str = "";

fn slot() -> egui::Id {
    egui::Id::unique("explain-over")
}

/// Say which explainer the pointer (or keyboard focus) is on this frame.
pub(crate) fn here(ctx: &egui::Context, topic: &str) {
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(slot(), (topic.to_owned(), now)));
}

/// The explainer for what's under the pointer, as of the last frame drawn.
pub(crate) fn over(ctx: &egui::Context) -> Option<String> {
    let (topic, at) = ctx.data(|d| d.get_temp::<(String, u64)>(slot()))?;
    // Keys are read before the frame is drawn, so the mark is a pass old.
    (ctx.cumulative_pass_nr().saturating_sub(at) <= 2).then_some(topic)
}

/// A control that has an explainer.
pub(crate) trait Explains: Sized {
    /// `topic` as in `mixer.fader`; built only while pointed at.
    fn explains_with(self, topic: impl FnOnce() -> String) -> Self;
    fn explains(self, topic: &str) -> Self {
        self.explains_with(|| topic.to_owned())
    }
    /// Only for the ? key: something the pointer often rests on, where a
    /// hint would keep covering what's under it.
    fn explains_when_asked(self, topic: &str) -> Self;
}

impl Explains for egui::Response {
    fn explains_when_asked(self, topic: &str) -> Self {
        if self.contains_pointer() {
            here(&self.ctx, topic);
        }
        self
    }

    fn explains_with(self, topic: impl FnOnce() -> String) -> Self {
        let pointed = self.contains_pointer();
        if !pointed && !self.has_focus() {
            return self;
        }
        let topic = topic();
        // The pointer says more than where the keyboard was left.
        if pointed || over(&self.ctx).is_none() {
            here(&self.ctx, &topic);
        }
        self.on_hover_ui(|ui| {
            if let Some(c) = bl_explain::card(&topic) {
                ui.set_max_width(260.0);
                ui.label(c.short());
                ui.weak("? explains");
            }
        })
    }
}

/// A plugin's own page, or its kind's if Backline doesn't make it.
pub(crate) fn plugin_topic(kind: &str, name: &str) -> String {
    let group = bl_dsp::spec(kind).map_or("", |s| s.group);
    bl_explain::plugin_topic(kind, group, name)
}

/// One setting's explainer, or its plugin's.
pub(crate) fn setting_topic(kind: &str, name: &str, id: &str) -> String {
    if id == bl_dsp::BLEND.id {
        return "mixer.blend".into();
    }
    let own = format!("{kind}.{id}");
    match bl_explain::card(&own) {
        Some(_) => own,
        None => plugin_topic(kind, name),
    }
}

pub(crate) fn insert_topic(p: &InsertView) -> String {
    plugin_topic(&p.kind, &p.name)
}

/// The card's window. Returns where to go next: another topic, or `None`
/// once closed.
/// `hear`: the line that plays the difference what it's about makes here.
pub(crate) fn window(
    ctx: &egui::Context,
    t: &Theme,
    topic: &str,
    hear: Option<String>,
    out: &mut Vec<String>,
) -> Option<String> {
    let mut open = true;
    let mut next = topic.to_owned();
    let found = bl_explain::card(topic);
    let screen = ctx.content_rect();
    egui::Window::new("What is this doing?")
        .id(egui::Id::unique("explain-card"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(pos2((screen.right() - 340.0).max(0.0), screen.top() + 90.0))
        .show(ctx, |ui| {
            ui.set_width(300.0f32.min(screen.width() - 32.0).max(120.0));
            let tall = (screen.height() - 120.0).max(120.0);
            egui::ScrollArea::vertical()
                .max_height(tall)
                .show(ui, |ui| match found {
                    Some(c) => {
                        if let Some(line) = &hear {
                            let b = egui::Button::new("Hear the difference")
                                .min_size(vec2(0.0, 30.0));
                            let r = ui.add(b);
                            if r.on_hover_text("Your track with it and without it, as loud as each other: flip between them while it plays").clicked() {
                                out.push(line.clone());
                            }
                        }
                        card(ui, t, &c, &mut next)
                    }
                    None => contents(ui, t, &mut next),
                });
        });
    open.then_some(next)
}

fn card(ui: &mut egui::Ui, t: &Theme, c: &Card, next: &mut String) {
    if let Some(s) = c.section {
        // Where it belongs, and the way back up.
        if ui
            .link(RichText::new(&c.page.intro.name).size(t.size(0)))
            .clicked()
        {
            *next = c.page.key.clone();
        }
        ui.heading(&s.name);
    } else {
        if ui
            .link(RichText::new("Everything explained").size(t.size(0)))
            .clicked()
        {
            *next = CONTENTS.to_owned();
        }
        ui.heading(c.name());
    }
    if let Some(f) = c.figure() {
        ui.add_space(t.gap(0));
        figure(ui, t, f);
    }
    for p in c.text() {
        ui.add_space(t.gap(0));
        ui.label(RichText::new(p).color(t.text));
    }
    for (i, tip) in c.tips().iter().enumerate() {
        ui.add_space(t.gap(0));
        if i == 0 {
            ui.label(
                RichText::new("TRY THIS")
                    .size(t.size(0))
                    .color(t.accent)
                    .strong(),
            );
        }
        ui.label(RichText::new(tip).color(t.text));
    }
    if !c.page.sections.is_empty() {
        ui.add_space(t.gap(1));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for s in &c.page.sections {
                let here = c.section.is_some_and(|x| x.ids == s.ids);
                let name = RichText::new(&s.name).size(t.size(0));
                if ui.selectable_label(here, name).clicked() {
                    *next = format!("{}.{}", c.page.key, s.ids[0]);
                }
            }
        });
    }
}

fn contents(ui: &mut egui::Ui, t: &Theme, next: &mut String) {
    ui.heading("Everything explained");
    ui.label(
        RichText::new("Point at a control and press ? to see what it does, or pick one here.")
            .color(t.text),
    );
    ui.add_space(t.gap(0));
    ui.horizontal_wrapped(|ui| {
        for p in bl_explain::pages() {
            if ui.selectable_label(false, &p.intro.name).clicked() {
                *next = p.key.clone();
            }
        }
    });
}

/// Draw a figure: what happens in the accent, what was there before (or a
/// guide) quietly, so the two differ in weight as well as colour (BL-ENC-01).
fn figure(ui: &mut egui::Ui, t: &Theme, f: &Figure) {
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(w, w * 0.5), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &f.caption));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let g = ui.painter().with_clip_rect(rect);
    g.rect_filled(rect, CornerRadius::same(t.radius), t.bg);
    let sheet = rect.shrink(t.gap(0));
    let place = |(x, y): (f32, f32)| {
        pos2(
            sheet.left() + x * sheet.width(),
            sheet.bottom() - y * sheet.height(),
        )
    };
    for quiet in [true, false] {
        for s in f.strokes.iter().filter(|s| s.faint == quiet) {
            let stroke = if quiet {
                Stroke::new(1.0, t.muted)
            } else {
                Stroke::new(2.0, t.accent)
            };
            let points = s.points.iter().map(|p| place(*p)).collect();
            g.add(egui::Shape::line(points, stroke));
        }
    }
    for l in &f.labels {
        let font = egui::FontId::proportional(t.size(0));
        let text = g.layout_no_wrap(l.text.clone(), font, t.text);
        // Near an edge, a label moves in rather than being cut off.
        let mut at = egui::Align2::CENTER_CENTER.anchor_size(place(l.at), text.size());
        let dx =
            (rect.left() + 2.0 - at.left()).max(0.0) - (at.right() - rect.right() + 2.0).max(0.0);
        let dy =
            (rect.top() + 1.0 - at.top()).max(0.0) - (at.bottom() - rect.bottom() + 1.0).max(0.0);
        at = at.translate(vec2(dx, dy));
        g.rect_filled(at.expand(1.0), CornerRadius::ZERO, t.bg.gamma_multiply(0.8));
        g.galley(at.min, text, t.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use bl_web::Session;

    fn draw(app: &mut App, song: &mut Session, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1400.0, 1000.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
        out.textures_delta.clear();
    }

    /// Down and up again: held, a second press counts as a repeat.
    fn key(key: egui::Key) -> Vec<egui::Event> {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        vec![event(true), event(false)]
    }

    /// Every topic a control names in this crate's code has a card: a typo
    /// would be a control that explains nothing.
    #[test]
    fn every_control_that_says_it_has_an_explainer_does() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for f in std::fs::read_dir(dir).unwrap() {
                let p = f.unwrap().path();
                if p.is_dir() {
                    files(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
        let mut all = Vec::new();
        files(
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
            &mut all,
        );
        let mut seen = 0;
        for f in all {
            let text = std::fs::read_to_string(&f).unwrap();
            for start in ["\"mixer.", "\"edit.", "\"song.", "\"browser.", "\"look."] {
                for (i, _) in text.match_indices(start) {
                    let topic = text[i + 1..].split('"').next().unwrap();
                    // Not whole topics: prefixes, and commands with words after.
                    if topic.ends_with('.') || topic.contains(['{', ' ']) {
                        continue;
                    }
                    seen += 1;
                    // A command can share the first word: "song.open".
                    let known = bl_explain::card(topic).is_some()
                        || bl_commands::find_command(topic).is_some();
                    assert!(known, "{f:?}: {topic}");
                }
            }
        }
        assert!(seen > 25, "{seen}");
    }

    #[test]
    fn question_mark_over_a_fader_explains_it_and_elsewhere_shows_the_keys() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        app.tab = crate::app::View::Mixer;
        let ctx = egui::Context::default();
        for _ in 0..3 {
            draw(&mut app, &mut song, &ctx, vec![]);
        }
        let fader = app
            .fader_hits
            .iter()
            .find(|(_, r)| r.left() > 300.0)
            .unwrap()
            .1;
        let to = |p| vec![egui::Event::PointerMoved(p)];
        draw(&mut app, &mut song, &ctx, to(fader.center()));
        draw(&mut app, &mut song, &ctx, vec![]);
        draw(&mut app, &mut song, &ctx, key(egui::Key::Questionmark));
        assert_eq!(app.explaining(), Some("mixer.fader"));
        assert!(!app.edit.cheat_sheet);
        draw(&mut app, &mut song, &ctx, vec![]);
        // Escape puts it away.
        draw(&mut app, &mut song, &ctx, key(egui::Key::Escape));
        assert_eq!(app.explaining(), None);
        // Over nothing in particular: the keys, as ever.
        draw(&mut app, &mut song, &ctx, to(pos2(-50.0, -50.0)));
        for _ in 0..3 {
            draw(&mut app, &mut song, &ctx, vec![]);
        }
        draw(&mut app, &mut song, &ctx, key(egui::Key::Questionmark));
        assert_eq!(app.explaining(), None);
        assert!(app.edit.cheat_sheet);
    }

    #[test]
    fn every_card_draws_and_the_command_opens_and_closes_it() {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        let ctx = egui::Context::default();
        app.run(&mut song, "explain compressor ratio", 0);
        assert_eq!(app.explaining(), Some("compressor.ratio"));
        app.run(&mut song, "explain wobblefish", 0);
        assert_eq!(
            app.explaining(),
            Some("compressor.ratio"),
            "a miss changes nothing"
        );
        app.run(&mut song, "explain", 0);
        assert_eq!(app.explaining(), None);
        app.run(&mut song, "explain", 0);
        assert_eq!(app.explaining(), Some(CONTENTS));
        draw(&mut app, &mut song, &ctx, vec![]);
        for p in bl_explain::pages() {
            let ids = p.sections.iter().map(|s| format!("{}.{}", p.key, s.ids[0]));
            for topic in std::iter::once(p.key.clone()).chain(ids) {
                app.run(&mut song, &format!("explain {topic}"), 0);
                assert_eq!(app.explaining(), Some(topic.as_str()));
                draw(&mut app, &mut song, &ctx, vec![]);
            }
        }
    }

    #[test]
    fn other_makers_plugins_and_their_settings_fall_back_to_their_kind() {
        assert_eq!(
            setting_topic("compressor", "Compressor", "ratio"),
            "compressor.ratio"
        );
        assert_eq!(
            setting_topic("airwindows_adclip7", "ADClip 7", "boost"),
            "plugins.dynamics"
        );
        assert_eq!(
            setting_topic("ext:VST3:Big Hall", "Big Hall", "x"),
            "plugins.reverb"
        );
        assert_eq!(setting_topic("", "", ""), "plugins.other");
    }
}
