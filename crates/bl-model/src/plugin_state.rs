//! Installed plugins' own state in the song (ADR-0006): each slot's entry
//! may carry `state`, the BLAKE3 hash of a file in the project's
//! `Plugin States` folder (bl-assets writes and reads those). Setting it
//! is never an undo step: it commits with [`STATE_ORIGIN`], which the undo
//! manager skips.

use crate::inserts::{bad, is_state_hash, Strip, MASTER_KEY};
use crate::{Project, Result};
use loro::{LoroMap, ValueOrContainer};

/// The commit origin of plugin-state saves; undo skips it.
pub const STATE_ORIGIN: &str = "bl-state";

/// Which slot on a strip: an insert (0-based) or the instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Insert(usize),
    Instrument,
}

impl Project {
    /// The next edit is setup, not something you did: undo skips it (a new
    /// song's master preset, a plugin's state being saved).
    pub fn next_edit_is_setup(&mut self) {
        self.doc.set_next_commit_origin("bl-state:setup");
    }

    /// Keep `hash` (or none) as the state of the plugin in `slot`. Returns
    /// whether anything changed. Not an undo step.
    pub fn set_plugin_state(
        &mut self,
        strip: impl Into<Strip>,
        slot: Slot,
        hash: Option<&str>,
    ) -> Result<bool> {
        if let Some(h) = hash {
            if !is_state_hash(h) {
                return Err(bad("a plugin state is kept by its 64-digit hash"));
            }
        }
        let entry = self.slot_entry(strip.into(), slot)?;
        let now = match entry.get("state") {
            Some(ValueOrContainer::Value(v)) => v.into_string().ok().map(|s| s.to_string()),
            _ => None,
        };
        if now.as_deref() == hash {
            return Ok(false);
        }
        match hash {
            Some(h) => entry.insert("state", h)?,
            None => entry.delete("state")?,
        }
        self.doc.set_next_commit_origin(STATE_ORIGIN);
        self.doc.commit();
        Ok(true)
    }

