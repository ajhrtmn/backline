//! MIDI FX slots: what an instrument track's notes pass through, in order,
//! before its instrument (M4). Stored in the node's meta map as `midi_fx`,
//! a list shaped like the insert list (`{kind, bypass, params}`), so the
//! same reading rules apply: damaged entries are skipped, names cut, non-
//! finite values dropped, the list capped. Only instrument tracks have it.

use crate::inserts::{bad, read_inserts_at, short, write_inserts, MAX_ID_CHARS, MAX_PARAMS};
use crate::{Insert, NodeId, NodeKind, Project, Result};
use loro::LoroMap;

/// MIDI FX per instrument track (bl-dsp runs at most this many).
pub const MAX_MIDI_FX: usize = 4;
const KEY: &str = "midi_fx";

pub(crate) fn read_midi_fx(m: &LoroMap) -> Vec<Insert> {
    let mut l = read_inserts_at(m, KEY);
    l.truncate(MAX_MIDI_FX);
    // A sound setting means nothing on notes.
    for i in &mut l {
        i.gain_match = false;
        i.delta = false;
    }
    l
}

impl Project {
    fn edit_midi_fx<T>(
        &mut self,
        track: NodeId,
        f: impl FnOnce(&mut Vec<Insert>) -> Result<T>,
    ) -> Result<T> {
        if self.kind(track)? != NodeKind::InstrumentTrack {
            return Err(bad(
                "only instrument tracks have MIDI FX; add one with track.add instrument",
            ));
        }
        let m = self.meta(track)?;
        let mut list = read_midi_fx(&m);
        let out = f(&mut list)?;
        write_inserts(&m, KEY, &list)?;
        self.doc.commit();
        Ok(out)
    }

    /// Replace an instrument track's whole MIDI FX chain (a patch).
    pub fn set_midi_fx(&mut self, track: NodeId, fx: &[Insert]) -> Result<()> {
        if fx.len() > MAX_MIDI_FX {
            return Err(bad(format!(
                "an instrument track has at most {MAX_MIDI_FX} MIDI FX"
            )));
        }
        if fx.iter().any(|i| {
            i.kind.trim().is_empty()
                || i.params.len() > MAX_PARAMS
                || i.params.iter().any(|(k, v)| k.is_empty() || !v.is_finite())
        }) {
            return Err(bad("plugin settings need names and numbers"));
        }
        let new = fx
            .iter()
            .map(|i| Insert {
                bypass: i.bypass,
                ..Insert::new(
                    &short(i.kind.trim()),
                    i.params.iter().map(|(k, v)| (short(k), *v)).collect(),
                )
            })
            .collect();
        self.edit_midi_fx(track, |list| {
            *list = new;
            Ok(())
        })
    }

