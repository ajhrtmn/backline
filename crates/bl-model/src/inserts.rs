//! Insert slots: the plugins on a track or bus, in order, before its fader.
//!
//! Stored in the node's meta map as `inserts`: a list of maps
//! `{kind, bypass, params: {id: value}}`. The model doesn't know which
//! kinds exist (built-ins today, third-party plugins later): it keeps any
//! well-formed one, and the commands and engine check kinds and values.
//! Anything damaged reads as safe: unreadable entries are skipped, names
//! are cut to length, non-finite values dropped, and the list capped.

use crate::modulators::{read_modulators, write_modulators};
use crate::{get_bool, get_str, ModelError, Modulator, NodeId, Project, Result};
use loro::{LoroList, LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};

/// Inserts per track or bus (AJ: "more than 12 plugins on any one thing is
/// wack", plan §2q).
pub const MAX_INSERTS: usize = 12;
/// Parameters kept per insert, and the longest kind or parameter id.
pub const MAX_PARAMS: usize = 256;
pub const MAX_ID_CHARS: usize = 128;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Insert {
    /// What it is: a built-in kind ("compressor") or, later, a plugin id.
    pub kind: String,
    pub bypass: bool,
    /// Auto gain-match: trim the output to the input's loudness (plan §2l).
    #[serde(default)]
    pub gain_match: bool,
    /// Delta listen: hear only what the plugin changes.
    #[serde(default)]
    pub delta: bool,
    /// How much of the plugin is heard beside the sound that went in, in
    /// percent: 100 is the plugin alone, 0 as if it weren't there (§2v).
    #[serde(default = "all_wet")]
    pub mix: f64,
    /// Parameter values by id, sorted by id.
    pub params: Vec<(String, f64)>,
    /// An installed plugin's own state: the BLAKE3 hash (hex) of its file
    /// in the project's `Plugin States` folder (ADR-0006).
    #[serde(default)]
    pub state: Option<String>,
    /// Which insert this is, kept as it moves (empty until first written).
    #[serde(default)]
    pub uid: String,
    /// The track a compressor or gate listens to instead of its input: a
    /// sidechain. It may be a track that has since gone (then it's unused).
    #[serde(default)]
    pub sidechain: Option<NodeId>,
    /// What moves its settings by itself (an LFO, an envelope, a follower).
    #[serde(default)]
    pub modulators: Vec<Modulator>,
}

/// An insert's `mix` unless it's set: the plugin alone.
pub const ALL_WET: f64 = 100.0;

fn all_wet() -> f64 {
    ALL_WET
}

/// The nearest blend there is; what isn't a number is the plugin alone.
pub fn mix_percent(v: f64) -> f64 {
    if v.is_nan() {
        ALL_WET
    } else {
        v.clamp(0.0, ALL_WET)
    }
}

/// As derived, with the modulators and the blend only when there are any: a
/// freeze's fingerprint is made from this text, so a track frozen before they
/// existed must still read the same.
impl std::fmt::Debug for Insert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("Insert");
        s.field("kind", &self.kind)
            .field("bypass", &self.bypass)
            .field("gain_match", &self.gain_match)
            .field("delta", &self.delta)
            .field("params", &self.params)
            .field("state", &self.state)
            .field("uid", &self.uid)
            .field("sidechain", &self.sidechain);
        if !self.modulators.is_empty() {
            s.field("modulators", &self.modulators);
        }
        if self.mix != ALL_WET {
            s.field("mix", &self.mix);
        }
        s.finish()
    }
}

