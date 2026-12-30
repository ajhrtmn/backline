//! Keymaps: Backline's own (the DAW spec's table), an editor-first one
//! (function keys pick modes and tools, letters edit at the cursor) and an
//! arranger-first one (Cmd shortcuts edit, letters open views and move the
//! transport), for hands used to either habit.
//!
//! **Single-key mode** (on by default) lets plain letters run commands. Off,
//! only keys with Ctrl/Cmd, the function keys, Space and the arrows do, so
//! typing into the song can't set anything off.

use crate::modes::EditMode;
use crate::zones::Tool;

/// Everything a key can do in the edit window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    PlayStop,
    Record,
    /// Play round and round, or don't.
    Cycle,
    /// The playhead back to the start of the song.
    ReturnToStart,
    Undo,
    Redo,
    Split,
    Join,
    Duplicate,
    /// Another track like the selected one, without its clips.
    DuplicateTrack,
    Delete,
    /// A stretch of an automation lane, to and from the clipboard.
    Copy,
    Cut,
    Paste,
    /// Write where the controls you moved stand into their lanes.
    Snapshot,
    NudgeLeft,
    NudgeRight,
    CycleTool,
    CycleMode,
    SetTool(Tool),
    SetMode(EditMode),
    ZoomIn,
    ZoomOut,
    ZoomToSelection,
    ZoomToFit,
    /// Every track and its lanes higher, or lower.
    TallerTracks,
    ShorterTracks,
    /// Every track in the window's height, and back to standard heights.
    FitTracks,
    StandardTracks,
    /// The selected track one place up or down the song.
    MoveTrackUp,
    MoveTrackDown,
    DefaultFades,
    FadeIn,
    FadeOut,
    TrimStartToCursor,
    TrimEndToCursor,
    Solo,
    Mute,
    /// Mute or unmute the selected clip (§2m).
    MuteClip,
    /// Low latency mode on or off.
    LowLatency,
    /// Listen at the level on a button of the bar, counted from 0.
    ListenAt(u8),
    /// The listening level before this one.
    ListenBack,
    /// The Settings window.
    Settings,
    GridFiner,
    GridCoarser,
    CheatSheet,
    ToggleSingleKey,
    /// Open or fold the selected track's take lanes.
    TakeLanes,
    /// Open or fold the selected track's automation lanes.
    AutoLanes,
    /// The take in the next lane down, or up.
    NextTake,
    PreviousTake,
    /// Put the chosen stretch of the chosen take on its track.
    UseTake,
    /// Hear the chosen take in place of its track.
    ListenToTake,
    /// Bounce in place: the time selection, the clip or the track.
    Bounce,
}