    /// Add a MIDI FX at `index` (0-based; `None` = last). Returns where it went.
    pub fn add_midi_fx(
        &mut self,
        track: NodeId,
        index: Option<usize>,
        kind: &str,
        params: &[(String, f64)],
    ) -> Result<usize> {
        let kind = kind.trim();
        if kind.is_empty() || kind.chars().count() > MAX_ID_CHARS {
            return Err(bad("a MIDI FX slot needs a MIDI FX"));
        }
        if params.len() > MAX_PARAMS || params.iter().any(|(k, v)| k.is_empty() || !v.is_finite()) {
            return Err(bad("plugin settings need names and numbers"));
        }
        self.edit_midi_fx(track, |list| {
            if list.len() >= MAX_MIDI_FX {
                return Err(bad(format!(
                    "an instrument track has at most {MAX_MIDI_FX} MIDI FX"
                )));
            }
            let at = index.unwrap_or(list.len()).min(list.len());
            let mut params: Vec<(String, f64)> =
                params.iter().map(|(k, v)| (short(k), *v)).collect();
            params.sort_by(|a, b| a.0.cmp(&b.0));
            params.dedup_by(|a, b| a.0 == b.0);
            list.insert(
                at,
                Insert {
                    state: None,
                    uid: String::new(),
                    sidechain: None,
                    modulators: Vec::new(),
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

    pub fn remove_midi_fx(&mut self, track: NodeId, index: usize) -> Result<Insert> {
        self.edit_midi_fx(track, |list| {
            if index >= list.len() {
                return Err(bad(format!("there's no MIDI FX in slot {}", index + 1)));
            }
            Ok(list.remove(index))
        })
    }

    /// Move a MIDI FX to another place in the chain. One undo step.
    pub fn move_midi_fx(&mut self, track: NodeId, from: usize, to: usize) -> Result<()> {
        self.edit_midi_fx(track, |list| {
            if from >= list.len() {
                return Err(bad(format!("there's no MIDI FX in slot {}", from + 1)));
            }
            let fx = list.remove(from);
            let to = to.min(list.len());
            list.insert(to, fx);
            Ok(())
        })
    }

    pub fn set_midi_fx_bypass(&mut self, track: NodeId, index: usize, on: bool) -> Result<()> {
        self.edit_midi_fx(track, |list| {
            let fx = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no MIDI FX in slot {}", index + 1)))?;
            fx.bypass = on;
            Ok(())
        })
    }

    /// Set one setting (the caller has checked the range).
    pub fn set_midi_fx_param(
        &mut self,
        track: NodeId,
        index: usize,
        param: &str,
        value: f64,
    ) -> Result<()> {
        if param.is_empty() || !value.is_finite() {
            return Err(bad("a setting needs a name and a number"));
        }
        self.edit_midi_fx(track, |list| {
            let fx = list
                .get_mut(index)
                .ok_or_else(|| bad(format!("there's no MIDI FX in slot {}", index + 1)))?;
            let key = short(param);
            if let Some(p) = fx.params.iter_mut().find(|(k, _)| *k == key) {
                p.1 = value;
            } else if fx.params.len() < MAX_PARAMS {
                fx.params.push((key, value));
                fx.params.sort_by(|a, b| a.0.cmp(&b.0));
            } else {
                return Err(bad("too many settings on one plugin"));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::MAX_MIDI_FX;
    use crate::{NodeKind, Project};

    #[test]
    fn an_instrument_track_keeps_its_midi_fx_in_order() {
        let mut p = Project::new(Some(1)).unwrap();
        let k = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        assert!(p.snapshot().find(k).unwrap().midi_fx.is_empty());
        p.add_midi_fx(k, None, "arp", &[]).unwrap();
        p.add_midi_fx(k, Some(0), "chord", &[("shape".into(), 1.0)])
            .unwrap();
        p.set_midi_fx_param(k, 1, "rate", 2.0).unwrap();
        p.set_midi_fx_bypass(k, 0, true).unwrap();
        let fx = p.snapshot().find(k).unwrap().midi_fx.clone();
        assert_eq!(
            fx.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(),
            ["chord", "arp"]
        );
        assert!(fx[0].bypass && !fx[1].bypass);
        assert_eq!(fx[1].param("rate"), Some(2.0));
        p.undo().unwrap();
        assert!(!p.snapshot().find(k).unwrap().midi_fx[0].bypass);
        assert_eq!(p.remove_midi_fx(k, 0).unwrap().kind, "chord");
        assert!(p.remove_midi_fx(k, 5).is_err());
    }

    #[test]
    fn midi_fx_are_capped_checked_and_only_on_instrument_tracks() {
        let mut p = Project::new(Some(1)).unwrap();
        let a = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        assert!(p.add_midi_fx(a, None, "arp", &[]).is_err());
        let k = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        for _ in 0..MAX_MIDI_FX {
            p.add_midi_fx(k, None, "transpose", &[]).unwrap();
        }
        assert!(p.add_midi_fx(k, None, "transpose", &[]).is_err());
        assert!(p.add_midi_fx(k, None, " ", &[]).is_err());
        assert!(p
            .add_midi_fx(k, None, "x", &[("a".into(), f64::NAN)])
            .is_err());
        assert!(p.set_midi_fx_param(k, 0, "semis", f64::INFINITY).is_err());
        assert!(p.set_midi_fx_param(k, 9, "semis", 1.0).is_err());
    }
}