/// Whether `h` looks like a plugin state's hash: 64 lowercase hex digits.
pub fn is_state_hash(h: &str) -> bool {
    h.len() == 64
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Insert {
    /// A plugin of `kind` with these settings, playing, and nothing else set.
    pub fn new(kind: &str, params: Vec<(String, f64)>) -> Self {
        Insert {
            kind: kind.to_owned(),
            bypass: false,
            gain_match: false,
            delta: false,
            mix: ALL_WET,
            params,
            state: None,
            uid: String::new(),
            sidechain: None,
            modulators: Vec::new(),
        }
    }

    pub fn param(&self, id: &str) -> Option<f64> {
        self.params.iter().find(|(k, _)| k == id).map(|(_, v)| *v)
    }
}

pub(crate) fn short(s: &str) -> String {
    s.chars().take(MAX_ID_CHARS).collect()
}

/// Whose inserts: a track or bus, or the master.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Strip {
    Node(NodeId),
    Master,
}

impl From<NodeId> for Strip {
    fn from(id: NodeId) -> Self {
        Strip::Node(id)
    }
}

/// The master's inserts live in the song map under this key.
pub(crate) const MASTER_KEY: &str = "master_inserts";

pub(crate) fn read_inserts(m: &LoroMap) -> Vec<Insert> {
    read_inserts_at(m, "inserts")
}

pub(crate) fn read_inserts_at(m: &LoroMap, key: &str) -> Vec<Insert> {
    let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get(key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in 0..l.len().min(MAX_INSERTS * 4) {
        if out.len() >= MAX_INSERTS {
            break;
        }
        let Some(ValueOrContainer::Container(loro::Container::Map(e))) = l.get(i) else {
            continue;
        };
        if let Some(ins) = read_entry(&e) {
            out.push(ins);
        }
    }
    out
}

/// One slot's map (an insert, or an instrument), or `None` if damaged.
pub(crate) fn read_entry(e: &LoroMap) -> Option<Insert> {
    let kind = get_str(e, "kind").filter(|k| !k.trim().is_empty())?;
    let params = numbers_in(e, "params", MAX_PARAMS);
    Some(Insert {
        kind: short(&kind),
        bypass: get_bool(e, "bypass").unwrap_or(false),
        gain_match: get_bool(e, "match").unwrap_or(false),
        delta: get_bool(e, "delta").unwrap_or(false),
        mix: number_at(e, "mix").map_or(ALL_WET, mix_percent),
        params,
        state: get_str(e, "state").filter(|h| is_state_hash(h)),
        uid: get_str(e, "uid")
            .filter(|u| !u.is_empty() && u.len() <= 64)
            .unwrap_or_default(),
        sidechain: get_str(e, "sidechain").and_then(|k| k.parse().ok()),
        modulators: read_modulators(e),
    })
}

fn number_at(e: &LoroMap, key: &str) -> Option<f64> {
    match e.get(key)? {
        ValueOrContainer::Value(LoroValue::Double(d)) => Some(d),
        ValueOrContainer::Value(LoroValue::I64(n)) => Some(n as f64),
        _ => None,
    }
}

/// The finite numbers in a map kept under `key`, by id: sorted, ids cut to
/// length, at most `cap`.
pub(crate) fn numbers_in(e: &LoroMap, key: &str, cap: usize) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    if let Some(ValueOrContainer::Container(loro::Container::Map(p))) = e.get(key) {
        for (k, v) in p
            .get_value()
            .into_map()
            .map(|m| m.as_ref().clone())
            .unwrap_or_default()
        {
            let v = match v {
                LoroValue::Double(d) => d,
                LoroValue::I64(n) => n as f64,
                LoroValue::Bool(b) => b as u8 as f64,
                _ => continue,
            };
            if v.is_finite() {
                out.push((short(&k), v));
            }
        }
    }
    // Sorted before the cap, so every computer keeps the same ones.
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out.dedup_by(|a, b| a.0 == b.0);
    out.truncate(cap);
    out
}

pub(crate) fn write_inserts(m: &LoroMap, key: &str, inserts: &[Insert]) -> Result<()> {
    let l = m.insert_container(key, LoroList::new())?;
    for ins in inserts {
        let e = l.push_container(LoroMap::new())?;
        write_entry(&e, ins)?;
    }
    Ok(())
}

