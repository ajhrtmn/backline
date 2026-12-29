//! The caps a fader can have (docs/milestones/M6b-ux.md, "a fader cap that
//! says precision"): seven, and a colour, chosen once for every fader. All
//! are grabbed in the same place, which is bigger than any of them, and all
//! have one line at the exact level. A fader lying down has the same cap.

use crate::theme::Theme;
use egui::{
    pos2, vec2, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Cap {
    /// Its tip is the level.
    #[default]
    Pointer,
    Needle,
    /// Hollow: the scale shows through.
    Window,
    /// Tall and narrow, as on a desk.
    Grip,
    Line,
    /// Wide, with a dip for a finger.
    Console,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Tint {
    /// The theme's accent.
    #[default]
    Theme,
    Silver,
    Cream,
    /// The track's own colour.
    Track,
}

/// What every fader looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Look {
    pub cap: Cap,
    pub tint: Tint,
}

impl Cap {
    pub const ALL: [Cap; 7] = [
        Cap::Pointer,
        Cap::Needle,
        Cap::Window,
        Cap::Grip,
        Cap::Line,
        Cap::Console,
        Cap::Round,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cap::Pointer => "Pointer",
            Cap::Needle => "Needle",
            Cap::Window => "Window",
            Cap::Grip => "Grip",
            Cap::Line => "Line",
            Cap::Console => "Console",
            Cap::Round => "Round",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        let named = |c: &Cap| c.name().eq_ignore_ascii_case(s.trim());
        Cap::ALL.into_iter().find(named)
    }
}

impl Tint {
    pub const ALL: [Tint; 4] = [Tint::Theme, Tint::Silver, Tint::Cream, Tint::Track];

    pub fn name(self) -> &'static str {
        match self {
            Tint::Theme => "Theme",
            Tint::Silver => "Silver",
            Tint::Cream => "Cream",
            Tint::Track => "Track",
        }
    }

    pub fn parse(s: &str) -> Option<Tint> {
        // Its name while there was one theme.
        if s.trim().eq_ignore_ascii_case("orchid") {
            return Some(Tint::Theme);
        }
        let named = |c: &Tint| c.name().eq_ignore_ascii_case(s.trim());
        Tint::ALL.into_iter().find(named)
    }
}

/// The colours of a cap: what's grabbed, its dip, and the line in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colours {
    pub body: Color32,
    pub shade: Color32,
    pub line: Color32,
}

/// How far a cap's line reaches from the middle, to the scale and the meter.
pub const REACH: f32 = 17.0;

fn colours(t: &Theme, hot: bool) -> Colours {
    let mut c = match t.look.tint {
        Tint::Theme => Colours {
            body: t.accent_bright,
            shade: t.accent.lerp_to_gamma(t.accent_bright, 0.35),
            line: t.accent_deep,
        },
        Tint::Silver => t.silver,
        Tint::Cream => t.cream_cap,
        Tint::Track => Colours {
            body: t.own.lerp_to_gamma(t.text, 0.35),
            shade: t.own,
            line: t.own.lerp_to_gamma(t.bg, 0.8),
        },
    };
    if hot {
        c.body = c.body.lerp_to_gamma(Color32::WHITE, 0.35);
    }
    c
}

