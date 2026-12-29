//! The look, from design/tokens.json (never literal values in view code),
//! applied to egui: colours, type, spacing, corner radii and the three
//! typefaces.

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
    pub tracks: Vec<Color32>,
    pub sizes: Vec<f32>,
    pub space: Vec<f32>,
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

impl Theme {
    pub fn from_tokens() -> Self {
        let t: serde_json::Value =
            serde_json::from_str(TOKENS).expect("design/tokens.json is valid JSON");
        let c = |k: &str| hex(t["color"][k].as_str().unwrap_or("#ff00ff"));
        let nums = |k: &str| -> Vec<f32> {
            t[k].as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_f64())
                        .map(|v| v as f32)
                        .collect()
                })
                .unwrap_or_default()
        };
        let tracks = t["band"]
            .as_object()
            .map(|m| m.values().filter_map(|v| v.as_str()).map(hex).collect())
            .unwrap_or_else(|| vec![c("accent")]);
        let cap = |k: &str| {
            let c = |i: usize| hex(t["faderCap"][k][i].as_str().unwrap_or("#ff00ff"));
            crate::cap::Colours {
                body: c(0),
                shade: c(1),
                line: c(2),
            }
        };
        Theme {
            look: Default::default(),
            silver: cap("silver"),
            cream_cap: cap("cream"),
            own: c("accent"),
            bg: c("bg"),
            panel: c("panel"),
            raise: c("raise"),
            line: c("line"),
            text: c("text"),
            muted: c("muted"),
            signal: c("signal"),
            clip: c("clip"),
            solo: c("solo"),
            frozen: c("frozen"),
            modulation: c("mod"),
            accent_deep: c("accentDeep"),
            accent_dim: c("accentDim"),
            accent: c("accent"),
            accent_bright: c("accentBright"),
            tracks,
            sizes: t["type"]["sizes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_f64())
                        .map(|v| v as f32)
                        .collect()
                })
                .unwrap_or_default(),
            cap: [
                t["size"]["faderCap"][0].as_f64().unwrap_or(36.0) as f32,
                t["size"]["faderCap"][1].as_f64().unwrap_or(22.0) as f32,
            ],
            slot: t["stroke"]["faderSlot"].as_f64().unwrap_or(4.0) as f32,
            space: nums("space"),
            radius: t["radius"]["control"].as_u64().unwrap_or(6) as u8,
        }
    }

    /// Type size by token index (0 = smallest).
    pub fn size(&self, i: usize) -> f32 {
        self.sizes.get(i).copied().unwrap_or(13.0)
    }

    pub fn gap(&self, i: usize) -> f32 {
        self.space.get(i).copied().unwrap_or(8.0)
    }

    pub fn track_colour(&self, index: usize) -> Color32 {
        self.tracks[index % self.tracks.len().max(1)]
    }

    /// Apply colours, spacing and fonts to egui.
    pub fn install(&self, ctx: &egui::Context) {
        ctx.set_fonts(fonts());
        let mut v = egui::Visuals::dark();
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
        ctx.set_visuals(v);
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
