//! Song-wide settings beyond tempo: meter, key, metronome and count-in.
//! Stored in the `song` map; every value is refused when bad and clamped
//! when read, like the rest of the model (see `limits`).

use crate::place::grains_from;
use crate::tempo::grain_quarters;
use crate::{get_f64, get_str, ModelError, Project, Result, TempoMap};
use loro::{LoroMap, LoroValue};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Time signature, e.g. 4/4, 6/8, 7/8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meter {
    pub beats: u8,
    pub unit: u8,
}

impl Default for Meter {
    fn default() -> Self {
        Meter { beats: 4, unit: 4 }
    }
}

impl Meter {
    pub const MAX_BEATS: u8 = 32;
    pub const UNITS: [u8; 6] = [1, 2, 4, 8, 16, 32];

    pub fn new(beats: u8, unit: u8) -> Result<Self> {
        if !(1..=Self::MAX_BEATS).contains(&beats) {
            return Err(ModelError::Invalid(format!(
                "a bar has 1 to {} beats, not {beats}",
                Self::MAX_BEATS
            )));
        }
        if !Self::UNITS.contains(&unit) {
            return Err(ModelError::Invalid(format!(
                "the beat unit is 1, 2, 4, 8, 16 or 32, not {unit}"
            )));
        }
        Ok(Meter { beats, unit })
    }

    /// This meter, or the nearest one a bar can have.
    pub fn checked(self) -> Self {
        Meter {
            beats: self.beats.clamp(1, Self::MAX_BEATS),
            unit: if Self::UNITS.contains(&self.unit) {
                self.unit
            } else {
                4
            },
        }
    }

    /// One of its beats, in quarter notes.
    pub fn beat_quarters(self) -> f64 {
        4.0 / f64::from(self.unit.max(1))
    }

    /// One bar, in quarter notes.
    pub fn quarters(self) -> f64 {
        f64::from(self.beats) * self.beat_quarters()
    }
}

impl fmt::Display for Meter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.beats, self.unit)
    }
}

impl FromStr for Meter {
    type Err = ModelError;
    /// "4/4", "6/8", "7 / 8".
    fn from_str(s: &str) -> Result<Self> {
        let bad = || ModelError::Invalid(format!("\"{s}\" isn't a time signature like 4/4 or 6/8"));
        let (b, u) = s.split_once('/').ok_or_else(bad)?;
        let b: u8 = b.trim().parse().map_err(|_| bad())?;
        let u: u8 = u.trim().parse().map_err(|_| bad())?;
        Meter::new(b, u)
    }
}

/// Song key: tonic (0 = C … 11 = B) and major or minor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub tonic: u8,
    pub minor: bool,
}

const SHARPS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLATS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

impl Key {
    /// The name musicians use: flats for flat keys (Bb major, F minor), sharps otherwise.
    pub fn tonic_name(&self) -> &'static str {
        // Major keys spelled with flats: F Bb Eb Ab Db Gb; minor: D G C F Bb Eb.
        let flat_majors = [5, 10, 3, 8, 1, 6];
        let flat_minors = [2, 7, 0, 5, 10, 3];
        let flats = if self.minor {
            &flat_minors
        } else {
            &flat_majors
        };
        if flats.contains(&self.tonic) {
            FLATS[self.tonic as usize % 12]
        } else {
            SHARPS[self.tonic as usize % 12]
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}",
            self.tonic_name(),
            if self.minor { "minor" } else { "major" }
        )
    }
}

