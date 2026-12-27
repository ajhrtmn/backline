//! The Pencil on a wave (M6 piece 16): close enough in that it's a line
//! through its samples, a stroke draws over a click, smooths it, or puts the
//! recording back. A stroke is one command when it's let go, so what it will
//! do shows first; a plain tap does the same to the samples under it.

use crate::edit::{model, ClipHit};
use crate::explain::Explains;
use crate::theme::Theme;
use crate::waves::Strip;
use bl_edit::{lanes, Timeline};
use bl_web::SongView;
use egui::{pos2, CornerRadius, Pos2, Rect, Shape, Stroke as Line};
use std::collections::BTreeMap;

/// Most points one drawing leaves: a command has to hold them.
const MOST: usize = 200;
/// How closely they follow the hand: less than anyone can see or hear.
const NEAR: f64 = 0.0005;
/// How far a tap reaches each way (points), to smooth or put back.
const TAP: f32 = 6.0;

/// What the Pencil does to a wave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Does {
    #[default]
    Draw,
    Smooth,
    PutBack,
}

impl Does {
    const ALL: [Does; 3] = [Does::Draw, Does::Smooth, Does::PutBack];

    fn name(self) -> &'static str {
        match self {
            Does::Draw => "Draw over",
            Does::Smooth => "Smooth",
            Does::PutBack => "Put back",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Does::Draw => "Draw the wave as it should be",
            Does::Smooth => "Swipe over a click: it's filled in from the sound on both sides",
            Does::PutBack => "Swipe over what you drew: the recording plays there again",
        }
    }
}

/// A stroke under way.
#[derive(Debug, Clone)]
struct Stroke {
    hit: ClipHit,
    strip: Strip,
    /// Song sample to level, as it's drawn: with the clip's gain in it.
    drawn: BTreeMap<i64, f32>,
    last: (i64, f32),
}

#[derive(Debug, Clone, Default)]
pub struct Clicks {
    pub does: Does,
    stroke: Option<Stroke>,
}

impl Stroke {
    fn new(hit: ClipHit, strip: Strip, p: Pos2, tl: &Timeline, left: f32) -> Stroke {
        let mut s = Stroke {
            hit,
            strip,
            drawn: BTreeMap::new(),
            last: (0, 0.0),
        };
        s.last = s.place(p, tl, left);
        s.drawn.insert(s.last.0, s.last.1);
        s
    }

    /// The nearest sample of the clip and the level there.
    fn place(&self, p: Pos2, tl: &Timeline, left: f32) -> (i64, f32) {
        let c = &self.hit.clip;
        let near = tl.sample_at(f64::from(p.x - left)).round() as i64;
        let at = near.clamp(c.start, (c.end() - 1).max(c.start));
        (at, self.strip.level(p.y))
    }

    /// The hand is here now: a straight line from where it was, over what
    /// was drawn there before.
    fn to(&mut self, p: Pos2, tl: &Timeline, left: f32) {
        let (a, b) = (self.last, self.place(p, tl, left));
        let long = (b.0 - a.0).abs();
        let way = (b.0 - a.0).signum();
        for k in 1..=long {
            let v = a.1 + (b.1 - a.1) * k as f32 / long as f32;
            self.drawn.insert(a.0 + way * k, v);
        }
        self.drawn.insert(b.0, b.1);
        self.last = b;
    }

    /// The song samples it goes over, the last one not counted.
    fn span(&self, tl: &Timeline) -> (i64, i64) {
        let first = self.drawn.keys().next().copied().unwrap_or(0);
        let last = self.drawn.keys().next_back().copied().unwrap_or(0);
        if first < last {
            return (first, last + 1);
        }
        let reach = (f64::from(TAP) * tl.samples_per_px).ceil().max(1.0) as i64;
        let c = &self.hit.clip;
        let from = (first - reach).max(c.start);
        (from, (last + reach + 1).min(c.end()).max(from + 1))
    }

    fn command(&self, does: Does, tl: &Timeline) -> Option<String> {
        let id = &self.hit.clip.id;
        let (from, to) = self.span(tl);
        match does {
            Does::Smooth => return Some(format!("clip.smooth {id} {from} {to}")),
            Does::PutBack if self.hit.clip.patches.is_empty() => return None,
            Does::PutBack => return Some(format!("clip.patch {id} off {from} {to}")),
            Does::Draw => {}
        }
        let c = model(&self.hit.clip);
        let line: Vec<(f64, f64)> = self
            .drawn
            .iter()
            .filter_map(|(&at, &v)| {
                // As it is before the clip's gain; where that's silence,
                // nothing says what was meant.
                let gain = c.gain_at(at - c.start);
                (gain > 1e-4).then(|| (at as f64, (f64::from(v) / gain).clamp(-1.0, 1.0)))
            })
            .collect();
        let kept = lanes::thinned(&line, NEAR, MOST);
        let points: Vec<String> = kept
            .iter()
            .filter_map(|&k| line.get(k))
            .map(|(at, v)| format!("{at}={v:.5}"))
            .collect();
        let channel = match self.strip.channel {
            Some(0) => " --channel left",
            Some(_) => " --channel right",
            None => "",
        };
        (!points.is_empty()).then(|| format!("clip.patch {id} {}{channel}", points.join(",")))
    }

