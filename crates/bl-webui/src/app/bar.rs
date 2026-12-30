//! The bar along the top: views, transport, where the playhead is, the
//! song's numbers, and switches. One line at any width: what doesn't fit
//! moves into More, least important first (UX fix 13).

use super::{App, View};
use crate::explain::Explains;
use crate::fold::fitting;
use crate::theme::{display, Theme};
use bl_commands::format_position;
use egui::containers::menu;
use egui::{pos2, vec2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke};
use std::hash::{Hash, Hasher};

/// The groups of the bar, in order, with how much each matters.
const GROUPS: &[(Group, u8)] = &[
    (Group::Brand, 3),
    (Group::Title, 6),
    (Group::Live, 4),
    (Group::Views, 10),
    (Group::Transport, 11),
    (Group::Cycle, 8),
    (Group::Bar, 11),
    (Group::Time, 6),
    (Group::Cursor, 5),
    (Group::Tempo, 8),
    (Group::Meter, 7),
    (Group::Key, 7),
    (Group::Notice, 2),
    // These fold first.
    (Group::Sections, 0),
    (Group::Setup, 0),
    (Group::Usage, 1),
    (Group::Delay, 2),
    (Group::Listening, 5),
    // Behind LISTEN when there's no room, not in More.
    (Group::Levels, 0),
    (Group::Panes, 9),
    (Group::StreamSafe, 10),
    (Group::Stretching, 8),
    (Group::Exporting, 9),
    (Group::Printing, 9),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Group {
    Brand,
    Title,
    Live,
    Views,
    Transport,
    Cycle,
    Bar,
    Time,
    Cursor,
    Tempo,
    Meter,
    Key,
    Notice,
    Sections,
    Setup,
    Usage,
    Delay,
    Listening,
    Levels,
    Panes,
    StreamSafe,
    Stretching,
    Exporting,
    Printing,
}

/// Room kept for the More button.
const MORE: f32 = 58.0;
/// The same while it says there was a dropout.
const MORE_DROPOUT: f32 = 78.0;
/// Meters offered; any other is typed.
const METERS: [&str; 10] = [
    "4/4", "3/4", "2/4", "2/2", "5/4", "6/4", "6/8", "7/8", "9/8", "12/8",
];

impl App {
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let space = ui.available_width();
        let gap = t.gap(1);
        // Between the groups only the gaps put there: one that has nothing to
        // show takes no room. Inside a group, and in More, things are 4 apart.
        let inside = |ui: &mut egui::Ui| ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().item_spacing.x = 0.0;
        // Widths measured the last time each was drawn with these words in it.
        let id = ui.scope_id().with(("bar-widths", self.bar_words()));
        let known: Option<Vec<f32>> = ui.data(|d| d.get_temp(id));
        let shown = match &known {
            Some(w) => {
                let place = |g: Group| GROUPS.iter().position(|x| x.0 == g);
                let (levels, number) = (place(Group::Levels), place(Group::Listening));
                let mut w = w.clone();
                let buttons = levels.map_or(0.0, |i| std::mem::take(&mut w[i]));
                let p: Vec<u8> = GROUPS.iter().map(|g| g.1).collect();
                let dropout = !self.usage.hidden && self.usage.missed() > 0;
                let wide = dropout || self.listening.turned_down().is_some();
                let more = if wide { MORE_DROPOUT } else { MORE };
                // Each width has its gap in it.
                let mut shown = fitting(&w, &p, 0.0, more, space);
                if let (Some(l), Some(n)) = (levels, number) {
                    shown[l] = true;
                    let folded = shown.contains(&false);
                    let taken: f32 = w.iter().zip(&shown).filter(|x| *x.1).map(|x| x.0).sum();
                    let taken = taken + if folded { more } else { 0.0 };
                    shown[l] = shown[n] && taken + buttons <= space;
                }
                shown
            }
            None => vec![true; GROUPS.len()],
        };
        let folds = |g: Group| GROUPS.iter().zip(&shown).any(|(x, s)| x.0 == g && !s);
        self.listening.buttons_inside = folds(Group::Levels) && !folds(Group::Listening);
        let mut widths = Vec::with_capacity(GROUPS.len());
        ui.horizontal_centered(|ui| {
            for (&(g, _), &show) in GROUPS.iter().zip(&shown) {
                if !show {
                    widths.push(0.0);
                    continue;
                }
                let from = ui.cursor().left();
                // The bar's whole height, so a tall readout and a short button
                // share a middle line and neither hangs out of the bar.
                let size = vec2(ui.available_width(), ui.available_height());
                let row = egui::Layout::left_to_right(egui::Align::Center);
                let w = ui
                    .allocate_ui_with_layout(size, row, |ui| {
                        inside(ui);
                        self.group(ui, &t, g, out);
                    })
                    .response
                    .rect
                    .width();
                let drew = w > 1.0;
                if drew {
                    ui.add_space(gap);
                }
                widths.push(if drew { ui.cursor().left() - from } else { 0.0 });
            }
            let folded = |(g, s): (&(Group, u8), &bool)| !s && g.0 != Group::Levels;
            if GROUPS.iter().zip(&shown).any(folded) {
                inside(ui);
                self.more(ui, &t, &shown, out);
            }
        });
        if known.is_none() {
            ui.data_mut(|d| d.insert_temp(id, widths));
            // This frame drew everything to measure it; the next one fits.
            ui.ctx().request_repaint();
        }
    }

    /// Everything that changes how wide a group is.
    fn bar_words(&self) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        let v = &self.view;
        (
            &v.title,
            &v.meter,
            &v.key,
            v.click,
            v.stream_safe,
            v.master_mono,
        )
            .hash(&mut h);
        self.title_words().hash(&mut h);
        v.count_in_bars.hash(&mut h);
        let grid = self.grid();
        let places = [self.transport.position(), self.edit.cursor];
        places
            .map(|p| {
                (
                    grid.bar_beat(p).len(),
                    format_position(p, grid.rate()).len(),
                )
            })
            .hash(&mut h);
        format!("{:.1}", v.tempo_bpm).len().hash(&mut h);
        self.transport.state().is_some().hash(&mut h);
        (self.live.status(), self.plays_notes()).hash(&mut h);
        // As wide as its digits, so a count going down doesn't measure again.
        self.stretching.to_string().len().hash(&mut h);
        (self.stretching > 0).hash(&mut h);
        self.exporting.is_some().hash(&mut h);
        self.printing
            .map(|p| (p.freeze, p.percent.is_some(), p.waiting.min(99)))
            .hash(&mut h);
        (self.usage.hidden, self.audio.delay()).hash(&mut h);
        (v.sections.is_empty(), self.edit.section_row.shown).hash(&mut h);
        self.low_latency_now().hash(&mut h);
        self.listening.bar_words().hash(&mut h);
        format!(
            "{:.1}{:.1}",
            self.low_latency_report.0, self.low_latency_report.1
        )
        .hash(&mut h);
        (
            self.budget_dismissed,
            self.big_song_seen,
            v.nodes.len() > 200,
        )
            .hash(&mut h);
        (
            self.song_cost() as i64,
            self.live_load.is_some_and(|l| l > 0.7),
        )
            .hash(&mut h);
        h.finish()
    }

    /// The song's grid, for places in it.
    pub(super) fn grid(&self) -> bl_edit::Grid {
        crate::edit::grid(&self.view, self.edit.division)
    }

    /// What didn't fit. Lit, with a word, while something in it is on that
    /// changes what you hear.
    fn more(&mut self, ui: &mut egui::Ui, t: &Theme, shown: &[bool], out: &mut Vec<String>) {
        let hidden = |g: Group| GROUPS.iter().zip(shown).any(|(x, s)| x.0 == g && !s);
        let usage = !self.usage.hidden && hidden(Group::Usage);
        let lost = usage && self.usage.missed() > 0;
        let turned_down = self
            .listening
            .turned_down()
            .filter(|_| hidden(Group::Listening) && self.transport.state().is_some());
        let on = if lost {
            Some("Dropout")
        } else if turned_down.is_some() {
            turned_down.as_deref()
        } else if !hidden(Group::Setup) {
            None
        } else if self.view.master_mono {
            Some("Mono")
        } else if self.low_latency_now() {
            Some("Low")
        } else {
            None
        };
        let label = match on {
            Some(w) => RichText::new(format!("{w} ▾"))
                .color(if lost { t.clip } else { t.accent_bright })
                .strong(),
            None => RichText::new("More ▾"),
        };
        // The tempo in it can be clicked and typed, so not every click closes
        // it: what's chosen in it does.
        let config =
            menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let more = menu::MenuButton::new(label).config(config);
        let (r, _) = more.ui(ui, |ui| {
            let now = |app: &Self, out: &[String]| {
                let asked = out.len() + app.menu_lines.len();
                (asked, app.tab, app.saved.open, app.panes, app.focus_line)
            };
            let before = now(self, out);
            for (&(g, _), show) in GROUPS.iter().zip(shown) {
                let behind = g == Group::Levels && self.listening.buttons_inside;
                if !show && g != Group::Brand && !behind {
                    ui.horizontal(|ui| self.group(ui, t, g, out));
                }
            }
            if now(self, out) != before {
                ui.close();
            }
        });
        r.on_hover_text("The rest of this bar; a wider window shows it all");
    }

    fn group(&mut self, ui: &mut egui::Ui, t: &Theme, g: Group, out: &mut Vec<String>) {
        let grid = self.grid();
        match g {
            Group::Brand => {
                ui.label(
                    RichText::new("BACKLINE")
                        .font(FontId::new(t.size(5), display()))
                        .color(t.accent_bright),
                );
            }
            Group::Title => self.song_name(ui, t, out),
            Group::Live => self.live_status(ui, t, out),
            Group::Views => self.views(ui, out),
            Group::Transport => self.transport_buttons(ui, t, out),
            Group::Cycle => self.cycle_button(ui, t, out),
            Group::Bar => {
                if self.transport.state().is_some() {
                    let at = grid.bar_beat(self.transport.position());
                    readout(ui, t, "BAR", &at, "song.playhead");
                }
            }
            Group::Time => {
                if self.transport.state().is_some() {
                    let at = format_position(self.transport.position(), grid.rate());
                    readout(ui, t, "TIME", &at, "song.playhead");
                }
            }
            Group::Cursor => {
                let at = grid.bar_beat(self.edit.cursor);
                readout(ui, t, "CURSOR", &at, "edit.cursor");
            }
            Group::Tempo => self.tempo_readout(ui, t, out),
            Group::Meter => self.meter_readout(ui, t, out),
            Group::Key => self.key_readout(ui, t, out),
            Group::Notice => self.budget_notice(ui, t, out),
            Group::Sections => self.section_button(ui, out),
            Group::Setup => self.setup_switches(ui, t, out),
            Group::Usage => {
                if !self.usage.hidden {
                    self.usage.show(ui, t).explains("song.usage");
                }
            }
            Group::Delay => self.delay_readout(ui, t),
            Group::Listening => self.listening_group(ui, t, out),
            Group::Levels => self.listening_buttons(ui, t, out),
            Group::Panes => self.pane_switches(ui),
            Group::StreamSafe => {
                if self.view.stream_safe {
                    ui.label(
                        RichText::new("STREAM SAFE")
                            .monospace()
                            .strong()
                            .color(crate::sight::ink_on(t.solo))
                            .background_color(t.solo),
                    );
                }
            }
            Group::Exporting => self.export_progress(ui, t, out),
            Group::Printing => self.print_progress(ui, t, out),
            Group::Stretching => {
                if self.stretching > 0 {
                    let n = self.stretching;
                    ui.label(
                        RichText::new(format!("STRETCHING {n}"))
                            .monospace()
                            .color(t.accent),
                    )
                    .on_hover_text(
                        "Sounds still being stretched to the song's tempo. \
                         A quick, rougher copy plays until each is done; freezing waits for them.",
                    );
                }
            }
        }
    }

    fn live_status(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let Some(s) = self.live.status() else {
            // Offered where there's something to play.
            if self.plays_notes()
                && (ui.button("♪ Typing"))
                    .on_hover_text("Play this track from your keyboard, or from keys on screen")
                    .clicked()
            {
                out.push("keys.musical on".into());
            }
            return;
        };
        let on = egui::Button::selectable(true, RichText::new(s).color(t.accent_bright));
        if (ui.add(on))
            .on_hover_text("Musical typing: Z/X octave, C/V velocity; click to stop")
            .clicked()
        {
            out.push("keys.musical off".into());
        }
        if ui
            .small_button("Capture")
            .on_hover_text(
                "Keep the last minute you played as a MIDI clip at the edit cursor (capture)",
            )
            .clicked()
        {
            out.push("capture".into());
        }
    }

    fn views(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        if self.width < 520.0 {
            ui.spacing_mut().button_padding.x = 2.0;
        }
        let start = self.saved.open;
        if ui
            .selectable_label(start, "Start")
            .on_hover_text("Templates, recent songs and their Versions (start)")
            .explains("song.start")
            .clicked()
        {
            out.push(if start { "start off" } else { "start on" }.into());
        }
        for (tab, name) in [(View::Tracks, "Tracks"), (View::Mixer, "Mixer")] {
            if ui
                .selectable_label(!start && self.tab == tab, name)
                .on_hover_text("Ctrl/Cmd+1 and +2 switch views")
                .clicked()
            {
                self.saved.open = false;
                self.tab = tab;
            }
        }
    }

    /// Return to start, play or stop, record, follow. Nothing without an
    /// engine to run them.
    fn transport_buttons(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        if self.transport.state().is_none() {
            return;
        }
        ui.spacing_mut().item_spacing.x = 2.0;
        let (playing, recording) = (self.transport.playing(), self.transport.recording());
        let follow = self.transport.follow;
        let play = if playing { "Stop" } else { "Play" };
        for (icon, on, name, key, line) in [
            (
                Icon::Start,
                false,
                "Return to start",
                "Enter",
                "transport.start",
            ),
            (
                if playing { Icon::Stop } else { Icon::Play },
                playing,
                play,
                "Space",
                "transport.toggle",
            ),
            (Icon::Record, recording, "Record", "R", "transport.record"),
            (
                Icon::Follow,
                follow,
                "Follow the playhead",
                "",
                "transport.follow",
            ),
        ] {
            let hint = match key {
                "" => name.to_owned(),
                "R" => self.record_hint(),
                _ => format!("{name} ({key})"),
            };
            if icon_button(ui, t, icon, on, name)
                .on_hover_text(hint)
                .explains(match icon {
                    Icon::Record => "song.record",
                    Icon::Follow => "song.follow",
                    _ => "song.playhead",
                })
                .clicked()
            {
                out.push(line.into());
            }
        }
    }

    /// Round and round, or not. Its menu is the ruler's.
    fn cycle_button(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        if self.transport.state().is_none() {
            return;
        }
        let on = self.view.cycle.is_some_and(|c| c.2);
        if icon_button(ui, t, Icon::Cycle, on, "Cycle")
            .on_hover_text("Cycle (C)")
            .explains("song.cycle")
            .clicked()
        {
            let range = self.edit.range.as_ref();
            out.push(crate::ranges::toggle(&self.view, range, self.edit.cursor));
        }
    }

    /// The first section by a plain tap, also where there are no menus, or
    /// the row back when it's hidden (BL-TCH-01). The row has the rest.
    fn section_button(&mut self, ui: &mut egui::Ui, out: &mut Vec<String>) {
        let none = self.view.sections.is_empty();
        if !none && self.edit.section_row.shown {
            return;
        }
        let says = if none { "+ Section" } else { "Sections" };
        if ui.button(says).explains("song.section").clicked() {
            if none {
                self.choose(super::menus::Do::Section);
            } else {
                out.push("section.row on".into());
            }
        }
    }

    /// DELAY: how late the sound is heard, when it's enough to feel. A click
    /// goes to where it can be changed.
    fn delay_readout(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let Some(delay) = self.audio.delay().filter(|_| !self.usage.hidden) else {
            return;
        };
        let r = readout_box(ui, t, "DELAY", |ui| {
            let value = RichText::new(delay).monospace().color(t.solo);
            ui.add(egui::Label::new(value).extend().sense(Sense::click()))
        })
        .on_hover_text(self.audio.delay_words().unwrap_or_default());
        if r.clicked() {
            self.settings_open = true;
        }
    }

    /// METER: common meters, or any other typed.
    fn meter_readout(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        readout_box(ui, t, "METER", |ui| {
            ui.spacing_mut().button_padding = vec2(2.0, 0.0);
            ui.spacing_mut().interact_size.y = 0.0;
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let now = RichText::new(&self.view.meter).monospace().color(t.accent);
            ui.menu_button(now, |ui| {
                for m in METERS {
                    if ui.selectable_label(self.view.meter == m, m).clicked() {
                        out.push(format!("song.meter {m}"));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Another…").clicked() {
                    self.type_command("song.meter ");
                    ui.close();
                }
            })
            .response
        })
        .on_hover_text("Beats in a bar, and which note is a beat")
        .explains("song.meter");
    }

    /// Start a command in the command bar for someone to finish.
    pub(super) fn type_command(&mut self, start: &str) {
        self.panes.command = true;
        self.line = start.into();
        self.focus_line = true;
    }

    /// Low latency, the click, the count-in and the mono check.
    fn setup_switches(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        self.low_latency_badge(ui, t, out);
        let (label, next) = match self.view.click {
            "always" => ("Click: always", "off"),
            "recording" => ("Click: rec only", "always"),
            _ => ("Click: off", "recording"),
        };
        if ui
            .selectable_label(self.view.click != "off", label)
            .on_hover_text("Metronome: off, while recording, or always")
            .explains("song.click")
            .clicked()
        {
            out.push(format!("click {next}"));
        }
        let bars = self.view.count_in_bars;
        if ui
            .selectable_label(bars > 0, format!("Count-in {bars}"))
            .explains("song.countin")
            .clicked()
        {
            out.push(format!("countin {}", (bars + 1) % 3));
        }
        let mono = self.view.master_mono;
        let master = if mono {
            "Master ● Mono"
        } else {
            "Master ●● Stereo"
        };
        if ui
            .selectable_label(mono, master)
            .on_hover_text("Sum the master to mono to check the mix (master.mono)")
            .explains("mixer.mastermono")
            .clicked()
        {
            out.push(format!("master.mono {}", if mono { "off" } else { "on" }));
        }
    }

    /// Lit means shown.
    fn pane_switches(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        let (left, right) = self.panes_seen();
        if ui
            .selectable_label(left, "▌")
            .on_hover_text("Show or hide the left pane (inspector, plugins)")
            .clicked()
        {
            self.toggle_pane(false);
        }
        if ui
            .selectable_label(self.panes.command, "▁")
            .on_hover_text("Show or hide the command bar")
            .clicked()
        {
            self.panes.command = !self.panes.command;
        }
        if ui
            .selectable_label(right, "▐")
            .on_hover_text("Show or hide the right pane (loops, lyrics)")
            .clicked()
        {
            self.toggle_pane(true);
        }
    }

    /// Which side panes there's room for beside the song: both, or the one
    /// opened last, or neither.
    pub(super) fn sides(&self, width: f32) -> (bool, bool) {
        let super::Panes { left, right, .. } = self.panes;
        let (l, r) = (super::LEFT, self.browser.width);
        if width >= l + r + 560.0 {
            (left, right)
        } else if width >= l.max(r) + 480.0 {
            let right = right && (self.right_last || !left);
            (left && !right, right)
        } else {
            (false, false)
        }
    }

    /// The panes on screen now, beside the song or over it.
    pub(super) fn panes_seen(&self) -> (bool, bool) {
        let beside = self.sides(self.width);
        (
            beside.0 || self.pane_over == Some(false),
            beside.1 || self.pane_over == Some(true),
        )
    }

    /// Show or hide a side pane. In a window with no room beside the song
    /// it takes the song's place until it's closed.
    pub(super) fn toggle_pane(&mut self, right: bool) {
        let seen = self.panes_seen();
        let seen = if right { seen.1 } else { seen.0 };
        if self.width < super::LEFT.max(self.browser.width) + 480.0 {
            self.pane_over = (!seen).then_some(right);
            return;
        }
        if right {
            self.panes.right = !seen;
        } else {
            self.panes.left = !seen;
        }
        self.right_last = right != seen;
    }

    /// TEMPO: drag it, or click and type. One command when you let go.
    fn tempo_readout(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let mut bpm = self.tempo_draft.unwrap_or(self.view.tempo_bpm);
        let r = readout_box(ui, t, "TEMPO", |ui| {
            ui.visuals_mut().override_text_color = Some(t.accent);
            ui.spacing_mut().button_padding.y = 0.0;
            ui.spacing_mut().interact_size.y = 0.0;
            ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
            ui.add(
                egui::DragValue::new(&mut bpm)
                    .speed(0.25)
                    .range(20.0..=999.0)
                    .fixed_decimals(1),
            )
        })
        .on_hover_text("Drag to change the tempo, or click and type it")
        .explains("song.tempo");
        if r.changed() || r.dragged() {
            self.tempo_draft = Some(bpm);
        }
        if !r.dragged() && !r.has_focus() {
            if let Some(b) = self.tempo_draft.take() {
                let b = (b * 100.0).round() / 100.0;
                if b != self.view.tempo_bpm {
                    out.push(format!("song.tempo {b}"));
                }
            }
        }
    }

    /// KEY: a menu of every key.
    fn key_readout(&mut self, ui: &mut egui::Ui, t: &Theme, out: &mut Vec<String>) {
        let shown = if self.view.key.is_empty() {
            "—"
        } else {
            &self.view.key
        };
        readout_box(ui, t, "KEY", |ui| {
            ui.spacing_mut().button_padding = vec2(2.0, 0.0);
            ui.spacing_mut().interact_size.y = 0.0;
            // On one line however narrow the window: the box moves to the
            // next row instead.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.menu_button(RichText::new(shown).monospace().color(t.accent), |ui| {
                ui.set_width(190.0);
                if ui
                    .selectable_label(self.view.key.is_empty(), "No key")
                    .clicked()
                {
                    out.push("song.key none".into());
                    ui.close();
                }
                ui.columns(2, |cols| {
                    for (ui, minor) in cols.iter_mut().zip([false, true]) {
                        for tonic in 0..12u8 {
                            let k = bl_model::Key { tonic, minor }.to_string();
                            if ui.selectable_label(self.view.key == k, &k).clicked() {
                                out.push(format!("song.key {k}"));
                                ui.close();
                            }
                        }
                    }
                });
            })
            .response
        })
        .on_hover_text("The song's key: previews and dropped sounds follow it")
        .explains("song.key");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Start,
    Play,
    Stop,
    Record,
    Cycle,
    Follow,
}