impl FromStr for Key {
    type Err = ModelError;
    /// "E", "E major", "F# minor", "Bbm", "a minor", "C#maj", "Ebmin".
    fn from_str(s: &str) -> Result<Self> {
        let bad = || {
            ModelError::Invalid(format!(
                "\"{s}\" isn't a key like \"E minor\", \"Bb\" or \"F#m\""
            ))
        };
        let t = s.trim();
        let mut chars = t.chars();
        let letter = chars.next().ok_or_else(bad)?.to_ascii_uppercase();
        let base: i32 = match letter {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return Err(bad()),
        };
        let rest: String = chars.collect();
        let (shift, rest) = match rest.chars().next() {
            Some('#') | Some('♯') => (1, &rest[rest.chars().next().unwrap().len_utf8()..]),
            Some('b') | Some('♭') => (-1, &rest[rest.chars().next().unwrap().len_utf8()..]),
            _ => (0, rest.as_str()),
        };
        let mode = rest.trim().to_ascii_lowercase();
        let minor = match mode.as_str() {
            "" | "maj" | "major" | "ma" => false,
            "m" | "min" | "minor" | "mi" => true,
            _ => return Err(bad()),
        };
        Ok(Key {
            tonic: (base + shift).rem_euclid(12) as u8,
            minor,
        })
    }
}

/// When the metronome clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ClickMode {
    Off,
    /// Only while recording (and during the count-in).
    #[default]
    Recording,
    Always,
}

impl ClickMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClickMode::Off => "off",
            ClickMode::Recording => "recording",
            ClickMode::Always => "always",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "no" => Some(ClickMode::Off),
            "recording" | "record" | "rec" => Some(ClickMode::Recording),
            "always" | "on" | "yes" => Some(ClickMode::Always),
            _ => None,
        }
    }
}

pub const CLICK_LEVEL_MIN_DB: f64 = -60.0;
pub const CLICK_LEVEL_MAX_DB: f64 = 6.0;
/// Tracktion counts in at most two bars.
pub const COUNT_IN_MAX_BARS: u8 = 2;

/// Most bars of pre-roll or post-roll.
pub const ROLL_MAX_BARS: u8 = 16;

/// A stretch of the song set in the ruler, to cycle or to punch in. It's
/// kept in quarter notes, so it stays on its bars when the tempo changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongRange {
    /// Where it starts and ends, in grains (see [`crate::GRAINS_PER_TICK`]).
    pub from: i64,
    pub to: i64,
    /// Switched off, it's still there to switch on again.
    pub on: bool,
}

impl SongRange {
    /// Between two samples of the song, in either order.
    pub fn between(a: i64, b: i64, map: &TempoMap) -> SongRange {
        SongRange {
            from: map.grain_at(a.min(b).max(0)),
            to: map.grain_at(a.max(b).max(0)),
            on: true,
        }
    }

    /// Where it is now, in samples.
    pub fn samples(&self, map: &TempoMap) -> (i64, i64) {
        let from = map.grain_sample(self.from);
        (from, map.grain_sample(self.to).max(from + 1))
    }

    /// As [`SongRange::samples`], if it's switched on.
    pub fn active(&self, map: &TempoMap) -> Option<(i64, i64)> {
        self.on.then(|| self.samples(map))
    }
}

/// Everything in this file, as plain data for snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SongSettings {
    pub meter: Meter,
    pub key: Option<Key>,
    pub click: ClickMode,
    pub click_level_db: f64,
    pub count_in_bars: u8,
    /// The master bus summed to mono: a quick mono-compatibility check.
    pub master_mono: bool,
    /// The master fader, dB (-144 is silence).
    pub master_fader_db: f64,
    /// The loudness the master aims for, integrated LUFS (plan §2l).
    pub loudness_target: f64,
    /// Scale lock: new and typed notes snap to this scale (M4).
    #[serde(default)]
    pub scale_lock: Option<crate::ScaleLock>,
    /// What plays round and round while it's on.
    #[serde(default)]
    pub cycle: Option<SongRange>,
    /// Where recording punches in and out by itself while it's on.
    #[serde(default)]
    pub punch: Option<SongRange>,
    /// Bars played before a recording, and after it. 0 is none.
    #[serde(default)]
    pub pre_roll_bars: u8,
    #[serde(default)]
    pub post_roll_bars: u8,
}

/// The loudness target's range, LUFS.
pub const LOUDNESS_TARGET_MIN: f64 = -36.0;
pub const LOUDNESS_TARGET_MAX: f64 = -5.0;