    fn draw(&self, does: Does, p: &egui::Painter, t: &Theme, tl: &Timeline, left: f32) {
        let x = |s: f64| left + tl.x_of(s) as f32;
        if does == Does::Draw {
            let line: Vec<Pos2> = self
                .drawn
                .iter()
                .map(|(&at, &v)| pos2(x(at as f64), self.strip.y(v)))
                .collect();
            for at in line.iter().take(1).chain(line.last()) {
                p.circle_filled(*at, 3.0, t.accent_bright);
            }
            p.add(Shape::line(line, Line::new(2.0, t.accent_bright)));
            return;
        }
        let (from, to) = self.span(tl);
        let r = Rect::from_x_y_ranges(
            x(from as f64 - 0.5)..=x(to as f64 - 0.5),
            self.hit.rect.y_range(),
        );
        p.rect_filled(r, CornerRadius::ZERO, t.accent.gamma_multiply(0.25));
        for x in [r.left(), r.right()] {
            p.vline(x, r.y_range(), Line::new(1.0, t.accent_bright));
        }
    }
}

impl Clicks {
    /// The Pencil over the lanes. `under` is the clip there, if its wave is
    /// close enough to draw on, and the strip of it. Whether it has the
    /// pointer; and the clip a stroke was let go on.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn stroke(
        &mut self,
        ui: &egui::Ui,
        t: &Theme,
        painter: &egui::Painter,
        (tl, left): (&Timeline, f32),
        resp: &egui::Response,
        under: &dyn Fn(Pos2) -> Option<(ClipHit, Strip)>,
        out: &mut Vec<String>,
    ) -> (bool, Option<ClipHit>) {
        use egui::PointerButton::Primary;
        let p = resp.interact_pointer_pos();
        let press = ui.input(|i| i.pointer.press_origin()).or(p);
        if resp.drag_started_by(Primary) || resp.clicked_by(Primary) {
            let on = press.and_then(|p| Some((under(p)?, p)));
            self.stroke = on.map(|((hit, strip), p)| Stroke::new(hit, strip, p, tl, left));
        }
        let Some(s) = &mut self.stroke else {
            return (false, None);
        };
        if let Some(p) = p {
            // Every place the hand was since the last frame, not only the
            // last one.
            let moved = ui.input(|i| {
                let at = |e: &egui::Event| match e {
                    egui::Event::PointerMoved(p) => Some(*p),
                    _ => None,
                };
                i.events.iter().filter_map(at).collect::<Vec<_>>()
            });
            if !resp.clicked_by(Primary) {
                for p in moved.into_iter().chain([p]) {
                    s.to(p, tl, left);
                }
            }
        }
        s.draw(self.does, painter, t, tl, left);
        let done = resp.clicked_by(Primary) || resp.drag_stopped();
        if !done && ui.input(|i| i.pointer.any_down()) {
            return (true, None);
        }
        let s = self.stroke.take();
        let hit = s.map(|s| {
            out.extend(s.command(self.does, tl).filter(|_| done));
            s.hit
        });
        (true, hit)
    }

    /// The button's words, by the tools, or only one.
    pub(crate) fn word(&self, room: bool) -> String {
        match room {
            true => format!("On a wave: {} ▾", self.does.name()),
            false => "Wave ▾".into(),
        }
    }

    pub(crate) fn menu(&mut self, ui: &mut egui::Ui, room: bool) {
        ui.menu_button(self.word(room), |ui| self.choices(ui))
            .response
            .explains("edit.pencil");
    }

    pub(crate) fn choices(&mut self, ui: &mut egui::Ui) {
        for d in Does::ALL {
            let r = ui
                .selectable_label(self.does == d, d.name())
                .on_hover_text(d.says());
            if r.clicked() {
                self.does = d;
                ui.close();
            }
        }
        ui.weak("Zoom in until the wave is a line");
    }
}

/// In a clip's menu: smooth what's selected of it, and put it all back.
pub(crate) fn menu(
    ui: &mut egui::Ui,
    view: &SongView,
    id: &str,
    out: &mut Vec<String>,
    range: Option<(i64, i64)>,
) {
    let all = view.nodes.iter().flat_map(|n| &n.clips);
    let Some(c) = all.into_iter().find(|c| c.id == id) else {
        return;
    };
    let within = range.map(|(a, b)| (a.max(c.start), b.min(c.end())));
    let within = within.filter(|(a, b)| a < b && b - a <= i64::from(view.sample_rate));
    if let Some((from, to)) = within {
        if ui
            .button("Smooth the click in the selection")
            .on_hover_text("Fills it in from the sound on both sides; the file stays as it is")
            .explains("edit.pencil")
            .clicked()
        {
            out.push(format!("clip.smooth {id} {from} {to}"));
            ui.close();
        }
    }
    if !c.patches.is_empty()
        && ui
            .button("Put drawn-out clicks back")
            .on_hover_text("Play the recording again as it was made")
            .explains("edit.pencil")
            .clicked()
    {
        out.push(format!("clip.patch {id} off"));
        ui.close();
    }
}
