//! How high tracks and their lanes are, and zooming that (plan §2m, §2v).
//!
//! A track has the shared height or its own, a lane its kind's or its own.
//! `tall` zooms them all together: what's kept is the height at a zoom of 1,
//! so tracks sized by hand stay in proportion, and zooming in and back out
//! ends where it began even where some hit their limit on the way.

use crate::edit::{visible_rows, EditState, MAX_HEIGHTS, ROW_MAX, ROW_MIN};
use crate::explain::Explains;
use bl_web::{NodeView, SongView, MASTER};
use egui::{pos2, Rect, Sense};
use std::collections::{HashMap, HashSet};

/// The shared track height to begin with.
pub const ROW: f32 = 56.0;
/// How far the height zoom goes: any track can get to either limit.
pub const TALL_MIN: f32 = ROW_MIN / ROW_MAX;
pub const TALL_MAX: f32 = ROW_MAX / ROW_MIN;
/// One press of a key or a click on - or +.
pub const STEP: f32 = 1.25;

/// The two kinds of lane under a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneKind {
    Take,
    Auto,
}

impl LaneKind {
    /// Its height to begin with.
    pub fn standard(self) -> f32 {
        match self {
            LaneKind::Take => crate::take_lanes::LANE,
            LaneKind::Auto => crate::auto_lanes::LANE,
        }
    }

    /// The heights a dragged edge snaps to; the first and last are the
    /// limits. Automation says two lines in its header, so it stays higher.
    pub fn snaps(self) -> &'static [f32] {
        match self {
            LaneKind::Take => &[24.0, 36.0, 52.0, 80.0, 120.0, 180.0, 240.0],
            LaneKind::Auto => &[32.0, 52.0, 80.0, 120.0, 180.0, 240.0, 320.0],
        }
    }

    fn clamp(self, h: f32) -> f32 {
        let s = self.snaps();
        if h.is_finite() {
            h.clamp(s[0], s[s.len() - 1])
        } else {
            self.standard()
        }
    }
}

/// `h` moved onto one of `snaps` when it's near, within the limits.
pub fn snapped(h: f32, snaps: &[f32]) -> f32 {
    let near = |s: &&f32| (**s - h).abs() <= crate::edit::SNAP_REACH;
    snaps.iter().find(near).copied().unwrap_or(h)
}

/// A track's height before the zoom, as far as any zoom could need it.
pub(crate) fn kept(h: f32) -> f32 {
    h.clamp(ROW_MIN / TALL_MAX, ROW_MAX / TALL_MIN)
}

/// Heights lanes were given by hand: strip id, then the take's or the lane's
/// own id. Two maps, so looking one up makes no text.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct LaneHeights {
    of: HashMap<String, HashMap<String, f32>>,
    count: usize,
}

impl LaneHeights {
    fn get(&self, strip: &str, lane: &str) -> Option<f32> {
        self.of.get(strip)?.get(lane).copied()
    }

    /// Keep a height; past the limit on kept ones a new one is refused.
    fn set(&mut self, strip: &str, lane: &str, h: f32) {
        if let Some(x) = self.of.get_mut(strip).and_then(|m| m.get_mut(lane)) {
            *x = h;
        } else if self.count < MAX_HEIGHTS {
            let of = self.of.entry(strip.to_owned()).or_default();
            of.insert(lane.to_owned(), h);
            self.count += 1;
        }
    }

    pub fn reset(&mut self, strip: &str, lane: &str) {
        let Some(m) = self.of.get_mut(strip) else {
            return;
        };
        if m.remove(lane).is_some() {
            self.count -= 1;
        }
        if m.is_empty() {
            self.of.remove(strip);
        }
    }

    pub fn clear(&mut self) {
        *self = LaneHeights::default();
    }

    /// As kept between sessions: "lane_height=<height> <strip> <lane>".
    pub fn prefs(&self) -> String {
        let mut all: Vec<String> = Vec::with_capacity(self.count);
        for (strip, m) in &self.of {
            let strip = if strip == MASTER { "master" } else { strip };
            for (lane, h) in m {
                if !lane.chars().any(char::is_control) {
                    all.push(format!("lane_height={h} {strip} {lane}\n"));
                }
            }
        }
        all.sort();
        all.concat()
    }

