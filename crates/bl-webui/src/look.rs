//! A look: a theme's colours, what's on the tracks' headers and the faders'
//! caps, as one small file to pass on (docs/milestones/M6b-ux.md, "Wanted:
//! colours, themes"). It holds looks only, nothing that runs. A file comes
//! from outside, so all of it is doubted: its size, every field and every
//! number; a damaged one is refused whole, and what a newer Backline put in
//! is skipped and said.

use crate::cap::{Cap, Tint};
use crate::header::{self, Part};
use crate::palette::{hex, to_hex, Palette, KEYS};
use serde_json::{json, Map, Value};

/// No look is near this big; a bigger file isn't read.
pub const MOST_BYTES: usize = 16 * 1024;
/// Letters in a look's name.
pub const MOST_NAME: usize = 40;
/// What its file's name ends in.
pub const ENDING: &str = ".backline-look";
/// Newer files may have more in them than this knows.
const FORMAT: u64 = 1;
/// How many skipped things are named; the rest are counted.
const MOST_SAID: usize = 4;

/// What's `None` stays as it is when the look is put on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    pub name: String,
    pub palette: Option<Palette>,
    pub parts: Option<Vec<Part>>,
    pub width: Option<f32>,
    pub cap: Option<Cap>,
    pub tint: Option<Tint>,
    /// Controls in the track's colour.
    pub tracks: Option<bool>,
}

/// A look that was read, and what there is to say about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub look: Look,
    pub notes: Vec<String>,
}

/// Is this a look's file, by its name?
pub fn is_look(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(ENDING)
}

/// The name its file gets, good on every system.
pub fn file_name(look: &str) -> String {
    bl_assets::safe_file_name(look) + ENDING
}

/// One line, nothing unseen in it, not too long; `None` if nothing is left.
pub fn clean_name(s: &str) -> Option<String> {
    let unseen = |c: &char| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
    };
    // No need to look at more than could be kept.
    let some: String = s.chars().take(8 * MOST_NAME).collect();
    let words: Vec<String> = some
        .split_whitespace()
        .map(|w| w.chars().filter(|c| !unseen(c)).collect())
        .filter(|w: &String| !w.is_empty())
        .collect();
    let name: String = words.join(" ").chars().take(MOST_NAME).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

impl Look {
    fn value(&self) -> Value {
        let mut m = Map::new();
        m.insert("backline_look".into(), json!(FORMAT));
        m.insert("name".into(), json!(self.name));
        if let Some(p) = &self.palette {
            let named = KEYS.iter().zip(p.colours);
            let named: Map<_, _> = named
                .map(|(k, c)| ((*k).to_owned(), json!(to_hex(c))))
                .collect();
            m.insert("colours".into(), Value::Object(named));
            m.insert("tracks".into(), json!(p.tracks.map(to_hex)));
        }
        let mut h = Map::new();
        if let Some(parts) = &self.parts {
            let parts: Vec<_> = parts.iter().map(|p| p.as_str()).collect();
            h.insert("parts".into(), json!(parts));
        }
        if let Some(w) = self.width.filter(|w| w.is_finite()) {
            h.insert("width".into(), json!(w.round() as i64));
        }
        if !h.is_empty() {
            m.insert("header".into(), Value::Object(h));
        }
        let mut f = Map::new();
        if let Some(c) = self.cap {
            f.insert("cap".into(), json!(c.name().to_lowercase()));
        }
        if let Some(t) = self.tint {
            f.insert("colour".into(), json!(t.name().to_lowercase()));
        }
        if !f.is_empty() {
            m.insert("fader".into(), Value::Object(f));
        }
        if let Some(on) = self.tracks {
            m.insert("controls_in_track_colour".into(), json!(on));
        }
        Value::Object(m)
    }

    /// As a file, for people to read too.
    pub fn to_file(&self) -> String {
        let text = serde_json::to_string_pretty(&self.value());
        text.unwrap_or_default() + "\n"
    }

    /// The same on one line, to keep with the window's settings.
    pub fn to_line(&self) -> String {
        self.value().to_string()
    }
}

const NOT_ONE: &str = "that isn't a Backline look, or it's damaged; nothing was changed";

