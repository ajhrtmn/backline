//! The look, from design/tokens.json and the palette that's worn (never
//! literal values in view code), applied to egui: colours, type, spacing,
//! corner radii and the three typefaces.

use crate::palette::{Palette, KEYS, TRACKS};
use crate::sight::contrast;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use std::sync::Arc;

/// Colours and sizes the views draw with.
#[derive(Debug, Clone)]
pub struct Theme {
    pub bg: Color32,
    pub panel: Color32,
    pub raise: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub signal: Color32,
    pub clip: Color32,
    pub solo: Color32,
    pub frozen: Color32,
    /// Modulation: what moves a knob by itself (COL-02).
    pub modulation: Color32,
    pub accent_deep: Color32,
    pub accent_dim: Color32,
    pub accent: Color32,
    pub accent_bright: Color32,
    /// Track colours (the design system's band colours).
    pub tracks: [Color32; TRACKS],
    /// The accent's shades in each of those.
    pub tints: [Tints; TRACKS],
    pub sizes: [f32; 7],
    pub space: [f32; 6],
    pub radius: u8,
    /// Where a fader's cap is grabbed: width and height, whatever cap it is.
    pub cap: [f32; 2],
    /// Which cap, and its colour; those it has beside the accent's.
    pub look: crate::cap::Look,
    pub silver: crate::cap::Colours,
    pub cream_cap: crate::cap::Colours,
    /// The colour of the track that's drawn, for a cap in it.
    pub own: Color32,
    /// Fader rail (slot) width.
    pub slot: f32,
}

const TOKENS: &str = include_str!("../../../design/tokens.json");

