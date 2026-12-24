//! Take lanes: under a track, one for each of its takes (ADR-0013). They
//! open and fold with the count in the track's header ("5 takes").
//!
//! Drag along a lane to choose a stretch of that take, then U, or the
//! button by it, puts it on the track. Up and Down try the same stretch of
//! the other takes, L plays one in place of what's on the track, and
//! Alt-drag puts a stretch on the track as you let go. What plays from a
//! take is bright in its lane, between two bars; the rest is dimmed.
//!
//! A lane is a look at a take: nothing done in one changes it.

use crate::edit::{EditState, TimeRange};
use crate::explain::Explains;
use crate::theme::Theme;
use bl_commands::quote;
use bl_edit::modes::EditMode;
use bl_model::{Take, TakeId};
use bl_web::{NodeView, SongView};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke};
use std::collections::HashSet;

/// How high a lane is.
pub const LANE: f32 = 36.0;
/// The buttons in a lane's header.
const BUTTON: f32 = 22.0;
/// A stretch narrower than this (px) has its button beside it.
const ROOM_FOR_BUTTON: f32 = 64.0;

/// The lanes' own state (not part of the song).
#[derive(Default)]
pub struct TakeLanes {
    /// Tracks whose lanes are open, by id; kept between sessions.
    pub open: HashSet<String>,
    /// The take chosen: its track's id, and its own. The time selection is
    /// then a stretch of it.
    pub selected: Option<(String, TakeId)>,
    /// Where the drag choosing a stretch was pressed.
    from: Option<i64>,
    /// The take being renamed, and the name so far.
    naming: Option<(TakeId, String)>,
    /// Scroll the chosen lane into view.
    reveal: bool,
    /// The lanes as drawn last frame.
    pub shown: Vec<Lane>,
}

/// One lane on screen: which track's (its place in the view), which of its
/// takes, and where, header included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    pub node: usize,
    pub take: usize,
    pub rect: Rect,
}

/// Where everything in the edit window goes, top to bottom.
pub(crate) struct Placed {
    /// Each track's own row.
    pub rows: Vec<(usize, Rect)>,
    pub lanes: Vec<Lane>,
    /// Automation, after its track's takes.
    pub autos: Vec<crate::auto_lanes::Lane>,
}

impl TakeLanes {
    pub(crate) fn is_open(&self, n: &NodeView) -> bool {
        !n.takes.is_empty() && self.open.contains(&n.id)
    }

    /// How much room a track's lanes take under it.
    pub(crate) fn height(&self, n: &NodeView) -> f32 {
        if self.is_open(n) {
            n.takes.len() as f32 * LANE
        } else {
            0.0
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.from.is_some()
    }

    /// Forget what isn't there any more, or isn't what's selected now.
    pub(crate) fn settle(&mut self, view: &SongView, range: Option<&TimeRange>) {
        let there = |(track, take): &(String, TakeId)| {
            let n = view.nodes.iter().find(|n| n.id == *track);
            n.is_some_and(|n| self.is_open(n) && n.takes.iter().any(|t| t.id == *take))
                && range.is_none_or(|r| r.first == *track && r.last == *track)
        };
        if self.selected.as_ref().is_some_and(|s| !there(s)) {
            self.selected = None;
            self.from = None;
        }
    }

    /// The chosen take, with its track.
    pub fn chosen<'a>(&self, view: &'a SongView) -> Option<(&'a NodeView, usize)> {
        let (track, take) = self.selected.as_ref()?;
        let n = view.nodes.iter().find(|n| n.id == *track)?;
        Some((n, n.takes.iter().position(|t| t.id == *take)?))
    }

    /// The next lane down (or up), the time selection staying where it is;
    /// a take being listened to hands over to it.
    pub(crate) fn step(
        &mut self,
        view: &SongView,
        track: Option<&str>,
        down: bool,
        out: &mut Vec<String>,
    ) {
        let (n, k) = match self.chosen(view) {
            Some((n, k)) if down => (n, (k + 1).min(n.takes.len() - 1)),
            Some((n, k)) => (n, k.saturating_sub(1)),
            None => {
                let on = view.nodes.iter().find(|n| Some(n.id.as_str()) == track);
                match on.filter(|n| self.is_open(n)) {
                    Some(n) if down => (n, 0),
                    _ => return,
                }
            }
        };
        let id = n.takes[k].id.clone();
        if n.listening.as_ref().is_some_and(|l| *l != id) {
            out.push(listen(n, Some(&id)));
        }
        self.selected = Some((n.id.clone(), id));
        self.reveal = true;
    }
}