    /// The document entry of the plugin in a slot.
    pub(crate) fn slot_entry(&self, strip: Strip, slot: Slot) -> Result<LoroMap> {
        let (m, key) = match strip {
            Strip::Node(id) => (self.meta(id)?, "inserts"),
            Strip::Master => (self.doc.get_map("song"), MASTER_KEY),
        };
        let missing = || bad("there's no plugin in that slot");
        match slot {
            Slot::Instrument => match m.get("instrument") {
                Some(ValueOrContainer::Container(loro::Container::Map(e))) => Ok(e),
                _ => Err(missing()),
            },
            Slot::Insert(i) => {
                // The i-th readable entry, as read_inserts_at counts them.
                let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get(key) else {
                    return Err(missing());
                };
                let mut seen = 0;
                for k in 0..l.len().min(crate::inserts::MAX_INSERTS * 4) {
                    if let Some(ValueOrContainer::Container(loro::Container::Map(e))) = l.get(k) {
                        if crate::inserts::read_entry(&e).is_some() {
                            if seen == i {
                                return Ok(e);
                            }
                            seen += 1;
                        }
                    }
                }
                Err(missing())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeId, NodeKind};

    const H1: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const H2: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    fn with_plugin() -> (Project, NodeId) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        p.add_insert(t, None, "ext:VST3:Room", &[]).unwrap();
        (p, t)
    }

    #[test]
    fn a_state_is_kept_by_hash_and_is_not_an_undo_step() {
        let (mut p, t) = with_plugin();
        assert!(p.set_plugin_state(t, Slot::Insert(0), Some(H1)).unwrap());
        assert!(
            !p.set_plugin_state(t, Slot::Insert(0), Some(H1)).unwrap(),
            "same hash: no change"
        );
        assert_eq!(p.snapshot().roots[0].inserts[0].state.as_deref(), Some(H1));
        // Undo takes back adding the insert, not the state save.
        p.set_insert_bypass(t, 0, true).unwrap();
        assert!(p.undo().unwrap());
        let ins = &p.snapshot().roots[0].inserts[0];
        assert!(!ins.bypass);
        assert_eq!(ins.state.as_deref(), Some(H1), "undo skipped the state");
        // Other edits to the slot keep the state.
        p.set_insert_param(t, 0, "x", 1.0).unwrap();
        assert_eq!(p.snapshot().roots[0].inserts[0].state.as_deref(), Some(H1));
        assert!(p.set_plugin_state(t, Slot::Insert(0), None).unwrap());
        assert_eq!(p.snapshot().roots[0].inserts[0].state, None);
    }

    #[test]
    fn the_instrument_and_the_master_keep_states_too() {
        let (mut p, t) = with_plugin();
        let synth = crate::Insert {
            kind: "ext:VST3:Pad".into(),
            bypass: false,
            gain_match: false,
            delta: false,
            params: Vec::new(),
            state: None,
            uid: String::new(),
            sidechain: None,
            modulators: Vec::new(),
        };
        p.set_instrument(t, Some(&synth)).unwrap();
        p.set_plugin_state(t, Slot::Instrument, Some(H2)).unwrap();
        assert_eq!(
            p.snapshot().roots[0]
                .instrument
                .as_ref()
                .unwrap()
                .state
                .as_deref(),
            Some(H2)
        );
        p.add_insert(Strip::Master, None, "ext:CLAP:Glue", &[])
            .unwrap();
        p.set_plugin_state(Strip::Master, Slot::Insert(0), Some(H1))
            .unwrap();
        assert_eq!(p.master_inserts()[0].state.as_deref(), Some(H1));
        // Saved and loaded, it's still there.
        let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(q.master_inserts()[0].state.as_deref(), Some(H1));
    }

    #[test]
    fn hostile_hashes_and_slots_are_refused_or_read_as_none() {
        let (mut p, t) = with_plugin();
        for bad in ["", "abc", &"g".repeat(64), &"A".repeat(64), &"0".repeat(65)] {
            assert!(
                p.set_plugin_state(t, Slot::Insert(0), Some(bad)).is_err(),
                "{bad}"
            );
        }
        assert!(p.set_plugin_state(t, Slot::Insert(5), Some(H1)).is_err());
        assert!(
            p.set_plugin_state(t, Slot::Instrument, Some(H1)).is_err(),
            "no instrument yet"
        );
        // A damaged document's state field reads as none.
        let m = p.meta(t).unwrap();
        let Some(ValueOrContainer::Container(loro::Container::List(l))) = m.get("inserts") else {
            panic!()
        };
        let Some(ValueOrContainer::Container(loro::Container::Map(e))) = l.get(0) else {
            panic!()
        };
        e.insert("state", "../../etc/passwd").unwrap();
        assert_eq!(p.snapshot().roots[0].inserts[0].state, None);
        e.insert("state", 42).unwrap();
        assert_eq!(p.snapshot().roots[0].inserts[0].state, None);
    }

    #[test]
    fn two_people_saving_one_plugins_state_end_with_one_of_them() {
        let (mut a, t) = with_plugin();
        let mut b = Project::load(&a.save().unwrap(), Some(2)).unwrap();
        a.set_plugin_state(t, Slot::Insert(0), Some(H1)).unwrap();
        b.set_plugin_state(t, Slot::Insert(0), Some(H2)).unwrap();
        a.import(&b.export_updates().unwrap()).unwrap();
        b.import(&a.export_updates().unwrap()).unwrap();
        let sa = a.snapshot().roots[0].inserts[0].state.clone();
        assert!(sa.as_deref() == Some(H1) || sa.as_deref() == Some(H2));
        assert_eq!(
            sa,
            b.snapshot().roots[0].inserts[0].state,
            "both peers agree"
        );
    }
}
