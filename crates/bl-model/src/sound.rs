//! What a song sounds like, without playing it (ADR-0015): everything that
//! shapes its mix as text, so that a render can be kept for as long as that
//! stays the same ([`write_sound`]); and a song without one of its plugins or
//! settings, to hear what that does ([`Without`]).
//!
//! Every field of a song is taken apart by name here: a new one doesn't
//! compile until somebody has said whether it's heard.

use crate::freeze::all_lanes;
use crate::{
    Clip, Insert, Lane, LaneTarget, NodeId, NodeSnapshot, ProjectSnapshot, Slot, SongSettings,
    Strip, ALL_WET,
};
use std::fmt::{self, Write};
use std::sync::Arc;

/// The setting every insert has beside its plugin's own: how much of it is
/// heard (`bl_dsp::BLEND`).
const BLEND: &str = "insert:mix";

/// Everything that shapes the mix, as text. Two songs that write the same
/// sound the same: names, colours, folded tracks, takes and what's armed
/// make no difference.
pub fn write_sound(s: &ProjectSnapshot, out: &mut impl Write) -> fmt::Result {
    let ProjectSnapshot {
        title: _,
        sample_rate,
        tempo,
        settings,
        master_lanes,
        master_inserts,
        sections: _,
        roots,
    } = s;
    let SongSettings {
        meter,
        key: _,
        click: _, // never in a render
        click_level_db: _,
        count_in_bars: _,
        master_mono,
        master_fader_db,
        loudness_target: _,
        scale_lock: _,
        cycle: _,
        punch: _,
        pre_roll_bars: _,
        post_roll_bars: _,
    } = settings;
    write!(
        out,
        "{sample_rate}|{}|{meter}{}|{master_mono}|{master_fader_db}|{master_inserts:?}|{:x}",
        tempo.start_bpm(),
        tempo.changes_text(),
        all_lanes(master_lanes)
    )?;
    roots.iter().try_for_each(|n| node(n, 0, out))
}

fn node(n: &NodeSnapshot, depth: usize, out: &mut impl Write) -> fmt::Result {
    let NodeSnapshot {
        id,
        kind,
        name: _,
        fader_db,
        pan,
        mute,
        solo,
        mono,
        active,
        meter_pre: _,
        hidden: _,
        armed: _,
        monitor: _,
        input: _,
        output,
        sends,
        inserts,
        instrument,
        midi_fx,
        clips,
        takes: _, // set aside: only what's on the track is played
        lanes,
        children,
        frozen,
        origin: _,
    } = n;
    write!(
        out,
        "\n{depth}|{id}|{}|{fader_db}|{pan}|{mute}|{solo}|{mono}|{active}|{output:?}|{sends:?}\
         |{inserts:?}|{instrument:?}|{midi_fx:?}|{frozen:?}|{:x}",
        kind.as_str(),
        all_lanes(lanes)
    )?;
    clips.iter().try_for_each(|c| clip(c, out))?;
    children.iter().try_for_each(|c| node(c, depth + 1, out))
}

fn clip(c: &Clip, out: &mut impl Write) -> fmt::Result {
    let Clip {
        id: _,
        asset,
        start,
        length,
        offset,
        gain_db,
        fade_in,
        fade_out,
        gain_points,
        notes,
        muted,
        colour: _,
        layer,
        stretch,
        repeat,
        place,
        shape,
        recorded,
        own_time,
        from_take: _,
        patches,
    } = c;
    write!(
        out,
        "\n.{asset}|{start}|{length}|{offset}|{gain_db}|{fade_in:?}|{fade_out:?}|{gain_points:?}\
         |{notes:?}|{muted}|{layer}|{stretch:?}|{repeat:?}|{place:?}|{shape:?}|{recorded:?}\
         |{own_time:?}"
    )?;
    match patches.is_empty() {
        true => Ok(()), // as it was written before there were any
        false => write!(out, "|{:?}", patches.all()),
    }
}

/// The song as it would be without one plugin, or with one of its settings
/// left where it starts out.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Without {
    /// The track or bus, or `None` for the master.
    pub strip: Option<NodeId>,
    /// The plugin's lasting id; empty for one from before plugins had one,
    /// which `slot` finds.
    pub uid: String,
    pub slot: Slot,
    pub setting: Option<String>,
}