    /// The part after the "=" of one of those lines; a damaged one is
    /// skipped.
    pub fn apply(&mut self, text: &str) {
        let mut words = text.splitn(3, ' ');
        let (Some(h), Some(strip), Some(lane)) = (words.next(), words.next(), words.next()) else {
            return;
        };
        let strip = if strip == "master" { MASTER } else { strip };
        let kept = h.parse::<f32>().ok().filter(|h| h.is_finite());
        let whole = !strip.is_empty() && strip.len() <= 64 && !lane.is_empty() && lane.len() <= 512;
        if let (Some(h), true) = (kept, whole) {
            self.set(strip, lane, h.clamp(1.0, 4_000.0));
        }
    }
}

/// A place in the rows: which track, which part of it (0 its own row, then
/// its lanes from the top), and how far down that.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    node: usize,
    part: usize,
    share: f32,
}

impl EditState {
    /// A track's height: its own, or the shared one, zoomed.
    pub fn height_of(&self, id: &str) -> f32 {
        let h = self.heights.get(id).copied().unwrap_or(self.row_height);
        let h = (h * self.tall).clamp(ROW_MIN, ROW_MAX);
        // One that changed stands out while it's compared (M6-ux item 15).
        // Not where the window shares its height out by itself.
        match &self.compared {
            Some(p) if !self.keep_fitting && p.touches(id) => h.max(crate::compared::TALL),
            _ => h,
        }
    }

    /// What's remembered by a track's id is kept for every song there was.
    /// Before that's full, what isn't about this one goes: the song that's
    /// open always has room.
    pub(crate) fn make_room(&mut self, view: &SongView) {
        let most = MAX_HEIGHTS / 2;
        let opened = [&self.folded, &self.take_lanes.open, &self.auto.open];
        if self.heights.len() <= most
            && self.lane_heights.count <= most
            && opened.iter().all(|s| s.len() <= most)
        {
            return;
        }
        let ids: HashSet<&str> = view.nodes.iter().map(|n| n.id.as_str()).collect();
        let here = |id: &str| id == MASTER || ids.contains(id);
        self.heights.retain(|id, _| here(id));
        self.lane_heights.of.retain(|id, _| here(id));
        self.lane_heights.count = self.lane_heights.of.values().map(HashMap::len).sum();
        self.folded.retain(|id| here(id));
        self.take_lanes.open.retain(|id| here(id));
        self.auto.open.retain(|id| here(id));
    }

    /// The height a track is being dragged to.
    pub(crate) fn drag_height(&mut self, id: &str, h: f32) {
        let kept = self.heights.len() < MAX_HEIGHTS || self.heights.contains_key(id);
        if h.is_finite() && kept {
            let h = h.clamp(ROW_MIN, ROW_MAX) / self.tall;
            self.heights.insert(id.to_owned(), h);
            self.keep_fitting = false;
        }
    }

    /// A height as it was kept, before the zoom.
    pub(crate) fn keep_height(&mut self, id: &str, h: f32) {
        if self.heights.len() < MAX_HEIGHTS || self.heights.contains_key(id) {
            self.heights.insert(id.to_owned(), kept(h));
        }
    }

    /// Set a track's own height (snapped). Past the limit on kept heights a
    /// new one is refused.
    pub fn set_height(&mut self, id: &str, h: f32) {
        self.drag_height(id, crate::edit::snap_height(h));
    }

    /// How high a strip's lane is.
    pub fn lane_height(&self, kind: LaneKind, strip: &str, lane: &str) -> f32 {
        let own = self.lane_heights.get(strip, lane);
        kind.clamp(own.unwrap_or(kind.standard()) * self.tall)
    }

    pub(crate) fn drag_lane(&mut self, kind: LaneKind, strip: &str, lane: &str, h: f32) {
        if h.is_finite() {
            let h = kind.clamp(h) / self.tall;
            self.lane_heights.set(strip, lane, h);
        }
    }

    /// The heights of a track's lanes, from the top: takes, then automation.
    pub(crate) fn lane_tall(&self, n: &NodeView, kind: LaneKind, k: usize) -> f32 {
        match kind {
            LaneKind::Take => {
                let id = n.takes.get(k).map_or("", |t| t.id.0.as_str());
                self.lane_height(kind, &n.id, id)
            }
            LaneKind::Auto => match n.lanes.get(k) {
                Some(l) => self.lane_height(kind, &n.id, &l.id),
                // One nobody has drawn in yet has no id to keep it by.
                None => kind.clamp(kind.standard() * self.tall),
            },
        }
    }

