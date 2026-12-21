//! The edit window: a ruler, then one row per track: header on the left,
//! clips on a zoomable timeline on the right. The rules (zones, grid, modes,
//! zoom, keys) come from `bl-edit`; this file only draws and turns gestures
//! into command lines, so every edit is logged and undoable like the CLI's.
//!
//! Monochrome by default (BL-MON-01): clips are grey, the track colour is a
//! chip and an edge, and the accent marks selection and what you're adjusting.

use crate::explain::Explains;
use crate::theme::Theme;
use bl_edit::keys::{Action, Chord, Keymap};
use bl_edit::zones::{self, ClipBox, Tool, Zone};
use bl_edit::{Division, EditMode, Grid, Timeline};
use bl_model::{Clip, ClipId, Fade, FadeShape, GainPoint, Meter};
use bl_web::{ClipView, NodeView, SongView};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind,
};

/// Width of the track headers, in points.
pub const HEADER: f32 = 232.0;
/// Height of the ruler.
pub const RULER: f32 = 22.0;
/// Track heights you can zoom between (Alt+scroll). Taller tracks will hold
/// automation lanes and, with MIDI, the piano roll in place (plan §2j).
pub const ROW_MIN: f32 = 32.0;
pub const ROW_MAX: f32 = 320.0;

/// Where a clip was drawn in the last frame, for hit-testing (and tests).
#[derive(Debug, Clone)]
pub struct ClipHit {
    pub clip: ClipView,
    pub track: String,
    pub track_path: String,
    pub rect: Rect,
    /// Clips that move with it: on a folded stack, every child clip in its
    /// range (§2p).
    pub group: Vec<String>,
}

#[derive(Debug, Clone)]
struct Drag {
    hit: ClipHit,
    zone: Zone,
    press: Pos2,
}

/// Heights a dragged track snaps to (as on a ruler), so tracks are easy to
/// line up again.
pub const SNAP_HEIGHTS: [f32; 8] = [32.0, 44.0, 56.0, 80.0, 120.0, 180.0, 240.0, 320.0];
/// How close (points) a dragged height must come to a snap height to land on it.
pub const SNAP_REACH: f32 = 6.0;
/// Most tracks with heights of their own that are kept.
pub const MAX_HEIGHTS: usize = 4096;

/// A dragged height, snapped when it comes near one of [`SNAP_HEIGHTS`].
pub fn snap_height(h: f32) -> f32 {
    if !h.is_finite() {
        return SNAP_HEIGHTS[2];
    }
    let h = h.clamp(ROW_MIN, ROW_MAX);
    SNAP_HEIGHTS
        .iter()
        .copied()
        .find(|s| (s - h).abs() <= SNAP_REACH)
        .unwrap_or(h)
}

/// The height that makes `count` tracks share `space` points (after the
/// tracks with heights of their own took `taken`), within the limits.
pub fn fit_height(space: f32, taken: f32, count: usize) -> f32 {
    if count == 0 || !space.is_finite() || !taken.is_finite() {
        return SNAP_HEIGHTS[2];
    }
    ((space - taken) / count as f32).clamp(ROW_MIN, ROW_MAX)
}

/// The rows to show, as indexes into `nodes` (given in tree order as
/// (id, depth)): everything under a folded stack is hidden; the stack's own
/// row stays (for a summing stack, that's its bus lane).
pub fn visible_rows(
    nodes: &[(&str, usize)],
    folded: &std::collections::HashSet<String>,
) -> Vec<usize> {
    let mut out = Vec::with_capacity(nodes.len());
    let mut hide_below: Option<usize> = None;
    for (i, &(id, depth)) in nodes.iter().enumerate() {
        if let Some(d) = hide_below {
            if depth > d {
                continue;
            }
            hide_below = None;
        }
        out.push(i);
        if folded.contains(id) {
            hide_below = Some(depth);
        }
    }
    out
}

/// The edit window's own state (not part of the song).
pub struct EditState {
    pub timeline: Timeline,
    pub tool: Tool,
    pub mode: EditMode,
    pub division: Division,
    pub keymap: Keymap,
    /// The height of every track without a height of its own.
    pub row_height: f32,
    /// Heights set by hand, by track id (kept between sessions).
    pub heights: std::collections::HashMap<String, f32>,
    /// Keep the rows filling the window as it resizes.
    pub keep_fitting: bool,
    /// Stacks folded away (by id), Logic-style; kept between sessions.
    pub folded: std::collections::HashSet<String>,
    /// How far the rows are scrolled down, in points.
    pub scroll_y: f32,
    /// The selected clip's id, and the selected track's id.
    pub selected_clip: Option<String>,
    pub selected_track: Option<String>,
    /// The edit cursor (song samples): where split and trim-to-cursor act.
    pub cursor: i64,
    pub cheat_sheet: bool,
    /// A short note for the user (an action that arrives in a later milestone).
    pub note: Option<String>,
    /// Clips as drawn last frame.
    pub hits: Vec<ClipHit>,
    /// Where each track shown was drawn (id, whole row), last frame.
    pub rows: Vec<(String, Rect)>,
    /// The area clips are drawn in, last frame.
    pub lanes: Rect,
    /// A note drag in an in-place piano roll.
    pub roll: crate::roll::RollState,
    drag: Option<Drag>,
    fitted: bool,
}

impl Default for EditState {
    fn default() -> Self {
        EditState {
            timeline: Timeline::default(),
            tool: Tool::Smart,
            mode: EditMode::Slip,
            division: Division::Quarter,
            keymap: Keymap::default(),
            row_height: 56.0,
            heights: Default::default(),
            keep_fitting: false,
            folded: Default::default(),
            scroll_y: 0.0,
            selected_clip: None,
            selected_track: None,
            cursor: 0,
            cheat_sheet: false,
            note: None,
            hits: Vec::new(),
            rows: Vec::new(),
            lanes: Rect::NOTHING,
            roll: Default::default(),
            drag: None,
            fitted: false,
        }
    }
}

/// Turn a view clip back into the model's clip, for its curves.
pub fn model(c: &ClipView) -> Clip {
    Clip {
        id: ClipId(c.id.clone()),
        asset: String::new(),
        start: c.start,
        length: c.length,
        offset: c.offset,
        gain_db: c.gain_db,
        fade_in: Fade {
            length: c.fade_in,
            shape: FadeShape::parse(c.fade_in_shape).unwrap_or_default(),
        },
        fade_out: Fade {
            length: c.fade_out,
            shape: FadeShape::parse(c.fade_out_shape).unwrap_or_default(),
        },
        gain_points: c
            .gain_points
            .iter()
            .map(|&(at, db)| GainPoint { at, db })
            .collect(),
        // Only the gain and fades are drawn from this; notes come with the
        // piano roll.
        notes: Vec::new(),
        muted: c.muted,
        colour: c.colour,
        layer: c.layer,
        stretch: bl_model::Stretch::new(c.speed, c.transpose),
    }
}

