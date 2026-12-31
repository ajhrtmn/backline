//! The edit window: a ruler, then one row per track: header on the left,
//! clips on a zoomable timeline on the right. The rules (zones, grid, modes,
//! zoom, keys) come from `bl-edit`; this file only draws and turns gestures
//! into command lines, so every edit is logged and undoable like the CLI's.
//!
//! Monochrome by default (BL-MON-01): clips are grey, the track colour is a
//! chip and an edge, and the accent marks selection and what you're adjusting.

use crate::explain::Explains;
use crate::fades;
use crate::scissors::Cut;
use crate::theme::Theme;
use bl_commands::quote;
use bl_edit::keys::{Action, Chord, Keymap};
use bl_edit::zones::{self, ClipBox, Tool, Zone};
use bl_edit::{Division, EditMode, Grid, Timeline};
use bl_model::{Clip, ClipId, Fade, FadeShape, GainPoint};
use bl_web::{ClipView, CrossfadeView, NodeView, SongView};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind,
};

/// Width of the track headers, in points.
pub const HEADER: f32 = 232.0;
/// Height of the ruler's bars; the tempo and meter row goes on top of it.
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
    /// A MIDI clip: its fades have no handles (it has no sound of its own).
    pub midi: bool,
    /// A piano roll is open in it: only its top strip moves it.
    pub rolled: bool,
    /// Where another clip meets its start and its end: the fades there are
    /// a crossfade.
    pub joins: [Option<std::sync::Arc<CrossfadeView>>; 2],
    /// Where its wave is, when that's close enough to draw on.
    pub wave: Option<crate::waves::Strips>,
}

impl ClipHit {
    /// The join a fade's handle is at, if another clip is there.
    fn join(&self, zone: Zone) -> Option<&CrossfadeView> {
        match zone {
            Zone::FadeIn => self.joins[0].as_deref(),
            Zone::FadeOut => self.joins[1].as_deref(),
            _ => None,
        }
    }

    /// What it shows that the smart tool's zones follow.
    fn shown(&self, tl: &Timeline, gain_y: Option<f32>) -> zones::Shown {
        let px = |s: i64| (s as f64 / tl.samples_per_px) as f32;
        zones::Shown {
            gain_y,
            fades: (!self.midi).then(|| {
                // At a join a handle sits where the crossfade ends, on the
                // part of the clip you can see.
                let (c, [a, b]) = (&self.clip, &self.joins);
                let beside = zones::EDGE + zones::FADE_HANDLE / 2.0;
                let start = a.as_ref().map_or(px(c.fade_in), |x| {
                    px(x.start + x.length - c.start).max(px(x.at - c.start) + beside)
                });
                let end = b.as_ref().map_or(px(c.fade_out), |x| {
                    px(c.end() - x.start).max(px(c.end() - x.at) + beside)
                });
                (start, end)
            }),
            header: self.rolled.then_some(ROLL_HEADER),
            samples: self.wave.is_some(),
        }
    }
}

#[derive(Debug, Clone)]
struct Drag {
    hit: ClipHit,
    zone: Zone,
    press: Pos2,
    /// Alt/Option was held on an edge: stretch, don't trim.
    stretch: bool,
}

/// Whether pulling this edge now stretches the clip (Alt/Option held). Only
/// a recording can be; a MIDI clip's edges always trim.
fn stretches(ui: &egui::Ui, hit: &ClipHit, zone: Zone) -> bool {
    matches!(zone, Zone::TrimStart | Zone::TrimEnd) && ui.input(|i| i.modifiers.alt) && !hit.midi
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
    crate::heights::snapped(h.clamp(ROW_MIN, ROW_MAX), &SNAP_HEIGHTS)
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

/// A stretch of time across tracks: from the first to the last shown, with
/// everything between (a stack brings its tracks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRange {
    pub from: i64,
    pub to: i64,
    /// Node ids, in the order shown.
    pub first: String,
    pub last: String,
}

/// The edit window's own state (not part of the song).
pub struct EditState {
    pub timeline: Timeline,
    pub waves: crate::waves::Waves,
    pub tool: Tool,
    pub mode: EditMode,
    pub division: Division,
    pub keymap: Keymap,
    /// The height of every track without a height of its own, before the
    /// zoom (`tall`).
    pub row_height: f32,
    /// What tracks' headers have on them, and how big they are.
    pub heads: crate::app::Heads,
    /// Heights set by hand, by track id (kept between sessions), the same.
    pub heights: std::collections::HashMap<String, f32>,
    /// And those of take and automation lanes.
    pub lane_heights: crate::heights::LaneHeights,
    /// How far heights are zoomed: every track and lane together.
    pub tall: f32,
    /// The height the tracks have to show in, last frame.
    pub(crate) window_height: f32,
    /// Where the pointer rests over the tracks, if it does: what a key's
    /// zoom leaves where it is.
    pub(crate) pointer: Option<Pos2>,
    /// A track a key is moving, to scroll to when it has moved, and then in
    /// the next frame.
    pub(crate) show_track: Option<String>,
    pub(crate) reveal_now: Option<String>,
    /// Fit the tracks to the window in the next frame.
    pub(crate) fit_now: bool,
    /// Keep the rows filling the window as it resizes.
    pub keep_fitting: bool,
    /// Stacks folded away (by id), Logic-style; kept between sessions.
    pub folded: std::collections::HashSet<String>,
    /// Hidden tracks show too, for now.
    pub show_hidden: bool,
    /// How far the rows are scrolled down, in points.
    pub scroll_y: f32,
    /// The selected clip's id, and the selected track's id.
    pub selected_clip: Option<String>,
    pub selected_track: Option<String>,
    /// The time selection; a clip and a stretch of time are never both
    /// selected.
    pub range: Option<TimeRange>,
    /// Where a drag selecting time was pressed: a place, and a track's id.
    selecting: Option<(i64, String)>,
    /// The Pencil on a wave.
    pub clicks: crate::clicks::Clicks,
    /// The scissors went down on a clip and are still held.
    cutting: bool,
    /// The scissors cut every track (Alt/Option without a key).
    pub cut_all: bool,
    /// The engine's playhead, if there is an engine.
    playhead: Option<crate::transport::State>,
    /// What's being recorded now.
    pub taking: crate::taking::Taking,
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
    /// The tempo and meter row, and the ruler's height with it.
    pub section_row: crate::section_row::SectionRow,
    pub tempo_row: crate::tempo_row::TempoRow,
    pub ruler: f32,
    /// The cycle and punch range in the ruler.
    pub ranges: crate::ranges::Ranges,
    /// What Compare found, to draw over the tracks.
    pub compared: Option<crate::compared::Picture>,
    /// Take lanes: which are open, and what's chosen in them.
    pub take_lanes: crate::take_lanes::TakeLanes,
    /// Automation lanes: the same.
    pub auto: crate::auto_lanes::AutoLanes,
    /// Automation follows clips (plan §2v); kept between sessions.
    pub lanes_follow: bool,
    /// A note drag in an in-place piano roll.
    pub roll: crate::roll::RollState,
    drag: Option<Drag>,
    /// The fade or crossfade being pulled, to draw it where it is now.
    pulled: Option<Gesture>,
    /// The shapes of a fade, open to choose from.
    pub(crate) shape_menu: Option<crate::fades::ShapeMenu>,
    pub(crate) fitted: bool,
}