fn hex(s: &str) -> Color32 {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The accent's four shades made from a track's colour, for its controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tints {
    pub own: Color32,
    pub deep: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub bright: Color32,
}

impl Tints {
    /// From the ground towards the words, so it works on a light theme too:
    /// the rail is nearest the ground, and what's grabbed stands out most.
    fn of(own: Color32, p: &Palette) -> Tints {
        let [ground, panel, raise, text] = ["bg", "panel", "raise", "text"].map(|k| p.get(k));
        let on_all = |c: Color32| {
            [ground, panel, raise]
                .iter()
                .all(|g| contrast(c, *g) >= 7.0)
        };
        let deep = own.lerp_to_gamma(ground, 0.74);
        // As much of the colour as can still be read.
        let first = |ok: &dyn Fn(Color32) -> bool| {
            let steps = (0..=20).map(|k| own.lerp_to_gamma(text, k as f32 / 20.0));
            steps.into_iter().find(|c| ok(*c)).unwrap_or(text)
        };
        let accent = first(&on_all);
        let far = own.lerp_to_gamma(text, 0.55);
        let bright = if on_all(far) && contrast(far, deep) >= 7.0 {
            far
        } else {
            first(&|c| on_all(c) && contrast(c, deep) >= 7.0)
        };
        // The filled part of a rail, and still the cap stands out on it.
        let dims = (0..=16).map(|k| own.lerp_to_gamma(ground, 0.42 + 0.02 * k as f32));
        let dim = dims.into_iter().find(|c| contrast(bright, *c) >= 3.0);
        Tints {
            own,
            deep,
            dim: dim.unwrap_or(deep),
            accent,
            bright,
        }
    }
}

impl Theme {
    pub fn from_tokens() -> Self {
        let t: serde_json::Value =
            serde_json::from_str(TOKENS).expect("design/tokens.json is valid JSON");
        fn nums<const N: usize>(v: &serde_json::Value, or: f32) -> [f32; N] {
            std::array::from_fn(|i| v[i].as_f64().map_or(or, |v| v as f32))
        }
        let p = &crate::palette::stock()[0].palette;
        let cap = |k: &str| {
            let c = |i: usize| hex(t["faderCap"][k][i].as_str().unwrap_or("#ff00ff"));
            crate::cap::Colours {
                body: c(0),
                shade: c(1),
                line: c(2),
            }
        };
        let none = Color32::PLACEHOLDER; // `wear` has them all
        let mut theme = Theme {
            look: Default::default(),
            silver: cap("silver"),
            cream_cap: cap("cream"),
            own: none,
            bg: none,
            panel: none,
            raise: none,
            line: none,
            text: none,
            muted: none,
            signal: none,
            clip: none,
            solo: none,
            frozen: none,
            modulation: none,
            accent_deep: none,
            accent_dim: none,
            accent: none,
            accent_bright: none,
            tracks: [none; TRACKS],
            tints: [Tints::of(none, p); TRACKS],
            sizes: nums(&t["type"]["sizes"], 13.0),
            cap: [
                t["size"]["faderCap"][0].as_f64().unwrap_or(36.0) as f32,
                t["size"]["faderCap"][1].as_f64().unwrap_or(22.0) as f32,
            ],
            slot: t["stroke"]["faderSlot"].as_f64().unwrap_or(4.0) as f32,
            space: nums(&t["space"], 8.0),
            radius: t["radius"]["control"].as_u64().unwrap_or(6) as u8,
        };
        theme.wear(p);
        theme
    }

    /// These colours from here on; sizes, faces and the cap stay.
    pub fn wear(&mut self, p: &Palette) {
        let places: [&mut Color32; KEYS.len()] = [
            &mut self.bg,
            &mut self.panel,
            &mut self.raise,
            &mut self.line,
            &mut self.text,
            &mut self.muted,
            &mut self.signal,
            &mut self.clip,
            &mut self.solo,
            &mut self.frozen,
            &mut self.modulation,
            &mut self.accent_deep,
            &mut self.accent_dim,
            &mut self.accent,
            &mut self.accent_bright,
        ];
        for (place, c) in places.into_iter().zip(p.colours) {
            *place = c;
        }
        self.own = self.accent;
        self.tracks = p.tracks;
        self.tints = p.tracks.map(|own| Tints::of(own, p));
    }

    /// The accent in these shades; gives the ones it had, to put back.
    pub fn tint(&mut self, to: Tints) -> Tints {
        let was = Tints {
            own: self.own,
            deep: self.accent_deep,
            dim: self.accent_dim,
            accent: self.accent,
            bright: self.accent_bright,
        };
        self.own = to.own;
        self.accent_deep = to.deep;
        self.accent_dim = to.dim;
        self.accent = to.accent;
        self.accent_bright = to.bright;
        was
    }

    /// Type size by token index (0 = smallest).
    pub fn size(&self, i: usize) -> f32 {
        self.sizes.get(i).copied().unwrap_or(13.0)
    }

    pub fn gap(&self, i: usize) -> f32 {
        self.space.get(i).copied().unwrap_or(8.0)
    }

    pub fn track_colour(&self, index: usize) -> Color32 {
        self.tracks[index % TRACKS]
    }

    pub fn track_tints(&self, index: usize) -> Tints {
        self.tints[index % TRACKS]
    }

    /// The typefaces, once; and the rest.
    pub fn install(&self, ctx: &egui::Context) {
        ctx.set_fonts(fonts());
        self.dress(ctx);
    }

    /// What egui draws by itself, in these colours.
    pub fn visuals(&self) -> egui::Visuals {
        let mut v = if crate::sight::light(self.bg) > 0.4 {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.bg;
        v.faint_bg_color = self.raise;
        v.override_text_color = Some(self.text);
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.accent_deep;
        v.selection.stroke = Stroke::new(1.0, self.accent_bright);
        v.window_stroke = Stroke::new(1.0, self.line);
        let r = CornerRadius::same(self.radius);
        for (w, fill, stroke) in [
            (&mut v.widgets.noninteractive, self.panel, self.line),
            (&mut v.widgets.inactive, self.raise, self.line),
            (&mut v.widgets.hovered, self.raise, self.muted),
            (&mut v.widgets.active, self.accent_deep, self.accent),
            (&mut v.widgets.open, self.raise, self.accent_dim),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, stroke);
            w.corner_radius = r;
        }
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);
        v.widgets.active.fg_stroke = Stroke::new(1.0, self.accent_bright);
        v
    }

    /// Colours and spacing, whenever they change.
    pub fn dress(&self, ctx: &egui::Context) {
        ctx.all_styles_mut(|s| s.visuals = self.visuals());
        // Ctrl/Cmd with + and - zoom the song; egui would make every word
        // and button in the window larger with it.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = egui::vec2(self.gap(1), self.gap(0));
            s.spacing.button_padding = egui::vec2(self.gap(1), self.gap(0) * 0.75);
            s.visuals.widgets.noninteractive.bg_stroke.color = self.line;
            use egui::{FontId, TextStyle};
            s.text_styles = [
                (
                    TextStyle::Small,
                    FontId::new(self.size(0), FontFamily::Proportional),
                ),
                (
                    TextStyle::Body,
                    FontId::new(self.size(3), FontFamily::Proportional),
                ),
                (
                    TextStyle::Button,
                    FontId::new(self.size(3), FontFamily::Proportional),
                ),
                (
                    TextStyle::Monospace,
                    FontId::new(self.size(2), FontFamily::Monospace),
                ),
                (TextStyle::Heading, FontId::new(self.size(5), display())),
            ]
            .into();
        });
    }
}