/// dB shown at the top and bottom of a clip for its gain line; 0 dB sits a
/// quarter of the way down, as most clip gain lines are cuts.
const LINE_TOP_DB: f64 = 12.0;
const LINE_BOTTOM_DB: f64 = -36.0;

fn db_to_y(db: f64, r: Rect) -> f32 {
    let t = ((LINE_TOP_DB - db.clamp(LINE_BOTTOM_DB, LINE_TOP_DB)) / (LINE_TOP_DB - LINE_BOTTOM_DB))
        as f32;
    r.top() + 2.0 + t * (r.height() - 4.0)
}

fn y_to_db(y: f32, r: Rect) -> f64 {
    if !y.is_finite() {
        return 0.0;
    }
    let t = ((y - r.top() - 2.0) / (r.height() - 4.0).max(1.0)).clamp(0.0, 1.0) as f64;
    LINE_TOP_DB - t * (LINE_TOP_DB - LINE_BOTTOM_DB)
}

fn grid(view: &SongView, division: Division) -> Grid {
    let meter = view
        .meter
        .split_once('/')
        .and_then(|(b, u)| {
            Some(Meter {
                beats: b.parse().ok()?,
                unit: u.parse().ok()?,
            })
        })
        .unwrap_or_default();
    Grid::new(division, view.tempo_bpm, meter, view.sample_rate)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The keys egui reports, by the names keymaps use.
pub fn key_name(k: egui::Key) -> &'static str {
    match k.name() {
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "Questionmark" => "Question",
        "Equals" => "Plus",
        other => other,
    }
}

impl EditState {
    /// A track's height: its own, or the shared one.
    pub fn height_of(&self, id: &str) -> f32 {
        self.heights.get(id).copied().unwrap_or(self.row_height)
    }

    /// Set a track's own height (snapped). Past the limit on kept heights,
    /// the new one still applies; the oldest aren't tracked, so just refuse.
    pub fn set_height(&mut self, id: &str, h: f32) {
        if self.heights.len() < MAX_HEIGHTS || self.heights.contains_key(id) {
            self.heights.insert(id.to_string(), snap_height(h));
        }
    }

    /// Share `space` between the tracks without heights of their own.
    pub fn fit_rows(&mut self, ids: &[&str], space: f32) {
        let own: Vec<f32> = ids
            .iter()
            .filter_map(|i| self.heights.get(*i).copied())
            .collect();
        self.row_height = fit_height(space, own.iter().sum(), ids.len() - own.len());
    }

    /// Where a sound let go at `x` starts: on the grid, unless `free`.
    pub fn drop_at(&self, view: &SongView, x: f32, free: bool) -> i64 {
        let at = sample_at(&self.timeline, self.lanes.left(), x).max(0);
        if free {
            return at;
        }
        grid(view, self.division).snap(at).max(0)
    }

    fn mode_flags(&self) -> String {
        format!(
            " --mode {} --grid {}",
            self.mode.as_str(),
            self.division.as_str()
        )
    }

