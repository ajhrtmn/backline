//! The file format. Fields that say nothing are left out, so a file reads
//! like a description of the track.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FORMAT: &str = "backline-template";
const VERSION: u32 = 1;
/// Larger than any real one (4,000 tracks full of plugins fit).
pub const MAX_BYTES: u64 = 32 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Inserts for any track or the master.
    Strip,
    /// One track, or a stack and everything in it.
    Patch,
    /// Every track of a song, its master and its settings.
    Song,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Strip, Kind::Patch, Kind::Song];

    /// What people call one.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Strip => "strip",
            Kind::Patch => "patch",
            Kind::Song => "template",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Template {
    format: String,
    version: u32,
    pub kind: Kind,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<SongT>,
    /// A strip's inserts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserts: Vec<Plugin>,
    /// A patch's one track or stack, or every track of a song.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongT {
    pub tempo: f64,
    pub meter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_lock: Option<String>,
    pub click: String,
    pub click_level_db: f64,
    pub count_in_bars: u8,
    pub loudness_target: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub master_fader_db: f64,
    /// The strip new tracks of a kind start with, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub new_tracks: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub master: Vec<Plugin>,
}

/// Another track: one inside this file by its `id`, or one in the song it
/// lands in by its name ("Plate").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ref {
    Here(u32),
    Named(String),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Its number in this file, for sends and outputs to point at.
    pub id: u32,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fader_db: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pan: f64,
    #[serde(default, skip_serializing_if = "no")]
    pub mono: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub mute: bool,
    /// Turned off: in the song, but nothing plays it.
    #[serde(default, skip_serializing_if = "no")]
    pub off: bool,
    /// Where it listens ("mono:1"); left out for a track with no input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// Where it goes, when that isn't its stack or the main output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Ref>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<SendT>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<Plugin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi_fx: Vec<Plugin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserts: Vec<Plugin>,
    /// What's inside a stack.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendT {
    pub to: Ref,
    pub level_db: f64,
    #[serde(default, skip_serializing_if = "no")]
    pub pre: bool,
    /// Switched off.
    #[serde(default, skip_serializing_if = "no")]
    pub off: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Plugin {
    pub plugin: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "no")]
    pub bypass: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub gain_match: bool,
    /// How much of it is heard, in percent; not said when that's all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<f64>,
    /// An installed plugin's own settings, by the hash of the file beside
    /// the templates that holds them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidechain: Option<Ref>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modulators: Vec<ModulatorT>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModulatorT {
    pub kind: String,
    #[serde(default, skip_serializing_if = "no")]
    pub off: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, f64>,
    /// The plugin's settings it moves, and how far (-1 to 1).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub moves: BTreeMap<String, f64>,
}

fn no(b: &bool) -> bool {
    !*b
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Template {
    pub fn new(kind: Kind, name: &str) -> Template {
        Template {
            format: FORMAT.into(),
            version: VERSION,
            kind,
            name: name.trim().into(),
            summary: String::new(),
            song: None,
            inserts: Vec::new(),
            tracks: Vec::new(),
        }
    }

    /// The file's text.
    pub fn write(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Read a file's text. Errors are sentences.
    pub fn read(text: &[u8]) -> Result<Template, String> {
        /// What says whether the rest can be read at all.
        #[derive(Deserialize)]
        struct Front {
            #[serde(default)]
            format: String,
            #[serde(default)]
            version: u32,
        }
        if text.len() as u64 > MAX_BYTES {
            return Err("it's far too large to be a template".into());
        }
        let front: Front =
            serde_json::from_slice(text).map_err(|e| format!("it can't be read ({e})"))?;
        if front.format != FORMAT {
            return Err("it isn't a Backline template".into());
        }
        if front.version > VERSION {
            return Err("it was saved by a newer Backline".into());
        }
        let t: Template =
            serde_json::from_slice(text).map_err(|e| format!("it can't be read ({e})"))?;
        match t.kind {
            Kind::Patch if t.tracks.len() != 1 => {
                Err("a patch holds one track or stack, and this doesn't".into())
            }
            Kind::Song if t.song.is_none() => Err("the song's settings are missing".into()),
            _ if t.count() > bl_model::limits::MAX_NODES => Err("it has too many tracks".into()),
            _ => Ok(t),
        }
    }

    /// Tracks and stacks in it, at every depth.
    pub fn count(&self) -> usize {
        self.all_tracks().len()
    }

    /// Every track, outer ones first.
    pub fn all_tracks(&self) -> Vec<&Track> {
        let mut out: Vec<&Track> = self.tracks.iter().collect();
        let mut i = 0;
        while i < out.len() {
            out.extend(out[i].tracks.iter());
            i += 1;
        }
        out
    }

    /// Every plugin in it, to look after their states and settings.
    pub fn plugins_mut(&mut self) -> Vec<&mut Plugin> {
        fn of<'a>(t: &'a mut Track, out: &mut Vec<&'a mut Plugin>) {
            out.extend(t.instrument.iter_mut());
            out.extend(t.midi_fx.iter_mut());
            out.extend(t.inserts.iter_mut());
            for c in &mut t.tracks {
                of(c, out);
            }
        }
        let mut out: Vec<&mut Plugin> = self.inserts.iter_mut().collect();
        if let Some(s) = &mut self.song {
            out.extend(s.master.iter_mut());
        }
        for t in &mut self.tracks {
            of(t, &mut out);
        }
        out
    }
}
