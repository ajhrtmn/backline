//! Choosing where a track listens: what this computer's audio device really
//! has, by the names it gives its channels.

use super::{is_stack, App};
use crate::explain::Explains;
use bl_commands::quote;
use bl_web::NodeView;
use egui::RichText;

/// Listed while the device isn't known (in a browser, or before it opens).
const UNKNOWN: usize = 16;

/// One line of the list.
#[derive(Debug, Clone, PartialEq)]
struct Choice {
    /// As the track shows it ("In 1-2").
    label: String,
    /// What `track.input` takes.
    arg: String,
    /// What the device calls it, where that says more than the number.
    called: String,
}

/// The device's name for a channel, unless it's only its number again
/// ("Input 3").
fn telling(name: &str, number: usize) -> &str {
    let name = name.trim();
    let word = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let plain = ["", "in", "input", "channel", "input channel"];
    if name[word.len()..] == number.to_string()
        && plain.contains(&word.trim().to_ascii_lowercase().as_str())
    {
        return "";
    }
    name
}

/// Every single input, then every pair (1-2, 3-4…), for a device whose
/// channels have these names.
fn choices(channels: &[String]) -> (Vec<Choice>, Vec<Choice>) {
    let count = match channels.len() {
        0 => UNKNOWN,
        n => n,
    };
    let called = |n: usize| channels.get(n - 1).map_or("", |c| telling(c, n));
    let mono = (1..=count)
        .map(|n| Choice {
            label: format!("In {n}"),
            arg: n.to_string(),
            called: called(n).into(),
        })
        .collect();
    let stereo = (1..count)
        .step_by(2)
        .map(|n| Choice {
            label: format!("In {n}-{}", n + 1),
            arg: format!("{n}-{}", n + 1),
            called: match (called(n), called(n + 1)) {
                ("", "") => String::new(),
                (a, b) => format!("{a} + {b}"),
            },
        })
        .collect();
    (mono, stereo)
}

/// Whether the device has all of the inputs in "In 3" or "In 3-4".
fn has(channels: &[String], shown: &str) -> bool {
    let last = shown.rsplit([' ', '-']).next();
    match last.and_then(|n| n.parse::<usize>().ok()) {
        Some(n) => channels.is_empty() || n <= channels.len(),
        None => true, // none, or MIDI
    }
}

impl App {
    /// Logic-style input: one click, a list of inputs and pairs.
    pub(super) fn input_picker(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = &self.theme;
        ui.label(RichText::new("INPUT").size(t.size(0) - 1.0).color(t.muted));
        self.input_button(ui, n, out);
    }

