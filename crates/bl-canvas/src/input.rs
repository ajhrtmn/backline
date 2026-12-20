//! Input from the desktop shell, in the shell's own plain terms, and its
//! translation to egui events. Positions are in logical points (JUCE's
//! component coordinates), not pixels.

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};

/// Held modifier keys. `command` is Cmd on macOS and Ctrl elsewhere, as JUCE's
/// `isCommandDown` reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub command: bool,
}

impl Mods {
    /// From the bridge's bits: 1 shift, 2 ctrl, 4 alt, 8 command.
    pub fn from_bits(bits: u8) -> Self {
        Mods {
            shift: bits & 1 != 0,
            ctrl: bits & 2 != 0,
            alt: bits & 4 != 0,
            command: bits & 8 != 0,
        }
    }

    pub fn to_egui(self) -> Modifiers {
        Modifiers {
            alt: self.alt,
            ctrl: self.ctrl,
            shift: self.shift,
            mac_cmd: cfg!(target_os = "macos") && self.command,
            command: self.command,
        }
    }
}

/// One thing the user did, as the shell saw it.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Move {
        x: f32,
        y: f32,
    },
    /// `button`: 0 left (primary), 1 right (secondary), 2 middle.
    Button {
        x: f32,
        y: f32,
        button: u8,
        down: bool,
    },
    /// Wheel or trackpad, in points (positive is up and left, as egui wants).
    Wheel {
        dx: f32,
        dy: f32,
    },
    /// A key by egui's name for it (`"A"`, `"Enter"`, `"ArrowLeft"`, `"F1"`).
    Key {
        name: String,
        down: bool,
    },
    /// Typed text (already composed: one or more characters).
    Text(String),
    /// The pointer left the canvas.
    Leave,
    Focus(bool),
    Copy,
    Cut,
    Paste(String),
}

/// Ignore input that couldn't be real: not finite, or absurdly far away.
const FAR: f32 = 1.0e6;

fn point(x: f32, y: f32) -> Option<Pos2> {
    (x.is_finite() && y.is_finite() && x.abs() < FAR && y.abs() < FAR).then(|| Pos2::new(x, y))
}

/// The egui event for one input, or `None` if it means nothing to egui.
pub fn translate(input: &Input, mods: Mods) -> Option<Event> {
    let modifiers = mods.to_egui();
    Some(match input {
        Input::Move { x, y } => Event::PointerMoved(point(*x, *y)?),
        Input::Button { x, y, button, down } => Event::PointerButton {
            pos: point(*x, *y)?,
            button: match button {
                0 => PointerButton::Primary,
                1 => PointerButton::Secondary,
                2 => PointerButton::Middle,
                _ => return None,
            },
            pressed: *down,
            modifiers,
        },
        Input::Wheel { dx, dy } => {
            let delta = point(*dx, *dy)?;
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: Vec2::new(delta.x, delta.y),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers,
            }
        }
        Input::Key { name, down } => Event::Key {
            key: Key::from_name(name)?,
            physical_key: None,
            pressed: *down,
            repeat: false,
            modifiers,
        },
        // Control characters arrive as keys, not text.
        Input::Text(t) => {
            let t: String = t.chars().filter(|c| !c.is_control()).take(256).collect();
            if t.is_empty() {
                return None;
            }
            Event::Text(t)
        }
        Input::Leave => Event::PointerGone,
        Input::Focus(f) => Event::WindowFocused(*f),
        Input::Copy => Event::Copy,
        Input::Cut => Event::Cut,
        Input::Paste(t) => Event::Paste(t.chars().take(1 << 16).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_keys_and_text_become_egui_events() {
        let m = Mods::from_bits(1 | 8);
        assert!(m.shift && m.command && !m.alt && !m.ctrl);
        match translate(
            &Input::Button {
                x: 10.0,
                y: 20.0,
                button: 1,
                down: true,
            },
            m,
        ) {
            Some(Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }) => {
                assert_eq!(
                    (pos, button, pressed),
                    (Pos2::new(10.0, 20.0), PointerButton::Secondary, true)
                );
                assert!(modifiers.command && modifiers.shift);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            translate(
                &Input::Key {
                    name: "ArrowLeft".into(),
                    down: true
                },
                Mods::default()
            ),
            Some(Event::Key {
                key: Key::ArrowLeft,
                pressed: true,
                ..
            })
        ));
        assert_eq!(
            translate(&Input::Text("é".into()), Mods::default()),
            Some(Event::Text("é".into()))
        );
    }

    #[test]
    fn nonsense_input_is_dropped_not_passed_on() {
        let m = Mods::default();
        assert_eq!(
            translate(
                &Input::Move {
                    x: f32::NAN,
                    y: 0.0
                },
                m
            ),
            None
        );
        assert_eq!(translate(&Input::Move { x: 1.0e9, y: 0.0 }, m), None);
        assert_eq!(
            translate(
                &Input::Wheel {
                    dx: f32::INFINITY,
                    dy: 0.0
                },
                m
            ),
            None
        );
        assert_eq!(
            translate(
                &Input::Button {
                    x: 0.0,
                    y: 0.0,
                    button: 9,
                    down: true
                },
                m
            ),
            None
        );
        assert_eq!(
            translate(
                &Input::Key {
                    name: "NoSuchKey".into(),
                    down: true
                },
                m
            ),
            None
        );
        assert_eq!(translate(&Input::Text("\u{8}\r".into()), m), None);
        match translate(&Input::Text("x".repeat(10_000)), m) {
            Some(Event::Text(t)) => assert_eq!(t.len(), 256),
            other => panic!("{other:?}"),
        }
    }
}
