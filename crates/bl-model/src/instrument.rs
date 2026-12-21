//! The instrument slot: what an instrument track plays its notes through
//! (M4), before its inserts. Stored in the node's meta map as
//! `instrument`, a map shaped like an insert (`{kind, bypass, params}`):
//! a stock instrument's kind ("synth") or, with hosting, a plugin's id. As
//! with inserts the model keeps any well-formed kind; the commands and the
//! engine check kinds and values. Only instrument tracks have the slot.

use crate::inserts::{bad, read_entry, short, write_entry, MAX_ID_CHARS, MAX_PARAMS};
use crate::{Insert, NodeId, NodeKind, Project, Result};
use loro::{LoroMap, ValueOrContainer};

const KEY: &str = "instrument";

pub(crate) fn read_instrument(m: &LoroMap) -> Option<Insert> {
    match m.get(KEY) {
        Some(ValueOrContainer::Container(loro::Container::Map(e))) => read_entry(&e),
        _ => None,
    }
}

impl Project {
    fn instrument_meta(&self, track: NodeId) -> Result<LoroMap> {
        let k = self.kind(track)?;
        if k != NodeKind::InstrumentTrack {
            return Err(bad(
                "only instrument tracks have an instrument; add one with track.add instrument",
            ));
        }
        self.meta(track)
    }

    /// Put an instrument in a track's slot (replacing what was there), or
    /// empty it with `None`. One undo step.
    pub fn set_instrument(&mut self, track: NodeId, instrument: Option<&Insert>) -> Result<()> {
        let m = self.instrument_meta(track)?;
        match instrument {
            None => {
                if m.get(KEY).is_some() {
                    m.delete(KEY)?;
                }
            }
            Some(i) => {
                let kind = i.kind.trim();
                if kind.is_empty() || kind.chars().count() > MAX_ID_CHARS {
                    return Err(bad("an instrument needs a plugin"));
                }
                if i.params.len() > MAX_PARAMS
                    || i.params.iter().any(|(k, v)| k.is_empty() || !v.is_finite())
                {
                    return Err(bad("plugin settings need names and numbers"));
                }
                let mut params: Vec<(String, f64)> =
                    i.params.iter().map(|(k, v)| (short(k), *v)).collect();
                params.sort_by(|a, b| a.0.cmp(&b.0));
                params.dedup_by(|a, b| a.0 == b.0);
                let clean = Insert {
                    kind: short(kind),
                    params,
                    // Delta listen means nothing on a sound source.
                    delta: false,
                    ..i.clone()
                };
                let e = m.insert_container(KEY, LoroMap::new())?;
                write_entry(&e, &clean)?;
            }
        }
        self.doc.commit();
        Ok(())
    }

    /// Set one of the instrument's parameters (the caller checks the range).
    pub fn set_instrument_param(&mut self, track: NodeId, param: &str, value: f64) -> Result<()> {
        if param.is_empty() || !value.is_finite() {
            return Err(bad("a setting needs a name and a number"));
        }
        let m = self.instrument_meta(track)?;
        let Some(ValueOrContainer::Container(loro::Container::Map(e))) = m.get(KEY) else {
            return Err(bad("the track has no instrument yet"));
        };
        let p = match e.get("params") {
            Some(ValueOrContainer::Container(loro::Container::Map(p))) => p,
            _ => e.insert_container("params", LoroMap::new())?,
        };
        let key = short(param);
        if p.get(&key).is_none() && p.len() >= MAX_PARAMS {
            return Err(bad("too many settings on one plugin"));
        }
        // In place, so two people turning different knobs both keep theirs.
        p.insert(&key, value)?;
        self.doc.commit();
        Ok(())
    }

    /// Bypass the instrument (it falls silent; its notes still count).
    pub fn set_instrument_bypass(&mut self, track: NodeId, on: bool) -> Result<()> {
        let m = self.instrument_meta(track)?;
        let Some(ValueOrContainer::Container(loro::Container::Map(e))) = m.get(KEY) else {
            return Err(bad("the track has no instrument yet"));
        };
        e.insert("bypass", on)?;
        self.doc.commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Insert, NodeKind, Project};

    fn synth() -> Insert {
        Insert {
            state: None,
            uid: String::new(),
            sidechain: None,
            modulators: Vec::new(),
            kind: "synth".into(),
            bypass: false,
            gain_match: false,
            delta: false,
            params: vec![("cutoff".into(), 800.0)],
        }
    }

    #[test]
    fn an_instrument_track_keeps_its_instrument_and_settings() {
        let mut p = Project::new(Some(1)).unwrap();
        let k = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        assert!(p.snapshot().find(k).unwrap().instrument.is_none());
        p.set_instrument(k, Some(&synth())).unwrap();
        p.set_instrument_param(k, "reso", 50.0).unwrap();
        p.set_instrument_param(k, "cutoff", 1200.0).unwrap();
        let ins = p.snapshot().find(k).unwrap().instrument.clone().unwrap();
        assert_eq!(ins.kind, "synth");
        assert_eq!(ins.param("cutoff"), Some(1200.0));
        assert_eq!(ins.param("reso"), Some(50.0));
        p.undo().unwrap();
        let ins = p.snapshot().find(k).unwrap().instrument.clone().unwrap();
        assert_eq!(ins.param("cutoff"), Some(800.0), "one undo step per change");
        p.set_instrument(k, None).unwrap();
        assert!(p.snapshot().find(k).unwrap().instrument.is_none());
    }

    #[test]
    fn only_instrument_tracks_have_the_slot() {
        let mut p = Project::new(Some(1)).unwrap();
        let a = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        assert!(p.set_instrument(a, Some(&synth())).is_err());
        assert!(p.set_instrument_param(a, "cutoff", 1.0).is_err());
    }

    #[test]
    fn bad_instruments_are_refused() {
        let mut p = Project::new(Some(1)).unwrap();
        let k = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let mut i = synth();
        i.kind = " ".into();
        assert!(p.set_instrument(k, Some(&i)).is_err());
        let mut i = synth();
        i.params.push(("x".into(), f64::NAN));
        assert!(p.set_instrument(k, Some(&i)).is_err());
        assert!(
            p.set_instrument_param(k, "cutoff", 1.0).is_err(),
            "no instrument yet"
        );
        p.set_instrument(k, Some(&synth())).unwrap();
        assert!(p.set_instrument_param(k, "", 1.0).is_err());
        assert!(p.set_instrument_param(k, "cutoff", f64::INFINITY).is_err());
    }

    #[test]
    fn two_people_turning_different_knobs_both_keep_theirs() {
        let mut a = Project::new(Some(1)).unwrap();
        let k = a.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        a.set_instrument(k, Some(&synth())).unwrap();
        let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
        a.set_instrument_param(k, "cutoff", 300.0).unwrap();
        b.set_instrument_param(k, "reso", 90.0).unwrap();
        a.import(&b.export_updates().unwrap()).unwrap();
        let ins = a.snapshot().find(k).unwrap().instrument.clone().unwrap();
        assert_eq!(
            (ins.param("cutoff"), ins.param("reso")),
            (Some(300.0), Some(90.0))
        );
    }
}