impl Default for SongSettings {
    fn default() -> Self {
        SongSettings {
            meter: Meter::default(),
            key: None,
            click: ClickMode::default(),
            click_level_db: -6.0,
            count_in_bars: 1,
            master_mono: false,
            master_fader_db: 0.0,
            loudness_target: -14.0,
            scale_lock: None,
            cycle: None,
            punch: None,
            pre_roll_bars: 0,
            post_roll_bars: 0,
        }
    }
}

pub(crate) fn read(song: &LoroMap) -> SongSettings {
    let d = SongSettings::default();
    let int = |k: &str| get_f64(song, k).filter(|x| x.is_finite());
    let meter = match (int("meter_beats"), int("meter_unit")) {
        (Some(b), Some(u)) => {
            let b = b.clamp(1.0, Meter::MAX_BEATS as f64) as u8;
            let u = u as u8;
            Meter {
                beats: b,
                unit: if Meter::UNITS.contains(&u) { u } else { 4 },
            }
        }
        _ => d.meter,
    };
    let key = match (int("key_tonic"), get_str(song, "key_mode")) {
        (Some(t), Some(m)) if (0.0..12.0).contains(&t) => Some(Key {
            tonic: t as u8,
            minor: m == "minor",
        }),
        _ => None,
    };
    SongSettings {
        meter,
        key,
        click: get_str(song, "click")
            .and_then(|s| ClickMode::parse(&s))
            .unwrap_or(d.click),
        click_level_db: int("click_level_db")
            .map(|v| v.clamp(CLICK_LEVEL_MIN_DB, CLICK_LEVEL_MAX_DB))
            .unwrap_or(d.click_level_db),
        count_in_bars: int("count_in_bars")
            .map(|v| v.clamp(0.0, COUNT_IN_MAX_BARS as f64) as u8)
            .unwrap_or(d.count_in_bars),
        master_mono: crate::get_bool(song, "master_mono").unwrap_or(false),
        master_fader_db: int("master_fader_db")
            .map(crate::limits::fader_db)
            .unwrap_or(d.master_fader_db),
        loudness_target: int("loudness_target")
            .map(|v| v.clamp(LOUDNESS_TARGET_MIN, LOUDNESS_TARGET_MAX))
            .unwrap_or(d.loudness_target),
        scale_lock: crate::scale::read(song),
        cycle: read_range(song, "cycle"),
        punch: read_range(song, "punch"),
        pre_roll_bars: read_roll(song, "pre_roll_bars"),
        post_roll_bars: read_roll(song, "post_roll_bars"),
    }
}

/// `[from, to, on]`, in quarter notes.
fn read_range(song: &LoroMap, key: &str) -> Option<SongRange> {
    let Some(LoroValue::List(f)) = crate::value(song, key) else {
        return None;
    };
    let grain = |i: usize| match f.get(i)? {
        LoroValue::Double(x) => grains_from(*x),
        LoroValue::I64(x) => grains_from(*x as f64),
        _ => None,
    };
    let (from, to) = (grain(0)?.max(0), grain(1)?);
    (to > from).then_some(SongRange {
        from,
        to,
        on: matches!(f.get(2), Some(LoroValue::Bool(true))),
    })
}

fn read_roll(song: &LoroMap, key: &str) -> u8 {
    let bars = get_f64(song, key).unwrap_or(0.0);
    bars.clamp(0.0, ROLL_MAX_BARS as f64) as u8 // NaN reads as 0
}

impl Project {
    /// Set what the song cycles over, or clear it. Like the click, a way of
    /// working: Undo passes over it.
    pub fn set_cycle(&mut self, range: Option<SongRange>) -> Result<()> {
        self.set_range("cycle", range)
    }

    /// Set where recording punches in and out, or clear it. Undo passes
    /// over it.
    pub fn set_punch(&mut self, range: Option<SongRange>) -> Result<()> {
        self.set_range("punch", range)
    }