/// Write one slot's fields into its (new) map.
pub(crate) fn write_entry(e: &LoroMap, ins: &Insert) -> Result<()> {
    e.insert("kind", ins.kind.as_str())?;
    e.insert("bypass", ins.bypass)?;
    if ins.gain_match {
        e.insert("match", true)?;
    }
    if ins.delta {
        e.insert("delta", true)?;
    }
    if mix_percent(ins.mix) != ALL_WET {
        e.insert("mix", mix_percent(ins.mix))?;
    }
    if let Some(h) = ins.state.as_deref().filter(|h| is_state_hash(h)) {
        e.insert("state", h)?;
    }
    if let Some(k) = ins.sidechain {
        e.insert("sidechain", k.to_string().as_str())?;
    }
    // A new insert takes its entry's id (unique per peer) as its own.
    let uid = if ins.uid.is_empty() || ins.uid.len() > 64 {
        match loro::ContainerTrait::id(e) {
            loro::ContainerID::Normal { peer, counter, .. } => format!("{counter}@{peer}"),
            loro::ContainerID::Root { name, .. } => name.to_string(),
        }
    } else {
        ins.uid.clone()
    };
    e.insert("uid", uid.as_str())?;
    let p = e.insert_container("params", LoroMap::new())?;
    for (k, v) in &ins.params {
        p.insert(k, *v)?;
    }
    write_modulators(e, &ins.modulators)
}

pub(crate) fn bad(msg: impl Into<String>) -> ModelError {
    ModelError::Invalid(msg.into())
}

impl Project {
    fn edit_inserts<T>(
        &mut self,
        strip: impl Into<Strip>,
        f: impl FnOnce(&mut Vec<Insert>) -> Result<T>,
    ) -> Result<T> {
        let (m, key) = match strip.into() {
            Strip::Node(id) => (self.meta(id)?, "inserts"),
            Strip::Master => (self.doc.get_map("song"), MASTER_KEY),
        };
        let mut list = read_inserts_at(&m, key);
        let out = f(&mut list)?;
        write_inserts(&m, key, &list)?;
        self.doc.commit();
        Ok(out)
    }

    /// The master's inserts, in order (before its fader).
    pub fn master_inserts(&self) -> Vec<Insert> {
        read_inserts_at(&self.doc.get_map("song"), MASTER_KEY)
    }

    /// Replace a strip's whole insert list (a preset), capped.
    pub fn set_inserts(&mut self, strip: impl Into<Strip>, inserts: &[Insert]) -> Result<()> {
        if inserts.len() > MAX_INSERTS {
            return Err(bad(format!("a track has at most {MAX_INSERTS} inserts")));
        }
        if inserts.iter().any(|i| {
            i.kind.trim().is_empty()
                || i.params.len() > MAX_PARAMS
                || i.params.iter().any(|(k, v)| k.is_empty() || !v.is_finite())
        }) {
            return Err(bad("plugin settings need names and numbers"));
        }
        let list: Vec<Insert> = inserts
            .iter()
            .map(|i| Insert {
                kind: short(i.kind.trim()),
                params: i.params.iter().map(|(k, v)| (short(k), *v)).collect(),
                ..i.clone()
            })
            .collect();
        self.edit_inserts(strip, |l| {
            *l = list;
            Ok(())
        })
    }

