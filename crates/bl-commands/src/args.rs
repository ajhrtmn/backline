//! A command's words, checked against its [`CommandSpec`]: positional
//! arguments in order, plus `--flags` (some take a value).

use crate::registry::CommandSpec;
use crate::syntax::Word;
use crate::{CommandError, Result};

pub struct Args {
    spec: &'static CommandSpec,
    positional: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    pub(crate) fn parse(spec: &'static CommandSpec, words: &[Word]) -> Result<Self> {
        let mut positional = Vec::new();
        let mut flags: Vec<(String, Option<String>)> = Vec::new();
        let mut i = 0;
        while i < words.len() {
            let w = &words[i];
            if let Some(name) = (w.text.strip_prefix("--")).filter(|n| !n.is_empty() && !w.quoted) {
                let Some(&(_, takes_value)) = spec.flags.iter().find(|(f, _)| *f == name) else {
                    return Err(usage(spec, format!("{} has no --{name} option", spec.name)));
                };
                if flags.iter().any(|(f, _)| f == name) {
                    return Err(usage(spec, format!("--{name} is given twice")));
                }
                let value = if takes_value {
                    i += 1;
                    Some(
                        words
                            .get(i)
                            .map(|w| w.text.clone())
                            .ok_or_else(|| usage(spec, format!("--{name} needs a value")))?,
                    )
                } else {
                    None
                };
                flags.push((name.to_string(), value));
            } else {
                positional.push(w.text.clone());
            }
            i += 1;
        }
        let (min, max) = spec.positional;
        if positional.len() < min {
            return Err(usage(spec, format!("{} needs more to go on", spec.name)));
        }
        if positional.len() > max {
            return Err(usage(
                spec,
                format!(
                    "{} got more than it expected (put names with spaces in quotes)",
                    spec.name
                ),
            ));
        }
        Ok(Args {
            spec,
            positional,
            flags,
        })
    }

    /// A usage error for this command.
    pub fn wrong(&self, message: impl Into<String>) -> CommandError {
        usage(self.spec, message.into())
    }

    pub fn get(&self, i: usize) -> Option<&str> {
        self.positional.get(i).map(String::as_str)
    }

    /// Positional argument `i`, which the spec guarantees is present.
    pub fn at(&self, i: usize) -> &str {
        self.get(i).unwrap_or("")
    }

    pub fn count(&self) -> usize {
        self.positional.len()
    }

    /// A finite number; `what` names it in the error.
    pub fn number(&self, i: usize, what: &str) -> Result<f64> {
        let s = self.at(i);
        parse_number(s).ok_or_else(|| self.wrong(format!("{what} should be a number, not \"{s}\"")))
    }

    pub fn flag(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(f, _)| f == name)
            .and_then(|(_, v)| v.as_deref())
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(f, _)| f == name)
    }
}

/// Parse a number people might type: "-3.5", "+2", "0". Rejects NaN and
/// infinity (they'd only ever be typos).
pub(crate) fn parse_number(s: &str) -> Option<f64> {
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

fn usage(spec: &CommandSpec, message: String) -> CommandError {
    CommandError::Usage {
        message,
        usage: spec.usage.to_string(),
    }
}