    fn lanes_of(&self, n: &NodeView, kind: LaneKind) -> usize {
        match kind {
            LaneKind::Take if self.take_lanes.is_open(n) => n.takes.len(),
            LaneKind::Take => 0,
            LaneKind::Auto => self.auto.many(n),
        }
    }

    /// The room one kind of a strip's lanes takes.
    pub(crate) fn lanes_height(&self, n: &NodeView, kind: LaneKind) -> f32 {
        let many = self.lanes_of(n, kind);
        if self.lane_heights.count == 0 {
            return many as f32 * kind.clamp(kind.standard() * self.tall);
        }
        (0..many).map(|k| self.lane_tall(n, kind, k)).sum()
    }

    /// The lanes of one kind that show in `body`, the first of all at `y`,
    /// with where `row` puts each.
    pub(crate) fn lanes_at(
        &self,
        n: &NodeView,
        kind: LaneKind,
        mut y: f32,
        body: Rect,
        row: impl Fn(f32, f32) -> Rect,
    ) -> Vec<(usize, Rect)> {
        let mut out = Vec::new();
        for k in 0..self.lanes_of(n, kind) {
            if y > body.bottom() {
                break;
            }
            let h = self.lane_tall(n, kind, k);
            if y + h >= body.top() {
                out.push((k, row(y, h)));
            }
            y += h;
        }
        out
    }

    /// A track's row with all its lanes.
    pub(crate) fn whole_height(&self, n: &NodeView) -> f32 {
        self.height_of(&n.id)
            + self.lanes_height(n, LaneKind::Take)
            + self.lanes_height(n, LaneKind::Auto)
    }

    /// Each part of a track from the top: its row, its takes, its automation.
    fn parts<'a>(&'a self, n: &'a NodeView) -> impl Iterator<Item = f32> + 'a {
        let lanes = |kind| (0..self.lanes_of(n, kind)).map(move |k| self.lane_tall(n, kind, k));
        std::iter::once(self.height_of(&n.id))
            .chain(lanes(LaneKind::Take))
            .chain(lanes(LaneKind::Auto))
    }