    /// Add an insert at `index` (0-based; `None` = after the last). Returns
    /// where it went.
    pub fn add_insert(
        &mut self,
        strip: impl Into<Strip>,
        index: Option<usize>,
        kind: &str,
        params: &[(String, f64)],
    ) -> Result<usize> {
        let kind = kind.trim();
        if kind.is_empty() || kind.chars().count() > MAX_ID_CHARS {
            return Err(bad("an insert needs a plugin"));
        }
        if params.len() > MAX_PARAMS || params.iter().any(|(k, v)| k.is_empty() || !v.is_finite()) {
            return Err(bad("plugin settings need names and numbers"));
        }
        self.edit_inserts(strip, |list| {
            if list.len() >= MAX_INSERTS {
                return Err(bad(format!("a track has at most {MAX_INSERTS} inserts")));
            }
            let at = index.unwrap_or(list.len()).min(list.len());
            let mut params: Vec<(String, f64)> =
                params.iter().map(|(k, v)| (short(k), *v)).collect();
            params.sort_by(|a, b| a.0.cmp(&b.0));
            params.dedup_by(|a, b| a.0 == b.0);
            list.insert(at, Insert::new(kind, params));
            Ok(at)
        })
    }

    pub fn remove_insert(&mut self, strip: impl Into<Strip>, index: usize) -> Result<Insert> {
        self.edit_inserts(strip, |list| {
            if index >= list.len() {
                return Err(bad(format!("there's no insert in slot {}", index + 1)));
            }
            Ok(list.remove(index))
        })
    }

    /// Move the insert at `from` to `to` (both 0-based; `to` past the end
    /// means last).
    pub fn move_insert(&mut self, strip: impl Into<Strip>, from: usize, to: usize) -> Result<()> {
        self.edit_inserts(strip, |list| {
            if from >= list.len() {
                return Err(bad(format!("there's no insert in slot {}", from + 1)));
            }
            let x = list.remove(from);
            let to = to.min(list.len());
            list.insert(to, x);
            Ok(())
        })
    }

    /// Copy an insert, with all that's set on it, to another slot or another
    /// strip (both 0-based; past the end means last). What's in that slot
    /// moves down. The copy is an insert of its own: a lane that moves the
    /// first doesn't move it. It listens to the same key where it can. Gives
    /// where it went, and whether it had to let go of its key.
    pub fn copy_insert(
        &mut self,
        from: impl Into<Strip>,
        index: usize,
        to: impl Into<Strip>,
        at: usize,
    ) -> Result<(usize, bool)> {
        let (from, to) = (from.into(), to.into());
        let song = self.snapshot();
        let rack = |strip| -> Result<&[Insert]> {
            match strip {
                Strip::Master => Ok(&song.master_inserts[..]),
                Strip::Node(id) => {
                    let n = song.find(id).ok_or_else(|| bad("there's no such track"))?;
                    Ok(&n.inserts[..])
                }
            }
        };
        rack(to)?;
        let one = rack(from)?
            .get(index)
            .ok_or_else(|| bad(format!("there's no insert in slot {}", index + 1)))?;
        let hears = |source: NodeId| match to {
            Strip::Master => false,
            Strip::Node(id) => {
                source != id
                    && song.find(source).is_some()
                    && !crate::routing::reaches(&song, id, source)
            }
        };
        let key = one.sidechain.filter(|s| hears(*s));
        let copy = Insert {
            uid: String::new(),
            sidechain: key,
            ..one.clone()
        };
        let let_go = one.sidechain.is_some() && key.is_none();
        self.edit_inserts(to, |list| {
            if list.len() >= MAX_INSERTS {
                return Err(bad(format!("a track has at most {MAX_INSERTS} inserts")));
            }
            let at = at.min(list.len());
            list.insert(at, copy);
            Ok((at, let_go))
        })
    }

    /// Key a track's insert from another track (a sidechain), or stop
    /// (`None`). Refused if the source would hear this track's own sound
    /// back (a loop), is the track itself, or is missing; the master's
    /// inserts take no sidechain.
    pub fn set_insert_sidechain(
        &mut self,
        track: NodeId,
        index: usize,
        source: Option<NodeId>,
    ) -> Result<()> {
        if let Some(src) = source {
            let snap = self.snapshot();
            if snap.find(src).is_none() || snap.find(track).is_none() {
                return Err(bad("there's no such track"));
            }
            if src == track {
                return Err(bad("a track can't key its own plugin: pick another track"));
            }
            if crate::routing::reaches(&snap, track, src) {
                return Err(bad(
                    "that track hears this one (through a stack, an output or a send), so keying from it would loop",
                ));
            }
        }
        self.edit_inserts(Strip::Node(track), |list| {
            let ins = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no insert in slot {}", index + 1)))?;
            ins.sidechain = source;
            Ok(())
        })
    }

