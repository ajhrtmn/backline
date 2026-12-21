//! Modulators (plan §2d): things that move a plugin's settings by
//! themselves, an LFO, an envelope or a level follower. Each belongs to one
//! plugin (an insert or an instrument) and moves some of its settings, each
//! by its own depth: a share of that setting's travel, -1..=1.
//!
//! Stored in the plugin's entry as `mods`, a list of maps
//! `{kind, off, params: {id: value}, targets: {setting id: depth}}`. As with
//! inserts, the model keeps any well-formed kind; the commands and the
//! engine check kinds, settings and targets. Anything damaged reads as
//! safe: unreadable entries are skipped, numbers are finite and clamped,
//! and the lists are capped.

use crate::inserts::{bad, numbers_in, short, Strip, MAX_ID_CHARS, MAX_PARAMS};
use crate::{get_bool, get_str, Insert, Project, Result, Slot};
use loro::{LoroList, LoroMap, ValueOrContainer};
use serde::{Deserialize, Serialize};

/// Modulators on one plugin, and settings one modulator can move.
pub const MAX_MODULATORS: usize = 4;
pub const MAX_MOD_TARGETS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Modulator {
    /// What it is: "lfo", "envelope", "follower".
    pub kind: String,
    pub on: bool,
    /// Its own settings by id, sorted by id.
    pub params: Vec<(String, f64)>,
    /// The plugin's settings it moves and how far (-1..=1 of the setting's
    /// travel), sorted by id.
    pub targets: Vec<(String, f64)>,
}

impl Modulator {
    pub fn new(kind: &str, params: Vec<(String, f64)>) -> Self {
        Modulator {
            kind: kind.to_owned(),
            on: true,
            params,
            targets: Vec::new(),
        }
    }

    pub fn param(&self, id: &str) -> Option<f64> {
        self.params.iter().find(|(k, _)| k == id).map(|(_, v)| *v)
    }

    pub fn depth(&self, setting: &str) -> Option<f64> {
        self.targets
            .iter()
            .find(|(k, _)| k == setting)
            .map(|(_, d)| *d)
    }

    /// Sorted, capped and cut to length, or why it can't be kept.
    fn checked(&self) -> Result<Modulator> {
        let kind = self.kind.trim();
        if kind.is_empty() || kind.chars().count() > MAX_ID_CHARS {
            return Err(bad("a modulator needs a kind"));
        }
        let numbers =
            |list: &[(String, f64)]| list.iter().any(|(k, v)| k.is_empty() || !v.is_finite());
        if self.params.len() > MAX_PARAMS || numbers(&self.params) || numbers(&self.targets) {
            return Err(bad("modulator settings need names and numbers"));
        }
        if self.targets.len() > MAX_MOD_TARGETS {
            return Err(bad(format!(
                "a modulator moves at most {MAX_MOD_TARGETS} settings"
            )));
        }
        let tidy = |list: &[(String, f64)]| {
            let mut l: Vec<(String, f64)> = list.iter().map(|(k, v)| (short(k), *v)).collect();
            l.sort_by(|a, b| a.0.cmp(&b.0));
            l.dedup_by(|a, b| a.0 == b.0);
            l
        };
        Ok(Modulator {
            kind: short(kind),
            on: self.on,
            params: tidy(&self.params),
            targets: tidy(&self.targets)
                .into_iter()
                .map(|(k, d)| (k, d.clamp(-1.0, 1.0)))
                .collect(),
        })
    }
}

pub(crate) fn read_modulators(e: &LoroMap) -> Vec<Modulator> {
    let Some(ValueOrContainer::Container(loro::Container::List(l))) = e.get("mods") else {
        return Vec::new();
    };
    (0..l.len().min(MAX_MODULATORS * 4))
        .filter_map(|i| match l.get(i) {
            Some(ValueOrContainer::Container(loro::Container::Map(m))) => read_one(&m),
            _ => None,
        })
        .take(MAX_MODULATORS)
        .collect()
}

fn read_one(m: &LoroMap) -> Option<Modulator> {
    let kind = get_str(m, "kind").filter(|k| !k.trim().is_empty())?;
    let mut targets = numbers_in(m, "targets", MAX_MOD_TARGETS);
    for (_, d) in &mut targets {
        *d = d.clamp(-1.0, 1.0);
    }
    Some(Modulator {
        kind: short(&kind),
        on: !get_bool(m, "off").unwrap_or(false),
        params: numbers_in(m, "params", MAX_PARAMS),
        targets,
    })
}

pub(crate) fn write_modulators(e: &LoroMap, mods: &[Modulator]) -> Result<()> {
    if mods.is_empty() {
        // Nothing written, so plugins without any stay as they always were.
        if e.get("mods").is_some() {
            e.delete("mods")?;
        }
        return Ok(());
    }
    let l = e.insert_container("mods", LoroList::new())?;
    for one in mods.iter().take(MAX_MODULATORS) {
        let m = l.push_container(LoroMap::new())?;
        m.insert("kind", one.kind.as_str())?;
        if !one.on {
            m.insert("off", true)?;
        }
        for (key, list) in [("params", &one.params), ("targets", &one.targets)] {
            let c = m.insert_container(key, LoroMap::new())?;
            for (k, v) in list {
                c.insert(k, *v)?;
            }
        }
    }
    Ok(())
}

