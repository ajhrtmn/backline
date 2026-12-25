//! Splitting a command line into words, and quoting words back.
//!
//! Words are separated by spaces. Double quotes group words with spaces
//! (`"Lead Vox"`); inside quotes, `\"` and `\\` are a literal quote and
//! backslash. A `#` at the start of a line makes it a comment.

use crate::{
    CommandError, Result, MAX_FILLED, MAX_FILLED_WORDS, MAX_LINE, MAX_WORDS, MAX_WRITTEN,
    MAX_WRITTEN_WORDS,
};

/// A line for a log or a message: whole if it's a normal one, else its start
/// and how long it was. Written moves and pasted automation can be megabytes.
pub fn brief(line: &str) -> std::borrow::Cow<'_, str> {
    const MOST: usize = 1_000;
    if line.len() <= MOST {
        return line.into();
    }
    let mut end = 900;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… ({} bytes)", &line[..end], line.len()).into()
}

pub fn tokenize(line: &str) -> Result<Vec<String>> {
    // Written automation is long, and nobody types it.
    let written = ["auto.write ", "auto.paste "];
    let (longest, most) = if written.iter().any(|w| line.starts_with(w)) {
        (MAX_WRITTEN, MAX_WRITTEN_WORDS + 1)
    } else if line.starts_with("auto.fill ") {
        // And four flags with their values.
        (MAX_FILLED, MAX_FILLED_WORDS + 9)
    } else {
        (MAX_LINE, MAX_WORDS)
    };
    if line.len() > longest {
        return Err(CommandError::Syntax(format!(
            "that line is too long ({} bytes; the most is {longest})",
            line.len()
        )));
    }
    if line.trim_start().starts_with('#') {
        return Ok(Vec::new());
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quoted = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                in_word = true;
            }
            '\\' if quoted => match chars.next() {
                Some(next) => word.push(next),
                None => break, // reported below as an open quote
            },
            c if c.is_whitespace() && !quoted => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            c if c.is_control() => {
                return Err(CommandError::Syntax(
                    "that line has a control character in it".into(),
                ))
            }
            c => {
                word.push(c);
                in_word = true;
            }
        }
        if words.len() > most {
            break;
        }
    }
    if quoted {
        return Err(CommandError::Syntax(
            "a quote (\") is opened but not closed".into(),
        ));
    }
    if in_word {
        words.push(word);
    }
    if words.len() > most {
        return Err(CommandError::Syntax(format!(
            "that line has too many words (the most is {most})"
        )));
    }
    Ok(words)
}

/// Quote a word so [`tokenize`] gives it back unchanged.
pub fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && !word.starts_with('#')
        && word
            .chars()
            .all(|c| !c.is_whitespace() && c != '"' && c != '\\');
    if plain {
        return word.to_string();
    }
    let mut out = String::with_capacity(word.len() + 2);
    out.push('"');
    for c in word.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_for_a_log_between_two_letters() {
        assert_eq!(brief("fader.set Vox -3"), "fader.set Vox -3");
        for by in 0..4 {
            let long = format!("{}{}", "x".repeat(by), "ü€𝄞".repeat(200_000));
            let b = brief(&long);
            assert!(
                b.len() < 1_000 && b.ends_with(&format!("({} bytes)", long.len())),
                "{b}"
            );
        }
    }

    #[test]
    fn words_quotes_and_comments() {
        assert_eq!(
            tokenize(r#"fader.set "Lead Vox" -3.5"#).unwrap(),
            vec!["fader.set", "Lead Vox", "-3.5"]
        );
        assert_eq!(
            tokenize(r#"song.title "say \"hi\" \\ bye""#).unwrap(),
            vec!["song.title", r#"say "hi" \ bye"#]
        );
        assert_eq!(tokenize(r#"a "" b"#).unwrap(), vec!["a", "", "b"]);
        assert!(tokenize("   # a comment").unwrap().is_empty());
        assert!(tokenize("").unwrap().is_empty());
        assert!(tokenize(r#"song.title "open"#).is_err());
        assert!(tokenize("x\u{7}y").is_err());
        assert!(tokenize(&"w ".repeat(MAX_WORDS + 1)).is_err());
        assert!(tokenize(&"x".repeat(MAX_LINE + 1)).is_err());
    }

    #[test]
    fn quoting_round_trips() {
        for w in [
            "plain",
            "two words",
            "",
            "#hash",
            r#"q"uote"#,
            r"back\slash",
            "🎸 é",
        ] {
            assert_eq!(tokenize(&quote(w)).unwrap(), vec![w.to_string()], "{w:?}");
        }
    }
}