    pub fn set_insert_bypass(
        &mut self,
        strip: impl Into<Strip>,
        index: usize,
        bypass: bool,
    ) -> Result<()> {
        self.edit_inserts(strip, |list| {
            let ins = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no insert in slot {}", index + 1)))?;
            ins.bypass = bypass;
            Ok(())
        })
    }

    /// Gain-match and delta listen for one insert (`None` leaves it).
    pub fn set_insert_matching(
        &mut self,
        strip: impl Into<Strip>,
        index: usize,
        gain_match: Option<bool>,
        delta: Option<bool>,
    ) -> Result<()> {
        self.edit_inserts(strip, |list| {
            let ins = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no insert in slot {}", index + 1)))?;
            if let Some(m) = gain_match {
                ins.gain_match = m;
            }
            if let Some(d) = delta {
                ins.delta = d;
            }
            Ok(())
        })
    }

    /// How much of one insert is heard, in percent (see [`Insert::mix`]).
    pub fn set_insert_mix(
        &mut self,
        strip: impl Into<Strip>,
        index: usize,
        percent: f64,
    ) -> Result<()> {
        if !percent.is_finite() {
            return Err(bad("a blend is a number from 0 to 100"));
        }
        self.edit_inserts(strip, |list| {
            let ins = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no insert in slot {}", index + 1)))?;
            ins.mix = mix_percent(percent);
            Ok(())
        })
    }

    /// Gain-match on or off for every insert on a strip.
    pub fn set_strip_matching(&mut self, strip: impl Into<Strip>, on: bool) -> Result<usize> {
        self.edit_inserts(strip, |list| {
            for ins in list.iter_mut() {
                ins.gain_match = on;
            }
            Ok(list.len())
        })
    }

