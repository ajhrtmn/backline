//! The keys on screen while musical typing is on: which letter plays which
//! note, lit while it sounds, and played by a finger or the mouse as well.
//! What a key does is [`crate::live::Live`]'s; this draws them and says
//! which one is pointed at.

use bl_edit::musical::MusicalTyping;
use egui::{pos2, vec2, Align2, FontId, Pos2, Rect, Sense, Stroke, StrokeKind};

use crate::roll::black;
use crate::theme::Theme;

/// As high as a finger needs (BL-TCH-02), with room for its letter below
/// the black keys.
const HIGH: f32 = 92.0;
/// Wider than this and a hand can't span them.
const WIDEST: f32 = 64.0;
/// A black key, of a white one.
const BLACK: (f32, f32) = (0.68, 0.58);

/// The keys of the current octave: (letter, pitch, place), black ones last,
/// since they lie on top.
pub fn places(t: &MusicalTyping, within: Rect) -> Vec<(&'static str, u8, Rect)> {
    let keys: Vec<(&'static str, u8)> = t.keys().collect();
    let whites = keys.iter().filter(|k| !black(k.1)).count();
    if whites == 0 {
        return Vec::new();
    }
    let w = (within.width() / whites as f32).min(WIDEST);
    let left = within.center().x - w * whites as f32 / 2.0;
    let mut out = Vec::with_capacity(keys.len());
    let mut before = 0.0;
    for &(letter, pitch) in &keys {
        let x = left + before * w;
        if !black(pitch) {
            let r = Rect::from_min_size(pos2(x, within.top()), vec2(w, within.height()));
            out.push((letter, pitch, r));
            before += 1.0;
        }
    }
    before = 0.0;
    for &(letter, pitch) in &keys {
        if black(pitch) {
            let (bw, bh) = (w * BLACK.0, within.height() * BLACK.1);
            let x = left + before * w - bw / 2.0;
            let r = Rect::from_min_size(pos2(x, within.top()), vec2(bw, bh));
            out.push((letter, pitch, r));
        } else {
            before += 1.0;
        }
    }
    out
}

/// The key at a place: the one on top.
pub fn at(places: &[(&'static str, u8, Rect)], p: Pos2) -> Option<u8> {
    places.iter().rfind(|k| k.2.contains(p)).map(|k| k.1)
}

/// Draw the keys; the one pointed at and pressed, if any. `plays` is false
/// with nothing to play them on.
pub fn strip(
    ui: &mut egui::Ui,
    t: &Theme,
    typing: &MusicalTyping,
    pressed: Option<u8>,
    plays: bool,
) -> Option<u8> {
    let size = vec2(ui.available_width(), HIGH);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let all = places(typing, rect);
    let p = ui.painter().with_clip_rect(rect.expand(1.0));
    let round = t.size(0).min(4.0);
    for &(letter, pitch, r) in &all {
        let on = plays && (pressed == Some(pitch) || typing.held().any(|h| h == pitch));
        let r = r.shrink2(vec2(1.0, 0.0));
        let dark = black(pitch);
        let (fill, ink) = match (on, dark) {
            (true, _) => (t.accent, t.bg),
            (_, true) => (t.bg, t.muted),
            // Light, as on a piano, while they play.
            (_, false) => (if plays { t.text } else { t.raise }, t.bg),
        };
        let ink = if plays { ink } else { t.line };
        p.rect_filled(r, round, fill);
        p.rect_stroke(r, round, Stroke::new(1.0, t.line), StrokeKind::Inside);
        let foot = pos2(r.center().x, r.bottom() - 6.0);
        let font = FontId::monospace(t.size(2));
        p.text(foot, Align2::CENTER_BOTTOM, letter, font, ink);
        if pitch % 12 == 0 {
            let foot = foot - vec2(0.0, 18.0);
            let name = bl_model::pitch_name(pitch);
            let font = FontId::proportional(t.size(1));
            p.text(
                foot,
                Align2::CENTER_BOTTOM,
                name,
                font,
                if plays { t.bg } else { t.muted },
            );
        }
    }
    let down = resp.is_pointer_button_down_on();
    let now = ui.input(|i| i.pointer.latest_pos()).filter(|_| down);
    now.and_then(|p| at(&all, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_found_where_it_is_drawn_and_the_black_ones_lie_on_top() {
        let mut t = MusicalTyping::default();
        for octave in 0..14 {
            for wide in [0.0, 1.0, 320.0, 420.0, 1900.0] {
                let within = Rect::from_min_size(pos2(10.0, 20.0), vec2(wide, HIGH));
                let all = places(&t, within);
                assert_eq!(all.len(), t.keys().count(), "octave {octave}");
                for &(letter, pitch, r) in &all {
                    assert!(r.width() <= WIDEST + 0.01 && r.bottom() <= within.bottom());
                    // Its foot is its own: a black key covers only the top.
                    let foot = r.center_bottom() - vec2(0.0, 3.0);
                    if wide > 100.0 {
                        assert_eq!(at(&all, foot), Some(pitch), "{letter} at {wide}");
                    }
                }
                assert_eq!(at(&all, pos2(-50.0, 30.0)), None);
                assert_eq!(at(&all, pos2(f32::NAN, 30.0)), None);
            }
            t.press("X");
        }
    }

    /// Ten white keys across the narrowest phone are still wide enough to hit.
    #[test]
    fn a_finger_fits_on_a_phone() {
        let within = Rect::from_min_size(Pos2::ZERO, vec2(360.0, HIGH));
        let all = places(&MusicalTyping::default(), within);
        assert!(all
            .iter()
            .all(|k| k.2.width() >= 24.0 && k.2.height() >= 44.0));
    }
}