    fn selected<'a>(&self, view: &'a SongView) -> Option<(&'a NodeView, &'a ClipView)> {
        let id = self.selected_clip.as_ref()?;
        view.nodes
            .iter()
            .find_map(|n| n.clips.iter().find(|c| &c.id == id).map(|c| (n, c)))
    }

    /// The song's end, for zoom to fit.
    fn song_end(view: &SongView) -> i64 {
        view.nodes
            .iter()
            .flat_map(|n| n.clips.iter().map(ClipView::end))
            .max()
            .unwrap_or(0)
    }

    /// Fit the song (or 30 seconds of an empty one) across `width`.
    pub fn fit(&mut self, view: &SongView, width: f32) {
        let end = Self::song_end(view).max(view.sample_rate as i64 * 30);
        self.timeline.fit(0, end, width as f64);
    }

    /// What a key press does. Returns command lines to run, and a note to show
    /// for keys whose action isn't in the web page.
    pub fn key(&mut self, chord: Chord, view: &SongView, out: &mut Vec<String>) -> Option<String> {
        let action = self.keymap.action(chord)?;
        self.act(action, view, out)
    }

    pub fn act(
        &mut self,
        action: Action,
        view: &SongView,
        out: &mut Vec<String>,
    ) -> Option<String> {
        let sel = self.selected(view).map(|(n, c)| (n.clone(), c.clone()));
        let need = "select a clip first";
        let rate = view.sample_rate.max(1) as i64;
        let width = self.lanes.width().max(100.0) as f64;
        match action {
            Action::PlayStop | Action::Record => {
                return Some(
                    "playback and recording run in the desktop app; this page edits the song"
                        .into(),
                )
            }
            Action::Undo => out.push("undo".into()),
            Action::Redo => out.push("redo".into()),
            Action::CycleTool => self.tool = self.tool.next(),
            Action::CycleMode => self.mode = self.mode.next(),
            Action::SetTool(t) => self.tool = t,
            Action::SetMode(m) => self.mode = m,
            Action::GridFiner => self.division = self.division.finer(),
            Action::GridCoarser => self.division = self.division.coarser(),
            Action::ZoomIn => self.timeline.zoom_at(width / 2.0, 1.5),
            Action::ZoomOut => self.timeline.zoom_at(width / 2.0, 1.0 / 1.5),
            Action::ZoomToFit => self.fit(view, width as f32),
            Action::ZoomToSelection => match &sel {
                Some((_, c)) => self.timeline.fit(c.start, c.end(), width),
                None => return Some(need.into()),
            },
            Action::CheatSheet => self.cheat_sheet = !self.cheat_sheet,
            Action::LowLatency => out.push("lowlatency".into()),
            Action::Settings => out.push("settings".into()),
            Action::ToggleSingleKey => {
                self.keymap.single_key = !self.keymap.single_key;
                return Some(format!(
                    "single-key mode {}",
                    if self.keymap.single_key { "on" } else { "off" }
                ));
            }
            Action::Solo | Action::Mute => {
                let Some(track) = self
                    .selected_track
                    .as_ref()
                    .and_then(|id| view.nodes.iter().find(|n| &n.id == id))
                else {
                    return Some("select a track first".into());
                };
                let (word, on) = if action == Action::Solo {
                    ("solo", track.solo)
                } else {
                    ("mute", track.mute)
                };
                out.push(format!(
                    "{word} {} {}",
                    quote(&track.path),
                    if on { "off" } else { "on" }
                ));
            }
            Action::Join => {
                return Some("joining clips comes with consolidate, later in M2".into())
            }
            _ => {
                let Some((_, c)) = sel else {
                    return Some(need.into());
                };
                let flags = self.mode_flags();
                let cursor = self.cursor;
                let line = match action {
                    Action::Split => format!("clip.split {} {cursor}{flags}", c.id),
                    Action::Duplicate => format!("clip.duplicate {}", c.id),
                    Action::Delete => {
                        self.selected_clip = None;
                        format!("clip.delete {}{flags}", c.id)
                    }
                    Action::MuteClip => format!("clip.mute {}", c.id),
                    Action::NudgeLeft => format!("clip.nudge {} left{flags}", c.id),
                    Action::NudgeRight => format!("clip.nudge {} right{flags}", c.id),
                    Action::DefaultFades => {
                        out.push(format!("clip.fade {} in {}", c.id, rate / 100));
                        format!("clip.fade {} out {}", c.id, rate / 100)
                    }
                    Action::FadeIn => {
                        format!("clip.fade {} in {}", c.id, (cursor - c.start).max(0))
                    }
                    Action::FadeOut => {
                        format!("clip.fade {} out {}", c.id, (c.end() - cursor).max(0))
                    }
                    Action::TrimStartToCursor => {
                        format!("clip.trim {} start {cursor}{flags}", c.id)
                    }
                    Action::TrimEndToCursor => format!("clip.trim {} end {cursor}{flags}", c.id),
                    _ => return None,
                };
                out.push(line);
            }
        }
        None
    }

    /// The toolbar above the edit window: tool, mode, grid, keymap.
    pub fn toolbar(&mut self, ui: &mut egui::Ui, t: &Theme, view: &SongView) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for tool in Tool::ALL {
                let name = tool.as_str();
                let r = ui
                    .selectable_label(self.tool == tool, capital(name))
                    .on_hover_text("T cycles tools")
                    .explains(match tool {
                        Tool::Smart => "edit.smart",
                        Tool::Trim => "edit.trim",
                        Tool::Select => "edit.select",
                        Tool::Gain => "edit.gain",
                        Tool::Pencil => "edit.pencil",
                    });
                if r.clicked() {
                    self.tool = tool;
                }
            }
            ui.add_space(t.gap(2));
            for mode in EditMode::ALL {
                if ui
                    .selectable_label(self.mode == mode, capital(mode.as_str()))
                    .on_hover_text("E cycles edit modes")
                    .explains(match mode {
                        EditMode::Slip => "edit.slip",
                        EditMode::Grid => "edit.grid",
                        EditMode::Shuffle => "edit.shuffle",
                        EditMode::Spot => "edit.spot",
                    })
                    .clicked()
                {
                    self.mode = mode;
                }
            }
            ui.add_space(t.gap(2));
            ui.label(egui::RichText::new("GRID").size(t.size(0)).color(t.muted));
            egui::ComboBox::from_id_salt("grid")
                .selected_text(self.division.as_str())
                .width(64.0)
                .show_ui(ui, |ui| {
                    for d in Division::ALL {
                        ui.selectable_value(&mut self.division, d, d.as_str());
                    }
                })
                .response
                .explains("edit.division");
            ui.add_space(t.gap(2));
            egui::ComboBox::from_id_salt("keymap")
                .selected_text(match self.keymap.preset {
                    bl_edit::Preset::Backline => "Keys: Backline",
                    bl_edit::Preset::EditorFirst => "Keys: Editor-first",
                    bl_edit::Preset::ArrangerFirst => "Keys: Arranger-first",
                })
                .show_ui(ui, |ui| {
                    for (p, name) in [
                        (bl_edit::Preset::Backline, "Backline"),
                        (bl_edit::Preset::EditorFirst, "Editor-first"),
                        (bl_edit::Preset::ArrangerFirst, "Arranger-first"),
                    ] {
                        ui.selectable_value(&mut self.keymap.preset, p, name);
                    }
                });
            if ui
                .selectable_label(self.keymap.single_key, "1-key")
                .on_hover_text("Single-key mode: letters run commands (Alt+K)")
                .explains("edit.singlekey")
                .clicked()
            {
                self.keymap.single_key = !self.keymap.single_key;
            }
            if ui
                .selectable_label(self.cheat_sheet, "?")
                .on_hover_text("Keys (?). Over a control, ? explains it")
                .clicked()
            {
                self.cheat_sheet = !self.cheat_sheet;
            }
            ui.add_space(t.gap(2));
            let g = grid(view, self.division);
            ui.label(
                egui::RichText::new(format!("cursor {}", g.bar_beat(self.cursor)))
                    .monospace()
                    .color(t.accent),
            );
        });
    }

    /// The cheat sheet window (?).
    pub fn cheat_sheet_window(&mut self, ctx: &egui::Context, t: &Theme) {
        if !self.cheat_sheet {
            return;
        }
        let mut open = true;
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        egui::Window::new("Keys")
            .open(&mut open)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label("Point at a control and press ? to see what it does.");
                ui.add_space(t.gap(0));
                egui::Grid::new("keys").striped(true).show(ui, |ui| {
                    for (key, what) in self.keymap.cheat_sheet(mac) {
                        ui.label(egui::RichText::new(key).monospace().color(t.accent));
                        ui.label(what);
                        ui.end_row();
                    }
                });
            });
        self.cheat_sheet = open;
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Wheel input over the edit window: Ctrl/Cmd+wheel (or a pinch) zooms time
/// around the pointer, Alt+wheel changes track height, Shift+wheel or a
/// sideways wheel scrolls time, and the wheel alone scrolls the tracks.
pub fn wheel(ui: &egui::Ui, st: &mut EditState, area: Rect, lanes_left: f32, content_height: f32) {
    let Some(p) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if !area.contains(p) {
        return;
    }
    let (zoom, scroll, alt, shift) = ui.input(|i| {
        (
            i.zoom_delta(),
            i.smooth_scroll_delta,
            i.modifiers.alt,
            i.modifiers.shift,
        )
    });
    if zoom != 1.0 {
        st.timeline
            .zoom_at((p.x - lanes_left).max(0.0) as f64, zoom as f64);
    }
    if alt && scroll.y != 0.0 {
        let factor = 1.0 + scroll.y * 0.004;
        match st.selected_track.clone() {
            // The selected track only; with none selected, every track.
            Some(id) => {
                let h = st.height_of(&id);
                st.heights.insert(id, (h * factor).clamp(ROW_MIN, ROW_MAX));
            }
            None => st.row_height = (st.row_height * factor).clamp(ROW_MIN, ROW_MAX),
        }
    } else if shift && scroll.y != 0.0 {
        st.timeline.scroll(-scroll.y as f64);
    } else {
        if scroll.x != 0.0 {
            st.timeline.scroll(-scroll.x as f64);
        }
        if scroll.y != 0.0 {
            st.scroll_y -= scroll.y;
        }
    }
    let max = (content_height - (area.height() - RULER)).max(0.0);
    st.scroll_y = st.scroll_y.clamp(0.0, max);
}

