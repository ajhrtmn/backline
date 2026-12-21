//! An explainer page: a little Markdown, read strictly enough that a typo
//! is a test failure with a line number, and bounded so no text, however
//! odd, costs more than its length.

use crate::figure::Figure;

/// The longest page, bytes.
const MAX_PAGE: usize = 64 * 1024;
const MAX_SECTIONS: usize = 64;

/// One thing explained.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Section {
    /// What it's called by: a plugin's setting ids, or a control's name.
    /// Several settings can share an explanation. Empty only on a page's
    /// own introduction.
    pub ids: Vec<String>,
    pub name: String,
    pub text: Vec<String>,
    pub figure: Option<Figure>,
    pub tips: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The file's name, without `.md`.
    pub key: String,
    pub intro: Section,
    pub sections: Vec<Section>,
}

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

impl Section {
    pub(crate) fn has_word(&self, w: &str) -> bool {
        self.ids.iter().any(|i| i.eq_ignore_ascii_case(w)) || words(&self.name).any(|n| n == w)
    }

    /// How well typed words name this: a whole id or name beats a part.
    pub(crate) fn fit(&self, want: &[String]) -> u32 {
        let hits = want.iter().filter(|w| self.has_word(w)).count() as u32;
        let named = words(&self.name).all(|n| want.contains(&n))
            || self.ids.iter().any(|i| want.contains(&i.to_lowercase()));
        if hits == 0 {
            0
        } else {
            hits * 2 + u32::from(named)
        }
    }
}

impl Page {
    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.ids.iter().any(|i| i == id))
    }

    pub(crate) fn has_word(&self, w: &str) -> bool {
        self.key.eq_ignore_ascii_case(w) || self.intro.has_word(w)
    }

    pub(crate) fn fit(&self, want: &[String]) -> u32 {
        let hits = want.iter().filter(|w| self.has_word(w)).count() as u32;
        let named = want.contains(&self.key) || words(&self.intro.name).all(|n| want.contains(&n));
        if hits == 0 {
            0
        } else {
            hits * 2 + u32::from(named)
        }
    }

    /// Read a page; an error says which line.
    pub fn parse(key: &str, text: &str) -> Result<Page, String> {
        if text.len() > MAX_PAGE {
            return Err(format!("{key}: longer than {MAX_PAGE} bytes"));
        }
        let mut page = Page {
            key: key.to_owned(),
            intro: Section::default(),
            sections: Vec::new(),
        };
        // The paragraph or tip being read, joined line by line.
        let mut open = String::new();
        let mut lines = text.lines().enumerate();
        while let Some((n, line)) = lines.next() {
            let fail = |what: &str| Err(format!("{key}, line {}: {what}", n + 1));
            let line = line.trim();
            let starts = line.is_empty() || line.starts_with('#') || line.starts_with("```");
            if starts || line.starts_with("Try: ") {
                close(&mut open, &mut page);
            }
            if line.is_empty() {
                continue;
            }
            if let Some(h) = line.strip_prefix("## ") {
                if page.intro.name.is_empty() {
                    return fail("the page starts with # and its name");
                }
                let Some((ids, name)) = h.split_once(": ") else {
                    return fail("a section starts with ## id: Name");
                };
                let ids: Vec<String> = ids.split(',').map(|i| i.trim().to_owned()).collect();
                let plain = |i: &String| {
                    !i.is_empty() && i.chars().all(|c| c.is_alphanumeric() || c == '_')
                };
                if !ids.iter().all(plain) {
                    return fail("an id is letters, digits and _");
                }
                if ids.iter().any(|i| page.section(i).is_some()) {
                    return fail("that id is already on this page");
                }
                if page.sections.len() == MAX_SECTIONS {
                    return fail("too many sections");
                }
                page.sections.push(Section {
                    ids,
                    name: name.trim().to_owned(),
                    ..Section::default()
                });
            } else if let Some(h) = line.strip_prefix("# ") {
                if !page.intro.name.is_empty() {
                    return fail("a page has one name");
                }
                page.intro.name = h.trim().to_owned();
            } else if line.starts_with('#') {
                return fail("only # and ## headings are used");
            } else if page.intro.name.is_empty() {
                return fail("the page starts with # and its name");
            } else if line == "```figure" {
                let mut figure = Figure::default();
                loop {
                    let Some((n, l)) = lines.next() else {
                        return fail("this figure never ends (close it with ```)");
                    };
                    let l = l.trim();
                    if l == "```" {
                        break;
                    }
                    if !l.is_empty() {
                        figure
                            .line(l)
                            .map_err(|e| format!("{key}, line {}: {e}", n + 1))?;
                    }
                }
                let s = page.last();
                if s.figure.replace(figure).is_some() {
                    return fail("one figure each, please");
                }
            } else if line.starts_with("```") {
                return fail("only ```figure blocks are used");
            } else {
                if !open.is_empty() {
                    open.push(' ');
                }
                open.push_str(line);
            }
        }
        close(&mut open, &mut page);
        if page.intro.name.is_empty() {
            return Err(format!("{key}: the page starts with # and its name"));
        }
        Ok(page)
    }

    fn last(&mut self) -> &mut Section {
        self.sections.last_mut().unwrap_or(&mut self.intro)
    }
}

/// End the paragraph or tip being read.
fn close(open: &mut String, page: &mut Page) {
    if open.is_empty() {
        return;
    }
    let text = std::mem::take(open);
    let s = page.last();
    match text.strip_prefix("Try: ") {
        Some(tip) => s.tips.push(tip.trim().to_owned()),
        None => s.text.push(text),
    }
}