/// The command that puts a stretch of a take, or all of it, on its track.
/// What plays there now is heard again, not only the take.
pub(crate) fn use_take(n: &NodeView, t: &Take, range: Option<&TimeRange>, out: &mut Vec<String>) {
    let (from, to) = range.map_or_else(|| all_of(t), |r| (r.from, r.to));
    let (track, take) = (quote(&n.id), &t.id);
    out.push(format!(
        "comp.promote {track} {take} --from {from} --to {to}"
    ));
    if n.listening.is_some() {
        out.push(listen(n, None));
    }
}

/// Where a take starts and ends.
fn all_of(t: &Take) -> (i64, i64) {
    let from = t.clips.iter().map(|c| c.start).min();
    let to = t.clips.iter().map(|c| c.end()).max();
    (from.unwrap_or(0), to.unwrap_or(0))
}

pub(crate) fn listen(n: &NodeView, take: Option<&TakeId>) -> String {
    let what = take.map_or("off", |t| t.0.as_str());
    format!("take.listen {} {what}", quote(&n.id))
}

/// The tracks and their lanes, as far down as they show. First the chosen
/// lane is scrolled to, if it was chosen by key.
pub(crate) fn place(
    view: &SongView,
    st: &mut EditState,
    shown: &[usize],
    area: Rect,
    body: Rect,
) -> Placed {
    if std::mem::take(&mut st.take_lanes.reveal) {
        if let Some((n, k)) = st.take_lanes.chosen(view) {
            let above = shown.iter().take_while(|&&i| view.nodes[i].id != n.id);
            let above: f32 = above.map(|&i| st.whole_height(&view.nodes[i])).sum();
            let top = above + st.height_of(&n.id) + k as f32 * LANE;
            let most = top + LANE - body.height();
            st.scroll_y = st.scroll_y.max(most).min(top);
        }
    }
    let mut out = Placed {
        rows: Vec::new(),
        lanes: Vec::new(),
        autos: Vec::new(),
    };
    let mut y = body.top() - st.scroll_y;
    let row = |y: f32, h: f32| Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), y + h));
    let seen = |r: &Rect| r.bottom() >= body.top() && r.top() <= body.bottom();
    for &i in shown {
        let n = &view.nodes[i];
        let own = row(y, st.height_of(&n.id));
        y = own.bottom();
        if seen(&own) {
            out.rows.push((i, own));
        }
        // Straight to the ones that show: there can be 200.
        let takes = st.take_lanes.is_open(n).then_some(n.takes.len());
        let first = ((body.top() - y) / LANE).floor().max(0.0) as usize;
        for take in first..takes.unwrap_or(0) {
            let rect = row(y + take as f32 * LANE, LANE);
            if rect.top() > body.bottom() {
                break;
            }
            out.lanes.push(Lane {
                node: i,
                take,
                rect,
            });
        }
        y += st.take_lanes.height(n);
        let tall = crate::auto_lanes::LANE;
        let first = ((body.top() - y) / tall).floor().max(0.0) as usize;
        for lane in first..st.auto.many(n) {
            let rect = row(y + lane as f32 * tall, tall);
            if rect.top() > body.bottom() {
                break;
            }
            let node = i;
            out.autos.push(crate::auto_lanes::Lane { node, lane, rect });
        }
        y += st.auto.height(n);
    }
    out
}