/// Read a look's file. Refused whole when it's damaged.
pub fn open(bytes: &[u8]) -> Result<Opened, String> {
    if bytes.len() > MOST_BYTES {
        return Err("that's too big to be a Backline look; nothing was changed".into());
    }
    let v: Value = serde_json::from_slice(bytes).map_err(|_| NOT_ONE.to_owned())?;
    let v = v.as_object().ok_or(NOT_ONE)?;
    let format = v.get("backline_look").and_then(Value::as_u64);
    let format = format.filter(|f| *f >= 1).ok_or(NOT_ONE)?;
    let mut skipped = Skipped(Vec::new());
    skipped.others(
        v,
        &[
            "backline_look",
            "name",
            "colours",
            "tracks",
            "header",
            "fader",
            "controls_in_track_colour",
        ],
    );
    let name = v.get("name").and_then(Value::as_str).and_then(clean_name);
    let mut look = Look {
        name: name.unwrap_or_else(|| "A look without a name".into()),
        palette: colours(v, &mut skipped)?,
        ..Default::default()
    };
    if let Some(h) = v.get("header") {
        let h = h.as_object().ok_or(NOT_ONE)?;
        skipped.others(h, &["parts", "width"]);
        if let Some(parts) = h.get("parts") {
            let mut known = Vec::new();
            for p in parts.as_array().ok_or(NOT_ONE)? {
                let word = p.as_str().ok_or(NOT_ONE)?;
                match Part::parse(word) {
                    Some(p) => known.push(p),
                    None => skipped.say(word),
                }
            }
            look.parts = Some(header::whole(&known));
        }
        if let Some(w) = h.get("width") {
            let w = w.as_f64().filter(|w| (1.0..=10_000.0).contains(w));
            look.width = Some(w.ok_or(NOT_ONE)? as f32);
        }
    }
    if let Some(f) = v.get("fader") {
        let f = f.as_object().ok_or(NOT_ONE)?;
        skipped.others(f, &["cap", "colour"]);
        if let Some(c) = f.get("cap") {
            let word = c.as_str().ok_or(NOT_ONE)?;
            look.cap = Cap::parse(word);
            if look.cap.is_none() {
                skipped.say(word);
            }
        }
        if let Some(c) = f.get("colour") {
            let word = c.as_str().ok_or(NOT_ONE)?;
            look.tint = Tint::parse(word);
            if look.tint.is_none() {
                skipped.say(word);
            }
        }
    }
    if let Some(on) = v.get("controls_in_track_colour") {
        look.tracks = Some(on.as_bool().ok_or(NOT_ONE)?);
    }
    let bare = Look {
        name: look.name.clone(),
        ..Default::default()
    };
    if look == bare {
        return Err("there's nothing in that look this Backline knows; nothing was changed".into());
    }
    let mut notes = Vec::new();
    if let Some(p) = &look.palette {
        if p.is_unreadable() {
            let why = "words can't be read in that look's colours; nothing was changed";
            return Err(why.into());
        }
        notes.extend(p.faults().into_iter().map(String::from));
    }
    notes.extend(skipped.note(format > FORMAT));
    Ok(Opened { look, notes })
}

/// All of them, or none: half a palette is a damaged one.
fn colours(v: &Map<String, Value>, skipped: &mut Skipped) -> Result<Option<Palette>, String> {
    let (named, tracks) = match (v.get("colours"), v.get("tracks")) {
        (None, None) => return Ok(None),
        (Some(c), Some(t)) => (c.as_object().ok_or(NOT_ONE)?, t.as_array().ok_or(NOT_ONE)?),
        _ => return Err(NOT_ONE.into()),
    };
    skipped.others(named, &KEYS);
    let one = |v: Option<&Value>| v.and_then(Value::as_str).and_then(hex);
    let mut p = crate::palette::stock()[0].palette;
    for (c, key) in p.colours.iter_mut().zip(KEYS) {
        *c = one(named.get(key)).ok_or(NOT_ONE)?;
    }
    for (i, c) in p.tracks.iter_mut().enumerate() {
        *c = one(tracks.get(i)).ok_or(NOT_ONE)?;
    }
    Ok(Some(p))
}

/// What this Backline doesn't know.
struct Skipped(Vec<String>);

impl Skipped {
    fn say(&mut self, word: &str) {
        self.0.push(clean_name(word).unwrap_or_default());
    }

    fn others(&mut self, m: &Map<String, Value>, known: &[&str]) {
        for k in m.keys().filter(|k| !known.contains(&k.as_str())) {
            self.say(k);
        }
    }

    fn note(self, newer: bool) -> Option<String> {
        let by = if newer {
            "made with a newer Backline; "
        } else {
            ""
        };
        if self.0.is_empty() {
            return None;
        }
        let named: Vec<_> = self.0.iter().take(MOST_SAID).map(String::as_str).collect();
        let rest = self.0.len().saturating_sub(MOST_SAID);
        let rest = match rest {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        Some(format!("{by}left out: {}{rest}", named.join(", ")))
    }
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