    fn set_range(&mut self, key: &str, range: Option<SongRange>) -> Result<()> {
        let song = self.doc().get_map("song");
        match range {
            Some(r) if r.from < 0 || r.to <= r.from => {
                return Err(ModelError::Invalid(
                    "a range starts in the song and ends after it starts".into(),
                ))
            }
            Some(r) => {
                let v = vec![
                    LoroValue::Double(grain_quarters(r.from)),
                    LoroValue::Double(grain_quarters(r.to)),
                    LoroValue::Bool(r.on),
                ];
                song.insert(key, LoroValue::List(v.into()))?;
            }
            None if song.get(key).is_some() => song.delete(key)?,
            None => return Ok(()),
        }
        self.next_edit_is_setup();
        self.doc().commit();
        Ok(())
    }

    /// Bars to play before a recording, and after it (0 is none). Undo
    /// passes over it.
    pub fn set_rolls(&mut self, pre: u8, post: u8) -> Result<()> {
        if pre > ROLL_MAX_BARS || post > ROLL_MAX_BARS {
            return Err(ModelError::Invalid(format!(
                "pre-roll and post-roll are 0 to {ROLL_MAX_BARS} bars"
            )));
        }
        let song = self.doc().get_map("song");
        song.insert("pre_roll_bars", i64::from(pre))?;
        song.insert("post_roll_bars", i64::from(post))?;
        self.next_edit_is_setup();
        self.doc().commit();
        Ok(())
    }

    pub fn settings(&self) -> SongSettings {
        read(&self.doc().get_map("song"))
    }

    fn song_change(&mut self, f: impl FnOnce(&LoroMap) -> Result<()>) -> Result<()> {
        f(&self.doc().get_map("song"))?;
        self.doc().commit();
        Ok(())
    }

    pub fn set_meter(&mut self, m: Meter) -> Result<()> {
        let m = Meter::new(m.beats, m.unit)?;
        self.song_change(|s| {
            s.insert("meter_beats", m.beats as i64)?;
            s.insert("meter_unit", m.unit as i64)?;
            Ok(())
        })
    }

    /// `None` clears the key (atonal, or not decided yet).
    pub fn set_key(&mut self, key: Option<Key>) -> Result<()> {
        self.song_change(|s| {
            match key {
                Some(k) if k.tonic < 12 => {
                    s.insert("key_tonic", k.tonic as i64)?;
                    s.insert("key_mode", if k.minor { "minor" } else { "major" })?;
                }
                Some(k) => {
                    return Err(ModelError::Invalid(format!(
                        "no key with tonic {}",
                        k.tonic
                    )))
                }
                None => {
                    s.delete("key_tonic")?;
                    s.delete("key_mode")?;
                }
            }
            Ok(())
        })
    }

    pub fn set_click(&mut self, mode: ClickMode) -> Result<()> {
        self.song_change(|s| Ok(s.insert("click", mode.as_str()).map(|_| ())?))
    }

    pub fn set_click_level(&mut self, db: f64) -> Result<()> {
        if !db.is_finite() {
            return Err(ModelError::Invalid(format!(
                "click level {db} is not a number"
            )));
        }
        let db = db.clamp(CLICK_LEVEL_MIN_DB, CLICK_LEVEL_MAX_DB);
        self.song_change(|s| Ok(s.insert("click_level_db", db).map(|_| ())?))
    }

    /// Set the master fader (clamped to the fader's range).
    pub fn set_master_fader_db(&mut self, db: f64) -> Result<()> {
        if !db.is_finite() {
            return Err(ModelError::Invalid(format!(
                "master level {db} is not a number"
            )));
        }
        let db = crate::limits::fader_db(db);
        self.song_change(|s| Ok(s.insert("master_fader_db", db).map(|_| ())?))
    }

    /// The master's loudness target, integrated LUFS (clamped).
    pub fn set_loudness_target(&mut self, lufs: f64) -> Result<()> {
        if !lufs.is_finite() {
            return Err(ModelError::Invalid(format!(
                "a loudness target is a number of LUFS, not {lufs}"
            )));
        }
        let v = lufs.clamp(LOUDNESS_TARGET_MIN, LOUDNESS_TARGET_MAX);
        self.song_change(|s| Ok(s.insert("loudness_target", v).map(|_| ())?))
    }