impl Default for EditState {
    fn default() -> Self {
        EditState {
            timeline: Timeline::default(),
            waves: Default::default(),
            tool: Tool::Smart,
            mode: EditMode::Slip,
            division: Division::Quarter,
            keymap: Keymap::default(),
            row_height: crate::heights::ROW,
            heads: Default::default(),
            heights: Default::default(),
            lane_heights: Default::default(),
            tall: 1.0,
            window_height: 0.0,
            pointer: None,
            fit_now: false,
            show_track: None,
            reveal_now: None,
            keep_fitting: false,
            folded: Default::default(),
            show_hidden: false,
            scroll_y: 0.0,
            section_row: Default::default(),
            tempo_row: Default::default(),
            ruler: RULER,
            ranges: Default::default(),
            selected_clip: None,
            selected_track: None,
            range: None,
            selecting: None,
            clicks: Default::default(),
            cutting: false,
            cut_all: false,
            playhead: None,
            taking: Default::default(),
            cursor: 0,
            cheat_sheet: false,
            note: None,
            hits: Vec::new(),
            rows: Vec::new(),
            lanes: Rect::NOTHING,
            compared: None,
            take_lanes: Default::default(),
            auto: Default::default(),
            lanes_follow: true,
            roll: Default::default(),
            drag: None,
            pulled: None,
            shape_menu: None,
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
            part: c.fade_parts[0],
        },
        fade_out: Fade {
            length: c.fade_out,
            shape: FadeShape::parse(c.fade_out_shape).unwrap_or_default(),
            part: c.fade_parts[1],
        },
        gain_points: c
            .gain_points
            .iter()
            .map(|&(at, db)| GainPoint { at, db })
            .collect(),
        // Only the gain and fades are drawn from this; notes come with the
        // piano roll.
        notes: Default::default(),
        muted: c.muted,
        colour: c.colour,
        layer: c.layer,
        stretch: bl_model::Stretch::new(c.speed, c.transpose),
        repeat: bl_model::Repeat {
            from: c.repeat_from,
            length: c.repeat_length,
        },
        place: c.place,
        shape: c.shape.clone(),
        recorded: c.recorded.clone(),
        own_time: c.own_time,
        from_take: None,
        patches: c.patches.clone(),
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

pub(crate) fn grid(view: &SongView, division: Division) -> Grid {
    Grid::new(division, view.tempo.clone())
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
    /// Before drawing: forget a time selection whose tracks are gone (the
    /// song was edited, or it's another song), and note the playhead.
    pub(crate) fn settle(&mut self, view: &SongView, playhead: Option<crate::transport::State>) {
        let there = |id: &str| view.strips().any(|n| n.id == id);
        if self
            .range
            .as_ref()
            .is_some_and(|r| !there(&r.first) || !there(&r.last))
        {
            self.range = None;
        }
        if self.selecting.as_ref().is_some_and(|s| !there(&s.1)) {
            self.selecting = None;
        }
        self.take_lanes.settle(view, self.range.as_ref());
        self.auto.settle(view);
        self.playhead = playhead;
        let rows = self.section_row.height(&view.sections) + self.tempo_row.height(&view.tempo);
        self.ruler = RULER + rows;
    }

    /// Where the song is: the playhead, or the cursor with no engine.
    pub(crate) fn here(&self) -> f64 {
        self.playhead.map_or(self.cursor, |s| s.position) as f64
    }

    /// The view was put somewhere on purpose: don't fit the song to it.
    pub(crate) fn keep_view(&mut self) {
        self.fitted = true;
    }

    /// There's an engine, and it isn't playing: a click may move the
    /// playhead.
    pub(crate) fn idle(&self) -> bool {
        self.playhead.is_some_and(|s| !(s.playing || s.recording))
    }

    /// A drag is under way.
    pub(crate) fn busy(&self) -> bool {
        self.drag.is_some()
            || self.selecting.is_some()
            || self.take_lanes.busy()
            || self.auto.busy()
            || self.section_row.busy()
            || self.tempo_row.busy()
    }

    /// Select from where the drag was pressed to `p`.
    fn select_to(&mut self, view: &SongView, rows: &[(usize, Rect)], p: Pos2, free: bool) {
        let Some((start, pressed)) = self.selecting.clone() else {
            return;
        };
        let snap = |at: i64| {
            if self.mode == EditMode::Grid && !free {
                grid(view, self.division).snap(at)
            } else {
                at
            }
        };
        let x = p.x.min(self.lanes.right()).max(self.lanes.left());
        let here = snap(sample_at(&self.timeline, self.lanes.left(), x));
        let start = snap(start);
        // The row under the pointer, or the nearest past either end.
        let near = |r: &Rect| (p.y - p.y.clamp(r.top(), r.bottom())).abs();
        let over = rows.iter().min_by(|a, b| near(&a.1).total_cmp(&near(&b.1)));
        let place = |id: &str| view.nodes.iter().position(|n| n.id == id);
        let (Some(&(over, _)), Some(pressed)) = (over, place(&pressed)) else {
            return;
        };
        self.range = (start != here).then(|| TimeRange {
            from: start.min(here),
            to: start.max(here),
            first: view.nodes[over.min(pressed)].id.clone(),
            last: view.nodes[over.max(pressed)].id.clone(),
        });
        self.selected_clip = None;
    }

    /// Where a sound let go at `x` starts: on the grid, unless `free`.
    pub fn drop_at(&self, view: &SongView, x: f32, free: bool) -> i64 {
        let at = sample_at(&self.timeline, self.lanes.left(), x).max(0);
        if free {
            return at;
        }
        grid(view, self.division).snap(at).max(0)
    }

    /// What the rows leave out.
    pub(crate) fn seen(&self) -> crate::order::Seen<'_> {
        crate::order::Seen {
            folded: &self.folded,
            hidden_too: self.show_hidden,
        }
    }

    /// The command that joins what's selected: the clips in the time
    /// selection, or else the selected clip with the next.
    fn to_join(&self, view: &SongView) -> Result<String, &'static str> {
        let Some(r) = &self.range else {
            let (_, c) = self.selected(view).ok_or("select a clip first")?;
            return Ok(format!("clip.join {}", c.id));
        };
        if r.first != r.last {
            return Err("clips join one track at a time: select along a single track");
        }
        let track = view.nodes.iter().find(|n| n.id == r.first);
        let inside = |c: &&ClipView| c.start < r.to && r.from < c.end();
        let clips = track.iter().flat_map(|n| &n.clips).filter(inside);
        let ids: Vec<&str> = clips.map(|c| c.id.as_str()).collect();
        match ids.len() {
            0 | 1 => Err("select along two clips or more"),
            _ => Ok(format!("clip.join {}", ids.join(","))),
        }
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

    /// Zoom time by a key, a menu item or the control in the corner: what's
    /// under the pointer stays there, or else the middle.
    pub(crate) fn zoom_time(&mut self, factor: f64) {
        let over = self.pointer.map(|p| p.x - self.lanes.left());
        let at = over.filter(|x| *x >= 0.0);
        let at = at.unwrap_or(self.lanes.width().max(100.0) / 2.0);
        self.timeline.zoom_at(f64::from(at), factor);
    }

    /// The same for height.
    pub(crate) fn zoom_height(&mut self, view: &SongView, factor: f32) {
        let top = self.lanes.top() + self.ruler;
        let over = self.pointer.map(|p| p.y - top).filter(|y| *y >= 0.0);
        let at = over.unwrap_or(self.window_height / 2.0);
        self.zoom_tall(view, factor, at);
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
            Action::PlayStop => out.push("transport.toggle".into()),
            Action::Record => out.push("transport.record".into()),
            Action::Cycle => {
                let line = crate::ranges::toggle(view, self.range.as_ref(), self.cursor);
                out.push(line);
            }
            Action::ReturnToStart => out.push("transport.start".into()),
            // A stretch of a take isn't on the track: nothing to cut there.
            Action::Split | Action::Delete | Action::Duplicate
                if self.take_lanes.selected.is_some() =>
            {
                return Some("that's a take: Use (U) puts it on the track".into());
            }
            Action::Copy | Action::Cut | Action::Paste | Action::Split | Action::Duplicate
                if self.auto.chosen.is_some() =>
            {
                return self
                    .auto
                    .key(action, view, self.range.as_ref(), self.cursor, out);
            }
            Action::Copy | Action::Cut | Action::Paste => {
                return Some("choose an automation lane, and drag along a stretch of it".into());
            }
            Action::Snapshot => out.push("auto.snapshot".into()),
            Action::Delete if self.auto.chosen.is_some() => {
                match self.auto.delete(view, self.range.as_ref()) {
                    Some(line) => out.push(line),
                    None => {
                        return Some("choose a point, or drag along a stretch of the lane".into())
                    }
                }
            }
            Action::AutoLanes => {
                let Some(id) = self.selected_track.as_deref() else {
                    return Some("select a track first".into());
                };
                let who = if id == bl_web::MASTER { "master" } else { id };
                out.push(format!("auto.lanes {}", quote(who)));
            }
            Action::TakeLanes | Action::UseTake | Action::ListenToTake => {
                return self.take_key(action, view, out);
            }
            Action::NextTake | Action::PreviousTake => {
                let down = action == Action::NextTake;
                let track = self.selected_track.as_deref();
                self.take_lanes.step(view, track, down, out);
                if self.take_lanes.selected.is_some() {
                    self.auto.unchoose();
                }
            }
            // The time selection first, while there is one.
            Action::Split if self.range.is_some() => out.push("range.split".into()),
            Action::Delete if self.range.is_some() => out.push("range.delete".into()),
            Action::Duplicate if self.range.is_some() => out.push("range.duplicate".into()),
            Action::Undo => out.push("undo".into()),
            Action::Redo => out.push("redo".into()),
            Action::CycleTool => self.tool = self.tool.next(),
            Action::CycleMode => self.mode = self.mode.next(),
            Action::SetTool(t) => self.tool = t,
            Action::SetMode(m) => self.mode = m,
            Action::GridFiner => self.division = self.division.finer(),
            Action::GridCoarser => self.division = self.division.coarser(),
            Action::ZoomIn => self.zoom_time(1.5),
            Action::ZoomOut => self.zoom_time(1.0 / 1.5),
            Action::ZoomToFit => self.fit(view, width as f32),
            // Both ways: the stretch across the window, its tracks down it.
            Action::ZoomToSelection => {
                let (from, to, first, last) = match (&self.range, &sel) {
                    (Some(r), _) => (r.from, r.to, r.first.clone(), r.last.clone()),
                    (None, Some((n, c))) => (c.start, c.end(), n.id.clone(), n.id.clone()),
                    (None, None) => return Some(need.into()),
                };
                self.timeline.fit(from, to, width);
                self.fit_tall(view, &first, &last);
            }
            Action::TallerTracks => self.zoom_height(view, crate::heights::STEP),
            Action::ShorterTracks => self.zoom_height(view, 1.0 / crate::heights::STEP),
            Action::FitTracks => self.fit_now = true,
            Action::StandardTracks => self.reset_heights(),
            // Whatever else is selected: clips have a key of their own.
            Action::DuplicateTrack => match self.selected_track.as_deref() {
                None => return Some("select a track first".into()),
                Some(id) if id == bl_web::MASTER => {
                    return Some("a song has one master: select a track first".into())
                }
                Some(id) => out.push(format!("track.duplicate {}", quote(id))),
            },
            Action::MoveTrackUp | Action::MoveTrackDown => {
                let down = action == Action::MoveTrackDown;
                match crate::order::step(view, self.seen(), self.selected_track.as_deref(), down) {
                    Ok(line) => {
                        out.push(line);
                        self.show_track = self.selected_track.clone();
                    }
                    Err(why) => return Some(why.into()),
                }
            }
            Action::CheatSheet => self.cheat_sheet = !self.cheat_sheet,
            Action::LowLatency => out.push("lowlatency".into()),
            Action::ListenAt(n) => out.push(format!("listening.button {}", n + 1)),
            Action::ListenBack => out.push("listening back".into()),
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
                    quote(&track.called),
                    if on { "off" } else { "on" }
                ));
            }
            // The time selection first, then the clip, then the track.
            Action::Bounce => match (&self.range, &sel, &self.selected_track) {
                (Some(_), ..) => out.push("range.bounce".into()),
                (None, Some((_, c)), _) => out.push(format!("clip.bounce {}", c.id)),
                (None, None, Some(id)) => out.push(format!("track.bounce {}", quote(id))),
                _ => return Some("select a clip, a stretch of a track, or a track first".into()),
            },
            Action::Join => match self.to_join(view) {
                Ok(line) => out.push(line),
                Err(why) => return Some(why.into()),
            },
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

    /// The keys that open, use and listen to takes.
    fn take_key(
        &mut self,
        action: Action,
        view: &SongView,
        out: &mut Vec<String>,
    ) -> Option<String> {
        let track = self.selected_track.as_ref();
        let track = view.nodes.iter().find(|n| Some(&n.id) == track);
        if action == Action::TakeLanes {
            return match track {
                None => Some("select a track first".into()),
                Some(n) if n.takes.is_empty() => Some(format!("{} has no takes yet", n.name)),
                Some(n) => {
                    out.push(format!("take.lanes {}", quote(&n.id)));
                    None
                }
            };
        }
        if let Some((n, k)) = self.take_lanes.chosen(view) {
            let take = &n.takes[k];
            if action == Action::UseTake {
                crate::take_lanes::use_take(n, take, self.range.as_ref(), out);
            } else {
                let heard = n.listening.as_ref() == Some(&take.id);
                out.push(crate::take_lanes::listen(n, (!heard).then_some(&take.id)));
            }
            return None;
        }
        if let Some(n) = track.filter(|n| action == Action::ListenToTake && n.listening.is_some()) {
            out.push(crate::take_lanes::listen(n, None));
            return None;
        }
        Some("choose a take first: open a track's takes and drag along one".into())
    }

    /// The toolbar above the edit window: tool, mode, grid, keys. On one
    /// line at any width (UX fix 14): tools, then modes, become menus when
    /// there isn't room to lay them out.
    pub fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        view: &SongView,
        out: &mut Vec<String>,
    ) {
        const FOLLOW: &str = "Lanes follow clips";
        const GRID: f32 = 56.0;
        const KEYS: &str = "Keys ▾";
        // As wide as they're drawn; the grid, the switch and the keys always
        // show.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let apart = 2.0;
        let pad = 2.0 * ui.spacing().button_padding.x + apart;
        let button = |word: String| {
            let word = ui.painter().layout_no_wrap(word, font.clone(), t.text);
            word.size().x + pad
        };
        let tools = Tool::ALL.iter().map(|x| match x {
            Tool::Scissors => crate::scissors::ICON + pad,
            _ => button(capital(x.as_str())),
        });
        let tools = tools.sum();
        let modes = EditMode::ALL.iter().map(|x| button(capital(x.as_str())));
        let modes = modes.sum();
        let has_lanes = view.nodes.iter().any(|n| !n.lanes.is_empty());
        let draws = self.tool == Tool::Pencil && !self.auto.open.is_empty();
        let word = button("GRID".into());
        let grid = word + GRID + apart;
        let mut rest = ui.available_width() - grid - t.gap(1) - button(KEYS.into());
        if has_lanes {
            rest -= button(FOLLOW.into()) + t.gap(1);
        }
        if draws {
            rest -= button(crate::auto_lanes::draws(&self.auto));
        }
        let on_wave = self.tool == Tool::Pencil && self.hits.iter().any(|h| !h.midi);
        let scissors = self.tool == Tool::Scissors;
        if scissors {
            rest -= button(crate::scissors::ALL.into());
        }
        // In words where there's room for them; else one menu has it all.
        let says_wave = tools + modes + 2.0 * t.gap(2) + button(self.clicks.word(true)) <= rest;
        let own_menu = on_wave && (says_wave || !draws);
        if own_menu {
            rest -= button(self.clicks.word(says_wave));
        }
        const MENU: f32 = 84.0;
        // The grid's word is the first to go.
        let all = tools + modes + 2.0 * t.gap(2);
        let says_grid = all <= rest;
        let rest = if says_grid { rest } else { rest + word };
        let wide = crate::fold::fitting(&[tools, modes], &[2, 1], t.gap(2), MENU, rest);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = apart;
            if wide[0] {
                self.tools(ui);
            } else {
                let now = format!("{} ▾", capital(self.tool.as_str()));
                ui.menu_button(now, |ui| self.tools(ui));
            }
            if draws {
                let wave = (on_wave && !own_menu).then_some(&mut self.clicks);
                crate::auto_lanes::pencil_menu(ui, t, &mut self.auto, wave);
            }
            if own_menu {
                self.clicks.menu(ui, says_wave);
            }
            if scissors {
                ui.toggle_value(&mut self.cut_all, crate::scissors::ALL)
                    .on_hover_text("Cut every track at once (or hold Alt/Option)")
                    .explains("edit.scissors");
            }
            ui.add_space(t.gap(2));
            if wide[1] {
                self.modes(ui);
            } else {
                let now = format!("{} ▾", capital(self.mode.as_str()));
                ui.menu_button(now, |ui| self.modes(ui));
            }
            ui.add_space(t.gap(2));
            if says_grid {
                ui.label(egui::RichText::new("GRID").size(t.size(0)).color(t.muted));
            }
            egui::ComboBox::from_id_salt("grid")
                .selected_text(self.division.as_str())
                .width(GRID)
                .show_ui(ui, |ui| {
                    for d in Division::ALL {
                        ui.selectable_value(&mut self.division, d, d.as_str());
                    }
                })
                .response
                .explains("edit.division");
            if has_lanes {
                ui.add_space(t.gap(1));
                let r = ui.selectable_label(self.lanes_follow, FOLLOW);
                if r.explains("automation.follow").clicked() {
                    out.push("auto.follow".into());
                }
            }
            ui.add_space(t.gap(1));
            ui.menu_button(KEYS, |ui| self.keys_menu(ui))
                .response
                .on_hover_text("Which keys do what (? shows them)");
        });
    }

    fn tools(&mut self, ui: &mut egui::Ui) {
        for tool in Tool::ALL {
            let on = self.tool == tool;
            let r = match tool {
                Tool::Scissors => crate::scissors::button(ui, on)
                    .on_hover_text("Scissors: cut where you click (T cycles tools)"),
                _ => ui
                    .selectable_label(on, capital(tool.as_str()))
                    .on_hover_text("T cycles tools"),
            };
            let r = r.explains(match tool {
                Tool::Smart => "edit.smart",
                Tool::Trim => "edit.trim",
                Tool::Select => "edit.select",
                Tool::Gain => "edit.gain",
                Tool::Pencil => "edit.pencil",
                Tool::Scissors => "edit.scissors",
            });
            if r.clicked() {
                self.tool = tool;
            }
        }
    }

    fn modes(&mut self, ui: &mut egui::Ui) {
        for mode in EditMode::ALL {
            let r = ui
                .selectable_label(self.mode == mode, capital(mode.as_str()))
                .on_hover_text("E cycles edit modes")
                .explains(match mode {
                    EditMode::Slip => "edit.slip",
                    EditMode::Grid => "edit.grid",
                    EditMode::Shuffle => "edit.shuffle",
                    EditMode::Spot => "edit.spot",
                });
            if r.clicked() {
                self.mode = mode;
            }
        }
    }

    fn keys_menu(&mut self, ui: &mut egui::Ui) {
        for (p, name) in [
            (bl_edit::Preset::Backline, "Backline's keys"),
            (bl_edit::Preset::EditorFirst, "Editor-first keys"),
            (bl_edit::Preset::ArrangerFirst, "Arranger-first keys"),
        ] {
            ui.selectable_value(&mut self.keymap.preset, p, name);
        }
        ui.separator();
        ui.checkbox(&mut self.keymap.single_key, "Letters run commands (Alt+K)")
            .explains("edit.singlekey");
        ui.checkbox(&mut self.cheat_sheet, "Show the keys (?)");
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
pub fn wheel(ui: &egui::Ui, view: &SongView, st: &mut EditState, area: Rect, lanes_left: f32) {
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
    if !(scroll.x.is_finite() && scroll.y.is_finite()) {
        return;
    }
    if alt && scroll.y != 0.0 {
        let factor = (scroll.y * 0.004).clamp(-2.0, 2.0).exp();
        match st.selected_track.clone() {
            // The selected track only; with none selected, every track.
            Some(id) => st.drag_height(&id, st.height_of(&id) * factor),
            None => st.zoom_tall(view, factor, p.y - area.top() - st.ruler),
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
    let start = tl.sample_at(0.0);
    let end = tl.sample_at(area.width() as f64);
    while shown.tightest(start, end) / tl.samples_per_px < 10.0 && shown.division != Division::Bar {
        shown = grid(view, shown.division.coarser());
    }
    let bar = grid(view, Division::Bar).tightest(start, end);
    let bars_every = ((10.0 * tl.samples_per_px / bar).ceil() as i64).max(1);
    let lines = shown.lines(start, end, 4_000);
    // The sections on top, the tempo and meter, then the bars.
    let whole = Rect::from_min_size(area.min, vec2(area.width(), st.ruler));
    let (over, ruler) = whole.split_top_bottom_at_y(area.top() + st.ruler - RULER);
    let sections = st.section_row.height(&view.sections);
    let (section_row, tempo_row) = over.split_top_bottom_at_y(area.top() + sections);
    painter.rect_filled(ruler, CornerRadius::ZERO, t.raise);
    st.ranges.show(ui, t, view, &tl, ruler, resp.hover_pos());
    for line in lines {
        let x = area.left() + tl.x_of(line.at) as f32;
        let (is_bar, bar_no) = (line.bar.is_some(), line.bar.unwrap_or(1) - 1);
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
    }
    for l in bl_edit::ruler::labels(shown.map(), start, end, tl.samples_per_px) {
        let x = area.left() + tl.x_of(l.at) as f32;
        // A bar's mark is longer than a beat's or a time's.
        let top = ruler.top() + if l.bar { 10.0 } else { 16.0 };
        painter.line_segment(
            [pos2(x, top), pos2(x, ruler.bottom())],
            Stroke::new(1.0, t.muted),
        );
        painter.text(
            pos2(x + 3.0, ruler.top() + 2.0),
            Align2::LEFT_TOP,
            l.says,
            FontId::monospace(t.size(0)),
            t.muted,
        );
    }

    if tempo_row.height() > 0.0 {
        let g = grid(view, st.division);
        st.tempo_row.show(ui, t, &g, &tl, tempo_row, out);
    }

    if sections > 0.0 {
        st.section_row
            .show(ui, t, view, &tl, (section_row, area), out);
    }

    let on_top = painter.clone();
    // Clips, below the ruler.
    let below_ruler = Rect::from_min_max(pos2(area.left(), area.top() + st.ruler), area.max);
    let painter = painter.with_clip_rect(below_ruler);
    let mut rolls = Vec::new();
    st.hits.clear();
    st.waves.begin();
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
            let mut hit = ClipHit {
                clip: c.clone(),
                track: n.id.clone(),
                track_path: n.called.clone(),
                rect: r,
                group: Vec::new(),
                midi: n.kind == "instrument_track",
                rolled: n.kind == "instrument_track"
                    && row.height() >= ROLL_IN_PLACE
                    && r.width() > ROLL_EDGE + zones::EDGE + 24.0,
                joins: c.joins.clone(),
                wave: None,
            };
            let mut m = model(c);
            if let Some(Gesture::Fade { out, len }) = pulled_on(st, &c.id) {
                let fade = if *out {
                    &mut m.fade_out
                } else {
                    &mut m.fade_in
                };
                *fade = Fade::new(*len, fade.shape);
            }
            let selected = st.selected_clip.as_deref() == Some(c.id.as_str());
            draw_clip_body(&painter, t, &m, r, colour, selected);
            let spot = crate::waves::Spot {
                r,
                shown: below_ruler,
                tl: &tl,
                left: area.left(),
                colour: if m.muted {
                    colour.gamma_multiply(0.35)
                } else {
                    colour
                },
                flaws: view.flaws.get(&c.asset),
                warning: t.clip,
            };
            hit.wave = st.waves.draw(&painter, &m, &c.asset, &view.tempo, &spot);
            let crossed = hit
                .joins
                .each_ref()
                .map(|x| x.as_ref().is_some_and(|x| x.length > 0));
            draw_clip_lines(&painter, t, &m, r, &tl, area.left(), crossed);
            draw_notches(&painter, t, &m, r, &tl, area.left(), &view.tempo);
            if n.kind == "instrument_track" {
                // Notes: a piano roll in place on tall tracks, a sketch of
                // them on short ones. The header strip and the edges stay
                // the clip's own (move, trim).
                // A looped clip's notes are edited in its first pass; the
                // repeats show them again.
                let clock = m.note_clock(&view.tempo);
                let pass = clock.first_pass();
                let first = x_of(clock.frame(pass.1).round() as i64);
                let body = Rect::from_min_max(
                    pos2(r.left() + ROLL_EDGE, r.top() + ROLL_HEADER),
                    pos2((r.right() - zones::EDGE).min(first), r.bottom()),
                );
                let zero = tl.sample_at(-f64::from(area.left()));
                let quarter = bl_model::TICKS_PER_QUARTER as f64;
                let ppt = (clock.frame(quarter) - clock.frame(0.0)) / quarter / tl.samples_per_px;
                let pitches: Vec<u8> = c.notes.iter().map(|n| n.pitch).collect();
                let mut axes = bl_edit::roll::Axes::fit(
                    ((clock.frame(0.0) - zero) / tl.samples_per_px) as f32,
                    ppt as f32,
                    body.top(),
                    body.height(),
                    &pitches,
                );
                if clock.bends() {
                    axes.bent = Some(bl_edit::roll::Bent {
                        clock: clock.clone(),
                        zero,
                        samples_per_px: tl.samples_per_px,
                    });
                }
                let window = (pass.0 as i64, pass.1 as i64);
                let rolled = hit.rolled && body.width() > 24.0;
                if rolled {
                    let shown = body.intersect(below_ruler);
                    if shown.height() > 8.0 {
                        rolls.push((c.clone(), n.id.clone(), shown, axes.clone(), window, colour));
                    }
                }
                if body.height() > 4.0 && !(rolled && !m.is_looped()) {
                    // All of it, or the repeats beside an open roll.
                    let from = if rolled { first } else { r.left() };
                    let shown = r
                        .intersect(below_ruler)
                        .intersect(Rect::everything_right_of(from));
                    let p = painter.with_clip_rect(shown);
                    let sample = |x: f32| tl.sample_at(f64::from(x - area.left()));
                    let heard = (
                        sample(shown.left()) as i64,
                        sample(shown.right()) as i64 + 1,
                    );
                    sketch_notes(&p, t, c, &clock, &axes, heard);
                }
            }
            if c.own_time.is_some() {
                crate::tempo_row::own_time_mark(
                    &painter.with_clip_rect(r.intersect(below_ruler)),
                    t,
                    r,
                );
            }
            if let Some(p) = hover {
                let gy = line_y_at(&m, r, &tl, area.left(), p.x);
                if let Some(z) = zones::hit(st.tool, cbox(r), hit.shown(&tl, Some(gy)), p.x, p.y) {
                    hover_zone = Some((c.id.clone(), z));
                    if z == Zone::Gain {
                        draw_gain_line(&painter, &m, r, &tl, area.left(), t.accent, 2.0);
                    }
                }
            }
            st.hits.push(hit);
        }
        // Crossfades at the joins: both curves, named on hover (§2p).
        for x in &n.crossfades {
            let pulled = [(&x.in_clip, false), (&x.out_clip, true)].into_iter();
            let mut pulled = pulled.filter_map(|(c, end)| match pulled_on(st, c)? {
                Gesture::Crossfade { out, from, len } if *out == end => Some((*from, *len)),
                _ => None,
            });
            let (from, length) = pulled.next_back().unwrap_or((x.start, x.length));
            let r = lane.shrink2(vec2(0.0, 2.0));
            let r = fades::cross_rect(from, length, &tl, area.left(), r);
            let shape = FadeShape::parse(x.shape).unwrap_or_default();
            fades::draw_cross(&painter, t, shape, r, t.text.gamma_multiply(0.85));
            if st.drag.is_none() && r.width() > 6.0 && hover.is_some_and(|h| r.contains(h)) {
                let long = fades::long(length, view.sample_rate);
                let text = format!("Crossfade {long} · {}", fades::name(shape, true));
                fades::say_by(ui.ctx(), t, area, lane, r.center().x, text);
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
            st.range = None;
            st.selected_clip = Some(c.id.clone());
            st.selected_track = Some(track.clone());
        }
        if r.double_clicked() {
            out.push("roll on".into());
        }
    }

    // The handles of the clip under the pointer, the one it would take lit.
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|p| hover.is_some() || rolls_under(st, *p));
    if st.tool == Tool::Smart && st.drag.is_none() {
        if let Some((hit, zone)) = pointer.and_then(|p| hit_at(st, p)) {
            let stretch = stretches(ui, &hit, zone);
            draw_handles(&painter, t, &hit, &tl, zone, stretch, view.sample_rate);
        }
    }

    // Pointer shape for the zone under it.
    let zone_now = st
        .drag
        .as_ref()
        .map(|d| d.zone)
        .or(hover_zone.as_ref().map(|h| h.1));
    if let Some(z) = zone_now {
        let stretch = match (&st.drag, &hover_zone) {
            (Some(d), _) => d.stretch,
            (None, Some(_)) => pointer
                .and_then(|p| hit_at(st, p))
                .is_some_and(|(hit, z)| stretches(ui, &hit, z)),
            _ => false,
        };
        let over = pointer.and_then(|p| hit_at(st, p)).map(|x| x.0);
        let on = st.drag.as_ref().map(|d| &d.hit).or(over.as_ref());
        let at_join = on.is_some_and(|h| h.join(z).is_some());
        let topic = match z {
            _ if stretch => "edit.stretch",
            Zone::FadeIn | Zone::FadeOut if at_join => "edit.crossfade",
            Zone::FadeIn | Zone::FadeOut => "edit.fades",
            Zone::TrimStart | Zone::TrimEnd => "edit.trim",
            Zone::Gain => "edit.gain",
            Zone::Select => "edit.select",
            Zone::Loop => "edit.loop",
            Zone::Move => "edit.smart",
            Zone::Cut => "edit.scissors",
            Zone::Wave => "edit.pencil",
        };
        crate::explain::here(ui.ctx(), topic);
        ui.ctx().set_cursor_icon(match z {
            Zone::FadeIn | Zone::FadeOut if at_join => CursorIcon::ResizeHorizontal,
            Zone::FadeIn => CursorIcon::ResizeNeSw,
            Zone::FadeOut => CursorIcon::ResizeNwSe,
            Zone::TrimStart | Zone::TrimEnd => CursorIcon::ResizeHorizontal,
            Zone::Loop => CursorIcon::Copy,
            Zone::Gain => CursorIcon::ResizeVertical,
            Zone::Select => CursorIcon::Text,
            Zone::Cut | Zone::Wave => CursorIcon::Crosshair,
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
    let mut resp = resp;
    let mut cuts = false;
    if st.tool == Tool::Scissors {
        // An open piano roll would take the click, for a note.
        for h in st.hits.iter().filter(|h| h.rolled) {
            let id = id.with(("cut", &h.clip.id));
            let r = h.rect.intersect(below_ruler);
            resp = resp.union(ui.interact(r, id, Sense::click_and_drag()));
        }
        cuts = cut(ui, t, &painter, view, st, rows, &resp, pointer, out);
    }
    if st.tool == Tool::Pencil {
        let mut clicks = std::mem::take(&mut st.clicks);
        let under = |p: Pos2| {
            let hit = hit_at(st, p)?.0;
            let strip = hit.wave.as_ref()?.at(p.y);
            Some((hit, strip))
        };
        let to = (&tl, area.left());
        let (has, on) = clicks.stroke(ui, t, &painter, to, &resp, &under, out);
        st.clicks = clicks;
        if let Some(hit) = on {
            st.selected_clip = Some(hit.clip.id.clone());
            st.selected_track = Some(hit.track.clone());
        }
        cuts |= has;
    }
    if cuts {
        // The scissors have it, or the Pencil on a wave.
    } else if resp.drag_started() {
        let press = ui
            .input(|i| i.pointer.press_origin())
            .or(resp.interact_pointer_pos());
        let hit = press.and_then(|p| hit_at(st, p));
        let bare = matches!(hit, None | Some((_, Zone::Select)))
            && matches!(st.tool, Tool::Smart | Tool::Select);
        let time = press.filter(|p| bare && below_ruler.contains(*p));
        if let (Some(p), Some(&(i, _))) = (
            time,
            time.and_then(|p| {
                rows.iter()
                    .find(|(_, r)| r.y_range().contains(p.y))
                    .or(rows.last())
            }),
        ) {
            let at = sample_at(&tl, area.left(), p.x);
            st.selecting = Some((at, view.nodes[i].id.clone()));
            st.take_lanes.selected = None;
            st.auto.unchoose();
        } else if let Some(press) = press.filter(|p| ruler.contains(*p)) {
            let g = grid(view, st.division);
            st.ranges.grab(view, &g, &tl, ruler, press);
        } else if let Some(press) = press.filter(|p| below_ruler.contains(*p)) {
            st.range = None;
            st.take_lanes.selected = None;
            st.auto.unchoose();
            st.drag = hit_at(st, press).map(|(hit, zone)| Drag {
                stretch: stretches(ui, &hit, zone),
                hit,
                zone,
                press,
            });
            if let Some(d) = &st.drag {
                st.selected_clip = Some(d.hit.clip.id.clone());
                st.selected_track = Some(d.hit.track.clone());
            }
        }
    }
    if st.ranges.busy() {
        let done = resp.drag_stopped() || !ui.input(|i| i.pointer.any_down());
        let at = resp.interact_pointer_pos().or(hover);
        let g = grid(view, st.division);
        let how = (fine, done);
        st.ranges.drag(&on_top, t, &g, &tl, ruler, at, how, out);
    } else if st.selecting.is_some() {
        if let Some(p) = resp.interact_pointer_pos().or(hover) {
            st.select_to(view, rows, p, fine);
        }
        if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
            st.selecting = None;
        }
    } else if let (Some(d), Some(p)) = (st.drag.clone(), resp.interact_pointer_pos().or(hover)) {
        let preview = gesture(st, view, rows, &d, p, fine);
        if let Some(g) = &preview {
            draw_preview(&painter, t, g, &d, &tl, area.left(), view);
        }
        st.pulled = preview.clone().filter(Gesture::is_fade);
        if resp.drag_stopped() {
            if let Some(g) = preview {
                if let Some(line) = g.command(st) {
                    out.push(line);
                }
            }
            st.drag = None;
            st.pulled = None;
        }
    } else if resp.drag_stopped() {
        st.drag = None;
        st.pulled = None;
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
    // A click on a fade's handle opens its shapes; nothing else moves.
    let clicked = resp.interact_pointer_pos().filter(|_| resp.clicked());
    let handle = clicked.and_then(|p| {
        let (hit, zone) = hit_at(st, p)?;
        matches!(zone, Zone::FadeIn | Zone::FadeOut).then_some((hit, zone == Zone::FadeOut, p))
    });
    if let Some((hit, at_end, p)) = handle {
        st.selected_clip = Some(hit.clip.id.clone());
        st.selected_track = Some(hit.track.clone());
        st.open_shapes(&hit, at_end, p);
    } else if resp.clicked() && !cuts {
        if let Some(p) = resp.interact_pointer_pos() {
            st.cursor = tl.sample_index_at((p.x - area.left()) as f64);
            st.take_lanes.selected = None;
            st.auto.unchoose();
            let on_ruler = !below_ruler.contains(p);
            // The ruler always moves the playhead; a lane only when it
            // isn't playing, so editing doesn't jump the song about.
            if st
                .playhead
                .is_some_and(|s| on_ruler || !(s.playing || s.recording))
            {
                out.push(format!("transport.goto {}", st.cursor));
            }
            if !on_ruler {
                st.range = None;
            }
            match hit_at(st, p) {
                _ if on_ruler => {}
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
        let on_ruler = resp
            .interact_pointer_pos()
            .filter(|p| !below_ruler.contains(*p));
        let g = grid(view, st.division);
        let spot = on_ruler.map(|p| crate::tempo_row::spot(&g, &tl, area, p.x));
        st.tempo_row.ask(spot);
        if let Some((hit, _)) = resp.interact_pointer_pos().and_then(|p| hit_at(st, p)) {
            st.selected_clip = Some(hit.clip.id.clone());
            st.selected_track = Some(hit.track.clone());
        }
    }
    let mut menu_fades = None;
    let menu_clip = st
        .selected_clip
        .as_ref()
        .and_then(|id| {
            view.nodes
                .iter()
                .flat_map(|n| n.clips.iter().map(move |c| (n, c)))
                .find(|(_, c)| &c.id == id)
        })
        .map(|(n, c)| {
            menu_fades = Some((n, c));
            let audio = n.kind == "audio_track";
            let follows = c.own_time.is_none();
            let looped = c.repeat_length > 0;
            let at_speed = (c.speed - 1.0).abs() < 1e-9;
            (
                (c.id.clone(), c.muted, c.colour),
                (audio, looped, follows, at_speed),
            )
        });
    if st.tempo_row.asked() {
        let g = grid(view, st.division);
        crate::tempo_row::ruler_popup(&resp).show(|ui| {
            st.tempo_row.menu(ui, &g, out);
            crate::ranges::menu(ui, view, st.range.as_ref(), out);
            if let Some(at) = st.tempo_row.place() {
                let shown = st.section_row.shown;
                crate::section_row::ruler_menu(ui, view, shown, at, st.range.as_ref(), out);
            }
        });
    } else if let Some(((id, muted, colour), (audio, looped, follows, at_speed))) = menu_clip {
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
            if audio {
                let range = st.range.as_ref().map(|r| (r.from, r.to));
                crate::clicks::menu(ui, view, &id, out, range);
            }
            if audio
                && !at_speed
                && ui
                    .button("Play at its recorded speed")
                    .on_hover_text("Undo any stretching; Alt/Option-drag an edge stretches")
                    .explains("edit.stretch")
                    .clicked()
            {
                out.push(format!("clip.stretch {id} off"));
                ui.close();
            }
            for out_end in [false, true] {
                let Some((n, c)) = menu_fades.filter(|_| audio) else {
                    break;
                };
                let label = match (fades::join(n, &c.id, out_end), out_end) {
                    (Some(_), false) => "Crossfade before",
                    (Some(_), true) => "Crossfade after",
                    (None, false) => "Fade in",
                    (None, true) => "Fade out",
                };
                ui.menu_button(label, |ui| {
                    if fades::shapes(ui, t, n, c, out_end, view.sample_rate, out) {
                        ui.close();
                    }
                });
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
            if ui
                .button("Bounce in place")
                .on_hover_text("Make it audio on a track of its own, through this track's plugins")
                .explains("mixer.bounce")
                .clicked()
            {
                out.push(format!("clip.bounce {id}"));
                ui.close();
            }
            if ui
                .button("Join with the next clip")
                .on_hover_text("J; or drag along several clips first")
                .explains("edit.join")
                .clicked()
            {
                out.push(format!("clip.join {id}"));
                ui.close();
            }
            ui.menu_button("Repeat", |ui| {
                for n in [2, 3, 4, 8, 16] {
                    if ui.button(format!("{n} times")).clicked() {
                        out.push(format!("clip.loop {id} {n}"));
                        ui.close();
                    }
                }
                if ui
                    .add_enabled(looped, egui::Button::new("Play once"))
                    .clicked()
                {
                    out.push(format!("clip.loop {id} off"));
                    ui.close();
                }
            })
            .response
            .on_hover_text("Or drag the top of the clip's right edge")
            .explains("edit.loop");
            let mut on = follows;
            if ui
                .checkbox(&mut on, "Follow the song's tempo")
                .on_hover_text("Keep its bars when the tempo changes, or keep its own time")
                .explains("edit.follow")
                .clicked()
            {
                out.push(format!(
                    "clip.follow {id} {}",
                    if on { "on" } else { "off" }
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
    st.show_shapes(ui, t, view, out);
}

/// The time selection, the edit cursor and the playhead, over everything
/// drawn in the lanes.
pub(crate) fn marks(
    ui: &egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &EditState,
    rows: &[(usize, Rect)],
    area: Rect,
) {
    let tl = st.timeline;
    let x_of = |s: i64| area.left() + tl.x_of(s as f64) as f32;
    let below_ruler = Rect::from_min_max(pos2(area.left(), area.top() + st.ruler), area.max);
    let painter = ui.painter_at(below_ruler);
    for (i, lane) in rows {
        if let Some(n) = view.nodes.get(*i) {
            let who = (&*n.id, t.track_colour(*i));
            st.taking.draw(&painter, t, &tl, who, *lane);
        }
    }
    draw_range(&painter, t, view, st, rows, below_ruler, &x_of);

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
    if let Some(p) = st.playhead {
        let x = area.left() + tl.x_of(p.position as f64) as f32;
        if area.x_range().contains(x) {
            draw_playhead(&ui.painter_at(area), t, p, x, area);
        }
    }
}

/// The time selection: a band over its tracks with a bracket at each end
/// (not colour alone, BL-ENC-01) and its length in bars and beats.
fn draw_range(
    painter: &egui::Painter,
    t: &Theme,
    view: &SongView,
    st: &EditState,
    rows: &[(usize, Rect)],
    area: Rect,
    x_of: &dyn Fn(i64) -> f32,
) {
    let Some(r) = &st.range else { return };
    let place = |id: &str| view.nodes.iter().position(|n| n.id == id);
    let (Some(a), Some(b)) = (place(&r.first), place(&r.last)) else {
        return;
    };
    let mut within = rows
        .iter()
        .filter(|(i, _)| (a..=b).contains(i))
        .map(|x| x.1);
    let Some(top) = within.next() else { return };
    let bottom = within.next_back().unwrap_or(top).bottom();
    // Kept near the window: a painter's numbers lose their edges far outside.
    let x = |s| x_of(s).min(area.right() + 20.0).max(area.left() - 20.0);
    let band = Rect::from_min_max(pos2(x(r.from), top.top()), pos2(x(r.to), bottom));
    if st.take_lanes.selected.is_some() || st.auto.chosen.is_some() {
        // A stretch of a take, or of a lane: only where it is.
        for x in [band.left(), band.right()] {
            let line = Stroke::new(1.0, t.accent_bright);
            painter.line_segment([pos2(x, band.top()), pos2(x, band.bottom())], line);
        }
        return;
    }
    painter.rect_filled(band, CornerRadius::ZERO, t.accent.gamma_multiply(0.18));
    let line = Stroke::new(2.0, t.accent_bright);
    for (x, inward) in [(band.left(), 5.0), (band.right(), -5.0)] {
        painter.line_segment([pos2(x, band.top()), pos2(x, band.bottom())], line);
        for y in [band.top() + 1.0, band.bottom() - 1.0] {
            painter.line_segment([pos2(x, y), pos2(x + inward, y)], line);
        }
    }
    let said = long(&view.tempo, r.from, r.to);
    let text = painter.layout_no_wrap(said, FontId::monospace(t.size(0)), t.text);
    if text.size().x + 12.0 < band.width() {
        let at = pos2(
            band.left().max(area.left()) + 6.0,
            band.top().max(area.top()) + 4.0,
        );
        let back = Rect::from_min_size(at, text.size()).expand(2.0);
        painter.rect_filled(back, CornerRadius::same(2), t.bg);
        painter.galley(at, text, t.text);
    }
}

/// How long a stretch of the song is, in bars when it's whole ones.
fn long(map: &bl_model::TempoMap, from: i64, to: i64) -> String {
    let (a, b) = (map.quarter(from as f64), map.quarter(to as f64));
    let beats = map.meter_beats(b) - map.meter_beats(a);
    let (first, last) = (map.bar_beat(a + 1e-4), map.bar_beat(b - 1e-4));
    let meter = map.meter_of_bar(first.bar);
    let bars = if meter == map.meter_of_bar(last.bar) {
        beats / f64::from(meter.beats)
    } else {
        // Across a meter change: whole bars only from line to line.
        let on = |q: f64, bar| (q - map.bar_quarter(bar)).abs() < 1e-3;
        if on(a, first.bar) && on(b, last.bar + 1) {
            (last.bar + 1 - first.bar) as f64
        } else {
            f64::NAN
        }
    };
    if (bars - bars.round()).abs() < 1e-3 {
        let bars = bars.round();
        format!("{bars} bar{}", if bars == 1.0 { "" } else { "s" })
    } else {
        format!("{} beats", (beats * 100.0).round() / 100.0)
    }
}

/// Where the song is playing: a thick light line under a round head, so it
/// reads apart from the thin edit cursor and its triangle. While recording
/// it's red with a square head.
fn draw_playhead(
    painter: &egui::Painter,
    t: &Theme,
    s: crate::transport::State,
    x: f32,
    area: Rect,
) {
    let colour = if s.recording { t.clip } else { t.text };
    painter.line_segment(
        [pos2(x, area.top()), pos2(x, area.bottom())],
        Stroke::new(2.0, colour),
    );
    let head = pos2(x, area.top() + 6.0);
    if s.recording {
        painter.rect_filled(
            Rect::from_center_size(head, vec2(11.0, 11.0)),
            CornerRadius::ZERO,
            colour,
        );
    } else if s.playing {
        painter.circle_filled(head, 5.5, colour);
    } else {
        painter.circle(head, 4.5, t.bg, Stroke::new(2.0, colour));
    }
}

/// Tracks at least this tall show an editable piano roll in their MIDI clips.
pub const ROLL_IN_PLACE: f32 = 112.0;
/// How near (px) a dragged loop comes to a whole repeat to land on it.
const LOOP_SNAP: f32 = 8.0;
/// The clip's own strip at the top of an in-place roll (move it from there).
const ROLL_HEADER: f32 = 14.0;
/// The clip's own left edge beside an in-place roll (trim from there); the
/// right one is the whole edge strip (loop and trim).
const ROLL_EDGE: f32 = 8.0;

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
        let shown = h.shown(&st.timeline, Some(gy));
        zones::hit(st.tool, cbox(h.rect), shown, p.x, p.y).map(|z| (h.clone(), z))
    })
}

/// A clip with an in-place roll is under the pointer (the roll takes the
/// pointer itself, so the lanes don't see it hover).
fn rolls_under(st: &EditState, p: Pos2) -> bool {
    st.lanes.contains(p) && st.hits.iter().any(|h| h.rolled && h.rect.contains(p))
}

/// The scissors over a clip: the line where the cut will land, and the cut
/// when the button comes up. Says whether they have the pointer.
#[allow(clippy::too_many_arguments)]
fn cut(
    ui: &egui::Ui,
    t: &Theme,
    painter: &egui::Painter,
    view: &SongView,
    st: &mut EditState,
    rows: &[(usize, Rect)],
    resp: &egui::Response,
    pointer: Option<Pos2>,
    out: &mut Vec<String>,
) -> bool {
    let shown = painter.clip_rect();
    let on_clip = |p: Pos2| Some(hit_at(st, Some(p).filter(|p| shown.contains(*p))?)?.0);
    let p = resp.interact_pointer_pos().or(pointer);
    let press = ui.input(|i| i.pointer.press_origin());
    let began = resp.drag_started() && press.or(p).and_then(on_clip).is_some();
    let over = p.and_then(|p| Some((on_clip(p)?, p)));
    st.cutting |= began;
    let held = st.cutting;
    if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
        st.cutting = false;
    }
    // A drag that began elsewhere, in the ruler say, isn't a cut.
    if !held && (resp.dragged() || resp.drag_stopped()) {
        return false;
    }
    let Some((hit, p)) = over else {
        return held;
    };
    let (free, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    let all = alt || st.cut_all;
    let left = st.lanes.left();
    let picked = sample_at(&st.timeline, left, p.x);
    let at = if st.mode == EditMode::Grid && !free {
        grid(view, st.division).snap(picked)
    } else {
        picked
    };
    let cut = Cut::new(&hit, at, picked, st.range.as_ref(), all);
    let rows = rows.iter().map(|(i, r)| (view.nodes[*i].id.as_str(), *r));
    let rows: Vec<_> = rows.collect();
    cut.draw(painter, t.accent_bright, &hit, &rows, &st.timeline, left);
    crate::explain::here(ui.ctx(), "edit.scissors");
    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    let up = resp.clicked_by(egui::PointerButton::Primary)
        || resp.drag_stopped_by(egui::PointerButton::Primary);
    if up {
        st.selected_clip = Some(hit.clip.id.clone());
        st.selected_track = Some(hit.track.clone());
        out.push(cut.command());
    }
    true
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
    if c.gain_points.is_empty() {
        // Flat, as nearly all are: one line, not a point every 3 px.
        painter.hline(
            x0..=x1,
            line_y_at(c, r, tl, left, x0),
            Stroke::new(width, colour),
        );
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
fn stack_tracks(view: &SongView, i: usize, hidden_too: bool) -> Vec<(usize, &NodeView)> {
    let depth = view.nodes[i].depth;
    view.nodes[i + 1..]
        .iter()
        .take_while(|n| n.depth > depth)
        .enumerate()
        .map(|(k, n)| (i + 1 + k, n))
        .filter(|(_, n)| n.kind == "audio_track" || n.kind == "instrument_track")
        .filter(|(_, n)| hidden_too || !n.away)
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
    let tracks = stack_tracks(view, i, st.show_hidden);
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
        for c in child.clips.iter() {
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
                .flat_map(|(_, n)| n.clips.iter())
                .filter(|o| o.id != c.id && o.start < c.end() && o.end() > c.start)
                .map(|o| o.id.clone())
                .collect();
            st.hits.push(ClipHit {
                clip: c.clone(),
                track: child.id.clone(),
                track_path: child.called.clone(),
                // The whole row's height, so thin rows are easy to grab.
                rect: Rect::from_x_y_ranges(r.x_range(), y0..=y0 + h.max(4.0)),
                group,
                midi: child.kind == "instrument_track",
                rolled: false,
                joins: [None, None],
                wave: None,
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

fn draw_clip_body(
    painter: &egui::Painter,
    t: &Theme,
    c: &Clip,
    r: Rect,
    colour: Color32,
    selected: bool,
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
        // Body and outline are one shape and the edge a plain strip inside
        // it: with a thousand clips in view, shapes are most of a frame.
        let edge = if selected {
            Stroke::new(1.5, t.accent)
        } else {
            Stroke::new(1.0, t.line)
        };
        painter.rect(
            r,
            CornerRadius::same(3),
            clip_body(t, colour),
            edge,
            StrokeKind::Inside,
        );
        let inside = r.shrink(edge.width);
        painter.rect_filled(
            Rect::from_min_size(inside.min, vec2(inside.width(), 2.0)),
            CornerRadius::ZERO,
            colour,
        );
    }
}

/// Its fades, gain line and gain, over the waveform.
fn draw_clip_lines(
    painter: &egui::Painter,
    t: &Theme,
    c: &Clip,
    r: Rect,
    tl: &Timeline,
    left: f32,
    crossed: [bool; 2],
) {
    // Fades: what they take away shaded, and the curve. A crossfade is drawn
    // over both its clips.
    let (fi, fo) = c.fade_lengths();
    let px = |s: i64| left + tl.x_of((c.start + s) as f64) as f32;
    for (len, out) in [(fi, false), (fo, true)] {
        if len <= 0 || crossed[usize::from(out)] {
            continue;
        }
        let (a, b) = if out {
            (px(c.length - len), r.right())
        } else {
            (r.left(), px(len))
        };
        let fade = if out { c.fade_out } else { c.fade_in };
        let part = Rect::from_x_y_ranges(a..=b, r.y_range());
        fades::draw(painter, t, fade, out, part, t.text.gamma_multiply(0.85));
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

/// Most notes one clip's sketch draws.
const MOST_SKETCHED: usize = 20_000;

/// A MIDI clip's notes as thin bars, in every pass, between two places in
/// the song.
fn sketch_notes(
    painter: &egui::Painter,
    t: &Theme,
    c: &ClipView,
    clock: &bl_model::NoteClock,
    axes: &bl_edit::roll::Axes,
    (from, to): (i64, i64),
) {
    for h in clock.heard(&c.notes, from, to, MOST_SKETCHED) {
        let (x0, x1) = (axes.x_at(h.start), axes.x_at(h.end));
        let y = axes.y(c.notes[h.note].pitch);
        painter.rect_filled(
            Rect::from_min_max(pos2(x0, y), pos2(x1.max(x0 + 1.0), y + axes.row.max(1.0))),
            CornerRadius::ZERO,
            t.text.gamma_multiply(0.8),
        );
    }
}

/// A looped clip's repeats: a line where the sound comes round, notched top
/// and bottom (§2m).
fn draw_notches(
    painter: &egui::Painter,
    t: &Theme,
    c: &Clip,
    r: Rect,
    tl: &Timeline,
    left: f32,
    map: &bl_model::TempoMap,
) {
    if !c.is_looped() {
        return;
    }
    let x_of = |at: i64| left + tl.x_of(at as f64) as f32;
    // Only the seams in view, and never closer than 3 px.
    let unit = f64::from(r.width()) / c.times().max(1.0);
    let every = (3.0 / unit.max(1e-9)).ceil().max(1.0) as i64;
    let view = painter.clip_rect();
    let shown = tl.sample_at(f64::from(view.left() - left)) as i64;
    let from = (c.times_to(shown, map).floor() as i64 - 1).max(0);
    let mut k = from - from.rem_euclid(every);
    while let Some(at) = c.end_after(k + 1, map).filter(|at| *at < c.end()) {
        let x = x_of(at);
        if x > view.right() {
            break;
        }
        painter.line_segment(
            [pos2(x, r.top()), pos2(x, r.bottom())],
            Stroke::new(1.0, t.bg),
        );
        if unit * every as f64 >= 12.0 {
            for (y, tip) in [(r.top(), 5.0), (r.bottom(), -5.0)] {
                painter.add(egui::Shape::convex_polygon(
                    vec![pos2(x - 4.0, y), pos2(x + 4.0, y), pos2(x, y + tip)],
                    t.bg,
                    Stroke::NONE,
                ));
            }
        }
        k += every;
    }
}

/// The handles of the clip under the pointer, each where its zone is: fades
/// by the top corners, loop over trim on the right edge, trim on the left.
/// The one a press would take is lit and named, never by colour alone
/// (BL-ENC-01).
fn draw_handles(
    painter: &egui::Painter,
    t: &Theme,
    hit: &ClipHit,
    tl: &Timeline,
    zone: Zone,
    stretch: bool,
    rate: u32,
) {
    let r = hit.rect;
    let b = cbox(r);
    if r.height() < zones::THIN || r.width() < 24.0 {
        return;
    }
    let edge = b.edge();
    let mid = r.center().y;
    let strip =
        |x: f32, y0: f32, y1: f32| Rect::from_min_max(pos2(x, y0), pos2(x + edge, y1)).shrink(1.0);
    let mut handles = vec![
        (Zone::TrimStart, strip(r.left(), r.top(), r.bottom())),
        (Zone::Loop, strip(r.right() - edge, r.top(), mid)),
        (Zone::TrimEnd, strip(r.right() - edge, mid, r.bottom())),
    ];
    if let Some([i, o]) = hit.shown(tl, None).fades.and_then(|f| b.fade_handles(f)) {
        let rect = |b: ClipBox| Rect::from_min_size(pos2(b.x, b.y), vec2(b.w, b.h)).shrink(1.0);
        handles.push((Zone::FadeIn, rect(i)));
        handles.push((Zone::FadeOut, rect(o)));
    }
    for (z, h) in handles {
        let lit = z == zone;
        let (back, ink) = if lit {
            (t.accent, t.bg)
        } else {
            (t.raise.gamma_multiply(0.85), t.muted)
        };
        painter.rect_filled(h, CornerRadius::same(2), back);
        let join = hit.join(z);
        if join.is_some() {
            fades::draw_cross_sign(painter, h, ink);
        } else {
            draw_sign(painter, z, h, ink);
        }
        if !lit || r.width() < 110.0 {
            continue;
        }
        let timed = |what: &str, length: i64| match length {
            0 => what.to_owned(),
            n => format!("{what} {}", fades::long(n, rate)),
        };
        let name = match (z, join) {
            (_, Some(x)) => timed("Crossfade", x.length),
            (Zone::FadeIn, _) => timed("Fade in", hit.clip.fade_in),
            (Zone::FadeOut, _) => timed("Fade out", hit.clip.fade_out),
            (Zone::Loop, _) => "Loop".into(),
            _ if stretch => "Stretch".into(),
            _ => "Trim".into(),
        };
        // Beside the handle, on the clip's side of it.
        let (at, align) = match z {
            Zone::TrimStart | Zone::FadeIn => {
                (pos2(h.right() + 5.0, h.center().y), Align2::LEFT_CENTER)
            }
            _ => (pos2(h.left() - 5.0, h.center().y), Align2::RIGHT_CENTER),
        };
        let text = painter.layout_no_wrap(name, FontId::proportional(t.size(0)), t.text);
        let place = align.anchor_size(at, text.size());
        painter.rect_filled(
            place.expand2(vec2(3.0, 1.0)),
            CornerRadius::same(2),
            t.raise,
        );
        painter.galley(place.min, text, t.text);
    }
}

/// A handle's sign: an arrow going round, a bracket at the edge, or a slope.
fn draw_sign(painter: &egui::Painter, z: Zone, h: Rect, ink: Color32) {
    let c = h.center();
    let line = Stroke::new(1.3, ink);
    match z {
        Zone::Loop => {
            let r = (h.width().min(h.height()) / 2.0 - 1.0).clamp(1.5, 4.0);
            let at = |a: f32| pos2(c.x + r * a.cos(), c.y + r * a.sin());
            let turn = std::f32::consts::TAU;
            let round = (0..=12).map(|k| at(turn * (0.05 + 0.78 * k as f32 / 12.0)));
            painter.add(egui::Shape::line(round.collect(), line));
            let tip = at(turn * 0.86);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(tip.x + 1.6, tip.y + 1.6),
                    pos2(tip.x - 2.2, tip.y + 1.0),
                    pos2(tip.x + 1.0, tip.y - 2.2),
                ],
                ink,
                Stroke::NONE,
            ));
        }
        Zone::TrimStart | Zone::TrimEnd => {
            let tall = (h.height() / 2.0 - 1.0).clamp(2.0, 7.0);
            let way = if z == Zone::TrimStart { 1.5 } else { -1.5 };
            let (x, tip) = (c.x - way, c.x + way);
            painter.add(egui::Shape::line(
                vec![
                    pos2(tip, c.y - tall),
                    pos2(x, c.y - tall),
                    pos2(x, c.y + tall),
                    pos2(tip, c.y + tall),
                ],
                line,
            ));
        }
        _ => {
            let s = h.shrink(2.5);
            let high = if z == Zone::FadeIn {
                s.right_top()
            } else {
                s.left_top()
            };
            painter.add(egui::Shape::convex_polygon(
                vec![s.left_bottom(), s.right_bottom(), high],
                ink,
                Stroke::NONE,
            ));
        }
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
    Stretch {
        start: bool,
        at: i64,
    },
    Loop {
        end: i64,
    },
    Fade {
        out: bool,
        len: i64,
    },
    /// At the clip's start or (`out`) its end: from a place, so long.
    Crossfade {
        out: bool,
        from: i64,
        len: i64,
    },
    Gain {
        db: f64,
    },
}

/// The fade being pulled on a clip.
fn pulled_on<'a>(st: &'a EditState, clip: &str) -> Option<&'a Gesture> {
    let on = st.drag.as_ref().is_some_and(|d| d.hit.clip.id == clip);
    st.pulled.as_ref().filter(|_| on)
}

impl Gesture {
    fn is_fade(&self) -> bool {
        matches!(self, Gesture::Fade { .. } | Gesture::Crossfade { .. })
    }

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
            Gesture::Stretch { start, at } => {
                if (*start && *at == c.start) || (!start && *at == c.end()) {
                    return None;
                }
                format!(
                    "clip.stretch {} {} {at}{flags}",
                    c.id,
                    if *start { "start" } else { "end" }
                )
            }
            Gesture::Loop { end } => {
                if *end == c.end() {
                    return None;
                }
                format!("clip.loop {} --to {end}{flags}", c.id)
            }
            Gesture::Fade { out, len } => {
                if *len == if *out { c.fade_out } else { c.fade_in } {
                    return None;
                }
                format!(
                    "clip.fade {} {} {len}",
                    c.id,
                    if *out { "out" } else { "in" }
                )
            }
            Gesture::Crossfade { out, len, .. } => {
                let zone = if *out { Zone::FadeOut } else { Zone::FadeIn };
                if d.hit.join(zone).is_some_and(|x| x.length == *len) {
                    return None;
                }
                let end = if *out { "end" } else { "start" };
                format!("clip.crossfade {} {end} {len}", c.id)
            }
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
        Zone::TrimStart | Zone::TrimEnd if d.stretch => {
            let start = d.zone == Zone::TrimStart;
            let (from, edge) = if start {
                (c.start, bl_model::Edge::Start)
            } else {
                (c.end(), bl_model::Edge::End)
            };
            // As far as it may go, on the grid or not.
            let at = model(c).stretch_reach(edge, snap(from + ds), &view.tempo);
            Gesture::Stretch { start, at }
        }
        Zone::Move => {
            let row = rows.iter().find(|(_, r)| r.y_range().contains(p.y));
            let to = row.and_then(|&(i, r)| {
                let n = &view.nodes[i];
                (n.id != d.hit.track && !n.kind.ends_with("stack")).then(|| (n.called.clone(), r))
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
        Zone::FadeIn | Zone::FadeOut if d.hit.join(d.zone).is_some() => {
            // It opens both ways from its middle, so twice as fast.
            let x = d.hit.join(d.zone)?;
            let out = d.zone == Zone::FadeOut;
            let track = view.nodes.iter().find(|n| n.id == d.hit.track)?;
            let wider = if out { -ds } else { ds }.saturating_mul(2);
            let len = x
                .length
                .saturating_add(wider)
                .clamp(0, fades::most(track, x));
            let from = x.start + (x.length - len) / 2;
            Gesture::Crossfade { out, from, len }
        }
        Zone::FadeIn => {
            // From where the fade ended: grabbing the handle changes nothing.
            let len = (c.fade_in + ds).clamp(0, c.length);
            Gesture::Fade { out: false, len }
        }
        Zone::FadeOut => {
            let len = (c.fade_out - ds).clamp(0, c.length);
            Gesture::Fade { out: true, len }
        }
        Zone::Gain => {
            let dy = (p.y - d.press.y) as f64 * if fine { 0.02 } else { 0.1 };
            Gesture::Gain {
                db: (c.gain_db - dy).clamp(-48.0, 48.0),
            }
        }
        Zone::Loop => {
            // To whole repeats when near one, else as the edit mode says;
            // never into the first pass, never past the most repeats.
            let m = model(c);
            let after = |times| m.end_after(times, &view.tempo).unwrap_or(c.end());
            let raw = c.end().saturating_add(ds);
            let times = m.times_to(raw, &view.tempo).round().max(1.0) as i64;
            let (first, whole) = (after(1), after(times));
            let near = (whole - raw).abs() as f64 / tl.samples_per_px <= LOOP_SNAP as f64;
            let most = after(bl_model::MAX_PASSES).max(first);
            let end = if near { whole } else { snap(raw) };
            Gesture::Loop {
                end: end.clamp(first, most),
            }
        }
        Zone::Select | Zone::Cut | Zone::Wave => return None,
    })
}

fn draw_preview(
    painter: &egui::Painter,
    t: &Theme,
    g: &Gesture,
    d: &Drag,
    tl: &Timeline,
    left: f32,
    view: &SongView,
) {
    let map = &view.tempo;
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
            // Its bars are what it keeps: across a tempo change it lands
            // longer or shorter.
            let mut m = model(c);
            m.move_to(*start, map);
            ghost(Rect::from_x_y_ranges(x_of(m.start)..=x_of(m.end()), y));
        }
        Gesture::Trim { start, at } => {
            let (a, b) = if *start {
                (*at, c.end())
            } else {
                (c.start, *at)
            };
            ghost(Rect::from_x_y_ranges(x_of(a)..=x_of(b), r.y_range()));
        }
        Gesture::Stretch { start, at } => {
            let mut m = model(c);
            // The view doesn't say which file, only that there is one.
            m.asset = "sound".into();
            let edge = if *start {
                bl_model::Edge::Start
            } else {
                bl_model::Edge::End
            };
            if let Ok(k) = m.stretch_at(edge, *at, map) {
                let to = Rect::from_x_y_ranges(x_of(m.start)..=x_of(m.end()), r.y_range());
                ghost(to);
                let (x, align) = if *start {
                    (to.left() - 6.0, Align2::RIGHT_CENTER)
                } else {
                    (to.right() + 6.0, Align2::LEFT_CENTER)
                };
                painter.text(
                    pos2(x, to.center().y),
                    align,
                    format!("{k:.2}× as long"),
                    FontId::monospace(t.size(1)),
                    t.accent_bright,
                );
            }
        }
        Gesture::Loop { end } => {
            let mut m = model(c);
            if m.loop_at(*end, map).is_ok() {
                let to = Rect::from_x_y_ranges(x_of(c.start)..=x_of(*end), r.y_range());
                ghost(to);
                draw_notches(painter, t, &m, to, tl, left, map);
                let n = (m.times() * 100.0).round() / 100.0;
                let text = if m.is_looped() {
                    format!("×{n}")
                } else {
                    "once".into()
                };
                painter.text(
                    pos2(to.right() + 6.0, to.center().y),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::monospace(t.size(1)),
                    t.accent_bright,
                );
            }
        }
        Gesture::Fade { out, len } => {
            let (x, what) = if *out {
                (x_of(c.end() - len), "Fade out")
            } else {
                (x_of(c.start + len), "Fade in")
            };
            painter.line_segment(
                [pos2(x, r.top()), pos2(x, r.bottom())],
                Stroke::new(1.5, t.accent_bright),
            );
            let text = format!("{what} {}", fades::long(*len, view.sample_rate));
            let (at, align) = if *out {
                (pos2(x - 6.0, r.center().y), Align2::RIGHT_CENTER)
            } else {
                (pos2(x + 6.0, r.center().y), Align2::LEFT_CENTER)
            };
            fades::say(painter, t, at, align, text);
        }
        Gesture::Crossfade { from, len, .. } => {
            let zone = fades::cross_rect(*from, *len, tl, left, r);
            for x in [zone.left(), zone.right()] {
                painter.line_segment(
                    [pos2(x, r.top()), pos2(x, r.bottom())],
                    Stroke::new(1.5, t.accent_bright),
                );
            }
            let text = match len {
                0 => "Straight cut".into(),
                n => format!("Crossfade {}", fades::long(*n, view.sample_rate)),
            };
            let at = pos2(zone.right() + 6.0, r.center().y);
            fades::say(painter, t, at, Align2::LEFT_CENTER, text);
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
