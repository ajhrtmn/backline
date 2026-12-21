//! Chord pads in the window (M4): eight pads along the bottom of the edit
//! window while `pads` is on, each playing one of the song's chords
//! (bl-edit's [`chord`]) on the selected instrument track. A pad is held
//! with the mouse or with keys 1 to 8; [`Pads`] remembers exactly which
//! notes each held pad started, so letting go releases those, even if the
//! key, the scale or the voicing changed in between.

use bl_edit::pads::{chord, PadChord, Voicing, PADS};
use bl_model::{Scale, ScaleLock};
use bl_web::SongView;
use egui::{vec2, RichText, Sense};

/// The pads' state: voicing, what each held pad is sounding, and which
/// pad the mouse holds (so the mouse never lets go of a key's pad).
#[derive(Debug, Default)]
pub struct Pads {
    pub voicing: Voicing,
    held: [Option<PadChord>; PADS],
    mouse: Option<usize>,
}

/// The chords the pads play: the scale lock if there is one, else the
/// song key's scale, else C major.
pub fn scale_of(view: &SongView) -> ScaleLock {
    view.scale_lock
        .or_else(|| view.key.parse().ok())
        .unwrap_or(ScaleLock {
            tonic: 0,
            scale: Scale::Major,
        })
}

impl Pads {
    /// Press pad `i`: the chord to start, or `None` if it's already held.
    pub fn press(&mut self, i: usize, lock: ScaleLock) -> Option<PadChord> {
        let slot = self.held.get_mut(i)?;
        if slot.is_some() {
            return None;
        }
        let c = chord(lock, i, self.voicing);
        *slot = Some(c);
        Some(c)
    }

    /// Let go of pad `i`: the chord it started, to release.
    pub fn release(&mut self, i: usize) -> Option<PadChord> {
        if self.mouse == Some(i) {
            self.mouse = None;
        }
        self.held.get_mut(i)?.take()
    }

    /// Let go of every pad.
    pub fn release_all(&mut self) -> Vec<PadChord> {
        self.mouse = None;
        self.held.iter_mut().filter_map(Option::take).collect()
    }

    pub fn any_held(&self) -> bool {
        self.held.iter().any(Option::is_some)
    }

    pub fn is_held(&self, i: usize) -> bool {
        self.held.get(i).is_some_and(Option::is_some)
    }

    /// Draw the pads; returns pad changes from the mouse this frame
    /// (pad, pressed), for the caller to play.
    pub fn strip(
        &mut self,
        ui: &mut egui::Ui,
        t: &crate::theme::Theme,
        lock: ScaleLock,
    ) -> Vec<(usize, bool)> {
        let mut changes = Vec::new();
        let gap = t.gap(1);
        let w = ((ui.available_width() - gap * (PADS as f32 - 1.0)) / PADS as f32).max(40.0);
        let mut down_on = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in 0..PADS {
                let c = chord(lock, i, self.voicing);
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click_and_drag());
                let held = self.is_held(i);
                let fill = if held { t.accent_deep } else { t.raise };
                let stroke = if held || resp.hovered() {
                    t.accent
                } else {
                    t.line
                };
                let p = ui.painter();
                p.rect_filled(rect, t.size(0).min(4.0), fill);
                p.rect_stroke(
                    rect,
                    t.size(0).min(4.0),
                    egui::Stroke::new(1.0, stroke),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    rect.center() - vec2(0.0, 6.0),
                    egui::Align2::CENTER_CENTER,
                    c.name,
                    egui::FontId::proportional(t.size(3)),
                    if held { t.accent_bright } else { t.text },
                );
                p.text(
                    rect.center() + vec2(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{} · {}", i + 1, c.roman),
                    egui::FontId::proportional(t.size(1)),
                    t.muted,
                );
                let resp = resp.on_hover_text(format!(
                    "{} ({}): hold to play; key {}",
                    c.name,
                    c.roman,
                    i + 1
                ));
                if resp.is_pointer_button_down_on() {
                    down_on = Some(i);
                }
            }
        });
        if down_on != self.mouse {
            if let Some(old) = self.mouse.take() {
                changes.push((old, false));
            }
            if let Some(new) = down_on {
                if !self.is_held(new) {
                    self.mouse = Some(new);
                    changes.push((new, true));
                }
            }
        }
        changes
    }

    /// What the pads say they are, for the status line ("Pads: C major, triads").
    pub fn describe(&self, lock: ScaleLock) -> String {
        let v = self.voicing;
        let mut s = format!(
            "Chord pads: {lock}, {}",
            if v.sevenths { "sevenths" } else { "triads" }
        );
        if v.inversion > 0 {
            s += &format!(", inversion {}", v.inversion);
        }
        s += &format!(", octave {}; keys 1-8 or click", v.octave);
        s
    }
}

/// A heading for the strip.
pub fn heading(t: &crate::theme::Theme, lock: ScaleLock) -> RichText {
    RichText::new(format!("PADS · {lock}"))
        .size(t.size(1))
        .color(t.muted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c() -> ScaleLock {
        "C major".parse().unwrap()
    }

    #[test]
    fn a_held_pad_releases_what_it_started_even_after_the_voicing_changes() {
        let mut p = Pads::default();
        let on = p.press(0, c()).unwrap();
        assert!(p.press(0, c()).is_none(), "already held");
        p.voicing.sevenths = true;
        p.voicing.octave = 5;
        let off = p.release(0).unwrap();
        assert_eq!(on.pitches(), off.pitches());
        assert!(p.release(0).is_none());
        assert!(p.press(99, c()).is_none());
        p.press(1, c());
        p.press(2, c());
        assert_eq!(p.release_all().len(), 2);
        assert!(!p.any_held());
    }
}