    /// The strip preset new tracks of `kind` start with, if any.
    pub fn strip_default(&self, kind: &str) -> Option<String> {
        let m = self.doc().get_map("song");
        let Some(loro::ValueOrContainer::Container(loro::Container::Map(d))) =
            m.get("strip_defaults")
        else {
            return None;
        };
        crate::get_str(&d, kind)
            .map(|s| {
                s.chars()
                    .take(crate::inserts::MAX_ID_CHARS)
                    .collect::<String>()
            })
            .filter(|s| !s.trim().is_empty())
    }

    /// Set (or, with `None`, clear) the strip preset for new tracks of `kind`.
    pub fn set_strip_default(&mut self, kind: &str, preset: Option<&str>) -> Result<()> {
        let kind: String = kind
            .trim()
            .chars()
            .take(crate::inserts::MAX_ID_CHARS)
            .collect();
        if kind.is_empty() {
            return Err(ModelError::Invalid(
                "a default strip needs a kind of track".into(),
            ));
        }
        let preset: Option<String> = preset
            .map(|p| {
                p.trim()
                    .chars()
                    .take(crate::inserts::MAX_ID_CHARS)
                    .collect()
            })
            .filter(|p: &String| !p.is_empty());
        self.song_change(|s| {
            let d = match s.get("strip_defaults") {
                Some(loro::ValueOrContainer::Container(loro::Container::Map(d))) => d,
                _ => s.insert_container("strip_defaults", LoroMap::new())?,
            };
            match preset {
                Some(p) => d.insert(&kind, p.as_str())?,
                None => d.delete(&kind)?,
            }
            Ok(())
        })
    }

    /// Sum the master bus to mono (or back to stereo).
    pub fn set_master_mono(&mut self, on: bool) -> Result<()> {
        self.song_change(|s| Ok(s.insert("master_mono", on).map(|_| ())?))
    }