impl Action {
    /// What the cheat sheet says.
    pub fn describe(self) -> String {
        match self {
            Action::PlayStop => "Play / stop".into(),
            Action::Record => "Record, or punch in and out while playing".into(),
            Action::Cycle => "Cycle on / off".into(),
            Action::ReturnToStart => "Return to the start".into(),
            Action::Undo => "Undo".into(),
            Action::Redo => "Redo".into(),
            Action::Split => "Split at the playhead".into(),
            Action::Join => "Join clips".into(),
            Action::Duplicate => "Duplicate selection to the right".into(),
            Action::DuplicateTrack => "Duplicate the track, without its clips".into(),
            Action::Delete => "Delete selection".into(),
            Action::Copy => "Copy a stretch of automation".into(),
            Action::Cut => "Cut a stretch of automation".into(),
            Action::Paste => "Paste automation at the cursor".into(),
            Action::Snapshot => "Snapshot: write the controls you moved".into(),
            Action::NudgeLeft => "Nudge left by the grid".into(),
            Action::NudgeRight => "Nudge right by the grid".into(),
            Action::CycleTool => "Next edit tool".into(),
            Action::CycleMode => "Next edit mode".into(),
            Action::SetTool(t) => format!("{} tool", capital(t.as_str())),
            Action::SetMode(m) => format!("{} mode", capital(m.as_str())),
            Action::ZoomIn => "Zoom in".into(),
            Action::ZoomOut => "Zoom out".into(),
            Action::ZoomToSelection => "Zoom to selection, both ways".into(),
            Action::ZoomToFit => "Zoom to fit the song".into(),
            Action::TallerTracks => "Taller tracks".into(),
            Action::ShorterTracks => "Shorter tracks".into(),
            Action::FitTracks => "Fit every track in the window".into(),
            Action::StandardTracks => "Standard track heights".into(),
            Action::MoveTrackUp => "Move the track up".into(),
            Action::MoveTrackDown => "Move the track down".into(),
            Action::DefaultFades => "Default fades on the selection".into(),
            Action::FadeIn => "Fade in to the cursor".into(),
            Action::FadeOut => "Fade out from the cursor".into(),
            Action::TrimStartToCursor => "Trim start to the cursor".into(),
            Action::TrimEndToCursor => "Trim end to the cursor".into(),
            Action::Solo => "Solo selected tracks".into(),
            Action::Mute => "Mute selected tracks".into(),
            Action::MuteClip => "Mute / unmute the selected clip".into(),
            Action::LowLatency => "Low latency mode".into(),
            Action::ListenAt(n) => format!("Listening level {}", n + 1),
            Action::ListenBack => "The listening level before".into(),
            Action::Settings => "Settings".into(),
            Action::GridFiner => "Finer grid".into(),
            Action::GridCoarser => "Coarser grid".into(),
            Action::CheatSheet => "Show these keys".into(),
            Action::ToggleSingleKey => "Single-key mode on / off".into(),
            Action::TakeLanes => "Show / hide the track's takes".into(),
            Action::AutoLanes => "Show / hide the track's automation".into(),
            Action::NextTake => "Next take".into(),
            Action::PreviousTake => "Previous take".into(),
            Action::UseTake => "Put the selected stretch of a take on the track".into(),
            Action::ListenToTake => "Listen to a take / back to the track".into(),
            Action::Bounce => "Bounce in place".into(),
        }
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// A key with its modifiers. `key` is a name: a letter ("A"), a digit, "F1",
/// "Space", "Left", "Right", "Up", "Down", "Delete", "Backspace", "Minus",
/// "Plus", "Comma", "Period", "Semicolon", "Slash", "Question", "Escape", "Tab",
/// "Enter", "Home".
/// `cmd` is Ctrl on Windows and Linux, Cmd on a Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: &'static str,
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    pub const fn key(key: &'static str) -> Chord {
        Chord {
            key,
            cmd: false,
            shift: false,
            alt: false,
        }
    }
    pub const fn cmd(key: &'static str) -> Chord {
        Chord {
            key,
            cmd: true,
            shift: false,
            alt: false,
        }
    }
    pub const fn shift(key: &'static str) -> Chord {
        Chord {
            key,
            cmd: false,
            shift: true,
            alt: false,
        }
    }
    pub const fn cmd_shift(key: &'static str) -> Chord {
        Chord {
            key,
            cmd: true,
            shift: true,
            alt: false,
        }
    }
    pub const fn alt(key: &'static str) -> Chord {
        Chord {
            key,
            cmd: false,
            shift: false,
            alt: true,
        }
    }

    /// Plain letters, digits and punctuation: off in single-key mode's off state.
    pub fn is_single_key(&self) -> bool {
        !self.cmd
            && !self.alt
            && !matches!(
                self.key,
                "Space"
                    | "Left"
                    | "Right"
                    | "Up"
                    | "Down"
                    | "Delete"
                    | "Backspace"
                    | "Escape"
                    | "Tab"
                    | "Enter"
                    | "Home"
            )
            && !(self.key.starts_with('F')
                && self.key.len() > 1
                && self.key[1..].chars().all(|c| c.is_ascii_digit()))
    }

    /// "Ctrl+Shift+Z" (or "Cmd+…" on a Mac).
    pub fn label(&self, mac: bool) -> String {
        let mut s = String::new();
        if self.cmd {
            s += if mac { "Cmd+" } else { "Ctrl+" };
        }
        if self.alt {
            s += if mac { "Option+" } else { "Alt+" };
        }
        if self.shift {
            s += "Shift+";
        }
        s += self.key;
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preset {
    #[default]
    Backline,
    EditorFirst,
    ArrangerFirst,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Backline, Preset::EditorFirst, Preset::ArrangerFirst];

    pub fn as_str(self) -> &'static str {
        match self {
            Preset::Backline => "backline",
            Preset::EditorFirst => "editor-first",
            Preset::ArrangerFirst => "arranger-first",
        }
    }

    pub fn parse(s: &str) -> Option<Preset> {
        let s = s.trim().to_ascii_lowercase();
        Preset::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .or(match s.as_str() {
                "editor" => Some(Preset::EditorFirst),
                "arranger" => Some(Preset::ArrangerFirst),
                // Names sessions saved before Dec 20, 2026.
                "pro-tools-style" => Some(Preset::EditorFirst),
                "logic-style" => Some(Preset::ArrangerFirst),
                "default" => Some(Preset::Backline),
                _ => None,
            })
    }
}

/// Keys every preset shares.
const COMMON: &[(Chord, Action)] = &[
    (Chord::key("Space"), Action::PlayStop),
    (Chord::key("Enter"), Action::ReturnToStart),
    (Chord::key("Home"), Action::ReturnToStart),
    (Chord::cmd("Z"), Action::Undo),
    (Chord::cmd("C"), Action::Copy),
    (Chord::cmd("X"), Action::Cut),
    (Chord::cmd("V"), Action::Paste),
    (Chord::shift("W"), Action::Snapshot),
    (Chord::cmd("M"), Action::MuteClip),
    (Chord::alt("L"), Action::LowLatency),
    (Chord::alt("1"), Action::ListenAt(0)),
    (Chord::alt("2"), Action::ListenAt(1)),
    (Chord::alt("3"), Action::ListenAt(2)),
    (Chord::alt("4"), Action::ListenAt(3)),
    (Chord::alt("D"), Action::ListenBack),
    (Chord::cmd("D"), Action::DuplicateTrack),
    (Chord::cmd("Comma"), Action::Settings),
    (Chord::cmd_shift("Z"), Action::Redo),
    (Chord::key("Delete"), Action::Delete),
    (Chord::key("Backspace"), Action::Delete),
    (Chord::shift("Question"), Action::CheatSheet),
    (Chord::key("Question"), Action::CheatSheet),
    (Chord::cmd("Plus"), Action::ZoomIn),
    (Chord::cmd("Minus"), Action::ZoomOut),
    // Down is higher, as a track's bottom edge goes when it's dragged.
    (Chord::cmd("Down"), Action::TallerTracks),
    (Chord::cmd("Up"), Action::ShorterTracks),
    (Chord::alt("F"), Action::FitTracks),
    (Chord::alt("0"), Action::StandardTracks),
    (Chord::alt("Up"), Action::MoveTrackUp),
    (Chord::alt("Down"), Action::MoveTrackDown),
    (Chord::alt("K"), Action::ToggleSingleKey),
    (Chord::shift("T"), Action::TakeLanes),
    (Chord::shift("A"), Action::AutoLanes),
    (Chord::key("Down"), Action::NextTake),
    (Chord::key("Up"), Action::PreviousTake),
    (Chord::key("U"), Action::UseTake),
    (Chord::key("L"), Action::ListenToTake),
    (Chord::cmd("B"), Action::Bounce),
];

/// The DAW spec's table.
const BACKLINE: &[(Chord, Action)] = &[
    (Chord::key("C"), Action::Cycle),
    (Chord::key("R"), Action::Record),
    (Chord::key("D"), Action::Duplicate),
    (Chord::key("S"), Action::Solo),
    (Chord::key("M"), Action::Mute),
    (Chord::key("F"), Action::DefaultFades),
    (Chord::key("X"), Action::Split),
    (Chord::shift("X"), Action::SetTool(Tool::Scissors)),
    (Chord::key("J"), Action::Join),
    (Chord::key("T"), Action::CycleTool),
    (Chord::key("E"), Action::CycleMode),
    (Chord::key("Z"), Action::ZoomToSelection),
    (Chord::shift("Z"), Action::ZoomToFit),
    (Chord::key("A"), Action::NudgeLeft),
    (Chord::key("Q"), Action::NudgeRight),
    (Chord::key("Comma"), Action::GridCoarser),
    (Chord::key("Period"), Action::GridFiner),
];

/// Editor-first: function keys pick modes and tools; letters edit at the cursor.
const EDITOR_FIRST: &[(Chord, Action)] = &[
    (Chord::cmd_shift("L"), Action::Cycle),
    (Chord::key("F1"), Action::SetMode(EditMode::Shuffle)),
    (Chord::key("F2"), Action::SetMode(EditMode::Slip)),
    (Chord::key("F3"), Action::SetMode(EditMode::Spot)),
    (Chord::key("F4"), Action::SetMode(EditMode::Grid)),
    (Chord::key("F6"), Action::SetTool(Tool::Trim)),
    (Chord::key("F7"), Action::SetTool(Tool::Select)),
    (Chord::key("F8"), Action::SetTool(Tool::Gain)),
    (Chord::key("F9"), Action::SetTool(Tool::Scissors)),
    (Chord::key("F10"), Action::SetTool(Tool::Pencil)),
    (Chord::key("B"), Action::Split),
    (Chord::key("A"), Action::TrimStartToCursor),
    (Chord::key("S"), Action::TrimEndToCursor),
    (Chord::key("D"), Action::FadeIn),
    (Chord::key("G"), Action::FadeOut),
    (Chord::key("F"), Action::DefaultFades),
    (Chord::key("T"), Action::ZoomIn),
    (Chord::key("R"), Action::ZoomOut),
    (Chord::key("Minus"), Action::NudgeLeft),
    (Chord::key("Plus"), Action::NudgeRight),
    (Chord::cmd("R"), Action::Duplicate),
    (Chord::cmd("E"), Action::Split),
    (Chord::shift("M"), Action::Mute),
    (Chord::shift("S"), Action::Solo),
    (Chord::cmd("Space"), Action::Record),
];

/// Arranger-first: Cmd shortcuts for edits, letters for views and the transport.
const ARRANGER_FIRST: &[(Chord, Action)] = &[
    (Chord::key("C"), Action::Cycle),
    (Chord::key("R"), Action::Record),
    (Chord::cmd("T"), Action::Split),
    (Chord::cmd("J"), Action::Join),
    (Chord::cmd("R"), Action::Duplicate),
    (Chord::key("T"), Action::CycleTool),
    (Chord::key("S"), Action::Solo),
    (Chord::key("M"), Action::Mute),
    (Chord::key("Z"), Action::ZoomToSelection),
    (Chord::alt("Left"), Action::NudgeLeft),
    (Chord::alt("Right"), Action::NudgeRight),
    (Chord::cmd("Left"), Action::ZoomOut),
    (Chord::cmd("Right"), Action::ZoomIn),
    (Chord::key("E"), Action::CycleMode),
];

/// A keymap: a preset plus single-key mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keymap {
    pub preset: Preset,
    pub single_key: bool,
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap {
            preset: Preset::Backline,
            single_key: true,
        }
    }
}

