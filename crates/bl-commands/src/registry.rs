//! The list of commands, and `help`.

use crate::{Args, Context, Outcome, Result, Workspace};

/// How a command runs: it gets the song, its checked arguments and the clock.
pub type RunFn = fn(&mut dyn Workspace, &Args, &Context) -> Result<Outcome>;

/// One command: its name, how to call it, and what it does.
pub struct CommandSpec {
    /// Dotted name, e.g. `fader.set`. Families: `song`, `track`, `version`, `audio`.
    pub name: &'static str,
    /// Other names that also work (kept forever once published: scripts use them).
    pub aliases: &'static [&'static str],
    /// e.g. `fader.set <track> <dB>`.
    pub usage: &'static str,
    /// One sentence, shown by `help`.
    pub summary: &'static str,
    /// Fewest and most positional arguments.
    pub positional: (usize, usize),
    /// `--flag` names and whether each takes a value.
    pub flags: &'static [(&'static str, bool)],
    pub run: RunFn,
}

pub fn all_commands() -> impl Iterator<Item = &'static CommandSpec> {
    [
        HELP,
        crate::song::SPECS,
        crate::tracks::SPECS,
        crate::mixer::SPECS,
        crate::why::SPECS,
        crate::automation::SPECS,
        crate::versions::SPECS,
        crate::alternates::SPECS,
        crate::mend::SPECS,
        crate::compare::SPECS,
        crate::bring::SPECS,
        crate::history::SPECS,
        crate::songcomp::SPECS,
        crate::media::SPECS,
        crate::library::SPECS,
        crate::recording::SPECS,
        crate::taking::CYCLE,
        crate::taking::PUNCH,
        crate::taking::SPECS,
        crate::comping::SPECS,
        crate::taking::RECOVERY,
        crate::edit::SPECS,
        crate::tempo::SPECS,
        crate::sections::SPECS,
        crate::range::SPECS,
        crate::notes::SPECS,
        crate::timing::SPECS,
        crate::scale::SPECS,
        crate::routing::SPECS,
        crate::inserts::SPECS,
        crate::instruments::SPECS,
        crate::midifx::SPECS,
        crate::modulators::SPECS,
        crate::strips::SPECS,
        crate::templates::SPECS,
        crate::window::SPECS,
        crate::printing::SPECS,
        crate::patching::SPECS,
    ]
    .into_iter()
    .flatten()
}

/// Find a command by name or alias (case doesn't matter).
pub fn find_command(name: &str) -> Option<&'static CommandSpec> {
    all_commands().find(|c| {
        c.name.eq_ignore_ascii_case(name) || c.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}

/// `help` for one command, or the list of all of them.
pub fn help_text(name: Option<&str>) -> Option<String> {
    match name {
        Some(n) => find_command(n).map(|c| {
            let mut s = format!("{}\n  {}", c.usage, c.summary);
            if !c.aliases.is_empty() {
                s.push_str(&format!("\n  also: {}", c.aliases.join(", ")));
            }
            s
        }),
        None => {
            let width = all_commands().map(|c| c.usage.len()).max().unwrap_or(0);
            let mut s = String::from("Commands (put names with spaces in \"quotes\"):\n");
            for c in all_commands() {
                s.push_str(&format!("  {:width$}  {}\n", c.usage, c.summary));
            }
            Some(s.trim_end().to_string())
        }
    }
}

const HELP: &[CommandSpec] = &[CommandSpec {
    name: "help",
    aliases: &["?"],
    usage: "help [command]",
    summary: "List every command, or explain one.",
    positional: (0, 1),
    flags: &[],
    run: |_, a, _| match a.get(0) {
        None => Ok(Outcome::said(help_text(None).unwrap_or_default())),
        Some(n) => help_text(Some(n))
            .map(Outcome::said)
            .ok_or_else(|| crate::CommandError::Unknown(n.to_string())),
    },
}];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_and_aliases_are_unique_and_usages_start_with_the_name() {
        let mut seen = HashSet::new();
        for c in all_commands() {
            for n in std::iter::once(&c.name).chain(c.aliases) {
                assert!(seen.insert(n.to_ascii_lowercase()), "{n} is used twice");
            }
            assert!(
                c.usage.starts_with(c.name),
                "{}: usage should start with the name",
                c.name
            );
            assert!(c.positional.0 <= c.positional.1);
            assert!(
                c.summary.ends_with('.'),
                "{}: summary is a sentence",
                c.name
            );
        }
    }

    #[test]
    fn every_command_has_help() {
        let all = help_text(None).unwrap();
        for c in all_commands() {
            assert!(all.contains(c.usage));
            assert!(help_text(Some(c.name)).is_some());
        }
    }
}