    pub fn set_count_in(&mut self, bars: u8) -> Result<()> {
        if bars > COUNT_IN_MAX_BARS {
            return Err(ModelError::Invalid(format!(
                "count-in is 0 to {COUNT_IN_MAX_BARS} bars, not {bars}"
            )));
        }
        self.song_change(|s| Ok(s.insert("count_in_bars", bars as i64).map(|_| ())?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_the_way_musicians_write_them() {
        let k = |s: &str| s.parse::<Key>().unwrap().to_string();
        assert_eq!(k("E"), "E major");
        assert_eq!(k("e minor"), "E minor");
        assert_eq!(k("F#m"), "F# minor");
        assert_eq!(k("Bb"), "Bb major");
        assert_eq!(k("A#"), "Bb major", "spelled the usual way");
        assert_eq!(k("Ebmin"), "Eb minor");
        assert_eq!(k("C#maj"), "Db major");
        assert_eq!(k("bm"), "B minor", "a lowercase b is the note, not a flat");
        assert_eq!(k("b"), "B major");
        assert_eq!(k("Cb"), "B major");
        for bad in ["", "H", "E dorian", "#", "Ex", "😀"] {
            assert!(bad.parse::<Key>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn meters_are_checked() {
        assert_eq!("6/8".parse::<Meter>().unwrap(), Meter { beats: 6, unit: 8 });
        assert_eq!("7 / 8".parse::<Meter>().unwrap().to_string(), "7/8");
        for bad in [
            "0/4", "33/4", "4/3", "4", "/", "x/4", "4/0", "-1/4", "300/4",
        ] {
            assert!(bad.parse::<Meter>().is_err(), "{bad}");
        }
    }

    #[test]
    fn settings_default_change_undo_and_survive_save() {
        let mut p = Project::new(Some(1)).unwrap();
        assert_eq!(p.settings(), SongSettings::default());
        p.set_meter("6/8".parse().unwrap()).unwrap();
        p.set_key(Some("F#m".parse().unwrap())).unwrap();
        p.set_click(ClickMode::Always).unwrap();
        p.set_click_level(-100.0).unwrap();
        p.set_count_in(2).unwrap();
        assert!(p.set_count_in(9).is_err());
        assert!(p.set_click_level(f64::NAN).is_err());
        let s = p.settings();
        assert_eq!(s.meter.to_string(), "6/8");
        assert_eq!(s.key.unwrap().to_string(), "F# minor");
        assert_eq!(s.click_level_db, CLICK_LEVEL_MIN_DB);
        let back = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(back.settings(), s);
        p.undo().unwrap();
        assert_eq!(p.settings().count_in_bars, 1);
        p.set_key(None).unwrap();
        assert_eq!(p.settings().key, None);
    }

    #[test]
    fn a_cycle_stays_on_its_bars_and_undo_passes_over_it() {
        let mut p = Project::new(Some(1)).unwrap();
        p.set_title("Before").unwrap();
        let map = p.tempo_map();
        let two_bars = SongRange::between(192_000, 96_000, &map);
        assert_eq!(two_bars.samples(&map), (96_000, 192_000));
        p.set_cycle(Some(two_bars)).unwrap();
        p.set_punch(Some(SongRange {
            on: false,
            ..two_bars
        }))
        .unwrap();
        p.set_rolls(2, 1).unwrap();
        assert!(p.set_rolls(17, 0).is_err());
        assert!(p.set_cycle(Some(SongRange { to: 0, ..two_bars })).is_err());
        p.set_tempo(60.0).unwrap();
        let s = Project::load(&p.save().unwrap(), Some(2))
            .unwrap()
            .settings();
        let map = p.tempo_map();
        assert_eq!(s.cycle.unwrap().active(&map), Some((192_000, 384_000)));
        assert_eq!(s.punch.unwrap().active(&map), None);
        assert_eq!((s.pre_roll_bars, s.post_roll_bars), (2, 1));
        p.undo().unwrap(); // the tempo
        p.undo().unwrap(); // the title
        assert_eq!(p.snapshot().title, "Untitled");
        assert_eq!(p.settings().cycle, Some(two_bars));
        p.set_cycle(None).unwrap();
        assert_eq!(p.settings().cycle, None);
    }

    #[test]
    fn hostile_values_in_the_file_read_as_sane() {
        let p = Project::new(Some(1)).unwrap();
        let s = p.doc().get_map("song");
        s.insert("meter_beats", 9999i64).unwrap();
        s.insert("meter_unit", 3i64).unwrap();
        s.insert("key_tonic", 40i64).unwrap();
        s.insert("key_mode", "minor").unwrap();
        s.insert("click", "loud").unwrap();
        s.insert("click_level_db", f64::INFINITY).unwrap();
        s.insert("count_in_bars", -5i64).unwrap();
        s.insert("pre_roll_bars", f64::NAN).unwrap();
        s.insert("post_roll_bars", 1e300).unwrap();
        for bad in [
            vec![],
            vec![LoroValue::Double(4.0)],
            vec![LoroValue::Double(4.0), LoroValue::Double(4.0)],
            vec![LoroValue::Double(f64::NAN), LoroValue::Double(1e300)],
            vec![LoroValue::Bool(true), LoroValue::Null, LoroValue::Null],
        ] {
            s.insert("cycle", LoroValue::List(bad.into())).unwrap();
            assert_eq!(p.settings().cycle, None);
        }
        let r = p.settings();
        assert_eq!(r.meter, Meter { beats: 32, unit: 4 });
        assert_eq!(r.key, None);
        assert_eq!(r.click, ClickMode::Recording);
        assert_eq!(r.click_level_db, -6.0);
        assert_eq!(r.count_in_bars, 0);
        assert_eq!((r.pre_roll_bars, r.post_roll_bars), (0, ROLL_MAX_BARS));
    }
}