impl Project {
    /// The plugin in a slot, as it is now.
    pub fn plugin_in(&self, strip: impl Into<Strip>, slot: Slot) -> Result<Insert> {
        let e = self.slot_entry(strip.into(), slot)?;
        crate::inserts::read_entry(&e).ok_or_else(|| bad("there's no plugin in that slot"))
    }

    fn edit_modulators<T>(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        f: impl FnOnce(&mut Vec<Modulator>) -> Result<T>,
    ) -> Result<T> {
        let e = self.slot_entry(strip.into(), slot)?;
        let mut mods = read_modulators(&e);
        let out = f(&mut mods)?;
        write_modulators(&e, &mods)?;
        self.doc.commit();
        Ok(out)
    }

    /// Add a modulator after the ones already on the plugin; returns which
    /// it is (0-based). One undo step.
    pub fn add_modulator(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        modulator: &Modulator,
    ) -> Result<usize> {
        let one = modulator.checked()?;
        self.edit_modulators(strip, slot, |mods| {
            if mods.len() >= MAX_MODULATORS {
                return Err(bad(format!(
                    "a plugin has at most {MAX_MODULATORS} modulators"
                )));
            }
            mods.push(one);
            Ok(mods.len() - 1)
        })
    }

    pub fn remove_modulator(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        index: usize,
    ) -> Result<Modulator> {
        self.edit_modulators(strip, slot, |mods| {
            if index >= mods.len() {
                return Err(missing(index));
            }
            Ok(mods.remove(index))
        })
    }

    pub fn set_modulator_on(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        index: usize,
        on: bool,
    ) -> Result<()> {
        self.edit_modulators(strip, slot, |mods| {
            mods.get_mut(index).ok_or_else(|| missing(index))?.on = on;
            Ok(())
        })
    }

    /// Set one of a modulator's own settings (the caller checks the range).
    pub fn set_modulator_param(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        index: usize,
        param: &str,
        value: f64,
    ) -> Result<()> {
        if param.is_empty() || !value.is_finite() {
            return Err(bad("a setting needs a name and a number"));
        }
        self.edit_modulators(strip, slot, |mods| {
            let m = mods.get_mut(index).ok_or_else(|| missing(index))?;
            put(&mut m.params, param, value, MAX_PARAMS)
                .ok_or_else(|| bad("too many settings on one modulator"))
        })
    }

    /// Have a modulator move `setting` by `depth` (-1..=1 of its travel),
    /// or leave it alone (`None`).
    pub fn set_modulator_target(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        index: usize,
        setting: &str,
        depth: Option<f64>,
    ) -> Result<()> {
        if setting.is_empty() || depth.is_some_and(|d| !d.is_finite()) {
            return Err(bad("a setting needs a name and a number"));
        }
        self.edit_modulators(strip, slot, |mods| {
            let m = mods.get_mut(index).ok_or_else(|| missing(index))?;
            match depth {
                None => {
                    let key = short(setting);
                    m.targets.retain(|(k, _)| *k != key);
                    Ok(())
                }
                Some(d) => put(&mut m.targets, setting, d.clamp(-1.0, 1.0), MAX_MOD_TARGETS)
                    .ok_or_else(|| {
                        bad(format!(
                            "a modulator moves at most {MAX_MOD_TARGETS} settings"
                        ))
                    }),
            }
        })
    }
}

fn missing(index: usize) -> crate::ModelError {
    bad(format!("there's no modulator {}", index + 1))
}