    /// Its button by itself, for a track's header.
    pub(super) fn input_button(&mut self, ui: &mut egui::Ui, n: &NodeView, out: &mut Vec<String>) {
        let t = self.theme.clone();
        if is_stack(n) || n.input.is_empty() {
            ui.label(RichText::new("—").monospace().color(t.muted));
            return;
        }
        let channels = &self.audio.input_channels;
        let there = has(channels, &n.input);
        let colour = if there { t.accent } else { t.muted };
        let mut chosen = None;
        let shown = ui.menu_button(RichText::new(&n.input).monospace().color(colour), |ui| {
            let mut pick = |ui: &mut egui::Ui, c: &Choice| {
                let text = match c.called.as_str() {
                    "" => c.label.clone(),
                    called => format!("{}   {called}", c.label),
                };
                if ui.selectable_label(n.input == c.label, text).clicked() {
                    chosen = Some(c.arg.clone());
                    ui.close();
                }
            };
            let one = |label: &str, arg: &str| Choice {
                label: label.into(),
                arg: arg.into(),
                called: String::new(),
            };
            pick(ui, &one("No input", "none"));
            if n.kind == "instrument_track" {
                pick(ui, &one("MIDI in", "midi"));
                return;
            }
            let (mono, stereo) = choices(channels);
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (title, all) in [("Mono", mono), ("Stereo", stereo)] {
                        if all.is_empty() {
                            continue;
                        }
                        ui.separator();
                        ui.label(RichText::new(title).size(t.size(0)).color(t.muted));
                        for c in &all {
                            pick(ui, c);
                        }
                    }
                });
        });
        let response = shown.response.explains("mixer.input");
        if !there {
            response.on_hover_text(format!(
                "This device has {}, so \"{}\" can't record from {}. Pick another here.",
                match channels.len() {
                    1 => "one input".to_owned(),
                    n => format!("{n} inputs"),
                },
                n.name,
                n.input
            ));
        }
        if let Some(arg) = chosen {
            out.push(format!("track.input {} {arg}", quote(&n.called)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click, drawn_at, edit_window, frame};
    use super::*;
    use crate::app::settings::AudioSetup;

    fn named(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_name_that_is_only_the_number_again_is_left_out() {
        for plain in ["Input 3", "In 3", "3", " input channel 3 ", "IN3"] {
            assert_eq!(telling(plain, 3), "", "{plain}");
        }
        for says_more in ["Mic 3", "Input 4", "Line In L", "Ünput 3", ""] {
            assert_eq!(telling(says_more, 3), says_more);
        }
    }

    #[test]
    fn the_list_has_what_the_device_has() {
        let labels = |c: &[Choice]| c.iter().map(|c| c.label.clone()).collect::<Vec<_>>();
        let (mono, stereo) = choices(&named(&["Mic", "Guitar", "Input 3"]));
        assert_eq!(labels(&mono), ["In 1", "In 2", "In 3"]);
        assert_eq!(labels(&stereo), ["In 1-2"]);
        assert_eq!(stereo[0].called, "Mic + Guitar");
        assert_eq!(mono[2].called, "");
        let (mono, stereo) = choices(&named(&["Built-in microphone"]));
        assert_eq!((mono.len(), stereo.len()), (1, 0));
        let (mono, stereo) = choices(&[]);
        assert_eq!((mono.len(), stereo.len()), (16, 8), "not known yet");
        // Everything offered is something the command takes, and shows as it
        // was offered.
        let many: Vec<String> = (0..64).map(|i| format!("Ch {i}")).collect();
        let (mono, stereo) = choices(&many);
        for c in mono.iter().chain(&stereo) {
            assert_eq!(bl_model::Input::parse(&c.arg).unwrap().to_string(), c.label);
        }
    }

    #[test]
    fn an_input_the_device_lacks_is_known() {
        let two = named(&["a", "b"]);
        for (shown, there) in [
            ("In 2", true),
            ("In 1-2", true),
            ("In 2-3", false),
            ("In 9", false),
            ("No input", true),
            ("MIDI in", true),
        ] {
            assert_eq!(has(&two, shown), there, "{shown}");
            assert!(has(&[], shown), "nothing is known to be missing");
        }
    }

    #[test]
    fn a_click_picks_the_input_by_its_real_name() {
        let (mut song, mut app, ctx) = edit_window(44.0);
        app.set_audio_setup(AudioSetup {
            input_channels: named(&["Mic", "Guitar"]),
            ..Default::default()
        });
        let track = app.view.nodes.iter().find(|n| n.kind == "audio_track");
        let (id, path) = track.map(|n| (n.id.clone(), n.path.clone())).unwrap();
        app.edit.selected_track = Some(id.clone());
        app.panes.left = true;
        app.run(&mut song, &format!("track.input {} 1", quote(&path)), 0);
        for _ in 0..3 {
            frame(&mut app, &mut song, &ctx, vec![]);
        }
        let at = drawn_at(&mut app, &mut song, &ctx, "In 1").expect("in the inspector");
        click(&mut app, &mut song, &ctx, at.center());
        let guitar = drawn_at(&mut app, &mut song, &ctx, "In 2   Guitar").expect("it's listed");
        assert!(drawn_at(&mut app, &mut song, &ctx, "In 3").is_none());
        click(&mut app, &mut song, &ctx, guitar.center());
        let now = app.view.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(now.input, "In 2");
    }
}
