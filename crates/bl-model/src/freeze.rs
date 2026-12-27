//! Freeze (plan §2, M3): a track rendered through its plugins, before its
//! fader, into an audio file kept with the song; the engine plays that
//! instead of the plugins. The freeze remembers a fingerprint of what it
//! rendered: once the track is edited it plays live again ("out of date")
//! until it's frozen again, so a freeze is never silently wrong.

use crate::{get_str, Lane, LaneTarget, NodeId, NodeSnapshot, Project, ProjectSnapshot, Result};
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
    let mut what = format!(
        "{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{}",
        snap.sample_rate,
        snap.tempo.start_bpm(),
        n.kind.as_str(),
        n.clips,
        n.inserts,
        n.instrument,
        n.midi_fx,
        n.mono
    );
    // A modulator can be timed in bars, so the meter shapes the sound too
    // (left out without any, so older freezes still match).
    let modulated = n.inserts.iter().chain(&n.instrument);
    if modulated.into_iter().any(|i| !i.modulators.is_empty()) {
        what.push_str(&format!("|{}", snap.settings.meter));
    }
    // Tempo and meter changes, where the song has any.
    what.push_str(&snap.tempo.changes_text());
    if let Some(lanes) = heard_lanes(n) {
        what.push_str(&format!("|{lanes:x}"));
    }
    // A stack is all that plays in it; a keyed plugin, also what it hears.
    if n.kind.is_scope() || n.inserts.iter().any(|i| i.sidechain.is_some()) {
        what.push_str(&made_of(snap, n));
    }
    // FNV-1a, 64-bit: enough to notice a change, the same everywhere.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in what.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Everything a freeze of `n` is rendered from, as text.
fn made_of(snap: &ProjectSnapshot, n: &NodeSnapshot) -> String {
    let mut out = String::new();
    // Once something plays or listens past a stack, it can't stand in for it.
    if n.kind.is_scope() && crate::bounce::freezes_as(snap, n.id) != [n.id] {
        out.push_str("|open");
    }
    let song = crate::bounce::freeze_song(snap, n.id);
    for (depth, x) in song.iter().flat_map(ProjectSnapshot::walk) {
        out.push_str(&format!(
            "|{depth}{}{}{}{}{}{}{}{}{:?}{:?}{:?}{:?}{:?}{:?}{:x}",
            x.id,
            x.kind.as_str(),
            x.fader_db,
            x.pan,
            x.mute,
            x.solo,
            x.mono,
            x.active,
            x.output,
            x.sends,
            x.clips,
            x.inserts,
            x.instrument,
            x.midi_fx,
            all_lanes(&x.lanes)
        ));
    }
    out
}

/// The lanes that move its plugins' settings, as one number: they shape the
/// sound before the fader. `None` without any, so older freezes still match.
/// (Points by the thousand would be slow to write out as text.)
fn heard_lanes(n: &NodeSnapshot) -> Option<u64> {
    let mut any = false;
    let here = |l: &&Lane| {
        let LaneTarget::Plugin { uid, .. } = &l.target else {
            return false;
        };
        let mut here = n.inserts.iter().chain(&n.instrument).chain(&n.midi_fx);
        here.any(|i| i.uid == *uid)
    };
    let heard = n.lanes.iter().filter(|l| l.plays()).filter(here);
    let h = number(heard.inspect(|_| any = true));
    any.then_some(h)
}

/// The lanes that play, as one number.
pub(crate) fn all_lanes(lanes: &[Lane]) -> u64 {
    number(lanes.iter().filter(|l| l.plays()))
}

fn number<'a>(lanes: impl Iterator<Item = &'a Lane>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mut mix = |x: u64| {
        h = (h ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^= h >> 32;
    };
    for l in lanes {
        l.target.to_string().bytes().for_each(|b| mix(b.into()));
        for p in l.points.iter() {
            mix(p.at as u64);
            mix(p.value.to_bits());
            mix(p.bend.to_bits());
            p.part.iter().flatten().for_each(|x| mix(x.to_bits()));
            mix(((p.shape as u64) << 8) | u64::from(p.steps));
        }
    }
    h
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
        if !n.kind.holds_clips() && n.kind != crate::NodeKind::SummingStack {
            return Err(crate::ModelError::Invalid(
                "only tracks and summing stacks freeze".into(),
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
    fn freezes_made_before_modulators_still_match_and_modulated_ones_follow_the_meter() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        p.add_insert(t, None, "utility", &[("gain".into(), -3.0)])
            .unwrap();
        let meter = |beats| crate::Meter { beats, unit: 4 };
        let of = |p: &Project| {
            let s = p.snapshot();
            fingerprint(&s, s.find(t).unwrap())
        };
        // The text an insert is fingerprinted by, as freezes in songs
        // already have it: a new field here would make them all stale.
        let s = p.snapshot();
        let text = format!("{:?}", s.find(t).unwrap().inserts[0]);
        assert!(!text.contains("modulators"), "{text}");
        // Without modulators the meter doesn't matter; with one it does.
        let plain = of(&p);
        p.set_meter(meter(3)).unwrap();
        assert_eq!(of(&p), plain);
        let mut lfo = crate::Modulator::new("lfo", vec![("rate".into(), 2.0)]);
        lfo.targets.push(("gain".into(), 0.25));
        let slot = crate::Slot::Insert(0);
        p.add_modulator(t, slot, &lfo).unwrap();
        let modulated = of(&p);
        assert_ne!(modulated, plain);
        p.set_meter(meter(4)).unwrap();
        assert_ne!(of(&p), modulated);
        p.set_meter(meter(3)).unwrap();
        assert_eq!(of(&p), modulated);
        p.remove_modulator(t, slot, 0).unwrap();
        assert_eq!(of(&p), plain);
    }

    #[test]
    fn a_freeze_follows_the_lanes_heard_in_it_and_no_others() {
        use crate::{LanePoint, LaneTarget};
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        p.add_insert(t, None, "utility", &[]).unwrap();
        let of = |p: &Project| {
            let s = p.snapshot();
            fingerprint(&s, s.find(t).unwrap())
        };
        let plain = of(&p);
        let point = |v| [LanePoint::new(0, v)];
        // After the plugins, or waiting for one: not in the freeze.
        for other in [LaneTarget::Fader, LaneTarget::plugin("gone", "gain")] {
            p.add_lane_points(t, &other, &point(-6.0)).unwrap();
            assert_eq!(of(&p), plain);
        }
        let uid = p.snapshot().find(t).unwrap().inserts[0].uid.clone();
        let gain = LaneTarget::plugin(&uid, "gain");
        p.add_lane(t, &gain).unwrap();
        assert_eq!(of(&p), plain, "nothing in it yet");
        p.add_lane_points(t, &gain, &point(-6.0)).unwrap();
        let one = of(&p);
        assert_ne!(one, plain);
        p.add_lane_points(t, &gain, &point(-7.0)).unwrap();
        assert_ne!(of(&p), one);
        p.undo().unwrap();
        assert_eq!(of(&p), one);
        p.set_lane_off(t, &gain, true).unwrap();
        assert_eq!(of(&p), plain);
    }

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
        assert!(p.set_frozen(s, Some(("x", 10))).is_ok());
        let folder = p.add_node(None, NodeKind::FolderStack, "F").unwrap();
        assert!(p.set_frozen(folder, Some(("x", 10))).is_err());
        assert!(p.set_frozen(t, Some(("", 10))).is_err());
        assert!(p.set_frozen(t, Some(("x", 0))).is_err());
        assert!(p.set_frozen(t, Some((&"x".repeat(200), 10))).is_err());
    }
}
