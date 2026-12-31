//! The Settings window (plan §2s): drawn by Backline, in place of the
//! stock device dialog. Its audio page shows what the shell reports about
//! the audio device and asks for changes with the `audio` command, which
//! the shell applies.

use super::{quote, App};
use crate::explain::Explains;
use egui::RichText;

/// The audio device as the shell reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioSetup {
    pub drivers: Vec<String>,
    pub driver: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub input: String,
    pub output: String,
    pub rates: Vec<u32>,
    pub rate: u32,
    pub buffers: Vec<u32>,
    pub buffer: u32,
    /// The open device's channel names.
    pub input_channels: Vec<String>,
    pub output_channels: Vec<String>,
    /// Input plus output latency, in ms.
    pub latency_ms: f32,
    /// From playing a sound to hearing it, and how much of that the system
    /// adds after Backline and the device: `held_by` says who.
    pub output_ms: f32,
    pub held_ms: f32,
    pub held_by: String,
    /// Why the last change failed ("" if it didn't).
    pub error: String,
}

/// One change for the shell to make: what ("driver", "input", "output",
/// "rate", "buffer", "tone", "allow") and the value.
pub type AudioRequest = (String, String);

const MAX_NAMES: usize = 256;
const MAX_NAME: usize = 120;
const MAX_REQUESTS: usize = 64;

fn names(v: Vec<String>) -> Vec<String> {
    v.into_iter()
        .take(MAX_NAMES)
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(MAX_NAME)
                .collect()
        })
        .collect()
}

fn name(s: String) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect()
}

impl AudioSetup {
    /// Made safe to draw: bounded lists and names, sane numbers.
    pub fn sanitised(self) -> AudioSetup {
        let num = |v: Vec<u32>, lo, hi| -> Vec<u32> {
            let mut v: Vec<u32> = v
                .into_iter()
                .filter(|n| (lo..=hi).contains(n))
                .take(64)
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let ms = |x: f32| {
            if x.is_finite() {
                x.clamp(0.0, 10_000.0)
            } else {
                0.0
            }
        };
        AudioSetup {
            drivers: names(self.drivers),
            driver: name(self.driver),
            inputs: names(self.inputs),
            outputs: names(self.outputs),
            input: name(self.input),
            output: name(self.output),
            rates: num(self.rates, 8_000, 768_000),
            rate: if (8_000..=768_000).contains(&self.rate) {
                self.rate
            } else {
                0
            },
            buffers: num(self.buffers, 16, 8_192),
            buffer: if (16..=8_192).contains(&self.buffer) {
                self.buffer
            } else {
                0
            },
            input_channels: names(self.input_channels),
            output_channels: names(self.output_channels),
            latency_ms: ms(self.latency_ms),
            output_ms: ms(self.output_ms),
            held_ms: ms(self.held_ms),
            held_by: name(self.held_by),
            error: self
                .error
                .chars()
                .filter(|c| *c != '\0')
                .take(400)
                .collect(),
        }
    }
}

impl AudioSetup {
    /// From here on a move is felt to come late (ms).
    const FELT: f32 = 60.0;

    /// The delay to show, if there's enough of it to notice.
    pub(super) fn delay(&self) -> Option<String> {
        // Past the device nothing is known to the millisecond.
        let about = if self.held() { "~" } else { "" };
        (self.output_ms >= Self::FELT).then(|| format!("{about}{:.0} ms", self.output_ms))
    }

    fn held(&self) -> bool {
        !self.held_by.is_empty() && self.held_ms >= 1.0
    }

    /// What it means, and whose it is.
    pub(super) fn delay_words(&self) -> Option<String> {
        let all = self.delay()?;
        let mut s = format!("You hear a sound, or a move, {all} after it's made.");
        if self.held() {
            s += &format!(
                " About {:.0} ms of that is held by {}, where Backline can't shorten it.",
                self.held_ms, self.held_by
            );
        } else {
            s += " A smaller buffer makes it shorter.";
        }
        Some(s)
    }
}

impl App {
    /// The shell's report of the audio device.
    pub fn set_audio_setup(&mut self, a: AudioSetup) {
        self.audio = a.sanitised();
        let (driver, output) = (&self.audio.driver, &self.audio.output);
        let kept = self.listening.prefs();
        let said = self.listening.plays_on(driver, output);
        // The window compares what it keeps only within a frame.
        self.prefs_dirty |= kept != self.listening.prefs();
        if let Some(said) = said {
            self.answer = Some((said.clone(), false));
            self.note = Some(said);
        }
    }

    pub fn take_audio_requests(&mut self) -> Vec<AudioRequest> {
        std::mem::take(&mut self.audio_requests)
    }