/// A transport button: a painted shape, so it needs no symbol font. On is a
/// filled box behind it as well as a colour (BL-ENC-01); red is recording
/// and nothing else (BL-MON-02).
fn icon_button(ui: &mut egui::Ui, t: &Theme, icon: Icon, on: bool, name: &str) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let g = ui.painter();
    let lit = if icon == Icon::Record {
        t.clip
    } else {
        t.accent
    };
    // Following is a setting, lit like the other switches; playing and
    // recording are happening now, and stand out.
    let setting = matches!(icon, Icon::Follow | Icon::Cycle);
    let lit = if setting { t.accent_deep } else { lit };
    let ink = match (on, r.hovered()) {
        (true, _) if setting => t.text,
        (true, _) => crate::sight::ink_on(lit),
        (false, true) => t.text,
        (false, false) if icon == Icon::Record => t.clip,
        (false, false) => t.muted,
    };
    if on {
        g.rect_filled(rect, CornerRadius::same(4), lit);
    } else if r.hovered() {
        g.rect_filled(rect, CornerRadius::same(4), t.bg);
    }
    let c = rect.center();
    let tri = |x: f32, w: f32| {
        let points = vec![pos2(x, c.y - 6.0), pos2(x + w, c.y), pos2(x, c.y + 6.0)];
        egui::Shape::convex_polygon(points, ink, Stroke::NONE)
    };
    let bar = |x: f32| Rect::from_center_size(pos2(x, c.y), vec2(2.0, 12.0));
    match icon {
        Icon::Start => {
            g.rect_filled(bar(c.x - 6.0), CornerRadius::ZERO, ink);
            g.add(tri(c.x + 6.0, -10.0));
        }
        Icon::Play => {
            g.add(tri(c.x - 4.0, 10.0));
        }
        Icon::Stop => {
            let square = Rect::from_center_size(c, vec2(10.0, 10.0));
            g.rect_filled(square, CornerRadius::ZERO, ink);
        }
        Icon::Record if on => {
            g.circle_filled(c, 5.5, ink);
        }
        Icon::Record => {
            g.circle_stroke(c, 5.0, Stroke::new(2.0, ink));
        }
        Icon::Cycle => {
            // Along the top, and round again underneath.
            let (l, r) = (c.x - 6.0, c.x + 6.0);
            let line = Stroke::new(2.0, ink);
            let round = vec![
                pos2(l, c.y),
                pos2(l, c.y - 4.0),
                pos2(r, c.y - 4.0),
                pos2(r, c.y + 4.0),
                pos2(l + 3.0, c.y + 4.0),
            ];
            g.add(egui::Shape::line(round, line));
            let head = vec![
                pos2(l + 3.0, c.y),
                pos2(l - 1.0, c.y + 4.0),
                pos2(l + 3.0, c.y + 8.0),
            ];
            g.add(egui::Shape::convex_polygon(head, ink, Stroke::NONE));
        }
        Icon::Follow => {
            // The playhead, and the page moving on under it.
            g.rect_filled(bar(c.x - 5.0), CornerRadius::ZERO, ink);
            g.line_segment(
                [pos2(c.x - 2.0, c.y), pos2(c.x + 4.0, c.y)],
                Stroke::new(2.0, ink),
            );
            let head = vec![
                pos2(c.x + 3.0, c.y - 4.0),
                pos2(c.x + 8.0, c.y),
                pos2(c.x + 3.0, c.y + 4.0),
            ];
            g.add(egui::Shape::convex_polygon(head, ink, Stroke::NONE));
        }
    }
    if r.has_focus() {
        g.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(2.0, t.accent_bright),
            egui::StrokeKind::Outside,
        );
    }
    r
}

/// One of the song's numbers with its caption; `value` draws and answers for it.
pub(super) fn readout_box(
    ui: &mut egui::Ui,
    t: &Theme,
    caption: &str,
    value: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    egui::Frame::new()
        .fill(t.bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(vec2(8.0, 2.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // One that opens or drags looks like the others until the
                // pointer is on it.
                let still = &mut ui.visuals_mut().widgets.inactive;
                still.weak_bg_fill = Color32::TRANSPARENT;
                still.bg_fill = Color32::TRANSPARENT;
                still.bg_stroke = Stroke::NONE;
                ui.label(RichText::new(caption).size(t.size(0) - 1.0).color(t.muted));
                value(ui)
            })
            .inner
        })
        .inner
}

fn readout(ui: &mut egui::Ui, t: &Theme, caption: &str, value: &str, topic: &str) {
    readout_box(ui, t, caption, |ui| {
        let value = RichText::new(value).monospace().color(t.accent);
        ui.add(egui::Label::new(value).extend())
    })
    .explains(topic);
}