    pub(crate) fn shown_rows(&self, view: &SongView) -> Vec<usize> {
        let tree: Vec<(&str, usize)> = view
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.depth))
            .collect();
        let mut rows = visible_rows(&tree, &self.folded);
        rows.retain(|&i| self.show_hidden || !view.nodes[i].away);
        rows
    }

    /// What's `y` points down the rows, and where that is once heights have
    /// changed.
    fn spot_at(&self, view: &SongView, rows: &[usize], y: f32) -> Option<Spot> {
        let mut top = 0.0;
        for &node in rows {
            let n = &view.nodes[node];
            let whole = self.whole_height(n);
            if y >= top + whole {
                top += whole;
                continue;
            }
            for (part, h) in self.parts(n).enumerate() {
                if y < top + h {
                    let share = ((y - top) / h).max(0.0);
                    return Some(Spot { node, part, share });
                }
                top += h;
            }
        }
        None
    }

    fn y_of(&self, view: &SongView, rows: &[usize], s: Spot) -> f32 {
        let above = rows.iter().take_while(|&&i| i != s.node);
        let above: f32 = above.map(|&i| self.whole_height(&view.nodes[i])).sum();
        let n = &view.nodes[s.node];
        let own: f32 = self.parts(n).take(s.part).sum();
        above + own + s.share * self.parts(n).nth(s.part).unwrap_or(0.0)
    }

    /// Zoom every track's height by `factor`. What's `at` points down the
    /// window stays there, as far as there are tracks to scroll to.
    pub fn zoom_tall(&mut self, view: &SongView, factor: f32, at: f32) {
        if !(factor.is_finite() && factor > 0.0 && at.is_finite()) {
            return;
        }
        let rows = self.shown_rows(view);
        // As far as one track still changes: past that, zooming back would
        // seem to do nothing at first.
        let own = rows.iter().map(|&i| {
            let id = &view.nodes[i].id;
            self.heights.get(id).copied().unwrap_or(self.row_height)
        });
        let (low, high) = own.fold((f32::INFINITY, 0.0f32), |(l, h), x| (l.min(x), h.max(x)));
        if high <= 0.0 {
            return;
        }
        let to = self.tall * factor;
        let to = if factor > 1.0 {
            to.min(ROW_MAX / low).max(self.tall)
        } else {
            to.max(ROW_MIN / high).min(self.tall)
        };
        let spot = self.spot_at(view, &rows, self.scroll_y + at);
        self.set_tall(to);
        if let Some(s) = spot {
            self.scroll_y = self.y_of(view, &rows, s) - at;
        }
        self.keep_scroll(view, &rows);
    }

    pub(crate) fn set_tall(&mut self, to: f32) {
        self.tall = if to.is_finite() {
            to.clamp(TALL_MIN, TALL_MAX)
        } else {
            1.0
        };
        self.keep_fitting = false;
    }

    /// Scroll no further than the tracks go.
    pub(crate) fn keep_scroll(&mut self, view: &SongView, rows: &[usize]) {
        let all: f32 = rows
            .iter()
            .map(|&i| self.whole_height(&view.nodes[i]))
            .sum();
        let most = (all - self.window_height).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, most);
    }

    /// The tracks from `first` to `last` fill the window's height, with their
    /// lanes, as far as heights go.
    pub fn fit_tall(&mut self, view: &SongView, first: &str, last: &str) {
        let place = |id: &str| view.nodes.iter().position(|n| n.id == id);
        let (Some(a), Some(b)) = (place(first), place(last)) else {
            return;
        };
        let (a, b) = (a.min(b), a.max(b));
        let rows = self.shown_rows(view);
        let mut these: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|i| (a..=b).contains(i))
            .collect();
        if these.is_empty() {
            // Folded away: the stack it's in.
            these.extend(rows.iter().copied().rfind(|&i| i <= a));
        }
        if these.is_empty() || self.window_height <= 0.0 {
            return;
        }
        let tall =
            |st: &Self| -> f32 { these.iter().map(|&i| st.whole_height(&view.nodes[i])).sum() };
        // Higher zoom, never lower rows: halve towards the one that fits.
        let (mut low, mut high) = (TALL_MIN, TALL_MAX);
        for _ in 0..24 {
            let mid = (low * high).sqrt();
            self.set_tall(mid);
            if tall(self) > self.window_height {
                high = mid;
            } else {
                low = mid;
            }
        }
        self.set_tall(low);
        let above = rows.iter().take_while(|&&i| i != these[0]);
        let top: f32 = above.map(|&i| self.whole_height(&view.nodes[i])).sum();
        self.scroll_y = top - ((self.window_height - tall(self)) / 2.0).max(0.0);
        self.keep_scroll(view, &rows);
    }

    /// Tracks without heights of their own are this high from now on. `keep`,
    /// or else what's at the window's top, stays where it is.
    pub(crate) fn fit_heads(&mut self, view: &SongView, high: f32, keep: Option<&str>) {
        if high == self.row_height {
            return;
        }
        let rows = self.shown_rows(view);
        let node = rows
            .iter()
            .find(|&&i| Some(view.nodes[i].id.as_str()) == keep);
        let (part, share) = (0, 0.0);
        let spot = match node {
            Some(&node) => Some(Spot { node, part, share }),
            None => self.spot_at(view, &rows, self.scroll_y),
        };
        let down = spot.map(|s| self.y_of(view, &rows, s) - self.scroll_y);
        self.row_height = high;
        if let Some((s, down)) = spot.zip(down) {
            self.scroll_y = self.y_of(view, &rows, s) - down;
        }
    }

    /// Share the window between the tracks without heights of their own,
    /// beside what those and the open lanes take.
    pub(crate) fn fit_rows(&mut self, view: &SongView, rows: &[usize]) {
        let (mut taken, mut many) = (0.0, 0);
        for &i in rows {
            let n = &view.nodes[i];
            taken += self.whole_height(n);
            if !self.heights.contains_key(&n.id) {
                taken -= self.height_of(&n.id);
                many += 1;
            }
        }
        self.row_height = crate::edit::fit_height(self.window_height, taken, many) / self.tall;
    }

    /// Scroll this track's row into the window, if it isn't in it.
    pub(crate) fn reveal(&mut self, view: &SongView, rows: &[usize], id: &str) {
        let Some(&node) = rows.iter().find(|&&i| view.nodes[i].id == id) else {
            return;
        };
        let (part, share) = (0, 0.0);
        let top = self.y_of(view, rows, Spot { node, part, share });
        let most = top + self.height_of(id) - self.window_height;
        self.scroll_y = self.scroll_y.max(most).min(top);
    }

    /// Every track and lane at its standard height.
    pub fn reset_heights(&mut self) {
        self.heights.clear();
        self.lane_heights.clear();
        self.row_height = ROW;
        self.heads.fits = true;
        self.tall = 1.0;
        self.keep_fitting = false;
    }
}

