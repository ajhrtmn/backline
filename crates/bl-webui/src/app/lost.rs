//! An installed plugin whose settings couldn't be loaded (ADR-0006): it plays
//! its defaults, the song goes on naming its real settings, and its slot
//! says so, with the two ways on: look for them again, or start from here.

use super::plugins::shell_id;
use super::App;
use crate::theme::Theme;
use bl_web::NodeView;
use egui::RichText;
use std::collections::HashSet;

/// Most plugins kept track of here.
const MOST: usize = 4096;

#[derive(Default)]
pub(super) struct Lost {
    /// Strip ("master") and slot (-1 the instrument), as the shell says it.
    slots: HashSet<(String, i32)>,
    /// To look for again, or (true) to keep as they are.
    asks: Vec<(String, i32, bool)>,
}

impl Lost {
    /// Whether the settings of what's in this slot (0-based; `None` the
    /// instrument) didn't load.
    pub fn has(&self, n: &NodeView, slot: Option<usize>) -> bool {
        let slot = slot.map_or(-1, |s| s as i32);
        !self.slots.is_empty() && self.slots.contains(&(shell_id(n), slot))
    }
}

/// What the slot says, and the two buttons. `line` makes the command.
pub(super) fn ask(
    ui: &mut egui::Ui,
    t: &Theme,
    name: &str,
    line: &dyn Fn(&str) -> String,
    out: &mut Vec<String>,
) {
    let words = format!(
        "! {name}'s settings couldn't be loaded, so it plays its defaults. \
         The song still remembers which settings they are."
    );
    ui.label(RichText::new(words).size(t.size(0)).color(t.text));
    ui.horizontal_wrapped(|ui| {
        for (label, what, tip) in [
            (
                "Try again",
                "again",
                "Look for the settings again: in the song's folder, under Plugin States",
            ),
            (
                "Start from defaults",
                "defaults",
                "Keep the plugin as it is now, and save that with the song from here on",
            ),
        ] {
            if ui.button(label).on_hover_text(tip).clicked() {
                out.push(line(what));
            }
        }
    });
}

impl App {
    /// The shell's list of plugins whose settings didn't load, all of them.
    pub fn set_lost_settings(&mut self, list: impl IntoIterator<Item = (String, i32)>) {
        self.lost.slots = list.into_iter().take(MOST).collect();
    }

    /// `insert.settings` / `instrument.settings`.
    pub(super) fn lost_settings(
        &mut self,
        track: &str,
        slot: Option<u16>,
        keep: bool,
    ) -> Result<String, String> {
        let (node, ins, index) = self.plugin_at(track, slot)?;
        if !self.lost.has(&node, usize::try_from(index).ok()) {
            return Err(format!("{}'s settings are all there", ins.name));
        }
        if self.lost.asks.len() < 64 {
            self.lost.asks.push((shell_id(&node), index, keep));
        }
        Ok(if keep {
            format!("{} starts from its defaults", ins.name)
        } else {
            format!("Looking for {}'s settings", ins.name)
        })
    }

    pub fn take_lost_asks(&mut self) -> Vec<(String, i32, bool)> {
        std::mem::take(&mut self.lost.asks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_web::Session;

    fn song() -> (Session, App, String) {
        let mut song = Session::demo().unwrap();
        let mut app = App::new(&song);
        for line in [
            "track.add instrument Keys",
            "instrument.set Keys \"ext:VST3:Big Pad\"",
            "insert.add Keys \"ext:AU:Room\"",
            "insert.add master \"ext:VST3:Glue\"",
        ] {
            app.run(&mut song, line, 0);
            assert!(!app.answer.as_ref().unwrap().1, "{line}: {:?}", app.answer);
        }
        let keys = app.view.nodes.iter().find(|n| n.name == "Keys").unwrap();
        let id = keys.id.clone();
        (song, app, id)
    }

    #[test]
    fn only_a_plugin_whose_settings_are_lost_can_be_asked_about() {
        let (mut song, mut app, keys) = song();
        let mut refused = |app: &mut App, line: &str| {
            app.run(&mut song, line, 0);
            app.answer.as_ref().unwrap().1
        };
        assert!(refused(&mut app, "insert.settings Keys 1 again"));
        assert!(refused(&mut app, "insert.settings Nobody 1 again"));
        assert!(app.take_lost_asks().is_empty());

        let lost = [(keys.clone(), 0), (keys.clone(), -1), ("master".into(), 0)];
        app.set_lost_settings(lost);
        assert!(!refused(&mut app, "insert.settings Keys 1 again"));
        assert!(!refused(&mut app, "instrument.settings Keys defaults"));
        assert!(!refused(&mut app, "insert.settings master 1 defaults"));
        assert!(
            refused(&mut app, "insert.settings Keys 2 again"),
            "no slot 2"
        );
        let asked = app.take_lost_asks();
        let want = [
            (keys.clone(), 0, false),
            (keys, -1, true),
            ("master".into(), 0, true),
        ];
        assert_eq!(asked, want);

        app.set_lost_settings([]);
        assert!(refused(&mut app, "insert.settings Keys 1 again"));
    }

    #[test]
    fn the_shells_list_and_the_asking_have_an_end() {
        let (mut song, mut app, keys) = song();
        app.set_lost_settings((0..100_000).map(|i| (format!("n{i}"), i)));
        assert!(app.lost.slots.len() <= MOST);
        app.set_lost_settings([(keys, 0)]);
        for _ in 0..500 {
            app.run(&mut song, "insert.settings Keys 1 again", 0);
        }
        assert_eq!(app.take_lost_asks().len(), 64);
    }

    #[test]
    fn the_open_slot_offers_both_ways_on() {
        let (mut song, mut app, keys) = song();
        app.run(&mut song, "track.select Keys", 0);
        app.edit.selected_track = Some(keys.clone());
        app.left = super::super::Left::Inspector;
        app.open_insert = Some((keys.clone(), 0));
        let says = |app: &mut App, song: &mut Session| {
            let ctx = egui::Context::default();
            let mut all = String::new();
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1600.0, 1400.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, song));
                out.textures_delta.clear();
                all = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text().to_owned() + "\n"),
                        _ => None,
                    })
                    .collect();
            }
            all
        };
        assert!(!says(&mut app, &mut song).contains("Start from defaults"));
        app.set_lost_settings([(keys.clone(), 0), (keys, -1)]);
        let now = says(&mut app, &mut song);
        assert_eq!(now.matches("Start from defaults").count(), 2, "{now}");
        assert_eq!(now.matches("Try again").count(), 2);
        assert!(now.contains("Room's settings couldn't be loaded"));
    }
}
