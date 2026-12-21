//! "What is this doing?" (plan §2b): a plain-words explanation, a small
//! figure and things to try, for every built-in plugin setting, mixer
//! control and edit tool.
//!
//! The words live in `content/explainers`, one Markdown file per topic, so
//! anyone can improve them without knowing Rust (its README has the format).
//! They're built into the program. A topic is named by its file and a
//! section in it: `compressor`, `compressor.ratio`, `mixer.fader`.
//!
//! Plugins Backline doesn't make get their category's explainer
//! ([`plugin_topic`]): what a compressor does is true of all of them.

mod figure;
mod page;

pub use figure::{Figure, Label, Stroke, MAX_POINTS, MAX_STROKES};
pub use page::{Page, Section};

use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/files.rs"));

/// What a card shows.
#[derive(Debug, Clone, Copy)]
pub struct Card<'a> {
    /// The topic's name in full: `compressor.ratio`.
    pub page: &'a Page,
    /// The section, or `None` for the page itself.
    pub section: Option<&'a Section>,
}

impl<'a> Card<'a> {
    fn body(&self) -> &'a Section {
        self.section.unwrap_or(&self.page.intro)
    }

    pub fn name(&self) -> &'a str {
        &self.body().name
    }

    /// Its paragraphs.
    pub fn text(&self) -> &'a [String] {
        &self.body().text
    }

    /// The first sentence, for a tooltip.
    pub fn short(&self) -> &'a str {
        let first = self.text().first().map_or("", String::as_str);
        let end = first.find(". ").map_or(first.len(), |i| i + 1);
        &first[..end]
    }

    pub fn figure(&self) -> Option<&'a Figure> {
        self.body().figure.as_ref()
    }

    /// Things to try and listen for.
    pub fn tips(&self) -> &'a [String] {
        &self.body().tips
    }

    /// The card's own topic.
    pub fn topic(&self) -> String {
        match self.section {
            Some(s) => format!("{}.{}", self.page.key, s.ids[0]),
            None => self.page.key.clone(),
        }
    }

    /// As plain text, for the command line.
    pub fn plain(&self) -> String {
        let mut out = match self.section {
            Some(s) => format!("{}: {}", self.page.intro.name, s.name),
            None => self.page.intro.name.clone(),
        };
        for p in self.text() {
            out.push_str("\n\n");
            out.push_str(p);
        }
        for t in self.tips() {
            out.push_str("\n\nTry: ");
            out.push_str(t);
        }
        if self.section.is_none() && !self.page.sections.is_empty() {
            let names: Vec<&str> = self
                .page
                .sections
                .iter()
                .map(|s| s.ids[0].as_str())
                .collect();
            out.push_str(&format!(
                "\n\nMore: explain {} <{}>",
                self.page.key,
                names.join("|")
            ));
        }
        out
    }
}

/// Every page, in file order. A page that doesn't parse is left out; the
/// tests keep that from ever shipping.
pub fn pages() -> &'static [Page] {
    static PAGES: OnceLock<Vec<Page>> = OnceLock::new();
    PAGES.get_or_init(|| {
        let read = |(key, text): &(&str, &str)| Page::parse(key, text).ok();
        FILES.iter().filter_map(read).collect()
    })
}

/// The card for exactly this topic (`compressor.ratio`).
pub fn card(topic: &str) -> Option<Card<'static>> {
    let (key, id) = match topic.split_once('.') {
        Some((k, i)) => (k, Some(i)),
        None => (topic, None),
    };
    let page = pages().iter().find(|p| p.key == key)?;
    let section = match id {
        None => None,
        Some(id) => Some(page.section(id)?),
    };
    Some(Card { page, section })
}

/// What someone typed, as a topic: `ratio`, `compressor ratio`,
/// `Low latency`. Several fits are all returned, best first; none is empty.
pub fn search(words: &str) -> Vec<Card<'static>> {
    let want: Vec<String> = words
        .chars()
        .take(200)
        .collect::<String>()
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    if want.is_empty() {
        return Vec::new();
    }
    if let Some(c) = card(words.trim()) {
        return vec![c];
    }
    let mut found: Vec<(u32, Card)> = Vec::new();
    for page in pages() {
        let cards = std::iter::once(None).chain(page.sections.iter().map(Some));
        for section in cards {
            let own = section.map_or(0, |s| s.fit(&want));
            let of_page = page.fit(&want);
            // Every word must fit somewhere, and a section must add one.
            let all = want
                .iter()
                .all(|w| page.has_word(w) || section.is_some_and(|s| s.has_word(w)));
            let score = match section {
                Some(_) if own == 0 => continue,
                Some(_) => own * 2 + of_page,
                None => of_page * 2 + 1,
            };
            if all {
                found.push((score, Card { page, section }));
            }
        }
    }
    // Best first; equal ones keep the page order.
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    let best = found.first().map_or(0, |f| f.0);
    found.retain(|f| f.0 == best);
    found.into_iter().map(|(_, c)| c).collect()
}

/// The page for a plugin: its own, or for one Backline doesn't make, its
/// category's, by the words in its group and name.
pub fn plugin_topic(kind: &str, group: &str, name: &str) -> String {
    if pages().iter().any(|p| p.key == kind) {
        return kind.to_owned();
    }
    let category = |said: &str| {
        let said: String = said.chars().take(200).collect::<String>().to_lowercase();
        let has = |stem: &&str| {
            said.split(|c: char| !c.is_alphanumeric())
                .any(|word| word.starts_with(stem))
        };
        CATEGORIES.iter().find(|(_, stems)| stems.iter().any(has))
    };
    // Its group knows better than its name ("Tape Delay" is a delay).
    let found = category(group).or_else(|| category(name));
    format!("plugins.{}", found.map_or("other", |(id, _)| id))
}

/// Sections of `plugins.md`, with how the words that give them away start. The
/// first that fits wins, so the more particular come first.
const CATEGORIES: &[(&str, &[&str])] = &[
    (
        "instrument",
        &["instrument", "synth", "sampler", "piano", "drum"],
    ),
    ("dither", &["dither"]),
    ("tape", &["console", "tape", "channel"]),
    ("reverb", &["reverb", "room", "plate", "hall"]),
    ("delay", &["delay", "echo"]),
    ("saturation", &["satur", "distort", "drive", "fuzz", "amp"]),
    ("stereo", &["stereo", "imag", "width"]),
    (
        "modulation",
        &["modulat", "chorus", "flang", "phase", "tremolo", "vibrato"],
    ),
    (
        "dynamics",
        &[
            "dynamic", "compress", "limit", "gate", "expander", "de-ess", "deess",
        ],
    ),
    ("filter", &["filter"]),
    ("eq", &["eq"]),
    ("utility", &["util", "tool", "analy", "meter"]),
];

#[cfg(test)]
mod tests;
