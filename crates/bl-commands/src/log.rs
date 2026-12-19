//! The command log: every command that changed the song, in order, as text.
//!
//! Replaying a log on the song it started from gives the same song. That
//! makes logs useful for bug reports ("attach the log"), for teaching (play
//! back how a mix was built) and as tests.

use crate::{run, CommandError, Context, Outcome, Result, Workspace};

const HEADER: &str = "# Backline command log v1";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CommandLog {
    lines: Vec<String>,
}

/// Where a replay stopped, and why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {error}")]
pub struct ReplayError {
    /// 1-based line number in the log text.
    pub line: usize,
    pub error: CommandError,
}

impl CommandLog {
    /// Run a command and, if it changed the song, record it.
    pub fn run(&mut self, ws: &mut dyn Workspace, line: &str, ctx: &Context) -> Result<Outcome> {
        let out = run(ws, line, ctx)?;
        if out.changed {
            self.lines.push(line.trim().to_string());
        }
        Ok(out)
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from(HEADER);
        s.push('\n');
        for l in &self.lines {
            s.push_str(l);
            s.push('\n');
        }
        s
    }

    /// Run every line of a log or script, stopping at the first error.
    /// Returns how many commands changed the song.
    pub fn replay(
        ws: &mut dyn Workspace,
        text: &str,
        ctx: &Context,
    ) -> std::result::Result<usize, ReplayError> {
        let mut changed = 0;
        for (i, line) in text.lines().enumerate() {
            match run(ws, line, ctx) {
                Ok(o) => changed += o.changed as usize,
                Err(error) => return Err(ReplayError { line: i + 1, error }),
            }
        }
        Ok(changed)
    }
}