/// Draw the ruler and the lanes, and turn gestures into commands. Track
/// headers are drawn by the caller in the returned row rects.
pub fn lanes(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    rows: &[(usize, Rect)],
    area: Rect,
    out: &mut Vec<String>,
) {
    let id = ui.scope_id().with("lanes");
    let resp = ui.interact(area, id, Sense::click_and_drag());
    let painter = ui.painter_at(area);
    if !st.fitted && area.width() > 50.0 {
        st.fit(view, area.width());
        st.fitted = true;
    }
    st.lanes = area;

    let tl = st.timeline;
    let x_of = |s: i64| area.left() + tl.x_of(s as f64) as f32;

    // Grid: as fine as the chosen division while lines stay 10 px apart.
    let mut shown = grid(view, st.division);
    while shown.step() / tl.samples_per_px < 10.0 && shown.division != Division::Bar {
        shown = grid(view, shown.division.coarser());
    }
    let bars_every = ((10.0 * tl.samples_per_px / shown.bar()).ceil() as i64).max(1);
    let start = tl.sample_at(0.0);
    let end = tl.sample_at(area.width() as f64);
    let lines = shown.lines(start, end, 4_000);
    let label_bar = (60.0 * tl.samples_per_px / shown.bar()).ceil().max(1.0) as i64;
    let ruler = Rect::from_min_size(area.min, vec2(area.width(), RULER));
    painter.rect_filled(ruler, CornerRadius::ZERO, t.raise);
    for (at, is_bar) in lines {
        let x = area.left() + tl.x_of(at) as f32;
        let bar_no = (at / shown.bar()).round() as i64;
        if shown.division == Division::Bar && bar_no % bars_every != 0 {
            continue;
        }
        let colour = if is_bar {
            t.line
        } else {
            t.line.gamma_multiply(0.5)
        };
        painter.line_segment(
            [pos2(x, ruler.bottom()), pos2(x, area.bottom())],
            Stroke::new(1.0, colour),
        );
        if is_bar && bar_no % label_bar == 0 {
            painter.line_segment(
                [pos2(x, ruler.top() + 10.0), pos2(x, ruler.bottom())],
                Stroke::new(1.0, t.muted),
            );
            painter.text(
                pos2(x + 3.0, ruler.top() + 2.0),
                Align2::LEFT_TOP,
                format!("{}", bar_no + 1),
                FontId::monospace(t.size(0)),
                t.muted,
            );
        }
    }

    // Clips, below the ruler.
    let below_ruler = Rect::from_min_max(pos2(area.left(), area.top() + RULER), area.max);
    let painter = painter.with_clip_rect(below_ruler);
    let tps = bl_model::ticks_per_sample(view.tempo_bpm, view.sample_rate);
    let mut rolls = Vec::new();
    st.hits.clear();
    let hover = resp.hover_pos();
    let mut hover_zone: Option<(String, Zone)> = None;
    for &(i, row) in rows {
        let n = &view.nodes[i];
        let lane = Rect::from_x_y_ranges(area.x_range(), row.y_range());
        painter.line_segment(
            [lane.left_bottom(), lane.right_bottom()],
            Stroke::new(1.0, t.line),
        );
        if st.selected_track.as_deref() == Some(n.id.as_str()) {
            painter.rect_filled(lane, CornerRadius::ZERO, t.raise.gamma_multiply(0.5));
        }
        let track_colour = t.track_colour(i);
        // Bottom to top: where clips overlap the top one is drawn (and
        // clicked) over what it hides (§2p).
        let mut pile: Vec<&ClipView> = n.clips.iter().collect();
        pile.sort_by_key(|c| (c.layer, c.start));
        for c in pile {
            // Its own colour, else the track's.
            let colour = match usize::from(c.colour) {
                0 => track_colour,
                k => t.tracks.get(k - 1).copied().unwrap_or(track_colour),
            };
            let x0 = x_of(c.start);
            let x1 = x_of(c.end()).max(x0 + 1.0);
            if x1 < area.left()
                || x0 > area.right()
                || lane.bottom() < area.top()
                || lane.top() > area.bottom()
            {
                continue;
            }
            let r = Rect::from_min_max(pos2(x0, lane.top() + 2.0), pos2(x1, lane.bottom() - 2.0));
            let hit = ClipHit {
                clip: c.clone(),
                track: n.id.clone(),
                track_path: n.path.clone(),
                rect: r,
                group: Vec::new(),
            };
            let m = model(c);
            let selected = st.selected_clip.as_deref() == Some(c.id.as_str());
            draw_clip(&painter, t, &m, r, colour, selected, &tl, area.left());
            if n.kind == "instrument_track" && tps > 0.0 {
                // Notes: a piano roll in place on tall tracks, a sketch of
                // them on short ones. The header strip and the edges stay
                // the clip's own (move, trim).
                let body = Rect::from_min_max(
                    pos2(r.left() + ROLL_EDGE, r.top() + ROLL_HEADER),
                    pos2(r.right() - ROLL_EDGE, r.bottom()),
                );
                let ppt = (1.0 / (tps * tl.samples_per_px)) as f32;
                let pitches: Vec<u8> = c.notes.iter().map(|n| n.pitch).collect();
                let axes = bl_edit::roll::Axes::fit(
                    x_of(c.start - c.offset),
                    ppt,
                    body.top(),
                    body.height(),
                    &pitches,
                );
                let window = (
                    (c.offset as f64 * tps) as i64,
                    ((c.offset + c.length) as f64 * tps) as i64,
                );
                if row.height() >= ROLL_IN_PLACE && body.width() > 24.0 {
                    let shown = body.intersect(below_ruler);
                    if shown.height() > 8.0 {
                        rolls.push((c.clone(), n.id.clone(), shown, axes, window, colour));
                    }
                } else if body.height() > 4.0 {
                    let p = painter.with_clip_rect(r.intersect(below_ruler));
                    for note in c.notes.iter().take(4000) {
                        let x0 = axes.x(note.start).max(r.left());
                        let x1 = axes
                            .x(note.start.saturating_add(note.length))
                            .min(r.right());
                        if x1 < r.left() || x0 > r.right() {
                            continue;
                        }
                        let y = axes.y(note.pitch);
                        p.rect_filled(
                            Rect::from_min_max(
                                pos2(x0, y),
                                pos2(x1.max(x0 + 1.0), y + axes.row.max(1.0)),
                            ),
                            CornerRadius::ZERO,
                            t.text.gamma_multiply(0.8),
                        );
                    }
                }
            }
            if let Some(p) = hover {
                let gy = line_y_at(&m, r, &tl, area.left(), p.x);
                if let Some(z) = zones::hit(st.tool, cbox(r), Some(gy), p.x, p.y) {
                    hover_zone = Some((c.id.clone(), z));
                    if z == Zone::Gain {
                        draw_gain_line(&painter, &m, r, &tl, area.left(), t.accent, 2.0);
                    }
                }
            }
            st.hits.push(hit);
        }
        // Crossfades at the joins: the zone tinted, both curves across it,
        // the shape named on hover (§2p).
        for x in &n.crossfades {
            let (x0, x1) = (x_of(x.start), x_of(x.start.saturating_add(x.length)));
            if x1 < area.left() || x0 > area.right() || x1 - x0 < 1.0 {
                continue;
            }
            let zone =
                Rect::from_min_max(pos2(x0, lane.top() + 2.0), pos2(x1, lane.bottom() - 2.0));
            painter.rect_filled(zone, CornerRadius::ZERO, t.accent.gamma_multiply(0.12));
            let shape = FadeShape::parse(x.shape).unwrap_or_default();
            let steps = ((x1 - x0) / 3.0).clamp(4.0, 200.0) as usize;
            for fading_in in [false, true] {
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|k| {
                        let f = k as f64 / steps as f64;
                        let g = if fading_in {
                            shape.gain(f)
                        } else {
                            shape.gain(1.0 - f)
                        };
                        pos2(
                            x0 + (x1 - x0) * f as f32,
                            zone.bottom() - 2.0 - g as f32 * (zone.height() - 6.0),
                        )
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(1.5, t.line)));
            }
            if hover.is_some_and(|h| zone.contains(h)) {
                painter.text(
                    pos2(zone.center().x, zone.top() + 4.0),
                    Align2::CENTER_TOP,
                    format!("crossfade · {}", shape_name(shape)),
                    FontId::proportional(t.size(0)),
                    t.text,
                );
            }
        }
        if st.folded.contains(&n.id) {
            folded_lane(&painter, t, view, st, i, lane, &x_of, area);
        }
        if !n.on {
            // Off (or in a stack that's off): dimmed, still editable (§2m).
            painter.rect_filled(lane, CornerRadius::ZERO, t.bg.gamma_multiply(0.55));
        }
    }

    // In-place piano rolls, over the lanes: they take the pointer inside
    // their own rect.
    let grid_ticks = bl_edit::timing::grid_ticks(st.division);
    for (c, track, rect, axes, window, colour) in rolls {
        let roll = crate::roll::PianoRoll {
            clip: &c,
            clip_ref: quote(&c.id),
            axes,
            grid: grid_ticks,
            lock: view.scale_lock,
            ghosts: &[],
            colour,
            keyboard: false,
            window,
        };
        let r = roll.show(ui, t, rect, &mut st.roll, out);
        if r.clicked() || r.drag_started() || r.secondary_clicked() {
            st.selected_clip = Some(c.id.clone());
            st.selected_track = Some(track.clone());
        }
        if r.double_clicked() {
            out.push("roll on".into());
        }
    }

    // Pointer shape for the zone under it.
    let zone_now = st
        .drag
        .as_ref()
        .map(|d| d.zone)
        .or(hover_zone.as_ref().map(|h| h.1));
    if let Some(z) = zone_now {
        let topic = match z {
            Zone::FadeIn | Zone::FadeOut => "edit.fades",
            Zone::TrimStart | Zone::TrimEnd => "edit.trim",
            Zone::Gain => "edit.gain",
            Zone::Select => "edit.select",
            Zone::Loop | Zone::Move => "edit.smart",
        };
        crate::explain::here(ui.ctx(), topic);
        ui.ctx().set_cursor_icon(match z {
            Zone::FadeIn => CursorIcon::ResizeNeSw,
            Zone::FadeOut => CursorIcon::ResizeNwSe,
            Zone::TrimStart | Zone::TrimEnd => CursorIcon::ResizeHorizontal,
            Zone::Loop => CursorIcon::ResizeEast,
            Zone::Gain => CursorIcon::ResizeVertical,
            Zone::Select => CursorIcon::Text,
            Zone::Move => {
                if st.drag.is_some() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                }
            }
        });
    }

    // Gestures.
    let fine = ui.input(|i| i.modifiers.shift);
    if resp.drag_started() {
        let press = ui
            .input(|i| i.pointer.press_origin())
            .or(resp.interact_pointer_pos());
        if let Some(press) = press {
            st.drag = hit_at(st, press).map(|(hit, zone)| Drag { hit, zone, press });
            if st.drag.as_ref().is_some_and(|d| d.zone == Zone::Loop) {
                st.note = Some("looping clips arrives in M6 (plan §2m)".into());
            }
            if let Some(d) = &st.drag {
                st.selected_clip = Some(d.hit.clip.id.clone());
                st.selected_track = Some(d.hit.track.clone());
            }
        }
    }
    if let (Some(d), Some(p)) = (st.drag.clone(), resp.interact_pointer_pos().or(hover)) {
        let preview = gesture(st, view, rows, &d, p, fine);
        if let Some(g) = &preview {
            draw_preview(&painter, t, g, &d, &tl, area.left());
        }
        if resp.drag_stopped() {
            if let Some(g) = preview {
                if let Some(line) = g.command(st) {
                    out.push(line);
                }
            }
            st.drag = None;
        }
    } else if resp.drag_stopped() {
        st.drag = None;
    }
    if resp.double_clicked() {
        // A MIDI clip opens in the piano roll window.
        if let Some((hit, _)) = resp.interact_pointer_pos().and_then(|p| hit_at(st, p)) {
            if view
                .nodes
                .iter()
                .any(|n| n.id == hit.track && n.kind == "instrument_track")
            {
                out.push("roll on".into());
            }
        }
    }
    if resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            st.cursor = tl.sample_index_at((p.x - area.left()) as f64);
            match hit_at(st, p) {
                Some((hit, zone)) => {
                    st.selected_clip = Some(hit.clip.id.clone());
                    st.selected_track = Some(hit.track.clone());
                    if st.tool == Tool::Pencil || (zone == Zone::Gain && st.tool == Tool::Gain) {
                        out.push(add_point(&hit, p, &tl, area.left()));
                    }
                }
                None => {
                    st.selected_clip = None;
                    if let Some(&(i, _)) = rows.iter().find(|(_, r)| r.y_range().contains(p.y)) {
                        st.selected_track = Some(view.nodes[i].id.clone());
                    }
                }
            }
        }
    }
    // Right-click a clip: select it, then mute or colour it.
    if resp.secondary_clicked() {
        if let Some((hit, _)) = resp.interact_pointer_pos().and_then(|p| hit_at(st, p)) {
            st.selected_clip = Some(hit.clip.id.clone());
            st.selected_track = Some(hit.track.clone());
        }
    }
    let menu_clip = st
        .selected_clip
        .as_ref()
        .and_then(|id| {
            view.nodes
                .iter()
                .flat_map(|n| n.clips.iter().map(move |c| (n, c)))
                .find(|(_, c)| &c.id == id)
        })
        .map(|(n, c)| (c.id.clone(), c.muted, c.colour, n.kind == "audio_track"));
    if let Some((id, muted, colour, audio)) = menu_clip {
        resp.context_menu(|ui| {
            if audio
                && ui
                    .button("Normalize")
                    .on_hover_text("Clip gain so its loudest sample reaches -1 dBFS")
                    .explains("edit.normalize")
                    .clicked()
            {
                out.push(format!("clip.normalize {id}"));
                ui.close();
            }
            if ui
                .button(if muted { "Unmute clip" } else { "Mute clip" })
                .on_hover_text("Ctrl/Cmd+M")
                .clicked()
            {
                out.push(format!(
                    "clip.mute {id} {}",
                    if muted { "off" } else { "on" }
                ));
                ui.close();
            }
            ui.menu_button("Colour", |ui| {
                if ui.selectable_label(colour == 0, "Track's colour").clicked() {
                    out.push(format!("clip.colour {id} auto"));
                    ui.close();
                }
                for (k, name) in bl_model::CLIP_COLOURS.iter().enumerate() {
                    let swatch = t.tracks.get(k).copied().unwrap_or(t.muted);
                    let label = egui::RichText::new(format!("■ {name}")).color(swatch);
                    if ui
                        .selectable_label(usize::from(colour) == k + 1, label)
                        .clicked()
                    {
                        out.push(format!("clip.colour {id} {name}"));
                        ui.close();
                    }
                }
            });
        });
    }

    // The edit cursor.
    let cx = x_of(st.cursor);
    if area.x_range().contains(cx) {
        painter.line_segment(
            [pos2(cx, area.top()), pos2(cx, area.bottom())],
            Stroke::new(1.0, t.accent_bright),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(cx - 5.0, area.top()),
                pos2(cx + 5.0, area.top()),
                pos2(cx, area.top() + 7.0),
            ],
            t.accent_bright,
            Stroke::NONE,
        ));
    }
}