/// Draw the lanes, their headers in the first of the two panes, and turn
/// what's done in them into commands.
pub(crate) fn show(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    lanes: Vec<Lane>,
    [heads, song]: [Rect; 2],
    out: &mut Vec<String>,
) {
    let split = song.left();
    for l in &lanes {
        let (n, t_) = (&view.nodes[l.node], &view.nodes[l.node].takes[l.take]);
        let lane = Rect::from_min_max(pos2(split, l.rect.top()), l.rect.max);
        lane_body(ui, t, view, st, l, lane, song, out);
        let head = Rect::from_min_max(l.rect.min, pos2(split - 1.0, l.rect.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(head), |ui| {
            ui.set_clip_rect(head.intersect(heads));
            header(ui, t, st, n, t_, l, head, out);
        });
    }
    if !ui.input(|i| i.pointer.any_down()) {
        st.take_lanes.from = None;
    }
    st.take_lanes.shown = lanes;
}

/// A take's own colour, else its track's.
fn colour(t: &Theme, node: usize, take: &Take) -> Color32 {
    let own = usize::from(take.colour).checked_sub(1);
    own.and_then(|k| t.tracks.get(k).copied())
        .unwrap_or_else(|| t.track_colour(node))
}

fn is_chosen(st: &EditState, n: &NodeView, take: &Take) -> bool {
    let chosen = st.take_lanes.selected.as_ref();
    chosen.is_some_and(|(track, id)| *id == take.id && *track == n.id)
}

fn choose(st: &mut EditState, n: &NodeView, take: &Take) {
    st.take_lanes.selected = Some((n.id.clone(), take.id.clone()));
    st.auto.unchoose();
    st.selected_track = Some(n.id.clone());
    st.selected_clip = None;
    if st
        .range
        .as_ref()
        .is_some_and(|r| r.first != n.id || r.last != n.id)
    {
        st.range = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn lane_body(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    st: &mut EditState,
    l: &Lane,
    lane: Rect,
    song: Rect,
    out: &mut Vec<String>,
) {
    let (n, take) = (&view.nodes[l.node], &view.nodes[l.node].takes[l.take]);
    let id = ui.scope_id().with(("take", &take.id.0));
    let shown = lane.intersect(song);
    let resp = ui
        .interact(shown, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Text)
        .explains("takes.lanes");
    let p = ui.painter_at(shown);
    let tl = st.timeline;
    let x_of = |s: i64| lane.left() + tl.x_of(s as f64) as f32;
    let own = colour(t, l.node, take);
    let chosen = is_chosen(st, n, take);
    p.rect_filled(lane, CornerRadius::ZERO, t.bg);
    if chosen {
        p.rect_filled(lane, CornerRadius::ZERO, t.raise.gamma_multiply(0.6));
    }
    p.line_segment(
        [lane.left_bottom(), lane.right_bottom()],
        Stroke::new(1.0, t.line),
    );
    let heard = n.listening.as_ref() == Some(&take.id);
    for c in take.clips.iter().filter(|c| !c.muted) {
        let r = Rect::from_min_max(
            pos2(x_of(c.start), lane.top() + 2.0),
            pos2(x_of(c.end()).max(x_of(c.start) + 1.0), lane.bottom() - 2.0),
        );
        if !r.intersects(shown) {
            continue;
        }
        p.rect_filled(r, CornerRadius::same(2), crate::edit::clip_body(t, own));
        let spot = crate::waves::Spot {
            r,
            shown,
            tl: &tl,
            left: lane.left(),
            colour: own,
        };
        st.waves.draw(&p, c, &c.asset, &view.tempo, &spot);
        // What of it plays on the track stays bright, between two bars; the
        // rest is dimmed.
        let playing = n.comp.iter().filter(|x| x.take == take.id);
        let mut dim_from = r.left();
        let dim = |from: f32, to: f32| {
            if !heard && to > from {
                let rest = Rect::from_x_y_ranges(from..=to, r.y_range());
                p.rect_filled(rest, CornerRadius::ZERO, t.bg.gamma_multiply(0.62));
            }
        };
        for x in playing {
            let (a, b) = (x_of(x.from).max(r.left()), x_of(x.to).min(r.right()));
            if b <= a {
                continue;
            }
            dim(dim_from, a);
            dim_from = b;
            for y in [r.top(), r.bottom() - 2.0] {
                let bar = Rect::from_min_max(pos2(a, y), pos2(b, y + 2.0));
                p.rect_filled(bar, CornerRadius::ZERO, own);
            }
        }
        dim(dim_from, r.right());
    }

    // Choosing: a drag is a stretch, a click a place, twice all of it.
    let grid = crate::edit::grid(view, st.division);
    let place = |x: f32, free: bool| {
        let x = x.clamp(song.left(), song.right());
        let at = tl.sample_index_at(f64::from(x - lane.left()));
        if st.mode == EditMode::Grid && !free {
            grid.snap(at)
        } else {
            at
        }
    };
    let (fine, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    let at = resp.interact_pointer_pos().map(|p| place(p.x, fine));
    if resp.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin());
        st.take_lanes.from = press.map(|p| place(p.x, fine)).or(at);
        choose(st, n, take);
    }
    let chosen = is_chosen(st, n, take);
    if let (Some(from), Some(to), true) = (st.take_lanes.from, at, chosen) {
        if resp.dragged() || resp.drag_stopped() {
            st.range = (from != to).then(|| TimeRange {
                from: from.min(to),
                to: from.max(to),
                first: n.id.clone(),
                last: n.id.clone(),
            });
        }
        if resp.drag_stopped() && alt && st.range.is_some() {
            use_take(n, take, st.range.as_ref(), out);
        }
    }
    if resp.double_clicked() {
        let (from, to) = all_of(take);
        choose(st, n, take);
        st.range = (to > from).then(|| TimeRange {
            from,
            to,
            first: n.id.clone(),
            last: n.id.clone(),
        });
    } else if resp.clicked() {
        st.range = None;
        choose(st, n, take);
        if let Some(at) = at {
            st.cursor = at;
            if st.idle() {
                out.push(format!("transport.goto {at}"));
            }
        }
    }
    if resp.secondary_clicked() {
        choose(st, n, take);
    }
    resp.context_menu(|ui| menu(ui, t, st, n, take, out));

    if let (true, Some(r)) = (is_chosen(st, n, take), st.range.clone()) {
        stretch(ui, t, st, n, take, (x_of(r.from), x_of(r.to)), shown, out);
    }
}

/// The chosen stretch: a band with a bracket at each end, and the button
/// that puts it on the track.
#[allow(clippy::too_many_arguments)]
fn stretch(
    ui: &mut egui::Ui,
    t: &Theme,
    st: &EditState,
    n: &NodeView,
    take: &Take,
    (from, to): (f32, f32),
    shown: Rect,
    out: &mut Vec<String>,
) {
    let p = ui.painter_at(shown);
    // Kept near the window: a painter's numbers lose their edges far away.
    let x = |x: f32| x.clamp(shown.left() - 20.0, shown.right() + 20.0);
    let band = Rect::from_x_y_ranges(x(from)..=x(to), shown.y_range());
    p.rect_filled(band, CornerRadius::ZERO, t.accent.gamma_multiply(0.22));
    let line = Stroke::new(2.0, t.accent_bright);
    for (x, inward) in [(band.left(), 5.0), (band.right(), -5.0)] {
        p.line_segment([pos2(x, band.top()), pos2(x, band.bottom())], line);
        for y in [band.top() + 1.0, band.bottom() - 1.0] {
            p.line_segment([pos2(x, y), pos2(x + inward, y)], line);
        }
    }
    if st.take_lanes.busy() {
        return; // not under someone's hand
    }
    let size = vec2(50.0, 20.0);
    let seen = band.intersect(shown);
    let left = if seen.width() >= ROOM_FOR_BUTTON {
        seen.right() - size.x - 7.0
    } else {
        (band.right() + 4.0).min(shown.right() - size.x - 2.0)
    };
    let r = Rect::from_min_size(pos2(left, shown.center().y - size.y / 2.0), size);
    if !shown.contains_rect(r) {
        return;
    }
    let name = bl_privacy::redact(&take.name);
    let b = ui
        .interact(r, ui.scope_id().with("use stretch"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Put this stretch on the track (U)")
        .explains("takes.use");
    b.widget_info(|| {
        let label = format!("{name} use this stretch");
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    let back = if b.hovered() {
        t.accent_bright
    } else {
        t.accent
    };
    p.rect_filled(r, CornerRadius::same(3), back);
    arrow_up(&p, pos2(r.left() + 11.0, r.center().y), t.bg);
    p.text(
        pos2(r.left() + 20.0, r.center().y),
        Align2::LEFT_CENTER,
        "Use",
        FontId::proportional(t.size(1)),
        t.bg,
    );
    if b.clicked() {
        use_take(n, take, st.range.as_ref(), out);
    }
}

fn menu(
    ui: &mut egui::Ui,
    t: &Theme,
    st: &mut EditState,
    n: &NodeView,
    take: &Take,
    out: &mut Vec<String>,
) {
    let item = |ui: &mut egui::Ui, label: &str, hint: &str, topic: &str| {
        let r = ui.button(label).on_hover_text(hint).explains(topic);
        if r.clicked() {
            ui.close();
        }
        r.clicked()
    };
    if st.range.is_some()
        && item(
            ui,
            "Use this stretch",
            "Put it on the track (U)",
            "takes.use",
        )
    {
        use_take(n, take, st.range.as_ref(), out);
    }
    if item(
        ui,
        "Use all of it",
        "Put the whole take on the track",
        "takes.use",
    ) {
        use_take(n, take, None, out);
    }
    let heard = n.listening.as_ref() == Some(&take.id);
    let label = if heard {
        "Stop listening to it"
    } else {
        "Listen to it"
    };
    if item(
        ui,
        label,
        "Play it in place of what's on the track (L)",
        "takes.listen",
    ) {
        out.push(listen(n, (!heard).then_some(&take.id)));
    }
    let hint = "Play it as the track's playlist; what's there now is kept as a take";
    if item(ui, "Swap with what's on the track", hint, "takes.playlists") {
        out.push(format!("comp.swap {} {}", quote(&n.id), take.id));
    }
    ui.separator();
    if ui.button("Rename…").clicked() {
        st.take_lanes.naming = Some((take.id.clone(), take.name.clone()));
        ui.close();
    }
    ui.menu_button("Colour", |ui| {
        let mut say = |ui: &mut egui::Ui, on: bool, label: egui::RichText, to: &str| {
            if ui.selectable_label(on, label).clicked() {
                out.push(format!("take.colour {} {} {to}", quote(&n.id), take.id));
                ui.close();
            }
        };
        say(ui, take.colour == 0, "Track's colour".into(), "auto");
        for (k, name) in bl_model::CLIP_COLOURS.iter().enumerate() {
            let swatch = t.tracks.get(k).copied().unwrap_or(t.muted);
            let label = egui::RichText::new(format!("■ {name}")).color(swatch);
            say(ui, usize::from(take.colour) == k + 1, label, name);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut egui::Ui,
    t: &Theme,
    st: &mut EditState,
    n: &NodeView,
    take: &Take,
    l: &Lane,
    head: Rect,
    out: &mut Vec<String>,
) {
    let chosen = is_chosen(st, n, take);
    let name = bl_privacy::redact(&take.name);
    let r = ui.interact(
        head,
        ui.scope_id().with(("take header", &take.id.0)),
        Sense::click(),
    );
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &name));
    let p = ui.painter();
    let back = if chosen { t.raise } else { t.bg };
    p.rect_filled(head, CornerRadius::ZERO, back);
    p.line_segment(
        [head.left_bottom(), head.right_bottom()],
        Stroke::new(1.0, t.line),
    );
    // Set in from its track, with its own colour as a thin chip.
    let left = head.left() + 22.0 + n.depth as f32 * 12.0;
    let chip = Rect::from_min_max(
        pos2(left, head.top() + 6.0),
        pos2(left + 3.0, head.bottom() - 6.0),
    );
    p.rect_filled(chip, CornerRadius::same(1), colour(t, l.node, take));

    let y = head.center().y;
    let spot = |from_right: f32| {
        Rect::from_center_size(
            pos2(head.right() - 8.0 - from_right, y),
            vec2(BUTTON, BUTTON),
        )
    };
    let (up, ear) = (spot(BUTTON / 2.0), spot(BUTTON * 1.5 + 2.0));
    let words = Rect::from_min_max(
        pos2(left + 9.0, head.top()),
        pos2(ear.left() - 4.0, head.bottom()),
    );
    let naming = st
        .take_lanes
        .naming
        .as_ref()
        .is_some_and(|x| x.0 == take.id);
    if naming {
        rename(ui, st, n, take, words, out);
    } else {
        let on = n.comp.iter().any(|x| x.take == take.id);
        let ink = if chosen || on { t.text } else { t.muted };
        let clipped = ui.painter_at(words.intersect(ui.clip_rect()));
        clipped.text(
            pos2(words.left(), y),
            Align2::LEFT_CENTER,
            &name,
            FontId::proportional(t.size(1)),
            ink,
        );
    }
    if r.double_clicked() {
        st.take_lanes.naming = Some((take.id.clone(), take.name.clone()));
    } else if r.clicked() || r.secondary_clicked() {
        choose(st, n, take);
    }
    r.on_hover_text(format!("{name} · double-click to rename"))
        .explains("takes.lanes")
        .context_menu(|ui| menu(ui, t, st, n, take, out));

    let heard = n.listening.as_ref() == Some(&take.id);
    let hint = if heard {
        "Listening to this take: back to what's on the track (L)"
    } else {
        "Listen to this take in place of what's on the track (L)"
    };
    if button(
        ui,
        t,
        ear,
        heard,
        &format!("{name} listen"),
        hint,
        "takes.listen",
        headphones,
    ) {
        out.push(listen(n, (!heard).then_some(&take.id)));
    }
    let range = st
        .range
        .as_ref()
        .filter(|_| is_chosen(st, n, take) || on_track(st, n));
    let hint = if range.is_some() {
        "Put the selected stretch of this take on the track (U)"
    } else {
        "Put all of this take on the track; drag along it first for a part"
    };
    if button(
        ui,
        t,
        up,
        false,
        &format!("{name} use"),
        hint,
        "takes.use",
        arrow_up,
    ) {
        use_take(n, take, range, out);
    }
}

/// The time selection is this track's, and no other's.
fn on_track(st: &EditState, n: &NodeView) -> bool {
    let r = st.range.as_ref();
    r.is_some_and(|r| r.first == n.id && r.last == n.id)
}

fn rename(
    ui: &mut egui::Ui,
    st: &mut EditState,
    n: &NodeView,
    take: &Take,
    at: Rect,
    out: &mut Vec<String>,
) {
    let Some((_, name)) = &mut st.take_lanes.naming else {
        return;
    };
    let id = ui.scope_id().with("take name");
    let field = Rect::from_center_size(at.center(), vec2(at.width(), 22.0));
    let r = ui.put(field, egui::TextEdit::singleline(name).id(id));
    if r.lost_focus() {
        let name = name.trim().to_owned();
        let kept = !ui.input(|i| i.key_pressed(egui::Key::Escape));
        if kept && !name.is_empty() && name != take.name {
            let track = quote(&n.id);
            out.push(format!("take.rename {track} {} {}", take.id, quote(&name)));
        }
        st.take_lanes.naming = None;
    } else if !r.has_focus() {
        r.request_focus();
    }
}

#[allow(clippy::too_many_arguments)]
fn button(
    ui: &mut egui::Ui,
    t: &Theme,
    r: Rect,
    on: bool,
    label: &str,
    hint: &str,
    topic: &str,
    sign: fn(&egui::Painter, Pos2, Color32),
) -> bool {
    let b = ui
        .interact(r, ui.scope_id().with(label), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    b.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let b = b.on_hover_text(hint).explains(topic);
    let box_ = r.shrink(2.0);
    let ink = match (on, b.hovered()) {
        (true, _) => {
            ui.painter()
                .rect_filled(box_, CornerRadius::same(3), t.accent);
            t.bg
        }
        (false, true) => {
            ui.painter()
                .rect_filled(box_, CornerRadius::same(3), t.raise);
            t.text
        }
        _ => t.muted,
    };
    sign(ui.painter(), r.center(), ink);
    b.clicked()
}

fn arrow_up(p: &egui::Painter, c: Pos2, ink: Color32) {
    let head = vec![
        pos2(c.x, c.y - 5.5),
        pos2(c.x + 4.5, c.y),
        pos2(c.x - 4.5, c.y),
    ];
    p.add(egui::Shape::convex_polygon(head, ink, Stroke::NONE));
    p.line_segment(
        [pos2(c.x, c.y), pos2(c.x, c.y + 5.0)],
        Stroke::new(2.0, ink),
    );
}

fn headphones(p: &egui::Painter, c: Pos2, ink: Color32) {
    let r = 5.0;
    let band = (0..=14).map(|k| {
        let a = std::f32::consts::PI * (1.0 + k as f32 / 14.0);
        pos2(c.x + r * a.cos(), c.y + 1.0 + r * a.sin())
    });
    p.add(egui::Shape::line(band.collect(), Stroke::new(1.5, ink)));
    for x in [c.x - r, c.x + r] {
        let ear = Rect::from_center_size(pos2(x, c.y + 3.0), vec2(3.5, 5.5));
        p.rect_filled(ear, CornerRadius::same(1), ink);
    }
}

/// The count in a track's header, which opens and folds its lanes; with Alt
/// those of every track.
pub(crate) fn count(
    ui: &mut egui::Ui,
    t: &Theme,
    view: &SongView,
    lanes: &mut TakeLanes,
    n: &NodeView,
    short: bool,
) {
    if n.takes.is_empty() {
        return;
    }
    let open = lanes.is_open(n);
    let many = n.takes.len();
    let word = match (short, many) {
        (true, _) => String::new(),
        (_, 1) => " take".into(),
        _ => " takes".into(),
    };
    let text = format!("{many}{word} {}", if open { "▾" } else { "▸" });
    let label = egui::RichText::new(text).size(t.size(0)).color(t.muted);
    let r = ui.add(
        egui::Label::new(label)
            .selectable(false)
            .sense(Sense::click()),
    );
    r.widget_info(|| {
        let label = format!("{} takes", n.name);
        egui::WidgetInfo::selected(egui::Role::Button, true, open, label)
    });
    let r = r
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open or fold this track's takes; Alt-click for every track")
        .explains("takes.lanes");
    if !r.clicked() {
        return;
    }
    let every = ui.input(|i| i.modifiers.alt);
    let these = view
        .nodes
        .iter()
        .filter(|m| m.id == n.id || (every && !m.takes.is_empty()));
    for m in these {
        if open {
            lanes.open.remove(&m.id);
        } else {
            lanes.open.insert(m.id.clone());
        }
    }
}

/// Over a track that plays a take in place of what's on it: dimmed, and
/// saying so, with the way back.
pub(crate) fn listening(
    ui: &mut egui::Ui,
    t: &Theme,
    n: &NodeView,
    lane: Rect,
    out: &mut Vec<String>,
) {
    let heard = n.listening.as_ref();
    let Some(take) = heard.and_then(|id| n.takes.iter().find(|t| t.id == *id)) else {
        return;
    };
    let p = ui.painter_at(lane);
    p.rect_filled(lane, CornerRadius::ZERO, t.bg.gamma_multiply(0.62));
    let said = format!("Listening to {} ✕", bl_privacy::redact(&take.name));
    let text = p.layout_no_wrap(said, FontId::proportional(t.size(1)), t.text);
    let at = pos2(lane.left() + 10.0, lane.center().y - text.size().y / 2.0);
    let chip = Rect::from_min_size(at, text.size()).expand2(vec2(7.0, 4.0));
    let b = ui
        .interact(
            chip.intersect(lane),
            ui.scope_id().with(("listening", &n.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Back to what's on the track (L)")
        .explains("takes.listen");
    p.rect_filled(chip, CornerRadius::same(4), t.raise);
    let edge = Stroke::new(1.0, t.accent);
    p.rect_stroke(chip, CornerRadius::same(4), edge, egui::StrokeKind::Inside);
    p.galley(at, text, t.text);
    if b.clicked() {
        out.push(listen(n, None));
    }
}