/// Set `key` in a list sorted by id; `None` if it's new and the list is full.
fn put(list: &mut Vec<(String, f64)>, key: &str, value: f64, cap: usize) -> Option<()> {
    let key = short(key);
    match list.binary_search_by(|(k, _)| k.as_str().cmp(&key)) {
        Ok(i) => list[i].1 = value,
        Err(_) if list.len() >= cap => return None,
        Err(i) => list.insert(i, (key, value)),
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NodeKind;

    fn lfo(target: &str, depth: f64) -> Modulator {
        Modulator {
            targets: vec![(target.into(), depth)],
            ..Modulator::new("lfo", vec![("rate".into(), 2.0)])
        }
    }

    fn song() -> (Project, crate::NodeId) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        p.add_insert(t, None, "utility", &[]).unwrap();
        p.set_instrument(t, Some(&Insert::new("synth", vec![])))
            .unwrap();
        p.add_insert(Strip::Master, None, "compressor", &[])
            .unwrap();
        (p, t)
    }

    #[test]
    fn inserts_instruments_and_the_master_take_modulators_and_keep_them() {
        let (mut p, t) = song();
        for (strip, slot) in [
            (Strip::Node(t), Slot::Insert(0)),
            (Strip::Node(t), Slot::Instrument),
            (Strip::Master, Slot::Insert(0)),
        ] {
            assert_eq!(p.add_modulator(strip, slot, &lfo("gain", 0.5)).unwrap(), 0);
            p.set_modulator_param(strip, slot, 0, "rate", 4.0).unwrap();
            p.set_modulator_target(strip, slot, 0, "width", Some(-9.0))
                .unwrap();
            p.set_modulator_on(strip, slot, 0, false).unwrap();
            let back = Project::load(&p.save().unwrap(), Some(2)).unwrap();
            let m = back.plugin_in(strip, slot).unwrap().modulators;
            assert_eq!(m.len(), 1);
            assert_eq!(m[0].param("rate"), Some(4.0));
            assert_eq!(m[0].depth("gain"), Some(0.5));
            assert_eq!(m[0].depth("width"), Some(-1.0), "clamped");
            assert!(!m[0].on);
            p.set_modulator_target(strip, slot, 0, "gain", None)
                .unwrap();
            assert_eq!(p.remove_modulator(strip, slot, 0).unwrap().targets.len(), 1);
            assert!(p.plugin_in(strip, slot).unwrap().modulators.is_empty());
        }
    }

    #[test]
    fn a_plugin_keeps_its_modulators_as_it_moves_and_undo_brings_them_back() {
        let (mut p, t) = song();
        p.add_insert(t, None, "gate", &[]).unwrap();
        p.add_modulator(t, Slot::Insert(0), &lfo("gain", 0.5))
            .unwrap();
        p.move_insert(t, 0, 1).unwrap();
        p.set_insert_param(t, 1, "gain", -3.0).unwrap();
        let of = |p: &Project, i| p.plugin_in(t, Slot::Insert(i)).unwrap().modulators.len();
        assert_eq!((of(&p, 0), of(&p, 1)), (0, 1));
        p.remove_modulator(t, Slot::Insert(1), 0).unwrap();
        assert_eq!(of(&p, 1), 0);
        p.undo().unwrap();
        assert_eq!(of(&p, 1), 1);
        // Replacing the instrument starts clean.
        p.add_modulator(t, Slot::Instrument, &lfo("cutoff", 0.5))
            .unwrap();
        p.set_instrument(t, Some(&Insert::new("keys", vec![])))
            .unwrap();
        let i = p.plugin_in(t, Slot::Instrument).unwrap();
        assert!(i.modulators.is_empty());
    }

    #[test]
    fn caps_and_nonsense_are_refused_and_change_nothing() {
        let (mut p, t) = song();
        let s = Slot::Insert(0);
        for _ in 0..MAX_MODULATORS {
            p.add_modulator(t, s, &lfo("gain", 0.1)).unwrap();
        }
        assert!(p.add_modulator(t, s, &lfo("gain", 0.1)).is_err());
        assert!(p.add_modulator(t, s, &lfo("gain", f64::NAN)).is_err());
        assert!(p.add_modulator(t, s, &Modulator::new(" ", vec![])).is_err());
        assert!(p
            .add_modulator(t, Slot::Insert(7), &lfo("gain", 0.1))
            .is_err());
        assert!(p.set_modulator_param(t, s, 9, "rate", 1.0).is_err());
        assert!(p
            .set_modulator_param(t, s, 0, "rate", f64::INFINITY)
            .is_err());
        assert!(p.set_modulator_target(t, s, 0, "", Some(0.1)).is_err());
        for k in 1..MAX_MOD_TARGETS {
            p.set_modulator_target(t, s, 0, &format!("p{k}"), Some(0.1))
                .unwrap();
        }
        assert!(p.set_modulator_target(t, s, 0, "more", Some(0.1)).is_err());
        assert!(p.remove_modulator(t, s, MAX_MODULATORS).is_err());
        let mods = p.plugin_in(t, s).unwrap().modulators;
        assert_eq!((mods.len(), mods[0].targets.len()), (4, MAX_MOD_TARGETS));
    }

    #[test]
    fn damaged_modulators_read_as_safe() {
        let (p, t) = song();
        let e = p.slot_entry(Strip::Node(t), Slot::Insert(0)).unwrap();
        let l = e.insert_container("mods", LoroList::new()).unwrap();
        l.push(7).unwrap();
        l.push_container(LoroMap::new()).unwrap(); // no kind
        for _ in 0..50 {
            let m = l.push_container(LoroMap::new()).unwrap();
            m.insert("kind", "x".repeat(9_000).as_str()).unwrap();
            m.insert("params", 3).unwrap();
            let c = m.insert_container("targets", LoroMap::new()).unwrap();
            for k in 0..100 {
                c.insert(&format!("t{k}"), 1e300).unwrap();
            }
            c.insert("nan", f64::NAN).unwrap();
        }
        p.doc.commit();
        let mods = p.plugin_in(t, Slot::Insert(0)).unwrap().modulators;
        assert_eq!(mods.len(), MAX_MODULATORS);
        assert!(mods.iter().all(|m| m.kind.len() == MAX_ID_CHARS
            && m.targets.len() == MAX_MOD_TARGETS
            && m.targets.iter().all(|(_, d)| *d == 1.0)));
        e.insert("mods", "gone").unwrap();
        assert!(p
            .plugin_in(t, Slot::Insert(0))
            .unwrap()
            .modulators
            .is_empty());
    }
}