/// Light at both ends and darker in the middle, where a finger lies.
fn dip(g: &Painter, r: Rect, round: u8, c: Colours, lying: bool) {
    g.rect_filled(r, CornerRadius::same(round), c.body);
    let r = r.shrink(1.0);
    let mut mesh = Mesh::default();
    let stops = [(0.0, c.body), (0.5, c.shade), (1.0, c.body)];
    for (k, (at, colour)) in stops.into_iter().enumerate() {
        let (a, b) = if lying {
            let x = r.left() + at * r.width();
            (pos2(x, r.top()), pos2(x, r.bottom()))
        } else {
            let y = r.top() + at * r.height();
            (pos2(r.left(), y), pos2(r.right(), y))
        };
        mesh.colored_vertex(a, colour);
        mesh.colored_vertex(b, colour);
        if k > 0 {
            let i = 2 * k as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    g.add(Shape::mesh(mesh));
}

/// The cap with its level at `at`: on a fader that stands, or a small one
/// lying down. `hot`: a pointer is over it, or a hand on it. Gives the room
/// its body takes.
pub fn draw(g: &Painter, t: &Theme, at: Pos2, lying: bool, hot: bool, focused: bool) -> Rect {
    let c = colours(t, hot);
    // Its size with the level across it; lying down it's turned, and smaller.
    let (across, along, round) = match (t.look.cap, lying) {
        (Cap::Pointer, false) => (27.0, 17.0, 0),
        (Cap::Pointer, true) => (19.0, 13.0, 0),
        (Cap::Needle, false) => (28.0, 11.0, 3),
        (Cap::Needle, true) => (18.0, 7.0, 2),
        (Cap::Window, false) => (32.0, 21.0, 5),
        (Cap::Window, true) => (18.0, 13.0, 4),
        (Cap::Grip, false) => (20.0, 33.0, 4),
        (Cap::Grip, true) => (14.0, 21.0, 3),
        (Cap::Line, false) => (2.0 * REACH + 8.0, 9.0, 4),
        (Cap::Line, true) => (23.0, 7.0, 3),
        (Cap::Console, false) => (34.0, 17.0, 3),
        (Cap::Console, true) => (20.0, 13.0, 2),
        (Cap::Round, false) => (23.0, 23.0, 12),
        (Cap::Round, true) => (17.0, 17.0, 9),
    };
    let size = if lying {
        vec2(along, across)
    } else {
        vec2(across, along)
    };
    let r = Rect::from_center_size(at, size);
    let shadow = Color32::from_black_alpha(140);
    let corners = CornerRadius::same(round);
    // Its line, from one side to the other: out to the scale and the meter
    // where it stands between them.
    let line = |from: f32, to: f32, colour: Color32| {
        let ends = if lying {
            [at + vec2(0.0, from), at + vec2(0.0, to)]
        } else {
            [at + vec2(from, 0.0), at + vec2(to, 0.0)]
        };
        g.line_segment(ends, Stroke::new(1.0, colour));
    };
    let half = across / 2.0;
    if !lying && t.look.cap != Cap::Pointer {
        line(-REACH, REACH, c.body);
    }
    match t.look.cap {
        Cap::Pointer => {
            let (l, w) = (half, along / 2.0);
            // Its tip on the scale's side; lying down, on the side with the
            // mark at 0 dB.
            let point = |x: f32, y: f32| {
                if lying {
                    at + vec2(y, -x)
                } else {
                    at + vec2(x, y)
                }
            };
            let tip = -l + across * 0.36;
            let shape = [(-l, 0.0), (tip, -w), (l, -w), (l, w), (tip, w)];
            let points = |by: f32| shape.map(|(x, y)| point(x, y) + vec2(0.0, by)).to_vec();
            g.add(Shape::convex_polygon(points(2.0), shadow, Stroke::NONE));
            g.add(Shape::convex_polygon(points(0.0), c.body, Stroke::NONE));
            if !lying {
                line(-REACH - 2.0, -l, c.body);
            }
        }
        Cap::Window => {
            g.rect_filled(r, corners, t.bg.gamma_multiply(0.35));
            g.rect_stroke(r, corners, Stroke::new(2.0, c.body), StrokeKind::Inside);
            line(-half + 2.0, half - 2.0, t.text);
        }
        Cap::Line => {
            line(-half + 4.0, half - 4.0, c.body);
            for end in [-half + along / 2.0, half - along / 2.0] {
                let dot = if lying {
                    vec2(0.0, end)
                } else {
                    vec2(end, 0.0)
                };
                g.circle_filled(at + dot + vec2(0.0, 1.0), along / 2.0, shadow);
                g.circle_filled(at + dot, along / 2.0, c.body);
            }
        }
        Cap::Grip | Cap::Console => {
            g.rect_filled(r.translate(vec2(0.0, 2.0)), corners, shadow);
            dip(g, r, round, c, lying);
        }
        Cap::Needle | Cap::Round => {
            g.rect_filled(r.translate(vec2(0.0, 2.0)), corners, shadow);
            g.rect_filled(r, corners, c.body);
        }
    }
    if !matches!(t.look.cap, Cap::Window | Cap::Line) {
        line(-half, half, c.line);
    }
    if focused {
        let ring = Stroke::new(2.0, t.text);
        g.rect_stroke(
            r.expand(2.0),
            CornerRadius::same(3),
            ring,
            StrokeKind::Outside,
        );
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_has_a_name_that_finds_it() {
        for c in Cap::ALL {
            assert_eq!(Cap::parse(&c.name().to_lowercase()), Some(c));
        }
        for t in Tint::ALL {
            assert_eq!(Tint::parse(&format!(" {} ", t.name())), Some(t));
        }
        assert_eq!(Tint::parse("orchid"), Some(Tint::Theme), "as saved before");
        assert_eq!((Cap::parse("today"), Tint::parse("")), (None, None));
        assert_eq!(
            (Look::default().cap, Look::default().tint),
            (Cap::Pointer, Tint::Theme)
        );
    }

    /// BL-ACC-02: what you grab is lighter than what it moves along; and its
    /// line is told from it by lightness, not hue alone.
    #[test]
    fn every_colour_stands_out_from_the_rail_and_its_own_line() {
        let light = |c: Color32| {
            let part = |v: u8| (f32::from(v) / 255.0).powf(2.2);
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let ratio = |a: Color32, b: Color32| (light(a) + 0.05) / (light(b) + 0.05);
        let mut t = Theme::from_tokens();
        let tracks: Vec<Color32> = (0..12).map(|i| t.track_colour(i)).collect();
        for tint in Tint::ALL {
            t.look.tint = tint;
            for own in &tracks {
                t.own = *own;
                let c = colours(&t, false);
                for dark in [t.accent_deep, t.accent_dim, c.line] {
                    assert!(ratio(c.body, dark) > 3.0, "{tint:?} {own:?} {dark:?}");
                }
            }
        }
    }

    /// All of it is where a hand takes hold.
    #[test]
    fn none_is_bigger_than_the_place_it_is_grabbed_in() {
        let ctx = egui::Context::default();
        for cap in Cap::ALL {
            for lying in [false, true] {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let mut t = Theme::from_tokens();
                    t.look.cap = cap;
                    let g = ui.ctx().layer_painter(egui::LayerId::background());
                    let r = draw(&g, &t, pos2(50.0, 50.0), lying, true, true);
                    let most = if lying {
                        vec2(24.0, 24.0)
                    } else {
                        vec2(44.0, 44.0)
                    };
                    assert!(r.width() <= most.x && r.height() <= most.y, "{cap:?} {r:?}");
                });
                out.textures_delta.clear();
            }
        }
    }
}