/// The display face (the wordmark and headings).
pub fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add(
        &mut f,
        "inter",
        include_bytes!("../../../design/fonts/inter-400.ttf"),
    );
    add(
        &mut f,
        "mono",
        include_bytes!("../../../design/fonts/jetbrains-mono-400.ttf"),
    );
    add(
        &mut f,
        "cinzel",
        include_bytes!("../../../design/fonts/cinzel-600.ttf"),
    );
    // Arrows, dots and stars the three don't have (scripts/gen_symbols.py).
    add(&mut f, "symbols", include_bytes!("../assets/symbols.ttf"));
    for (family, name) in [
        (FontFamily::Proportional, "inter"),
        (FontFamily::Monospace, "mono"),
    ] {
        let list = f.families.entry(family).or_default();
        list.insert(0, name.into());
        list.insert(1, "symbols".into());
    }
    f.families.insert(
        display(),
        vec!["cinzel".into(), "inter".into(), "symbols".into()],
    );
    f
}

#[cfg(test)]
mod colour_tests {
    use super::*;
    use crate::palette::stock;
    use crate::sight::light;

    /// BL-ACC-01 and BL-ACC-02 hold for a track's own shades, in all themes.
    #[test]
    fn controls_in_a_tracks_colour_can_be_read_and_stand_out() {
        for s in stock() {
            let mut t = Theme::from_tokens();
            t.wear(&s.palette);
            for i in 0..TRACKS {
                let c = t.track_tints(i);
                let who = format!("{} {i} {c:?}", s.name);
                for ground in [t.bg, t.panel, t.raise] {
                    assert!(contrast(c.accent, ground) >= 7.0, "{who}");
                    assert!(contrast(c.bright, ground) >= 7.0, "{who}");
                }
                assert!(contrast(c.bright, c.deep) >= 7.0, "{who}");
                assert!(contrast(c.bright, c.dim) >= 3.0, "{who}");
                let steps = [c.deep, c.dim, c.bright].map(light);
                let one_way = steps.is_sorted() || steps.is_sorted_by(|a, b| a >= b);
                assert!(one_way, "{who}");
            }
        }
    }

    #[test]
    fn a_tint_is_put_back_and_a_palette_wears_whole() {
        let mut t = Theme::from_tokens();
        let was = t.clone();
        let kept = t.tint(t.track_tints(3));
        assert_eq!(t.own, t.tracks[3]);
        assert_ne!(t.accent, was.accent);
        t.tint(kept);
        assert_eq!(format!("{t:?}"), format!("{was:?}"));
        for s in stock().iter().rev() {
            t.wear(&s.palette);
            assert_eq!(
                (t.bg, t.accent_bright),
                (s.palette.colours[0], s.palette.colours[14])
            );
        }
        assert_eq!(format!("{t:?}"), format!("{was:?}"), "Orchid came last");
    }

    /// It's cloned for every strip that's drawn.
    #[test]
    fn a_theme_is_small() {
        assert!(std::mem::size_of::<Theme>() <= 512);
        assert!(!std::mem::needs_drop::<Theme>());
    }
}

#[cfg(test)]
mod symbol_tests {
    use super::*;

    /// Text the GUI can show: this crate's code and the messages of the
    /// crates under it (not comments, not tests), and the explainers.
    fn shown() -> Vec<(String, String)> {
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
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut all = Vec::new();
        for dir in [
            "crates/bl-webui/src",
            "crates/bl-web/src",
            "crates/bl-commands/src",
            "crates/bl-dsp/src",
            "crates/bl-model/src",
            "crates/bl-library/src",
            "crates/bl-templates/src",
            "content/explainers",
        ] {
            files(&root.join(dir), &mut all);
        }
        all.into_iter()
            .filter(|p| !p.to_string_lossy().contains("_tests") && !p.ends_with("README.md"))
            .map(|p| {
                let text = std::fs::read_to_string(&p).unwrap();
                let code = text.split("#[cfg(test)]").next().unwrap();
                let kept = code
                    .lines()
                    .map(|l| l.split("// ").next().unwrap())
                    .filter(|l| !l.trim_start().starts_with("//"))
                    .collect::<Vec<_>>()
                    .join("\n");
                (p.display().to_string(), kept)
            })
            .collect()
    }

    /// The desktop app has only the fonts we give it: anything else is an
    /// empty box. Draw a missing one in scripts/gen_symbols.py.
    #[test]
    fn every_symbol_the_gui_writes_can_be_drawn_without_other_fonts() {
        let ctx = egui::Context::default();
        Theme::from_tokens().install(&ctx);
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let mut seen = std::collections::BTreeSet::new();
        for (file, text) in shown() {
            for c in text.chars().filter(|c| !c.is_ascii() && !c.is_control()) {
                for family in [FontFamily::Proportional, FontFamily::Monospace, display()] {
                    let font = egui::FontId::new(14.0, family);
                    assert!(
                        ctx.fonts_mut(|f| f.has_glyph(&font, c)),
                        "{file}: {c:?} (U+{:04X}) in {:?}",
                        c as u32,
                        font.family
                    );
                }
                seen.insert(c);
            }
        }
        assert!(seen.contains(&'●') && seen.contains(&'▾'), "{seen:?}");
    }
}