    /// Set one parameter (the caller has checked the range).
    pub fn set_insert_param(
        &mut self,
        strip: impl Into<Strip>,
        index: usize,
        param: &str,
        value: f64,
    ) -> Result<()> {
        if param.is_empty() || !value.is_finite() {
            return Err(bad("a setting needs a name and a number"));
        }
        self.edit_inserts(strip, |list| {
            let ins = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no insert in slot {}", index + 1)))?;
            let key = short(param);
            if let Some(p) = ins.params.iter_mut().find(|(k, _)| *k == key) {
                p.1 = value;
            } else if ins.params.len() < MAX_PARAMS {
                ins.params.push((key, value));
                ins.params.sort_by(|a, b| a.0.cmp(&b.0));
            } else {
                return Err(bad("too many settings on one plugin"));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{NodeKind, Project};

    fn p(k: &str, v: f64) -> (String, f64) {
        (k.to_owned(), v)
    }

    #[test]
    fn inserts_add_move_bypass_set_and_remove() {
        let mut pr = Project::new(Some(1)).unwrap();
        let t = pr.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        assert_eq!(
            pr.add_insert(t, None, "compressor", &[p("ratio", 4.0)])
                .unwrap(),
            0
        );
        assert_eq!(pr.add_insert(t, None, "limiter", &[]).unwrap(), 1);
        assert_eq!(pr.add_insert(t, Some(0), "gate", &[]).unwrap(), 0);
        let kinds = |pr: &Project| {
            pr.snapshot().roots[0]
                .inserts
                .iter()
                .map(|i| i.kind.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(&pr), ["gate", "compressor", "limiter"]);
        pr.move_insert(t, 2, 0).unwrap();
        assert_eq!(kinds(&pr), ["limiter", "gate", "compressor"]);
        pr.set_insert_bypass(t, 1, true).unwrap();
        pr.set_insert_param(t, 2, "ratio", 8.0).unwrap();
        pr.set_insert_param(t, 2, "attack", 3.0).unwrap();
        let s = pr.snapshot();
        let ins = &s.roots[0].inserts;
        assert!(ins[1].bypass && !ins[0].bypass);
        assert_eq!(ins[2].param("ratio"), Some(8.0));
        assert_eq!(
            ins[2].params,
            vec![p("attack", 3.0), p("ratio", 8.0)],
            "sorted by id"
        );
        assert_eq!(pr.remove_insert(t, 0).unwrap().kind, "limiter");
        assert_eq!(kinds(&pr), ["gate", "compressor"]);
        assert!(pr.remove_insert(t, 5).is_err());
        assert!(pr.set_insert_param(t, 0, "x", f64::NAN).is_err());
        assert!(pr.add_insert(t, None, "  ", &[]).is_err());
    }

    #[test]
    fn the_master_has_its_own_inserts_and_presets_replace_a_list() {
        use super::{Insert, Strip};
        let mut pr = Project::new(Some(1)).unwrap();
        let t = pr.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        pr.add_insert(Strip::Master, None, "limiter", &[p("ceiling", -1.0)])
            .unwrap();
        pr.set_insert_bypass(Strip::Master, 0, true).unwrap();
        assert!(pr.snapshot().roots[0].inserts.is_empty(), "not on tracks");
        let back = Project::load(&pr.save().unwrap(), Some(2)).unwrap();
        let m = back.master_inserts();
        assert_eq!(
            (m.len(), m[0].kind.as_str(), m[0].bypass),
            (1, "limiter", true)
        );
        let preset = vec![
            Insert {
                gain_match: true,
                mix: 40.0,
                ..Insert::new("gate", vec![])
            },
            Insert::new("compressor", vec![p("ratio", 3.0)]),
        ];
        pr.set_inserts(t, &preset).unwrap();
        let got = pr.snapshot().roots[0].inserts.clone();
        assert!(
            got.iter().all(|i| !i.uid.is_empty()),
            "each insert gets an id"
        );
        assert_ne!(got[0].uid, got[1].uid);
        let no_ids: Vec<Insert> = got
            .into_iter()
            .map(|i| Insert {
                uid: String::new(),
                sidechain: None,
                ..i
            })
            .collect();
        assert_eq!(no_ids, preset);
        // Rewriting the list (a move) keeps each insert's id.
        let before: Vec<String> = pr.snapshot().roots[0]
            .inserts
            .iter()
            .map(|i| i.uid.clone())
            .collect();
        pr.move_insert(t, 0, 1).unwrap();
        let after: Vec<String> = pr.snapshot().roots[0]
            .inserts
            .iter()
            .map(|i| i.uid.clone())
            .collect();
        assert_eq!(after, [before[1].clone(), before[0].clone()]);
        let too_many = vec![preset[0].clone(); super::MAX_INSERTS + 1];
        assert!(pr.set_inserts(t, &too_many).is_err());
        let mut nan = preset.clone();
        nan[1].params[0].1 = f64::NAN;
        assert!(pr.set_inserts(Strip::Master, &nan).is_err());
        assert_eq!(
            pr.master_inserts().len(),
            1,
            "a refused preset changes nothing"
        );
    }

    #[test]
    fn loudness_targets_and_strip_defaults_are_kept_and_clamped() {
        let mut pr = Project::new(Some(1)).unwrap();
        assert_eq!(pr.settings().loudness_target, -14.0);
        pr.set_loudness_target(-60.0).unwrap();
        assert_eq!(
            pr.settings().loudness_target,
            crate::song::LOUDNESS_TARGET_MIN
        );
        assert!(pr.set_loudness_target(f64::NAN).is_err());
        pr.set_strip_default("audio", Some("vocal")).unwrap();
        let back = Project::load(&pr.save().unwrap(), Some(2)).unwrap();
        assert_eq!(back.strip_default("audio").as_deref(), Some("vocal"));
        pr.set_strip_default("audio", None).unwrap();
        assert_eq!(pr.strip_default("audio"), None);
        assert!(pr.set_strip_default("  ", Some("x")).is_err());
        pr.set_strip_default(&"k".repeat(10_000), Some(&"p".repeat(10_000)))
            .unwrap();
    }

    #[test]
    fn gain_match_and_delta_are_kept_and_survive_a_reload() {
        let mut pr = Project::new(Some(1)).unwrap();
        let t = pr.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        pr.add_insert(t, None, "compressor", &[]).unwrap();
        pr.add_insert(t, None, "limiter", &[]).unwrap();
        pr.set_insert_matching(t, 0, Some(true), Some(true))
            .unwrap();
        assert!(pr.set_insert_matching(t, 9, Some(true), None).is_err());
        let back = Project::load(&pr.save().unwrap(), Some(2)).unwrap();
        let ins = back.snapshot().roots[0].inserts.clone();
        assert!(ins[0].gain_match && ins[0].delta && !ins[1].gain_match);
        assert_eq!(pr.set_strip_matching(t, true).unwrap(), 2);
        assert!(pr.snapshot().roots[0].inserts.iter().all(|i| i.gain_match));
        pr.set_insert_matching(t, 0, None, Some(false)).unwrap();
        assert!(!pr.snapshot().roots[0].inserts[0].delta);
    }

    #[test]
    fn a_blend_is_kept_and_what_is_damaged_reads_as_the_plugin_alone() {
        let mut pr = Project::new(Some(1)).unwrap();
        let t = pr.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        pr.add_insert(t, None, "compressor", &[]).unwrap();
        let mix = |pr: &Project| pr.snapshot().roots[0].inserts[0].mix;
        assert_eq!(mix(&pr), 100.0);
        // As before there was one: a freeze made then still matches.
        let text = |pr: &Project| format!("{:?}", pr.snapshot().roots[0].inserts[0]);
        assert!(!text(&pr).contains("mix"));
        for (asked, got) in [(40.0, 40.0), (-3.0, 0.0), (1e30, 100.0), (12.5, 12.5)] {
            pr.set_insert_mix(t, 0, asked).unwrap();
            assert_eq!(mix(&pr), got);
        }
        assert!(text(&pr).contains("mix: 12.5"));
        let back = Project::load(&pr.save().unwrap(), Some(2)).unwrap();
        assert_eq!(mix(&back), 12.5);
        assert!(pr.set_insert_mix(t, 0, f64::NAN).is_err());
        assert!(pr.set_insert_mix(t, 1, 50.0).is_err());
        assert!(pr.undo().unwrap());
        assert_eq!(mix(&pr), 100.0, "one step back");
        assert_eq!(super::mix_percent(f64::NAN), 100.0);
        // Put in with a list, one that isn't a number is all wet.
        let odd = super::Insert {
            mix: f64::NAN,
            ..super::Insert::new("gate", vec![])
        };
        pr.set_inserts(t, &[odd]).unwrap();
        assert_eq!(mix(&pr), 100.0);
    }

    #[test]
    fn inserts_are_capped_and_survive_a_reload() {
        let mut pr = Project::new(Some(1)).unwrap();
        let t = pr.add_node(None, NodeKind::AudioTrack, "Bus").unwrap();
        for _ in 0..super::MAX_INSERTS {
            pr.add_insert(t, None, "utility", &[p("gain", -3.0)])
                .unwrap();
        }
        assert!(
            pr.add_insert(t, None, "utility", &[]).is_err(),
            "twelve is the cap"
        );
        let bytes = pr.save().unwrap();
        let back = Project::load(&bytes, Some(2)).unwrap();
        assert_eq!(
            back.snapshot().roots[0].inserts,
            pr.snapshot().roots[0].inserts
        );
    }
}