/// The bottom edge of a row's header, to drag. Drawn over the header, so it
/// has the first say.
pub(crate) fn edge(ui: &egui::Ui, head: Rect, id: egui::Id, hint: &str) -> egui::Response {
    let grip = Rect::from_min_max(
        pos2(head.left(), head.bottom() - 4.0),
        pos2(head.right(), head.bottom() + 3.0),
    );
    ui.interact(grip, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeRow)
        .on_hover_text(hint)
        .explains("edit.zoom")
}

/// A lane's bottom edge: drag to size it, snapped to its standard heights
/// as it's let go; double-click for the standard one again.
pub(crate) fn lane_edge(
    ui: &egui::Ui,
    st: &mut EditState,
    kind: LaneKind,
    head: Rect,
    (strip, lane): (&str, &str),
) {
    let id = ui.scope_id().with(("lane height", strip, lane));
    let hint = "Drag to size this lane; double-click to reset";
    let e = edge(ui, head, id, hint);
    if e.dragged() || e.drag_stopped() {
        let h = st.lane_height(kind, strip, lane) + e.drag_delta().y;
        let h = if e.drag_stopped() {
            snapped(h, kind.snaps())
        } else {
            h
        };
        st.drag_lane(kind, strip, lane, h);
    }
    if e.double_clicked() {
        st.lane_heights.reset(strip, lane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_web::Session;

    fn song() -> (SongView, EditState) {
        let mut s = Session::demo().unwrap();
        for k in 0..30 {
            s.run(&format!("track.add audio Extra{k}"), 0).unwrap();
        }
        let mut st = EditState::default();
        st.window_height = 500.0;
        (s.view(), st)
    }

    #[test]
    fn zooming_in_and_out_again_ends_where_it_began() {
        let (view, mut st) = song();
        let (a, b) = (view.nodes[1].id.clone(), view.nodes[2].id.clone());
        st.set_height(&a, 240.0);
        st.set_height(&b, 32.0);
        let at = |st: &EditState| [st.height_of(&a), st.height_of(&b), st.height_of("other")];
        let before = at(&st);
        for _ in 0..4 {
            st.zoom_tall(&view, STEP, 100.0);
        }
        assert_eq!(st.height_of(&a), ROW_MAX, "at its limit");
        assert!((st.height_of(&b) - 32.0 * STEP.powi(4)).abs() < 0.01);
        for _ in 0..4 {
            st.zoom_tall(&view, 1.0 / STEP, 100.0);
        }
        for (x, y) in before.iter().zip(at(&st)) {
            assert!((x - y).abs() < 0.01, "{before:?} {:?}", at(&st));
        }
    }

    #[test]
    fn there_is_no_dead_travel_past_the_limits() {
        let (view, mut st) = song();
        for _ in 0..200 {
            st.zoom_tall(&view, 1.5, 0.0);
        }
        assert_eq!(st.height_of("any"), ROW_MAX);
        st.zoom_tall(&view, 0.9, 0.0);
        assert!(st.height_of("any") < ROW_MAX - 20.0);
        for _ in 0..200 {
            st.zoom_tall(&view, 0.5, 0.0);
        }
        assert_eq!(st.height_of("any"), ROW_MIN);
        st.zoom_tall(&view, 1.1, 0.0);
        assert!(st.height_of("any") > ROW_MIN + 3.0);
    }

    #[test]
    fn whats_under_the_pointer_stays() {
        let (view, mut st) = song();
        st.auto.open.insert(view.nodes[3].id.clone());
        let rows = st.shown_rows(&view);
        for (scroll, at) in [(300.0, 10.0), (420.0, 250.0), (900.0, 499.0)] {
            st.scroll_y = scroll;
            let spot = st.spot_at(&view, &rows, scroll + at).unwrap();
            for f in [1.25, 1.7, 0.8, 1.03] {
                st.zoom_tall(&view, f, at);
                let now = st.y_of(&view, &rows, spot) - st.scroll_y;
                assert!((now - at).abs() < 1.0, "{now} for {at}, by {f}");
            }
        }
    }

    #[test]
    fn fitting_shares_what_hand_set_heights_and_lanes_leave() {
        let (view, mut st) = song();
        let rows = [0, 1, 2];
        st.set_height(&view.nodes[0].id, 120.0);
        st.auto.open.insert(view.nodes[1].id.clone());
        for tall in [1.0, 1.3] {
            st.set_tall(tall);
            st.fit_rows(&view, &rows);
            let all: f32 = rows.iter().map(|&i| st.whole_height(&view.nodes[i])).sum();
            assert!((all - 500.0).abs() < 0.1, "{all}");
            assert_eq!(st.height_of(&view.nodes[0].id), 120.0 * tall);
        }
    }

    #[test]
    fn hostile_numbers_change_nothing() {
        let (view, mut st) = song();
        for f in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
            st.zoom_tall(&view, f, 10.0);
            st.zoom_tall(&view, 1.1, if f.is_finite() { f32::NAN } else { f });
        }
        assert_eq!(st.tall, 1.0);
        st.zoom_tall(&view, 1e30, 1e30);
        st.zoom_tall(&view, 1e-30, -1e30);
        assert!(st.scroll_y.is_finite() && st.tall.is_finite());
        st.window_height = 1.0;
        let (a, z) = (&view.nodes[0].id, &view.nodes.last().unwrap().id);
        st.fit_tall(&view, a, z);
        assert_eq!(st.height_of(a), ROW_MIN);
        st.fit_tall(&view, "gone", z);
        let none = SongView {
            nodes: Vec::new(),
            ..view
        };
        st.zoom_tall(&none, 2.0, 5.0);
        st.fit_tall(&none, "a", "b");
    }

    #[test]
    fn a_selection_fills_the_window() {
        let (view, mut st) = song();
        let (a, b) = (view.nodes[8].id.clone(), view.nodes[10].id.clone());
        st.fit_tall(&view, &a, &b);
        let rows = st.shown_rows(&view);
        let these = rows.iter().filter(|i| (8..=10).contains(*i));
        let sum: f32 = these.map(|&i| st.whole_height(&view.nodes[i])).sum();
        assert!((sum - 500.0).abs() < 1.0, "{sum}");
        let top = st.y_of(
            &view,
            &rows,
            Spot {
                node: 8,
                part: 0,
                share: 0.0,
            },
        );
        assert!((top - st.scroll_y).abs() < 1.0);
    }

    #[test]
    fn lane_heights_are_kept_and_damage_is_skipped() {
        let mut h = LaneHeights::default();
        h.set("5@1", "plugin/7@1/a = b c", 80.0);
        h.set(MASTER, "fader", 64.5);
        h.set("5@1", "bad\nname", 64.5);
        let text = h.prefs();
        assert_eq!(text.lines().count(), 2, "{text}");
        let mut back = LaneHeights::default();
        for l in text.lines() {
            back.apply(l.strip_prefix("lane_height=").unwrap());
        }
        assert_eq!(back.get("5@1", "plugin/7@1/a = b c"), Some(80.0));
        assert_eq!(back.get(MASTER, "fader"), Some(64.5));
        let same = back.clone();
        for bad in [
            "", " ", "NaN a b", "inf a b", "x a b", "20", "20 a", "20 a ", "20  b",
        ] {
            back.apply(bad);
        }
        assert_eq!(back, same);
        back.apply("1e30 a b");
        assert_eq!(back.get("a", "b"), Some(4_000.0));
        for k in 0..MAX_HEIGHTS + 10 {
            back.set("many", &k.to_string(), 50.0);
        }
        assert_eq!(back.count, MAX_HEIGHTS);
        back.reset("a", "b");
        back.reset("a", "b");
        assert_eq!(back.count, MAX_HEIGHTS - 1);
    }
}