impl std::hash::Hash for Slot {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        match self {
            Slot::Instrument => usize::MAX.hash(h),
            Slot::Insert(i) => i.hash(h),
        }
    }
}

impl Without {
    pub fn strip(&self) -> Strip {
        self.strip.map_or(Strip::Master, Strip::Node)
    }

    fn is(&self, at: Slot, i: &Insert) -> bool {
        match self.uid.is_empty() {
            true => at == self.slot,
            false => i.uid == self.uid,
        }
    }

    /// The plugin it's about, wherever it has moved to.
    pub fn plugin<'a>(&self, s: &'a ProjectSnapshot) -> Option<&'a Insert> {
        let (inserts, instrument): (&[Insert], _) = match self.strip {
            None => (&s.master_inserts, None),
            Some(id) => {
                let n = s.find(id)?;
                (&n.inserts, n.instrument.as_ref())
            }
        };
        let slots = inserts.iter().enumerate();
        slots
            .map(|(i, x)| (Slot::Insert(i), x))
            .chain(instrument.map(|x| (Slot::Instrument, x)))
            .find(|(at, x)| self.is(*at, x))
            .map(|(_, x)| x)
    }

    /// Whether something moves its setting: a modulator, or automation.
    pub fn is_moved(&self, s: &ProjectSnapshot) -> bool {
        let (Some(i), Some(id)) = (self.plugin(s), &self.setting) else {
            return false;
        };
        let lanes = match self.strip {
            None => Some(&s.master_lanes),
            Some(n) => s.find(n).map(|n| &n.lanes),
        };
        let mut targets = i.modulators.iter().flat_map(|m| &m.targets);
        targets.any(|t| t.0 == *id) || lanes.is_some_and(|l| l.iter().any(|l| of_it(l, i, id)))
    }

    /// The song without it, or `None` if it isn't there.
    pub fn of(&self, s: &ProjectSnapshot) -> Option<ProjectSnapshot> {
        self.plugin(s)?;
        let mut s = s.clone();
        match self.strip {
            None => {
                let mut all = s.master_inserts.to_vec();
                let i = (all.iter_mut().enumerate()).find(|(i, x)| self.is(Slot::Insert(*i), x));
                self.take_out(i?.1, &mut s.master_lanes);
                s.master_inserts = all.into();
            }
            Some(id) => {
                let n = find_mut(&mut s.roots, id)?;
                let slots = n.inserts.iter_mut().enumerate();
                let i = slots
                    .map(|(i, x)| (Slot::Insert(i), x))
                    .chain(n.instrument.as_mut().map(|x| (Slot::Instrument, x)))
                    .find(|(at, x)| self.is(*at, x));
                self.take_out(i?.1, &mut n.lanes);
            }
        }
        Some(s)
    }

    fn take_out(&self, i: &mut Insert, lanes: &mut Arc<[Lane]>) {
        let Some(id) = &self.setting else {
            i.bypass = true;
            return;
        };
        if id == BLEND {
            i.mix = ALL_WET;
        }
        i.params.retain(|(k, _)| k != id);
        for m in &mut i.modulators {
            m.targets.retain(|(k, _)| k != id);
        }
        if lanes.iter().any(|l| of_it(l, i, id)) {
            *lanes = (lanes.iter().filter(|l| !of_it(l, i, id)).cloned()).collect();
        }
    }

    /// What's played to hear the difference: the strip by itself through its
    /// plugins, or the whole song where a strip can't be taken out of it (a
    /// bus, the master, a stack that others play into).
    pub fn heard_in(&self, s: &ProjectSnapshot) -> ProjectSnapshot {
        let alone = self.strip.filter(|id| crate::freezes_as(s, *id) == [*id]);
        alone
            .and_then(|id| crate::bounce::freeze_song(s, id))
            .unwrap_or_else(|| s.clone())
    }
}

/// Whether a lane moves this setting of this plugin.
fn of_it(l: &Lane, i: &Insert, id: &str) -> bool {
    matches!(&l.target, LaneTarget::Plugin { uid, param } if *uid == i.uid && param == id)
}

