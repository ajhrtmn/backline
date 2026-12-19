//! What's safe to show on screen (plan §2i).
//!
//! AJ live-streams making music and building Backline, so anything drawn or
//! printed may end up on a stream. Two levels:
//! - **always**: the home folder is shown as `~`;
//! - **stream-safe mode**: paths are cut to their last two parts
//!   (`…/Audio Files/kick.wav`), and the user's name, machine name and email
//!   addresses are replaced in any text.
//!
//! Stream-safe mode is one switch for the whole process ([`set_stream_safe`]),
//! turned on by the app's toggle, `backline --stream-safe`, or the
//! `BACKLINE_STREAM_SAFE=1` environment variable.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

static STREAM_SAFE: AtomicBool = AtomicBool::new(false);

pub fn set_stream_safe(on: bool) {
    STREAM_SAFE.store(on, Ordering::Relaxed);
}

pub fn stream_safe() -> bool {
    STREAM_SAFE.load(Ordering::Relaxed)
}

/// Turn stream-safe mode on if `BACKLINE_STREAM_SAFE` is set to 1/true/on.
pub fn init_from_env() {
    if let Ok(v) = std::env::var("BACKLINE_STREAM_SAFE") {
        if matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        ) {
            set_stream_safe(true);
        }
    }
}

/// The parts of the environment that identify the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub home: Option<String>,
    pub user: Option<String>,
    pub machine: Option<String>,
}

impl Identity {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        Identity {
            home: var("HOME").or_else(|| var("USERPROFILE")),
            user: var("USER").or_else(|| var("USERNAME")),
            machine: var("COMPUTERNAME").or_else(|| var("HOSTNAME")),
        }
    }
}

/// A path for display: `~` for the home folder; in stream-safe mode only the
/// last two parts.
pub fn display_path(path: &Path) -> String {
    display_path_with(path, &Identity::from_env(), stream_safe())
}

pub fn display_path_with(path: &Path, id: &Identity, safe: bool) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if safe {
        let parts: Vec<&str> = text.split('/').filter(|p| !p.is_empty()).collect();
        return match parts.len() {
            0 => "…".into(),
            1 => format!("…/{}", parts[0]),
            n => format!("…/{}/{}", parts[n - 2], parts[n - 1]),
        };
    }
    match &id.home {
        Some(home) => {
            let home = home.replace('\\', "/");
            let home = home.trim_end_matches('/');
            if !home.is_empty() && starts_with_ignore_case(&text, home) {
                format!("~{}", &text[home.len()..])
            } else {
                text
            }
        }
        None => text,
    }
}

/// Text for display: in stream-safe mode, home folders, the user's and
/// machine's names and email addresses are replaced. Outside it, unchanged.
pub fn redact(text: &str) -> String {
    if stream_safe() {
        redact_with(text, &Identity::from_env())
    } else {
        text.to_string()
    }
}

pub fn redact_with(text: &str, id: &Identity) -> String {
    let mut s = text.to_string();
    if let Some(home) = &id.home {
        for form in [
            home.clone(),
            home.replace('\\', "/"),
            home.replace('/', "\\"),
        ] {
            if form.len() >= 3 {
                s = replace_ignore_case(&s, &form, "~");
            }
        }
    }
    // Short names would match ordinary words ("al" in "all"), so only
    // names of 3+ characters are replaced.
    for (name, with) in [(&id.user, "user"), (&id.machine, "computer")] {
        if let Some(n) = name.as_deref().filter(|n| n.chars().count() >= 3) {
            s = replace_word_ignore_case(&s, n, with);
        }
    }
    hide_emails(&s)
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn replace_ignore_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let lower_text = text.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower_text[at..].find(&lower_needle) {
        let start = at + i;
        out.push_str(&text[at..start]);
        out.push_str(with);
        at = start + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// Like [`replace_ignore_case`], but only where `needle` isn't part of a longer
/// word ("pat" in "Users\pat" yes, in "patterns" no).
fn replace_word_ignore_case(text: &str, needle: &str, with: &str) -> String {
    let lower_text = text.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut from = 0;
    while let Some(i) = lower_text[from..].find(&lower_needle) {
        let start = from + i;
        let end = start + needle.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !word(before) && !word(after) {
            out.push_str(&text[at..start]);
            out.push_str(with);
            at = end;
        }
        from = start + lower_needle.chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[at..]);
    out
}

/// Replace anything shaped like an email address with `[email]`.
fn hide_emails(text: &str) -> String {
    let is_part = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            // Walk back over the local part already copied, forward over the domain.
            let local = out.chars().rev().take_while(|c| is_part(*c)).count();
            let mut j = i + 1;
            while j < chars.len() && is_part(chars[j]) {
                j += 1;
            }
            let domain: String = chars[i + 1..j].iter().collect();
            let domain = domain.trim_end_matches('.');
            if local > 0 && domain.contains('.') && !domain.starts_with('.') {
                for _ in 0..local {
                    out.pop();
                }
                out.push_str("[email]");
                i = i + 1 + domain.len();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Identity {
        Identity {
            home: Some(r"C:\Users\pat".into()),
            user: Some("pat".into()),
            machine: Some("STUDIO-PC".into()),
        }
    }

    #[test]
    fn paths_show_home_as_tilde_and_stream_safe_cuts_them() {
        let p = Path::new(r"C:\Users\pat\Music\Night Drive.backline");
        assert_eq!(
            display_path_with(p, &me(), false),
            "~/Music/Night Drive.backline"
        );
        assert_eq!(
            display_path_with(p, &me(), true),
            "…/Music/Night Drive.backline"
        );
        assert_eq!(display_path_with(Path::new("/x"), &me(), true), "…/x");
        assert_eq!(
            display_path_with(Path::new("D:/Songs/a.wav"), &me(), false),
            "D:/Songs/a.wav"
        );
    }

    #[test]
    fn names_homes_and_emails_are_hidden() {
        let t = "saved C:/Users/pat/Music/x and C:\\Users\\PAT\\y on STUDIO-PC for pat (mail pat.smith+demo@example.co.uk), all patterns";
        let r = redact_with(t, &me());
        assert_eq!(
            r,
            "saved ~/Music/x and ~\\y on computer for user (mail [email]), all patterns"
        );
        assert_eq!(
            redact_with("a@b and @handle and x@localhost", &me()),
            "a@b and @handle and x@localhost"
        );
        assert_eq!(redact_with("", &me()), "");
        let short = Identity {
            user: Some("al".into()),
            ..Default::default()
        };
        assert_eq!(redact_with("all good", &short), "all good");
    }
}
