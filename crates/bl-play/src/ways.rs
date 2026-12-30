//! Where each row's sound goes, and what's heard of it on the way: what an
//! engine of ours mixes by. A song has to sound the same on both engines, so
//! these are the rules as the desktop plays them today, Tracktion's ways with
//! a mute included.

use crate::song::EngineSong;
use crate::steps::{inserts_of, sends_of};
use crate::tree::{is_folder, is_plain_folder};

/// A row's way out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    /// Sound goes through it. A plain folder has none of its own, but for one
    /// that sends: it sums what's in it for that.
    pub carries: bool,
    /// The row it plays into; none is the master.
    pub to: Option<usize>,
    /// Whether it's heard there.
    pub heard: bool,
    /// Whether what it sends is heard. A muted track's isn't, unless it keys
    /// a plugin somewhere: then its sound is made all the same.
    pub sends: bool,
}

impl EngineSong {
    /// Every row's way out.
    pub fn ways(&self) -> Vec<Way> {
        let carries = |i: usize| {
            let n = &self.nodes[i];
            !is_plain_folder(n.kind) || sends_of(n).iter().any(|s| s.to >= 0)
        };
        let keys = self.keys();
        let way = |i: usize| {
            let heard = !self.is_silent(i);
            let out = usize::try_from(self.output_row(i)).ok();
            let in_it = || usize::try_from(self.parents[i]).ok();
            Way {
                carries: carries(i),
                to: out.or_else(|| in_it().filter(|&p| carries(p))),
                heard,
                sends: heard || (keys[i] && !is_folder(self.nodes[i].kind)),
            }
        };
        (0..self.nodes.len()).map(way).collect()
    }

    /// The row whose sound keys the insert in a slot, if it listens to one.
    pub fn key_row(&self, row: usize, slot: usize) -> Option<usize> {
        let insert = inserts_of(self.nodes.get(row)?).get(slot)?;
        let listens = bl_dsp::takes_key(&insert.kind);
        usize::try_from(self.key(row, insert))
            .ok()
            .filter(|_| listens)
    }

    /// Which rows key a plugin somewhere.
    fn keys(&self) -> Vec<bool> {
        let mut keys = vec![false; self.nodes.len()];
        for (row, n) in self.nodes.iter().enumerate() {
            for k in (0..inserts_of(n).len()).filter_map(|slot| self.key_row(row, slot)) {
                keys[k] = true;
            }
        }
        keys
    }

    /// Muted, off or not soloed, itself or on its way out: a stack counts
    /// for all that's in it, a bus for the tracks that play into it. A stack
    /// that plays into a muted bus isn't silent itself, so what it sends
    /// elsewhere is heard.
    fn is_silent(&self, row: usize) -> bool {
        self.above(row).any(|n| match n {
            Some(n) => {
                let n = &self.nodes[n];
                n.mute || !n.active || n.silenced
            }
            // In circles: nothing gets out.
            None => true,
        })
    }