/// Tracks at least this tall show an editable piano roll in their MIDI clips.
pub const ROLL_IN_PLACE: f32 = 112.0;
/// The clip's own strip at the top of an in-place roll (move it from there).
const ROLL_HEADER: f32 = 14.0;
/// The clip's own edges beside an in-place roll (trim from there).
const ROLL_EDGE: f32 = 6.0;

fn cbox(r: Rect) -> ClipBox {
    ClipBox {
        x: r.left(),
        y: r.top(),
        w: r.width(),
        h: r.height(),
    }
}

fn hit_at(st: &EditState, p: Pos2) -> Option<(ClipHit, Zone)> {
    // Rows scroll under the ruler and the master row: only what you can see takes clicks.
    if !st.lanes.contains(p) {
        return None;
    }
    // Last drawn is on top.
    st.hits.iter().rev().find_map(|h| {
        let m = model(&h.clip);
        let gy = line_y_at(&m, h.rect, &st.timeline, st.lanes.left(), p.x);
        zones::hit(st.tool, cbox(h.rect), Some(gy), p.x, p.y).map(|z| (h.clone(), z))
    })
}

fn sample_at(tl: &Timeline, left: f32, x: f32) -> i64 {
    tl.sample_index_at((x - left) as f64)
}

fn line_y_at(c: &Clip, r: Rect, tl: &Timeline, left: f32, x: f32) -> f32 {
    let at = sample_at(tl, left, x) - c.start;
    db_to_y(c.gain_db + c.line_db_at(at), r)
}

