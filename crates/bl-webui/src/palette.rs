//! A theme's colours: the eight Backline has (design/themes.json, and
//! design/tokens.json for Orchid), and what every set of colours has to be
//! good for, wherever it comes from (docs/design/backline-rules.md, "Themes").

use crate::sight::{apart, contrast, light};
use egui::Color32;
use std::sync::OnceLock;

/// How many colours tracks and clips have.
pub const TRACKS: usize = 6;
/// What the colours are called, in design/tokens.json and in a look's file.
pub const KEYS: [&str; 15] = [
    "bg",
    "panel",
    "raise",
    "line",
    "text",
    "muted",
    "signal",
    "clip",
    "solo",
    "frozen",
    "mod",
    "accentDeep",
    "accentDim",
    "accent",
    "accentBright",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// In the order of [`KEYS`].
    pub colours: [Color32; KEYS.len()],
    pub tracks: [Color32; TRACKS],
}

/// One of ours.
pub struct Stock {
    pub name: String,
    pub about: String,
    pub palette: Palette,
}

/// "#E879F9". Anything else is `None`.
pub fn hex(s: &str) -> Option<Color32> {
    let digits = s.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(digits, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// Ours, Orchid first. The files are built in, and a test reads them all.
pub fn stock() -> &'static [Stock] {
    static STOCK: OnceLock<Vec<Stock>> = OnceLock::new();
    STOCK.get_or_init(|| {
        let read = |text| serde_json::from_str::<serde_json::Value>(text).unwrap_or_default();
        let tokens = read(include_str!("../../../design/tokens.json"));
        let themes = read(include_str!("../../../design/themes.json"));
        let of = |v: &serde_json::Value| hex(v.as_str()?);
        let one = |t: &serde_json::Value| {
            let own = t.get("color").is_some();
            let from = if own { t } else { &tokens };
            let mut p = Palette {
                colours: [Color32::PLACEHOLDER; KEYS.len()],
                tracks: [Color32::PLACEHOLDER; TRACKS],
            };
            for (c, key) in p.colours.iter_mut().zip(KEYS) {
                *c = of(&from["color"][key])?;
            }
            for (i, c) in p.tracks.iter_mut().enumerate() {
                *c = if own {
                    of(&t["tracks"][i])?
                } else {
                    of(&tokens["band"][(i + 1).to_string()])?
                };
            }
            Some(Stock {
                name: t["name"].as_str()?.to_owned(),
                about: t["about"].as_str()?.to_owned(),
                palette: p,
            })
        };
        let all = themes.as_array().into_iter().flatten();
        all.filter_map(one).collect()
    })
}

/// The one of ours with this name, however it's written.
pub fn named(name: &str) -> Option<&'static Stock> {
    let same = |s: &&Stock| s.name.eq_ignore_ascii_case(name.trim());
    stock().iter().find(same)
}

impl Palette {
    pub fn get(&self, key: &str) -> Color32 {
        let at = KEYS.iter().position(|k| *k == key);
        at.map_or(Color32::PLACEHOLDER, |i| self.colours[i])
    }

    fn grounds(&self) -> [Color32; 3] {
        ["bg", "panel", "raise"].map(|k| self.get(k))
    }

    /// How well this is read where it's read worst.
    fn read(&self, key: &str) -> f32 {
        let c = self.get(key);
        let on = self.grounds().map(|g| contrast(c, g));
        on.into_iter().fold(f32::INFINITY, f32::min)
    }

    /// The window couldn't be used: words can't be made out at all.
    pub fn is_unreadable(&self) -> bool {
        let pressed = contrast(self.get("accentBright"), self.get("accentDeep"));
        self.read("text") < 3.0 || self.read("accentBright") < 3.0 || pressed < 3.0
    }

    /// What's hard to see in it, in words; nothing for a good one.
    pub fn faults(&self) -> Vec<&'static str> {
        let mut bad = Vec::new();
        let mut must = |ok: bool, what| {
            if !ok {
                bad.push(what);
            }
        };
        let pressed = contrast(self.get("accentBright"), self.get("accentDeep"));
        let words = self.read("text") >= 7.0 && self.read("muted") >= 7.0;
        must(words, "words are hard to read");
        // On the lightest panel a little less will do.
        let live = contrast(self.get("accent"), self.get("bg")) >= 7.0
            && self.read("accent") >= 6.5
            && self.read("accentBright") >= 7.0;
        must(live, "levels and names in the accent are hard to read");
        must(pressed >= 7.0, "pressed buttons are hard to read");
        let states = ["signal", "clip", "solo", "frozen"];
        let lit = states.iter().chain(&["mod"]).all(|k| self.read(k) >= 4.5);
        must(lit, "lit buttons and meters are faint");
        let told = states.iter().chain(&["accent"]).collect::<Vec<_>>();
        let pairs = (0..told.len()).flat_map(|i| (0..i).map(move |k| (i, k)));
        let told = pairs
            .map(|(i, k)| apart(self.get(told[i]), self.get(told[k])))
            .all(|far| far >= 9.0);
        must(told, "record, mute, solo and level look alike to some eyes");
        // BL-ACC-02, from the rail to the fill to what's grabbed: ever
        // further from the ground.
        let [deep, dim, bright] = ["accentDeep", "accentDim", "accentBright"].map(|k| self.get(k));
        let steps = [deep, dim, bright].map(light);
        let one_way = steps.is_sorted() || steps.is_sorted_by(|a, b| a >= b);
        let stands_out = contrast(bright, dim) >= 3.0 && contrast(dim, deep) >= 1.5;
        must(
            one_way && stands_out,
            "faders don't stand out from their rails",
        );
        bad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exit test of the desktop alpha's first piece.
    #[test]
    fn every_theme_of_ours_can_be_read_by_all_eyes() {
        let names: Vec<_> = stock().iter().map(|s| s.name.as_str()).collect();
        let all = [
            "Orchid", "Blackout", "Ember", "Tide", "Velvet", "Dusk", "Slate", "Paper",
        ];
        assert_eq!(names, all);
        for s in stock() {
            let none: [&str; 0] = [];
            assert_eq!(s.palette.faults(), none, "{}", s.name);
            assert!(!s.palette.is_unreadable() && !s.about.is_empty());
            for (i, a) in s.palette.tracks.iter().enumerate() {
                assert!(contrast(*a, s.palette.get("bg")) >= 2.5, "{} {i}", s.name);
                for b in &s.palette.tracks[..i] {
                    assert_ne!(a, b, "{}: two tracks in one colour", s.name);
                }
            }
        }
    }

    #[test]
    fn a_colour_is_six_digits_and_nothing_else() {
        assert_eq!(hex("#E879F9"), Some(Color32::from_rgb(0xE8, 0x79, 0xF9)));
        assert_eq!(hex(&to_hex(Color32::from_rgb(1, 2, 3))).unwrap().b(), 3);
        for bad in [
            "", "#", "E879F9", "#E879F", "#E879F99", "#+879F9", "#é879", "#GGGGGG",
        ] {
            assert_eq!(hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_is_wrong_with_a_palette_is_said() {
        let mut p = named(" orchid ").unwrap().palette;
        p.colours[5] = p.colours[0]; // muted on the ground's own colour
        assert_eq!(p.faults(), ["words are hard to read"]);
        assert!(!p.is_unreadable());
        p.colours[4] = p.colours[0];
        assert!(p.is_unreadable());
        let grey = Palette {
            colours: [Color32::GRAY; KEYS.len()],
            tracks: [Color32::GRAY; TRACKS],
        };
        assert_eq!(grey.faults().len(), 6);
        assert!(named("no such theme").is_none());
    }
}