    /// `audio`: check each part against what the device offers and queue
    /// it for the shell; the answer says what was asked.
    pub(super) fn audio_change(&mut self, c: bl_commands::AudioChange) -> (String, bool) {
        if c.is_empty() {
            self.settings_open = true;
            return ("Settings: audio".into(), false);
        }
        let a = &self.audio;
        let find = |list: &[String], want: &str, what: &str| -> Result<String, String> {
            list.iter()
                .find(|n| n.eq_ignore_ascii_case(want))
                .cloned()
                .ok_or_else(|| {
                    if list.is_empty() {
                        format!("no {what} is known here yet")
                    } else {
                        format!("there's no {what} called {want}: {}", list.join(", "))
                    }
                })
        };
        let mut asks: Vec<AudioRequest> = Vec::new();
        let mut said = Vec::new();
        let result = (|| -> Result<(), String> {
            if let Some(d) = &c.driver {
                let d = find(&a.drivers, d, "driver")?;
                said.push(format!("driver {d}"));
                asks.push(("driver".into(), d));
            }
            // A new driver brings its own devices: names are checked by the shell then.
            let checked = c.driver.is_none();
            if let Some(o) = &c.output {
                let o = if checked {
                    find(&a.outputs, o, "output device")?
                } else {
                    o.clone()
                };
                said.push(format!("output {o}"));
                asks.push(("output".into(), o));
            }
            if let Some(i) = &c.input {
                let i = if checked {
                    find(&a.inputs, i, "input device")?
                } else {
                    i.clone()
                };
                said.push(format!("input {i}"));
                asks.push(("input".into(), i));
            }
            let device = c.driver.is_some() || c.output.is_some();
            if let Some(r) = c.rate {
                if !device && !a.rates.is_empty() && !a.rates.contains(&r) {
                    return Err(format!(
                        "this device runs at {}",
                        a.rates
                            .iter()
                            .map(|r| format!("{r} Hz"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                said.push(format!("{r} Hz"));
                asks.push(("rate".into(), r.to_string()));
            }
            if let Some(b) = c.buffer {
                if !device && !a.buffers.is_empty() && !a.buffers.contains(&b) {
                    return Err(format!(
                        "this device takes buffers of {} samples",
                        a.buffers
                            .iter()
                            .map(u32::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                said.push(format!("{b}-sample buffer"));
                asks.push(("buffer".into(), b.to_string()));
            }
            if c.tone {
                said.push("the test tone".into());
                asks.push(("tone".into(), String::new()));
            }
            if c.allow {
                said.push("the system's microphone settings".into());
                asks.push(("allow".into(), String::new()));
            }
            Ok(())
        })();
        if let Err(e) = result {
            return (e, true);
        }
        if self.audio_requests.len() + asks.len() > MAX_REQUESTS {
            return (
                "the audio device is still busy with earlier changes".into(),
                true,
            );
        }
        self.audio_requests.extend(asks);
        (format!("audio: {}", said.join(", ")), false)
    }

    /// The Settings window: its audio page.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context, out: &mut Vec<String>) {
        let t = self.theme.clone();
        let mut open = self.settings_open;
        let a = self.audio.clone();
        egui::Window::new("Settings")
            .open(&mut open)
            .default_size([460.0, 420.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(RichText::new("AUDIO").size(t.size(0)).color(t.muted));
                if a.drivers.is_empty() && a.outputs.is_empty() {
                    ui.label(RichText::new("No audio device has been reported yet.").color(t.muted));
                    return;
                }
                let pick = |ui: &mut egui::Ui, label: &str, list: &[String], now: &str, flag: &str, out: &mut Vec<String>| {
                    egui::ComboBox::from_label(label)
                        .selected_text(if now.is_empty() { "none" } else { now })
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            for n in list {
                                if ui.selectable_label(n == now, n).clicked() && n != now {
                                    out.push(format!("audio --{flag} {}", quote(n)));
                                }
                            }
                        });
                };
                pick(ui, "Driver", &a.drivers, &a.driver, "driver", out);
                pick(ui, "Output", &a.outputs, &a.output, "output", out);
                pick(ui, "Input", &a.inputs, &a.input, "input", out);
                egui::ComboBox::from_label("Sample rate")
                    .selected_text(if a.rate == 0 { "—".to_owned() } else { format!("{} Hz", a.rate) })
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for r in &a.rates {
                            if ui.selectable_label(*r == a.rate, format!("{r} Hz")).clicked() && *r != a.rate {
                                out.push(format!("audio --rate {r}"));
                            }
                        }
                    });
                egui::ComboBox::from_label("Buffer")
                    .selected_text(if a.buffer == 0 { "—".to_owned() } else { format!("{} samples", a.buffer) })
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for b in &a.buffers {
                            let ms = if a.rate > 0 { *b as f32 * 1000.0 / a.rate as f32 } else { 0.0 };
                            if ui
                                .selectable_label(*b == a.buffer, format!("{b} samples ({ms:.1} ms)"))
                                .clicked()
                                && *b != a.buffer
                            {
                                out.push(format!("audio --buffer {b}"));
                            }
                        }
                    });
                ui.label(format!("Round trip: {:.1} ms", a.latency_ms))
                    .on_hover_text("What the interface reports for input plus output; the buffer adds to it both ways.");
                if let Some(why) = a.delay_words() {
                    ui.label(RichText::new(why).color(t.muted));
                }
                self.keeping_setting(ui, &t, out);
                if ui.button("Test tone").on_hover_text("A short tone on the outputs").clicked() {
                    out.push("audio --tone".into());
                }
                let on = self.listening.on_speakers;
                let words = "Hear yourself through the computer's own speakers";
                if ui
                    .selectable_label(on, words)
                    .on_hover_text("While you record. The microphone hears the speakers too, and it howls: headphones are better")
                    .explains("song.listening")
                    .clicked()
                {
                    out.push(format!("listening.speakers {}", if on { "off" } else { "on" }));
                }
                if !a.error.is_empty() {
                    ui.label(RichText::new(&a.error).color(t.accent_bright));
                }
                ui.separator();
                ui.columns(2, |c| {
                    c[0].label(RichText::new("INPUTS").size(t.size(0)).color(t.muted));
                    for n in a.input_channels.iter().take(64) {
                        c[0].label(n);
                    }
                    c[1].label(RichText::new("OUTPUTS").size(t.size(0)).color(t.muted));
                    for n in a.output_channels.iter().take(64) {
                        c[1].label(n);
                    }
                });
            });
        self.settings_open = open;
    }
}