fn draw_gain_line(
    painter: &egui::Painter,
    c: &Clip,
    r: Rect,
    tl: &Timeline,
    left: f32,
    colour: Color32,
    width: f32,
) {
    let x0 = r.left().max(painter.clip_rect().left());
    let x1 = r.right().min(painter.clip_rect().right());
    if x1 <= x0 {
        return;
    }
    let pts: Vec<Pos2> = (0..)
        .map(|i| x0 + i as f32 * 3.0)
        .take_while(|x| *x < x1 + 3.0)
        .map(|x| {
            let x = x.min(x1);
            pos2(x, line_y_at(c, r, tl, left, x))
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(width, colour)));
    for p in &c.gain_points {
        let x = left + tl.x_of((c.start + p.at) as f64) as f32;
        if (x0..=x1).contains(&x) {
            let y = db_to_y(c.gain_db + p.db, r);
            painter.rect_filled(
                Rect::from_center_size(pos2(x, y), vec2(6.0, 6.0)),
                CornerRadius::same(1),
                colour,
            );
        }
    }
}

/// The tracks inside stack `i` that hold clips: (row index, node), in order.
fn stack_tracks(view: &SongView, i: usize) -> Vec<(usize, &NodeView)> {
    let depth = view.nodes[i].depth;
    view.nodes[i + 1..]
        .iter()
        .take_while(|n| n.depth > depth)
        .enumerate()
        .map(|(k, n)| (i + 1 + k, n))
        .filter(|(_, n)| n.kind == "audio_track" || n.kind == "instrument_track")
        .collect()
}

/// A folded stack's lane: its tracks' clips in thin rows, one per track in
/// each one's colour (§2p). A clip can be selected, muted and coloured as
/// usual; dragging one moves every clip of the stack in its range.
#[allow(clippy::too_many_arguments)]
fn folded_lane(
    painter: &egui::Painter,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    i: usize,
    lane: Rect,
    x_of: &dyn Fn(i64) -> f32,
    area: Rect,
) {
    let tracks = stack_tracks(view, i);
    if tracks.is_empty() {
        return;
    }
    let inner = lane.shrink2(vec2(0.0, 3.0));
    // At most one point apart; very many tracks share rows.
    let rows = tracks
        .len()
        .min(((inner.height() / 3.0).floor() as usize).max(1));
    let h = inner.height() / rows as f32;
    for (k, &(ti, child)) in tracks.iter().enumerate() {
        let row = k * rows / tracks.len();
        let y0 = inner.top() + row as f32 * h;
        let track_colour = t.track_colour(ti);
        for c in &child.clips {
            let (x0, x1) = (x_of(c.start), x_of(c.end()).max(x_of(c.start) + 1.0));
            if x1 < area.left() || x0 > area.right() {
                continue;
            }
            let r = Rect::from_min_max(pos2(x0, y0 + 0.5), pos2(x1, y0 + h - 0.5));
            let colour = match usize::from(c.colour) {
                0 => track_colour,
                k => t.tracks.get(k - 1).copied().unwrap_or(track_colour),
            };
            let selected = st.selected_clip.as_deref() == Some(c.id.as_str());
            if c.muted {
                painter.rect_stroke(
                    r,
                    CornerRadius::same(1),
                    Stroke::new(1.0, colour),
                    StrokeKind::Inside,
                );
            } else {
                painter.rect_filled(r, CornerRadius::same(1), colour.gamma_multiply(0.75));
            }
            if selected {
                painter.rect_stroke(
                    r.expand(1.0),
                    CornerRadius::same(2),
                    Stroke::new(1.5, t.accent),
                    StrokeKind::Outside,
                );
            }
            let group = tracks
                .iter()
                .flat_map(|(_, n)| &n.clips)
                .filter(|o| o.id != c.id && o.start < c.end() && o.end() > c.start)
                .map(|o| o.id.clone())
                .collect();
            st.hits.push(ClipHit {
                clip: c.clone(),
                track: child.id.clone(),
                track_path: child.path.clone(),
                // The whole row's height, so thin rows are easy to grab.
                rect: Rect::from_x_y_ranges(r.x_range(), y0..=y0 + h.max(4.0)),
                group,
            });
        }
    }
}

