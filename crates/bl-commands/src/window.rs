//! Window commands: they change how one window behaves, not the song, so
//! they never reach the command log or the undo history. A window runs a
//! line through [`window_command`] first; the CLI and scripts, which have
//! no window, get a plain refusal from the registry entry.

use crate::{args::Args, registry::CommandSpec, tokenize, CommandError, Result};

/// A change to the window that ran the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowChange {
    /// Musical typing on (`Some(true)`), off, or toggled (`None`).
    MusicalTyping(Option<bool>),
}

/// If `line` is a window command, what it asks the window to do (or why
/// it can't); `None` for every other line.
pub fn window_command(line: &str) -> Option<Result<WindowChange>> {
    let words = match tokenize(line) {
        Ok(w) => w,
        Err(_) => return None,
    };
    let (name, rest) = words.split_first()?;
    let spec = crate::find_command(name)?;
    // By name: a `const` slice has no single address to compare.
    if !SPECS.iter().any(|s| s.name == spec.name) {
        return None;
    }
    Some(Args::parse(spec, rest).and_then(|a| match spec.name {
        "keys.musical" => Ok(WindowChange::MusicalTyping(match a.get(0) {
            None => None,
            Some(w) => Some(on_off(spec, w)?),
        })),
        _ => Err(CommandError::Failed(format!(
            "{} isn't a window command",
            spec.name
        ))),
    }))
}

fn on_off(spec: &CommandSpec, w: &str) -> Result<bool> {
    match w.to_ascii_lowercase().as_str() {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        _ => Err(CommandError::Usage {
            message: format!("\"{w}\" isn't on or off"),
            usage: spec.usage.into(),
        }),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[CommandSpec {
    name: "keys.musical",
    aliases: &["musical"],
    usage: "keys.musical [on|off]",
    summary: "Play the selected instrument track from the computer keyboard (A-; white keys, W-P black, Z/X octave, C/V velocity).",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "musical typing needs a Backline window to type into".into(),
        ))
    },
}];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn musical_typing_turns_on_off_and_toggles() {
        use WindowChange::MusicalTyping;
        assert_eq!(
            window_command("keys.musical on").unwrap().unwrap(),
            MusicalTyping(Some(true))
        );
        assert_eq!(
            window_command("musical OFF").unwrap().unwrap(),
            MusicalTyping(Some(false))
        );
        assert_eq!(
            window_command("keys.musical").unwrap().unwrap(),
            MusicalTyping(None)
        );
        assert!(window_command("keys.musical maybe").unwrap().is_err());
        assert!(window_command("keys.musical on off").unwrap().is_err());
    }

    #[test]
    fn other_lines_are_not_window_commands() {
        for l in [
            "",
            "track.add audio x",
            "keys",
            "\"unterminated",
            "help keys.musical",
        ] {
            assert!(window_command(l).is_none(), "{l}");
        }
    }

    #[test]
    fn without_a_window_it_says_so() {
        let mut p = bl_model::Project::new(Some(1)).unwrap();
        let e = crate::run(&mut p, "keys.musical on", &crate::Context { now_ms: 0 }).unwrap_err();
        assert!(e.to_string().contains("window"), "{e}");
    }
}