fn find_mut(all: &mut [NodeSnapshot], id: NodeId) -> Option<&mut NodeSnapshot> {
    for n in all {
        if n.id == id {
            return Some(n);
        }
        if let Some(n) = find_mut(&mut n.children, id) {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Modulator, NodeKind, Project};

    fn text(s: &ProjectSnapshot) -> String {
        let mut out = String::new();
        write_sound(s, &mut out).unwrap();
        out
    }

    fn song() -> (Project, NodeId) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        for kind in ["compressor", "utility"] {
            p.add_insert(t, None, kind, &[("ratio".into(), 4.0)])
                .unwrap();
        }
        (p, t)
    }

    fn without(s: &ProjectSnapshot, t: NodeId, slot: usize, setting: Option<&str>) -> Without {
        Without {
            strip: Some(t),
            uid: s.find(t).unwrap().inserts[slot].uid.clone(),
            slot: Slot::Insert(slot),
            setting: setting.map(str::to_owned),
        }
    }

    #[test]
    fn what_is_not_heard_makes_no_difference_and_what_is_does() {
        let (mut p, t) = song();
        let was = text(&p.snapshot());
        p.rename(t, "Lead").unwrap();
        assert_eq!(text(&p.snapshot()), was);
        // A copy of the song made from its file is the same song.
        let again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        assert_eq!(text(&again.snapshot()), was);
        p.set_fader_db(t, -3.0).unwrap();
        let turned = text(&p.snapshot());
        assert_ne!(turned, was);
        assert!(p.undo().unwrap());
        assert_eq!(text(&p.snapshot()), was);
    }

    #[test]
    fn without_a_plugin_it_is_bypassed_and_nothing_else_changes() {
        let (p, t) = song();
        let s = p.snapshot();
        let w = without(&s, t, 0, None);
        let mut off = w.of(&s).unwrap();
        assert!(off.find(t).unwrap().inserts[0].bypass);
        assert!(!off.find(t).unwrap().inserts[1].bypass);
        off.roots[0].inserts[0].bypass = false;
        assert_eq!(off, s);
    }

    #[test]
    fn without_a_setting_nothing_moves_it_either() {
        let (mut p, t) = song();
        let mut lfo = Modulator::new("lfo", vec![]);
        lfo.targets = vec![("ratio".into(), 0.5), ("threshold".into(), 0.5)];
        p.add_modulator(t, Slot::Insert(0), &lfo).unwrap();
        let s = p.snapshot();
        let w = without(&s, t, 0, Some("ratio"));
        assert!(w.is_moved(&s) && !without(&s, t, 0, Some("knee")).is_moved(&s));
        let off = w.of(&s).unwrap();
        let i = &off.find(t).unwrap().inserts[0];
        assert_eq!((i.param("ratio"), i.bypass), (None, false));
        assert_eq!(i.modulators[0].targets, [("threshold".into(), 0.5)]);
        assert_eq!(off.find(t).unwrap().inserts[1].param("ratio"), Some(4.0));
    }

    #[test]
    fn the_plugin_is_found_after_it_moved_and_missed_when_it_is_gone() {
        let (mut p, t) = song();
        let s = p.snapshot();
        let w = without(&s, t, 0, None);
        p.move_insert(t, 0, 1).unwrap();
        let moved = w.of(&p.snapshot()).unwrap();
        assert!(moved.find(t).unwrap().inserts[1].bypass);
        p.remove_insert(t, 1).unwrap();
        assert!(w.of(&p.snapshot()).is_none());
        p.delete_node(t).unwrap();
        assert!(w.of(&p.snapshot()).is_none());
    }

    #[test]
    fn a_track_is_heard_alone_and_a_bus_or_the_master_in_the_song() {
        let (mut p, t) = song();
        p.add_node(None, NodeKind::AudioTrack, "Gtr").unwrap();
        let bus = p.add_node(None, NodeKind::AuxTrack, "Room").unwrap();
        p.add_insert(bus, None, "reverb", &[]).unwrap();
        let s = p.snapshot();
        let alone = without(&s, t, 0, None).heard_in(&s);
        assert!(alone.find(t).is_some() && alone.walk().len() < s.walk().len());
        assert_eq!(without(&s, bus, 0, None).heard_in(&s), s);
        let master = Without {
            strip: None,
            uid: String::new(),
            slot: Slot::Insert(0),
            setting: None,
        };
        assert_eq!(master.heard_in(&s), s);
        assert!(master.of(&s).is_none(), "nothing is on it");
    }
}
