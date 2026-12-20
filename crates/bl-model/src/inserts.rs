//! Insert slots: the plugins on a track or bus, in order, before its fader.
//!
//! Stored in the node's meta map as `inserts`: a list of maps
//! `{kind, bypass, params: {id: value}}`. The model doesn't know which
//! kinds exist (built-ins today, third-party plugins later): it keeps any
//! well-formed one, and the commands and engine check kinds and values.
//! Anything damaged reads as safe: unreadable entries are skipped, names
//! are cut to length, non-finite values dropped, and the list capped.

use crate::{get_bool, get_str, ModelError, NodeId, Project, Result};
use loro::{LoroList, LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};

/// Inserts per track or bus (AJ: "more than 12 plugins on any one thing is
/// wack", plan §2q).
pub const MAX_INSERTS: usize = 12;
/// Parameters kept per insert, and the longest kind or parameter id.
pub const MAX_PARAMS: usize = 256;
pub const MAX_ID_CHARS: usize = 128;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Parameter values by id, sorted by id.
    pub params: Vec<(String, f64)>,
}

impl Insert {
    pub fn param(&self, id: &str) -> Option<f64> {
        self.params.iter().find(|(k, _)| k == id).map(|(_, v)| *v)
    }
}

fn short(s: &str) -> String {
    s.chars().take(MAX_ID_CHARS).collect()
}

pub(crate) fn read_inserts(m: &LoroMap) -> Vec<Insert> {
    let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get("inserts") else {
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
        let Some(kind) = get_str(&e, "kind").filter(|k| !k.trim().is_empty()) else {
            continue;
        };
        let mut params: Vec<(String, f64)> = Vec::new();
        if let Some(ValueOrContainer::Container(loro::Container::Map(p))) = e.get("params") {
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
                if v.is_finite() && params.len() < MAX_PARAMS {
                    params.push((short(&k), v));
                }
            }
        }
        params.sort_by(|a, b| a.0.cmp(&b.0));
        params.dedup_by(|a, b| a.0 == b.0);
        out.push(Insert {
            kind: short(&kind),
            bypass: get_bool(&e, "bypass").unwrap_or(false),
            gain_match: get_bool(&e, "match").unwrap_or(false),
            delta: get_bool(&e, "delta").unwrap_or(false),
            params,
        });
    }
    out
}

fn write_inserts(m: &LoroMap, inserts: &[Insert]) -> Result<()> {
    let l = m.insert_container("inserts", LoroList::new())?;
    for ins in inserts {
        let e = l.push_container(LoroMap::new())?;
        e.insert("kind", ins.kind.as_str())?;
        e.insert("bypass", ins.bypass)?;
        if ins.gain_match {
            e.insert("match", true)?;
        }
        if ins.delta {
            e.insert("delta", true)?;
        }
        let p = e.insert_container("params", LoroMap::new())?;
        for (k, v) in &ins.params {
            p.insert(k, *v)?;
        }
    }
    Ok(())
}

fn bad(msg: impl Into<String>) -> ModelError {
    ModelError::Invalid(msg.into())
}

impl Project {
    fn edit_inserts<T>(
        &mut self,
        id: NodeId,
        f: impl FnOnce(&mut Vec<Insert>) -> Result<T>,
    ) -> Result<T> {
        let m = self.meta(id)?;
        let mut list = read_inserts(&m);
        let out = f(&mut list)?;
        write_inserts(&m, &list)?;
        self.doc.commit();
        Ok(out)
    }

    /// Add an insert at `index` (0-based; `None` = after the last). Returns
    /// where it went.
    pub fn add_insert(
        &mut self,
        id: NodeId,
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
        self.edit_inserts(id, |list| {
            if list.len() >= MAX_INSERTS {
                return Err(bad(format!("a track has at most {MAX_INSERTS} inserts")));
            }
            let at = index.unwrap_or(list.len()).min(list.len());
            let mut params: Vec<(String, f64)> =
                params.iter().map(|(k, v)| (short(k), *v)).collect();
            params.sort_by(|a, b| a.0.cmp(&b.0));
            params.dedup_by(|a, b| a.0 == b.0);
            list.insert(
                at,
                Insert {
                    kind: kind.to_owned(),
                    bypass: false,
                    gain_match: false,
                    delta: false,
                    params,
                },
            );
            Ok(at)
        })
    }

    pub fn remove_insert(&mut self, id: NodeId, index: usize) -> Result<Insert> {
        self.edit_inserts(id, |list| {
            if index >= list.len() {
                return Err(bad(format!("there's no insert in slot {}", index + 1)));
            }
            Ok(list.remove(index))
        })
    }

    /// Move the insert at `from` to `to` (both 0-based; `to` past the end
    /// means last).
    pub fn move_insert(&mut self, id: NodeId, from: usize, to: usize) -> Result<()> {
        self.edit_inserts(id, |list| {
            if from >= list.len() {
                return Err(bad(format!("there's no insert in slot {}", from + 1)));
            }
            let x = list.remove(from);
            let to = to.min(list.len());
            list.insert(to, x);
            Ok(())
        })
    }

    pub fn set_insert_bypass(&mut self, id: NodeId, index: usize, bypass: bool) -> Result<()> {
        self.edit_inserts(id, |list| {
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
        id: NodeId,
        index: usize,
        gain_match: Option<bool>,
        delta: Option<bool>,
    ) -> Result<()> {
        self.edit_inserts(id, |list| {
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

    /// Gain-match on or off for every insert on a strip.
    pub fn set_strip_matching(&mut self, id: NodeId, on: bool) -> Result<usize> {
        self.edit_inserts(id, |list| {
            for ins in list.iter_mut() {
                ins.gain_match = on;
            }
            Ok(list.len())
        })
    }

    /// Set one parameter (the caller has checked the range).
    pub fn set_insert_param(
        &mut self,
        id: NodeId,
        index: usize,
        param: &str,
        value: f64,
    ) -> Result<()> {
        if param.is_empty() || !value.is_finite() {
            return Err(bad("a setting needs a name and a number"));
        }
        self.edit_inserts(id, |list| {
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
