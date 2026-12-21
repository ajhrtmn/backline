//! Freeze (plan §2, M3): a track rendered through its plugins, before its
//! fader, into an audio file kept with the song; the engine plays that
//! instead of the plugins. The freeze remembers a fingerprint of what it
//! rendered: once the track is edited it plays live again ("out of date")
//! until it's frozen again, so a freeze is never silently wrong.

use crate::{get_str, NodeId, NodeSnapshot, Project, ProjectSnapshot, Result};
use loro::{LoroMap, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};

/// A track's freeze: the audio asset, its length (song samples) and the
/// fingerprint of the track it was rendered from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frozen {
    pub asset: String,
    pub length: i64,
    pub of: String,
}

pub(crate) fn read_frozen(m: &LoroMap) -> Option<Frozen> {
    let Some(ValueOrContainer::Container(loro::Container::Map(f))) = m.get("frozen") else {
        return None;
    };
    let asset = get_str(&f, "asset").filter(|a| !a.is_empty() && a.len() <= 128)?;
    let of = get_str(&f, "of").filter(|o| !o.is_empty() && o.len() <= 64)?;
    let length = match f.get("length") {
        Some(ValueOrContainer::Value(LoroValue::I64(n))) if n > 0 => n,
        _ => return None,
    };
    Some(Frozen { asset, length, of })
}

/// What a freeze of `n` depends on: everything that shapes its sound
/// before the fader, and the song's rate and tempo. Stable across runs.
pub fn fingerprint(snap: &ProjectSnapshot, n: &NodeSnapshot) -> String {
    let what = format!(
        "{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{}",
        snap.sample_rate,
        snap.tempo_bpm,
        n.kind.as_str(),
        n.clips,
        n.inserts,
        n.instrument,
        n.midi_fx,
        n.mono
    );
    // FNV-1a, 64-bit: enough to notice a change, the same everywhere.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in what.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Whether `n` has a freeze that still matches it.
pub fn is_fresh(snap: &ProjectSnapshot, n: &NodeSnapshot) -> bool {
    n.frozen
        .as_ref()
        .is_some_and(|f| f.of == fingerprint(snap, n))
}

impl Project {
    /// Record a finished freeze of `track` (`None` unfreezes): the asset
    /// and its length; the fingerprint is taken now. One undo step.
    pub fn set_frozen(&mut self, track: NodeId, frozen: Option<(&str, i64)>) -> Result<()> {
        let snap = self.snapshot();
        let n = snap
            .find(track)
            .ok_or_else(|| crate::ModelError::Invalid("there's no such track".into()))?;
        if !n.kind.holds_clips() {
            return Err(crate::ModelError::Invalid(
                "only tracks freeze for now: freeze the tracks inside the stack".into(),
            ));
        }
        let m = self.meta(track)?;
        match frozen {
            None => {
                m.delete("frozen")?;
            }
            Some((asset, length)) => {
                if asset.is_empty() || asset.len() > 128 || length <= 0 {
                    return Err(crate::ModelError::Invalid(
                        "that isn't a frozen file".into(),
                    ));
                }
                let of = fingerprint(&snap, n);
                let f = m.insert_container("frozen", LoroMap::new())?;
                f.insert("asset", asset)?;
                f.insert("length", length)?;
                f.insert("of", of.as_str())?;
            }
        }
        self.doc.commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, NodeKind};

    #[test]
    fn a_freeze_holds_until_the_track_changes_and_undoes() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        let s = p.add_node(None, NodeKind::SummingStack, "Band").unwrap();
        p.add_clip(
            t,
            &Clip {
                asset: "a".into(),
                start: 0,
                length: 4800,
                ..Default::default()
            },
        )
        .unwrap();
        p.set_frozen(t, Some(("frozen1", 9600))).unwrap();
        let fresh = |p: &Project| {
            let s = p.snapshot();
            is_fresh(&s, s.find(t).unwrap())
        };
        assert!(fresh(&p));
        // Fader, pan, mute and name don't matter; a clip does.
        p.set_fader_db(t, -6.0).unwrap();
        p.set_mute(t, true).unwrap();
        assert!(fresh(&p));
        p.add_clip(
            t,
            &Clip {
                asset: "b".into(),
                start: 9600,
                length: 100,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!fresh(&p));
        assert!(
            p.snapshot().find(t).unwrap().frozen.is_some(),
            "kept, just out of date"
        );
        p.undo().unwrap();
        assert!(fresh(&p));
        // Saved and loaded.
        let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(
            q.snapshot().find(t).unwrap().frozen.as_ref().unwrap().asset,
            "frozen1"
        );
        // Unfreeze; stacks and nonsense refused.
        p.set_frozen(t, None).unwrap();
        assert!(p.snapshot().find(t).unwrap().frozen.is_none());
        assert!(p.set_frozen(s, Some(("x", 10))).is_err());
        assert!(p.set_frozen(t, Some(("", 10))).is_err());
        assert!(p.set_frozen(t, Some(("x", 0))).is_err());
        assert!(p.set_frozen(t, Some((&"x".repeat(200), 10))).is_err());
    }
}