/// A clip's body: lighter than the lane, with a soft tint of its colour.
pub(crate) fn clip_body(t: &Theme, colour: Color32) -> Color32 {
    let lift = |a: u8, b: u8, f: f32| (a as f32 + (b as f32 - a as f32) * f).round() as u8;
    let base = Color32::from_rgb(
        lift(t.raise.r(), t.text.r(), 0.07),
        lift(t.raise.g(), t.text.g(), 0.07),
        lift(t.raise.b(), t.text.b(), 0.07),
    );
    Color32::from_rgb(
        lift(base.r(), colour.r(), 0.24),
        lift(base.g(), colour.g(), 0.24),
        lift(base.b(), colour.b(), 0.24),
    )
}

/// A crossfade shape as the edit window names it (§2p).
fn shape_name(s: FadeShape) -> &'static str {
    match s {
        FadeShape::Convex => "equal power",
        FadeShape::Linear => "equal gain",
        FadeShape::SCurve => "S-curve",
        FadeShape::Concave => "slow start",
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_clip(
    painter: &egui::Painter,
    t: &Theme,
    c: &Clip,
    r: Rect,
    colour: Color32,
    selected: bool,
    tl: &Timeline,
    left: f32,
) {
    if c.muted {
        // Muted: hollow, outlined in the track's colour (§2m).
        painter.rect_stroke(
            r,
            CornerRadius::same(3),
            Stroke::new(1.5, colour),
            StrokeKind::Inside,
        );
        if selected {
            painter.rect_stroke(
                r.shrink(2.0),
                CornerRadius::same(2),
                Stroke::new(1.0, t.accent),
                StrokeKind::Inside,
            );
        }
    } else {
        // A body lighter than the lanes, tinted with the clip's colour, and
        // that colour full on the top edge (BL-MON-02 as amended Dec 21, 2026).
        painter.rect_filled(r, CornerRadius::same(3), clip_body(t, colour));
        painter.rect_filled(
            Rect::from_min_size(r.min, vec2(r.width(), 3.0)),
            CornerRadius::same(2),
            colour,
        );
        let edge = if selected {
            Stroke::new(1.5, t.accent)
        } else {
            Stroke::new(1.0, t.line)
        };
        painter.rect_stroke(r, CornerRadius::same(3), edge, StrokeKind::Inside);
    }
    // Fades: the region darkened, and the curve.
    let (fi, fo) = c.fade_lengths();
    let px = |s: i64| left + tl.x_of((c.start + s) as f64) as f32;
    for (len, out) in [(fi, false), (fo, true)] {
        if len <= 0 {
            continue;
        }
        let (a, b) = if out {
            (px(c.length - len), r.right())
        } else {
            (r.left(), px(len))
        };
        if b - a < 1.0 {
            continue;
        }
        painter.rect_filled(
            Rect::from_x_y_ranges(a..=b, r.y_range()),
            CornerRadius::ZERO,
            t.bg.gamma_multiply(0.45),
        );
        let shape = if out {
            c.fade_out.shape
        } else {
            c.fade_in.shape
        };
        let steps = ((b - a) / 3.0).clamp(4.0, 200.0) as usize;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let f = i as f64 / steps as f64;
                let g = if out {
                    shape.gain(1.0 - f)
                } else {
                    shape.gain(f)
                };
                pos2(
                    a + (b - a) * f as f32,
                    r.bottom() - 2.0 - g as f32 * (r.height() - 6.0),
                )
            })
            .collect();
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(1.5, t.text.gamma_multiply(0.8)),
        ));
    }
    // The gain line, quiet unless it's being adjusted.
    let shaped = c.gain_db != 0.0 || !c.gain_points.is_empty();
    draw_gain_line(
        painter,
        c,
        r,
        tl,
        left,
        if shaped {
            t.muted
        } else {
            t.muted.gamma_multiply(0.4)
        },
        1.0,
    );
    if c.gain_db != 0.0 && r.width() > 60.0 && r.height() > 30.0 {
        painter.text(
            pos2(r.right() - 4.0, r.bottom() - 3.0),
            Align2::RIGHT_BOTTOM,
            format!("{:+.1} dB", c.gain_db),
            FontId::monospace(10.0),
            t.muted,
        );
    }
}

/// A drag in progress: where it would land.
#[derive(Debug, Clone)]
enum Gesture {
    Move {
        start: i64,
        to: Option<(String, Rect)>,
    },
    Trim {
        start: bool,
        at: i64,
    },
    Fade {
        out: bool,
        len: i64,
    },
    Gain {
        db: f64,
    },
}

impl Gesture {
    fn command(&self, st: &EditState) -> Option<String> {
        let d = st.drag.as_ref()?;
        let c = &d.hit.clip;
        let flags = st.mode_flags();
        Some(match self {
            Gesture::Move { start, to } => {
                if *start == c.start && (to.is_none() || !d.hit.group.is_empty()) {
                    return None;
                }
                if !d.hit.group.is_empty() {
                    // A folded stack's clips in range move together.
                    return Some(format!(
                        "clip.move {},{} {start}{flags}",
                        c.id,
                        d.hit.group.join(",")
                    ));
                }
                match to {
                    Some((path, _)) => {
                        format!("clip.move {} {start} --to {}{flags}", c.id, quote(path))
                    }
                    None => format!("clip.move {} {start}{flags}", c.id),
                }
            }
            Gesture::Trim { start, at } => {
                if (*start && *at == c.start) || (!start && *at == c.end()) {
                    return None;
                }
                format!(
                    "clip.trim {} {} {at}{flags}",
                    c.id,
                    if *start { "start" } else { "end" }
                )
            }
            Gesture::Fade { out, len } => format!(
                "clip.fade {} {} {len}",
                c.id,
                if *out { "out" } else { "in" }
            ),
            Gesture::Gain { db } => {
                if (db - c.gain_db).abs() < 0.05 {
                    return None;
                }
                format!("clip.gain {} {:.1}", c.id, db)
            }
        })
    }
}

fn gesture(
    st: &EditState,
    view: &SongView,
    rows: &[(usize, Rect)],
    d: &Drag,
    p: Pos2,
    fine: bool,
) -> Option<Gesture> {
    let tl = &st.timeline;
    let c = &d.hit.clip;
    let dx = (p.x - d.press.x) as f64 * tl.samples_per_px * if fine { 0.1 } else { 1.0 };
    let ds = dx.round() as i64;
    let g = grid(view, st.division);
    let snap = |s: i64| {
        if st.mode == EditMode::Grid {
            g.snap(s)
        } else {
            s.max(0)
        }
    };
    Some(match d.zone {
        Zone::Move => {
            let row = rows.iter().find(|(_, r)| r.y_range().contains(p.y));
            let to = row.and_then(|&(i, r)| {
                let n = &view.nodes[i];
                (n.id != d.hit.track && !n.kind.ends_with("stack")).then(|| (n.path.clone(), r))
            });
            Gesture::Move {
                start: snap(c.start + ds),
                to,
            }
        }
        Zone::TrimStart => {
            let at = snap(c.start + ds).clamp(c.start - c.offset, c.end() - 1);
            Gesture::Trim { start: true, at }
        }
        Zone::TrimEnd => Gesture::Trim {
            start: false,
            at: snap(c.end() + ds).max(c.start + 1),
        },
        Zone::FadeIn => {
            let len = (sample_at(tl, st.lanes.left(), p.x) - c.start).clamp(0, c.length);
            Gesture::Fade { out: false, len }
        }
        Zone::FadeOut => {
            let len = (c.end() - sample_at(tl, st.lanes.left(), p.x)).clamp(0, c.length);
            Gesture::Fade { out: true, len }
        }
        Zone::Gain => {
            let dy = (p.y - d.press.y) as f64 * if fine { 0.02 } else { 0.1 };
            Gesture::Gain {
                db: (c.gain_db - dy).clamp(-48.0, 48.0),
            }
        }
        Zone::Select | Zone::Loop => return None,
    })
}