    /// The rows whose switches count for this one, itself first: all it's in,
    /// then the bus that plays into. No song goes in circles, but two merged
    /// ones might: those end with a none.
    pub(crate) fn above(&self, row: usize) -> impl Iterator<Item = Option<usize>> + '_ {
        let next = move |at: usize| {
            let n = &self.nodes[at];
            let bus = || (!is_folder(n.kind)).then(|| self.output_row(at));
            let next = usize::try_from(self.parents[at]).ok();
            next.or_else(|| usize::try_from(bus()?).ok())
        };
        let mut at = Some(row);
        let mut left = self.nodes.len() + 1;
        std::iter::from_fn(move || {
            let now = at?;
            if left == 0 {
                at = None;
                return Some(None);
            }
            left -= 1;
            at = next(now);
            Some(Some(now))
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{song_from, EngineSong, Way};
    use bl_commands::{CommandLog, Context};
    use bl_model::Project;

    /// Drums [Kick, Room [Snare]], Vox, Bus, Verb, and what's done to them.
    fn song(lines: &[&str]) -> EngineSong {
        let mut p = Project::new(Some(1)).unwrap();
        let mut log = CommandLog::default();
        let band = [
            "track.add stack Drums",
            "track.add audio Kick --in Drums",
            "track.add folder Room --in Drums",
            "track.add audio Snare --in Room",
            "track.add audio Vox",
            "track.add aux Bus",
            "track.add aux Verb",
        ];
        for line in band.iter().chain(lines) {
            let done = log.run(&mut p, line, &Context { now_ms: 0 });
            done.unwrap_or_else(|e| panic!("{line}: {e}"));
        }
        let none = Default::default();
        song_from(&p.snapshot(), &[], (0, 0), &none, &EngineSong::blank())
    }

    fn way(s: &EngineSong, name: &str) -> (String, Way) {
        let row = s.rows().iter().position(|n| n.name == name).unwrap();
        let w = s.ways()[row];
        let to = w.to.map_or("master", |k| &s.rows()[k].name);
        (to.to_string(), w)
    }

    fn heard(s: &EngineSong, name: &str) -> (bool, bool) {
        let w = way(s, name).1;
        (w.heard, w.sends)
    }

    #[test]
    fn a_track_plays_into_its_bus_or_its_stack_or_the_master() {
        let s = song(&["track.output Vox Bus", "track.output Verb Drums"]);
        for (name, to) in [
            ("Drums", "master"),
            ("Kick", "Drums"),
            ("Snare", "Drums"),
            ("Vox", "Bus"),
            ("Bus", "master"),
            ("Verb", "Drums"),
        ] {
            assert_eq!(way(&s, name).0, to, "{name}");
        }
    }

    #[test]
    fn a_folder_is_passed_over_unless_it_sends() {
        let s = song(&[]);
        assert!(!way(&s, "Room").1.carries && way(&s, "Drums").1.carries);
        let s = song(&["send.set Room Verb -6"]);
        assert!(way(&s, "Room").1.carries);
        assert_eq!(
            (way(&s, "Snare").0, way(&s, "Room").0),
            ("Room".into(), "Drums".into())
        );
        // At the top, too.
        let s = song(&["track.move Room --top"]);
        assert_eq!(way(&s, "Snare").0, "master");
    }

    #[test]
    fn a_muted_tracks_sends_are_silent_unless_it_keys_something() {
        let s = song(&["send.set Kick Verb 0", "mute Kick"]);
        assert_eq!(heard(&s, "Kick"), (false, false));
        assert_eq!(heard(&s, "Vox"), (true, true));
        let keyed = [
            "insert.add Vox compressor",
            "insert.sidechain Vox 1 Kick",
            "mute Kick",
        ];
        let s = song(&keyed);
        assert_eq!(heard(&s, "Kick"), (false, true));
        let vox = s.rows().iter().position(|n| n.name == "Vox").unwrap();
        assert_eq!(
            s.key_row(vox, 0).map(|k| s.rows()[k].name.as_str()),
            Some("Kick")
        );
        assert_eq!((s.key_row(vox, 1), s.key_row(99, 0)), (None, None));
    }

    #[test]
    fn a_mute_silences_what_plays_into_it_but_not_what_a_stack_sends_elsewhere() {
        let s = song(&["mute Drums"]);
        assert_eq!(
            (heard(&s, "Kick"), heard(&s, "Snare")),
            ((false, false), (false, false))
        );
        let s = song(&["track.output Vox Bus", "track.output Drums Bus", "mute Bus"]);
        assert_eq!(heard(&s, "Vox"), (false, false));
        assert_eq!(
            (heard(&s, "Drums"), heard(&s, "Kick")),
            ((true, true), (true, true))
        );
        let s = song(&["track.active Drums off"]);
        assert_eq!(heard(&s, "Snare"), (false, false));
        let s = song(&["solo Vox"]);
        assert_eq!((heard(&s, "Vox").0, heard(&s, "Kick").0), (true, false));
    }
}