impl Keymap {
    fn table(&self) -> impl Iterator<Item = &'static (Chord, Action)> {
        let own: &'static [(Chord, Action)] = match self.preset {
            Preset::Backline => BACKLINE,
            Preset::EditorFirst => EDITOR_FIRST,
            Preset::ArrangerFirst => ARRANGER_FIRST,
        };
        own.iter().chain(COMMON.iter())
    }

    /// What a key press does, if anything. Single keys are skipped when
    /// single-key mode is off (except the toggle itself and the cheat sheet).
    pub fn action(&self, chord: Chord) -> Option<Action> {
        let found = self.table().find(|(c, _)| {
            c.key.eq_ignore_ascii_case(chord.key)
                && c.cmd == chord.cmd
                && c.shift == chord.shift
                && c.alt == chord.alt
        })?;
        if !self.single_key && chord.is_single_key() && found.1 != Action::CheatSheet {
            return None;
        }
        Some(found.1)
    }

    /// The first key that does `action`, as a menu shows it.
    pub fn label_for(&self, action: Action, mac: bool) -> Option<String> {
        self.table()
            .find(|(c, a)| *a == action && (self.single_key || !c.is_single_key()))
            .map(|(c, _)| c.label(mac))
    }

    /// The cheat sheet (`?`): every key in this keymap, the preset's own first.
    pub fn cheat_sheet(&self, mac: bool) -> Vec<(String, String)> {
        self.table()
            .filter(|(c, _)| self.single_key || !c.is_single_key())
            .map(|(c, a)| (c.label(mac), a.describe()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_key_does_two_things_in_one_preset() {
        for preset in Preset::ALL {
            let mut seen = HashSet::new();
            for (c, a) in (Keymap {
                preset,
                single_key: true,
            })
            .table()
            {
                assert!(
                    seen.insert(*c),
                    "{} is bound twice in {} ({a:?})",
                    c.label(false),
                    preset.as_str()
                );
            }
        }
    }

    #[test]
    fn the_spec_table_is_in_the_backline_preset() {
        let k = Keymap::default();
        assert_eq!(k.action(Chord::key("x")), Some(Action::Split));
        assert_eq!(k.action(Chord::key("A")), Some(Action::NudgeLeft));
        assert_eq!(k.action(Chord::key("Q")), Some(Action::NudgeRight));
        assert_eq!(k.action(Chord::key("T")), Some(Action::CycleTool));
        assert_eq!(k.action(Chord::key("E")), Some(Action::CycleMode));
        assert_eq!(k.action(Chord::shift("Z")), Some(Action::ZoomToFit));
        assert_eq!(k.action(Chord::cmd_shift("Z")), Some(Action::Redo));
        assert_eq!(k.action(Chord::key("Y")), None);
    }

    #[test]
    fn cmd_d_duplicates_the_track_in_every_preset_and_clips_have_a_key_too() {
        for preset in Preset::ALL {
            for single_key in [true, false] {
                let k = Keymap { preset, single_key };
                assert_eq!(k.action(Chord::cmd("D")), Some(Action::DuplicateTrack));
            }
            let k = Keymap {
                preset,
                single_key: true,
            };
            assert!(k.label_for(Action::Duplicate, false).is_some());
        }
    }

    #[test]
    fn single_key_mode_off_keeps_letters_quiet() {
        let k = Keymap {
            single_key: false,
            ..Default::default()
        };
        assert_eq!(k.action(Chord::key("X")), None);
        assert_eq!(k.action(Chord::key("Space")), Some(Action::PlayStop));
        assert_eq!(k.action(Chord::cmd("Z")), Some(Action::Undo));
        assert_eq!(k.action(Chord::alt("K")), Some(Action::ToggleSingleKey));
        assert_eq!(k.action(Chord::key("Question")), Some(Action::CheatSheet));
        let pt = Keymap {
            preset: Preset::EditorFirst,
            single_key: false,
        };
        assert_eq!(
            pt.action(Chord::key("F1")),
            Some(Action::SetMode(EditMode::Shuffle)),
            "function keys still work"
        );
        assert!(k.cheat_sheet(false).iter().all(|(key, _)| key != "X"));
    }

    #[test]
    fn preset_names_round_trip_and_old_names_load() {
        for p in Preset::ALL {
            assert_eq!(Preset::parse(p.as_str()), Some(p));
        }
        assert_eq!(Preset::parse("pro-tools-style"), Some(Preset::EditorFirst));
        assert_eq!(Preset::parse("logic-style"), Some(Preset::ArrangerFirst));
        assert_eq!(Preset::parse(" Arranger "), Some(Preset::ArrangerFirst));
        assert_eq!(Preset::parse("nonsense"), None);
    }

    #[test]
    fn presets_differ_where_they_should() {
        let pt = Keymap {
            preset: Preset::EditorFirst,
            single_key: true,
        };
        let logic = Keymap {
            preset: Preset::ArrangerFirst,
            single_key: true,
        };
        assert_eq!(pt.action(Chord::key("B")), Some(Action::Split));
        assert_eq!(logic.action(Chord::cmd("T")), Some(Action::Split));
        assert_eq!(logic.action(Chord::alt("Left")), Some(Action::NudgeLeft));
        for p in Preset::ALL {
            assert_eq!(Preset::parse(p.as_str()), Some(p));
            assert!(!(Keymap {
                preset: p,
                single_key: true
            })
            .cheat_sheet(true)
            .is_empty());
        }
        assert_eq!(Chord::cmd_shift("Z").label(true), "Cmd+Shift+Z");
    }

    #[test]
    fn every_preset_plays_stops_and_goes_back_to_the_start() {
        for preset in Preset::ALL {
            for single_key in [true, false] {
                let k = Keymap { preset, single_key };
                assert_eq!(k.action(Chord::key("Space")), Some(Action::PlayStop));
                for key in ["Enter", "Home"] {
                    assert_eq!(
                        k.action(Chord::key(key)),
                        Some(Action::ReturnToStart),
                        "{key} in {} (single keys {single_key})",
                        preset.as_str()
                    );
                }
            }
        }
    }
}