fn draw_preview(
    painter: &egui::Painter,
    t: &Theme,
    g: &Gesture,
    d: &Drag,
    tl: &Timeline,
    left: f32,
) {
    let c = &d.hit.clip;
    let r = d.hit.rect;
    let x_of = |s: i64| left + tl.x_of(s as f64) as f32;
    let ghost = |rect: Rect| {
        painter.rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.5, t.accent_bright),
            StrokeKind::Inside,
        );
        painter.rect_filled(
            rect,
            CornerRadius::same(3),
            t.accent_deep.gamma_multiply(0.35),
        );
    };
    match g {
        Gesture::Move { start, to } => {
            let y = to.as_ref().map_or(r.y_range(), |(_, row)| {
                ((row.top() + 2.0)..=(row.bottom() - 2.0)).into()
            });
            ghost(Rect::from_x_y_ranges(
                x_of(*start)..=x_of(start + c.length),
                y,
            ));
        }
        Gesture::Trim { start, at } => {
            let (a, b) = if *start {
                (*at, c.end())
            } else {
                (c.start, *at)
            };
            ghost(Rect::from_x_y_ranges(x_of(a)..=x_of(b), r.y_range()));
        }
        Gesture::Fade { out, len } => {
            let x = if *out {
                x_of(c.end() - len)
            } else {
                x_of(c.start + len)
            };
            painter.line_segment(
                [pos2(x, r.top()), pos2(x, r.bottom())],
                Stroke::new(1.5, t.accent_bright),
            );
        }
        Gesture::Gain { db } => {
            let y = db_to_y(*db, r);
            painter.line_segment(
                [pos2(r.left(), y), pos2(r.right(), y)],
                Stroke::new(2.0, t.accent_bright),
            );
            painter.text(
                pos2(r.left() + 4.0, y - 2.0),
                Align2::LEFT_BOTTOM,
                format!("{db:+.1} dB"),
                FontId::monospace(11.0),
                t.accent_bright,
            );
        }
    }
}

/// Pencil: a click adds a point to the gain line where you clicked.
fn add_point(hit: &ClipHit, p: Pos2, tl: &Timeline, left: f32) -> String {
    let c = model(&hit.clip);
    let at = (sample_at(tl, left, p.x) - c.start).clamp(0, c.length);
    let db = y_to_db(p.y, hit.rect) - c.gain_db;
    let mut pts: Vec<(i64, f64)> = c
        .gain_points
        .iter()
        .map(|g| (g.at, g.db))
        .filter(|(a, _)| *a != at)
        .collect();
    pts.push((at, (db * 10.0).round() / 10.0));
    pts.sort_by_key(|p| p.0);
    let words: Vec<String> = pts.iter().map(|(a, d)| format!("{a}={d}")).collect();
    format!("clip.line {} {}", c.id, words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_stacks_hide_only_their_own_tracks() {
        // Drums [Kick, Snare, Cymbals [Hat, OH]], Guitars [L], Vox
        let nodes = [
            ("drums", 0),
            ("kick", 1),
            ("snare", 1),
            ("cym", 1),
            ("hat", 2),
            ("oh", 2),
            ("gtr", 0),
            ("l", 1),
            ("vox", 0),
        ];
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect();
        assert_eq!(visible_rows(&nodes, &set(&[])).len(), 9);
        assert_eq!(
            visible_rows(&nodes, &set(&["cym"])),
            vec![0, 1, 2, 3, 6, 7, 8]
        );
        assert_eq!(visible_rows(&nodes, &set(&["drums"])), vec![0, 6, 7, 8]);
        assert_eq!(
            visible_rows(&nodes, &set(&["drums", "cym", "gtr"])),
            vec![0, 6, 8]
        );
        assert_eq!(
            visible_rows(&nodes, &set(&["vox", "gone"])).len(),
            9,
            "folding a track or a missing id hides nothing"
        );
        assert!(visible_rows(&[], &set(&["x"])).is_empty());
    }

    #[test]
    fn heights_snap_and_fit() {
        assert_eq!(snap_height(58.0), 56.0);
        assert_eq!(snap_height(66.0), 66.0);
        assert_eq!(snap_height(f32::NAN), 56.0);
        assert_eq!(snap_height(1e9), ROW_MAX);
        assert_eq!(snap_height(-5.0), ROW_MIN);
        assert_eq!(fit_height(600.0, 0.0, 10), 60.0);
        assert_eq!(fit_height(600.0, 400.0, 10), ROW_MIN);
        assert_eq!(fit_height(1e6, 0.0, 1), ROW_MAX);
        assert_eq!(fit_height(600.0, 0.0, 0), 56.0);
        assert_eq!(fit_height(f32::INFINITY, 0.0, 3), 56.0);
        let mut st = EditState::default();
        st.set_height("a", 118.0);
        assert_eq!(st.height_of("a"), 120.0);
        st.fit_rows(&["a", "b", "c"], 400.0);
        assert_eq!(
            st.row_height, 140.0,
            "hand-set heights stay; the rest share"
        );
        assert_eq!(st.height_of("a"), 120.0);
    }

    #[test]
    fn gain_line_mapping_round_trips() {
        let r = Rect::from_min_size(pos2(0.0, 100.0), vec2(300.0, 80.0));
        for db in [-36.0, -12.0, 0.0, 6.0, 12.0] {
            assert!((y_to_db(db_to_y(db, r), r) - db).abs() < 1e-3, "{db}");
        }
        assert!(db_to_y(0.0, r) < r.center().y, "0 dB sits in the top half");
        assert!(y_to_db(f32::NAN, r).is_finite());
    }

    #[test]
    fn key_names_match_the_keymaps() {
        assert_eq!(key_name(egui::Key::ArrowLeft), "Left");
        assert_eq!(key_name(egui::Key::A), "A");
        assert_eq!(key_name(egui::Key::Questionmark), "Question");
        assert_eq!(key_name(egui::Key::F1), "F1");
        assert_eq!(key_name(egui::Key::Space), "Space");
    }
}
